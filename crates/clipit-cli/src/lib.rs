//! The command line of ClipIt.
//!
//! The same commands are reached two ways: `ClipIt.exe <command>` runs one
//! without opening the window, and `clipit-cli` is a console program of its
//! own, which a terminal waits for. Both work on the data folder the window
//! uses, so a script sees the history the window shows and the window sees
//! what a script did.
//!
//! Exit codes: 0 on success, 1 when the command failed, 2 when the command
//! line itself is wrong.

#![forbid(unsafe_code)]

mod args;
mod bench;
mod clipboard;
mod snippets;

use std::io::{self, Read, Write};
use std::path::Path;

use clipit_capture::Clipboard;
use clipit_core::{ContentKind, Entry, Error, PasteAs, Result, SearchMode, Sort, Step, Transform};
use clipit_engine::history::now_ms;
use clipit_engine::transfer::{self, Format};
use clipit_engine::{Asker, Engine, Query};
use serde::Serialize;

use crate::args::{Args, Spec};
pub use crate::clipboard::SystemClipboard;

pub const EXIT_OK: i32 = 0;
pub const EXIT_FAILED: i32 = 1;
pub const EXIT_USAGE: i32 = 2;

/// The version of ClipIt this command line was built with.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// As many arguments as a command line can hold.
const MANY: usize = usize::MAX;

const HELP: &str = "\
ClipIt: clipboard history from the command line

Usage: clipit <command> [arguments] [options]

History:
  list                 List the entries, the last used first
  search <text>        Search the history
  get <id>             Print the text of an entry
  copy <id>            Put an entry on the clipboard
  add [text]           Add a text entry; without text, reads standard input
  pin <id>             Pin an entry (--unpin to remove the pin)
  tag <id> [tags...]   Give an entry exactly these tags (none: remove all)
  tags                 List the tags
  delete <id>...       Delete entries
  clear                Empty the clipboard (--system: its system history too)
  clear --history      Remove every entry that is not pinned

Library:
  snippets             List the snippets; see `clipit snippets help`
  actions              List the actions

Data:
  export <file>        Write the history to a file (json, csv or txt)
  import <file>        Take entries in from a file
  journal              Show the journal of actions (--clear to empty it)
  pause                Stop capturing into the history
  resume               Start capturing again
  status               Show how many entries are kept and if capturing is on
  reindex              Bring the search of the system up to date
  bench                Build a large history and check the speed budgets
  paths                Show where ClipIt keeps its data
  version              Show the version
  help                 Show this text

Options:
  --json               Print the result as JSON, for scripts
  --limit <n>          list, search, journal: how many rows (default 50)
  --kind <names>       list, search: text, link, code, image, files, color,
                       email, path, html, rtf; several through commas
  --tag <name>         list, search: only entries with this tag
  --pinned             list, search: only pinned entries
  --sort <order>       list, search: recent (default), frequent, largest
  --since <age>        list, search: used within 30m, 12h, 7d
  --until <age>        list, search: used before that long ago
  --mode <mode>        search: words (default), fuzzy, regex
  --reveal             get: show the text of a secret
  --as <form>          copy: original (default), plain, markdown, html
  --transform <names>  copy: apply transformations, through commas:
                       upper, lower, title, sentence, camel, snake, kebab,
                       trim, trimLines, collapseSpace, base64Encode,
                       base64Decode, urlEncode, urlDecode, jsonPretty,
                       jsonCompact
  --action <id|name>   copy: apply an action of the library
  --format <format>    export, import: json, csv, txt (default: by the
                       name of the file)
  --count <n>          bench: how many entries (default 100000)
  --report-only        bench: print the numbers and do not fail on a budget

The data folder is the one the window uses. Set CLIPIT_DATA_DIR to work on
another one.
";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
    Help,
    Paths,
    Version,
    List,
    Search,
    Get,
    Copy,
    Add,
    Pin,
    Tag,
    Tags,
    Delete,
    Clear,
    Snippets,
    Actions,
    Export,
    Import,
    Journal,
    Pause,
    Resume,
    Status,
    Reindex,
    Bench,
}

/// Words that start a command. `ClipIt.exe` looks at its first argument with
/// this to decide between the window and the terminal.
const COMMANDS: &[(&str, Command)] = &[
    ("help", Command::Help),
    ("paths", Command::Paths),
    ("version", Command::Version),
    ("list", Command::List),
    ("search", Command::Search),
    ("get", Command::Get),
    ("copy", Command::Copy),
    ("add", Command::Add),
    ("pin", Command::Pin),
    ("tag", Command::Tag),
    ("tags", Command::Tags),
    ("delete", Command::Delete),
    ("clear", Command::Clear),
    ("snippets", Command::Snippets),
    ("actions", Command::Actions),
    ("export", Command::Export),
    ("import", Command::Import),
    ("journal", Command::Journal),
    ("pause", Command::Pause),
    ("resume", Command::Resume),
    ("status", Command::Status),
    ("reindex", Command::Reindex),
    ("bench", Command::Bench),
];

/// Spellings of `help` and `version` people type out of habit.
const ALIASES: &[(&str, Command)] = &[
    ("--help", Command::Help),
    ("-h", Command::Help),
    ("--version", Command::Version),
    ("-V", Command::Version),
];

const FILTERS: &[&str] = &["limit", "kind", "tag", "sort", "since", "until"];

impl Command {
    /// What the command accepts after its name.
    fn spec(self) -> Spec {
        let (flags, options, plain): (&'static [&'static str], &'static [&'static str], _) =
            match self {
                Self::Help
                | Self::Paths
                | Self::Version
                | Self::Tags
                | Self::Actions
                | Self::Pause
                | Self::Resume
                | Self::Status
                | Self::Reindex => (&["json"], &[], (0, 0)),
                Self::List => (&["json", "pinned"], FILTERS, (0, 0)),
                Self::Search => (
                    &["json", "pinned"],
                    &["limit", "kind", "tag", "sort", "since", "until", "mode"],
                    (1, 1),
                ),
                Self::Get => (&["json", "reveal"], &[], (1, 1)),
                Self::Copy => (&["json"], &["as", "transform", "action"], (1, 1)),
                Self::Add => (&["json"], &[], (0, 1)),
                Self::Pin => (&["json", "unpin"], &[], (1, 1)),
                Self::Tag | Self::Delete => (&["json"], &[], (1, MANY)),
                Self::Clear => (&["json", "history", "system"], &[], (0, 0)),
                Self::Export | Self::Import => (&["json"], &["format"], (1, 1)),
                Self::Journal => (&["json", "clear"], &["limit"], (0, 0)),
                Self::Bench => (&["json", "report-only"], &["count"], (0, 0)),
                // The snippets have commands of their own.
                Self::Snippets => (&[], &[], (0, MANY)),
            };
        Spec {
            flags,
            options,
            plain,
        }
    }
}

fn command_of(word: &str) -> Option<Command> {
    COMMANDS
        .iter()
        .chain(ALIASES)
        .find(|(name, _)| *name == word)
        .map(|(_, command)| *command)
}

/// Whether the first argument of a launch asks for the command line.
pub fn is_command(word: &str) -> bool {
    command_of(word).is_some()
}

/// What a command works with: the data, the clipboard and the streams.
pub struct Console<'a> {
    pub engine: &'a Engine,
    pub clipboard: &'a dyn Clipboard,
    pub input: &'a mut dyn Read,
    pub out: &'a mut dyn Write,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PathsReport {
    data_dir: String,
    portable: bool,
    settings: String,
    logs: String,
    history: String,
    blobs: String,
}

/// A failure of the command line itself, as opposed to a failure of the work.
fn is_usage(error: &Error) -> bool {
    matches!(
        error.code.as_str(),
        "unknownCommand"
            | "unknownOption"
            | "missingValue"
            | "unexpectedValue"
            | "missingArgument"
            | "unexpectedArgument"
            | "badNumber"
            | "badValue"
    )
}

pub(crate) fn print_json<T: Serialize>(out: &mut dyn Write, value: &T) -> Result<()> {
    let text = serde_json::to_string_pretty(value)?;
    writeln!(out, "{text}")?;
    Ok(())
}

fn bad_value(option: &str, value: &str) -> Error {
    Error::new("badValue")
        .with("option", option)
        .with("value", value)
}

pub(crate) fn number<T: std::str::FromStr>(text: &str) -> Result<T> {
    text.parse()
        .map_err(|_| Error::new("badNumber").with("value", text))
}

fn limit(args: &Args) -> Result<u32> {
    args.option("limit").map_or(Ok(50), number)
}

/// A moment so long ago: `30m`, `12h`, `7d`.
fn ago(option: &str, text: &str) -> Result<i64> {
    let (digits, unit) = text.split_at(text.len().saturating_sub(1));
    let unit_ms: i64 = match unit {
        "m" => 60_000,
        "h" => 3_600_000,
        "d" => 86_400_000,
        _ => return Err(bad_value(option, text)),
    };
    let count: i64 = digits.parse().map_err(|_| bad_value(option, text))?;
    Ok(now_ms().saturating_sub(count.saturating_mul(unit_ms)))
}

/// The list the options of `list` and `search` ask for.
fn query(args: &Args, text: &str) -> Result<Query> {
    let kinds = args
        .option("kind")
        .into_iter()
        .flat_map(|names| names.split(','))
        .map(|name| ContentKind::parse(name.trim()).ok_or_else(|| bad_value("kind", name)))
        .collect::<Result<Vec<_>>>()?;
    let moment = |name: &str| args.option(name).map(|age| ago(name, age)).transpose();
    Ok(Query {
        text: text.to_owned(),
        mode: match args.option("mode") {
            Some(name) => SearchMode::parse(name).ok_or_else(|| bad_value("mode", name))?,
            None => SearchMode::default(),
        },
        sort: match args.option("sort") {
            Some(name) => Sort::parse(name).ok_or_else(|| bad_value("sort", name))?,
            None => Sort::default(),
        },
        kinds,
        tag: args.option("tag").map(str::to_owned),
        pinned_only: args.flag("pinned"),
        since: moment("since")?,
        until: moment("until")?,
        limit: limit(args)?,
        after: None,
        full: false,
    })
}

fn print_entries(out: &mut dyn Write, entries: &[Entry], json: bool) -> Result<()> {
    if json {
        return print_json(out, &entries);
    }
    for entry in entries {
        writeln!(
            out,
            "{:>6} {} {:<6}  {}",
            entry.id,
            if entry.pinned { '*' } else { ' ' },
            entry.kind.as_str(),
            entry.preview
        )?;
    }
    Ok(())
}

/// The steps `copy` is asked to apply: the transformations in the order
/// they are named, then the action.
fn steps(console: &Console, args: &Args) -> Result<Vec<Step>> {
    let mut steps = Vec::new();
    for name in args
        .option("transform")
        .into_iter()
        .flat_map(|names| names.split(','))
    {
        let transform =
            Transform::by_name(name.trim()).ok_or_else(|| bad_value("transform", name))?;
        steps.push(Step::Transform(transform));
    }
    if let Some(wanted) = args.option("action") {
        let actions = console.engine.history.store().actions()?;
        let action = actions
            .iter()
            .find(|action| wanted.parse() == Ok(action.id))
            .or_else(|| {
                actions
                    .iter()
                    .find(|action| action.name.eq_ignore_ascii_case(wanted))
            })
            .ok_or_else(|| Error::new("notFound").with("action", wanted))?;
        steps.extend(action.steps.iter().cloned());
    }
    Ok(steps)
}

fn format_of(args: &Args, file: &Path) -> Result<Format> {
    match args.option("format") {
        Some(name) => Format::parse(name).ok_or_else(|| bad_value("format", name)),
        None => Ok(Format::of_path(file).unwrap_or(Format::Json)),
    }
}

/// The text a command is given: an argument, or standard input for `-` and
/// for no argument at all.
pub(crate) fn text_or_input(console: &mut Console, argument: Option<&String>) -> Result<String> {
    match argument {
        Some(text) if text != "-" => Ok(text.clone()),
        _ => {
            let mut text = String::new();
            console.input.read_to_string(&mut text)?;
            // The line end a shell adds after `echo` is not part of the text.
            let trimmed = text.trim_end_matches(['\r', '\n']).len();
            text.truncate(trimmed);
            Ok(text)
        }
    }
}

fn not_found(id: i64) -> Error {
    Error::new("notFound").with("id", id)
}

fn execute(words: &[String], console: &mut Console) -> Result<()> {
    let Some(first) = words.first() else {
        console.out.write_all(HELP.as_bytes())?;
        return Ok(());
    };
    let command =
        command_of(first).ok_or_else(|| Error::new("unknownCommand").with("command", first))?;
    if command == Command::Snippets {
        return snippets::run(&words[1..], console);
    }
    let args = Args::parse(&words[1..], &command.spec())?;
    let json = args.flag("json");
    let engine = console.engine;
    let history = &engine.history;
    let settings = engine.settings();

    match command {
        Command::Help => console.out.write_all(HELP.as_bytes())?,
        Command::Version => {
            if json {
                print_json(console.out, &serde_json::json!({ "version": VERSION }))?;
            } else {
                writeln!(console.out, "ClipIt {VERSION}")?;
            }
        }
        Command::Paths => {
            let paths = &engine.paths;
            let report = PathsReport {
                data_dir: paths.root.display().to_string(),
                portable: paths.portable,
                settings: paths.settings().display().to_string(),
                logs: paths.logs().display().to_string(),
                history: paths.history_db().display().to_string(),
                blobs: paths.blobs().display().to_string(),
            };
            if json {
                print_json(console.out, &report)?;
            } else {
                writeln!(console.out, "data      {}", report.data_dir)?;
                writeln!(console.out, "settings  {}", report.settings)?;
                writeln!(console.out, "history   {}", report.history)?;
                writeln!(console.out, "pictures  {}", report.blobs)?;
                writeln!(console.out, "logs      {}", report.logs)?;
                if report.portable {
                    writeln!(console.out, "portable copy")?;
                }
            }
        }
        Command::List => {
            let page = history.list(&query(&args, "")?)?;
            print_entries(console.out, &page.entries, json)?;
        }
        Command::Search => {
            let page = history.search(&query(&args, &args.plain[0])?, Asker::Other)?;
            print_entries(console.out, &page.entries, json)?;
        }
        Command::Get => {
            let id: i64 = number(&args.plain[0])?;
            let entry = history
                .view(id, args.flag("reveal"))?
                .ok_or_else(|| not_found(id))?;
            if json {
                print_json(console.out, &entry)?;
            } else if entry.masked && !args.flag("reveal") {
                return Err(Error::new("secretHidden").with("id", id));
            } else if entry.kind == ContentKind::Image {
                writeln!(console.out, "{}", entry.preview)?;
            } else {
                writeln!(console.out, "{}", entry.text)?;
            }
        }
        Command::Copy => {
            let id: i64 = number(&args.plain[0])?;
            let form = match args.option("as") {
                Some(name) => PasteAs::parse(name).ok_or_else(|| bad_value("as", name))?,
                None => PasteAs::default(),
            };
            let steps = steps(console, &args)?;
            history
                .payload_with(id, form, &steps)?
                .write(console.clipboard)?;
            history.used(id, "", &settings)?;
            if json {
                print_json(console.out, &serde_json::json!({ "copied": id }))?;
            } else {
                writeln!(console.out, "copied {id}")?;
            }
        }
        Command::Add => {
            let text = text_or_input(console, args.plain.first())?;
            // A secret kept in memory only would be gone with this process:
            // saying "added" about it would be untrue.
            let entry = history
                .add_text(&text, &settings)?
                .filter(|entry| entry.id > 0)
                .ok_or_else(|| Error::new("notKept"))?;
            if json {
                print_json(console.out, &entry)?;
            } else {
                writeln!(console.out, "added {}", entry.id)?;
            }
        }
        Command::Pin => {
            let id: i64 = number(&args.plain[0])?;
            let pinned = !args.flag("unpin");
            let entry = history.pin(id, pinned)?.ok_or_else(|| not_found(id))?;
            if json {
                print_json(console.out, &entry)?;
            } else {
                let done = if pinned { "pinned" } else { "unpinned" };
                writeln!(console.out, "{done} {id}")?;
            }
        }
        Command::Tag => {
            let id: i64 = number(&args.plain[0])?;
            let entry = history
                .set_tags(id, &args.plain[1..])?
                .ok_or_else(|| not_found(id))?;
            if json {
                print_json(console.out, &entry)?;
            } else {
                writeln!(console.out, "{id}  {}", entry.tags.join(", "))?;
            }
        }
        Command::Tags => {
            let tags = history.tags()?;
            if json {
                print_json(console.out, &tags)?;
            } else {
                for tag in tags {
                    writeln!(console.out, "{:>6}  {}", tag.count, tag.name)?;
                }
            }
        }
        Command::Delete => {
            let ids = args
                .plain
                .iter()
                .map(|text| number::<i64>(text))
                .collect::<Result<Vec<_>>>()?;
            let mut deleted = Vec::new();
            let mut missing = Vec::new();
            for id in ids {
                if history.delete(id, &settings)? {
                    deleted.push(id);
                } else {
                    missing.push(id);
                }
            }
            if json {
                print_json(console.out, &serde_json::json!({ "deleted": deleted }))?;
            } else {
                for id in &deleted {
                    writeln!(console.out, "deleted {id}")?;
                }
            }
            if let Some(id) = missing.first() {
                return Err(not_found(*id));
            }
        }
        Command::Clear => {
            if args.flag("history") {
                let removed = history.clear_unpinned(&settings)?;
                if json {
                    print_json(console.out, &serde_json::json!({ "removed": removed }))?;
                } else {
                    writeln!(console.out, "removed {removed} entries")?;
                }
            } else {
                let system = args.flag("system") || settings.clear_windows_history;
                history.clear_clipboard(console.clipboard, &settings, system)?;
                if json {
                    print_json(console.out, &serde_json::json!({ "cleared": true }))?;
                } else {
                    writeln!(console.out, "clipboard cleared")?;
                }
            }
        }
        Command::Actions => {
            let actions = history.store().actions()?;
            if json {
                print_json(console.out, &actions)?;
            } else {
                for action in actions {
                    writeln!(
                        console.out,
                        "{:>6}  {}  ({} steps)",
                        action.id,
                        action.name,
                        action.steps.len()
                    )?;
                }
            }
        }
        Command::Export => {
            let file = Path::new(&args.plain[0]);
            let count = transfer::export(history, &settings, format_of(&args, file)?, file)?;
            if json {
                print_json(console.out, &serde_json::json!({ "exported": count }))?;
            } else {
                writeln!(console.out, "exported {count} entries")?;
            }
        }
        Command::Import => {
            let file = Path::new(&args.plain[0]);
            let imported = transfer::import(history, &settings, format_of(&args, file)?, file)?;
            if json {
                print_json(console.out, &imported)?;
            } else {
                writeln!(
                    console.out,
                    "added {} entries, skipped {}",
                    imported.added, imported.skipped
                )?;
            }
        }
        Command::Journal => {
            if args.flag("clear") {
                let removed = history.clear_journal()?;
                if json {
                    print_json(console.out, &serde_json::json!({ "removed": removed }))?;
                } else {
                    writeln!(console.out, "removed {removed} lines")?;
                }
            } else {
                let events = history.journal(limit(&args)?, None)?;
                if json {
                    print_json(console.out, &events)?;
                } else {
                    for event in events {
                        writeln!(
                            console.out,
                            "{:>13}  {:<16}  {:<14}  {}",
                            event.at,
                            event.kind.as_str(),
                            event.app,
                            if event.secret {
                                "(secret)"
                            } else {
                                event.preview.as_str()
                            }
                        )?;
                    }
                }
            }
        }
        Command::Pause | Command::Resume => {
            let incognito = command == Command::Pause;
            engine.update_settings(|settings| settings.incognito = incognito)?;
            if json {
                print_json(console.out, &serde_json::json!({ "paused": incognito }))?;
            } else if incognito {
                writeln!(console.out, "capture paused")?;
            } else {
                writeln!(console.out, "capture resumed")?;
            }
        }
        Command::Status => {
            let entries = history.count()?;
            if json {
                print_json(
                    console.out,
                    &serde_json::json!({
                        "version": VERSION,
                        "entries": entries,
                        "paused": settings.incognito,
                    }),
                )?;
            } else {
                writeln!(console.out, "entries  {entries}")?;
                let capture = if settings.incognito { "paused" } else { "on" };
                writeln!(console.out, "capture  {capture}")?;
            }
        }
        Command::Reindex => {
            let synced = engine.os_search.sync(history, settings.os_search)?;
            if json {
                print_json(
                    console.out,
                    &serde_json::json!({
                        "enabled": settings.os_search,
                        "added": synced.added,
                        "removed": synced.removed,
                    }),
                )?;
            } else if settings.os_search {
                writeln!(
                    console.out,
                    "added {}, removed {}",
                    synced.added, synced.removed
                )?;
            } else {
                writeln!(console.out, "the search of the system is turned off")?;
            }
        }
        Command::Bench => bench::run(&args, console.out)?,
        Command::Snippets => unreachable!("the snippets are handled before the options are read"),
    }
    Ok(())
}

/// Runs the command in `words` (the arguments without the program name) and
/// returns the exit code. The result goes to the output of the console, a
/// failure to `err`.
pub fn run_with(words: &[String], console: &mut Console, err: &mut dyn Write) -> i32 {
    match execute(words, console) {
        Ok(()) => EXIT_OK,
        Err(error) => {
            let usage = is_usage(&error);
            let _ = writeln!(err, "error: {error}");
            if usage {
                let _ = writeln!(err, "Run `clipit help` for the list of commands.");
                EXIT_USAGE
            } else {
                EXIT_FAILED
            }
        }
    }
}

/// Runs the command of a launch: `arguments` are those of the process, with
/// the program name first.
pub fn run(arguments: &[String], engine: &Engine) -> i32 {
    let words = arguments.get(1..).unwrap_or_default();
    let clipboard = SystemClipboard::new();
    let mut console = Console {
        engine,
        clipboard: &clipboard,
        input: &mut io::stdin().lock(),
        out: &mut io::stdout().lock(),
    };
    run_with(words, &mut console, &mut io::stderr().lock())
}

#[cfg(test)]
mod tests;
