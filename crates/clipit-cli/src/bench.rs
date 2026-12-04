//! `clipit bench`: builds a large history in a folder of its own and checks
//! by number that ClipIt stays within its budgets on it.
//!
//! The history the window uses is not touched: the entries are made up, go
//! into a temporary folder through the same path a real copy goes, and the
//! folder is removed at the end.

use std::fmt::Write as _;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use clipit_core::{Error, Result, SearchMode, Sort};
use clipit_engine::history::now_ms;
use clipit_engine::{Asker, Engine, OsSearch, Paths, Query, RawClip};
use serde::Serialize;

use crate::args::Args;
use crate::{number, print_json};

/// How many entries the budgets are stated for.
const DEFAULT_COUNT: u64 = 100_000;
const FEWEST: u64 = 1_000;
const MOST: u64 = 1_000_000;

/// A search answers within this, whatever its mode.
const SEARCH_BUDGET: Duration = Duration::from_millis(100);
/// The overlay opens within this; reading its list is the part of it that
/// grows with the history.
const LIST_BUDGET: Duration = Duration::from_millis(150);
/// The database stays under this, in bytes.
const DATABASE_BUDGET: u64 = 100 * 1024 * 1024;
/// Taking a copy into the history: 99 of 100 copies take less than this,
/// the time below which a person sees no delay, the same as for a search.
/// The technical document asks only that a copy never holds up the program
/// it was made in, which the capture queue sees to; this number guards the
/// time between a copy and its appearance in the list. The slowest copies
/// are the ones after which SQLite moves its log into the database, which
/// waits for the disk.
const CAPTURE_BUDGET: Duration = Duration::from_millis(100);
/// An ordinary copy, the one in the middle of all of them, takes less.
const TYPICAL_CAPTURE_BUDGET: Duration = Duration::from_millis(10);

/// How many rows the overlay asks for when it opens.
const OVERLAY_ROWS: u32 = 50;
/// Every list and search is run this many times and the slowest run counts.
const RUNS: usize = 5;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Measure {
    name: &'static str,
    /// Milliseconds, or bytes for the database.
    value: f64,
    budget: f64,
    unit: &'static str,
    ok: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Report {
    entries: u64,
    build_secs: f64,
    /// The slowest single copy, for the record: it has no budget, because
    /// one stall of the disk or of the system would fail the whole run.
    slowest_capture_ms: f64,
    measures: Vec<Measure>,
    ok: bool,
}

/// The folder of a run, removed when the run ends, however it ends.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Result<Self> {
        let name = format!("clipit-bench-{}-{}", std::process::id(), now_ms());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(&folder)?;
        Ok(Self(folder))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A word every third entry or so has.
const COMMON: &str = "invoice";
/// The beginning of a word one entry in [`RARE_EVERY`] has.
const RARE: &str = "zyxquo";
const RARE_EVERY: u64 = 500;

/// A word every third line in Russian or so has.
const RUSSIAN_COMMON: &str = "накладная";

const SYLLABLES: [&str; 24] = [
    "ka", "lo", "mi", "ter", "an", "do", "sch", "ri", "ve", "na", "pu", "est", "ol", "gra", "ti",
    "mon", "ex", "bi", "su", "per", "al", "con", "fi", "ra",
];
const RUSSIAN_SYLLABLES: [&str; 24] = [
    "ка", "ло", "ми", "тер", "ан", "до", "щи", "ри", "ве", "на", "пу", "ест", "ол", "гра", "ти",
    "мон", "эк", "би", "су", "пер", "ал", "кон", "фи", "ра",
];

/// Twenty thousand words made of syllables.
fn vocabulary(random: &mut fastrand::Rng, syllables: &[&str]) -> Vec<String> {
    (0..20_000)
        .map(|_| {
            (0..random.usize(2..5))
                .map(|_| syllables[random.usize(..syllables.len())])
                .collect()
        })
        .collect()
}

/// Makes up what people copy: mostly short lines, now and then a link, an
/// address, a path, a colour, a piece of code or a long text. The same seed
/// gives the same history, so two runs measure the same thing.
struct Texts {
    random: fastrand::Rng,
    words: Vec<String>,
    russian: Vec<String>,
}

impl Texts {
    fn new() -> Self {
        let mut random = fastrand::Rng::with_seed(0x00C1_1917);
        let words = vocabulary(&mut random, &SYLLABLES);
        let russian = vocabulary(&mut random, &RUSSIAN_SYLLABLES);
        Self {
            random,
            words,
            russian,
        }
    }

    /// Few words are used often and many seldom, as in a real language.
    fn pick(&mut self, russian: bool) -> String {
        let spread = self.random.f64();
        let words = if russian { &self.russian } else { &self.words };
        let index = (spread * spread * spread * words.len() as f64) as usize;
        words[index.min(words.len() - 1)].clone()
    }

    fn word(&mut self) -> String {
        self.pick(false)
    }

    /// A line of words; two lines in five are in Russian.
    fn line(&mut self, words: usize) -> String {
        let russian = self.random.u32(..5) < 2;
        let mut line = (0..words)
            .map(|_| self.pick(russian))
            .collect::<Vec<_>>()
            .join(" ");
        if russian && self.random.u32(..3) == 0 {
            line.push(' ');
            line.push_str(RUSSIAN_COMMON);
        }
        line
    }

    fn lines(&mut self, lines: usize, words: usize) -> String {
        (0..lines)
            .map(|_| self.line(words))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn code(&mut self, index: u64) -> String {
        let mut code = format!("fn {}_{index}(input: &str) -> String {{\n", self.word());
        for _ in 0..self.random.usize(3..12) {
            let _ = writeln!(code, "    let {} = input.trim().to_owned();", self.word());
        }
        code.push_str("    input.to_owned()\n}\n");
        code
    }

    fn next(&mut self, index: u64) -> String {
        let mut text = match self.random.u32(..100) {
            0..=54 => {
                let words = self.random.usize(3..16);
                self.line(words)
            }
            55..=66 => format!(
                "https://{}.example.com/{}/{}?id={index}",
                self.word(),
                self.word(),
                self.word()
            ),
            67..=71 => format!("{}.{index}@example.org", self.word()),
            72..=76 => format!(
                "C:\\Users\\{}\\Documents\\{}\\{}.txt",
                self.word(),
                self.word(),
                self.word()
            ),
            77..=79 => format!("#{:06x}", self.random.u32(..0x0100_0000)),
            80..=91 => self.code(index),
            92..=98 => {
                let lines = self.random.usize(4..12);
                self.lines(lines, 12)
            }
            _ => {
                let lines = self.random.usize(40..90);
                self.lines(lines, 14)
            }
        };
        if self.random.u32(..3) == 0 {
            text.push(' ');
            text.push_str(COMMON);
        }
        if index % RARE_EVERY == RARE_EVERY / 2 {
            let _ = write!(text, " {RARE}{}", self.word());
        }
        // No two entries are the same text: a repeated copy would only move
        // an entry up instead of adding one.
        let _ = write!(text, " {index}");
        text
    }
}

fn millis(time: Duration) -> f64 {
    time.as_secs_f64() * 1000.0
}

fn timed(name: &'static str, time: Duration, budget: Duration) -> Measure {
    Measure {
        name,
        value: millis(time),
        budget: millis(budget),
        unit: "ms",
        ok: time <= budget,
    }
}

/// The slowest of several runs of one list or search. A run that comes back
/// with fewer rows than expected measures nothing, so it fails the bench.
fn slowest(engine: &Engine, query: &Query, at_least: usize) -> Result<Duration> {
    let mut slowest = Duration::ZERO;
    for _ in 0..RUNS {
        let started = Instant::now();
        let page = if query.text.is_empty() {
            engine.history.list(query)?
        } else {
            engine.history.search(query, Asker::Other)?
        };
        slowest = slowest.max(started.elapsed());
        if page.entries.len() < at_least {
            return Err(Error::new("benchFailed")
                .with("search", &query.text)
                .with("found", page.entries.len())
                .detail("fewer rows than the made-up history has"));
        }
    }
    Ok(slowest)
}

fn search(text: &str, mode: SearchMode) -> Query {
    Query {
        text: text.to_owned(),
        mode,
        limit: OVERLAY_ROWS,
        ..Query::default()
    }
}

/// The size of the database with the files SQLite keeps beside it.
fn database_bytes(database: &Path) -> u64 {
    let Some(name) = database.file_name().and_then(|name| name.to_str()) else {
        return 0;
    };
    fs::read_dir(database.parent().unwrap_or(Path::new(".")))
        .into_iter()
        .flatten()
        .filter_map(std::result::Result::ok)
        .filter(|file| file.file_name().to_string_lossy().starts_with(name))
        .filter_map(|file| file.metadata().ok())
        .map(|file| file.len())
        .sum()
}

fn measure(count: u64, folder: &Path) -> Result<Report> {
    let paths = Paths::at(folder);
    let database = paths.history_db();
    // The search of the system is not part of what is measured, and a run
    // must not leave anything in it.
    let engine = Engine::open_with(paths, OsSearch::folder(folder.join("search")))?;
    let settings = engine.update_settings(|settings| {
        settings.history_max_entries = None;
        settings.history_max_age_days = None;
        settings.history_max_mb = None;
    })?;

    let mut texts = Texts::new();
    let mut captures = Vec::with_capacity(count as usize);
    let build = Instant::now();
    for index in 0..count {
        let text = texts.next(index);
        let started = Instant::now();
        let kept = engine.history.ingest(RawClip::text(text), &settings)?;
        captures.push(started.elapsed());
        if kept.is_none() {
            return Err(Error::new("benchFailed").detail("a made-up entry was not kept"));
        }
    }
    let build_secs = build.elapsed().as_secs_f64();
    captures.sort_unstable();
    let slowest_capture_ms = captures.last().copied().map_or(0.0, millis);
    let typical = captures[captures.len() / 2];
    let capture = captures[(captures.len() * 99 / 100).min(captures.len() - 1)];

    let mut measures = vec![
        timed("captureTypical", typical, TYPICAL_CAPTURE_BUDGET),
        timed("capture", capture, CAPTURE_BUDGET),
    ];

    let lists = [
        ("list", Sort::Recent),
        ("listFrequent", Sort::Frequent),
        ("listLargest", Sort::Largest),
    ];
    for (name, sort) in lists {
        let query = Query {
            sort,
            limit: OVERLAY_ROWS,
            ..Query::default()
        };
        let time = slowest(&engine, &query, OVERLAY_ROWS as usize)?;
        measures.push(timed(name, time, LIST_BUDGET));
    }

    let searches = [
        // A word in every third entry: the most rows the index can return.
        ("searchCommon", search(COMMON, SearchMode::Words)),
        ("searchRare", search(RARE, SearchMode::Words)),
        ("searchTwoWords", search("input trim", SearchMode::Words)),
        ("searchBeginning", search("exam", SearchMode::Words)),
        ("searchRussian", search("наклад", SearchMode::Words)),
        // Letters apart and a pattern look through every entry.
        ("searchFuzzy", search("zxqo", SearchMode::Fuzzy)),
        ("searchFuzzyCommon", search("invc", SearchMode::Fuzzy)),
        ("searchFuzzyRussian", search("нкдн", SearchMode::Fuzzy)),
        ("searchRegex", search(r"zyxquo\w+ \d+$", SearchMode::Regex)),
        // One entry in the whole history matches.
        (
            "searchRegexRare",
            search(r" zyxquo\w+ 250$", SearchMode::Regex),
        ),
    ];
    for (name, query) in searches {
        measures.push(timed(name, slowest(&engine, &query, 1)?, SEARCH_BUDGET));
    }

    let entries = engine.history.count()?;
    // At rest, as the window leaves it: closing writes the log into the file.
    drop(engine);
    let bytes = database_bytes(&database);
    measures.push(Measure {
        name: "database",
        value: bytes as f64,
        budget: DATABASE_BUDGET as f64,
        unit: "bytes",
        ok: bytes <= DATABASE_BUDGET,
    });

    let ok = measures.iter().all(|measure| measure.ok);
    Ok(Report {
        entries,
        build_secs,
        slowest_capture_ms,
        measures,
        ok,
    })
}

pub(crate) fn run(args: &Args, out: &mut dyn Write) -> Result<()> {
    let count = args
        .option("count")
        .map_or(Ok(DEFAULT_COUNT), number::<u64>)?
        .clamp(FEWEST, MOST);
    let scratch = Scratch::new()?;
    let report = measure(count, &scratch.0)?;

    if args.flag("json") {
        print_json(out, &report)?;
    } else {
        writeln!(
            out,
            "{} entries built in {:.1} s, the slowest copy took {:.0} ms",
            report.entries, report.build_secs, report.slowest_capture_ms
        )?;
        for measure in &report.measures {
            let (scale, unit) = if measure.unit == "bytes" {
                (1_048_576.0, "MB")
            } else {
                (1.0, "ms")
            };
            writeln!(
                out,
                "{:<18} {:>9.2} {unit}   budget {:>4.0} {unit}   {}",
                measure.name,
                measure.value / scale,
                measure.budget / scale,
                if measure.ok { "ok" } else { "OVER" }
            )?;
        }
    }
    // A build that counts what it runs, the one a release is trained on, is
    // slower than the budgets allow: there the numbers are only reported.
    if report.ok || args.flag("report-only") {
        Ok(())
    } else {
        let over: Vec<&str> = report
            .measures
            .iter()
            .filter(|measure| !measure.ok)
            .map(|measure| measure.name)
            .collect();
        Err(Error::new("benchFailed").with("over", over.join(", ")))
    }
}
