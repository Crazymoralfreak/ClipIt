//! Commands run the way a terminal runs them, on a data folder of their own.

use std::io::{self, Write};

use clipit_engine::Paths;
use serde_json::Value;

use super::*;

struct Run {
    code: i32,
    out: String,
    err: String,
}

fn run_in(engine: &Engine, line: &str) -> Run {
    let words: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = run_with(&words, engine, &mut out, &mut err);
    Run {
        code,
        out: String::from_utf8(out).unwrap(),
        err: String::from_utf8(err).unwrap(),
    }
}

fn engine() -> (tempfile::TempDir, Engine) {
    let folder = tempfile::tempdir().unwrap();
    let engine = Engine::open(Paths::at(folder.path())).unwrap();
    (folder, engine)
}

#[test]
fn the_first_argument_decides_between_the_window_and_the_terminal() {
    for word in [
        "help",
        "paths",
        "version",
        "--help",
        "-h",
        "--version",
        "-V",
    ] {
        assert!(is_command(word), "{word}");
    }
    for word in ["--autostart", "C:\\file.txt", "", "Help"] {
        assert!(!is_command(word), "{word}");
    }
}

#[test]
fn no_command_and_help_print_the_same_text() {
    let (_folder, engine) = engine();
    let bare = run_in(&engine, "");
    let help = run_in(&engine, "help");
    let dashed = run_in(&engine, "--help");
    assert_eq!(bare.code, EXIT_OK);
    assert_eq!(bare.out, help.out);
    assert_eq!(help.out, dashed.out);
    for (command, _) in COMMANDS {
        assert!(help.out.contains(command), "help does not name {command}");
    }
}

#[test]
fn version_is_the_one_of_the_crate() {
    let (_folder, engine) = engine();
    let plain = run_in(&engine, "version");
    assert_eq!(plain.out.trim(), format!("ClipIt {VERSION}"));
    let json: Value = serde_json::from_str(&run_in(&engine, "--version --json").out).unwrap();
    assert_eq!(json["version"], VERSION);
}

#[test]
fn paths_name_the_data_folder_of_the_engine() {
    let (folder, engine) = engine();
    let json: Value = serde_json::from_str(&run_in(&engine, "paths --json").out).unwrap();
    assert_eq!(json["dataDir"], folder.path().display().to_string());
    assert_eq!(json["portable"], false);
    assert!(json["settings"]
        .as_str()
        .unwrap()
        .ends_with("settings.json"));

    let plain = run_in(&engine, "paths");
    assert!(plain.out.contains(&folder.path().display().to_string()));
    assert!(!plain.out.contains("portable"));
}

#[test]
fn a_portable_copy_says_so() {
    let folder = tempfile::tempdir().unwrap();
    let paths = Paths {
        root: folder.path().join("data"),
        portable: true,
    };
    let engine = Engine::open(paths).unwrap();
    assert!(run_in(&engine, "paths").out.contains("portable copy"));
    let json: Value = serde_json::from_str(&run_in(&engine, "paths --json").out).unwrap();
    assert_eq!(json["portable"], true);
}

#[test]
fn a_wrong_command_line_exits_with_two_and_says_why() {
    let (_folder, engine) = engine();
    for (line, code) in [
        ("frobnicate", "unknownCommand"),
        ("version --loud", "unknownOption"),
        ("version extra", "unexpectedArgument"),
        ("paths --json=1", "unexpectedValue"),
    ] {
        let run = run_in(&engine, line);
        assert_eq!(run.code, EXIT_USAGE, "{line}");
        assert!(run.err.contains(code), "{line}: {}", run.err);
        assert!(run.err.contains("clipit help"), "{line}");
        assert_eq!(run.out, "", "{line}");
    }
}

/// A terminal that went away: every write fails.
struct Closed;

impl Write for Closed {
    fn write(&mut self, _bytes: &[u8]) -> io::Result<usize> {
        Err(io::Error::new(io::ErrorKind::BrokenPipe, "closed"))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn output_that_cannot_be_written_is_a_failure_not_a_usage_error() {
    let (_folder, engine) = engine();
    for line in [
        "help",
        "version",
        "version --json",
        "paths",
        "paths --json",
        "",
    ] {
        let words: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
        let mut err = Vec::new();
        let code = run_with(&words, &engine, &mut Closed, &mut err);
        assert_eq!(code, EXIT_FAILED, "{line}");
        assert!(String::from_utf8(err).unwrap().starts_with("error: io"));
    }
    // With both streams gone there is nothing left to do but return the code.
    let words = vec![String::from("version")];
    assert_eq!(
        run_with(&words, &engine, &mut Closed, &mut Closed),
        EXIT_FAILED
    );
}

#[test]
fn the_arguments_of_a_launch_start_with_the_program_name() {
    let (_folder, engine) = engine();
    let arguments = vec![String::from("clipit-cli"), String::from("version")];
    assert_eq!(run(&arguments, &engine), EXIT_OK);
    // A launch without any arguments at all, as some hosts start programs.
    assert_eq!(run(&[], &engine), EXIT_OK);
}
