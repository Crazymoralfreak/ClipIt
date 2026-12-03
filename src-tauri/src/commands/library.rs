//! What the user keeps beside the history: snippets with variables, scripts
//! in Lua and chains of actions.

use std::collections::BTreeMap;

use clipit_core::template::{Rendered, Variable};
use clipit_core::{Action, Result, Script, Snippet, Step};
use clipit_engine::history::now_ms;
use clipit_engine::{actions, scripts, snippets};

use super::CoreState;
use crate::app::{Core, Pasted};

/// The text on the clipboard, for the `{clipboard}` of a snippet.
fn clipboard_text(core: &Core) -> String {
    core.clipboard
        .read()
        .ok()
        .flatten()
        .map_or_default(|clip| clip.text)
}

// Snippets

#[tauri::command(async)]
pub fn snippets_list(core: CoreState<'_>) -> Result<Vec<Snippet>> {
    core.engine.history.store().snippets()
}

/// Keeps a new snippet, or changes the one with this number.
#[tauri::command(async)]
pub fn snippet_save(
    core: CoreState<'_>,
    id: Option<i64>,
    name: String,
    body: String,
    tags: Vec<String>,
) -> Result<Snippet> {
    let snippet = core
        .engine
        .history
        .store()
        .save_snippet(id, &name, &body, &tags, now_ms())?;
    core.library_changed("snippets");
    Ok(snippet)
}

#[tauri::command(async)]
pub fn snippet_delete(core: CoreState<'_>, id: i64) -> Result<bool> {
    let deleted = core.engine.history.store().delete_snippet(id)?;
    if deleted {
        core.library_changed("snippets");
    }
    Ok(deleted)
}

/// The values the user is asked for before this text is pasted.
#[tauri::command(async)]
pub fn snippet_variables(body: String) -> Vec<Variable> {
    snippets::variables(&body)
}

/// A text with every variable filled in, to show while it is written.
#[tauri::command(async)]
pub fn snippet_render(
    core: CoreState<'_>,
    body: String,
    values: BTreeMap<String, String>,
) -> Rendered {
    snippets::render(&body, &clipboard_text(&core), values)
}

fn filled(core: &Core, id: i64, values: BTreeMap<String, String>) -> Result<Rendered> {
    let rendered = snippets::fill(
        core.engine.history.store(),
        id,
        &clipboard_text(core),
        values,
    )?;
    // The use is counted: the list of snippets shows it.
    core.library_changed("snippets");
    Ok(rendered)
}

/// Fills a snippet in and puts it on the clipboard.
#[tauri::command(async)]
pub fn snippet_copy(core: CoreState<'_>, id: i64, values: BTreeMap<String, String>) -> Result<()> {
    let rendered = filled(&core, id, values)?;
    core.clipboard.write_text(&rendered.text)
}

/// Fills a snippet in and pastes it into the window the user was typing in
/// when the overlay opened; the cursor goes where the snippet asks for it.
#[tauri::command(async)]
pub fn snippet_paste(
    core: CoreState<'_>,
    id: i64,
    values: BTreeMap<String, String>,
) -> Result<Pasted> {
    let rendered = filled(&core, id, values)?;
    core.paste_text(&rendered.text, rendered.cursor_back)
}

// Scripts

#[tauri::command(async)]
pub fn scripts_list(core: CoreState<'_>) -> Result<Vec<Script>> {
    core.engine.history.store().scripts()
}

/// Keeps a new script, or changes the one with this number. A script that
/// does not read as Lua is refused.
#[tauri::command(async)]
pub fn script_save(
    core: CoreState<'_>,
    id: Option<i64>,
    name: String,
    source: String,
) -> Result<Script> {
    scripts::check(&source)?;
    let script = core
        .engine
        .history
        .store()
        .save_script(id, &name, &source, now_ms())?;
    core.library_changed("scripts");
    Ok(script)
}

/// Removes a script. One that an action still uses is refused with `scriptInUse`.
#[tauri::command(async)]
pub fn script_delete(core: CoreState<'_>, id: i64) -> Result<bool> {
    let deleted = core.engine.history.store().delete_script(id)?;
    if deleted {
        core.library_changed("scripts");
    }
    Ok(deleted)
}

/// Runs a script that is being written on a sample text.
#[tauri::command(async)]
pub fn script_try(source: String, input: String) -> Result<String> {
    actions::try_script(&source, &input)
}

// Actions

#[tauri::command(async)]
pub fn actions_list(core: CoreState<'_>) -> Result<Vec<Action>> {
    core.engine.history.store().actions()
}

/// Keeps a new chain of steps, or changes the one with this number.
#[tauri::command(async)]
pub fn action_save(
    core: CoreState<'_>,
    id: Option<i64>,
    name: String,
    steps: Vec<Step>,
) -> Result<Action> {
    let action = core
        .engine
        .history
        .store()
        .save_action(id, &name, &steps, now_ms())?;
    core.library_changed("actions");
    Ok(action)
}

#[tauri::command(async)]
pub fn action_delete(core: CoreState<'_>, id: i64) -> Result<bool> {
    let deleted = core.engine.history.store().delete_action(id)?;
    if deleted {
        core.library_changed("actions");
    }
    Ok(deleted)
}
