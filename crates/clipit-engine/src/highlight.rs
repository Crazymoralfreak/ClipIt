//! Syntax highlighting of code snippets for the preview pane.
//!
//! The interface colours code through CSS variables, so nothing here knows
//! about colours. A line becomes a list of spans and every span carries one of
//! a few semantic classes (`keyword`, `string`, ...) that the stylesheet turns
//! into a colour.
//!
//! The grammars are the Sublime Text syntax definitions that come with
//! `syntect`, cut down to the languages ClipIt offers and stored in
//! `assets/syntaxes.bin`: the complete set is more than twice as large, and
//! the program has a strict size budget.
//!
//! # Regenerating the asset
//!
//! `assets/syntaxes.bin` mirrors the data structures of `syntect`, so it has
//! to be written again after every upgrade of `syntect` and after every change
//! of `LANGUAGES` or of the TOML grammar in the tests:
//!
//! ```text
//! cargo test -p clipit-engine regenerate_the_syntax_dump -- --ignored
//! ```
//!
//! The test needs the complete set and the code that writes dumps and reads
//! grammars. Those are features of `syntect` switched on under
//! `[dev-dependencies]` only, so the program itself never carries them. The
//! file must exist for the crate to compile: if it was lost, put an empty file
//! in its place and run the command above.

use std::collections::VecDeque;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use serde::Serialize;
use syntect::dumps::from_reader;
use syntect::parsing::{ParseState, Scope, ScopeStack, SyntaxReference, SyntaxSet};

const PLAIN: &str = "";
const KEYWORD: &str = "keyword";
const STRING: &str = "string";
const COMMENT: &str = "comment";
const NUMBER: &str = "number";
const FUNCTION: &str = "function";
const TYPE: &str = "type";
const CONSTANT: &str = "constant";
const OPERATOR: &str = "operator";
const PUNCTUATION: &str = "punctuation";
const TAG: &str = "tag";
const ATTRIBUTE: &str = "attribute";
const VARIABLE: &str = "variable";

/// The classes a span can have; "" is plain text.
pub const CLASSES: &[&str] = &[
    PLAIN,
    KEYWORD,
    STRING,
    COMMENT,
    NUMBER,
    FUNCTION,
    TYPE,
    CONSTANT,
    OPERATOR,
    PUNCTUATION,
    TAG,
    ATTRIBUTE,
    VARIABLE,
];

/// Only this many lines from the start of a text are highlighted, so a huge
/// clipboard entry cannot stall the interface.
const MAX_LINES: usize = 2000;

/// Only this many bytes from the start of a text are highlighted.
const MAX_BYTES: usize = 256 * 1024;

/// A longer line is left plain: it is a minified file, where colours help
/// nobody and the grammars are at their slowest.
const MAX_LINE_CHARS: usize = 2000;

/// Only this much of the first line is looked at to guess the language.
const MAX_FIRST_LINE_CHARS: usize = 256;

/// The languages on offer: the name of the syntax in the asset and the names
/// a caller may use for it, compared without regard to case.
///
/// TypeScript has no grammar in syntect's default set. The JavaScript grammar
/// reads most of it, so its names are listed there.
const LANGUAGES: &[(&str, &[&str])] = &[
    ("Rust", &["rust", "rs"]),
    ("Python", &["python", "py"]),
    (
        "JavaScript",
        &[
            "js",
            "javascript",
            "jsx",
            "mjs",
            "cjs",
            "ts",
            "typescript",
            "tsx",
        ],
    ),
    ("JSON", &["json"]),
    ("HTML", &["html", "htm", "xhtml"]),
    ("CSS", &["css"]),
    ("XML", &["xml", "svg", "xsd", "xsl", "xslt"]),
    ("C", &["c", "h"]),
    ("C++", &["cpp", "c++", "cc", "cxx", "hpp"]),
    ("C#", &["csharp", "c#", "cs"]),
    ("Java", &["java"]),
    ("Go", &["go", "golang"]),
    ("SQL", &["sql"]),
    (SHELL, &["sh", "bash", "shell", "zsh"]),
    ("YAML", &["yaml", "yml"]),
    ("Markdown", &["markdown", "md"]),
    (PHP, &["php"]),
    ("Ruby", &["ruby", "rb"]),
    (TOML, &["toml"]),
];

const SHELL: &str = "Bourne Again Shell (bash)";

/// The grammar of a PHP file: HTML with PHP between `<?php` and `?>`.
const PHP: &str = "PHP";

/// The grammar of PHP code on its own, which is what a copied snippet
/// usually is.
const PHP_SOURCE: &str = "PHP Source";

/// The one grammar that does not come from syntect's default set; see
/// `TOML_SYNTAX` in the tests.
const TOML: &str = "TOML";

/// What a scope says about the text it covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rule {
    /// The text has this class.
    Class(&'static str),
    /// A mark that belongs to the token around it, such as the quotes of a
    /// string or the slashes of a comment: the scopes further out decide.
    Outer,
    /// `storage.type` covers the words that open a declaration (`let`, `fn`,
    /// `class`) as well as the names of built-in types (`int`, `u32`); the
    /// grammars do not tell them apart, the word itself does.
    Storage,
    /// The key of a JSON object. The grammar scopes it as a string like any
    /// value; a string inside it becomes an attribute so that keys and values
    /// differ.
    Key,
}

/// Scope prefixes and what they mean. A scope follows the longest prefix that
/// matches it, so the order of the lines does not matter.
const RULES: &[(&str, Rule)] = &[
    ("comment", Rule::Class(COMMENT)),
    ("string", Rule::Class(STRING)),
    ("constant.numeric", Rule::Class(NUMBER)),
    ("constant", Rule::Class(CONSTANT)),
    ("keyword.operator", Rule::Class(OPERATOR)),
    ("keyword", Rule::Class(KEYWORD)),
    // The `f` in front of a Python string.
    ("storage.type.string", Rule::Class(STRING)),
    ("storage.type", Rule::Storage),
    // The brackets of `String[]` in Java.
    ("storage.modifier.array", Rule::Class(PUNCTUATION)),
    ("storage", Rule::Class(KEYWORD)),
    ("entity.name.function", Rule::Class(FUNCTION)),
    ("entity.name.tag", Rule::Class(TAG)),
    ("entity.name.constant", Rule::Class(CONSTANT)),
    // Every other declared name: a type, a class, a struct, an enum, a
    // namespace, the heading of a section.
    ("entity.name", Rule::Class(TYPE)),
    ("entity.other.attribute-name", Rule::Class(ATTRIBUTE)),
    ("entity.other.pseudo-class", Rule::Class(ATTRIBUTE)),
    ("entity.other.pseudo-element", Rule::Class(ATTRIBUTE)),
    ("entity.other.inherited-class", Rule::Class(TYPE)),
    ("support.function", Rule::Class(FUNCTION)),
    ("support.macro", Rule::Class(FUNCTION)),
    // The name of a CSS property is no type; it plays the part an attribute
    // plays in HTML.
    ("support.type.property-name", Rule::Class(ATTRIBUTE)),
    ("support.type", Rule::Class(TYPE)),
    ("support.class", Rule::Class(TYPE)),
    ("support.constant", Rule::Class(CONSTANT)),
    ("variable.function", Rule::Class(FUNCTION)),
    ("variable", Rule::Class(VARIABLE)),
    // The `$` of a variable; the shell grammar keeps it outside the name.
    ("punctuation.definition.variable", Rule::Class(VARIABLE)),
    ("punctuation.definition.string", Rule::Outer),
    ("punctuation.definition.comment", Rule::Outer),
    ("punctuation.definition.keyword", Rule::Outer),
    ("punctuation.definition.constant", Rule::Outer),
    ("punctuation.definition.entity", Rule::Outer),
    ("punctuation.definition.annotation", Rule::Outer),
    ("punctuation.definition.parameter", Rule::Outer),
    ("punctuation.definition.custom-property", Rule::Outer),
    ("punctuation", Rule::Class(PUNCTUATION)),
    // Markdown: code, the address of a link, a quotation.
    ("markup.raw", Rule::Class(STRING)),
    ("markup.underline.link", Rule::Class(STRING)),
    ("markup.quote", Rule::Class(COMMENT)),
    ("meta.structure.dictionary.key", Rule::Key),
];

/// The words under `storage.type` that open a declaration and are therefore
/// keywords; every other word there names a type.
const DECLARATION_WORDS: &[&str] = &[
    "class",
    "const",
    "def",
    "enum",
    "fn",
    "func",
    "function",
    "impl",
    "interface",
    "let",
    "mod",
    "module",
    "namespace",
    "static",
    "struct",
    "template",
    "trait",
    "type",
    "typedef",
    "typename",
    "union",
    "var",
];

/// A run of characters of one kind inside a line.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Span {
    pub class: &'static str,
    pub text: String,
}

/// Highlights `text` as `language`. Returns one `Vec<Span>` per line (line
/// ends are not part of the spans).
///
/// `language` is a short name such as "rust", "python", "js", "ts", "json",
/// "html", "css", "xml", "c", "cpp", "csharp", "java", "go", "sql", "sh",
/// "yaml", "markdown", "php", "ruby", "toml"; an unknown or empty name falls
/// back to detection by the first line (shebang, `<?xml`, ...) and then to
/// plain text.
///
/// Adjacent tokens of one class are merged, and the texts of the spans of a
/// line add up to exactly that line. Lines past the first 2000 or past the
/// first 256 KiB, and lines longer than 2000 characters, come back as plain
/// text.
pub fn highlight(text: &str, language: &str) -> Vec<Vec<Span>> {
    let set = syntax_set();
    let mut parser = find_syntax(set, language, text).and_then(|syntax| Parser::new(set, syntax));
    let mut lines = Vec::new();
    let mut end = 0;
    for (index, piece) in text.split_inclusive('\n').enumerate() {
        end += piece.len();
        if index >= MAX_LINES || end > MAX_BYTES {
            parser = None;
        }
        let line = without_line_end(piece);
        // A line that is too long is skipped without telling the grammar, so
        // the lines after it are read as if it were not there. That is as
        // good a guess as any: nobody knows what state such a line ends in.
        let spans = if is_too_long(line) {
            None
        } else {
            match parser.as_mut().map(|parser| parser.line(line)) {
                Some(Ok(spans)) => Some(spans),
                Some(Err(GaveUp)) => {
                    parser = None;
                    None
                }
                None => None,
            }
        };
        lines.push(spans.unwrap_or_else(|| plain(line)));
    }
    lines
}

/// Keeps the result of recent highlights: the preview of the same entry is
/// asked for again and again.
pub struct Highlighter {
    capacity: usize,
    /// The least recently used entry is at the front.
    recent: Mutex<VecDeque<Cached>>,
}

struct Cached {
    key: String,
    language: String,
    lines: Arc<Vec<Vec<Span>>>,
}

impl Highlighter {
    /// Creates a cache that remembers up to `capacity` results.
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            recent: Mutex::new(VecDeque::new()),
        }
    }

    /// The highlighted lines of `text`, taken from the cache when the same
    /// `key` was asked for in the same `language` before.
    ///
    /// `key` identifies the content (the caller passes the entry's content
    /// hash).
    pub fn lines(&self, key: &str, text: &str, language: &str) -> Arc<Vec<Vec<Span>>> {
        if let Some(lines) = touch(&mut self.recent(), key, language) {
            return lines;
        }
        // The lock is not held while highlighting: a large entry must not
        // hold up the preview of another one.
        let lines = Arc::new(highlight(text, language));
        let mut recent = self.recent();
        // Another thread may have highlighted the same entry meanwhile. Its
        // result stays, so that one key always has one result.
        if let Some(lines) = touch(&mut recent, key, language) {
            return lines;
        }
        recent.push_back(Cached {
            key: key.to_owned(),
            language: language.to_owned(),
            lines: Arc::clone(&lines),
        });
        while recent.len() > self.capacity {
            recent.pop_front();
        }
        lines
    }

    fn recent(&self) -> MutexGuard<'_, VecDeque<Cached>> {
        // A panic while the lock is held cannot leave the list half changed,
        // so a poisoned lock is as good as a healthy one.
        self.recent.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Finds the entry in the cache and marks it as the most recently used.
fn touch(recent: &mut VecDeque<Cached>, key: &str, language: &str) -> Option<Arc<Vec<Vec<Span>>>> {
    let index = recent
        .iter()
        .position(|cached| cached.key == key && cached.language == language)?;
    let cached = recent.remove(index)?;
    let lines = Arc::clone(&cached.lines);
    recent.push_back(cached);
    Some(lines)
}

/// The grammars, read from the bytes built into the program when the first
/// text is highlighted.
fn syntax_set() -> &'static SyntaxSet {
    static SET: OnceLock<SyntaxSet> = OnceLock::new();
    SET.get_or_init(|| {
        // An asset that does not fit this version of syntect leaves the set
        // empty, and every text plain. The tests notice.
        from_reader(&include_bytes!("../assets/syntaxes.bin")[..]).unwrap_or_default()
    })
}

/// The scope prefixes of `RULES` in the form syntect compares.
fn rules() -> &'static [(Scope, Rule)] {
    static PARSED: OnceLock<Vec<(Scope, Rule)>> = OnceLock::new();
    PARSED.get_or_init(|| {
        RULES
            .iter()
            .filter_map(|&(prefix, rule)| Some((Scope::new(prefix).ok()?, rule)))
            .collect()
    })
}

/// The grammar for `language`, or else the one the first line of `text` asks
/// for.
fn find_syntax<'a>(set: &'a SyntaxSet, language: &str, text: &str) -> Option<&'a SyntaxReference> {
    let language = language.trim();
    LANGUAGES
        .iter()
        .find(|(_, names)| names.iter().any(|name| name.eq_ignore_ascii_case(language)))
        .map(|&(syntax, _)| {
            if syntax == PHP && !text.contains("<?") {
                PHP_SOURCE
            } else {
                syntax
            }
        })
        .and_then(|syntax| set.find_syntax_by_name(syntax))
        .or_else(|| {
            let first = text.lines().next()?;
            let first = first
                .char_indices()
                .nth(MAX_FIRST_LINE_CHARS)
                .map_or(first, |(end, _)| &first[..end]);
            set.find_syntax_by_first_line(first)
        })
}

/// The line without the `\n` or `\r\n` that ends it.
fn without_line_end(piece: &str) -> &str {
    match piece.strip_suffix('\n') {
        Some(line) => line.strip_suffix('\r').unwrap_or(line),
        None => piece,
    }
}

fn is_too_long(line: &str) -> bool {
    // A line of up to `MAX_LINE_CHARS` bytes cannot have more characters
    // than that, which spares counting them in nearly every line.
    line.len() > MAX_LINE_CHARS && line.chars().nth(MAX_LINE_CHARS).is_some()
}

/// The line as one span without a class.
fn plain(line: &str) -> Vec<Span> {
    let mut spans = Vec::new();
    push(&mut spans, PLAIN, line);
    spans
}

/// Adds `text` to the spans of a line, joining it to the span before it when
/// both have the same class.
fn push(spans: &mut Vec<Span>, class: &'static str, text: &str) {
    if text.is_empty() {
        return;
    }
    match spans.last_mut() {
        Some(last) if last.class == class => last.text.push_str(text),
        _ => spans.push(Span {
            class,
            text: text.to_owned(),
        }),
    }
}

/// The class of `text`, which lies inside `scopes`, outermost first. The
/// innermost scope that has something to say decides.
fn class_of(scopes: &[Scope], text: &str) -> &'static str {
    let class = scopes
        .iter()
        .rev()
        .find_map(|&scope| match rule_of(scope)? {
            Rule::Class(class) => Some(class),
            Rule::Storage => Some(storage_class(text.trim())),
            Rule::Outer | Rule::Key => None,
        })
        .unwrap_or(PLAIN);
    match class {
        STRING
            if scopes
                .iter()
                .any(|&scope| rule_of(scope) == Some(Rule::Key)) =>
        {
            ATTRIBUTE
        }
        // `and`, `new`, `sizeof`: operators to the grammar, keywords to the eye.
        OPERATOR if text.trim_start().starts_with(char::is_alphabetic) => KEYWORD,
        _ => class,
    }
}

fn rule_of(scope: Scope) -> Option<Rule> {
    rules()
        .iter()
        .filter(|(prefix, _)| prefix.is_prefix_of(scope))
        .max_by_key(|(prefix, _)| prefix.len())
        .map(|&(_, rule)| rule)
}

fn storage_class(word: &str) -> &'static str {
    if DECLARATION_WORDS.contains(&word) {
        KEYWORD
    } else if word.contains(char::is_alphanumeric) {
        TYPE
    } else {
        // The arrow of a JavaScript function.
        OPERATOR
    }
}

/// The grammar could not go on: an error of the parser or a panic inside it.
struct GaveUp;

/// Reads a text line by line with one grammar.
struct Parser<'a> {
    set: &'a SyntaxSet,
    state: ParseState,
    scopes: ScopeStack,
    /// The line being read, with the line feed the grammars expect at its
    /// end. Kept between lines to spare an allocation for each of them.
    buffer: String,
}

impl<'a> Parser<'a> {
    fn new(set: &'a SyntaxSet, syntax: &SyntaxReference) -> Option<Self> {
        let state = guarded(|| ParseState::new(syntax)).ok()?;
        Some(Self {
            set,
            state,
            scopes: ScopeStack::new(),
            buffer: String::new(),
        })
    }

    /// The spans of the next line. After an error the parser must not be
    /// used again: its state is no longer that of the text.
    fn line(&mut self, line: &str) -> Result<Vec<Span>, GaveUp> {
        self.buffer.clear();
        self.buffer.push_str(line);
        self.buffer.push('\n');
        let (state, buffer, set) = (&mut self.state, &self.buffer, self.set);
        let changes = guarded(|| state.parse_line(buffer, set))?.map_err(|_| GaveUp)?;

        let mut spans = Vec::new();
        let mut start = 0;
        for (position, change) in &changes {
            // Changes at the line feed apply to the end of the line.
            let position = (*position).min(line.len());
            if position > start {
                let text = line.get(start..position).ok_or(GaveUp)?;
                push(&mut spans, class_of(self.scopes.as_slice(), text), text);
                start = position;
            }
            self.scopes.apply(change).map_err(|_| GaveUp)?;
        }
        let text = line.get(start..).ok_or(GaveUp)?;
        push(&mut spans, class_of(self.scopes.as_slice(), text), text);
        Ok(spans)
    }
}

/// Runs a piece of syntect and turns a panic inside it into an error.
///
/// syntect answers some inconsistencies of a grammar with a panic instead of
/// an error (a reference to a context that is missing, a pattern its regex
/// engine cannot compile). No text copied by the user may take the program
/// down, so such a text is shown without colours instead.
fn guarded<T>(run: impl FnOnce() -> T) -> Result<T, GaveUp> {
    catch_unwind(AssertUnwindSafe(run)).map_err(|_| GaveUp)
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeSet, HashMap};
    use std::fmt::Write as _;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::Instant;

    use syntect::dumps::{dump_to_file, dump_to_uncompressed_file, from_uncompressed_data};
    use syntect::parsing::syntax_definition::{
        Context, ContextReference, MatchOperation, Pattern, SyntaxDefinition,
    };
    use syntect::parsing::{ClearAmount, Regex, SyntaxSetBuilder};

    use super::*;

    const REGENERATE: &str = "cargo test regenerate_the_syntax_dump -- --ignored";

    /// The grammar of TOML, which syntect's default set lacks, in the format
    /// of Sublime Text.
    const TOML_SYNTAX: &str = r#"%YAML 1.2
---
name: TOML
file_extensions: [toml]
scope: source.toml
variables:
  key: '(?:[A-Za-z0-9_-]+|"[^"\n]*"|''[^''\n]*'')'
  keys: '{{key}}(?:[ \t]*\.[ \t]*{{key}})*'
contexts:
  main:
    - match: '#.*'
      scope: comment.line.number-sign.toml
    - match: '^[ \t]*(\[\[?)[ \t]*({{keys}})[ \t]*(\]\]?)(?=[ \t]*(?:#|$))'
      captures:
        1: punctuation.section.table.begin.toml
        2: entity.name.section.toml
        3: punctuation.section.table.end.toml
    - match: '({{keys}})[ \t]*(=)'
      captures:
        1: entity.name.tag.toml
        2: punctuation.separator.key-value.toml
    - match: '"""'
      scope: punctuation.definition.string.begin.toml
      push:
        - meta_scope: string.quoted.triple.basic.toml
        - match: '"""'
          scope: punctuation.definition.string.end.toml
          pop: true
        - match: '\\.'
          scope: constant.character.escape.toml
    - match: "'''"
      scope: punctuation.definition.string.begin.toml
      push:
        - meta_scope: string.quoted.triple.literal.toml
        - match: "'''"
          scope: punctuation.definition.string.end.toml
          pop: true
    - match: '"'
      scope: punctuation.definition.string.begin.toml
      push:
        - meta_scope: string.quoted.double.basic.toml
        - match: '"'
          scope: punctuation.definition.string.end.toml
          pop: true
        - match: '\\.'
          scope: constant.character.escape.toml
        - match: '\n'
          pop: true
    - match: "'"
      scope: punctuation.definition.string.begin.toml
      push:
        - meta_scope: string.quoted.single.literal.toml
        - match: "'"
          scope: punctuation.definition.string.end.toml
          pop: true
        - match: '\n'
          pop: true
    - match: '\b\d{4}-\d{2}-\d{2}(?:[Tt ]\d{2}:\d{2}:\d{2}(?:\.\d+)?)?(?:[Zz]|[+-]\d{2}:\d{2})?'
      scope: constant.other.datetime.toml
    - match: '\b\d{2}:\d{2}:\d{2}(?:\.\d+)?'
      scope: constant.other.datetime.toml
    - match: '[+-]?\b(?:0x[0-9A-Fa-f_]+|0o[0-7_]+|0b[01_]+|\d[\d_]*(?:\.\d[\d_]*)?(?:[eE][+-]?\d[\d_]*)?|inf|nan)\b'
      scope: constant.numeric.toml
    - match: '\b(?:true|false)\b'
      scope: constant.language.boolean.toml
    - match: ','
      scope: punctuation.separator.sequence.toml
    - match: '[\[\]{}]'
      scope: punctuation.section.brackets.toml
"#;

    const RUST: &str = "\
// Adds two numbers.
pub fn add(left: u32, right: u32) -> u32 {
    let total = left + right;
    println!(\"sum: {}\", total);
    if total > 42 { return 0; }
    total
}

struct Point { x: f64 }
";

    const PYTHON: &str = "\
# Greets a person.
import os

class Greeter(Base):
    def greet(self, name, times=2):
        if name is None and not times:
            return 'nobody'
        return f\"hello {name}\" * 3
";

    const JAVASCRIPT: &str = "\
// Adds two numbers.
const limit = 42;
function add(left, right) {
  return left + right;
}
class Shape extends Base {}
let text = 'hi' + typeof limit;
const twice = (value) => value * 2;
";

    const TYPESCRIPT: &str = "\
// A point on the plane.
export function length(x: number, y: number): number {
  const sum = x * x + y * y;
  return Math.sqrt(sum);
}
let label: string = 'origin';
";

    const JSON: &str = "\
{
  \"name\": \"clip\",
  \"count\": 3,
  \"ready\": true,
  \"tags\": [\"a\", null]
}
";

    const HTML: &str = "\
<!DOCTYPE html>
<html lang=\"en\">
<!-- The page. -->
<head><style>body { color: red; }</style></head>
<body class=\"main\"><script>var answer = 42;</script><p>Hi &amp; bye</p></body>
</html>
";

    const CSS: &str = "\
/* The page. */
.card > a:hover, #top { color: #fff; margin: 0 auto 1.5em; }
@media (max-width: 600px) { body { display: none; } }
";

    const XML: &str = "\
<?xml version=\"1.0\"?>
<!-- A note. -->
<note id=\"7\"><to>Ann</to><![CDATA[ raw ]]></note>
";

    const C: &str = "\
#include <stdio.h>
/* Shows a number. */
int main(void) {
    const char *text = \"hi\";
    printf(\"%d\\n\", 42);
    return 0;
}
";

    const CPP: &str = "\
#include <vector>
// A shape.
namespace geo {
class Shape : public Base {
public:
    virtual double area() const { return 1.5; }
};
}
";

    const CSHARP: &str = "\
using System;
// A greeter.
public class Greeter {
    private readonly int count = 42;
    public static void Main(string[] args) { Console.WriteLine(\"hi\"); }
}
";

    const JAVA: &str = "\
package demo;
// A greeter.
public class Greeter {
    private final int count = 42;
    public static void main(String[] args) { System.out.println(\"hi\"); }
}
";

    const GO: &str = "\
package main

import \"fmt\"

// Add adds two numbers.
func Add(left int, right int) int {
\ttotal := left + right
\tfmt.Println(\"sum\", total, 42)
\treturn total
}
";

    const SQL: &str = "\
-- The busiest users.
SELECT name, COUNT(*) AS visits FROM users
WHERE city = 'Oslo' AND age > 42
ORDER BY visits;
";

    const SHELL_SCRIPT: &str = "\
#!/bin/sh
# Builds the program.
set -e
if [ -f \"$HOME/.profile\" ]; then echo \"found\"; fi
for name in one two; do cp \"$name\" /tmp; done
";

    const YAML: &str = "\
# The settings.
name: clip
count: 3
ready: true
tags:
  - \"a\"
";

    const MARKDOWN: &str = "\
# Title

Some `code` and a [link](http://example.com).

> A quotation.

- item
";

    const PHP_PAGE: &str = "\
<?php
// Greets.
function greet($name) { return \"hi \" . $name; }
echo greet('Ann'), 42;
?>
<p>done</p>
";

    const PHP_SNIPPET: &str = "\
// Greets.
function greet($name) { return \"hi \" . $name; }
echo greet('Ann'), 42;
";

    const RUBY: &str = "\
# Greets.
class Greeter < Base
  def greet(name)
    puts \"hi #{name}\" if name != nil
    42
  end
end
";

    const TOML_FILE: &str = "\
# A crate.
[package]
name = \"clip\"
version = \"0.1.0\"
default-features = false

[[bin]]
path = 'src/main.rs'
opt-level = 3
released = 1979-05-27T07:32:00Z
serde = { version = \"1\", features = [\"derive\"] }
text = \"\"\"
two = lines\"\"\"
";

    /// A sample of every language, under one of the names a caller uses.
    const SAMPLES: &[(&str, &str)] = &[
        ("rust", RUST),
        ("python", PYTHON),
        ("js", JAVASCRIPT),
        ("ts", TYPESCRIPT),
        ("json", JSON),
        ("html", HTML),
        ("css", CSS),
        ("xml", XML),
        ("c", C),
        ("cpp", CPP),
        ("csharp", CSHARP),
        ("java", JAVA),
        ("go", GO),
        ("sql", SQL),
        ("sh", SHELL_SCRIPT),
        ("yaml", YAML),
        ("markdown", MARKDOWN),
        ("php", PHP_PAGE),
        ("php", PHP_SNIPPET),
        ("ruby", RUBY),
        ("toml", TOML_FILE),
    ];

    /// Texts that have tripped up line handling or grammars before.
    const ODD_TEXTS: &[&str] = &[
        "",
        "\n",
        "\n\n\n",
        "\r\n",
        "one\r\ntwo\r\n",
        "no line end",
        "bare carriage return\r",
        "a\rb\nc",
        "\ttabs\t\tinside\t\n\t\n",
        "let снег = \"❄ зима\"; // 日本語 🙂\n",
        "\u{feff}fn bom() {}\n",
        "nul \0 byte\n",
        "'unclosed string\n\"another\n/* unclosed comment\n",
        "}}}])) <<<EOF ?> */ --> ''' \"\"\" ${ #{ <?php <% %>\n",
        "<script><style><![CDATA[ </notclosed\n",
        "\\\\\\ \\u{ \\x \\\n",
    ];

    /// The class of `token` where it first occurs in `text`.
    fn class_at(text: &str, language: &str, token: &str) -> &'static str {
        let lines = highlight(text, language);
        for (line, spans) in text.lines().zip(&lines) {
            let Some(start) = line.find(token) else {
                continue;
            };
            let mut offset = 0;
            for span in spans {
                let end = offset + span.text.len();
                if offset <= start && start + token.len() <= end {
                    return span.class;
                }
                offset = end;
            }
            panic!("`{token}` is split between spans: {spans:?}");
        }
        panic!("`{token}` does not occur in the text");
    }

    fn classes(lines: &[Vec<Span>]) -> BTreeSet<&'static str> {
        lines.iter().flatten().map(|span| span.class).collect()
    }

    fn is_plain(lines: &[Vec<Span>]) -> bool {
        classes(lines).iter().all(|class| class.is_empty())
    }

    /// Every sample and odd text in every language, with the name it is
    /// highlighted under.
    fn all_inputs() -> Vec<(&'static str, &'static str)> {
        let languages = LANGUAGES
            .iter()
            .flat_map(|(_, names)| names.iter().copied())
            .chain(["", "klingon"]);
        let mut inputs = SAMPLES.to_vec();
        for language in languages {
            inputs.extend(ODD_TEXTS.iter().map(|text| (language, *text)));
            // A text in the wrong language must not confuse anything either.
            inputs.push((language, RUST));
            inputs.push((language, HTML));
        }
        inputs
    }

    fn rust_lines(count: usize) -> String {
        let mut text = String::new();
        for index in 0..count {
            writeln!(
                text,
                "    let value_{index} = compute({index}, \"text\"); // note"
            )
            .unwrap();
        }
        text
    }

    fn asset_path() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/syntaxes.bin")
    }

    #[test]
    fn a_keyword_and_a_string_get_their_classes() {
        assert_eq!(class_at(RUST, "rust", "fn"), KEYWORD);
        assert_eq!(class_at(RUST, "rust", "pub"), KEYWORD);
        assert_eq!(class_at(RUST, "rust", "let"), KEYWORD);
        assert_eq!(class_at(RUST, "rust", "return"), KEYWORD);
        assert_eq!(class_at(RUST, "rust", "\"sum: "), STRING);
    }

    #[test]
    fn the_other_tokens_of_rust_get_their_classes() {
        assert_eq!(class_at(RUST, "rust", "// Adds two numbers."), COMMENT);
        assert_eq!(class_at(RUST, "rust", "add"), FUNCTION);
        assert_eq!(class_at(RUST, "rust", "println!"), FUNCTION);
        assert_eq!(class_at(RUST, "rust", "u32"), TYPE);
        assert_eq!(class_at(RUST, "rust", "Point"), TYPE);
        assert_eq!(class_at(RUST, "rust", "42"), NUMBER);
        assert_eq!(class_at(RUST, "rust", "+"), OPERATOR);
        assert_eq!(class_at(RUST, "rust", ";"), PUNCTUATION);
        assert_eq!(class_at(RUST, "rust", " total "), PLAIN);
    }

    #[test]
    fn python_tokens_get_their_classes() {
        assert_eq!(class_at(PYTHON, "python", "# Greets a person."), COMMENT);
        assert_eq!(class_at(PYTHON, "python", "import"), KEYWORD);
        assert_eq!(class_at(PYTHON, "python", "class"), KEYWORD);
        assert_eq!(class_at(PYTHON, "python", "def"), KEYWORD);
        assert_eq!(class_at(PYTHON, "python", "Greeter"), TYPE);
        assert_eq!(class_at(PYTHON, "python", "Base"), TYPE);
        assert_eq!(class_at(PYTHON, "python", "greet"), FUNCTION);
        assert_eq!(class_at(PYTHON, "python", "self"), VARIABLE);
        assert_eq!(class_at(PYTHON, "python", "None"), CONSTANT);
        assert_eq!(class_at(PYTHON, "python", "'nobody'"), STRING);
        assert_eq!(class_at(PYTHON, "python", "f\"hello "), STRING);
        assert_eq!(class_at(PYTHON, "python", "3"), NUMBER);
        assert_eq!(class_at(PYTHON, "python", "*"), OPERATOR);
    }

    #[test]
    fn an_operator_spelled_as_a_word_is_a_keyword() {
        assert_eq!(class_at(PYTHON, "python", "and"), KEYWORD);
        assert_eq!(class_at(PYTHON, "python", "not"), KEYWORD);
        assert_eq!(class_at(JAVASCRIPT, "js", "typeof"), KEYWORD);
    }

    #[test]
    fn javascript_tokens_get_their_classes() {
        assert_eq!(class_at(JAVASCRIPT, "js", "// Adds two numbers."), COMMENT);
        assert_eq!(class_at(JAVASCRIPT, "js", "const"), KEYWORD);
        assert_eq!(class_at(JAVASCRIPT, "js", "function"), KEYWORD);
        assert_eq!(class_at(JAVASCRIPT, "js", "return"), KEYWORD);
        assert_eq!(class_at(JAVASCRIPT, "js", "extends"), KEYWORD);
        assert_eq!(class_at(JAVASCRIPT, "js", "add"), FUNCTION);
        assert_eq!(class_at(JAVASCRIPT, "js", "Shape"), TYPE);
        assert_eq!(class_at(JAVASCRIPT, "js", "limit"), VARIABLE);
        assert_eq!(class_at(JAVASCRIPT, "js", "42"), NUMBER);
        assert_eq!(class_at(JAVASCRIPT, "js", "'hi'"), STRING);
        assert_eq!(class_at(JAVASCRIPT, "js", "=>"), OPERATOR);
        assert_eq!(class_at(JAVASCRIPT, "js", ";"), PUNCTUATION);
    }

    #[test]
    fn typescript_is_read_with_the_javascript_grammar() {
        for language in ["ts", "tsx", "typescript"] {
            assert_eq!(class_at(TYPESCRIPT, language, "const"), KEYWORD);
            assert_eq!(class_at(TYPESCRIPT, language, "return"), KEYWORD);
            assert_eq!(class_at(TYPESCRIPT, language, "sqrt"), FUNCTION);
            assert_eq!(class_at(TYPESCRIPT, language, "'origin'"), STRING);
            assert_eq!(class_at(TYPESCRIPT, language, "// A point"), COMMENT);
        }
    }

    #[test]
    fn json_keys_and_values_get_different_classes() {
        assert_eq!(class_at(JSON, "json", "\"name\""), ATTRIBUTE);
        assert_eq!(class_at(JSON, "json", "\"tags\""), ATTRIBUTE);
        assert_eq!(class_at(JSON, "json", "\"clip\""), STRING);
        assert_eq!(class_at(JSON, "json", "\"a\""), STRING);
        assert_eq!(class_at(JSON, "json", "3"), NUMBER);
        assert_eq!(class_at(JSON, "json", "true"), CONSTANT);
        assert_eq!(class_at(JSON, "json", "null"), CONSTANT);
        assert_eq!(class_at(JSON, "json", "{"), PUNCTUATION);
        assert_eq!(class_at(JSON, "json", ":"), PUNCTUATION);
    }

    #[test]
    fn html_tags_and_attributes_get_their_classes() {
        assert_eq!(class_at(HTML, "html", "DOCTYPE"), TAG);
        assert_eq!(class_at(HTML, "html", "head"), TAG);
        assert_eq!(class_at(HTML, "html", "lang"), ATTRIBUTE);
        assert_eq!(class_at(HTML, "html", "\"en\""), STRING);
        assert_eq!(class_at(HTML, "html", "<!-- The page. -->"), COMMENT);
        assert_eq!(class_at(HTML, "html", "<"), PUNCTUATION);
        assert_eq!(class_at(HTML, "html", "Hi "), PLAIN);
        assert_eq!(class_at(HTML, "html", "&amp;"), CONSTANT);
    }

    #[test]
    fn styles_and_scripts_inside_html_are_highlighted_too() {
        assert_eq!(class_at(HTML, "html", "color"), ATTRIBUTE);
        assert_eq!(class_at(HTML, "html", "red"), CONSTANT);
        assert_eq!(class_at(HTML, "html", "var"), KEYWORD);
        assert_eq!(class_at(HTML, "html", "42"), NUMBER);
    }

    #[test]
    fn sql_tokens_get_their_classes() {
        assert_eq!(class_at(SQL, "sql", "-- The busiest users."), COMMENT);
        assert_eq!(class_at(SQL, "sql", "SELECT"), KEYWORD);
        assert_eq!(class_at(SQL, "sql", "WHERE"), KEYWORD);
        assert_eq!(class_at(SQL, "sql", "AND"), KEYWORD);
        assert_eq!(class_at(SQL, "sql", "COUNT"), FUNCTION);
        assert_eq!(class_at(SQL, "sql", "'Oslo'"), STRING);
        assert_eq!(class_at(SQL, "sql", "42"), NUMBER);
        assert_eq!(class_at(SQL, "sql", ">"), OPERATOR);
    }

    #[test]
    fn css_yaml_and_toml_tokens_get_their_classes() {
        assert_eq!(class_at(CSS, "css", "/* The page. */"), COMMENT);
        assert_eq!(class_at(CSS, "css", ".card"), ATTRIBUTE);
        assert_eq!(class_at(CSS, "css", "color"), ATTRIBUTE);
        assert_eq!(class_at(CSS, "css", "#fff"), CONSTANT);
        assert_eq!(class_at(CSS, "css", "@media"), KEYWORD);

        assert_eq!(class_at(YAML, "yaml", "# The settings."), COMMENT);
        assert_eq!(class_at(YAML, "yaml", "name"), TAG);
        assert_eq!(class_at(YAML, "yaml", "clip"), STRING);
        assert_eq!(class_at(YAML, "yaml", "3"), NUMBER);
        assert_eq!(class_at(YAML, "yaml", "true"), CONSTANT);

        assert_eq!(class_at(TOML_FILE, "toml", "# A crate."), COMMENT);
        assert_eq!(class_at(TOML_FILE, "toml", "package"), TYPE);
        assert_eq!(class_at(TOML_FILE, "toml", "bin"), TYPE);
        assert_eq!(class_at(TOML_FILE, "toml", "name"), TAG);
        assert_eq!(class_at(TOML_FILE, "toml", "default-features"), TAG);
        assert_eq!(class_at(TOML_FILE, "toml", "\"clip\""), STRING);
        assert_eq!(class_at(TOML_FILE, "toml", "'src/main.rs'"), STRING);
        assert_eq!(class_at(TOML_FILE, "toml", "false"), CONSTANT);
        assert_eq!(class_at(TOML_FILE, "toml", "3"), NUMBER);
        assert_eq!(
            class_at(TOML_FILE, "toml", "1979-05-27T07:32:00Z"),
            CONSTANT
        );
        assert_eq!(class_at(TOML_FILE, "toml", "features"), TAG);
        assert_eq!(class_at(TOML_FILE, "toml", "\"derive\""), STRING);
        assert_eq!(class_at(TOML_FILE, "toml", "two = lines\"\"\""), STRING);
    }

    #[test]
    fn a_word_under_storage_type_is_a_keyword_or_a_type() {
        assert_eq!(class_at(C, "c", "int"), TYPE);
        assert_eq!(class_at(C, "c", "char"), TYPE);
        assert_eq!(class_at(C, "c", "const"), KEYWORD);
        assert_eq!(class_at(GO, "go", "func"), KEYWORD);
        assert_eq!(class_at(GO, "go", "int"), TYPE);
        assert_eq!(class_at(CPP, "cpp", "class"), KEYWORD);
        assert_eq!(class_at(CPP, "cpp", "double"), TYPE);
        assert_eq!(class_at(JAVA, "java", "int"), TYPE);
        assert_eq!(class_at(CSHARP, "csharp", "void"), TYPE);
    }

    #[test]
    fn php_is_highlighted_with_and_without_its_opening_tag() {
        for text in [PHP_PAGE, PHP_SNIPPET] {
            assert_eq!(class_at(text, "php", "function"), KEYWORD);
            assert_eq!(class_at(text, "php", "greet"), FUNCTION);
            assert_eq!(class_at(text, "php", "$name"), VARIABLE);
            assert_eq!(class_at(text, "php", "'Ann'"), STRING);
            assert_eq!(class_at(text, "php", "42"), NUMBER);
        }
        // Outside the tags a PHP file is HTML.
        let paragraph = Span {
            class: TAG,
            text: "p".to_owned(),
        };
        assert!(highlight(PHP_PAGE, "php")[5].contains(&paragraph));
    }

    #[test]
    fn every_language_name_leads_to_colours() {
        for (syntax, names) in LANGUAGES {
            let (_, sample) = SAMPLES
                .iter()
                .find(|(language, _)| names.contains(language))
                .unwrap_or_else(|| panic!("there is no sample for {syntax}"));
            for name in *names {
                let found = classes(&highlight(sample, name));
                assert!(found.len() >= 4, "{name} gives only {found:?}");
                assert_eq!(
                    highlight(sample, &name.to_uppercase()),
                    highlight(sample, name)
                );
            }
        }
    }

    #[test]
    fn an_unknown_language_is_plain_text() {
        for language in ["", "klingon", "plain", "text"] {
            let lines = highlight(RUST, language);
            assert!(is_plain(&lines), "{language}");
            assert_eq!(
                lines[1],
                plain("pub fn add(left: u32, right: u32) -> u32 {")
            );
        }
    }

    #[test]
    fn the_first_line_tells_the_language_when_the_name_does_not() {
        let python = "#!/usr/bin/env python3\ndef main(): pass\n";
        assert_eq!(class_at(python, "", "def"), KEYWORD);
        assert_eq!(class_at(python, "klingon", "main"), FUNCTION);

        assert_eq!(class_at(SHELL_SCRIPT, "", "if"), KEYWORD);
        assert_eq!(class_at(XML, "", "to"), TAG);
        assert_eq!(class_at(HTML, "", "lang"), ATTRIBUTE);
        assert_eq!(class_at(PHP_PAGE, "", "function"), KEYWORD);

        // A name that is known wins over the first line.
        assert_eq!(highlight(SHELL_SCRIPT, ""), highlight(SHELL_SCRIPT, "sh"));
        assert_ne!(
            highlight(SHELL_SCRIPT, "ruby"),
            highlight(SHELL_SCRIPT, "sh")
        );
    }

    #[test]
    fn the_spans_of_a_line_add_up_to_the_line() {
        for (language, text) in all_inputs() {
            let lines = highlight(text, language);
            let joined: Vec<String> = lines
                .iter()
                .map(|spans| spans.iter().map(|span| span.text.as_str()).collect())
                .collect();
            let expected: Vec<&str> = text.lines().collect();
            assert_eq!(joined, expected, "{language}: {text:?}");
        }
    }

    #[test]
    fn there_is_one_result_for_every_line() {
        assert_eq!(highlight("", "rust"), Vec::<Vec<Span>>::new());
        assert_eq!(highlight("\n", "rust"), vec![vec![]]);
        assert_eq!(highlight("let a;", "rust").len(), 1);
        assert_eq!(highlight("let a;\n", "rust").len(), 1);
        assert_eq!(highlight("let a;\n\n", "rust").len(), 2);
        assert_eq!(highlight("let a;\nlet b;", "rust").len(), 2);
        assert_eq!(highlight("let a;\r\nlet b;\r\n", "rust").len(), 2);
        assert_eq!(highlight("\n\n\nlet a;", "").len(), 4);
    }

    #[test]
    fn a_line_end_is_not_part_of_the_spans() {
        let unix = highlight("let a = 1;\nlet b = 2;\n", "rust");
        let windows = highlight("let a = 1;\r\nlet b = 2;\r\n", "rust");
        assert_eq!(unix, windows);
        assert_eq!(unix[0].last().map(|span| span.text.as_str()), Some(";"));
    }

    #[test]
    fn neighbouring_spans_differ_in_class_and_none_is_empty() {
        for (language, text) in all_inputs() {
            for spans in highlight(text, language) {
                assert!(spans.iter().all(|span| !span.text.is_empty()), "{spans:?}");
                assert!(
                    spans.windows(2).all(|pair| pair[0].class != pair[1].class),
                    "{spans:?}"
                );
            }
        }
        // The slashes and the words of a comment are separate tokens.
        assert_eq!(
            highlight("// one two three", "rust"),
            vec![vec![Span {
                class: COMMENT,
                text: "// one two three".to_owned()
            }]]
        );
    }

    #[test]
    fn every_class_is_in_the_vocabulary() {
        let mut seen = BTreeSet::new();
        for (language, text) in all_inputs() {
            seen.extend(classes(&highlight(text, language)));
        }
        for class in &seen {
            assert!(CLASSES.contains(class), "`{class}` is not in CLASSES");
        }
        // The samples are broad enough to show the whole vocabulary.
        for class in CLASSES {
            assert!(seen.contains(class), "no sample has the class `{class}`");
        }
    }

    #[test]
    fn only_the_first_two_thousand_lines_are_highlighted() {
        let text = rust_lines(3000);
        let lines = highlight(&text, "rust");
        assert_eq!(lines.len(), 3000);
        assert!(lines[..MAX_LINES].iter().all(|spans| spans.len() > 5));
        assert_eq!(class_at(&text, "rust", "let"), KEYWORD);
        assert!(is_plain(&lines[MAX_LINES..]));
        assert!(lines[MAX_LINES..].iter().all(|spans| spans.len() == 1));
    }

    #[test]
    fn text_past_the_size_limit_is_plain() {
        // 1000 lines of 400 bytes: the limit of 256 KiB falls into line 656.
        let line = format!("let a = \"{}\";\n", "x".repeat(388));
        assert_eq!(line.len(), 400);
        let text = line.repeat(1000);
        let lines = highlight(&text, "rust");
        let highlighted = MAX_BYTES / line.len();
        assert_eq!(lines.len(), 1000);
        assert!(lines[..highlighted].iter().all(|spans| spans.len() > 3));
        assert!(is_plain(&lines[highlighted..]));
    }

    #[test]
    fn a_very_long_line_is_plain_and_the_next_one_is_not() {
        let long = format!("let a = [{}];", "1, ".repeat(1000));
        let text = format!("let before = 1;\n{long}\nlet after = 2;\n");
        let lines = highlight(&text, "rust");
        assert_eq!(lines[1], plain(&long));
        assert!(!is_plain(&lines[..1]));
        assert!(!is_plain(&lines[2..]));

        // The limit counts characters, not bytes.
        let cyrillic = format!("// {}", "ж".repeat(MAX_LINE_CHARS - 3));
        assert_eq!(highlight(&cyrillic, "rust")[0][0].class, COMMENT);
        let longer = format!("{cyrillic}ж");
        assert_eq!(highlight(&longer, "rust")[0][0].class, PLAIN);
    }

    #[test]
    fn odd_texts_do_not_panic_in_any_language() {
        let nested = "([{<".repeat(300);
        let quotes = "\"'`".repeat(300);
        for (_, names) in LANGUAGES {
            for text in [nested.as_str(), quotes.as_str()] {
                assert_eq!(highlight(text, names[0]).len(), 1);
            }
        }
        for (language, text) in all_inputs() {
            assert_eq!(highlight(text, language).len(), text.lines().count());
        }
    }

    #[test]
    fn the_cache_returns_the_same_result_for_the_same_key() {
        let cache = Highlighter::new(4);
        let first = cache.lines("hash-1", RUST, "rust");
        let again = cache.lines("hash-1", RUST, "rust");
        assert!(Arc::ptr_eq(&first, &again));
        assert_eq!(*first, highlight(RUST, "rust"));
    }

    #[test]
    fn the_same_key_in_another_language_is_another_result() {
        let cache = Highlighter::new(4);
        let rust = cache.lines("hash-1", RUST, "rust");
        let plain = cache.lines("hash-1", RUST, "");
        assert!(!Arc::ptr_eq(&rust, &plain));
        assert!(is_plain(&plain));
        assert!(Arc::ptr_eq(&rust, &cache.lines("hash-1", RUST, "rust")));
    }

    #[test]
    fn the_cache_forgets_the_entry_used_longest_ago() {
        let cache = Highlighter::new(2);
        let first = cache.lines("hash-1", RUST, "rust");
        let second = cache.lines("hash-2", PYTHON, "python");
        // Using the first entry again makes the second one the oldest.
        assert!(Arc::ptr_eq(&first, &cache.lines("hash-1", RUST, "rust")));
        let third = cache.lines("hash-3", JSON, "json");

        assert!(Arc::ptr_eq(&first, &cache.lines("hash-1", RUST, "rust")));
        assert!(Arc::ptr_eq(&third, &cache.lines("hash-3", JSON, "json")));
        let second_again = cache.lines("hash-2", PYTHON, "python");
        assert!(!Arc::ptr_eq(&second, &second_again));
        assert_eq!(second, second_again);
    }

    #[test]
    fn a_cache_without_room_still_highlights() {
        let cache = Highlighter::new(0);
        let first = cache.lines("hash-1", RUST, "rust");
        let again = cache.lines("hash-1", RUST, "rust");
        assert!(!Arc::ptr_eq(&first, &again));
        assert_eq!(*first, highlight(RUST, "rust"));
    }

    #[test]
    fn five_hundred_lines_are_highlighted_quickly() {
        let text: String = RUST
            .lines()
            .cycle()
            .take(500)
            .flat_map(|line| [line, "\n"])
            .collect();
        // The first use of a language pays for reading its grammar and for
        // compiling its patterns.
        let start = Instant::now();
        highlight(RUST, "rust");
        let first = start.elapsed();

        let start = Instant::now();
        let lines = highlight(&text, "rust");
        let elapsed = start.elapsed();
        println!("500 lines of Rust: {elapsed:?} (first use of the grammar: {first:?})");
        assert_eq!(lines.len(), 500);
        // Around 10 ms; the bound is loose so a busy machine does not fail it.
        assert!(elapsed.as_millis() < 1000, "{elapsed:?}");
    }

    #[test]
    fn every_scope_prefix_of_the_rules_is_valid() {
        assert_eq!(rules().len(), RULES.len());
        let string = Scope::new("string.quoted.double.rust").unwrap();
        let begin = Scope::new("punctuation.definition.string.begin.rust").unwrap();
        let block = Scope::new("punctuation.section.block.begin.rust").unwrap();
        let unknown = Scope::new("meta.block.rust").unwrap();
        assert_eq!(rule_of(string), Some(Rule::Class(STRING)));
        assert_eq!(rule_of(begin), Some(Rule::Outer));
        assert_eq!(rule_of(block), Some(Rule::Class(PUNCTUATION)));
        assert_eq!(rule_of(unknown), None);
    }

    #[test]
    fn the_asset_holds_every_language() {
        let set = syntax_set();
        let syntaxes = LANGUAGES
            .iter()
            .map(|(syntax, _)| *syntax)
            .chain([PHP_SOURCE]);
        for syntax in syntaxes {
            assert!(
                set.find_syntax_by_name(syntax).is_some(),
                "assets/syntaxes.bin has no `{syntax}` syntax, or does not fit this version \
                 of syntect. Write it again with `{REGENERATE}`."
            );
        }
    }

    /// The patterns of a grammar that refer to another context.
    fn references(definition: &SyntaxDefinition) -> Vec<&ContextReference> {
        let mut found = Vec::new();
        for context in definition.contexts.values() {
            for pattern in &context.patterns {
                match pattern {
                    Pattern::Include(reference) => found.push(reference),
                    Pattern::Match(rule) => {
                        if let MatchOperation::Push(targets) | MatchOperation::Set(targets) =
                            &rule.operation
                        {
                            found.extend(targets);
                        }
                        found.extend(&rule.with_prototype);
                    }
                }
            }
        }
        found
    }

    /// A grammar without rules that takes up the place of `definition`.
    ///
    /// The grammars of syntect's default set are linked already: a reference
    /// to a context is the number of its grammar and of the context in it,
    /// and syntect offers no way to renumber. So a grammar that is left out
    /// keeps its place in the set, as a shell.
    ///
    /// With `tag` the shell keeps the contexts, emptied and marked with the
    /// number: resolving a reference against a set of such shells tells which
    /// grammar the reference leads to. (`clear_scopes` is the one field of a
    /// context that holds a number; nothing reads it in a set that is never
    /// parsed with.)
    fn shell(definition: &SyntaxDefinition, tag: Option<usize>) -> SyntaxDefinition {
        let contexts = match tag {
            Some(tag) => definition
                .contexts
                .keys()
                .map(|name| {
                    let mut context = Context::new(false);
                    context.clear_scopes = Some(ClearAmount::TopN(tag));
                    (name.clone(), context)
                })
                .collect(),
            None => HashMap::new(),
        };
        SyntaxDefinition {
            name: String::new(),
            file_extensions: Vec::new(),
            scope: definition.scope,
            first_line_match: None,
            hidden: true,
            variables: HashMap::new(),
            contexts,
        }
    }

    /// The grammars of `LANGUAGES` and the ones they embed (CSS inside HTML,
    /// regular expressions inside JavaScript), taken from syntect's default
    /// set, plus the TOML grammar.
    fn reduced_syntax_set() -> SyntaxSet {
        let definitions = SyntaxSet::load_defaults_newlines()
            .into_builder()
            .syntaxes()
            .to_vec();

        let mut tagged = SyntaxSetBuilder::new();
        for (index, definition) in definitions.iter().enumerate() {
            tagged.add(shell(definition, Some(index)));
        }
        let tagged = tagged.build();
        let embedded = |index: usize| -> Vec<usize> {
            references(&definitions[index])
                .into_iter()
                .filter_map(|reference| reference.resolve(&tagged).ok())
                .filter_map(|context| match context.clear_scopes {
                    Some(ClearAmount::TopN(tag)) => Some(tag),
                    _ => None,
                })
                .collect()
        };

        let mut kept = BTreeSet::new();
        let mut queue: Vec<usize> = LANGUAGES
            .iter()
            .map(|(syntax, _)| *syntax)
            .chain([PHP_SOURCE])
            .filter(|syntax| *syntax != TOML)
            .map(|syntax| {
                definitions
                    .iter()
                    .position(|definition| definition.name == syntax)
                    .unwrap_or_else(|| panic!("syntect's default set has no `{syntax}` syntax"))
            })
            .collect();
        while let Some(index) = queue.pop() {
            if kept.insert(index) {
                queue.extend(embedded(index));
            }
        }

        let mut builder = SyntaxSetBuilder::new();
        let last = kept.last().copied().unwrap_or_default();
        for (index, definition) in definitions.iter().enumerate().take(last + 1) {
            if kept.contains(&index) {
                check_patterns(definition);
                // Syntaxes are found by name here, and the variables were
                // spent when the grammar was read: both only take up room.
                builder.add(SyntaxDefinition {
                    file_extensions: Vec::new(),
                    variables: HashMap::new(),
                    ..definition.clone()
                });
            } else {
                builder.add(shell(definition, None));
            }
        }
        let toml = SyntaxDefinition::load_from_str(TOML_SYNTAX, true, None)
            .unwrap_or_else(|error| panic!("the TOML grammar is broken: {error}"));
        check_patterns(&toml);
        builder.add(SyntaxDefinition {
            file_extensions: Vec::new(),
            variables: HashMap::new(),
            ..toml
        });

        let set = builder.build();
        let unlinked = set.find_unlinked_contexts();
        assert!(unlinked.is_empty(), "{unlinked:#?}");
        for index in kept {
            for reference in references(&definitions[index]) {
                if matches!(reference, ContextReference::Direct { .. }) {
                    assert!(
                        reference.resolve(&set).is_ok(),
                        "{} refers to a grammar that was left out",
                        definitions[index].name
                    );
                }
            }
        }
        set
    }

    /// syntect compiles a pattern when it first needs it and panics when the
    /// regex engine refuses it, so every pattern is tried before it is
    /// shipped. A pattern that refers to the captures of another one is only
    /// complete while parsing and cannot be tried here.
    fn check_patterns(definition: &SyntaxDefinition) {
        let patterns = definition
            .contexts
            .values()
            .flat_map(|context| &context.patterns)
            .filter_map(|pattern| match pattern {
                Pattern::Match(rule) if !rule.has_captures => Some(rule.regex.regex_str()),
                _ => None,
            })
            .chain(definition.first_line_match.as_deref());
        for pattern in patterns {
            if let Some(error) = Regex::try_compile(pattern) {
                panic!(
                    "{}: the pattern {pattern:?} does not compile: {error}",
                    definition.name
                );
            }
        }
    }

    #[test]
    #[ignore = "writes assets/syntaxes.bin; see the top of the module"]
    fn regenerate_the_syntax_dump() {
        let set = reduced_syntax_set();
        let path = asset_path();
        fs::create_dir_all(path.parent().unwrap()).unwrap();

        // A dump comes in two forms. The grammars inside are compressed one by
        // one in both; the compressed form packs the whole file once more,
        // which makes it a little smaller and a little slower to read. Both
        // are measured here, and `syntax_set` reads the compressed one.
        let uncompressed = path.with_extension("uncompressed");
        dump_to_uncompressed_file(&set, &uncompressed).unwrap();
        let bytes = fs::read(&uncompressed).unwrap();
        fs::remove_file(&uncompressed).unwrap();
        let start = Instant::now();
        let loaded: SyntaxSet = from_uncompressed_data(&bytes).unwrap();
        println!(
            "uncompressed: {} bytes, loads in {:?}",
            bytes.len(),
            start.elapsed()
        );
        assert_eq!(loaded.syntaxes().len(), set.syntaxes().len());

        dump_to_file(&set, &path).unwrap();
        let bytes = fs::read(&path).unwrap();
        let start = Instant::now();
        let loaded: SyntaxSet = from_reader(&bytes[..]).unwrap();
        println!(
            "compressed:   {} bytes, loads in {:?}",
            bytes.len(),
            start.elapsed()
        );
        assert_eq!(loaded.syntaxes().len(), set.syntaxes().len());

        println!("wrote {} with the syntaxes", path.display());
        for syntax in set
            .syntaxes()
            .iter()
            .filter(|syntax| !syntax.name.is_empty())
        {
            println!("  {}", syntax.name);
        }
    }
}
