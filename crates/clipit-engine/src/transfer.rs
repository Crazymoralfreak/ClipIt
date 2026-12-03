//! Export and import of the history as JSON, CSV or plain text.
//!
//! JSON carries everything an entry has: formatting, pictures, tags, the
//! pin and the times. CSV is a table for a spreadsheet, plain text is the
//! texts one after another. Secrets are in none of them: a file leaves the
//! data folder and nothing guards it there.

use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::Path;

use chrono::{DateTime, Local, SecondsFormat, TimeZone};
use clipit_capture::{ImageFormat, RawClip};
use clipit_core::formats::csv;
use clipit_core::transform::{base64_decode, base64_encode};
use clipit_core::{AuditKind, ContentKind, Entry, Error, NewAuditEvent, Result};
use clipit_storage::{Origin, Query};
use serde::{Deserialize, Serialize};

use crate::history::{now_ms, raw_to_new, History};
use crate::settings::Settings;

/// The version of the JSON file.
const FILE_VERSION: u32 = 2;

/// How many entries are read from the database at once.
const PAGE: u32 = 200;

/// The line between two entries of a plain text file.
pub const TXT_SEPARATOR: &str = "==== ClipIt ====";

const CSV_HEADER: [&str; 8] = [
    "created", "used", "kind", "pinned", "uses", "source", "tags", "text",
];

/// The format of a file with the history.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Format {
    Json,
    Csv,
    Txt,
}

impl Format {
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text.to_ascii_lowercase().as_str() {
            "json" => Self::Json,
            "csv" => Self::Csv,
            "txt" | "text" => Self::Txt,
            _ => return None,
        })
    }

    /// The format a file name asks for by its extension.
    pub fn of_path(path: &Path) -> Option<Self> {
        path.extension()
            .and_then(|extension| extension.to_str())
            .and_then(Self::parse)
    }
}

/// What an import did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Imported {
    pub added: u64,
    /// Entries that were in the history already, were empty, or were
    /// recognised as secrets and left out.
    pub skipped: u64,
}

/// One entry of the JSON file.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    kind: ContentKind,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    text: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    html: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    rtf: String,
    /// The picture of an entry, a PNG file in Base64.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    image: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    source_app: String,
    #[serde(default)]
    pinned: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tags: Vec<String>,
    #[serde(default)]
    uses: u32,
    #[serde(default)]
    created_at: i64,
    #[serde(default)]
    used_at: i64,
}

/// The JSON file as it is read back. Files of the first version have only
/// the fields that are here by the same names.
#[derive(Deserialize)]
struct Dump {
    version: u32,
    entries: Vec<Item>,
}

fn failed(path: &Path, error: impl std::fmt::Display) -> Error {
    Error::new("fileFailed")
        .with("path", path.display())
        .detail(error)
}

/// Calls `each` with every entry that may leave the data folder, the
/// newest first, with its whole text.
fn every_entry(history: &History, mut each: impl FnMut(Entry) -> Result<()>) -> Result<()> {
    let mut query = Query {
        limit: PAGE,
        full: true,
        ..Query::default()
    };
    loop {
        let page = history.store().list(&query)?;
        for entry in page.entries {
            if !entry.masked && !entry.secret.is_secret() {
                each(entry)?;
            }
        }
        match page.next {
            Some(next) => query.after = Some(next),
            None => return Ok(()),
        }
    }
}

fn local_time(ms: i64) -> String {
    Local
        .timestamp_millis_opt(ms)
        .single()
        .map_or_default(|time| time.to_rfc3339_opts(SecondsFormat::Secs, false))
}

fn time_ms(text: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(text.trim())
        .ok()
        .map(|time| time.timestamp_millis())
}

/// Writes the history into a file. Returns how many entries went into it.
pub fn export(
    history: &History,
    settings: &Settings,
    format: Format,
    destination: &Path,
) -> Result<u64> {
    let file = File::create(destination).map_err(|error| failed(destination, error))?;
    let mut out = BufWriter::new(file);
    let mut count = 0_u64;
    let written = (|| -> Result<()> {
        match format {
            Format::Json => {
                write!(out, "{{\"version\":{FILE_VERSION},\"entries\":[")?;
                every_entry(history, |entry| {
                    let item = item_of(history, entry)?;
                    out.write_all(if count == 0 { b"\n" } else { b",\n" })?;
                    serde_json::to_writer(&mut out, &item)?;
                    count += 1;
                    Ok(())
                })?;
                out.write_all(b"\n]}\n")?;
            }
            Format::Csv => {
                // The mark tells a spreadsheet the file is UTF-8.
                let mut row = String::from("\u{feff}");
                csv::write_row(&mut row, &CSV_HEADER);
                out.write_all(row.as_bytes())?;
                every_entry(history, |entry| {
                    if entry.kind == ContentKind::Image {
                        return Ok(());
                    }
                    let mut row = String::new();
                    csv::write_row(
                        &mut row,
                        &[
                            &local_time(entry.created_at),
                            &local_time(entry.used_at),
                            entry.kind.as_str(),
                            if entry.pinned { "1" } else { "0" },
                            &entry.uses.to_string(),
                            &entry.source_app,
                            &entry.tags.join(", "),
                            &entry.text,
                        ],
                    );
                    out.write_all(row.as_bytes())?;
                    count += 1;
                    Ok(())
                })?;
            }
            Format::Txt => {
                every_entry(history, |entry| {
                    if entry.kind == ContentKind::Image {
                        return Ok(());
                    }
                    if count > 0 {
                        writeln!(out, "{TXT_SEPARATOR}")?;
                    }
                    out.write_all(entry.text.as_bytes())?;
                    if !entry.text.ends_with('\n') {
                        out.write_all(b"\n")?;
                    }
                    count += 1;
                    Ok(())
                })?;
            }
        }
        out.flush()?;
        Ok(())
    })();
    if let Err(error) = written {
        // Half a file is worse than none.
        drop(out);
        let _ = fs::remove_file(destination);
        return Err(error);
    }
    history.record(
        settings,
        NewAuditEvent::of(
            AuditKind::Exported,
            u32::try_from(count).unwrap_or(u32::MAX),
        ),
    );
    Ok(count)
}

fn item_of(history: &History, entry: Entry) -> Result<Item> {
    let (html, rtf) = if entry.rich {
        history.store().forms(entry.id)?.unwrap_or_default()
    } else {
        Default::default()
    };
    let image = if entry.kind == ContentKind::Image {
        base64_encode(&history.picture(entry.id)?)
    } else {
        String::new()
    };
    Ok(Item {
        kind: entry.kind,
        text: entry.text,
        html,
        rtf,
        image,
        source_app: entry.source_app,
        pinned: entry.pinned,
        tags: entry.tags,
        uses: entry.uses,
        created_at: entry.created_at,
        used_at: entry.used_at,
    })
}

/// Takes entries in from a file. What is in the history already stays as
/// it is; what the settings would not keep when copied is not kept here.
pub fn import(
    history: &History,
    settings: &Settings,
    format: Format,
    source: &Path,
) -> Result<Imported> {
    let bytes = fs::read(source).map_err(|error| failed(source, error))?;
    let text = String::from_utf8(bytes).map_err(|_| Error::new("badFile"))?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let items = match format {
        Format::Json => from_json(text)?,
        Format::Csv => from_csv(text)?,
        Format::Txt => from_txt(text),
    };

    let now = now_ms();
    let mut imported = Imported::default();
    // A file lists the newest first. The oldest is added first, so entries
    // of the same moment keep their order; entries without a time keep the
    // order of the file: the first is the newest.
    for (index, item) in items.into_iter().enumerate().rev() {
        if add(history, settings, item, now - index as i64)? {
            imported.added += 1;
        } else {
            imported.skipped += 1;
        }
    }
    history.purge(settings, now)?;
    history.record(
        settings,
        NewAuditEvent::of(
            AuditKind::Imported,
            u32::try_from(imported.added).unwrap_or(u32::MAX),
        ),
    );
    Ok(imported)
}

fn add(history: &History, settings: &Settings, item: Item, now: i64) -> Result<bool> {
    let mut raw = match item.kind {
        ContentKind::Image => {
            let Some(png) = base64_decode(&item.image).filter(|png| !png.is_empty()) else {
                return Ok(false);
            };
            RawClip::image(ImageFormat::Png, png)
        }
        ContentKind::Files => RawClip::files(
            item.text
                .lines()
                .filter(|line| !line.trim().is_empty())
                .map(str::to_owned)
                .collect(),
        ),
        _ if item.html.is_empty() && item.rtf.is_empty() => RawClip::text(item.text),
        _ => RawClip::rich(item.text, item.html, item.rtf),
    };
    raw.source_app = item.source_app;
    // A picture that is not a picture is one entry not taken, not a reason
    // to stop the import.
    let Some(new_entry) = raw_to_new(raw, settings).ok().flatten() else {
        return Ok(false);
    };
    if new_entry.secret.is_secret() {
        return Ok(false);
    }
    let created_at = if item.created_at > 0 {
        item.created_at
    } else {
        now
    };
    let origin = Origin {
        created_at,
        used_at: if item.used_at > 0 {
            item.used_at
        } else {
            created_at
        },
        uses: item.uses,
        pinned: item.pinned,
        tags: item.tags,
    };
    history.store().import(&new_entry, &origin)
}

fn from_json(text: &str) -> Result<Vec<Item>> {
    let dump: Dump =
        serde_json::from_str(text).map_err(|error| Error::new("badFile").detail(error))?;
    if dump.version > FILE_VERSION {
        return Err(Error::new("newerFile").with("version", dump.version));
    }
    Ok(dump.entries)
}

fn text_item(text: String) -> Item {
    Item {
        kind: ContentKind::Text,
        text,
        html: String::new(),
        rtf: String::new(),
        image: String::new(),
        source_app: String::new(),
        pinned: false,
        tags: Vec::new(),
        uses: 0,
        created_at: 0,
        used_at: 0,
    }
}

/// Reads a table. The columns are found by the names of the first row, so
/// a table from another program is taken in when it has a `text` column.
fn from_csv(text: &str) -> Result<Vec<Item>> {
    let mut rows = csv::parse(text).into_iter();
    let header: Vec<String> = rows
        .next()
        .unwrap_or_default()
        .iter()
        .map(|name| name.trim().to_ascii_lowercase())
        .collect();
    let column = |name: &str| header.iter().position(|known| known == name);
    let Some(text_column) = column("text") else {
        return Err(Error::new("badFile").detail("no column named text"));
    };
    let columns = CSV_HEADER.map(column);
    let mut items = Vec::new();
    for row in rows {
        let field = |index: usize| {
            columns[index]
                .and_then(|at| row.get(at))
                .map_or("", String::as_str)
        };
        let Some(text) = row.get(text_column) else {
            continue;
        };
        let kind = match ContentKind::parse(field(2)) {
            // The table has no pictures, and the kind of a text is found again.
            Some(ContentKind::Files) => ContentKind::Files,
            _ => ContentKind::Text,
        };
        items.push(Item {
            kind,
            created_at: time_ms(field(0)).unwrap_or(0),
            used_at: time_ms(field(1)).unwrap_or(0),
            pinned: matches!(field(3).trim(), "1" | "true" | "yes"),
            uses: field(4).trim().parse().unwrap_or(0),
            source_app: field(5).to_owned(),
            tags: field(6)
                .split(',')
                .map(str::trim)
                .filter(|tag| !tag.is_empty())
                .map(str::to_owned)
                .collect(),
            ..text_item(text.clone())
        });
    }
    Ok(items)
}

fn from_txt(text: &str) -> Vec<Item> {
    let mut items = Vec::new();
    let mut current = String::new();
    let mut flush = |current: &mut String| {
        let piece = current.strip_suffix('\n').unwrap_or(current);
        let piece = piece.strip_suffix('\r').unwrap_or(piece);
        if !piece.trim().is_empty() {
            items.push(text_item(piece.to_owned()));
        }
        current.clear();
    };
    for line in text.split_inclusive('\n') {
        if line.trim_end_matches(['\r', '\n']) == TXT_SEPARATOR {
            flush(&mut current);
        } else {
            current.push_str(line);
        }
    }
    flush(&mut current);
    items
}

#[cfg(test)]
mod tests;
