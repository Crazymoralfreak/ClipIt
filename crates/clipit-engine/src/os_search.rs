//! Offers the entries of the history to the search of the operating
//! system, when the user asked for that.
//!
//! macOS: the entries are put into the Spotlight index of the application.
//! Windows: a folder in the profile of the user, which the system indexes,
//! gets one link per entry; the name of the link is the beginning of the
//! text and the link opens `clipit://entry/<id>`.
//!
//! Secrets are never offered, and turning the setting off takes away
//! everything that was offered.

use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use clipit_capture::spotlight;
use clipit_core::{ContentKind, Entry, Result};
use clipit_storage::Query;

use crate::history::History;

/// How many of the latest entries are offered.
pub const MAX_OFFERED: usize = 2000;

/// The folder of links in the profile of the user.
const FOLDER: &str = "ClipIt Search";

/// How many characters of an entry name its link.
const NAME_CHARS: usize = 80;

const LINK_EXTENSION: &str = "url";

/// The address that opens an entry in ClipIt.
pub fn link(id: i64) -> String {
    format!("clipit://entry/{id}")
}

/// The number of the entry an address of ClipIt points at.
pub fn entry_of_link(address: &str) -> Option<i64> {
    let rest = address.trim().strip_prefix("clipit://entry/")?;
    rest.trim_end_matches('/').parse().ok().filter(|id| *id > 0)
}

enum Backend {
    /// The index of the system, filled through its own interface.
    Spotlight,
    /// A folder of links the system indexes by itself.
    Folder(PathBuf),
    /// A system ClipIt has no search to offer entries to.
    None,
}

/// What ClipIt has put into the search of the system.
pub struct OsSearch {
    backend: Backend,
    /// The entries that are offered, with the text they were offered under.
    offered: Mutex<Option<HashMap<i64, String>>>,
}

/// What a round of bringing the search up to date did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Synced {
    pub added: usize,
    pub removed: usize,
}

impl OsSearch {
    /// The search of this system.
    pub fn system() -> Self {
        let backend = if spotlight::available() {
            Backend::Spotlight
        } else if cfg!(windows) {
            env::var_os("USERPROFILE")
                .filter(|profile| !profile.is_empty())
                .map_or(Backend::None, |profile| {
                    Backend::Folder(Path::new(&profile).join(FOLDER))
                })
        } else {
            Backend::None
        };
        Self::with(backend)
    }

    /// A folder of links at a place of the caller's choice.
    pub fn folder(folder: impl Into<PathBuf>) -> Self {
        Self::with(Backend::Folder(folder.into()))
    }

    fn with(backend: Backend) -> Self {
        Self {
            backend,
            offered: Mutex::new(None),
        }
    }

    /// Whether this system has a search entries can be offered to.
    pub fn available(&self) -> bool {
        !matches!(self.backend, Backend::None)
    }

    /// Makes the search hold exactly the entries that may be found: the
    /// latest ones that are not secrets when `enabled`, nothing otherwise.
    pub fn sync(&self, history: &History, enabled: bool) -> Result<Synced> {
        let wanted = if enabled && self.available() {
            wanted(history)?
        } else {
            HashMap::new()
        };
        let mut guard = self.offered.lock().unwrap_or_else(PoisonError::into_inner);
        let offered = match guard.take() {
            Some(offered) => offered,
            None => self.existing()?,
        };

        let stale: Vec<i64> = offered
            .iter()
            .filter(|(id, title)| wanted.get(id) != Some(title))
            .map(|(id, _)| *id)
            .collect();
        let fresh: Vec<(i64, &String)> = wanted
            .iter()
            .filter(|(id, title)| offered.get(id) != Some(title))
            .map(|(id, title)| (*id, title))
            .collect();
        let synced = Synced {
            added: fresh.len(),
            removed: stale.len(),
        };

        match &self.backend {
            Backend::None => {}
            Backend::Spotlight => {
                if wanted.is_empty() {
                    if !offered.is_empty() {
                        spotlight::clear()?;
                    }
                } else {
                    let ids: Vec<String> = stale.iter().map(|id| spotlight_id(*id)).collect();
                    if !ids.is_empty() {
                        spotlight::remove(&ids)?;
                    }
                    let items: Vec<spotlight::Item> = fresh
                        .iter()
                        .map(|(id, title)| spotlight::Item {
                            id: spotlight_id(*id),
                            title: (*title).clone(),
                            text: history
                                .get(*id)
                                .ok()
                                .flatten()
                                .map_or_default(|entry| entry.text),
                        })
                        .collect();
                    if !items.is_empty() {
                        spotlight::index(&items)?;
                    }
                }
            }
            Backend::Folder(folder) => {
                for id in &stale {
                    if let Some(title) = offered.get(id) {
                        remove_file(&folder.join(file_name(*id, title)))?;
                    }
                }
                if wanted.is_empty() {
                    // The folder goes with the last link; a folder the user
                    // put something into stays.
                    let _ = fs::remove_dir(folder);
                } else {
                    fs::create_dir_all(folder)?;
                    for (id, title) in &fresh {
                        fs::write(folder.join(file_name(*id, title)), link_file(*id))?;
                    }
                }
            }
        }
        *guard = Some(wanted);
        Ok(synced)
    }

    /// What a run before this one left in the search.
    fn existing(&self) -> Result<HashMap<i64, String>> {
        let mut found = HashMap::new();
        match &self.backend {
            Backend::None => {}
            // The index cannot be asked what is in it: it is emptied once
            // per run and filled again when the user wants it filled.
            Backend::Spotlight => spotlight::clear()?,
            Backend::Folder(folder) => {
                let Ok(files) = fs::read_dir(folder) else {
                    return Ok(found);
                };
                for file in files.flatten() {
                    let name = file.file_name();
                    if let Some((id, title)) = name.to_str().and_then(parse_file_name) {
                        found.insert(id, title);
                    }
                }
            }
        }
        Ok(found)
    }
}

fn spotlight_id(id: i64) -> String {
    format!("entry/{id}")
}

fn remove_file(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

/// The entries to offer, each with the text it is found by.
fn wanted(history: &History) -> Result<HashMap<i64, String>> {
    let mut wanted = HashMap::new();
    let mut query = Query {
        limit: 500,
        ..Query::default()
    };
    loop {
        let page = history.store().list(&query)?;
        for entry in page.entries {
            if wanted.len() < MAX_OFFERED && may_be_offered(&entry) {
                wanted.insert(entry.id, title(&entry.preview));
            }
        }
        match page.next {
            Some(next) if wanted.len() < MAX_OFFERED => query.after = Some(next),
            _ => return Ok(wanted),
        }
    }
}

fn may_be_offered(entry: &Entry) -> bool {
    !entry.masked
        && !entry.secret.is_secret()
        && entry.kind != ContentKind::Image
        && !title(&entry.preview).is_empty()
}

/// The beginning of an entry as a file name may hold it.
fn title(preview: &str) -> String {
    let cleaned: String = preview
        .chars()
        .map(|ch| match ch {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' | '[' | ']' => ' ',
            ch if ch.is_control() => ' ',
            ch => ch,
        })
        .collect();
    let joined = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let short: String = joined.chars().take(NAME_CHARS).collect();
    // Windows does not open a name that ends with a dot or a space.
    short.trim_end_matches(['.', ' ']).to_owned()
}

fn file_name(id: i64, title: &str) -> String {
    format!("{title} [{id}].{LINK_EXTENSION}")
}

fn parse_file_name(name: &str) -> Option<(i64, String)> {
    let stem = name.strip_suffix(&format!(".{LINK_EXTENSION}"))?;
    let (title, id) = stem.strip_suffix(']')?.rsplit_once(" [")?;
    Some((id.parse().ok()?, title.to_owned()))
}

/// A link file as the shell of Windows reads it.
fn link_file(id: i64) -> String {
    let icon = env::current_exe().ok().map_or_default(|executable| {
        format!("IconFile={}\r\nIconIndex=0\r\n", executable.display())
    });
    format!("[InternetShortcut]\r\nURL={}\r\n{icon}", link(id))
}

#[cfg(test)]
mod tests {
    use crate::paths::Paths;
    use crate::settings::{SecretPolicy, Settings};

    use super::*;

    fn links(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(folder).map_or_default(|files| {
            files
                .flatten()
                .map(|file| file.file_name().to_string_lossy().into_owned())
                .collect()
        });
        names.sort();
        names
    }

    #[test]
    fn an_address_names_an_entry() {
        assert_eq!(link(42), "clipit://entry/42");
        assert_eq!(entry_of_link("clipit://entry/42"), Some(42));
        assert_eq!(entry_of_link(" clipit://entry/42/ "), Some(42));
        assert_eq!(entry_of_link("clipit://entry/-1"), None);
        assert_eq!(entry_of_link("clipit://entry/x"), None);
        assert_eq!(entry_of_link("https://entry/42"), None);
    }

    #[test]
    fn a_name_is_one_a_folder_can_hold_and_is_read_back() {
        assert_eq!(title("a/b: c?\n d. "), "a b c d");
        assert_eq!(title(&"я".repeat(200)).chars().count(), NAME_CHARS);
        assert_eq!(title("..."), "");
        let name = file_name(7, "note [draft]");
        assert_eq!(name, "note [draft] [7].url");
        assert_eq!(
            parse_file_name(&name),
            Some((7, String::from("note [draft]")))
        );
        assert_eq!(parse_file_name("readme.txt"), None);
        assert_eq!(parse_file_name("note [x].url"), None);
    }

    #[test]
    fn the_folder_follows_the_history_and_never_holds_a_secret() {
        let data = tempfile::tempdir().unwrap();
        let folder = data.path().join("search");
        let history = History::open(&Paths::at(data.path().join("data"))).unwrap();
        let settings = Settings {
            secret_policy: SecretPolicy::Keep,
            ..Settings::default()
        };
        let note = history
            .add_text("meeting at noon", &settings)
            .unwrap()
            .unwrap();
        history
            .add_text("ghp_0123456789abcdefghijklmnopqrstuvwxyzAB", &settings)
            .unwrap()
            .unwrap();
        let search = OsSearch::folder(&folder);

        // Nothing is written until the user agrees.
        assert_eq!(search.sync(&history, false).unwrap(), Synced::default());
        assert!(!folder.exists());

        assert_eq!(
            search.sync(&history, true).unwrap(),
            Synced {
                added: 1,
                removed: 0
            }
        );
        let name = format!("meeting at noon [{}].url", note.id);
        assert_eq!(links(&folder), std::slice::from_ref(&name));
        let written = fs::read_to_string(folder.join(&name)).unwrap();
        assert!(written.starts_with(&format!(
            "[InternetShortcut]\r\nURL=clipit://entry/{}\r\n",
            note.id
        )));

        // A second round has nothing to do.
        assert_eq!(search.sync(&history, true).unwrap(), Synced::default());

        let other = history.add_text("second note", &settings).unwrap().unwrap();
        history.delete(note.id, &settings).unwrap();
        assert_eq!(
            search.sync(&history, true).unwrap(),
            Synced {
                added: 1,
                removed: 1
            }
        );
        assert_eq!(links(&folder), [format!("second note [{}].url", other.id)]);

        // A new run finds what the last one left and takes it away with the consent.
        let again = OsSearch::folder(&folder);
        assert_eq!(
            again.sync(&history, false).unwrap(),
            Synced {
                added: 0,
                removed: 1
            }
        );
        assert!(!folder.exists());
    }

    #[test]
    fn a_file_of_the_user_in_the_folder_is_left_alone() {
        let data = tempfile::tempdir().unwrap();
        let folder = data.path().join("search");
        let history = History::open(&Paths::at(data.path().join("data"))).unwrap();
        let settings = Settings::default();
        history.add_text("a note", &settings).unwrap();
        let search = OsSearch::folder(&folder);
        search.sync(&history, true).unwrap();
        fs::write(folder.join("mine.txt"), "keep").unwrap();
        search.sync(&history, false).unwrap();
        assert_eq!(links(&folder), ["mine.txt"]);
    }
}
