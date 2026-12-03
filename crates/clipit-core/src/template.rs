//! Snippet templates: text with `{variables}` that are filled in when the
//! snippet is pasted.
//!
//! - `{date}`, `{time}`, `{datetime}`: the moment of pasting. A format may
//!   follow a colon: `{date:%d.%m.%Y}`.
//! - `{clipboard}`: the text on the clipboard.
//! - `{uuid}`: a new random identifier.
//! - `{cursor}`: where the text cursor is left after pasting.
//! - `{any other name}`: a value the user is asked for; `{name=default}`
//!   offers a default.
//! - `{{name}}` writes `{name}` without filling it in.
//!
//! Braces that hold no variable are text, so code and JSON can be kept in a
//! snippet as they are.
//!
//! This crate has no clock and no clipboard: the caller hands the values in.

use std::collections::BTreeMap;
use std::fmt::Write;

use serde::Serialize;

const DATE_FORMAT: &str = "%Y-%m-%d";
const TIME_FORMAT: &str = "%H:%M";
const DATETIME_FORMAT: &str = "%Y-%m-%d %H:%M";
/// A name longer than this is not a variable: it is text in braces.
const MAX_NAME: usize = 64;

/// One piece of a template.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Segment {
    Text(String),
    /// `{date}`, `{time}` or `{datetime}` with the format to use.
    Moment(String),
    Clipboard,
    Uuid,
    Cursor,
    /// A value asked from the user.
    Custom {
        name: String,
        default: String,
    },
}

/// A value the user is asked for before a snippet is pasted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Variable {
    pub name: String,
    pub default: String,
}

/// A local date and time, as the caller's clock gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moment {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

/// Everything a template can ask for.
#[derive(Clone, Debug)]
pub struct Context {
    pub now: Moment,
    pub clipboard: String,
    pub uuid: String,
    /// Answers to the custom variables, by name.
    pub values: BTreeMap<String, String>,
}

/// A template with every variable filled in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rendered {
    pub text: String,
    /// How many characters from the end of the text the cursor belongs,
    /// when the template has `{cursor}`.
    pub cursor_back: Option<usize>,
}

impl Moment {
    /// Writes the moment with the usual `%` letters: `%Y %y %m %d %H %M %S`
    /// and `%%`. Anything else stays as written.
    pub fn format(&self, pattern: &str) -> String {
        let mut out = String::with_capacity(pattern.len() + 8);
        let mut chars = pattern.chars();
        while let Some(ch) = chars.next() {
            if ch != '%' {
                out.push(ch);
                continue;
            }
            let letter = chars.next();
            let number = match letter {
                Some('Y') => Some((self.year, 4)),
                Some('y') => Some((self.year.rem_euclid(100), 2)),
                Some('m') => Some((i32::from(self.month), 2)),
                Some('d') => Some((i32::from(self.day), 2)),
                Some('H') => Some((i32::from(self.hour), 2)),
                Some('M') => Some((i32::from(self.minute), 2)),
                Some('S') => Some((i32::from(self.second), 2)),
                _ => None,
            };
            if let Some((value, width)) = number {
                // Writing into a String cannot fail.
                let _ = write!(out, "{value:0width$}");
            } else {
                out.push('%');
                // `%%` is one percent sign; an unknown letter stays as written.
                out.extend(letter.filter(|other| *other != '%'));
            }
        }
        out
    }
}

/// A variable name is a short run of letters, digits, spaces, `_` and `-`
/// that starts with a letter: `{}` and `{ "json": 1 }` stay text.
fn is_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= MAX_NAME
        && name.starts_with(char::is_alphabetic)
        && name
            .chars()
            .all(|ch| ch.is_alphanumeric() || matches!(ch, ' ' | '_' | '-'))
}

/// What is between a pair of braces, when it is a variable. The name sits
/// tight against the braces: `{ x = 1 }` is code, not a variable.
fn variable(inner: &str) -> Option<Segment> {
    let (head, format) = match inner.split_once(':') {
        Some((head, format)) => (head, Some(format)),
        None => (inner, None),
    };
    let moment = |default: &str| Segment::Moment(format.unwrap_or(default).to_owned());
    match head {
        "date" => return Some(moment(DATE_FORMAT)),
        "time" => return Some(moment(TIME_FORMAT)),
        "datetime" => return Some(moment(DATETIME_FORMAT)),
        _ => {}
    }
    match inner {
        "clipboard" => return Some(Segment::Clipboard),
        "uuid" => return Some(Segment::Uuid),
        "cursor" => return Some(Segment::Cursor),
        _ => {}
    }
    let (name, default) = inner.split_once('=').unwrap_or((inner, ""));
    (name == name.trim() && is_name(name)).then(|| Segment::Custom {
        name: name.to_owned(),
        default: default.to_owned(),
    })
}

/// A variable in double braces is not filled in. Returns the length of what
/// is between the braces.
fn escaped(rest: &str) -> Option<usize> {
    let after = rest.strip_prefix("{{")?;
    let end = after.find(['{', '}', '\n'])?;
    (after[end..].starts_with("}}") && variable(&after[..end]).is_some()).then_some(end)
}

/// Takes a template apart. Braces that do not hold a variable stay text, so
/// code and JSON pasted into a snippet come out as they went in.
pub fn parse(template: &str) -> Vec<Segment> {
    let mut segments = Vec::new();
    let mut text = String::new();
    let mut rest = template;
    while let Some(ch) = rest.chars().next() {
        if let Some(end) = escaped(rest) {
            // `{{name}}`: the inner braces and the name, as text.
            text.push_str(&rest[1..end + 3]);
            rest = &rest[end + 4..];
        } else if ch == '{' {
            let inner_end = rest[1..].find(['{', '}', '\n']);
            let found = inner_end
                .filter(|end| rest.as_bytes()[end + 1] == b'}')
                .and_then(|end| variable(&rest[1..=end]).map(|segment| (segment, end)));
            if let Some((segment, end)) = found {
                if !text.is_empty() {
                    segments.push(Segment::Text(std::mem::take(&mut text)));
                }
                segments.push(segment);
                rest = &rest[end + 2..];
            } else {
                text.push('{');
                rest = &rest[1..];
            }
        } else {
            text.push(ch);
            rest = &rest[ch.len_utf8()..];
        }
    }
    if !text.is_empty() {
        segments.push(Segment::Text(text));
    }
    segments
}

/// The values the user has to give, in the order they first appear. A
/// default is taken from the first appearance that has one.
pub fn variables(template: &str) -> Vec<Variable> {
    let mut found: Vec<Variable> = Vec::new();
    for segment in parse(template) {
        let Segment::Custom { name, default } = segment else {
            continue;
        };
        match found.iter_mut().find(|known| known.name == name) {
            Some(known) => {
                if known.default.is_empty() {
                    known.default = default;
                }
            }
            None => found.push(Variable { name, default }),
        }
    }
    found
}

/// Fills a template in. A custom variable without an answer gets its
/// default; only the first `{cursor}` counts.
pub fn render(template: &str, context: &Context) -> Rendered {
    let defaults: BTreeMap<String, String> = variables(template)
        .into_iter()
        .map(|variable| (variable.name, variable.default))
        .collect();
    let mut text = String::new();
    let mut cursor_at = None;
    for segment in parse(template) {
        match segment {
            Segment::Text(piece) => text.push_str(&piece),
            Segment::Moment(format) => text.push_str(&context.now.format(&format)),
            Segment::Clipboard => text.push_str(&context.clipboard),
            Segment::Uuid => text.push_str(&context.uuid),
            Segment::Cursor => {
                if cursor_at.is_none() {
                    cursor_at = Some(text.chars().count());
                }
            }
            Segment::Custom { name, .. } => {
                let value = context
                    .values
                    .get(&name)
                    .or_else(|| defaults.get(&name))
                    .map_or("", String::as_str);
                text.push_str(value);
            }
        }
    }
    let cursor_back = cursor_at.map(|at| text.chars().count() - at);
    Rendered { text, cursor_back }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn context() -> Context {
        Context {
            now: Moment {
                year: 2026,
                month: 12,
                day: 3,
                hour: 9,
                minute: 5,
                second: 7,
            },
            clipboard: String::from("copied"),
            uuid: String::from("0b6f8d1e-uuid"),
            values: BTreeMap::new(),
        }
    }

    fn rendered(template: &str) -> String {
        render(template, &context()).text
    }

    #[test]
    fn the_moment_of_pasting_is_written_in_the_asked_format() {
        assert_eq!(rendered("{date}"), "2026-12-03");
        assert_eq!(rendered("{time}"), "09:05");
        assert_eq!(rendered("{datetime}"), "2026-12-03 09:05");
        assert_eq!(rendered("{date:%d.%m.%Y}"), "03.12.2026");
        assert_eq!(rendered("{time:%H:%M:%S}"), "09:05:07");
        assert_eq!(rendered("{date:%y %% %q %}"), "26 % %q %");
    }

    #[test]
    fn the_clipboard_and_a_new_identifier_are_put_in() {
        assert_eq!(
            rendered("re: {clipboard} #{uuid}"),
            "re: copied #0b6f8d1e-uuid"
        );
    }

    #[test]
    fn the_user_is_asked_for_every_other_name_once() {
        let template = "Dear {name}, {greeting=hello} {name}! {Имя клиента} {greeting}";
        assert_eq!(
            variables(template),
            vec![
                Variable {
                    name: String::from("name"),
                    default: String::new()
                },
                Variable {
                    name: String::from("greeting"),
                    default: String::from("hello")
                },
                Variable {
                    name: String::from("Имя клиента"),
                    default: String::new()
                },
            ]
        );
        let mut context = context();
        context
            .values
            .insert(String::from("name"), String::from("Ada"));
        assert_eq!(
            render(template, &context).text,
            "Dear Ada, hello Ada!  hello"
        );
    }

    #[test]
    fn the_cursor_is_left_where_the_template_says() {
        let result = render("<b>{cursor}</b>{cursor}", &context());
        assert_eq!(result.text, "<b></b>");
        assert_eq!(result.cursor_back, Some(4));
        assert_eq!(render("no cursor", &context()).cursor_back, None);
        assert_eq!(render("я{cursor}яя", &context()).cursor_back, Some(2));
    }

    #[test]
    fn braces_that_are_not_variables_stay_as_written() {
        for text in [
            "{ \"json\": 1 }",
            "fn main() { let x = 1; }",
            "{}",
            "{",
            "}",
            "{unclosed",
            "{two\nlines}",
            "{1st}",
            "a { b { c } }",
            "{a/b}",
            "{x = 1}",
            "{ padded }",
            "if x { if y { z }}",
            "format!(\"{{}}\")",
            "style={{ margin: 0 }}",
        ] {
            assert_eq!(rendered(text), text);
            assert!(variables(text).is_empty(), "{text}");
        }
        assert_eq!(rendered("{{date}} is {date}"), "{date} is 2026-12-03");
        assert_eq!(rendered("{{name=x}} {{{date}}}"), "{name=x} {{date}}");
    }

    /// Text made of the pieces a template is told apart by, so that braces
    /// meet names, signs and line breaks in every order.
    fn template_like() -> impl Strategy<Value = String> {
        let piece = prop_oneof![
            Just("{"),
            Just("}"),
            Just("{{"),
            Just("}}"),
            Just("\n"),
            Just("="),
            Just(":"),
            Just("%"),
            Just("%Y"),
            Just(" "),
            Just("date"),
            Just("time"),
            Just("datetime"),
            Just("clipboard"),
            Just("uuid"),
            Just("cursor"),
            Just("name"),
            Just("имя"),
            Just("1"),
            Just("é"),
            Just("😀"),
        ];
        prop::collection::vec(piece, 0..24).prop_map(|pieces| pieces.concat())
    }

    proptest! {
        /// Whatever is typed into a snippet, it is taken apart and filled in
        /// without a failure, and the cursor is left inside the result.
        #[test]
        fn any_text_is_a_template(template in prop_oneof![template_like(), any::<String>()]) {
            let segments = parse(&template);
            prop_assert!(segments.iter().all(|segment| *segment != Segment::Text(String::new())));
            let asked = variables(&template);
            let result = render(&template, &context());
            if let Some(back) = result.cursor_back {
                prop_assert!(back <= result.text.chars().count());
            }
            // Every name is asked for once.
            for (index, variable) in asked.iter().enumerate() {
                prop_assert!(asked[..index].iter().all(|known| known.name != variable.name));
            }
        }

        /// Text without an opening brace has no variables: it comes out as
        /// it went in.
        #[test]
        fn text_without_braces_is_left_alone(text in "[^{]*") {
            prop_assert_eq!(parse(&text).len(), usize::from(!text.is_empty()));
            prop_assert_eq!(render(&text, &context()).text, text);
        }

        /// A variable in double braces is written as it is, in single ones.
        #[test]
        fn doubled_braces_keep_a_variable_as_text(name in "[a-z][a-z0-9_-]{0,12}") {
            let template = format!("{{{{{name}}}}}");
            prop_assert_eq!(render(&template, &context()).text, format!("{{{name}}}"));
            prop_assert!(variables(&template).is_empty());
        }

        /// A date is written without a failure in any format.
        #[test]
        fn any_format_of_a_moment_is_written(pattern in any::<String>(), year in -9999_i32..=9999) {
            let moment = Moment { year, ..context().now };
            let written = moment.format(&pattern);
            if !pattern.contains('%') {
                prop_assert_eq!(written, pattern);
            }
        }
    }
}
