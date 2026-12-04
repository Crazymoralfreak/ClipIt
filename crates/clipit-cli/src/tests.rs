//! Commands run the way a terminal runs them, on a data folder of their own
//! and with a clipboard that only remembers what was put on it.

use std::fs;
use std::io::{self, Write};

use clipit_capture::{MockClipboard, Written};
use clipit_engine::{OsSearch, Paths, RawClip, SecretPolicy, Settings};
use serde_json::Value;

use super::*;

/// A token of the kind the classifier takes for a secret.
const TOKEN: &str = "ghp_16C7e42F292c6912E7710c838347Ae178B4a";

struct Run {
    code: i32,
    out: String,
    err: String,
}

impl Run {
    fn json(&self) -> Value {
        serde_json::from_str(&self.out)
            .unwrap_or_else(|error| panic!("not JSON ({error}): {}\n{}", self.out, self.err))
    }

    /// The number a command printed after a word: `added 7` gives 7.
    fn id(&self) -> i64 {
        self.out
            .split_whitespace()
            .nth(1)
            .and_then(|word| word.parse().ok())
            .unwrap_or_else(|| panic!("no number in {:?} ({})", self.out, self.err))
    }
}

struct Desk {
    engine: Engine,
    clipboard: MockClipboard,
    /// The last field, so it is dropped last: Windows cannot remove a folder
    /// with an open database in it, and the folder would be left behind.
    folder: tempfile::TempDir,
}

impl Desk {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let engine = Engine::open_with(
            Paths::at(folder.path().join("data")),
            OsSearch::folder(folder.path().join("search")),
        )
        .unwrap();
        Self {
            folder,
            engine,
            clipboard: MockClipboard::new(),
        }
    }

    fn words(&self, words: &[&str], input: &str) -> Run {
        let words: Vec<String> = words.iter().map(|&word| word.to_owned()).collect();
        let mut out = Vec::new();
        let mut err = Vec::new();
        let mut input = input.as_bytes();
        let mut console = Console {
            engine: &self.engine,
            clipboard: &self.clipboard,
            input: &mut input,
            out: &mut out,
        };
        let code = run_with(&words, &mut console, &mut err);
        Run {
            code,
            out: String::from_utf8(out).unwrap(),
            err: String::from_utf8(err).unwrap(),
        }
    }

    fn run(&self, line: &str) -> Run {
        let words: Vec<&str> = line.split_whitespace().collect();
        self.words(&words, "")
    }

    /// Runs a command that must succeed.
    fn ok(&self, line: &str) -> Run {
        let run = self.run(line);
        assert_eq!(run.code, EXIT_OK, "{line}: {}", run.err);
        run
    }

    fn add(&self, text: &str) -> i64 {
        let run = self.words(&["add", text], "");
        assert_eq!(run.code, EXIT_OK, "{}", run.err);
        run.id()
    }

    fn file(&self, name: &str) -> String {
        self.folder.path().join(name).display().to_string()
    }

    fn texts(&self, line: &str) -> Vec<String> {
        self.ok(line)
            .json()
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["preview"].as_str().unwrap().to_owned())
            .collect()
    }
}

#[test]
fn the_first_argument_decides_between_the_window_and_the_terminal() {
    for word in [
        "help",
        "paths",
        "version",
        "list",
        "snippets",
        "--help",
        "-h",
        "--version",
        "-V",
    ] {
        assert!(is_command(word), "{word}");
    }
    for word in [
        "--autostart",
        "C:\\file.txt",
        "",
        "Help",
        "clipit://entry/5",
    ] {
        assert!(!is_command(word), "{word}");
    }
}

#[test]
fn no_command_and_help_print_the_same_text() {
    let desk = Desk::new();
    let bare = desk.run("");
    let help = desk.run("help");
    let dashed = desk.run("--help");
    assert_eq!(bare.code, EXIT_OK);
    assert_eq!(bare.out, help.out);
    assert_eq!(help.out, dashed.out);
    for (command, _) in COMMANDS {
        assert!(help.out.contains(command), "help does not name {command}");
    }
    // Every transformation the help names exists, and none is left out.
    for transform in Transform::SIMPLE {
        assert!(help.out.contains(transform.name()), "{}", transform.name());
    }
}

#[test]
fn every_command_accepts_json() {
    for (name, command) in COMMANDS {
        if *command != Command::Snippets {
            assert!(command.spec().flags.contains(&"json"), "{name}");
        }
    }
}

#[test]
fn version_is_the_one_of_the_crate() {
    let desk = Desk::new();
    assert_eq!(desk.ok("version").out.trim(), format!("ClipIt {VERSION}"));
    assert_eq!(desk.ok("--version --json").json()["version"], VERSION);
}

#[test]
fn paths_name_the_data_folder_of_the_engine() {
    let desk = Desk::new();
    let json = desk.ok("paths --json").json();
    let data = desk.folder.path().join("data").display().to_string();
    assert_eq!(json["dataDir"], data);
    assert_eq!(json["portable"], false);
    assert!(json["settings"]
        .as_str()
        .unwrap()
        .ends_with("settings.json"));

    let plain = desk.ok("paths");
    assert!(plain.out.contains(&data));
    assert!(!plain.out.contains("portable"));
}

#[test]
fn a_portable_copy_says_so() {
    let mut desk = Desk::new();
    let paths = Paths {
        root: desk.folder.path().join("portable"),
        portable: true,
    };
    desk.engine = Engine::open_with(paths, OsSearch::folder(desk.file("search"))).unwrap();
    assert!(desk.ok("paths").out.contains("portable copy"));
    assert_eq!(desk.ok("paths --json").json()["portable"], true);
}

#[test]
fn a_wrong_command_line_exits_with_two_and_says_why() {
    let desk = Desk::new();
    for (line, code) in [
        ("frobnicate", "unknownCommand"),
        ("version --loud", "unknownOption"),
        ("version extra", "unexpectedArgument"),
        ("paths --json=1", "unexpectedValue"),
        ("get", "missingArgument"),
        ("get seven", "badNumber"),
        ("list --limit", "missingValue"),
        ("list --limit many", "badNumber"),
        ("list --kind sound", "badValue"),
        ("list --sort random", "badValue"),
        ("list --since yesterday", "badValue"),
        ("list --since 5w", "badValue"),
        ("search a --mode magic", "badValue"),
        ("copy 1 --as picture", "badValue"),
        ("copy 1 --transform shout", "badValue"),
        ("export file --format xml", "badValue"),
        ("snippets frobnicate", "unknownCommand"),
        ("snippets render a --set novalue", "badValue"),
        ("bench --count lots", "badNumber"),
    ] {
        let run = desk.run(line);
        assert_eq!(run.code, EXIT_USAGE, "{line}: {}", run.err);
        assert!(run.err.contains(code), "{line}: {}", run.err);
        assert!(run.err.contains("clipit help"), "{line}");
        assert_eq!(run.out, "", "{line}");
    }
}

#[test]
fn an_entry_is_added_listed_read_and_deleted() {
    let desk = Desk::new();
    let first = desk.add("the first entry");
    let second = desk.add("https://example.com/second");

    let list = desk.ok("list");
    let lines: Vec<&str> = list.out.lines().collect();
    assert_eq!(lines.len(), 2);
    // The last added comes first.
    assert!(lines[0].contains("https://example.com/second"));
    assert!(lines[0].contains("link"));
    assert!(lines[1].contains("the first entry"));

    assert_eq!(desk.ok(&format!("get {first}")).out, "the first entry\n");
    let json = desk.ok(&format!("get {second} --json")).json();
    assert_eq!(json["text"], "https://example.com/second");
    assert_eq!(json["kind"], "link");

    let deleted = desk.ok(&format!("delete {first} {second} --json")).json();
    assert_eq!(deleted["deleted"], serde_json::json!([first, second]));
    assert_eq!(desk.ok("list").out, "");

    let gone = desk.run(&format!("get {first}"));
    assert_eq!(gone.code, EXIT_FAILED);
    assert!(gone.err.contains("notFound"));
    // What can be deleted is deleted, and the missing one is named.
    let third = desk.add("the third entry");
    let partly = desk.run(&format!("delete {third} {first}"));
    assert_eq!(partly.code, EXIT_FAILED);
    assert_eq!(partly.out, format!("deleted {third}\n"));
    assert!(partly.err.contains("notFound"));
}

#[test]
fn add_reads_standard_input_when_no_text_is_given() {
    let desk = Desk::new();
    let piped = desk.words(&["add"], "two lines\nfrom a pipe\r\n");
    assert_eq!(piped.code, EXIT_OK, "{}", piped.err);
    assert_eq!(
        desk.ok(&format!("get {}", piped.id())).out,
        "two lines\nfrom a pipe\n"
    );
    let dashed = desk.words(&["add", "-", "--json"], "after a dash");
    assert_eq!(dashed.json()["text"], "after a dash");

    // Nothing to add is a failure, not an empty entry.
    let empty = desk.words(&["add"], "\n");
    assert_eq!(empty.code, EXIT_FAILED);
    assert!(empty.err.contains("notKept"));
    assert_eq!(desk.texts("list --json").len(), 2);
}

#[test]
fn the_list_is_filtered_sorted_and_limited() {
    let desk = Desk::new();
    let note = desk.add("a plain note about invoices");
    desk.add("https://example.com/invoices");
    desk.add("someone@example.com");
    desk.add("#ff8800");
    desk.ok(&format!("pin {note}"));
    desk.ok(&format!("tag {note} work"));

    assert_eq!(desk.texts("list --json").len(), 4);
    assert_eq!(
        desk.texts("list --json --kind link"),
        ["https://example.com/invoices"]
    );
    assert_eq!(desk.texts("list --json --kind link,email").len(), 2);
    assert_eq!(
        desk.texts("list --json --pinned"),
        ["a plain note about invoices"]
    );
    assert_eq!(
        desk.texts("list --json --tag WORK"),
        ["a plain note about invoices"]
    );
    // A pinned entry stays first whatever the order.
    assert_eq!(
        desk.texts("list --json --limit 1"),
        ["a plain note about invoices"]
    );
    assert_eq!(
        desk.texts("list --json --sort largest --limit 2")[1],
        "https://example.com/invoices"
    );
    // Everything was added a moment ago.
    assert_eq!(desk.texts("list --json --since 1h").len(), 4);
    assert_eq!(desk.texts("list --json --until 1h").len(), 0);
    assert!(desk.ok("list").out.lines().next().unwrap().contains('*'));
}

#[test]
fn the_search_has_three_modes() {
    let desk = Desk::new();
    desk.add("quarterly invoice for the client");
    desk.add("meeting notes");
    desk.add("error code 4711 in module");

    assert_eq!(
        desk.texts("search invoice --json"),
        ["quarterly invoice for the client"]
    );
    // The beginning of a word is enough.
    assert_eq!(desk.texts("search meet --json"), ["meeting notes"]);
    assert_eq!(
        desk.texts("search qrtinv --json --mode fuzzy"),
        ["quarterly invoice for the client"]
    );
    assert_eq!(
        desk.texts(r"search code\s\d{4} --json --mode regex"),
        ["error code 4711 in module"]
    );
    assert_eq!(desk.texts("search nothing --json").len(), 0);

    let bad = desk.run("search ( --mode regex");
    assert_eq!(bad.code, EXIT_FAILED);
    assert!(bad.err.contains("badRegex"));
}

#[test]
fn pin_and_tag_change_one_entry() {
    let desk = Desk::new();
    let id = desk.add("to be kept");

    assert_eq!(desk.ok(&format!("pin {id} --json")).json()["pinned"], true);
    assert_eq!(
        desk.ok(&format!("pin {id} --unpin")).out,
        format!("unpinned {id}\n")
    );
    assert_eq!(desk.ok(&format!("get {id} --json")).json()["pinned"], false);

    let tagged = desk.ok(&format!("tag {id} work urgent --json")).json();
    assert_eq!(tagged["tags"], serde_json::json!(["urgent", "work"]));
    let tags = desk.ok("tags --json").json();
    assert_eq!(tags.as_array().unwrap().len(), 2);
    assert!(desk.ok("tags").out.contains("work"));
    // No tags named: all of them are removed.
    assert_eq!(
        desk.ok(&format!("tag {id} --json")).json()["tags"],
        serde_json::json!([])
    );

    for line in ["pin 999", "tag 999 work"] {
        let missing = desk.run(line);
        assert_eq!(missing.code, EXIT_FAILED, "{line}");
        assert!(missing.err.contains("notFound"), "{line}");
    }
}

#[test]
fn copy_puts_an_entry_on_the_clipboard() {
    let desk = Desk::new();
    let id = desk.add("  Some Text  ");

    assert_eq!(desk.ok(&format!("copy {id}")).out, format!("copied {id}\n"));
    assert_eq!(
        desk.clipboard.written(),
        Some(Written::Text(String::from("  Some Text  ")))
    );
    // A copy counts as a use.
    assert_eq!(desk.ok(&format!("get {id} --json")).json()["uses"], 1);

    desk.ok(&format!("copy {id} --transform trim,upper"));
    assert_eq!(
        desk.clipboard.written(),
        Some(Written::Text(String::from("SOME TEXT")))
    );

    let missing = desk.run("copy 999");
    assert_eq!(missing.code, EXIT_FAILED);
    assert!(missing.err.contains("notFound"));
}

#[test]
fn copy_keeps_the_formatting_or_turns_it_into_text() {
    let desk = Desk::new();
    let mut clip = RawClip::text("bold words");
    clip.html = String::from("<b>bold</b> words");
    let id = desk.engine.ingest(clip).unwrap().unwrap().id;

    desk.ok(&format!("copy {id}"));
    assert_eq!(
        desk.clipboard.written(),
        Some(Written::Rich {
            text: String::from("bold words"),
            html: String::from("<b>bold</b> words"),
            rtf: String::new(),
        })
    );
    desk.ok(&format!("copy {id} --as plain"));
    assert_eq!(
        desk.clipboard.written(),
        Some(Written::Text(String::from("bold words")))
    );
    desk.ok(&format!("copy {id} --as markdown"));
    assert_eq!(
        desk.clipboard.written(),
        Some(Written::Text(String::from("**bold** words")))
    );
    desk.ok(&format!("copy {id} --as html"));
    assert_eq!(
        desk.clipboard.written(),
        Some(Written::Text(String::from("<b>bold</b> words")))
    );
}

#[test]
fn copy_applies_an_action_of_the_library() {
    let desk = Desk::new();
    let store = desk.engine.history.store();
    let script = store
        .save_script(None, "Exclaim", "return text .. '!'", now_ms())
        .unwrap();
    let action = store
        .save_action(
            None,
            "Shout",
            &[
                Step::Transform(Transform::Upper),
                Step::Script { script: script.id },
            ],
            now_ms(),
        )
        .unwrap();
    let id = desk.add("quiet");

    let listed = desk.ok("actions");
    assert!(listed.out.contains("Shout"));
    assert!(listed.out.contains("2 steps"));
    assert_eq!(desk.ok("actions --json").json()[0]["name"], "Shout");

    for name in [action.id.to_string(), String::from("shout")] {
        desk.ok(&format!("copy {id} --action {name}"));
        assert_eq!(
            desk.clipboard.written(),
            Some(Written::Text(String::from("QUIET!")))
        );
    }
    // The transformations named come before the action.
    desk.ok(&format!(
        "copy {id} --transform base64Encode --action Shout"
    ));
    assert_eq!(
        desk.clipboard.written(),
        Some(Written::Text(String::from("CXVPZXQ=!")))
    );

    let missing = desk.run(&format!("copy {id} --action whisper"));
    assert_eq!(missing.code, EXIT_FAILED);
    assert!(missing.err.contains("notFound"));
}

#[test]
fn a_secret_is_shown_only_when_asked_and_copied_as_a_secret() {
    let desk = Desk::new();
    desk.engine
        .update_settings(|settings| settings.secret_policy = SecretPolicy::Keep)
        .unwrap();
    let id = desk.add(TOKEN);

    let listed = desk.ok("list");
    assert!(!listed.out.contains(TOKEN));
    assert!(!desk.ok("list --json").out.contains(TOKEN));
    assert!(!desk.ok(&format!("get {id} --json")).out.contains(TOKEN));

    let hidden = desk.run(&format!("get {id}"));
    assert_eq!(hidden.code, EXIT_FAILED);
    assert!(hidden.err.contains("secretHidden"));
    assert!(!hidden.err.contains(TOKEN));

    assert_eq!(
        desk.ok(&format!("get {id} --reveal")).out,
        format!("{TOKEN}\n")
    );
    assert_eq!(
        desk.ok(&format!("get {id} --reveal --json")).json()["text"],
        TOKEN
    );

    // Other clipboard managers are asked not to keep it.
    desk.ok(&format!("copy {id}"));
    assert_eq!(
        desk.clipboard.written(),
        Some(Written::Secret(String::from(TOKEN)))
    );
    desk.ok(&format!("copy {id} --transform lower"));
    assert_eq!(
        desk.clipboard.written(),
        Some(Written::Secret(TOKEN.to_lowercase()))
    );
    // The search does not find a secret by its content.
    assert_eq!(desk.texts("search ghp --json").len(), 0);
}

#[test]
fn a_secret_that_is_not_to_be_kept_is_not_added() {
    let desk = Desk::new();
    // In memory only, which ends with the command, or not at all.
    for policy in [SecretPolicy::Memory, SecretPolicy::Never] {
        desk.engine
            .set_settings(
                Settings {
                    secret_policy: policy,
                    ..desk.engine.settings()
                },
                true,
            )
            .unwrap();
        let refused = desk.words(&["add", TOKEN], "");
        assert_eq!(refused.code, EXIT_FAILED, "{policy:?}");
        assert!(refused.err.contains("notKept"), "{policy:?}");
        assert!(!refused.err.contains(TOKEN), "{policy:?}");
        assert_eq!(refused.out, "", "{policy:?}");
    }
    let database = fs::read(desk.engine.paths.history_db()).unwrap();
    assert!(!database
        .windows(TOKEN.len())
        .any(|bytes| bytes == TOKEN.as_bytes()));
}

#[test]
fn clear_empties_the_clipboard_and_the_history_apart() {
    let desk = Desk::new();
    let kept = desk.add("pinned and kept");
    desk.add("to be removed");
    desk.ok(&format!("pin {kept}"));
    desk.ok(&format!("copy {kept}"));

    assert!(desk.clipboard.written().is_some());
    assert_eq!(desk.ok("clear").out, "clipboard cleared\n");
    assert_eq!(desk.clipboard.written(), None);
    assert_eq!(desk.clipboard.system_history_cleared(), 0);
    // The history is not touched by it.
    assert_eq!(desk.texts("list --json").len(), 2);

    assert_eq!(desk.ok("clear --system --json").json()["cleared"], true);
    assert_eq!(desk.clipboard.system_history_cleared(), 1);

    assert_eq!(desk.ok("clear --history --json").json()["removed"], 1);
    assert_eq!(desk.texts("list --json"), ["pinned and kept"]);
    assert_eq!(desk.ok("clear --history").out, "removed 0 entries\n");
}

#[test]
fn pause_and_resume_stop_and_start_the_capture() {
    let desk = Desk::new();
    assert_eq!(desk.ok("status").out, "entries  0\ncapture  on\n");
    assert_eq!(desk.ok("pause").out, "capture paused\n");
    assert!(desk.engine.settings().incognito);
    assert_eq!(desk.ok("status --json").json()["paused"], true);
    assert_eq!(desk.ok("status").out, "entries  0\ncapture  paused\n");
    assert_eq!(
        desk.engine.ingest(RawClip::text("while paused")).unwrap(),
        None
    );

    assert_eq!(desk.ok("resume --json").json()["paused"], false);
    assert!(desk
        .engine
        .ingest(RawClip::text("after"))
        .unwrap()
        .is_some());
    assert_eq!(desk.texts("list --json"), ["after"]);
}

#[test]
fn the_history_is_exported_and_imported_in_three_formats() {
    let desk = Desk::new();
    desk.add("first, with a comma");
    desk.add("second\nin two lines");
    desk.engine
        .update_settings(|settings| settings.secret_policy = SecretPolicy::Keep)
        .unwrap();
    desk.add(TOKEN);

    // The format is told by the name of the file, or said outright.
    let cases: [(&str, &[&str]); 4] = [
        ("history.json", &[]),
        ("history.csv", &[]),
        ("history.txt", &[]),
        ("dump", &["--format", "csv"]),
    ];
    for (name, format) in cases {
        let file = desk.file(name);
        let exported = desk.words(&[&["export", &file, "--json"], format].concat(), "");
        assert_eq!(exported.code, EXIT_OK, "{name}: {}", exported.err);
        // The secret stays where it is.
        assert_eq!(exported.json()["exported"], 2, "{name}");
        let written = fs::read_to_string(&file).unwrap();
        assert!(written.contains("first, with a comma"), "{name}");
        assert!(!written.contains(TOKEN), "{name}");
        if name == "dump" {
            assert!(written.contains("created,used,kind"), "{name}");
        }

        let other = Desk::new();
        let imported = other.words(&[&["import", &file, "--json"], format].concat(), "");
        assert_eq!(imported.code, EXIT_OK, "{name}: {}", imported.err);
        assert_eq!(imported.json()["added"], 2, "{name}");
        assert_eq!(other.texts("list --json").len(), 2, "{name}");
        let found = other.ok("search second --json").json();
        assert_eq!(found.as_array().unwrap().len(), 1, "{name}");
        let id = found[0]["id"].as_i64().unwrap();
        assert_eq!(
            other.ok(&format!("get {id}")).out,
            "second\nin two lines\n",
            "{name}"
        );
        // A second import of the same file adds nothing.
        let again = other.words(&[&["import", &file], format].concat(), "");
        assert_eq!(again.out, "added 0 entries, skipped 2\n", "{name}");
    }

    let missing = desk.words(&["import", &desk.file("no such file.json")], "");
    assert_eq!(missing.code, EXIT_FAILED);
    assert!(missing.err.contains("fileFailed"));
}

#[test]
fn the_journal_names_what_was_done_without_the_secrets() {
    let desk = Desk::new();
    desk.engine
        .update_settings(|settings| settings.secret_policy = SecretPolicy::Keep)
        .unwrap();
    let plain = desk.add("an ordinary text");
    let secret = desk.add(TOKEN);
    desk.ok(&format!("copy {secret}"));
    desk.ok(&format!("delete {plain}"));
    desk.ok("clear");
    desk.ok("pause");
    desk.ok("resume");

    let journal = desk.ok("journal --json");
    assert!(!journal.out.contains(TOKEN));
    let kinds: Vec<String> = journal
        .json()
        .as_array()
        .unwrap()
        .iter()
        .map(|event| event["kind"].as_str().unwrap().to_owned())
        .collect();
    // The last action first.
    assert_eq!(
        kinds,
        [
            "incognitoOff",
            "incognitoOn",
            "clipboardCleared",
            "deleted",
            "pasted",
            "copied",
            "copied"
        ]
    );
    let lines = desk.ok("journal --limit 3");
    assert_eq!(lines.out.lines().count(), 3);
    assert!(!desk.ok("journal").out.contains(TOKEN));
    assert!(desk.ok("journal").out.contains("(secret)"));

    assert_eq!(desk.ok("journal --clear --json").json()["removed"], 7);
    assert_eq!(desk.ok("journal").out, "");
}

#[test]
fn snippets_are_kept_filled_in_and_copied() {
    let desk = Desk::new();
    let added = desk.words(
        &[
            "snippets",
            "add",
            "Greeting",
            "Hello, {name=friend}! You copied: {clipboard}",
            "--tags",
            "mail, polite",
        ],
        "",
    );
    assert_eq!(added.code, EXIT_OK, "{}", added.err);
    let id = added.id();
    let piped = desk.words(
        &["snippets", "add", "Signature", "--json"],
        "Best regards\n",
    );
    assert_eq!(piped.json()["body"], "Best regards");

    // Without a command the snippets are listed.
    let listed = desk.ok("snippets");
    assert!(listed.out.contains("Greeting"));
    assert!(listed.out.contains("Signature"));
    assert_eq!(
        desk.ok("snippets --json").json().as_array().unwrap().len(),
        2
    );
    let tagged = desk.ok("snippets list --tag MAIL --json").json();
    assert_eq!(tagged.as_array().unwrap().len(), 1);
    assert_eq!(tagged[0]["tags"], serde_json::json!(["mail", "polite"]));

    assert_eq!(
        desk.ok("snippets show greeting").out,
        "Hello, {name=friend}! You copied: {clipboard}\n"
    );
    assert_eq!(
        desk.ok(&format!("snippets show {id} --json")).json()["name"],
        "Greeting"
    );

    // The clipboard is what `{clipboard}` stands for.
    desk.clipboard.push(RawClip::text("a link"));
    assert_eq!(
        desk.ok("snippets render Greeting").out,
        "Hello, friend! You copied: a link\n"
    );
    let named = desk.words(
        &[
            "snippets",
            "render",
            "Greeting",
            "--set",
            "name=Ann Lee",
            "--json",
        ],
        "",
    );
    assert_eq!(named.json()["text"], "Hello, Ann Lee! You copied: a link");

    desk.ok("snippets copy Greeting --set name=Bob");
    assert_eq!(
        desk.clipboard.written(),
        Some(Written::Text(String::from(
            "Hello, Bob! You copied: a link"
        )))
    );
    // Every fill counts as a use.
    assert_eq!(desk.ok("snippets show Greeting --json").json()["uses"], 3);
    // An empty clipboard leaves `{clipboard}` empty.
    desk.clipboard.clear().unwrap();
    assert_eq!(
        desk.ok("snippets render Greeting").out,
        "Hello, friend! You copied: \n"
    );

    assert_eq!(
        desk.ok("snippets delete Signature").out.trim(),
        format!("deleted {}", piped.json()["id"])
    );
    let missing = desk.run("snippets show Signature");
    assert_eq!(missing.code, EXIT_FAILED);
    assert!(missing.err.contains("notFound"));
    assert!(desk.ok("snippets help").out.contains("{clipboard}"));
}

#[test]
fn snippets_travel_between_folders_in_a_file() {
    let desk = Desk::new();
    desk.words(&["snippets", "add", "One", "the first"], "");
    desk.words(&["snippets", "add", "Two", "the {date}"], "");
    let file = desk.file("snippets.json");
    assert_eq!(
        desk.words(&["snippets", "export", &file], "").out,
        "exported 2 snippets\n"
    );

    let other = Desk::new();
    other.words(&["snippets", "add", "One", "the first"], "");
    let imported = other.words(&["snippets", "import", &file, "--json"], "");
    assert_eq!(imported.code, EXIT_OK, "{}", imported.err);
    assert_eq!(imported.json()["added"], 1);
    assert_eq!(imported.json()["skipped"], 1);
    assert_eq!(
        other.ok("snippets --json").json().as_array().unwrap().len(),
        2
    );
}

#[test]
fn reindex_offers_the_history_to_the_search_of_the_system_only_by_consent() {
    let desk = Desk::new();
    desk.add("a text to be found");
    let search = desk.folder.path().join("search");

    assert_eq!(desk.ok("reindex --json").json()["enabled"], false);
    assert!(!search.exists());

    desk.engine
        .update_settings(|settings| settings.os_search = true)
        .unwrap();
    let synced = desk.ok("reindex --json").json();
    assert_eq!(synced["enabled"], true);
    assert_eq!(synced["removed"], 0);
    assert_eq!(fs::read_dir(&search).unwrap().count(), 1);
    // Nothing changed since: nothing to add.
    assert_eq!(desk.ok("reindex").out, "added 0, removed 0\n");
}

#[test]
fn bench_builds_a_history_of_its_own_and_reports_every_measure() {
    let desk = Desk::new();
    let kept = desk.add("the history of the user");

    // What is tested is that every measure is made and reported. Whether the
    // machine of the test is fast enough for the budgets is not: a shared
    // runner is too noisy for that, so the run only reports.
    let report = desk.run("bench --count 1000 --json --report-only");
    assert_eq!(report.code, EXIT_OK, "{}", report.err);
    let json = report.json();
    assert_eq!(json["entries"], 1000);
    assert!(json["ok"].is_boolean(), "{json}");
    let names: Vec<&str> = json["measures"]
        .as_array()
        .unwrap()
        .iter()
        .map(|measure| measure["name"].as_str().unwrap())
        .collect();
    for name in [
        "capture",
        "list",
        "searchCommon",
        "searchFuzzy",
        "searchRegex",
        "database",
    ] {
        assert!(names.contains(&name), "{name}");
    }

    // The history the window uses is as it was.
    assert_eq!(desk.texts("list --json"), ["the history of the user"]);
    assert_eq!(
        desk.ok(&format!("get {kept}")).out,
        "the history of the user\n"
    );

    // The same table for people, and the run that only reports.
    let table = desk.ok("bench --count 1000 --report-only").out;
    assert!(table.starts_with("1000 entries built in "), "{table}");
    assert!(table.contains("searchRegex"), "{table}");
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
    let desk = Desk::new();
    for line in [
        "help",
        "version",
        "version --json",
        "paths",
        "paths --json",
        "tags --json",
        "snippets help",
        "",
    ] {
        let words: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
        let mut err = Vec::new();
        let mut console = Console {
            engine: &desk.engine,
            clipboard: &desk.clipboard,
            input: &mut io::empty(),
            out: &mut Closed,
        };
        let code = run_with(&words, &mut console, &mut err);
        assert_eq!(code, EXIT_FAILED, "{line}");
        assert!(String::from_utf8(err).unwrap().starts_with("error: io"));
    }
    // With both streams gone there is nothing left to do but return the code.
    let words = vec![String::from("version")];
    let mut console = Console {
        engine: &desk.engine,
        clipboard: &desk.clipboard,
        input: &mut io::empty(),
        out: &mut Closed,
    };
    assert_eq!(run_with(&words, &mut console, &mut Closed), EXIT_FAILED);
}

#[test]
fn the_arguments_of_a_launch_start_with_the_program_name() {
    let desk = Desk::new();
    let arguments = vec![String::from("clipit-cli"), String::from("version")];
    assert_eq!(run(&arguments, &desk.engine), EXIT_OK);
    // A launch without any arguments at all, as some hosts start programs.
    assert_eq!(run(&[], &desk.engine), EXIT_OK);
}
