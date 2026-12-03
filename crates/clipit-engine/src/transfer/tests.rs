use std::io::Cursor;

use clipit_core::SecretKind;
use image::{DynamicImage, Rgba, RgbaImage};

use super::*;
use crate::paths::Paths;
use crate::settings::SecretPolicy;

const TOKEN: &str = "ghp_0123456789abcdefghijklmnopqrstuvwxyzAB";

struct Fixture {
    history: History,
    settings: Settings,
    /// The last field, so it is dropped last: Windows cannot remove a folder
    /// with an open database in it, and the folder would be left behind.
    folder: tempfile::TempDir,
}

fn fixture() -> Fixture {
    let folder = tempfile::tempdir().unwrap();
    let history = History::open(&Paths::at(folder.path().join("data"))).unwrap();
    Fixture {
        folder,
        history,
        settings: Settings {
            secret_policy: SecretPolicy::Keep,
            ..Settings::default()
        },
    }
}

impl Fixture {
    fn copy(&self, raw: RawClip) -> Entry {
        self.history.ingest(raw, &self.settings).unwrap().unwrap()
    }

    fn file(&self, name: &str) -> std::path::PathBuf {
        self.folder.path().join(name)
    }

    fn all(&self) -> Vec<Entry> {
        self.history
            .list(&Query {
                limit: 100,
                full: true,
                ..Query::default()
            })
            .unwrap()
            .entries
    }
}

fn png() -> Vec<u8> {
    let image = DynamicImage::ImageRgba8(RgbaImage::from_pixel(5, 4, Rgba([1, 2, 3, 255])));
    let mut bytes = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
        .unwrap();
    bytes
}

/// A history with one entry of every kind and a secret.
fn filled() -> Fixture {
    let fixture = fixture();
    let note = fixture.copy(RawClip {
        source_app: String::from("notepad.exe"),
        ..RawClip::text("a \"quoted\", note\nin two lines")
    });
    fixture
        .history
        .set_tags(note.id, &[String::from("work"), String::from("idea")])
        .unwrap();
    fixture.history.pin(note.id, true).unwrap();
    fixture.copy(RawClip::rich("bold", "<b>bold</b>", r"{\rtf1 \b bold}"));
    fixture.copy(RawClip::image(ImageFormat::Png, png()));
    fixture.copy(RawClip::files(vec![
        String::from(r"C:\a.txt"),
        String::from(r"C:\b.txt"),
    ]));
    fixture.copy(RawClip::text(TOKEN));
    fixture
}

#[test]
fn a_format_is_known_by_its_name_and_by_the_name_of_a_file() {
    assert_eq!(Format::parse("JSON"), Some(Format::Json));
    assert_eq!(Format::parse("text"), Some(Format::Txt));
    assert_eq!(Format::parse("xml"), None);
    assert_eq!(Format::of_path(Path::new("out.CSV")), Some(Format::Csv));
    assert_eq!(Format::of_path(Path::new("out")), None);
}

#[test]
fn json_carries_everything_but_secrets_to_another_history() {
    let source = filled();
    let file = source.file("history.json");
    assert_eq!(
        export(&source.history, &source.settings, Format::Json, &file).unwrap(),
        4
    );
    let written = fs::read_to_string(&file).unwrap();
    assert!(!written.contains(TOKEN));

    let target = fixture();
    assert_eq!(
        import(&target.history, &target.settings, Format::Json, &file).unwrap(),
        Imported {
            added: 4,
            skipped: 0
        }
    );
    let before = source.all();
    let after = target.all();
    // The source has the secret on top of what both have.
    assert_eq!(before.len(), 5);
    assert_eq!(after.len(), 4);
    for (old, new) in before.iter().filter(|entry| !entry.masked).zip(&after) {
        assert_eq!(new.kind, old.kind);
        assert_eq!(new.text, old.text);
        assert_eq!(new.hash, old.hash);
        assert_eq!(new.pinned, old.pinned);
        assert_eq!(new.tags, old.tags);
        assert_eq!(new.rich, old.rich);
        assert_eq!(new.source_app, old.source_app);
        assert_eq!(new.created_at, old.created_at);
        assert_eq!(new.used_at, old.used_at);
    }
    let rich = after.iter().find(|entry| entry.rich).unwrap();
    assert_eq!(
        target.history.store().forms(rich.id).unwrap().unwrap(),
        (
            String::from("<b>bold</b>"),
            String::from(r"{\rtf1 \b bold}")
        )
    );
    let picture = after
        .iter()
        .find(|entry| entry.kind == ContentKind::Image)
        .unwrap();
    assert_eq!(target.history.picture(picture.id).unwrap(), png());

    // The same file again changes nothing.
    assert_eq!(
        import(&target.history, &target.settings, Format::Json, &file).unwrap(),
        Imported {
            added: 0,
            skipped: 4
        }
    );
    assert_eq!(target.all().len(), 4);

    // Both sides have a line about it in the journal.
    let exported = &source.history.journal(1, None).unwrap()[0];
    assert_eq!((exported.kind, exported.count), (AuditKind::Exported, 4));
    let imported = &target.history.journal(1, None).unwrap()[0];
    assert_eq!((imported.kind, imported.count), (AuditKind::Imported, 0));
}

#[test]
fn a_table_carries_the_texts_with_their_times_and_tags() {
    let source = filled();
    let file = source.file("history.csv");
    assert_eq!(
        export(&source.history, &source.settings, Format::Csv, &file).unwrap(),
        3
    );
    let written = fs::read_to_string(&file).unwrap();
    assert!(written.starts_with("\u{feff}created,used,kind,pinned,uses,source,tags,text\r\n"));
    assert!(written.contains("\"a \"\"quoted\"\", note\nin two lines\""));
    assert!(!written.contains(TOKEN));

    let target = fixture();
    assert_eq!(
        import(&target.history, &target.settings, Format::Csv, &file).unwrap(),
        Imported {
            added: 3,
            skipped: 0
        }
    );
    let after = target.all();
    let note = &after[0];
    assert!(note.pinned);
    assert_eq!(note.text, "a \"quoted\", note\nin two lines");
    assert_eq!(note.tags, ["idea", "work"]);
    assert_eq!(note.source_app, "notepad.exe");
    // The table keeps the times to the second.
    let old = source.all().into_iter().find(|entry| entry.pinned).unwrap();
    assert_eq!(note.created_at, old.created_at / 1000 * 1000);
    assert!(after.iter().any(|entry| entry.kind == ContentKind::Files));
}

#[test]
fn a_table_of_another_program_needs_only_a_text_column() {
    let fixture = fixture();
    let file = fixture.file("other.csv");
    fs::write(&file, "Note,Text\r\nx,first\r\ny,\r\nz,second\r\n").unwrap();
    assert_eq!(
        import(&fixture.history, &fixture.settings, Format::Csv, &file).unwrap(),
        Imported {
            added: 2,
            skipped: 1
        }
    );
    // The first row of the file is the newest entry.
    let texts: Vec<String> = fixture.all().into_iter().map(|entry| entry.text).collect();
    assert_eq!(texts, ["first", "second"]);

    fs::write(&file, "a,b\r\n1,2\r\n").unwrap();
    assert_eq!(
        import(&fixture.history, &fixture.settings, Format::Csv, &file)
            .unwrap_err()
            .code,
        "badFile"
    );
}

#[test]
fn plain_text_carries_the_texts_one_after_another() {
    let source = filled();
    let file = source.file("history.txt");
    assert_eq!(
        export(&source.history, &source.settings, Format::Txt, &file).unwrap(),
        3
    );
    let written = fs::read_to_string(&file).unwrap();
    assert_eq!(written.matches(TXT_SEPARATOR).count(), 2);
    assert!(!written.contains(TOKEN));

    let target = fixture();
    assert_eq!(
        import(&target.history, &target.settings, Format::Txt, &file)
            .unwrap()
            .added,
        3
    );
    let old: Vec<String> = source
        .all()
        .into_iter()
        .filter(|entry| !entry.masked && entry.kind != ContentKind::Image)
        .map(|entry| entry.text)
        .collect();
    let new: Vec<String> = target.all().into_iter().map(|entry| entry.text).collect();
    assert_eq!(new, old);
}

#[test]
fn a_secret_in_a_file_is_not_taken_in() {
    let fixture = fixture();
    let file = fixture.file("with-secret.txt");
    fs::write(&file, format!("a note\r\n{TXT_SEPARATOR}\r\n{TOKEN}\r\n")).unwrap();
    assert_eq!(
        import(&fixture.history, &fixture.settings, Format::Txt, &file).unwrap(),
        Imported {
            added: 1,
            skipped: 1
        }
    );
    let all = fixture.all();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].text, "a note");
    assert_eq!(all[0].secret, SecretKind::None);
}

#[test]
fn a_file_that_is_not_an_export_is_refused_and_one_bad_entry_is_skipped() {
    let fixture = fixture();
    let file = fixture.file("bad.json");
    fs::write(&file, "{").unwrap();
    let import_json = || import(&fixture.history, &fixture.settings, Format::Json, &file);
    assert_eq!(import_json().unwrap_err().code, "badFile");
    fs::write(&file, r#"{"version":9,"entries":[]}"#).unwrap();
    assert_eq!(import_json().unwrap_err().code, "newerFile");
    fs::write(&file, [0xff, 0xfe, 0x00]).unwrap();
    assert_eq!(import_json().unwrap_err().code, "badFile");

    fs::write(
        &file,
        r#"{"version":2,"entries":[
            {"kind":"image","image":"bm90IGEgcGljdHVyZQ=="},
            {"kind":"image"},
            {"kind":"text","text":"good"}
        ]}"#,
    )
    .unwrap();
    assert_eq!(
        import_json().unwrap(),
        Imported {
            added: 1,
            skipped: 2
        }
    );

    assert_eq!(
        import(
            &fixture.history,
            &fixture.settings,
            Format::Json,
            &fixture.file("absent.json")
        )
        .unwrap_err()
        .code,
        "fileFailed"
    );
}

#[test]
fn a_file_of_the_first_version_is_still_read() {
    let fixture = fixture();
    let file = fixture.file("v1.json");
    fs::write(
        &file,
        r#"{"version":1,"entries":[{"id":3,"kind":"text","text":"old note","preview":"old note",
            "hash":"x","sourceApp":"app.exe","language":"","pinned":true,"secret":"none",
            "masked":false,"uses":2,"sizeBytes":8,"createdAt":1700000000000,
            "usedAt":1700000001000,"imagePath":null}]}"#,
    )
    .unwrap();
    assert_eq!(
        import(&fixture.history, &fixture.settings, Format::Json, &file)
            .unwrap()
            .added,
        1
    );
    let entry = &fixture.all()[0];
    assert_eq!(entry.text, "old note");
    assert!(entry.pinned);
    assert_eq!(entry.uses, 2);
    assert_eq!(entry.created_at, 1_700_000_000_000);
    assert_eq!(entry.source_app, "app.exe");
}

#[test]
fn a_file_that_cannot_be_written_is_an_error_and_leaves_nothing() {
    let source = filled();
    let nowhere = source.file("no-such-folder").join("history.json");
    assert_eq!(
        export(&source.history, &source.settings, Format::Json, &nowhere)
            .unwrap_err()
            .code,
        "fileFailed"
    );
    assert!(!nowhere.exists());
}
