//! The entries of the history and what is done with them.

use std::path::PathBuf;
use std::sync::mpsc;

use serde::{Deserialize, Serialize};
use tauri::Window;

use clipit_capture::drag::{self, Dragged};
use clipit_capture::focus::{self, Target, WindowInfo};
use clipit_core::{
    AuditEvent, ContentKind, Entry, Error, PasteAs, Result, SearchMode, Sort, Step, Tag,
};
use clipit_engine::highlight::Span;
use clipit_engine::{actions, Asker, Cursor, HistoryUsage, Query, Settings};

use super::CoreState;
use crate::app::{Batch, BatchState, Change, Pasted};
use crate::shell::window;

/// A page of a list when the interface does not say how long.
const DEFAULT_PAGE: u32 = 60;
/// The most highlighted lines one request gets.
const MAX_LINES: usize = 400;
/// The most lines of the journal one request gets.
const MAX_JOURNAL: u32 = 500;

/// What a list of the interface asks for. An empty `text` lists everything
/// the filters let through.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PageQuery {
    pub text: String,
    pub mode: SearchMode,
    pub sort: Sort,
    /// Kinds to show; empty for all of them.
    pub kinds: Vec<ContentKind>,
    pub tag: Option<String>,
    pub pinned_only: bool,
    /// Entries used at this moment or later, Unix milliseconds.
    pub since: Option<i64>,
    /// Entries used before this moment.
    pub until: Option<i64>,
    pub limit: u32,
    /// The end of the previous page.
    pub after: Option<Cursor>,
}

impl From<PageQuery> for Query {
    fn from(asked: PageQuery) -> Self {
        Query {
            text: asked.text,
            mode: asked.mode,
            sort: asked.sort,
            kinds: asked.kinds,
            tag: asked.tag.filter(|tag| !tag.trim().is_empty()),
            pinned_only: asked.pinned_only,
            since: asked.since,
            until: asked.until,
            limit: if asked.limit == 0 {
                DEFAULT_PAGE
            } else {
                asked.limit
            },
            after: asked.after,
            // A list shows the first characters; the text comes with the entry.
            full: false,
        }
    }
}

/// One page of a list.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageView {
    pub entries: Vec<Entry>,
    /// Where the next page starts; `None` when this one is the last.
    pub next: Option<Cursor>,
}

/// Lines of a text cut into coloured pieces.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Highlighted {
    /// How many lines the text has.
    pub total: usize,
    /// The number of the first line returned, from zero.
    pub from: usize,
    pub lines: Vec<Vec<Span>>,
}

fn asker_of(window: &Window) -> Asker {
    match window.label() {
        window::OVERLAY => Asker::Overlay,
        window::MAIN => Asker::Main,
        _ => Asker::Other,
    }
}

/// One page of the history or of a search in it. A search this window
/// started earlier and that is still running ends as `cancelled`.
#[tauri::command(async)]
pub fn history_page(core: CoreState<'_>, window: Window, query: PageQuery) -> Result<PageView> {
    let query = Query::from(query);
    let history = &core.engine.history;
    let page = if query.text.trim().is_empty() {
        history.list(&query)?
    } else {
        history.search(&query, asker_of(&window))?
    };
    Ok(PageView {
        entries: page.entries,
        next: page.next,
    })
}

/// How much the history holds, and whether a new copy has room in it.
#[tauri::command(async)]
pub fn history_usage(core: CoreState<'_>) -> Result<HistoryUsage> {
    core.history_usage()
}

/// The entry with its text. The text of a secret comes only with `reveal`:
/// the user asked to see it.
#[tauri::command(async)]
pub fn entry_get(core: CoreState<'_>, id: i64, reveal: bool) -> Result<Option<Entry>> {
    core.engine.history.view(id, reveal)
}

/// `count` lines of the text of an entry from line `from`, cut into
/// coloured pieces: the preview asks for the lines it shows.
#[tauri::command(async)]
pub fn entry_highlight(
    core: CoreState<'_>,
    id: i64,
    from: usize,
    count: usize,
) -> Result<Highlighted> {
    let lines = core.engine.history.highlighted(id)?;
    let from = from.min(lines.len());
    let to = from.saturating_add(count.min(MAX_LINES)).min(lines.len());
    Ok(Highlighted {
        total: lines.len(),
        from,
        lines: lines[from..to].to_vec(),
    })
}

#[tauri::command(async)]
pub fn entry_delete(core: CoreState<'_>, id: i64) -> Result<bool> {
    let deleted = core.engine.history.delete(id, &core.engine.settings())?;
    if deleted {
        core.changed(Change::Removed { id });
    }
    Ok(deleted)
}

#[tauri::command(async)]
pub fn entry_pin(core: CoreState<'_>, id: i64, pinned: bool) -> Result<Option<Entry>> {
    let entry = core.engine.history.pin(id, pinned)?;
    if let Some(entry) = &entry {
        core.changed(Change::upsert(entry.clone()));
    }
    Ok(entry)
}

/// Gives an entry exactly these tags.
#[tauri::command(async)]
pub fn entry_set_tags(core: CoreState<'_>, id: i64, tags: Vec<String>) -> Result<Option<Entry>> {
    let entry = core.engine.history.set_tags(id, &tags)?;
    if let Some(entry) = &entry {
        core.changed(Change::upsert(entry.clone()));
        core.library_changed("tags");
    }
    Ok(entry)
}

#[tauri::command(async)]
pub fn tags_list(core: CoreState<'_>) -> Result<Vec<Tag>> {
    core.engine.history.tags()
}

#[tauri::command(async)]
pub fn tag_rename(core: CoreState<'_>, id: i64, name: String) -> Result<()> {
    core.engine.history.store().rename_tag(id, &name)?;
    core.library_changed("tags");
    // The entries carry the names of their tags.
    core.changed(Change::Reset);
    Ok(())
}

#[tauri::command(async)]
pub fn tag_delete(core: CoreState<'_>, id: i64) -> Result<bool> {
    let deleted = core.engine.history.store().delete_tag(id)?;
    if deleted {
        core.library_changed("tags");
        core.changed(Change::Reset);
    }
    Ok(deleted)
}

/// Removes everything that is not pinned. The interface asks the user first.
#[tauri::command(async)]
pub fn history_clear(core: CoreState<'_>) -> Result<u64> {
    core.clear_history()
}

/// Empties the clipboard of the system and wipes the secrets kept in memory.
#[tauri::command(async)]
pub fn clipboard_clear(core: CoreState<'_>) -> Result<()> {
    core.clear_clipboard()
}

/// Puts an entry on the clipboard without pasting it, in the form asked
/// for and after the steps of an action.
#[tauri::command(async)]
pub fn entry_copy(
    core: CoreState<'_>,
    id: i64,
    form: Option<PasteAs>,
    steps: Option<Vec<Step>>,
) -> Result<()> {
    core.copy_entry(id, form.unwrap_or_default(), &steps.unwrap_or_default())
}

/// Pastes an entry: without `targets`, into the window the user was typing
/// in when the overlay opened; with them, into each of these windows in turn.
#[tauri::command(async)]
pub fn entry_paste(
    core: CoreState<'_>,
    id: i64,
    form: Option<PasteAs>,
    steps: Option<Vec<Step>>,
    targets: Option<Vec<Target>>,
) -> Result<Pasted> {
    core.paste_entry(
        id,
        form.unwrap_or_default(),
        &steps.unwrap_or_default(),
        targets,
    )
}

/// The text of an entry after the steps of an action, to show before it is used.
#[tauri::command(async)]
pub fn entry_transformed(core: CoreState<'_>, id: i64, steps: Vec<Step>) -> Result<String> {
    core.engine.history.transformed(id, &steps)
}

/// A text after the steps of an action: the editor of actions tries them out.
#[tauri::command(async)]
pub fn steps_try(core: CoreState<'_>, text: String, steps: Vec<Step>) -> Result<String> {
    actions::apply(core.engine.history.store(), &text, &steps)
}

/// The windows of other programs an entry can be pasted into.
#[tauri::command(async)]
pub fn windows_list() -> Vec<WindowInfo> {
    focus::windows()
}

/// The text on the picture of an entry, read by the system.
#[tauri::command(async)]
pub fn entry_ocr(core: CoreState<'_>, id: i64) -> Result<String> {
    let language = core.engine.settings().ocr_language;
    core.engine.history.recognize(id, &language)
}

/// The texts of the QR codes on the picture of an entry.
#[tauri::command(async)]
pub fn entry_qr_texts(core: CoreState<'_>, id: i64) -> Result<Vec<String>> {
    core.engine.history.qr_texts(id)
}

/// Puts a text ClipIt made (read from a picture, taken out of a QR code)
/// on the clipboard and keeps it in the history like a copy.
#[tauri::command(async)]
pub fn text_copy(core: CoreState<'_>, text: String) -> Result<()> {
    core.clipboard.write_text(&text)?;
    // ClipIt's own writes are not captured, so the text is kept here.
    if let Some(entry) = core
        .engine
        .history
        .add_text(&text, &core.engine.settings())?
    {
        core.changed(Change::upsert(entry));
    }
    Ok(())
}

/// What an entry is dragged out as: a picture as its file, files as
/// themselves, anything else as text. A secret is not dragged anywhere.
fn dragged(core: &CoreState<'_>, id: i64) -> Result<Dragged> {
    let entry = core
        .engine
        .history
        .get(id)?
        .ok_or_else(|| Error::new("notFound").with("id", id))?;
    if entry.masked {
        return Err(Error::new("secretHidden").with("id", id));
    }
    Ok(match (entry.kind, entry.image_path) {
        (ContentKind::Image, Some(picture)) => {
            Dragged::Files(vec![core.engine.history.store().blob_path(&picture)])
        }
        (ContentKind::Image, None) => return Err(Error::new("notFound").with("id", id)),
        (ContentKind::Files, _) => Dragged::Files(entry.text.lines().map(PathBuf::from).collect()),
        _ => Dragged::Text(entry.text),
    })
}

/// Starts dragging an entry out of the window, while the mouse button that
/// began the drag is still held. Returns when the drag has begun (macOS)
/// or ended (Windows).
#[tauri::command(async)]
pub fn entry_drag(core: CoreState<'_>, id: i64) -> Result<()> {
    let what = dragged(&core, id)?;
    let (done, outcome) = mpsc::channel();
    // The system takes a drag only from the thread the windows live on.
    core.app()
        .run_on_main_thread(move || {
            let _ = done.send(drag::start(what));
        })
        .map_err(|error| Error::new("dragFailed").detail(error))?;
    outcome
        .recv()
        .map_err(|error| Error::new("dragFailed").detail(error))?
}

/// Turns the recording of the clipboard off or on.
#[tauri::command(async)]
pub fn incognito_set(core: CoreState<'_>, enabled: bool) -> Result<Settings> {
    core.set_incognito(enabled)
}

/// Starts the gathering of several copies into one entry, or ends it.
#[tauri::command(async)]
pub fn batch_toggle(core: CoreState<'_>) -> Result<Batch> {
    core.toggle_batch()
}

#[tauri::command(async)]
pub fn batch_state(core: CoreState<'_>) -> BatchState {
    core.batch_state()
}

/// Lines of the journal of actions, the newest first; `before` is the
/// number of the last line of the previous page.
#[tauri::command(async)]
pub fn journal_list(
    core: CoreState<'_>,
    limit: u32,
    before: Option<i64>,
) -> Result<Vec<AuditEvent>> {
    core.engine
        .history
        .journal(limit.clamp(1, MAX_JOURNAL), before)
}

#[tauri::command(async)]
pub fn journal_clear(core: CoreState<'_>) -> Result<u64> {
    core.engine.history.clear_journal()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_of_the_interface_becomes_a_query_of_the_history() {
        let asked: PageQuery = serde_json::from_value(serde_json::json!({
            "text": "invoice",
            "mode": "fuzzy",
            "sort": "frequent",
            "kinds": ["link", "code"],
            "tag": "work",
            "pinnedOnly": true,
            "since": 1000,
            "limit": 25,
            "after": { "pinned": false, "key": 77, "id": 5 }
        }))
        .unwrap();
        let query = Query::from(asked);
        assert_eq!(query.text, "invoice");
        assert_eq!(query.mode, SearchMode::Fuzzy);
        assert_eq!(query.sort, Sort::Frequent);
        assert_eq!(query.kinds, [ContentKind::Link, ContentKind::Code]);
        assert_eq!(query.tag.as_deref(), Some("work"));
        assert!(query.pinned_only && !query.full);
        assert_eq!(
            (query.since, query.until, query.limit),
            (Some(1000), None, 25)
        );
        assert_eq!(
            query.after,
            Some(Cursor {
                pinned: false,
                key: 77,
                id: 5
            })
        );
    }

    #[test]
    fn a_request_that_says_nothing_lists_the_first_page() {
        let asked: PageQuery = serde_json::from_value(serde_json::json!({ "tag": "  " })).unwrap();
        let query = Query::from(asked);
        assert_eq!(
            query,
            Query {
                limit: DEFAULT_PAGE,
                ..Query::default()
            }
        );
    }

    #[test]
    fn the_steps_of_an_action_are_read_as_the_interface_writes_them() {
        let steps: Vec<Step> = serde_json::from_value(serde_json::json!([
            { "kind": "upper" },
            { "kind": "regexReplace", "pattern": "a+", "replacement": "b" },
            { "script": 7 }
        ]))
        .unwrap();
        assert_eq!(steps.len(), 3);
        assert_eq!(steps[2], Step::Script { script: 7 });
        let form: PasteAs = serde_json::from_value(serde_json::json!("markdown")).unwrap();
        assert_eq!(form, PasteAs::Markdown);
    }
}
