//! Snippets: texts kept to be pasted again, with variables filled in at
//! the moment of pasting.

use std::collections::BTreeMap;

use chrono::{Datelike, Local, Timelike};
use clipit_core::template::{self, Context, Moment, Rendered, Variable};
use clipit_core::{Error, Result, Snippet};
use clipit_storage::Store;
use serde::{Deserialize, Serialize};

use crate::history::now_ms;

/// The version of the file snippets are exported into.
const FILE_VERSION: u32 = 1;

const HEX: &[u8; 16] = b"0123456789abcdef";

/// The local date and time of this moment.
pub fn now() -> Moment {
    let now = Local::now();
    Moment {
        year: now.year(),
        month: now.month() as u8,
        day: now.day() as u8,
        hour: now.hour() as u8,
        minute: now.minute() as u8,
        second: now.second() as u8,
    }
}

/// A new random identifier of the fourth version, as text.
pub fn uuid() -> String {
    let mut bytes = [0_u8; 16];
    fastrand::fill(&mut bytes);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let mut text = String::with_capacity(36);
    for (index, byte) in bytes.iter().enumerate() {
        if matches!(index, 4 | 6 | 8 | 10) {
            text.push('-');
        }
        text.push(char::from(HEX[usize::from(byte >> 4)]));
        text.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    text
}

/// The values the user is asked for before the text is pasted.
pub fn variables(body: &str) -> Vec<Variable> {
    template::variables(body)
}

/// Fills a template in with this moment, the text of the clipboard and the
/// answers of the user.
pub fn render(body: &str, clipboard: &str, values: BTreeMap<String, String>) -> Rendered {
    template::render(
        body,
        &Context {
            now: now(),
            clipboard: clipboard.to_owned(),
            uuid: uuid(),
            values,
        },
    )
}

/// Fills the snippet with this number in and counts the use.
pub fn fill(
    store: &Store,
    id: i64,
    clipboard: &str,
    values: BTreeMap<String, String>,
) -> Result<Rendered> {
    let snippet = store
        .snippet(id)?
        .ok_or_else(|| Error::new("notFound").with("id", id))?;
    let rendered = render(&snippet.body, clipboard, values);
    store.snippet_used(id)?;
    Ok(rendered)
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    version: u32,
    snippets: Vec<Item>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    name: String,
    body: String,
    #[serde(default)]
    tags: Vec<String>,
}

/// Every snippet as a JSON text another copy of ClipIt can take in.
pub fn export(store: &Store) -> Result<String> {
    let snippets = store
        .snippets()?
        .into_iter()
        .map(|snippet| Item {
            name: snippet.name,
            body: snippet.body,
            tags: snippet.tags,
        })
        .collect();
    Ok(serde_json::to_string_pretty(&File {
        version: FILE_VERSION,
        snippets,
    })?)
}

/// What an import did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Imported {
    pub added: u32,
    /// Snippets that were there already, with the same name and text.
    pub skipped: u32,
}

/// Takes snippets in from an exported text. A snippet that is there
/// already, with the same name and the same text, is not added twice.
pub fn import(store: &Store, text: &str) -> Result<Imported> {
    let file: File =
        serde_json::from_str(text).map_err(|error| Error::new("badFile").detail(error))?;
    if file.version > FILE_VERSION {
        return Err(Error::new("newerFile").with("version", file.version));
    }
    let known: Vec<Snippet> = store.snippets()?;
    let mut seen: Vec<(String, String)> = known
        .into_iter()
        .map(|snippet| (snippet.name, snippet.body))
        .collect();
    let mut imported = Imported::default();
    let now = now_ms();
    for item in file.snippets {
        let pair = (item.name.trim().to_owned(), item.body.clone());
        if seen.contains(&pair) {
            imported.skipped += 1;
            continue;
        }
        store.save_snippet(None, &item.name, &item.body, &item.tags, now)?;
        seen.push(pair);
        imported.added += 1;
    }
    Ok(imported)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, Store) {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::open(
            &folder.path().join("history.db"),
            &folder.path().join("blobs"),
        )
        .unwrap();
        (folder, store)
    }

    #[test]
    fn an_identifier_has_the_shape_of_the_fourth_version() {
        let first = uuid();
        let parts: Vec<&str> = first.split('-').collect();
        assert_eq!(
            parts.iter().map(|part| part.len()).collect::<Vec<_>>(),
            [8, 4, 4, 4, 12]
        );
        assert!(first
            .chars()
            .all(|ch| ch == '-' || ch.is_ascii_digit() || ('a'..='f').contains(&ch)));
        assert!(parts[2].starts_with('4'));
        assert!(matches!(parts[3].as_bytes()[0], b'8' | b'9' | b'a' | b'b'));
        assert_ne!(first, uuid());
    }

    #[test]
    fn this_moment_is_a_date_that_exists() {
        let moment = now();
        assert!(moment.year >= 2026);
        assert!((1..=12).contains(&moment.month));
        assert!((1..=31).contains(&moment.day));
        assert!(moment.hour < 24 && moment.minute < 60 && moment.second < 61);
    }

    #[test]
    fn a_snippet_is_filled_in_and_its_use_counted() {
        let (_folder, store) = store();
        let snippet = store
            .save_snippet(
                None,
                "Greeting",
                "Hello, {name=friend}! {clipboard} {cursor}Bye {date:%Y}",
                &[],
                1,
            )
            .unwrap();
        assert_eq!(
            variables(&snippet.body),
            [Variable {
                name: String::from("name"),
                default: String::from("friend"),
            }]
        );
        let year = now().year;
        let plain = fill(&store, snippet.id, "copied", BTreeMap::new()).unwrap();
        assert_eq!(plain.text, format!("Hello, friend! copied Bye {year}"));
        assert_eq!(plain.cursor_back, Some("Bye 2026".len()));

        let named = fill(
            &store,
            snippet.id,
            "",
            BTreeMap::from([(String::from("name"), String::from("Ann"))]),
        )
        .unwrap();
        assert!(named.text.starts_with("Hello, Ann!"));
        assert_eq!(store.snippet(snippet.id).unwrap().unwrap().uses, 2);
        assert_eq!(
            fill(&store, snippet.id + 1, "", BTreeMap::new())
                .unwrap_err()
                .code,
            "notFound"
        );
    }

    #[test]
    fn snippets_travel_between_two_libraries() {
        let (_first_folder, first) = store();
        first
            .save_snippet(None, "Sign", "Regards, {name}", &[String::from("mail")], 1)
            .unwrap();
        first.save_snippet(None, "Line", "-----", &[], 2).unwrap();
        let text = export(&first).unwrap();

        let (_second_folder, second) = store();
        second.save_snippet(None, "Line", "-----", &[], 3).unwrap();
        assert_eq!(
            import(&second, &text).unwrap(),
            Imported {
                added: 1,
                skipped: 1
            }
        );
        let snippets = second.snippets().unwrap();
        assert_eq!(snippets.len(), 2);
        assert_eq!(snippets[1].name, "Sign");
        assert_eq!(snippets[1].tags, ["mail"]);
        // The same file again adds nothing.
        assert_eq!(import(&second, &text).unwrap().added, 0);
    }

    #[test]
    fn a_file_that_is_not_an_export_is_refused() {
        let (_folder, store) = store();
        assert_eq!(import(&store, "[]").unwrap_err().code, "badFile");
        assert_eq!(
            import(&store, r#"{"version":99,"snippets":[]}"#)
                .unwrap_err()
                .code,
            "newerFile"
        );
        // One bad snippet stops the import with the reason.
        assert_eq!(
            import(
                &store,
                r#"{"version":1,"snippets":[{"name":" ","body":"x"}]}"#
            )
            .unwrap_err()
            .code,
            "emptyName"
        );
    }
}
