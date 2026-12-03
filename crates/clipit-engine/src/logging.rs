//! Log files: one file per day under the `logs` folder, a week kept.
//!
//! What was copied never goes to the log: messages name kinds, sizes and
//! identifiers, not content.

use std::path::Path;

use tracing::Level;
use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling::{RollingFileAppender, Rotation};

/// Days of logs kept on disk.
const KEPT_FILES: usize = 7;

/// Starts logging into `folder`. The returned guard flushes the log when it
/// is dropped, so the caller keeps it until the process ends. `None` means
/// logging could not start; the application works without it.
pub fn init(folder: &Path, verbose: bool) -> Option<WorkerGuard> {
    let appender = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix("clipit")
        .filename_suffix("log")
        .max_log_files(KEPT_FILES)
        .build(folder)
        .ok()?;
    let (writer, guard) = tracing_appender::non_blocking(appender);
    let level = if verbose { Level::DEBUG } else { Level::INFO };
    tracing_subscriber::fmt()
        .with_writer(writer)
        .with_ansi(false)
        .with_max_level(level)
        .try_init()
        .ok()?;
    Some(guard)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn messages_reach_a_file_of_the_folder_and_a_second_start_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let guard = init(folder.path(), true).expect("the first start succeeds");
        tracing::info!(kind = "text", "entry stored");
        // Dropping the guard writes what is still in memory.
        drop(guard);
        let written: String = fs::read_dir(folder.path())
            .unwrap()
            .map(|entry| fs::read_to_string(entry.unwrap().path()).unwrap())
            .collect();
        assert!(written.contains("entry stored"), "{written}");

        // One process has one log: the second start changes nothing.
        assert!(init(folder.path(), false).is_none());
    }

    #[test]
    fn a_folder_that_cannot_be_made_gives_no_log() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("file");
        fs::write(&file, "").unwrap();
        assert!(init(&file.join("logs"), false).is_none());
    }
}
