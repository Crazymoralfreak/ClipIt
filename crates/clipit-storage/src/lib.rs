//! SQLite history for ClipIt.
//!
//! One database file and a folder of image blobs. Deduplication is by content
//! hash: copying the same thing again only moves the existing row to the top.
//!
//! Everything is written through one connection. Reading goes through
//! connections of its own, so a long search does not hold back a capture and
//! a capture does not hold back the list: the write-ahead log lets both run
//! at the same time.

#![forbid(unsafe_code)]

mod audit;
mod entries;
mod library;
mod pool;
mod query;
mod schema;
mod tags;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use clipit_core::{Error, Result};
use rusqlite::Connection;

pub use crate::audit::MAX_AUDIT_ROWS;
pub use crate::entries::{Origin, Usage};
pub use crate::library::{MAX_BODY_BYTES, MAX_NAME_CHARS, MAX_STEPS};
pub use crate::query::{Cursor, Page, Query};
pub use crate::schema::SCHEMA_VERSION;
pub use crate::tags::MAX_TAGS;

use crate::pool::{Reader, Readers};

/// How long a connection waits for another one before it reports the file as busy.
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// How many prepared statements a connection keeps ready.
const STATEMENT_CACHE: usize = 64;

/// Opened history database and its blob folder.
pub struct Store {
    writer: Mutex<Connection>,
    readers: Readers,
    blobs_dir: PathBuf,
}

impl Store {
    /// Opens or creates the database at `db_path`. Image files live under `blobs_dir`.
    pub fn open(db_path: &Path, blobs_dir: &Path) -> Result<Self> {
        if let Some(parent) = db_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::create_dir_all(blobs_dir)?;
        let mut writer = Connection::open(db_path).map_err(db_error)?;
        writer.busy_timeout(BUSY_TIMEOUT).map_err(db_error)?;
        writer.set_prepared_statement_cache_capacity(STATEMENT_CACHE);
        writer
            .execute_batch(
                "PRAGMA journal_mode=WAL;
                 PRAGMA synchronous=NORMAL;
                 PRAGMA foreign_keys=ON;
                 PRAGMA secure_delete=ON;
                 PRAGMA temp_store=MEMORY;",
            )
            .map_err(db_error)?;
        schema::migrate(&mut writer)?;
        Ok(Self {
            writer: Mutex::new(writer),
            readers: Readers::new(db_path),
            blobs_dir: blobs_dir.to_path_buf(),
        })
    }

    /// The connection everything is written through.
    fn writer(&self) -> MutexGuard<'_, Connection> {
        self.writer.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A connection to read with; it goes back to the pool when dropped.
    fn reader(&self) -> Result<Reader<'_>> {
        self.readers.take()
    }
}

fn db_error(error: rusqlite::Error) -> Error {
    Error::new("db").detail(error)
}

/// What a row holds under a name the program does not know: the file was
/// damaged or written by something else.
fn bad_column(index: usize, what: &str, value: &str) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        index,
        rusqlite::types::Type::Text,
        Box::new(Error::new("badFile").detail(format!("unknown {what} {value}"))),
    )
}

#[cfg(test)]
mod tests;
