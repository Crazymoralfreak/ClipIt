//! What the history is organised with and worked on: tags, snippets,
//! scripts, action chains, the journal of actions and the choices of a list.

use serde::{Deserialize, Serialize};

use crate::entry::ContentKind;
use crate::transform::Transform;

/// A label the user gives to entries.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tag {
    pub id: i64,
    pub name: String,
    /// How many entries carry the tag.
    pub count: u32,
}

/// A text kept to be pasted again, with variables filled in on the way.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snippet {
    pub id: i64,
    pub name: String,
    pub body: String,
    pub tags: Vec<String>,
    pub uses: u32,
    pub created_at: i64,
    pub updated_at: i64,
}

/// A text transformation written by the user in Lua.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Script {
    pub id: i64,
    pub name: String,
    pub source: String,
    pub updated_at: i64,
}

/// One step of an action chain: a built-in transformation or a script.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Step {
    Script { script: i64 },
    Transform(Transform),
}

/// Steps applied one after another to a text before it is pasted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Action {
    pub id: i64,
    pub name: String,
    pub steps: Vec<Step>,
    pub updated_at: i64,
}

/// What happened, for the journal of actions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AuditKind {
    /// Something was copied in another program and kept.
    Copied,
    /// An entry was put back on the clipboard or pasted.
    Pasted,
    Deleted,
    HistoryCleared,
    ClipboardCleared,
    Exported,
    Imported,
    IncognitoOn,
    IncognitoOff,
}

impl AuditKind {
    pub const ALL: [AuditKind; 9] = [
        AuditKind::Copied,
        AuditKind::Pasted,
        AuditKind::Deleted,
        AuditKind::HistoryCleared,
        AuditKind::ClipboardCleared,
        AuditKind::Exported,
        AuditKind::Imported,
        AuditKind::IncognitoOn,
        AuditKind::IncognitoOff,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Copied => "copied",
            Self::Pasted => "pasted",
            Self::Deleted => "deleted",
            Self::HistoryCleared => "historyCleared",
            Self::ClipboardCleared => "clipboardCleared",
            Self::Exported => "exported",
            Self::Imported => "imported",
            Self::IncognitoOn => "incognitoOn",
            Self::IncognitoOff => "incognitoOff",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == text)
    }
}

/// One line of the journal of actions. The content of a secret is never
/// part of it: such a line has an empty `preview`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditEvent {
    pub id: i64,
    /// Unix milliseconds.
    pub at: i64,
    pub kind: AuditKind,
    /// The kind of the entry, when the action was about one entry.
    pub content: Option<ContentKind>,
    /// The first characters of the entry; empty for a secret.
    pub preview: String,
    /// The program copied from or pasted into, when known.
    pub app: String,
    pub size_bytes: u64,
    pub secret: bool,
    /// How many entries the action touched.
    pub count: u32,
}

/// An action to be written into the journal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewAuditEvent {
    pub kind: AuditKind,
    pub content: Option<ContentKind>,
    pub preview: String,
    pub app: String,
    pub size_bytes: u64,
    pub secret: bool,
    pub count: u32,
}

impl NewAuditEvent {
    /// An action that is not about one entry.
    pub fn of(kind: AuditKind, count: u32) -> Self {
        Self {
            kind,
            content: None,
            preview: String::new(),
            app: String::new(),
            size_bytes: 0,
            secret: false,
            count,
        }
    }
}

/// The form an entry is pasted in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PasteAs {
    /// As it was copied: with formatting when the entry has it.
    #[default]
    Original,
    /// Text only. A list of files becomes the text of their paths.
    Plain,
    /// The formatting written as Markdown.
    Markdown,
    /// The HTML source as text.
    Html,
}

impl PasteAs {
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "original" | "rich" => Self::Original,
            "plain" => Self::Plain,
            "markdown" => Self::Markdown,
            "html" => Self::Html,
            _ => return None,
        })
    }
}

/// The order of a list of entries. Pinned entries come first in every order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Sort {
    /// The last used first.
    #[default]
    Recent,
    /// The most used first.
    Frequent,
    /// The largest first.
    Largest,
}

impl Sort {
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "recent" | "date" => Self::Recent,
            "frequent" | "uses" => Self::Frequent,
            "largest" | "size" => Self::Largest,
            _ => return None,
        })
    }
}

/// How the text of a search is understood.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SearchMode {
    /// Whole words and their beginnings, through the index.
    #[default]
    Words,
    /// Letters in order, not side by side, ranked by closeness.
    Fuzzy,
    /// A regular expression.
    Regex,
}

impl SearchMode {
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "words" => Self::Words,
            "fuzzy" => Self::Fuzzy,
            "regex" => Self::Regex,
            _ => return None,
        })
    }
}

/// A tag name as it is kept: trimmed, without the characters that separate
/// tags in a list, at most 40 characters. `None` when nothing is left.
pub fn tag_name(raw: &str) -> Option<String> {
    let name: String = raw
        .chars()
        .filter(|ch| !ch.is_control() && *ch != ',')
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let name: String = name.trim_start_matches('#').chars().take(40).collect();
    let name = name.trim().to_owned();
    (!name.is_empty()).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_is_written_as_a_transformation_or_as_a_script() {
        let steps = vec![
            Step::Transform(Transform::Upper),
            Step::Script { script: 7 },
            Step::Transform(Transform::RegexReplace {
                pattern: String::from("a"),
                replacement: String::from("b"),
            }),
        ];
        let written = serde_json::to_string(&steps).unwrap();
        assert_eq!(
            written,
            r#"[{"kind":"upper"},{"script":7},{"kind":"regexReplace","pattern":"a","replacement":"b"}]"#
        );
        assert_eq!(serde_json::from_str::<Vec<Step>>(&written).unwrap(), steps);
        assert!(serde_json::from_str::<Step>(r#"{"kind":"nope"}"#).is_err());
    }

    #[test]
    fn names_of_choices_round_trip() {
        for kind in AuditKind::ALL {
            assert_eq!(AuditKind::parse(kind.as_str()), Some(kind));
            assert_eq!(
                serde_json::to_string(&kind).unwrap(),
                format!("\"{}\"", kind.as_str())
            );
        }
        assert_eq!(AuditKind::parse("nope"), None);
        assert_eq!(PasteAs::parse("markdown"), Some(PasteAs::Markdown));
        assert_eq!(PasteAs::parse("rich"), Some(PasteAs::Original));
        assert_eq!(PasteAs::parse("nope"), None);
        assert_eq!(Sort::parse("size"), Some(Sort::Largest));
        assert_eq!(Sort::parse("nope"), None);
        assert_eq!(SearchMode::parse("regex"), Some(SearchMode::Regex));
        assert_eq!(SearchMode::parse("nope"), None);
    }

    #[test]
    fn a_tag_name_is_cleaned_before_it_is_kept() {
        assert_eq!(
            tag_name("  #work  stuff "),
            Some(String::from("work stuff"))
        );
        assert_eq!(tag_name("a,b\n"), Some(String::from("ab")));
        assert_eq!(tag_name(" # "), None);
        assert_eq!(tag_name(""), None);
        assert_eq!(tag_name(&"x".repeat(100)).unwrap().len(), 40);
    }
}
