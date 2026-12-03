//! Export and import through the file dialogs of the system. The interface
//! never names a path: the user picks the file, and only the core sees it.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rfd::AsyncFileDialog;
use tauri::WebviewWindow;

use clipit_core::{Error, Result};
use clipit_engine::transfer::{self, Format};
use clipit_engine::{snippets, Engine};

use super::CoreState;
use crate::app::{Change, Core};
use crate::shell::text::text;

const HISTORY_FILE: &str = "clipit-history";
const SNIPPETS_FILE: &str = "clipit-snippets";
/// The formats the history is exported into and imported from.
const HISTORY_FORMATS: [&str; 3] = ["json", "csv", "txt"];

fn extension(format: Format) -> &'static str {
    match format {
        Format::Json => "json",
        Format::Csv => "csv",
        Format::Txt => "txt",
    }
}

/// A dialog of the system over the window that asked for it.
fn dialog(window: &WebviewWindow, core: &Core, title_key: &str) -> AsyncFileDialog {
    AsyncFileDialog::new()
        .set_parent(window)
        .set_title(text(&core.lang(), title_key, &[]))
}

/// Asks where to save. `None` when the user closed the dialog.
async fn save_as(dialog: AsyncFileDialog, name: &str, extension: &str) -> Option<PathBuf> {
    dialog
        .set_file_name(format!("{name}.{extension}"))
        .add_filter(extension.to_uppercase(), &[extension])
        .save_file()
        .await
        .map(|file| file.path().to_path_buf())
}

/// Asks which file to read. `None` when the user closed the dialog.
async fn open(dialog: AsyncFileDialog, name: &str, extensions: &[&str]) -> Option<PathBuf> {
    dialog
        .add_filter(name, extensions)
        .pick_file()
        .await
        .map(|file| file.path().to_path_buf())
}

/// Runs the reading or writing of a file off the threads that answer the
/// interface.
async fn off_thread<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|error| Error::new("io").detail(error))?
}

fn file_failed(path: &Path, error: &io::Error) -> Error {
    Error::new("fileFailed")
        .with("path", path.display())
        .detail(error)
}

/// Writes the history into a file the user picks. Returns how many entries
/// were written; `None` when the user closed the dialog.
#[tauri::command]
pub async fn history_export(
    core: CoreState<'_>,
    window: WebviewWindow,
    format: Format,
) -> Result<Option<u64>> {
    let asked = dialog(&window, &core, "native.dialog.exportHistory");
    let Some(path) = save_as(asked, HISTORY_FILE, extension(format)).await else {
        return Ok(None);
    };
    let engine: Arc<Engine> = Arc::clone(&core.engine);
    off_thread(move || transfer::export(&engine.history, &engine.settings(), format, &path))
        .await
        .map(Some)
}

/// Takes entries in from a file the user picks; its extension says the
/// format. `None` when the user closed the dialog.
#[tauri::command]
pub async fn history_import(
    core: CoreState<'_>,
    window: WebviewWindow,
) -> Result<Option<transfer::Imported>> {
    let asked = dialog(&window, &core, "native.dialog.importHistory");
    let Some(path) = open(asked, "ClipIt", &HISTORY_FORMATS).await else {
        return Ok(None);
    };
    let format =
        Format::of_path(&path).ok_or_else(|| Error::new("badFile").with("path", path.display()))?;
    let engine: Arc<Engine> = Arc::clone(&core.engine);
    let imported =
        off_thread(move || transfer::import(&engine.history, &engine.settings(), format, &path))
            .await?;
    if imported.added > 0 {
        core.changed(Change::Reset);
        core.library_changed("tags");
    }
    Ok(Some(imported))
}

/// Writes every snippet into a file the user picks. Returns how many there
/// are; `None` when the user closed the dialog.
#[tauri::command]
pub async fn snippets_export(core: CoreState<'_>, window: WebviewWindow) -> Result<Option<usize>> {
    let asked = dialog(&window, &core, "native.dialog.exportSnippets");
    let Some(path) = save_as(asked, SNIPPETS_FILE, "json").await else {
        return Ok(None);
    };
    let engine: Arc<Engine> = Arc::clone(&core.engine);
    off_thread(move || {
        let store = engine.history.store();
        let count = store.snippets()?.len();
        fs::write(&path, snippets::export(store)?).map_err(|error| file_failed(&path, &error))?;
        Ok(count)
    })
    .await
    .map(Some)
}

/// Takes snippets in from a file the user picks. `None` when the user
/// closed the dialog.
#[tauri::command]
pub async fn snippets_import(
    core: CoreState<'_>,
    window: WebviewWindow,
) -> Result<Option<snippets::Imported>> {
    let asked = dialog(&window, &core, "native.dialog.importSnippets");
    let Some(path) = open(asked, "ClipIt", &["json"]).await else {
        return Ok(None);
    };
    let engine: Arc<Engine> = Arc::clone(&core.engine);
    let imported = off_thread(move || {
        let bytes = fs::read(&path).map_err(|error| file_failed(&path, &error))?;
        let text = String::from_utf8(bytes).map_err(|_| Error::new("badFile"))?;
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
        snippets::import(engine.history.store(), text)
    })
    .await?;
    if imported.added > 0 {
        core.library_changed("snippets");
    }
    Ok(Some(imported))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_format_of_the_history_has_its_extension() {
        for format in [Format::Json, Format::Csv, Format::Txt] {
            let name = PathBuf::from(format!("{HISTORY_FILE}.{}", extension(format)));
            assert_eq!(Format::of_path(&name), Some(format));
            assert!(HISTORY_FORMATS.contains(&extension(format)));
        }
    }
}
