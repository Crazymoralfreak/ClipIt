//! What the user keeps besides the history: snippets, scripts and action chains.

use clipit_core::{tag_name, Action, Error, Result, Script, Snippet, Step};
use rusqlite::{params, OptionalExtension, Row};

use crate::entries::TAG_SEPARATOR;
use crate::{db_error, Store};

/// The longest name of a snippet, a script or an action, in characters.
pub const MAX_NAME_CHARS: usize = 120;

/// The largest body of a snippet or source of a script, in bytes.
pub const MAX_BODY_BYTES: usize = 1024 * 1024;

/// The most steps one action may have.
pub const MAX_STEPS: usize = 32;

impl Store {
    /// Every snippet, by name.
    pub fn snippets(&self) -> Result<Vec<Snippet>> {
        let mut snippets: Vec<Snippet> = self.all(
            "SELECT id, name, body, tags, uses, created_at, updated_at FROM snippets",
            row_to_snippet,
        )?;
        snippets.sort_by_cached_key(|snippet| (snippet.name.to_lowercase(), snippet.id));
        Ok(snippets)
    }

    pub fn snippet(&self, id: i64) -> Result<Option<Snippet>> {
        self.one(
            "SELECT id, name, body, tags, uses, created_at, updated_at
             FROM snippets WHERE id = ?1",
            id,
            row_to_snippet,
        )
    }

    /// Adds a snippet, or changes the one with this number.
    pub fn save_snippet(
        &self,
        id: Option<i64>,
        name: &str,
        body: &str,
        tags: &[String],
        now_ms: i64,
    ) -> Result<Snippet> {
        let name = checked_name(name)?;
        checked_size(body)?;
        let mut clean: Vec<String> = Vec::new();
        for tag in tags.iter().filter_map(|raw| tag_name(raw)) {
            if !clean
                .iter()
                .any(|kept| kept.to_lowercase() == tag.to_lowercase())
            {
                clean.push(tag);
            }
        }
        let tags = clean.join(&TAG_SEPARATOR.to_string());
        let id = {
            let conn = self.writer();
            if let Some(id) = id {
                changed(
                    conn.execute(
                        "UPDATE snippets SET name = ?1, body = ?2, tags = ?3, updated_at = ?4
                         WHERE id = ?5",
                        params![name, body, tags, now_ms, id],
                    ),
                    id,
                )?;
                id
            } else {
                conn.execute(
                    "INSERT INTO snippets(name, body, tags, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?4)",
                    params![name, body, tags, now_ms],
                )
                .map_err(db_error)?;
                conn.last_insert_rowid()
            }
        };
        self.snippet(id)?.ok_or_else(|| gone(id))
    }

    /// Counts one more use of a snippet.
    pub fn snippet_used(&self, id: i64) -> Result<()> {
        self.writer()
            .prepare_cached("UPDATE snippets SET uses = uses + 1 WHERE id = ?1")
            .and_then(|mut statement| statement.execute([id]))
            .map(|_| ())
            .map_err(db_error)
    }

    pub fn delete_snippet(&self, id: i64) -> Result<bool> {
        self.delete_from("DELETE FROM snippets WHERE id = ?1", id)
    }

    /// Every script, by name.
    pub fn scripts(&self) -> Result<Vec<Script>> {
        let mut scripts: Vec<Script> = self.all(
            "SELECT id, name, source, updated_at FROM scripts",
            row_to_script,
        )?;
        scripts.sort_by_cached_key(|script| (script.name.to_lowercase(), script.id));
        Ok(scripts)
    }

    pub fn script(&self, id: i64) -> Result<Option<Script>> {
        self.one(
            "SELECT id, name, source, updated_at FROM scripts WHERE id = ?1",
            id,
            row_to_script,
        )
    }

    /// Adds a script, or changes the one with this number.
    pub fn save_script(
        &self,
        id: Option<i64>,
        name: &str,
        source: &str,
        now_ms: i64,
    ) -> Result<Script> {
        let name = checked_name(name)?;
        checked_size(source)?;
        let id = {
            let conn = self.writer();
            if let Some(id) = id {
                changed(
                    conn.execute(
                        "UPDATE scripts SET name = ?1, source = ?2, updated_at = ?3 WHERE id = ?4",
                        params![name, source, now_ms, id],
                    ),
                    id,
                )?;
                id
            } else {
                conn.execute(
                    "INSERT INTO scripts(name, source, updated_at) VALUES (?1, ?2, ?3)",
                    params![name, source, now_ms],
                )
                .map_err(db_error)?;
                conn.last_insert_rowid()
            }
        };
        self.script(id)?.ok_or_else(|| gone(id))
    }

    /// Removes a script. A script that is a step of an action stays: the
    /// error names the action that has to let go of it first.
    pub fn delete_script(&self, id: i64) -> Result<bool> {
        let user = self
            .actions()?
            .into_iter()
            .find(|action| action.steps.contains(&Step::Script { script: id }));
        if let Some(action) = user {
            return Err(Error::new("scriptInUse").with("name", action.name));
        }
        self.delete_from("DELETE FROM scripts WHERE id = ?1", id)
    }

    /// Every action, by name.
    pub fn actions(&self) -> Result<Vec<Action>> {
        let mut actions: Vec<Action> = self.all(
            "SELECT id, name, steps, updated_at FROM actions",
            row_to_action,
        )?;
        actions.sort_by_cached_key(|action| (action.name.to_lowercase(), action.id));
        Ok(actions)
    }

    pub fn action(&self, id: i64) -> Result<Option<Action>> {
        self.one(
            "SELECT id, name, steps, updated_at FROM actions WHERE id = ?1",
            id,
            row_to_action,
        )
    }

    /// Adds an action, or changes the one with this number.
    pub fn save_action(
        &self,
        id: Option<i64>,
        name: &str,
        steps: &[Step],
        now_ms: i64,
    ) -> Result<Action> {
        let name = checked_name(name)?;
        if steps.is_empty() {
            return Err(Error::new("noSteps"));
        }
        if steps.len() > MAX_STEPS {
            return Err(Error::new("tooManySteps").with("max", MAX_STEPS));
        }
        let written = serde_json::to_string(steps)?;
        let id = {
            let conn = self.writer();
            if let Some(id) = id {
                changed(
                    conn.execute(
                        "UPDATE actions SET name = ?1, steps = ?2, updated_at = ?3 WHERE id = ?4",
                        params![name, written, now_ms, id],
                    ),
                    id,
                )?;
                id
            } else {
                conn.execute(
                    "INSERT INTO actions(name, steps, updated_at) VALUES (?1, ?2, ?3)",
                    params![name, written, now_ms],
                )
                .map_err(db_error)?;
                conn.last_insert_rowid()
            }
        };
        self.action(id)?.ok_or_else(|| gone(id))
    }

    pub fn delete_action(&self, id: i64) -> Result<bool> {
        self.delete_from("DELETE FROM actions WHERE id = ?1", id)
    }

    fn all<T>(&self, sql: &str, read: fn(&Row<'_>) -> rusqlite::Result<T>) -> Result<Vec<T>> {
        let conn = self.reader()?;
        let mut statement = conn.prepare_cached(sql).map_err(db_error)?;
        let rows = statement.query_map([], read).map_err(db_error)?;
        rows.collect::<rusqlite::Result<_>>().map_err(db_error)
    }

    fn one<T>(
        &self,
        sql: &str,
        id: i64,
        read: fn(&Row<'_>) -> rusqlite::Result<T>,
    ) -> Result<Option<T>> {
        self.reader()?
            .prepare_cached(sql)
            .and_then(|mut statement| statement.query_row([id], read).optional())
            .map_err(db_error)
    }

    fn delete_from(&self, sql: &str, id: i64) -> Result<bool> {
        let removed = self.writer().execute(sql, [id]).map_err(db_error)?;
        Ok(removed == 1)
    }
}

/// The name as it is kept: on one line, without spaces around it.
fn checked_name(name: &str) -> Result<String> {
    let name: String = name
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MAX_NAME_CHARS)
        .collect();
    if name.is_empty() {
        return Err(Error::new("emptyName"));
    }
    Ok(name)
}

fn checked_size(body: &str) -> Result<()> {
    if body.len() > MAX_BODY_BYTES {
        return Err(Error::new("tooLarge").with("max", MAX_BODY_BYTES / 1024));
    }
    Ok(())
}

/// An update that touched no row was aimed at something already removed.
fn changed(result: rusqlite::Result<usize>, id: i64) -> Result<()> {
    match result.map_err(db_error)? {
        0 => Err(gone(id)),
        _ => Ok(()),
    }
}

fn gone(id: i64) -> Error {
    Error::new("notFound").with("id", id)
}

fn row_to_snippet(row: &Row<'_>) -> rusqlite::Result<Snippet> {
    let tags: String = row.get(3)?;
    Ok(Snippet {
        id: row.get(0)?,
        name: row.get(1)?,
        body: row.get(2)?,
        tags: tags
            .split(TAG_SEPARATOR)
            .filter(|tag| !tag.is_empty())
            .map(str::to_owned)
            .collect(),
        uses: row.get(4)?,
        created_at: row.get(5)?,
        updated_at: row.get(6)?,
    })
}

fn row_to_script(row: &Row<'_>) -> rusqlite::Result<Script> {
    Ok(Script {
        id: row.get(0)?,
        name: row.get(1)?,
        source: row.get(2)?,
        updated_at: row.get(3)?,
    })
}

fn row_to_action(row: &Row<'_>) -> rusqlite::Result<Action> {
    let steps: String = row.get(2)?;
    Ok(Action {
        id: row.get(0)?,
        name: row.get(1)?,
        steps: serde_json::from_str(&steps).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                2,
                rusqlite::types::Type::Text,
                Box::new(error),
            )
        })?,
        updated_at: row.get(3)?,
    })
}
