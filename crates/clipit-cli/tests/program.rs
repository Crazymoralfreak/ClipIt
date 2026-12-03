//! The console program itself, started the way a script starts it.

use std::io::Write;
use std::process::{Command, Stdio};

use serde_json::Value;

fn clipit(data: &std::path::Path, arguments: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_clipit-cli"))
        .args(arguments)
        .env("CLIPIT_DATA_DIR", data)
        .output()
        .expect("clipit-cli starts")
}

#[test]
fn the_program_works_on_the_folder_it_is_told_to_use() {
    let folder = tempfile::tempdir().unwrap();
    let data = folder.path().join("history");

    let paths = clipit(&data, &["paths", "--json"]);
    assert!(paths.status.success());
    let json: Value = serde_json::from_slice(&paths.stdout).unwrap();
    assert_eq!(json["dataDir"], data.display().to_string());
    // Opening the folder creates it, with the place for the logs.
    assert!(data.join("logs").is_dir());

    let version = clipit(&data, &["version"]);
    assert!(version.status.success());
    assert_eq!(
        String::from_utf8_lossy(&version.stdout).trim(),
        format!("ClipIt {}", env!("CARGO_PKG_VERSION"))
    );
}

/// What the release check does with the built program: add an entry, find
/// it, read it back. Each command is a process of its own, so this is also
/// the proof that what one command wrote the next one reads.
#[test]
fn an_entry_added_by_one_run_is_found_and_read_by_the_next() {
    let folder = tempfile::tempdir().unwrap();
    let data = folder.path();

    let added = clipit(data, &["add", "smoke check of the release", "--json"]);
    assert!(
        added.status.success(),
        "{}",
        String::from_utf8_lossy(&added.stderr)
    );
    let entry: Value = serde_json::from_slice(&added.stdout).unwrap();
    let id = entry["id"].as_i64().unwrap();

    let found = clipit(data, &["search", "smoke", "--json"]);
    assert!(found.status.success());
    let found: Value = serde_json::from_slice(&found.stdout).unwrap();
    assert_eq!(found[0]["id"], id);

    let read = clipit(data, &["get", &id.to_string(), "--json"]);
    assert!(read.status.success());
    let read: Value = serde_json::from_slice(&read.stdout).unwrap();
    assert_eq!(read["text"], "smoke check of the release");

    // Paused by one run, the capture stays paused for the next.
    assert!(clipit(data, &["pause"]).status.success());
    let status = clipit(data, &["status", "--json"]);
    let status: Value = serde_json::from_slice(&status.stdout).unwrap();
    assert_eq!(status["paused"], true);
    assert_eq!(status["entries"], 1);
}

#[test]
fn text_is_taken_from_a_pipe() {
    let folder = tempfile::tempdir().unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_clipit-cli"))
        .args(["add", "--json"])
        .env("CLIPIT_DATA_DIR", folder.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("clipit-cli starts");
    child
        .stdin
        .take()
        .unwrap()
        .write_all("piped: привет\n".as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let entry: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(entry["text"], "piped: привет");
}

#[test]
fn a_wrong_command_exits_with_two() {
    let folder = tempfile::tempdir().unwrap();
    let wrong = clipit(folder.path(), &["frobnicate"]);
    assert_eq!(wrong.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&wrong.stderr).contains("unknownCommand"));
}

#[test]
fn a_data_folder_that_cannot_be_opened_exits_with_one() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("file");
    std::fs::write(&file, "").unwrap();
    let failed = clipit(&file.join("data"), &["version"]);
    assert_eq!(failed.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&failed.stderr).starts_with("error: "));
}
