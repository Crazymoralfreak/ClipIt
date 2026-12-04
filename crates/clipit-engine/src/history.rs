//! Clipboard history pipeline: classify, filter, store, search, give back.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use clipit_capture::{Clipboard, RawClip, RawKind};
use clipit_classifier::{classify_text_with, Options};
use clipit_core::formats::{html, rtf};
use clipit_core::{
    hash_bytes, hash_text, preview_of, AuditEvent, AuditKind, ContentKind, Entry, Error,
    NewAuditEvent, NewEntry, PasteAs, Result, Step, Tag, PREVIEW_CHARS,
};
use clipit_storage::{Page, Query, Store, Usage};
use serde::Serialize;

use crate::highlight::{Highlighter, Span};
use crate::paths::Paths;
use crate::settings::{Overflow, SecretPolicy, Settings};
use crate::{actions, ocr, pictures, qr};

/// What a list shows in place of a secret: the same for every secret, so
/// not even its length shows.
pub const MASK: &str = "••••••••";

/// How many highlighted texts are kept ready for the preview.
const HIGHLIGHTED: usize = 32;

/// The formatted forms of a text are kept while they are not larger than
/// the text by more than this: a web page copies kilobytes of styles with a word.
const RICH_FACTOR: usize = 16;

/// What an entry puts back on the clipboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Payload {
    Text(String),
    /// A text with its formatting: the HTML fragment and the RTF document,
    /// either of which may be empty.
    Rich {
        text: String,
        html: String,
        rtf: String,
    },
    /// A text other clipboard managers are asked not to keep.
    Secret(String),
    /// A picture as a PNG file and as a bitmap without a file header.
    Image {
        png: Vec<u8>,
        dib: Vec<u8>,
    },
    Files(Vec<String>),
}

impl Payload {
    pub fn write(&self, clipboard: &dyn Clipboard) -> Result<()> {
        match self {
            Payload::Text(text) => clipboard.write_text(text),
            Payload::Rich { text, html, rtf } => clipboard.write_rich(text, html, rtf),
            Payload::Secret(text) => clipboard.write_secret(text),
            Payload::Image { png, dib } => clipboard.write_image(png, dib),
            Payload::Files(files) => clipboard.write_files(files),
        }
    }
}

/// Who asks for a search. A new search of the same asker stops the one
/// that is still running for it: nobody waits for that answer any more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asker {
    Overlay,
    Main,
    /// The command line and everything else that asks once.
    Other,
}

/// What became of a copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Taken {
    Kept(Box<Entry>),
    /// Not kept, as the settings or the program it came from ask.
    Skipped,
    /// Not kept: the limits of the history leave no room for it.
    NoRoom,
}

/// How much of the history is taken, as the interface shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryUsage {
    pub entries: u64,
    /// The size of what is kept: pictures as their files, texts as their characters.
    pub bytes: u64,
    /// A new copy is not kept: the limits leave no room, and nothing may
    /// be removed to make it.
    pub full: bool,
}

/// Whether the settings limit the count or the size of the history.
fn limited(settings: &Settings) -> bool {
    settings.history_max_entries.is_some() || settings.history_max_mb.is_some()
}

/// How many entries and how many bytes the history holds over its limits.
fn over(usage: &Usage, settings: &Settings) -> (u64, u64) {
    (
        settings
            .history_max_entries
            .map_or(0, |max| usage.entries.saturating_sub(max)),
        settings
            .history_max_bytes()
            .map_or(0, |max| usage.bytes.saturating_sub(max)),
    )
}

/// Whether a new entry of `size` bytes can be kept. What cannot be removed
/// to make room for it is in its way: every entry when the settings say to
/// remove nothing, the pinned entries otherwise.
fn has_room(usage: &Usage, size: u64, settings: &Settings) -> bool {
    let (entries, bytes) = match settings.history_overflow {
        Overflow::Stop => (usage.entries, usage.bytes),
        Overflow::DeleteOldest => (usage.pinned_entries, usage.pinned_bytes),
    };
    settings.history_max_entries.is_none_or(|max| entries < max)
        && settings
            .history_max_bytes()
            .is_none_or(|max| bytes.saturating_add(size) <= max)
}

/// History store plus the policy that decides what lands on disk.
pub struct History {
    store: Store,
    /// The size of the latest copy that found no room; zero when the latest
    /// copy was kept.
    refused: AtomicU64,
    /// Reliable secrets kept only in memory until they expire.
    memory: Mutex<Vec<MemorySecret>>,
    /// The texts gathered since the batch copy was started; `None` when it is off.
    batch: Mutex<Option<Vec<String>>>,
    /// The number of the latest search of every asker.
    searches: [AtomicU64; 3],
    highlighter: Highlighter,
}

struct MemorySecret {
    entry: Entry,
    expires_at: i64,
}

impl History {
    pub fn open(paths: &Paths) -> Result<Self> {
        Ok(Self {
            store: Store::open(&paths.history_db(), &paths.blobs())?,
            refused: AtomicU64::new(0),
            memory: Mutex::new(Vec::new()),
            batch: Mutex::new(None),
            searches: [const { AtomicU64::new(0) }; 3],
            highlighter: Highlighter::new(HIGHLIGHTED),
        })
    }

    /// The database: snippets, scripts, actions and tags are read and
    /// written through it directly.
    pub fn store(&self) -> &Store {
        &self.store
    }

    /// Takes what was copied in another program. `None` when it is not kept:
    /// the program asked for that, the capture is paused, the content is
    /// empty or too large, or the settings do not let it in.
    pub fn ingest(&self, raw: RawClip, settings: &Settings) -> Result<Option<Entry>> {
        Ok(match self.take(raw, settings)? {
            Taken::Kept(entry) => Some(*entry),
            Taken::Skipped | Taken::NoRoom => None,
        })
    }

    /// Takes what was copied in another program and tells what became of
    /// it: [`History::ingest`] for the caller that tells the user when the
    /// history is full.
    pub fn take(&self, raw: RawClip, settings: &Settings) -> Result<Taken> {
        if raw.excluded || settings.incognito || !settings.source_allowed(&raw.source_app) {
            return Ok(Taken::Skipped);
        }
        let Some(new_entry) = raw_to_new(raw, settings)? else {
            return Ok(Taken::Skipped);
        };
        if let Some(texts) = lock(&self.batch).as_mut() {
            if !new_entry.text.is_empty() {
                texts.push(new_entry.text.clone());
            }
        }
        self.keep(new_entry, settings)
    }

    /// Keeps a text ClipIt made itself, as if it was copied. The user asked
    /// for it, so a history with no room for it is an error: `historyFull`.
    pub fn add_text(&self, text: &str, settings: &Settings) -> Result<Option<Entry>> {
        let Some(new_entry) = raw_to_new(RawClip::text(text), settings)? else {
            return Ok(None);
        };
        match self.keep(new_entry, settings)? {
            Taken::Kept(entry) => Ok(Some(*entry)),
            Taken::Skipped => Ok(None),
            Taken::NoRoom => Err(Error::new("historyFull")),
        }
    }

    fn keep(&self, new_entry: NewEntry, settings: &Settings) -> Result<Taken> {
        let now = now_ms();
        if new_entry.secret.is_reliable() {
            match settings.secret_policy {
                SecretPolicy::Never => return Ok(Taken::Skipped),
                SecretPolicy::Memory => {
                    let entry = self.remember(&new_entry, settings, now);
                    self.record(settings, event_of(AuditKind::Copied, &entry, ""));
                    return Ok(Taken::Kept(Box::new(masked(entry))));
                }
                // Stored under a mask, like everything below.
                SecretPolicy::Keep => {}
            }
        } else if new_entry.secret.is_secret() && !settings.store_weak_secrets {
            return Ok(Taken::Skipped);
        }

        // Without limits nothing is measured.
        let usage = if limited(settings) {
            self.store.usage()?
        } else {
            Usage::default()
        };
        let size = new_entry.size_bytes;
        // A copy of what is kept already only moves an entry up: it needs no room.
        if !has_room(&usage, size, settings) && !self.store.knows(&new_entry.hash)? {
            self.refused.store(size.max(1), Ordering::SeqCst);
            return Ok(Taken::NoRoom);
        }
        let (entry, existed) = self.store.upsert(new_entry, now)?;
        self.refused.store(0, Ordering::SeqCst);
        self.record(settings, event_of(AuditKind::Copied, &entry, ""));
        if !existed {
            let grown = Usage {
                entries: usage.entries + 1,
                bytes: usage.bytes + size,
                ..usage
            };
            self.make_room(settings, now, Some(grown))?;
        }
        Ok(Taken::Kept(Box::new(masked(entry))))
    }

    /// How much of the history is taken, and whether a copy would be kept.
    pub fn usage(&self, settings: &Settings) -> Result<HistoryUsage> {
        let usage = self.store.usage()?;
        // The copy that found no room is the measure: once it would fit,
        // the history is not full any more.
        let refused = self.refused.load(Ordering::SeqCst);
        Ok(HistoryUsage {
            entries: usage.entries,
            bytes: usage.bytes,
            full: !has_room(&usage, refused, settings),
        })
    }

    /// Puts a secret among the ones kept in memory. The same secret copied
    /// again is the same entry with more time to live.
    fn remember(&self, new_entry: &NewEntry, settings: &Settings, now: i64) -> Entry {
        let mut memory = lock(&self.memory);
        let known = memory
            .iter()
            .position(|item| item.entry.hash == new_entry.hash)
            .map(|index| memory.remove(index));
        let mut entry = match known {
            Some(item) => item.entry,
            None => memory_entry(new_entry, now),
        };
        entry.used_at = now;
        memory.push(MemorySecret {
            entry: entry.clone(),
            expires_at: now + i64::from(settings.secret_ttl_secs) * 1000,
        });
        entry
    }

    /// One page of the history. The secrets kept in memory lead the first
    /// page of the whole list, after the pinned entries.
    pub fn list(&self, query: &Query) -> Result<Page> {
        self.expire_memory(now_ms());
        let mut page = self.store.list(query)?;
        self.add_memory(query, &mut page);
        Ok(page)
    }

    /// One page of what a search finds. A search the same asker started
    /// earlier and that is still running ends as cancelled.
    pub fn search(&self, query: &Query, asker: Asker) -> Result<Page> {
        self.expire_memory(now_ms());
        let latest = &self.searches[asker as usize];
        let ticket = latest.fetch_add(1, Ordering::SeqCst) + 1;
        let stale = || asker != Asker::Other && latest.load(Ordering::SeqCst) != ticket;
        let mut page = self.store.search(query, &stale)?;
        self.add_memory(query, &mut page);
        Ok(page)
    }

    fn add_memory(&self, query: &Query, page: &mut Page) {
        let whole_list = query.after.is_none()
            && query.text.trim().is_empty()
            && query.tag.is_none()
            && !query.pinned_only
            && query.since.is_none()
            && query.until.is_none();
        if !whole_list {
            return;
        }
        let first_unpinned = page
            .entries
            .iter()
            .position(|entry| !entry.pinned)
            .unwrap_or(page.entries.len());
        let memory = lock(&self.memory);
        // The list keeps the latest secret on top.
        for item in memory.iter() {
            if query.kinds.is_empty() || query.kinds.contains(&item.entry.kind) {
                page.entries
                    .insert(first_unpinned, masked(item.entry.clone()));
            }
        }
    }

    /// The entry with everything in it, a secret included. For what ClipIt
    /// does with an entry itself; an interface gets [`History::view`].
    pub fn get(&self, id: i64) -> Result<Option<Entry>> {
        if id < 0 {
            self.expire_memory(now_ms());
            let memory = lock(&self.memory);
            return Ok(memory
                .iter()
                .find(|item| item.entry.id == id)
                .map(|item| item.entry.clone()));
        }
        self.store.get(id)
    }

    /// The entry as an interface shows it: the text of a secret is left out
    /// unless the user asked to see it.
    pub fn view(&self, id: i64, reveal: bool) -> Result<Option<Entry>> {
        Ok(self
            .get(id)?
            .map(|entry| if reveal { entry } else { masked(entry) }))
    }

    pub fn delete(&self, id: i64, settings: &Settings) -> Result<bool> {
        let Some(entry) = self.get(id)? else {
            return Ok(false);
        };
        let removed = if id < 0 {
            let mut memory = lock(&self.memory);
            let found = memory.iter().position(|item| item.entry.id == id);
            found.map(|index| wipe(memory.remove(index))).is_some()
        } else {
            self.store.delete(id)?
        };
        if removed {
            self.record(settings, event_of(AuditKind::Deleted, &entry, ""));
        }
        Ok(removed)
    }

    pub fn pin(&self, id: i64, pinned: bool) -> Result<Option<Entry>> {
        Ok(self.store.pin(id, pinned)?.map(masked))
    }

    /// Gives an entry exactly these tags.
    pub fn set_tags(&self, id: i64, names: &[String]) -> Result<Option<Entry>> {
        Ok(self.store.set_tags(id, names)?.map(masked))
    }

    pub fn tags(&self) -> Result<Vec<Tag>> {
        self.store.tags()
    }

    /// The entry that was copied or used last, a secret kept in memory
    /// included. With everything in it, like [`History::get`].
    pub fn latest(&self) -> Result<Option<Entry>> {
        self.expire_memory(now_ms());
        let stored = self.store.recent(1, true)?.pop();
        let secret = lock(&self.memory)
            .iter()
            .max_by_key(|item| item.entry.used_at)
            .map(|item| item.entry.clone());
        Ok(match (stored, secret) {
            (Some(stored), Some(secret)) if secret.used_at >= stored.used_at => Some(secret),
            (Some(stored), _) => Some(stored),
            (None, secret) => secret,
        })
    }

    /// The entries that were copied or used last, pinned or not, the latest
    /// first, as a list shows them. For the menu of the tray.
    pub fn recent(&self, limit: u32) -> Result<Vec<Entry>> {
        self.expire_memory(now_ms());
        let mut entries = self.store.recent(limit, false)?;
        entries.extend(lock(&self.memory).iter().map(|item| item.entry.clone()));
        entries.sort_by_key(|entry| std::cmp::Reverse(entry.used_at));
        entries.truncate(limit as usize);
        Ok(entries.into_iter().map(masked).collect())
    }

    /// Notes that an entry was put on the clipboard or pasted into `app`:
    /// it moves to the top of the list and the journal gets a line. Returns
    /// the entry as a list shows it now.
    pub fn used(&self, id: i64, app: &str, settings: &Settings) -> Result<Option<Entry>> {
        let now = now_ms();
        let entry = if id < 0 {
            let mut memory = lock(&self.memory);
            memory
                .iter_mut()
                .find(|item| item.entry.id == id)
                .map(|item| {
                    item.entry.used_at = now;
                    item.entry.uses += 1;
                    item.entry.clone()
                })
        } else {
            self.store.touch_used(id, now)?
        };
        if let Some(entry) = &entry {
            self.record(settings, event_of(AuditKind::Pasted, entry, app));
        }
        Ok(entry.map(masked))
    }

    /// What the entry puts back on the clipboard, in the form asked for.
    pub fn payload(&self, id: i64, form: PasteAs) -> Result<Payload> {
        let entry = self.existing(id)?;
        if entry.kind == ContentKind::Image {
            let file = self.picture_file(&entry)?;
            return Ok(Payload::Image {
                png: pictures::load_png(&file)?,
                dib: pictures::to_dib(&pictures::load(&file)?),
            });
        }
        if entry.secret.is_secret() {
            return Ok(Payload::Secret(entry.text));
        }
        let (rich_html, rich_rtf) = if entry.rich {
            self.store.forms(id)?.unwrap_or_default()
        } else {
            Default::default()
        };
        Ok(match form {
            PasteAs::Original if entry.kind == ContentKind::Files => {
                Payload::Files(entry.text.lines().map(str::to_owned).collect())
            }
            PasteAs::Original if entry.rich => Payload::Rich {
                text: entry.text,
                html: rich_html,
                rtf: rich_rtf,
            },
            PasteAs::Markdown if !rich_html.is_empty() => {
                Payload::Text(html::to_markdown(&rich_html))
            }
            PasteAs::Html if !rich_html.is_empty() => Payload::Text(rich_html),
            PasteAs::Html => Payload::Text(html::from_text(&entry.text)),
            // Without formatting, Markdown is the text itself.
            PasteAs::Original | PasteAs::Plain | PasteAs::Markdown => Payload::Text(entry.text),
        })
    }

    /// What the entry puts on the clipboard after the steps of an action.
    /// Without steps it is the entry itself, in the form asked for; with
    /// them it is the changed text, and a secret stays marked as one.
    pub fn payload_with(&self, id: i64, form: PasteAs, steps: &[Step]) -> Result<Payload> {
        if steps.is_empty() {
            return self.payload(id, form);
        }
        let secret = self.existing(id)?.secret.is_secret();
        let text = self.transformed(id, steps)?;
        Ok(if secret {
            Payload::Secret(text)
        } else {
            Payload::Text(text)
        })
    }

    /// The text of an entry after the steps of an action.
    pub fn transformed(&self, id: i64, steps: &[Step]) -> Result<String> {
        let entry = self.existing(id)?;
        if entry.kind == ContentKind::Image {
            return Err(Error::new("notText"));
        }
        actions::apply(&self.store, &entry.text, steps)
    }

    /// The picture of an entry as a PNG file.
    pub fn picture(&self, id: i64) -> Result<Vec<u8>> {
        pictures::load_png(&self.picture_file(&self.existing(id)?)?)
    }

    /// A small copy of the picture of an entry, as PNG. It is made on the
    /// first request and kept beside the pictures.
    pub fn thumbnail(&self, id: i64, side: u32) -> Result<Vec<u8>> {
        let entry = self.existing(id)?;
        let file = self.picture_file(&entry)?;
        let side = pictures::thumb_side(side);
        let cached = self
            .store
            .thumb_path(entry.image_path.as_deref().unwrap_or_default(), side);
        if let Ok(bytes) = fs::read(&cached) {
            return Ok(bytes);
        }
        let bytes = pictures::thumbnail(&pictures::load(&file)?, side)?;
        // A copy that could not be kept is made again the next time.
        if let Some(folder) = cached.parent() {
            let _ = fs::create_dir_all(folder);
        }
        let _ = fs::write(&cached, &bytes);
        Ok(bytes)
    }

    /// The text on the picture of an entry, read by the system.
    pub fn recognize(&self, id: i64, language: &str) -> Result<String> {
        let png = self.picture(id)?;
        ocr::recognize(&png, Some(language).filter(|tag| !tag.is_empty()))
    }

    /// The texts of the QR codes on the picture of an entry.
    pub fn qr_texts(&self, id: i64) -> Result<Vec<String>> {
        qr::decode_png(&self.picture(id)?)
    }

    /// The text of an entry as a QR code, a PNG file.
    pub fn qr_picture(&self, id: i64, scale: u32) -> Result<Vec<u8>> {
        let entry = self.existing(id)?;
        if entry.kind == ContentKind::Image {
            return Err(Error::new("notText"));
        }
        qr::encode(&entry.text, scale)
    }

    /// The text of an entry line by line, every line cut into pieces with
    /// the class that colours them. A secret is not shown this way.
    pub fn highlighted(&self, id: i64) -> Result<Arc<Vec<Vec<Span>>>> {
        let entry = self.existing(id)?;
        if entry.masked {
            return Err(Error::new("notFound").with("id", id));
        }
        Ok(self
            .highlighter
            .lines(&entry.hash, &entry.text, &entry.language))
    }

    fn existing(&self, id: i64) -> Result<Entry> {
        self.get(id)?
            .ok_or_else(|| Error::new("notFound").with("id", id))
    }

    fn picture_file(&self, entry: &Entry) -> Result<PathBuf> {
        entry
            .image_path
            .as_deref()
            .map(|relative| self.store.blob_path(relative))
            .ok_or_else(|| Error::new("notFound").with("id", entry.id))
    }

    /// Removes everything that is not pinned, the secrets in memory included.
    pub fn clear_unpinned(&self, settings: &Settings) -> Result<u64> {
        let removed = self.store.clear_unpinned()? + self.forget_secrets() as u64;
        self.record(
            settings,
            NewAuditEvent::of(AuditKind::HistoryCleared, clamp_count(removed)),
        );
        Ok(removed)
    }

    pub fn count(&self) -> Result<u64> {
        self.store.count()
    }

    /// Removes what the limits of the settings no longer have room for.
    pub fn purge(&self, settings: &Settings, now: i64) -> Result<u64> {
        self.make_room(settings, now, None)
    }

    /// Removes the entries that are older than the settings keep them and,
    /// unless the settings say to remove nothing, the oldest ones over the
    /// count and the size. A pinned entry is never removed. The caller that
    /// has just measured the history hands its `usage` over.
    fn make_room(&self, settings: &Settings, now: i64, usage: Option<Usage>) -> Result<u64> {
        self.expire_memory(now);
        let mut removed = 0;
        if let Some(days) = settings.history_max_age_days {
            let cutoff = now.saturating_sub(i64::from(days) * 86_400_000);
            removed += self.store.purge_older(cutoff)?;
        }
        if settings.history_overflow == Overflow::Stop || !limited(settings) {
            return Ok(removed);
        }
        let usage = match usage {
            Some(usage) if removed == 0 => usage,
            _ => self.store.usage()?,
        };
        let (entries, bytes) = over(&usage, settings);
        Ok(removed + self.store.free(entries, bytes)?)
    }

    fn expire_memory(&self, now: i64) {
        let mut memory = lock(&self.memory);
        // Nearly always nothing has run out, and nothing is moved.
        if memory.iter().all(|item| item.expires_at > now) {
            return;
        }
        let (kept, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut *memory)
            .into_iter()
            .partition(|item| item.expires_at > now);
        *memory = kept;
        gone.into_iter().for_each(wipe);
    }

    /// Wipes every secret kept in memory. Returns how many there were.
    fn forget_secrets(&self) -> usize {
        let gone: Vec<MemorySecret> = lock(&self.memory).drain(..).collect();
        let count = gone.len();
        gone.into_iter().for_each(wipe);
        count
    }

    /// Empties the clipboard of the system and wipes the secrets kept in
    /// memory: after it nothing the user copied is at hand any more. With
    /// `system_history` the history the system keeps itself is emptied too.
    pub fn clear_clipboard(
        &self,
        clipboard: &dyn Clipboard,
        settings: &Settings,
        system_history: bool,
    ) -> Result<()> {
        // The secrets go first: whatever the clipboard answers, they are gone.
        self.forget_secrets();
        clipboard.clear()?;
        if system_history {
            clipboard.clear_system_history()?;
        }
        self.record(settings, NewAuditEvent::of(AuditKind::ClipboardCleared, 0));
        Ok(())
    }

    /// The kept entries the settings no longer allow to keep: secrets on
    /// the disk when they may only live in memory or not at all, and
    /// guessed passwords when those are not to be kept.
    fn unwanted(&self, settings: &Settings) -> Result<Vec<i64>> {
        Ok(self
            .store
            .secrets()?
            .into_iter()
            .filter(|(_, secret)| {
                if secret.is_reliable() {
                    settings.secret_policy != SecretPolicy::Keep
                } else {
                    !settings.store_weak_secrets
                }
            })
            .map(|(id, _)| id)
            .collect())
    }

    /// How many kept entries [`History::enforce`] would remove with these
    /// settings. The interface asks the user before it lets that happen.
    pub fn unwanted_count(&self, settings: &Settings) -> Result<u64> {
        Ok(self.unwanted(settings)?.len() as u64)
    }

    /// Makes what is kept agree with the settings at once: removes the
    /// secrets that may not be on the disk any more and shortens or ends
    /// the life of the ones in memory.
    pub fn enforce(&self, settings: &Settings) -> Result<u64> {
        let now = now_ms();
        {
            let mut memory = lock(&self.memory);
            match settings.secret_policy {
                SecretPolicy::Never => memory.drain(..).for_each(wipe),
                SecretPolicy::Memory | SecretPolicy::Keep => {
                    let latest = now + i64::from(settings.secret_ttl_secs) * 1000;
                    for item in memory.iter_mut() {
                        item.expires_at = item.expires_at.min(latest);
                    }
                }
            }
        }
        let doomed = self.unwanted(settings)?;
        let removed = self.store.delete_many(&doomed)?;
        if removed > 0 {
            self.record(
                settings,
                NewAuditEvent {
                    secret: true,
                    ..NewAuditEvent::of(AuditKind::Deleted, clamp_count(removed))
                },
            );
        }
        Ok(removed)
    }

    /// How many texts the batch copy has gathered; `None` when it is off.
    pub fn batch_count(&self) -> Option<usize> {
        lock(&self.batch).as_ref().map(Vec::len)
    }

    /// Starts gathering the texts that are copied from now on.
    pub fn batch_start(&self) {
        *lock(&self.batch) = Some(Vec::new());
    }

    /// Ends the gathering and keeps the gathered texts as one entry, joined
    /// with the separator of the settings. `None` when nothing was gathered.
    pub fn batch_finish(&self, settings: &Settings) -> Result<Option<Entry>> {
        let texts = lock(&self.batch).take().unwrap_or_default();
        if texts.is_empty() {
            return Ok(None);
        }
        self.add_text(&texts.join(&settings.batch_separator), settings)
    }

    /// Lines of the journal of actions, the newest first.
    pub fn journal(&self, limit: u32, before: Option<i64>) -> Result<Vec<AuditEvent>> {
        self.store.journal(limit, before)
    }

    pub fn clear_journal(&self) -> Result<u64> {
        self.store.clear_journal()
    }

    /// Writes a line into the journal when the user keeps one. The journal
    /// is not worth failing a copy or a paste for: a line that cannot be
    /// written is reported in the log and skipped.
    pub fn record(&self, settings: &Settings, event: NewAuditEvent) {
        if !settings.journal {
            return;
        }
        if let Err(error) = self.store.record(&event, now_ms()) {
            tracing::warn!("the journal could not be written: {error}");
        }
    }
}

/// Overwrites the text of a secret before its memory is given back.
fn wipe(mut secret: MemorySecret) {
    let mut bytes = std::mem::take(&mut secret.entry.text).into_bytes();
    bytes.fill(0);
    // Nothing reads the zeros; this keeps the compiler from dropping them.
    std::hint::black_box(&bytes);
}

/// The entry as a list may show it: without the text of a secret.
fn masked(mut entry: Entry) -> Entry {
    if entry.masked {
        entry.text.clear();
        MASK.clone_into(&mut entry.preview);
    }
    entry
}

/// A line of the journal about one entry.
fn event_of(kind: AuditKind, entry: &Entry, app: &str) -> NewAuditEvent {
    let secret = entry.secret.is_secret();
    NewAuditEvent {
        kind,
        content: Some(entry.kind),
        preview: if secret {
            String::new()
        } else {
            entry.preview.clone()
        },
        app: if app.is_empty() {
            entry.source_app.clone()
        } else {
            app.to_owned()
        },
        size_bytes: entry.size_bytes,
        secret,
        count: 1,
    }
}

fn clamp_count(count: u64) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

fn memory_entry(new_entry: &NewEntry, now: i64) -> Entry {
    // Negative ids mark memory-only rows so they never collide with SQLite ids.
    static NEXT: AtomicI64 = AtomicI64::new(-1);
    let id = NEXT.fetch_sub(1, Ordering::SeqCst);
    Entry {
        id,
        kind: new_entry.kind,
        text: new_entry.text.clone(),
        preview: String::from(MASK),
        hash: new_entry.hash.clone(),
        source_app: new_entry.source_app.clone(),
        language: new_entry.language.clone(),
        pinned: false,
        secret: new_entry.secret,
        masked: true,
        uses: 0,
        size_bytes: new_entry.size_bytes,
        created_at: now,
        used_at: now,
        image_path: None,
        rich: false,
        tags: Vec::new(),
    }
}

/// Makes an entry of what the clipboard held. `None` for nothing to keep.
pub(crate) fn raw_to_new(raw: RawClip, settings: &Settings) -> Result<Option<NewEntry>> {
    let max_text = settings.max_text_kb as usize * 1024;
    match raw.kind {
        RawKind::Empty => Ok(None),
        RawKind::Image => {
            let Some(image) = raw.image.filter(|image| !image.bytes.is_empty()) else {
                return Ok(None);
            };
            let picture = pictures::normalize(&image)?;
            if picture.png.len() > settings.max_image_mb as usize * 1024 * 1024 {
                return Ok(None);
            }
            Ok(Some(NewEntry {
                kind: ContentKind::Image,
                // The size in pixels is what tells one picture from another in a list.
                preview: format!("{}×{}", picture.width, picture.height),
                hash: hash_bytes(&picture.png),
                source_app: raw.source_app,
                size_bytes: picture.png.len() as u64,
                image_bytes: Some(picture.png),
                image_ext: Some(String::from("png")),
                ..NewEntry::text("")
            }))
        }
        RawKind::Files => {
            let text = raw.files.join("\n");
            if text.is_empty() || text.len() > max_text {
                return Ok(None);
            }
            Ok(Some(NewEntry {
                kind: ContentKind::Files,
                source_app: raw.source_app,
                ..NewEntry::text(text)
            }))
        }
        RawKind::Html | RawKind::Rtf | RawKind::Text => {
            let text = if !raw.text.is_empty() {
                raw.text
            } else if !raw.html.is_empty() {
                html::to_text(&raw.html)
            } else {
                rtf::to_text(raw.rtf.as_bytes())
            };
            if text.trim().is_empty() || text.len() > max_text {
                return Ok(None);
            }
            let classified = classify_text_with(
                &text,
                Options {
                    passport: settings.detect_passport,
                },
            );
            let kind = match raw.kind {
                RawKind::Html if classified.kind == ContentKind::Text => ContentKind::Html,
                RawKind::Rtf if classified.kind == ContentKind::Text => ContentKind::Rtf,
                _ => classified.kind,
            };
            // A secret is kept once, as its text; and formatting that
            // outweighs the text many times over is not worth its room.
            let rich_limit = text.len().saturating_mul(RICH_FACTOR).max(4096);
            let kept = |form: String| {
                if classified.masked || form.len() > rich_limit {
                    String::new()
                } else {
                    form
                }
            };
            Ok(Some(NewEntry {
                kind,
                preview: if classified.masked {
                    String::from(MASK)
                } else {
                    preview_of(&text, PREVIEW_CHARS)
                },
                hash: hash_text(&text),
                size_bytes: text.len() as u64,
                source_app: raw.source_app,
                language: classified.language,
                secret: classified.secret,
                masked: classified.masked,
                html: kept(raw.html),
                rtf: kept(raw.rtf),
                image_bytes: None,
                image_ext: None,
                text,
            }))
        }
    }
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_millis() as i64)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Watches `clipboard` and writes captures into `history` until the channel closes.
pub fn pump(clipboard: &dyn Clipboard, history: &History, settings: &Settings) -> Result<()> {
    let rx = clipboard.watch()?;
    while let Ok(raw) = rx.recv() {
        if let Err(error) = history.ingest(raw, settings) {
            tracing::warn!("clipboard ingest failed: {error}");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
