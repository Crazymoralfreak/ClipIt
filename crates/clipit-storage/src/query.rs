//! Lists of entries and the search.
//!
//! A list is read page by page. The next page starts after the last row of
//! the previous one by its place in the order, not by a count of rows to
//! skip, so the thousandth page costs as much as the first.
//!
//! The search by letters and the search by a pattern have no index to lean
//! on: they look at every entry. A large history is split into ranges of
//! row numbers and every range is looked through on a connection and a
//! thread of its own.

use std::collections::HashMap;
use std::thread;

use clipit_core::fuzzy::Matcher;
use clipit_core::{ContentKind, Entry, Error, Result, SearchMode, Sort};
use regex::RegexBuilder;
use rusqlite::types::Value;
use rusqlite::{params_from_iter, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use crate::entries::{columns, row_to_entry};
use crate::{db_error, Store};

/// The most rows one page may hold.
const MAX_PAGE: u32 = 500;

/// How many rows a search looks through between two questions whether it is
/// still wanted.
const CANCEL_EVERY: usize = 256;

/// How much of a text the fuzzy search looks at.
const FUZZY_CHARS: usize = 400;

/// The largest program a regular expression of a search may compile into.
const REGEX_SIZE: usize = 1 << 20;

/// A history with fewer row numbers than this is looked through on one
/// thread: starting more would take longer than the search.
const SPLIT_FROM: i64 = 8192;

/// The most threads one search looks through the history with. As many as
/// the pool keeps idle readers for; more gave nothing when it was measured
/// on 100 000 entries.
const MAX_SCANNERS: i64 = 4;

/// A word that is in more entries than this is looked for by walking the
/// list in its order and asking the index about every row; a rarer word by
/// fetching the rows the index names. Either way costs little on its side
/// of the line and much on the other.
const MANY_HITS: i64 = 2000;

/// What to show: an empty `text` lists everything the filters let through.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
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
    /// Return the whole text of every row instead of an empty one.
    pub full: bool,
}

/// The place of a row in the order of a list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cursor {
    pub pinned: bool,
    /// The value the list is sorted by: time of use, use count or size.
    pub key: i64,
    pub id: i64,
}

/// One page of a list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Page {
    pub entries: Vec<Entry>,
    /// Where the next page starts; `None` when this one is the last.
    pub next: Option<Cursor>,
}

impl Query {
    fn limit(&self) -> usize {
        self.limit.clamp(1, MAX_PAGE) as usize
    }

    fn key_column(&self) -> &'static str {
        match self.sort {
            Sort::Recent => "used_at",
            Sort::Frequent => "uses",
            Sort::Largest => "size_bytes",
        }
    }

    fn cursor_of(&self, entry: &Entry) -> Cursor {
        Cursor {
            pinned: entry.pinned,
            key: match self.sort {
                Sort::Recent => entry.used_at,
                Sort::Frequent => i64::from(entry.uses),
                Sort::Largest => entry.size_bytes as i64,
            },
            id: entry.id,
        }
    }

    fn order(&self) -> String {
        format!(
            " ORDER BY e.pinned DESC, e.{} DESC, e.id DESC",
            self.key_column()
        )
    }

    /// The conditions every way of searching shares, with their values.
    fn conditions(&self, paged: bool) -> (String, Vec<Value>) {
        let mut sql = String::from(" WHERE 1 = 1");
        let mut values = Vec::new();
        if !self.kinds.is_empty() {
            sql.push_str(" AND e.kind IN (");
            for (index, kind) in self.kinds.iter().enumerate() {
                sql.push_str(if index == 0 { "?" } else { ", ?" });
                values.push(Value::from(kind.as_str().to_owned()));
            }
            sql.push(')');
        }
        if self.pinned_only {
            sql.push_str(" AND e.pinned = 1");
        }
        if let Some(since) = self.since {
            sql.push_str(" AND e.used_at >= ?");
            values.push(Value::from(since));
        }
        if let Some(until) = self.until {
            sql.push_str(" AND e.used_at < ?");
            values.push(Value::from(until));
        }
        if let Some(tag) = &self.tag {
            sql.push_str(
                " AND EXISTS (SELECT 1 FROM entry_tags et JOIN tags t ON t.id = et.tag_id
                   WHERE et.entry_id = e.id AND t.key = ?)",
            );
            values.push(Value::from(tag.to_lowercase()));
        }
        if let Some(after) = self.after.filter(|_| paged) {
            sql.push_str(" AND (e.pinned, e.");
            sql.push_str(self.key_column());
            sql.push_str(", e.id) < (?, ?, ?)");
            values.push(Value::from(i64::from(after.pinned)));
            values.push(Value::from(after.key));
            values.push(Value::from(after.id));
        }
        (sql, values)
    }

    fn page(&self, entries: Vec<Entry>) -> Page {
        // A full page may have more rows after it; a short one is the last.
        let next = if entries.len() == self.limit() {
            entries.last().map(|entry| self.cursor_of(entry))
        } else {
            None
        };
        Page { entries, next }
    }
}

impl Store {
    /// One page of the history.
    pub fn list(&self, query: &Query) -> Result<Page> {
        self.search(query, &|| false)
    }

    /// One page of what the search finds. `cancelled` is asked now and then
    /// while many rows are looked through, from every thread that looks;
    /// when it says yes the search ends with the error of a cancelled
    /// operation.
    pub fn search(&self, query: &Query, cancelled: &(dyn Fn() -> bool + Sync)) -> Result<Page> {
        let text = query.text.trim();
        let mode = if text.is_empty() {
            SearchMode::Words
        } else {
            query.mode
        };
        match mode {
            SearchMode::Words => {
                let conn = self.reader()?;
                plain(&conn, query, words(text))
            }
            SearchMode::Fuzzy => self.fuzzy(query, text, cancelled),
            SearchMode::Regex => self.regex(query, text, cancelled),
        }
    }

    /// Entries whose text has the letters of the search in order, the
    /// closest first. There is one page: the order is by closeness, not by
    /// the list.
    fn fuzzy(
        &self,
        query: &Query,
        text: &str,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Result<Page> {
        let matcher = Matcher::new(text);
        if matcher.is_empty() {
            let conn = self.reader()?;
            return plain(&conn, query, None);
        }
        let scan = Scan {
            query,
            select: format!(
                "e.id, e.used_at,
                 CASE WHEN e.text = '' THEN e.preview ELSE substr(e.text, 1, {FUZZY_CHARS}) END"
            ),
            paged: false,
            cancelled,
        };
        let mut found: Vec<(i32, i64, i64)> = self.scan(&scan, &|row| {
            let Ok(candidate) = row.get_ref(2)?.as_str() else {
                return Ok(None);
            };
            match matcher.score(candidate) {
                Some(score) => Ok(Some((score, row.get(1)?, row.get(0)?))),
                None => Ok(None),
            }
        })?;
        // The closest first; among equally close ones the last used first.
        found.sort_unstable_by(|a, b| b.cmp(a));
        found.truncate(query.limit());
        let ids: Vec<i64> = found.into_iter().map(|(_, _, id)| id).collect();
        let conn = self.reader()?;
        Ok(Page {
            entries: by_ids(&conn, &ids, query.full)?,
            next: None,
        })
    }

    /// Entries whose text matches a regular expression, in the order of the list.
    fn regex(
        &self,
        query: &Query,
        text: &str,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Result<Page> {
        let pattern = RegexBuilder::new(text)
            .case_insensitive(true)
            .size_limit(REGEX_SIZE)
            .build()
            .map_err(|error| Error::new("badRegex").detail(error))?;
        let scan = Scan {
            query,
            select: format!(
                "e.id, e.pinned, e.{},
                 CASE WHEN e.text = '' THEN e.preview ELSE e.text END",
                query.key_column()
            ),
            paged: true,
            cancelled,
        };
        // The place of every match in the order of the list.
        let mut found: Vec<(bool, i64, i64)> = self.scan(&scan, &|row| {
            let Ok(candidate) = row.get_ref(3)?.as_str() else {
                return Ok(None);
            };
            if pattern.is_match(candidate) {
                Ok(Some((row.get(1)?, row.get(2)?, row.get(0)?)))
            } else {
                Ok(None)
            }
        })?;
        found.sort_unstable_by(|a, b| b.cmp(a));
        found.truncate(query.limit());
        let ids: Vec<i64> = found.into_iter().map(|(_, _, id)| id).collect();
        let conn = self.reader()?;
        Ok(query.page(by_ids(&conn, &ids, query.full)?))
    }

    /// Looks at every entry the filters let through and gathers what
    /// `visit` makes of the rows, in no order. A secret kept under a mask
    /// is never looked at: it is not to be found by its content.
    fn scan<T: Send>(
        &self,
        scan: &Scan<'_>,
        visit: &(dyn Fn(&Row<'_>) -> rusqlite::Result<Option<T>> + Sync),
    ) -> Result<Vec<T>> {
        let conn = self.reader()?;
        let bounds: Option<(i64, i64)> = conn
            .prepare_cached("SELECT min(id), max(id) FROM entries")
            .and_then(|mut statement| {
                statement.query_row([], |row| {
                    Ok(row
                        .get::<_, Option<i64>>(0)?
                        .zip(row.get::<_, Option<i64>>(1)?))
                })
            })
            .map_err(db_error)?;
        let Some((lowest, highest)) = bounds else {
            return Ok(Vec::new());
        };
        let ranges = ranges(lowest, highest, scanners(highest.saturating_sub(lowest)));
        let Some((first, others)) = ranges.split_first() else {
            return Ok(Vec::new());
        };
        if others.is_empty() {
            return scan.range(&conn, *first, visit);
        }
        thread::scope(|scope| {
            let helpers: Vec<_> = others
                .iter()
                .map(|range| {
                    scope.spawn(|| {
                        let conn = self.reader()?;
                        scan.range(&conn, *range, visit)
                    })
                })
                .collect();
            let mut found = scan.range(&conn, *first, visit);
            for helper in helpers {
                let part = helper
                    .join()
                    .map_err(|_| Error::new("db").detail("a search thread stopped"))?;
                // The first failure is the answer; the rest is still waited for.
                found = match (found, part) {
                    (Ok(mut found), Ok(part)) => {
                        found.extend(part);
                        Ok(found)
                    }
                    (Err(error), _) | (Ok(_), Err(error)) => Err(error),
                };
            }
            found
        })
    }
}

/// What a search without an index reads of every entry.
struct Scan<'a> {
    query: &'a Query,
    /// The columns `visit` is given.
    select: String,
    /// Whether the page asked for starts after the end of another one.
    paged: bool,
    cancelled: &'a (dyn Fn() -> bool + Sync),
}

impl Scan<'_> {
    /// Looks through the rows with numbers from `first` to `last`.
    fn range<T>(
        &self,
        conn: &Connection,
        (first, last): (i64, i64),
        visit: &dyn Fn(&Row<'_>) -> rusqlite::Result<Option<T>>,
    ) -> Result<Vec<T>> {
        let (conditions, mut values) = self.query.conditions(self.paged);
        let sql = format!(
            "SELECT {} FROM entries e{conditions}
             AND e.masked = 0 AND e.id BETWEEN ? AND ?",
            self.select
        );
        values.push(Value::from(first));
        values.push(Value::from(last));
        let mut statement = conn.prepare_cached(&sql).map_err(db_error)?;
        let mut rows = statement
            .query(params_from_iter(values.iter()))
            .map_err(db_error)?;
        let mut found = Vec::new();
        let mut seen = 0_usize;
        while let Some(row) = rows.next().map_err(db_error)? {
            seen += 1;
            if seen.is_multiple_of(CANCEL_EVERY) && (self.cancelled)() {
                return Err(Error::cancelled());
            }
            found.extend(visit(row).map_err(db_error)?);
        }
        Ok(found)
    }
}

/// How many threads a history with this many row numbers is worth.
fn scanners(span: i64) -> i64 {
    if span < SPLIT_FROM {
        return 1;
    }
    let cores = thread::available_parallelism().map_or(1, |cores| cores.get() as i64);
    cores.clamp(1, MAX_SCANNERS)
}

/// The row numbers from `lowest` to `highest` cut into `parts` runs that
/// follow one another without a gap.
fn ranges(lowest: i64, highest: i64, parts: i64) -> Vec<(i64, i64)> {
    let parts = parts.max(1);
    // The numbers may span the whole of `i64`: count in a wider type.
    let span = i128::from(highest) - i128::from(lowest) + 1;
    let step = ((span + i128::from(parts) - 1) / i128::from(parts)).max(1);
    let mut ranges = Vec::new();
    let mut first = i128::from(lowest);
    while first <= i128::from(highest) {
        let last = (first + step - 1).min(i128::from(highest));
        ranges.push((first as i64, last as i64));
        first = last + 1;
    }
    ranges
}

/// A search of the index for entries that have every word of the text;
/// the last letters of a word may be missing. `None` when the text has no
/// letters or digits to look for.
fn words(text: &str) -> Option<String> {
    let terms: Vec<String> = text
        .split_whitespace()
        .filter(|word| word.chars().any(char::is_alphanumeric))
        // Quotes would end the phrase the word is wrapped in.
        .map(|word| format!("\"{}\"*", word.replace('"', " ")))
        .collect();
    (!terms.is_empty()).then(|| terms.join(" "))
}

/// Whether the index names more than [`MANY_HITS`] entries for these words.
fn many_hits(conn: &Connection, matching: &str) -> Result<bool> {
    conn.prepare_cached(
        "SELECT rowid FROM entries_fts WHERE entries_fts MATCH ?1 LIMIT 1 OFFSET ?2",
    )
    .and_then(|mut statement| {
        statement
            .query_row(rusqlite::params![matching, MANY_HITS], |_| Ok(()))
            .optional()
    })
    .map(|beyond| beyond.is_some())
    .map_err(db_error)
}

/// A list, or a search through the index of words.
fn plain(conn: &Connection, query: &Query, matching: Option<String>) -> Result<Page> {
    let (mut sql, mut values) = query.conditions(true);
    if let Some(matching) = matching {
        // The plus keeps SQLite from fetching every row the index names
        // before it sorts them: the list is walked in its order instead and
        // ends as soon as the page is full.
        let id = if many_hits(conn, &matching)? {
            "+e.id"
        } else {
            "e.id"
        };
        sql.push_str(" AND ");
        sql.push_str(id);
        sql.push_str(" IN (SELECT rowid FROM entries_fts WHERE entries_fts MATCH ?)");
        values.push(Value::from(matching));
    }
    let sql = format!(
        "SELECT {} FROM entries e{sql}{} LIMIT ?",
        columns(query.full),
        query.order()
    );
    values.push(Value::from(query.limit() as i64));
    let mut statement = conn.prepare_cached(&sql).map_err(db_error)?;
    let rows = statement
        .query_map(params_from_iter(values.iter()), row_to_entry)
        .map_err(db_error)?;
    let entries = rows.collect::<rusqlite::Result<_>>().map_err(db_error)?;
    Ok(query.page(entries))
}

/// The entries with these numbers, in the order the numbers are given.
fn by_ids(conn: &Connection, ids: &[i64], full: bool) -> Result<Vec<Entry>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let marks = vec!["?"; ids.len()].join(", ");
    let sql = format!(
        "SELECT {} FROM entries e WHERE e.id IN ({marks})",
        columns(full)
    );
    // Not kept ready: the text of the statement differs with the number of rows.
    let mut statement = conn.prepare(&sql).map_err(db_error)?;
    let rows = statement
        .query_map(params_from_iter(ids.iter()), row_to_entry)
        .map_err(db_error)?;
    let mut found: HashMap<i64, Entry> = rows
        .map(|row| row.map(|entry| (entry.id, entry)))
        .collect::<rusqlite::Result<_>>()
        .map_err(db_error)?;
    Ok(ids.iter().filter_map(|id| found.remove(id)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_cover_every_number_once() {
        assert_eq!(ranges(1, 10, 1), [(1, 10)]);
        assert_eq!(ranges(1, 10, 3), [(1, 4), (5, 8), (9, 10)]);
        assert_eq!(ranges(7, 7, 8), [(7, 7)]);
        assert_eq!(ranges(5, 6, 8), [(5, 5), (6, 6)]);
        assert_eq!(ranges(1, 10, 0), [(1, 10)]);
        // The widest history there can be does not overflow.
        let widest = ranges(i64::MIN, i64::MAX, 8);
        assert_eq!(widest.len(), 8);
        assert_eq!(widest.first().unwrap().0, i64::MIN);
        assert_eq!(widest.last().unwrap().1, i64::MAX);
        for pair in widest.windows(2) {
            assert_eq!(pair[0].1 + 1, pair[1].0);
        }
    }

    #[test]
    fn a_small_history_is_looked_through_on_one_thread() {
        assert_eq!(scanners(0), 1);
        assert_eq!(scanners(SPLIT_FROM - 1), 1);
        assert!((1..=MAX_SCANNERS).contains(&scanners(SPLIT_FROM)));
    }
}
