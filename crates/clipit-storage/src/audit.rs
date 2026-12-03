//! The journal of actions: what was copied, pasted and removed, and when.
//!
//! The content of a secret never gets here. The caller is trusted to leave
//! the preview of a secret empty, and this module makes sure of it once more.

use clipit_core::{AuditEvent, AuditKind, ContentKind, NewAuditEvent, Result};
use rusqlite::params;

use crate::{bad_column, db_error, Store};

/// How many lines the journal keeps; older ones are dropped.
pub const MAX_AUDIT_ROWS: i64 = 5000;

/// The longest preview a line keeps, in characters.
const PREVIEW_CHARS: usize = 80;

impl Store {
    /// Writes a line into the journal and drops the lines that no longer fit.
    pub fn record(&self, event: &NewAuditEvent, now_ms: i64) -> Result<()> {
        let preview: String = if event.secret {
            String::new()
        } else {
            event.preview.chars().take(PREVIEW_CHARS).collect()
        };
        // One transaction for the line and the trimming: one write to the log.
        let mut conn = self.writer();
        let tx = conn.transaction().map_err(db_error)?;
        tx.prepare_cached(
            "INSERT INTO audit(at, kind, content, preview, app, size_bytes, secret, count)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )
        .and_then(|mut statement| {
            statement.execute(params![
                now_ms,
                event.kind.as_str(),
                event.content.map(ContentKind::as_str),
                preview,
                event.app,
                event.size_bytes as i64,
                event.secret,
                event.count,
            ])
        })
        .map_err(db_error)?;
        let newest = tx.last_insert_rowid();
        tx.prepare_cached("DELETE FROM audit WHERE id <= ?1")
            .and_then(|mut statement| statement.execute([newest - MAX_AUDIT_ROWS]))
            .map_err(db_error)?;
        tx.commit().map_err(db_error)
    }

    /// Lines of the journal, the newest first. `before` is the number of the
    /// last line of the previous page.
    pub fn journal(&self, limit: u32, before: Option<i64>) -> Result<Vec<AuditEvent>> {
        let conn = self.reader()?;
        let mut statement = conn
            .prepare_cached(
                "SELECT id, at, kind, content, preview, app, size_bytes, secret, count
                 FROM audit WHERE id < ?1 ORDER BY id DESC LIMIT ?2",
            )
            .map_err(db_error)?;
        let rows = statement
            .query_map(
                params![before.unwrap_or(i64::MAX), limit.clamp(1, 500)],
                |row| {
                    let kind: String = row.get(2)?;
                    let content: Option<String> = row.get(3)?;
                    Ok(AuditEvent {
                        id: row.get(0)?,
                        at: row.get(1)?,
                        kind: AuditKind::parse(&kind)
                            .ok_or_else(|| bad_column(2, "action", &kind))?,
                        content: content
                            .map(|name| {
                                ContentKind::parse(&name)
                                    .ok_or_else(|| bad_column(3, "kind", &name))
                            })
                            .transpose()?,
                        preview: row.get(4)?,
                        app: row.get(5)?,
                        size_bytes: row.get::<_, i64>(6)? as u64,
                        secret: row.get(7)?,
                        count: row.get(8)?,
                    })
                },
            )
            .map_err(db_error)?;
        rows.collect::<rusqlite::Result<_>>().map_err(db_error)
    }

    /// Empties the journal. Says how many lines it had.
    pub fn clear_journal(&self) -> Result<u64> {
        let removed = self
            .writer()
            .execute("DELETE FROM audit", [])
            .map_err(db_error)?;
        Ok(removed as u64)
    }
}
