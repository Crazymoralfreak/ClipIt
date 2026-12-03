//! HTML as copied from a browser or an editor, turned into plain text and
//! into Markdown.
//!
//! This is not a browser: the reader walks tags and text in order and keeps
//! what a person would expect to see after pasting. Markup it does not know
//! is dropped, its text is kept.

/// One piece of an HTML fragment.
#[derive(Debug, PartialEq, Eq)]
enum Token<'a> {
    Text(&'a str),
    Open {
        name: String,
        attributes: Vec<(String, String)>,
    },
    Close(String),
}

/// Elements whose content is not text for a reader.
const HIDDEN: [&str; 5] = ["script", "style", "head", "title", "template"];
/// Elements that start on a line of their own.
const BLOCKS: [&str; 22] = [
    "p",
    "div",
    "section",
    "article",
    "header",
    "footer",
    "table",
    "tr",
    "ul",
    "ol",
    "li",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "pre",
    "blockquote",
    "figure",
    "dd",
    "dt",
];

fn tokens(html: &str) -> Vec<Token<'_>> {
    let mut out = Vec::new();
    let mut rest = html;
    while !rest.is_empty() {
        let Some(open) = rest.find('<') else {
            out.push(Token::Text(rest));
            break;
        };
        if open > 0 {
            out.push(Token::Text(&rest[..open]));
        }
        let tail = &rest[open..];
        if let Some(comment) = tail.strip_prefix("<!--") {
            rest = comment.find("-->").map_or("", |end| &comment[end + 3..]);
            continue;
        }
        let Some(end) = tag_end(tail) else {
            // An opening bracket that never closes is text, e.g. `a < b`.
            out.push(Token::Text(tail));
            break;
        };
        let inner = &tail[1..end];
        rest = &tail[end + 1..];
        if let Some(name) = inner.strip_prefix('/') {
            out.push(Token::Close(name.trim().to_ascii_lowercase()));
        } else if inner.starts_with(|first: char| first.is_ascii_alphabetic()) {
            let (name, attributes) = tag(inner.trim_end_matches('/'));
            out.push(Token::Open { name, attributes });
        } else if !inner.starts_with(['!', '?']) {
            // `<3` or `< b`: not a tag.
            out.push(Token::Text(&tail[..=end]));
        }
    }
    out
}

/// Where the tag that starts at the first byte ends; quotes may hold `>`.
fn tag_end(tag: &str) -> Option<usize> {
    let mut quote = None;
    for (index, ch) in tag.char_indices().skip(1) {
        if let Some(open) = quote {
            if ch == open {
                quote = None;
            }
        } else if ch == '"' || ch == '\'' {
            quote = Some(ch);
        } else if ch == '>' {
            return Some(index);
        }
    }
    None
}

fn tag(inner: &str) -> (String, Vec<(String, String)>) {
    let name_end = inner
        .find(|ch: char| ch.is_whitespace())
        .unwrap_or(inner.len());
    let name = inner[..name_end].to_ascii_lowercase();
    let mut attributes = Vec::new();
    let mut rest = inner[name_end..].trim_start();
    while !rest.is_empty() {
        let key_end = rest
            .find(|ch: char| ch == '=' || ch.is_whitespace())
            .unwrap_or(rest.len());
        let key = rest[..key_end].to_ascii_lowercase();
        rest = rest[key_end..].trim_start();
        let mut value = String::new();
        if let Some(after) = rest.strip_prefix('=') {
            let after = after.trim_start();
            if let Some(quote) = after.chars().next().filter(|ch| *ch == '"' || *ch == '\'') {
                let body = &after[1..];
                let close = body.find(quote).unwrap_or(body.len());
                value = unescape(&body[..close]);
                rest = body.get(close + 1..).unwrap_or("").trim_start();
            } else {
                let close = after
                    .find(|ch: char| ch.is_whitespace())
                    .unwrap_or(after.len());
                value = unescape(&after[..close]);
                rest = after[close..].trim_start();
            }
        }
        if key.is_empty() {
            // A stray character: skip it, or the loop would not move.
            let mut chars = rest.chars();
            chars.next();
            rest = chars.as_str();
        } else {
            attributes.push((key, value));
        }
    }
    (name, attributes)
}

fn attribute<'a>(attributes: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attributes
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

fn named_entity(name: &str) -> Option<&'static str> {
    Some(match name {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => "\u{a0}",
        "mdash" => "—",
        "ndash" => "–",
        "hellip" => "…",
        "laquo" => "«",
        "raquo" => "»",
        "lsquo" => "‘",
        "rsquo" => "’",
        "ldquo" => "“",
        "rdquo" => "”",
        "copy" => "©",
        "reg" => "®",
        "trade" => "™",
        "euro" => "€",
        "deg" => "°",
        "times" => "×",
        "middot" => "·",
        "bull" => "•",
        _ => return None,
    })
}

/// Replaces `&amp;`, `&#8212;` and the like with their characters.
pub fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        let tail = &rest[start + 1..];
        let decoded = tail.find(';').filter(|end| *end <= 10).and_then(|end| {
            let name = &tail[..end];
            let ch = if let Some(hex) = name.strip_prefix("#x").or_else(|| name.strip_prefix("#X"))
            {
                u32::from_str_radix(hex, 16)
                    .ok()
                    .and_then(char::from_u32)
                    .map(String::from)
            } else if let Some(decimal) = name.strip_prefix('#') {
                decimal
                    .parse::<u32>()
                    .ok()
                    .and_then(char::from_u32)
                    .map(String::from)
            } else {
                named_entity(name).map(str::to_owned)
            };
            ch.map(|ch| (ch, end))
        });
        if let Some((ch, end)) = decoded {
            out.push_str(&ch);
            rest = &tail[end + 1..];
        } else {
            out.push('&');
            rest = tail;
        }
    }
    out.push_str(rest);
    out
}

/// Text as an HTML fragment: special characters escaped, line ends as `<br>`.
pub fn from_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\r' => {}
            '\n' => out.push_str("<br>"),
            other => out.push(other),
        }
    }
    out
}

/// Collects the output of a reader: text with at most one blank line in a
/// row, no spaces at the ends of lines and none around the whole.
struct Page {
    out: String,
    /// Line ends owed before the next text.
    breaks: usize,
    /// Inside `<pre>` white space is kept as written.
    verbatim: usize,
    /// A space is owed before the next word.
    space: bool,
}

impl Page {
    fn new() -> Self {
        Self {
            out: String::new(),
            breaks: 0,
            verbatim: 0,
            space: false,
        }
    }

    /// Asks for the next text to start `count` lines below the current one.
    fn line(&mut self, count: usize) {
        if !self.out.is_empty() {
            self.breaks = self.breaks.max(count);
        }
        self.space = false;
    }

    fn flush(&mut self) {
        for _ in 0..self.breaks {
            self.out.push('\n');
        }
        self.breaks = 0;
    }

    /// Adds markup of the output format itself, e.g. `**` or `# `.
    fn raw(&mut self, text: &str) {
        self.flush();
        if self.space {
            self.out.push(' ');
            self.space = false;
        }
        self.out.push_str(text);
    }

    /// Adds text of the document.
    fn text(&mut self, text: &str) {
        if self.verbatim > 0 {
            self.flush();
            self.out.push_str(text);
            return;
        }
        for ch in text.chars() {
            if ch.is_whitespace() && ch != '\u{a0}' {
                self.space = !self.out.is_empty() && self.breaks == 0 && !self.out.ends_with('\n');
            } else {
                self.flush();
                if self.space {
                    self.out.push(' ');
                    self.space = false;
                }
                self.out.push(if ch == '\u{a0}' { ' ' } else { ch });
            }
        }
    }

    fn finish(self) -> String {
        self.out
            .lines()
            .map(str::trim_end)
            .collect::<Vec<_>>()
            .join("\n")
            .trim()
            .to_owned()
    }
}

/// The text of an HTML fragment as a person reads it: no tags, paragraphs and
/// list items on their own lines, a table row per line with tabs between cells.
pub fn to_text(html: &str) -> String {
    let mut page = Page::new();
    let mut hidden = 0_usize;
    let mut cell = false;
    for token in tokens(html) {
        match token {
            Token::Text(text) => {
                if hidden == 0 {
                    page.text(&unescape(text));
                }
            }
            Token::Open { name, .. } => {
                let name = name.as_str();
                if HIDDEN.contains(&name) {
                    hidden += 1;
                } else if name == "br" {
                    page.line(1);
                    page.flush();
                } else if name == "tr" {
                    page.line(1);
                    cell = false;
                } else if name == "td" || name == "th" {
                    if cell {
                        page.raw("\t");
                    }
                    cell = true;
                } else if name == "pre" {
                    page.line(1);
                    page.verbatim += 1;
                } else if BLOCKS.contains(&name) {
                    page.line(if name == "p" { 2 } else { 1 });
                }
            }
            Token::Close(name) => {
                let name = name.as_str();
                if HIDDEN.contains(&name) {
                    hidden = hidden.saturating_sub(1);
                } else if name == "pre" {
                    page.verbatim = page.verbatim.saturating_sub(1);
                    page.line(1);
                } else if BLOCKS.contains(&name) {
                    page.line(if name == "p" { 2 } else { 1 });
                }
            }
        }
    }
    page.finish()
}

/// What a list is counting.
enum List {
    Bullets,
    Numbers(u32),
}

/// An HTML fragment as Markdown: headings, emphasis, links, lists, quotes,
/// code and pictures keep their meaning; anything else keeps its text.
pub fn to_markdown(html: &str) -> String {
    let mut page = Page::new();
    let mut hidden = 0_usize;
    let mut lists: Vec<List> = Vec::new();
    let mut links: Vec<String> = Vec::new();
    let mut cell = false;
    for token in tokens(html) {
        match token {
            Token::Text(text) => {
                if hidden == 0 {
                    page.text(&unescape(text));
                }
            }
            Token::Open { name, attributes } => match name.as_str() {
                hidden_name if HIDDEN.contains(&hidden_name) => hidden += 1,
                "br" => {
                    page.line(1);
                    page.flush();
                }
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    let level = usize::from(name.as_bytes()[1] - b'0');
                    page.line(2);
                    page.raw(&format!("{} ", "#".repeat(level)));
                }
                "strong" | "b" => page.raw("**"),
                "em" | "i" => page.raw("*"),
                "s" | "del" | "strike" => page.raw("~~"),
                "code" if page.verbatim == 0 => page.raw("`"),
                "pre" => {
                    page.line(2);
                    page.raw("```\n");
                    page.verbatim += 1;
                }
                "a" => {
                    links.push(
                        attribute(&attributes, "href")
                            .unwrap_or_default()
                            .to_owned(),
                    );
                    page.raw("[");
                }
                "img" => {
                    let alt = attribute(&attributes, "alt").unwrap_or_default();
                    let source = attribute(&attributes, "src").unwrap_or_default();
                    page.raw(&format!("![{alt}]({source})"));
                }
                "hr" => {
                    page.line(2);
                    page.raw("---");
                    page.line(2);
                }
                "blockquote" => {
                    page.line(2);
                    page.raw("> ");
                }
                "ul" => {
                    page.line(if lists.is_empty() { 2 } else { 1 });
                    lists.push(List::Bullets);
                }
                "ol" => {
                    page.line(if lists.is_empty() { 2 } else { 1 });
                    lists.push(List::Numbers(1));
                }
                "li" => {
                    page.line(1);
                    let indent = "  ".repeat(lists.len().saturating_sub(1));
                    let mark = match lists.last_mut() {
                        Some(List::Numbers(next)) => {
                            let mark = format!("{next}. ");
                            *next += 1;
                            mark
                        }
                        _ => String::from("- "),
                    };
                    page.raw(&format!("{indent}{mark}"));
                }
                "tr" => {
                    page.line(1);
                    cell = false;
                }
                "td" | "th" => {
                    if cell {
                        page.raw(" | ");
                    }
                    cell = true;
                }
                "p" => page.line(2),
                block if BLOCKS.contains(&block) => page.line(1),
                _ => {}
            },
            Token::Close(name) => match name.as_str() {
                hidden_name if HIDDEN.contains(&hidden_name) => hidden = hidden.saturating_sub(1),
                "strong" | "b" => page.raw("**"),
                "em" | "i" => page.raw("*"),
                "s" | "del" | "strike" => page.raw("~~"),
                "code" if page.verbatim == 0 => page.raw("`"),
                "pre" => {
                    page.verbatim = page.verbatim.saturating_sub(1);
                    if !page.out.ends_with('\n') {
                        page.raw("\n");
                    }
                    page.raw("```");
                    page.line(2);
                }
                "a" => {
                    let address = links.pop().unwrap_or_default();
                    page.raw(&format!("]({address})"));
                }
                "ul" | "ol" => {
                    lists.pop();
                    page.line(if lists.is_empty() { 2 } else { 1 });
                }
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "p" | "blockquote" => page.line(2),
                block if BLOCKS.contains(&block) => page.line(1),
                _ => {}
            },
        }
    }
    page.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_keeps_the_words_and_drops_the_markup() {
        assert_eq!(to_text("<b>bold</b> and <i>italic</i>"), "bold and italic");
        assert_eq!(to_text("<p>one</p><p>two</p>"), "one\n\ntwo");
        assert_eq!(to_text("a<br>b<br/>c"), "a\nb\nc");
        assert_eq!(to_text("<ul><li>x</li><li>y</li></ul>"), "x\ny");
        assert_eq!(
            to_text("<table><tr><td>1</td><td>2</td></tr><tr><td>3</td><td>4</td></tr></table>"),
            "1\t2\n3\t4"
        );
        assert_eq!(to_text("  spaced \n\n  out  "), "spaced out");
        assert_eq!(to_text("<pre>a\n  b</pre>"), "a\n  b");
    }

    #[test]
    fn what_a_reader_does_not_see_is_left_out() {
        assert_eq!(
            to_text("<style>p{}</style><script>alert(1)</script><p>seen</p><!-- note -->"),
            "seen"
        );
    }

    #[test]
    fn entities_become_characters() {
        assert_eq!(
            unescape("a &amp; b &lt;c&gt; &#1071; &#x44F; &nbsp;"),
            "a & b <c> Я я \u{a0}"
        );
        assert_eq!(
            unescape("AT&T & &unknown; &#xZZ;"),
            "AT&T & &unknown; &#xZZ;"
        );
        assert_eq!(to_text("x&nbsp;y &mdash; z"), "x y — z");
    }

    #[test]
    fn text_goes_into_html_and_back() {
        let text = "a < b & \"c\"\nsecond";
        assert_eq!(from_text(text), "a &lt; b &amp; &quot;c&quot;<br>second");
        assert_eq!(to_text(&from_text(text)), text);
    }

    #[test]
    fn markdown_keeps_the_meaning_of_the_markup() {
        assert_eq!(to_markdown("<h2>Title</h2><p>Text</p>"), "## Title\n\nText");
        assert_eq!(
            to_markdown("<strong>bold</strong> <em>soft</em> <code>x</code>"),
            "**bold** *soft* `x`"
        );
        assert_eq!(
            to_markdown("see <a href=\"https://a.b/?x=1&amp;y=2\">the page</a>"),
            "see [the page](https://a.b/?x=1&y=2)"
        );
        assert_eq!(
            to_markdown("<ul><li>one</li><li>two<ol><li>deep</li></ol></li></ul>"),
            "- one\n- two\n  1. deep"
        );
        assert_eq!(to_markdown("<ol><li>a</li><li>b</li></ol>"), "1. a\n2. b");
        assert_eq!(
            to_markdown("<pre><code>let x = 1;\nlet y = 2;</code></pre>"),
            "```\nlet x = 1;\nlet y = 2;\n```"
        );
        assert_eq!(
            to_markdown("<img alt='cat' src=cat.png>"),
            "![cat](cat.png)"
        );
        assert_eq!(to_markdown("<blockquote>said</blockquote>"), "> said");
    }

    #[test]
    fn broken_markup_does_not_break_the_reader() {
        for html in [
            "<",
            "<<<<",
            "<a",
            "<a href=",
            "<a href='x",
            "</",
            "</>",
            "a < b",
            "<3 you",
            "<!-- open",
            "<p attr attr2=1 =>x",
            "&",
            "&#;",
            "&#99999999999;",
            "<b><i>x</b></i>",
            "< p>x",
        ] {
            let _ = to_text(html);
            let _ = to_markdown(html);
        }
        assert_eq!(to_text("a < b"), "a < b");
        assert_eq!(to_text("<3 you"), "<3 you");
    }
}
