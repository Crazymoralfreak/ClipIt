//! The command line of ClipIt.
//!
//! The same commands are reached two ways: `ClipIt.exe <command>` runs one
//! without opening the window, and `clipit-cli` is a console program of its
//! own, which a terminal waits for. Both work on the data folder the window
//! uses.
//!
//! Exit codes: 0 on success, 1 when the command failed, 2 when the command
//! line itself is wrong.

#![forbid(unsafe_code)]

mod args;

use std::io::{self, Write};

use clipit_core::{Error, Result};
use clipit_engine::Engine;
use serde::Serialize;

use crate::args::{Args, Spec};

pub const EXIT_OK: i32 = 0;
pub const EXIT_FAILED: i32 = 1;
pub const EXIT_USAGE: i32 = 2;

/// The version of ClipIt this command line was built with.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const HELP: &str = "\
ClipIt: clipboard history from the command line

Usage: clipit <command> [options]

Commands:
  paths      Show where ClipIt keeps its data
  version    Show the version
  help       Show this text

Options:
  --json     Print the result as JSON, for scripts

The data folder is the one the window uses. Set CLIPIT_DATA_DIR to work on
another one.
";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
    Help,
    Paths,
    Version,
}

/// Words that start a command. `ClipIt.exe` looks at its first argument with
/// this to decide between the window and the terminal.
const COMMANDS: &[(&str, Command)] = &[
    ("help", Command::Help),
    ("paths", Command::Paths),
    ("version", Command::Version),
];
/// Spellings of `help` and `version` people type out of habit.
const ALIASES: &[(&str, Command)] = &[
    ("--help", Command::Help),
    ("-h", Command::Help),
    ("--version", Command::Version),
    ("-V", Command::Version),
];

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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct VersionReport {
    version: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PathsReport {
    data_dir: String,
    portable: bool,
    settings: String,
    logs: String,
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
    )
}

fn print_json<T: Serialize>(out: &mut dyn Write, value: &T) -> Result<()> {
    let text = serde_json::to_string_pretty(value)?;
    writeln!(out, "{text}")?;
    Ok(())
}

fn execute(words: &[String], engine: &Engine, out: &mut dyn Write) -> Result<()> {
    const PLAIN: Spec = Spec {
        flags: &["json"],
        options: &[],
        plain: (0, 0),
    };
    let Some((first, rest)) = words.split_first() else {
        write!(out, "{HELP}")?;
        return Ok(());
    };
    let command =
        command_of(first).ok_or_else(|| Error::new("unknownCommand").with("command", first))?;
    let args = Args::parse(rest, &PLAIN)?;
    let json = args.flag("json");
    match command {
        Command::Help => write!(out, "{HELP}")?,
        Command::Version => {
            if json {
                print_json(out, &VersionReport { version: VERSION })?;
            } else {
                writeln!(out, "ClipIt {VERSION}")?;
            }
        }
        Command::Paths => {
            let paths = &engine.paths;
            let report = PathsReport {
                data_dir: paths.root.display().to_string(),
                portable: paths.portable,
                settings: paths.settings().display().to_string(),
                logs: paths.logs().display().to_string(),
            };
            if json {
                print_json(out, &report)?;
            } else {
                writeln!(out, "Data:     {}", report.data_dir)?;
                writeln!(out, "Settings: {}", report.settings)?;
                writeln!(out, "Logs:     {}", report.logs)?;
                if report.portable {
                    writeln!(out, "This is a portable copy.")?;
                }
            }
        }
    }
    Ok(())
}

/// Runs the command in `words` (the arguments without the program name) and
/// returns the exit code. The result goes to `out`, a failure to `err`.
pub fn run_with(
    words: &[String],
    engine: &Engine,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    match execute(words, engine, out) {
        Ok(()) => EXIT_OK,
        Err(error) => {
            let usage = is_usage(&error);
            // Nowhere to report to when the terminal itself is gone.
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
    run_with(
        words,
        engine,
        &mut io::stdout().lock(),
        &mut io::stderr().lock(),
    )
}

#[cfg(test)]
mod tests;
