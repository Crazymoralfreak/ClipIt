//! The console program itself, started the way a script starts it.

use std::process::Command;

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
