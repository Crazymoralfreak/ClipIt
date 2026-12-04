use std::fs;
use std::io::Cursor;

use clipit_capture::{ImageFormat, MockClipboard, Written};
use clipit_core::{SearchMode, SecretKind, Transform};
use image::{DynamicImage, Rgba, RgbaImage};

use super::*;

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
    let history = History::open(&Paths::at(folder.path())).unwrap();
    Fixture {
        folder,
        history,
        settings: Settings::default(),
    }
}

impl Fixture {
    fn copy(&self, text: &str) -> Entry {
        self.history
            .ingest(RawClip::text(text), &self.settings)
            .unwrap()
            .unwrap()
    }

    /// What becomes of a text that is copied.
    fn take(&self, text: &str) -> Taken {
        self.history
            .take(RawClip::text(text), &self.settings)
            .unwrap()
    }

    fn all(&self) -> Vec<Entry> {
        self.history
            .list(&Query {
                limit: 100,
                ..Query::default()
            })
            .unwrap()
            .entries
    }

    /// Whether the text is anywhere in the files of the data folder.
    fn on_disk(&self, needle: &str) -> bool {
        fn holds(folder: &std::path::Path, needle: &[u8]) -> bool {
            fs::read_dir(folder).unwrap().flatten().any(|file| {
                let path = file.path();
                if path.is_dir() {
                    holds(&path, needle)
                } else {
                    fs::read(&path)
                        .unwrap()
                        .windows(needle.len())
                        .any(|window| window == needle)
                }
            })
        }
        holds(self.folder.path(), needle.as_bytes())
    }

    fn journal(&self) -> Vec<AuditEvent> {
        self.history.journal(50, None).unwrap()
    }
}

fn png(width: u32, height: u32, colour: [u8; 4]) -> Vec<u8> {
    let image = DynamicImage::ImageRgba8(RgbaImage::from_pixel(width, height, Rgba(colour)));
    let mut bytes = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
        .unwrap();
    bytes
}

/// A picture no packing makes smaller: every pixel is its own.
fn noise(width: u32, height: u32) -> Vec<u8> {
    let mut state = 0x2545_f491_u32;
    let image = RgbaImage::from_fn(width, height, |_, _| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let [red, green, blue, _] = state.to_be_bytes();
        Rgba([red, green, blue, 255])
    });
    let mut bytes = Vec::new();
    DynamicImage::ImageRgba8(image)
        .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
        .unwrap();
    bytes
}

#[test]
fn a_copy_is_kept_classified_and_found_again() {
    let fixture = fixture();
    let entry = fixture.copy("https://example.com/docs?page=2");
    assert_eq!(entry.kind, ContentKind::Link);
    assert_eq!(entry.preview, "https://example.com/docs?page=2");
    let same = fixture.copy("https://example.com/docs?page=2");
    assert_eq!(same.id, entry.id);
    assert_eq!(same.uses, 1);
    assert_eq!(fixture.history.count().unwrap(), 1);

    let found = fixture
        .history
        .search(
            &Query {
                text: String::from("exam"),
                limit: 10,
                ..Query::default()
            },
            Asker::Main,
        )
        .unwrap();
    assert_eq!(found.entries.len(), 1);
    assert_eq!(found.entries[0].id, entry.id);
}

#[test]
fn what_is_not_to_be_kept_is_not_kept() {
    let mut fixture = fixture();
    let ingest =
        |fixture: &Fixture, raw: RawClip| fixture.history.ingest(raw, &fixture.settings).unwrap();
    assert_eq!(ingest(&fixture, RawClip::text("  \n ")), None);
    assert_eq!(
        ingest(
            &fixture,
            RawClip {
                excluded: true,
                ..RawClip::text("asked to be ignored")
            }
        ),
        None
    );
    assert_eq!(ingest(&fixture, RawClip::files(Vec::new())), None);

    fixture.settings.blocked_processes = vec![String::from("KeePass.exe")];
    assert_eq!(
        ingest(
            &fixture,
            RawClip {
                source_app: String::from("keepass.EXE"),
                ..RawClip::text("from a password manager")
            }
        ),
        None
    );

    fixture.settings.max_text_kb = 1;
    assert_eq!(ingest(&fixture, RawClip::text("x".repeat(1025))), None);
    assert!(ingest(&fixture, RawClip::text("x".repeat(1024))).is_some());

    fixture.settings.incognito = true;
    assert_eq!(ingest(&fixture, RawClip::text("while paused")), None);
    assert_eq!(fixture.history.count().unwrap(), 1);
}

#[test]
fn a_secret_kept_in_memory_never_reaches_the_disk_and_expires() {
    let mut fixture = fixture();
    fixture.settings.secret_policy = SecretPolicy::Memory;
    fixture.settings.secret_ttl_secs = 30;
    fixture.copy("a note");
    let secret = fixture.copy(TOKEN);
    assert!(secret.id < 0);
    assert_eq!(secret.secret, SecretKind::Token);
    assert_eq!(secret.text, "");
    assert_eq!(secret.preview, MASK);
    assert!(!fixture.on_disk(TOKEN));
    assert!(fixture.on_disk("a note"));

    // The list shows it masked; ClipIt itself can still paste it.
    let listed = fixture.all();
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0].id, secret.id);
    assert_eq!(listed[0].text, "");
    assert_eq!(
        fixture
            .history
            .view(secret.id, false)
            .unwrap()
            .unwrap()
            .text,
        ""
    );
    assert_eq!(
        fixture.history.view(secret.id, true).unwrap().unwrap().text,
        TOKEN
    );
    assert_eq!(
        fixture
            .history
            .payload(secret.id, PasteAs::Original)
            .unwrap(),
        Payload::Secret(String::from(TOKEN))
    );

    // The same secret again is the same entry.
    assert_eq!(fixture.copy(TOKEN).id, secret.id);
    assert_eq!(fixture.all().len(), 2);

    // The journal knows a secret was copied, not what it was.
    let line = &fixture.journal()[0];
    assert_eq!(line.kind, AuditKind::Copied);
    assert!(line.secret);
    assert_eq!(line.preview, "");
    assert!(!fixture.on_disk(TOKEN));

    fixture.history.expire_memory(now_ms() + 31_000);
    assert_eq!(fixture.history.get(secret.id).unwrap(), None);
    assert_eq!(fixture.all().len(), 1);
}

#[test]
fn the_three_ways_with_secrets() {
    let mut fixture = fixture();
    fixture.settings.secret_policy = SecretPolicy::Never;
    assert_eq!(
        fixture
            .history
            .ingest(RawClip::text(TOKEN), &fixture.settings)
            .unwrap(),
        None
    );
    assert_eq!(fixture.all(), []);

    fixture.settings.secret_policy = SecretPolicy::Keep;
    let kept = fixture.copy(TOKEN);
    assert!(kept.id > 0);
    assert!(kept.masked);
    assert_eq!(kept.preview, MASK);
    assert_eq!(kept.text, "");
    assert_eq!(fixture.all()[0].preview, MASK);
    // A secret under a mask is not found by what is in it.
    let found = fixture
        .history
        .search(
            &Query {
                text: String::from("ghp"),
                limit: 10,
                ..Query::default()
            },
            Asker::Other,
        )
        .unwrap();
    assert_eq!(found.entries, []);
    assert_eq!(
        fixture.history.highlighted(kept.id).unwrap_err().code,
        "notFound"
    );

    // Stricter settings take it off the disk at once.
    fixture.settings.secret_policy = SecretPolicy::Memory;
    assert_eq!(
        fixture.history.unwanted_count(&fixture.settings).unwrap(),
        1
    );
    assert_eq!(fixture.history.enforce(&fixture.settings).unwrap(), 1);
    assert_eq!(fixture.all(), []);
    assert!(!fixture.on_disk(TOKEN));
}

#[test]
fn a_guessed_password_is_masked_or_not_kept_as_the_user_chose() {
    let mut fixture = fixture();
    let password = "Tr0ub4dor&3xY";
    let kept = fixture.copy(password);
    assert_eq!(kept.secret, SecretKind::Password);
    assert!(kept.id > 0 && kept.masked);
    assert_eq!(kept.preview, MASK);

    fixture.settings.store_weak_secrets = false;
    assert_eq!(
        fixture.history.unwanted_count(&fixture.settings).unwrap(),
        1
    );
    assert_eq!(fixture.history.enforce(&fixture.settings).unwrap(), 1);
    assert_eq!(
        fixture
            .history
            .ingest(RawClip::text(password), &fixture.settings)
            .unwrap(),
        None
    );
    assert_eq!(fixture.all(), []);
    assert!(!fixture.on_disk(password));
}

#[test]
fn a_passport_is_a_secret_only_when_the_user_asked() {
    let mut fixture = fixture();
    let plain = fixture.copy("4510 123456");
    assert_eq!(plain.secret, SecretKind::None);
    fixture.history.delete(plain.id, &fixture.settings).unwrap();

    fixture.settings.detect_passport = true;
    fixture.settings.secret_policy = SecretPolicy::Keep;
    let secret = fixture.copy("4510 123456");
    assert_eq!(secret.secret, SecretKind::Passport);
    assert!(secret.masked);
}

#[test]
fn formatted_text_is_pasted_in_every_form() {
    let fixture = fixture();
    let html = "<p>Hello <b>bold</b> <a href=\"https://example.com\">link</a></p>";
    let rtf = r"{\rtf1\ansi Hello \b bold\b0  link}";
    let entry = fixture
        .history
        .ingest(
            RawClip::rich("Hello bold link", html, rtf),
            &fixture.settings,
        )
        .unwrap()
        .unwrap();
    assert!(entry.rich);
    let payload = |form| fixture.history.payload(entry.id, form).unwrap();
    assert_eq!(
        payload(PasteAs::Original),
        Payload::Rich {
            text: String::from("Hello bold link"),
            html: String::from(html),
            rtf: String::from(rtf),
        }
    );
    assert_eq!(
        payload(PasteAs::Plain),
        Payload::Text(String::from("Hello bold link"))
    );
    assert_eq!(
        payload(PasteAs::Markdown),
        Payload::Text(String::from("Hello **bold** [link](https://example.com)"))
    );
    assert_eq!(payload(PasteAs::Html), Payload::Text(String::from(html)));

    // A plain text has no formatting to give: Markdown is the text itself
    // and HTML is the text written as HTML.
    let plain = fixture.copy("a < b");
    assert!(!plain.rich);
    assert_eq!(
        fixture
            .history
            .payload(plain.id, PasteAs::Original)
            .unwrap(),
        Payload::Text(String::from("a < b"))
    );
    assert_eq!(
        fixture
            .history
            .payload(plain.id, PasteAs::Markdown)
            .unwrap(),
        Payload::Text(String::from("a < b"))
    );
    assert_eq!(
        fixture.history.payload(plain.id, PasteAs::Html).unwrap(),
        Payload::Text(String::from("a &lt; b"))
    );
}

#[test]
fn formatting_without_text_gives_its_own_text() {
    let fixture = fixture();
    let from_html = fixture
        .history
        .ingest(
            RawClip::rich("", "<p>Only <i>HTML</i></p>", ""),
            &fixture.settings,
        )
        .unwrap()
        .unwrap();
    assert_eq!(from_html.preview, "Only HTML");
    assert_eq!(from_html.kind, ContentKind::Html);
    let from_rtf = fixture
        .history
        .ingest(
            RawClip::rich("", "", r"{\rtf1\ansi Only RTF}"),
            &fixture.settings,
        )
        .unwrap()
        .unwrap();
    assert_eq!(from_rtf.preview, "Only RTF");
    assert_eq!(from_rtf.kind, ContentKind::Rtf);
}

#[test]
fn formatting_many_times_larger_than_the_text_is_dropped() {
    let fixture = fixture();
    let heavy = format!("<span style=\"{}\">word</span>", "x".repeat(8000));
    let entry = fixture
        .history
        .ingest(RawClip::rich("word", heavy, ""), &fixture.settings)
        .unwrap()
        .unwrap();
    assert!(!entry.rich);
    assert_eq!(
        fixture
            .history
            .payload(entry.id, PasteAs::Original)
            .unwrap(),
        Payload::Text(String::from("word"))
    );
}

#[test]
fn a_picture_is_kept_shown_small_and_given_back() {
    let fixture = fixture();
    let bytes = png(300, 200, [10, 200, 30, 255]);
    let entry = fixture
        .history
        .ingest(
            RawClip::image(ImageFormat::Png, bytes.clone()),
            &fixture.settings,
        )
        .unwrap()
        .unwrap();
    assert_eq!(entry.kind, ContentKind::Image);
    assert_eq!(entry.preview, "300×200");
    assert_eq!(fixture.history.picture(entry.id).unwrap(), bytes);

    let small = pictures::decode_png(&fixture.history.thumbnail(entry.id, 90).unwrap()).unwrap();
    assert_eq!((small.width(), small.height()), (96, 64));
    // The second request is served by the copy kept beside the picture.
    let again = fixture.history.thumbnail(entry.id, 96).unwrap();
    assert_eq!(pictures::decode_png(&again).unwrap().width(), 96);

    let Payload::Image { png: given, dib } = fixture
        .history
        .payload(entry.id, PasteAs::Original)
        .unwrap()
    else {
        panic!("a picture is given back as a picture");
    };
    assert_eq!(given, bytes);
    let decoded = pictures::decode_dib(&dib).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (300, 200));

    // A picture has no text to transform or to draw as a code.
    assert_eq!(
        fixture
            .history
            .transformed(entry.id, &[Step::Transform(Transform::Upper)])
            .unwrap_err()
            .code,
        "notText"
    );
    assert_eq!(
        fixture.history.qr_picture(entry.id, 4).unwrap_err().code,
        "notText"
    );
    // A text has no picture.
    let note = fixture.copy("a note");
    assert_eq!(
        fixture.history.picture(note.id).unwrap_err().code,
        "notFound"
    );
}

#[test]
fn a_picture_over_the_limit_or_broken_is_not_kept() {
    let mut fixture = fixture();
    let broken = fixture.history.ingest(
        RawClip::image(ImageFormat::Png, b"not a picture".to_vec()),
        &fixture.settings,
    );
    assert_eq!(broken.unwrap_err().code, "badImage");

    fixture.settings.max_image_mb = 1;
    // Noise does not compress: the file is larger than the mebibyte allowed.
    let mut noisy = RgbaImage::new(700, 700);
    let mut random = fastrand::Rng::with_seed(7);
    for pixel in noisy.pixels_mut() {
        *pixel = Rgba([random.u8(..), random.u8(..), random.u8(..), 255]);
    }
    let mut bytes = Vec::new();
    DynamicImage::ImageRgba8(noisy)
        .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
        .unwrap();
    assert!(bytes.len() > 1024 * 1024);
    assert_eq!(
        fixture
            .history
            .ingest(RawClip::image(ImageFormat::Png, bytes), &fixture.settings)
            .unwrap(),
        None
    );
}

#[test]
fn a_code_drawn_from_an_entry_is_read_back_from_a_picture() {
    let fixture = fixture();
    let link = fixture.copy("https://example.com/a?b=c");
    let code = fixture.history.qr_picture(link.id, 6).unwrap();
    let picture = fixture
        .history
        .ingest(RawClip::image(ImageFormat::Png, code), &fixture.settings)
        .unwrap()
        .unwrap();
    assert_eq!(
        fixture.history.qr_texts(picture.id).unwrap(),
        ["https://example.com/a?b=c"]
    );
    // A picture without a code has none to read.
    let blank = fixture
        .history
        .ingest(
            RawClip::image(ImageFormat::Png, png(64, 64, [255, 255, 255, 255])),
            &fixture.settings,
        )
        .unwrap()
        .unwrap();
    assert_eq!(fixture.history.qr_texts(blank.id).unwrap(), [] as [&str; 0]);
}

#[test]
fn files_are_given_back_as_files_or_as_their_paths() {
    let fixture = fixture();
    let files = vec![String::from(r"C:\a.txt"), String::from(r"C:\b c.txt")];
    let entry = fixture
        .history
        .ingest(RawClip::files(files.clone()), &fixture.settings)
        .unwrap()
        .unwrap();
    assert_eq!(entry.kind, ContentKind::Files);
    assert_eq!(
        fixture
            .history
            .payload(entry.id, PasteAs::Original)
            .unwrap(),
        Payload::Files(files)
    );
    assert_eq!(
        fixture.history.payload(entry.id, PasteAs::Plain).unwrap(),
        Payload::Text(String::from("C:\\a.txt\nC:\\b c.txt"))
    );
}

#[test]
fn a_payload_is_written_in_its_own_way() {
    let clipboard = MockClipboard::new();
    let pairs = [
        (
            Payload::Text(String::from("t")),
            Written::Text(String::from("t")),
        ),
        (
            Payload::Rich {
                text: String::from("t"),
                html: String::from("<b>t</b>"),
                rtf: String::new(),
            },
            Written::Rich {
                text: String::from("t"),
                html: String::from("<b>t</b>"),
                rtf: String::new(),
            },
        ),
        (
            Payload::Secret(String::from("s")),
            Written::Secret(String::from("s")),
        ),
        (
            Payload::Files(vec![String::from("f")]),
            Written::Files(vec![String::from("f")]),
        ),
        (
            Payload::Image {
                png: vec![1],
                dib: vec![2],
            },
            Written::Image {
                png: vec![1],
                dib: vec![2],
            },
        ),
    ];
    for (payload, written) in pairs {
        payload.write(&clipboard).unwrap();
        assert_eq!(clipboard.written(), Some(written));
    }
}

#[test]
fn the_text_of_an_entry_goes_through_an_action() {
    let fixture = fixture();
    let entry = fixture.copy("  hello world ");
    let script = fixture
        .history
        .store()
        .save_script(None, "Exclaim", "return text .. '!'", 1)
        .unwrap();
    assert_eq!(
        fixture
            .history
            .transformed(
                entry.id,
                &[
                    Step::Transform(Transform::Trim),
                    Step::Transform(Transform::Title),
                    Step::Script { script: script.id },
                ],
            )
            .unwrap(),
        "Hello World!"
    );
    assert_eq!(
        fixture.history.transformed(999, &[]).unwrap_err().code,
        "notFound"
    );
}

#[test]
fn code_is_coloured_for_the_preview() {
    let fixture = fixture();
    let entry = fixture.copy("fn main() {\n    println!(\"hi\");\n}");
    assert_eq!(entry.kind, ContentKind::Code);
    let lines = fixture.history.highlighted(entry.id).unwrap();
    assert_eq!(lines.len(), 3);
    let whole: String = lines[0].iter().map(|span| span.text.as_str()).collect();
    assert_eq!(whole, "fn main() {");
    assert!(lines.iter().flatten().any(|span| !span.class.is_empty()));
}

#[test]
fn batch_copy_gathers_texts_into_one_entry() {
    let mut fixture = fixture();
    assert_eq!(fixture.history.batch_count(), None);
    assert_eq!(
        fixture.history.batch_finish(&fixture.settings).unwrap(),
        None
    );

    fixture.history.batch_start();
    assert_eq!(fixture.history.batch_count(), Some(0));
    fixture.copy("one");
    fixture.copy("two");
    fixture
        .history
        .ingest(
            RawClip::image(ImageFormat::Png, png(8, 8, [0, 0, 0, 255])),
            &fixture.settings,
        )
        .unwrap();
    fixture.copy("three");
    assert_eq!(fixture.history.batch_count(), Some(3));

    fixture.settings.batch_separator = String::from(", ");
    let joined = fixture
        .history
        .batch_finish(&fixture.settings)
        .unwrap()
        .unwrap();
    assert_eq!(joined.preview, "one, two, three");
    assert_eq!(fixture.history.batch_count(), None);
    assert_eq!(fixture.all()[0].id, joined.id);

    // Starting and ending without a copy keeps nothing.
    fixture.history.batch_start();
    assert_eq!(
        fixture.history.batch_finish(&fixture.settings).unwrap(),
        None
    );
}

#[test]
fn tags_and_pins_organise_the_list() {
    let fixture = fixture();
    let first = fixture.copy("first");
    let second = fixture.copy("second");
    let tagged = fixture
        .history
        .set_tags(first.id, &[String::from("work"), String::from("#Idea")])
        .unwrap()
        .unwrap();
    assert_eq!(tagged.tags, ["Idea", "work"]);
    let names: Vec<String> = fixture
        .history
        .tags()
        .unwrap()
        .into_iter()
        .map(|tag| tag.name)
        .collect();
    assert_eq!(names, ["Idea", "work"]);

    let by_tag = fixture
        .history
        .list(&Query {
            tag: Some(String::from("work")),
            limit: 10,
            ..Query::default()
        })
        .unwrap();
    assert_eq!(by_tag.entries.len(), 1);
    assert_eq!(by_tag.entries[0].id, first.id);

    assert!(fixture.history.pin(first.id, true).unwrap().unwrap().pinned);
    let ids: Vec<i64> = fixture.all().iter().map(|entry| entry.id).collect();
    assert_eq!(ids, [first.id, second.id]);

    // Clearing keeps what is pinned.
    assert_eq!(
        fixture.history.clear_unpinned(&fixture.settings).unwrap(),
        1
    );
    assert_eq!(fixture.all().len(), 1);
}

#[test]
fn secrets_in_memory_stand_after_the_pinned_entries_of_the_whole_list_only() {
    let mut fixture = fixture();
    fixture.settings.secret_policy = SecretPolicy::Memory;
    let pinned = fixture.copy("pinned note");
    fixture.history.pin(pinned.id, true).unwrap();
    let note = fixture.copy("plain note");
    let secret = fixture.copy(TOKEN);

    let ids: Vec<i64> = fixture.all().iter().map(|entry| entry.id).collect();
    assert_eq!(ids, [pinned.id, secret.id, note.id]);

    let filtered = |query: Query| -> Vec<i64> {
        fixture
            .history
            .list(&Query { limit: 10, ..query })
            .unwrap()
            .entries
            .iter()
            .map(|entry| entry.id)
            .collect()
    };
    assert_eq!(
        filtered(Query {
            pinned_only: true,
            ..Query::default()
        }),
        [pinned.id]
    );
    assert_eq!(
        filtered(Query {
            kinds: vec![ContentKind::Image],
            ..Query::default()
        }),
        [] as [i64; 0]
    );
    // A secret is not found by a search.
    let found = fixture
        .history
        .search(
            &Query {
                text: String::from("ghp"),
                mode: SearchMode::Fuzzy,
                limit: 10,
                ..Query::default()
            },
            Asker::Overlay,
        )
        .unwrap();
    assert_eq!(found.entries, []);

    // Clearing the history forgets it too.
    assert_eq!(
        fixture.history.clear_unpinned(&fixture.settings).unwrap(),
        2
    );
    assert_eq!(fixture.history.get(secret.id).unwrap(), None);
}

#[test]
fn the_journal_tells_what_was_done_without_secrets() {
    let mut fixture = fixture();
    let note = fixture
        .history
        .ingest(
            RawClip {
                source_app: String::from("notepad.exe"),
                ..RawClip::text("a note")
            },
            &fixture.settings,
        )
        .unwrap()
        .unwrap();
    fixture
        .history
        .used(note.id, "chrome.exe", &fixture.settings)
        .unwrap();
    fixture.history.delete(note.id, &fixture.settings).unwrap();
    fixture.history.clear_unpinned(&fixture.settings).unwrap();

    let journal = fixture.journal();
    let kinds: Vec<AuditKind> = journal.iter().map(|event| event.kind).collect();
    assert_eq!(
        kinds,
        [
            AuditKind::HistoryCleared,
            AuditKind::Deleted,
            AuditKind::Pasted,
            AuditKind::Copied
        ]
    );
    assert_eq!(journal[3].preview, "a note");
    assert_eq!(journal[3].app, "notepad.exe");
    assert_eq!(journal[2].app, "chrome.exe");
    assert_eq!(journal[3].content, Some(ContentKind::Text));

    // Deleting what is not there is not an action.
    assert!(!fixture.history.delete(note.id, &fixture.settings).unwrap());
    assert_eq!(fixture.journal().len(), 4);

    assert_eq!(fixture.history.clear_journal().unwrap(), 4);
    fixture.settings.journal = false;
    fixture.copy("unrecorded");
    assert_eq!(fixture.journal(), []);
}

#[test]
fn a_used_entry_moves_to_the_top() {
    let fixture = fixture();
    let first = fixture.copy("first");
    let second = fixture.copy("second");
    assert_eq!(fixture.all()[0].id, second.id);
    std::thread::sleep(std::time::Duration::from_millis(5));
    fixture
        .history
        .used(first.id, "", &fixture.settings)
        .unwrap();
    let top = &fixture.all()[0];
    assert_eq!(top.id, first.id);
    assert_eq!(top.uses, 1);
}

#[test]
fn the_latest_entry_is_the_one_used_last_pinned_or_not() {
    let fixture = fixture();
    assert_eq!(fixture.history.latest().unwrap(), None);
    let pinned = fixture.copy("pinned");
    fixture.history.pin(pinned.id, true).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(5));
    let note = fixture.copy("a note");
    // The pinned entry leads the list, and still is not the latest.
    assert_eq!(fixture.all()[0].id, pinned.id);
    let latest = fixture.history.latest().unwrap().unwrap();
    assert_eq!((latest.id, latest.text.as_str()), (note.id, "a note"));

    std::thread::sleep(std::time::Duration::from_millis(5));
    let used = fixture
        .history
        .used(pinned.id, "", &fixture.settings)
        .unwrap()
        .unwrap();
    assert_eq!((used.id, used.uses), (pinned.id, 1));
    assert_eq!(fixture.history.latest().unwrap().unwrap().id, pinned.id);

    // A secret kept in memory is the latest with its text.
    std::thread::sleep(std::time::Duration::from_millis(5));
    let secret = fixture.copy(TOKEN);
    assert!(secret.id < 0);
    let latest = fixture.history.latest().unwrap().unwrap();
    assert_eq!((latest.id, latest.text.as_str()), (secret.id, TOKEN));

    // The menu of the tray gets the same order, without the secret itself.
    let recent = fixture.history.recent(2).unwrap();
    let ids: Vec<i64> = recent.iter().map(|entry| entry.id).collect();
    assert_eq!(ids, [secret.id, pinned.id]);
    assert_eq!(
        (recent[0].text.as_str(), recent[0].preview.as_str()),
        ("", MASK)
    );
    assert_eq!(recent[1].preview, "pinned");
}

#[test]
fn the_limits_of_the_settings_trim_the_history() {
    let mut fixture = fixture();
    fixture.settings.history_max_entries = Some(3);
    for index in 0..6 {
        fixture.copy(&format!("entry {index}"));
    }
    let previews: Vec<String> = fixture
        .all()
        .into_iter()
        .map(|entry| entry.preview)
        .collect();
    assert_eq!(previews, ["entry 5", "entry 4", "entry 3"]);
}

#[test]
fn the_size_limit_counts_texts_and_pictures_together() {
    let mut fixture = fixture();
    fixture.settings.history_max_mb = Some(1);
    let picture = fixture
        .history
        .ingest(
            RawClip::image(ImageFormat::Png, noise(300, 300)),
            &fixture.settings,
        )
        .unwrap()
        .unwrap();
    let kilobytes = picture.size_bytes / 1024;
    assert!((250..400).contains(&kilobytes), "{kilobytes} KB");
    // Three texts of 300 KB: with the picture they are over one megabyte.
    let text = |index: usize| format!("{index} {}", "word ".repeat(60_000));
    let first = fixture.copy(&text(1));
    let second = fixture.copy(&text(2));
    assert_eq!(fixture.all().len(), 3);
    let third = fixture.copy(&text(3));
    // The oldest entry made room, and it was the picture.
    let ids: Vec<i64> = fixture.all().iter().map(|entry| entry.id).collect();
    assert_eq!(ids, [third.id, second.id, first.id]);
    let usage = fixture.history.usage(&fixture.settings).unwrap();
    assert_eq!(usage.entries, 3);
    assert!(usage.bytes <= 1024 * 1024 && !usage.full, "{usage:?}");
    // Without the limit nothing goes.
    fixture.settings.history_max_mb = None;
    fixture.copy(&text(4));
    assert_eq!(fixture.all().len(), 4);
}

#[test]
fn a_full_history_that_removes_nothing_keeps_no_new_copy() {
    let mut fixture = fixture();
    fixture.settings.history_max_entries = Some(2);
    fixture.settings.history_overflow = Overflow::Stop;
    let first = fixture.copy("first");
    assert!(!fixture.history.usage(&fixture.settings).unwrap().full);
    fixture.copy("second");
    assert!(fixture.history.usage(&fixture.settings).unwrap().full);

    assert_eq!(fixture.take("third"), Taken::NoRoom);
    assert_eq!(fixture.all().len(), 2);
    assert!(fixture.history.usage(&fixture.settings).unwrap().full);
    // What the user asks to keep is refused aloud.
    let refused = fixture
        .history
        .add_text("made by hand", &fixture.settings)
        .unwrap_err();
    assert_eq!(refused.code, "historyFull");
    // What is kept already needs no room: it moves up. The order of the
    // list is by the millisecond, so the copy is made in a later one.
    std::thread::sleep(std::time::Duration::from_millis(5));
    assert!(matches!(fixture.take("first"), Taken::Kept(entry) if entry.id == first.id));
    assert_eq!(fixture.all()[0].id, first.id);
    // The limits that are over are left alone as well: nothing is removed.
    fixture.settings.history_max_entries = Some(1);
    assert_eq!(
        fixture.history.purge(&fixture.settings, now_ms()).unwrap(),
        0
    );
    assert_eq!(fixture.all().len(), 2);

    // The user makes room, and the next copy is kept.
    fixture.settings.history_max_entries = Some(2);
    assert_eq!(fixture.take("third"), Taken::NoRoom);
    assert!(fixture.history.delete(first.id, &fixture.settings).unwrap());
    assert!(!fixture.history.usage(&fixture.settings).unwrap().full);
    assert!(matches!(fixture.take("third"), Taken::Kept(_)));
    assert_eq!(fixture.all().len(), 2);
}

#[test]
fn pinned_entries_that_fill_the_history_leave_no_room() {
    let mut fixture = fixture();
    fixture.settings.history_max_entries = Some(3);
    let first = fixture.copy("first");
    let second = fixture.copy("second");
    fixture.history.pin(first.id, true).unwrap();
    fixture.history.pin(second.id, true).unwrap();
    // One place is left for what is not pinned: the newest copy has it.
    fixture.copy("third");
    let fourth = fixture.copy("fourth");
    let previews = |fixture: &Fixture| -> Vec<String> {
        fixture
            .all()
            .into_iter()
            .map(|entry| entry.preview)
            .collect()
    };
    assert_eq!(previews(&fixture), ["second", "first", "fourth"]);
    assert!(!fixture.history.usage(&fixture.settings).unwrap().full);

    // With the last place pinned too, a copy has nowhere to go, and the
    // entries that are kept are not removed for nothing.
    fixture.history.pin(fourth.id, true).unwrap();
    assert_eq!(fixture.take("fifth"), Taken::NoRoom);
    assert_eq!(previews(&fixture).len(), 3);
    assert!(fixture.history.usage(&fixture.settings).unwrap().full);
    fixture.history.pin(fourth.id, false).unwrap();
    assert!(!fixture.history.usage(&fixture.settings).unwrap().full);
    fixture.copy("fifth");
    assert_eq!(previews(&fixture), ["second", "first", "fifth"]);
}

#[test]
fn a_new_search_of_the_same_asker_stops_the_old_one() {
    let fixture = fixture();
    for index in 0..300 {
        fixture.copy(&format!("line number {index}"));
    }
    let query = Query {
        text: String::from("line"),
        mode: SearchMode::Regex,
        limit: 10,
        ..Query::default()
    };
    // The ticket of a search is stale as soon as another one is asked for.
    let latest = &fixture.history.searches[Asker::Overlay as usize];
    let ticket = latest.fetch_add(1, Ordering::SeqCst) + 1;
    fixture.history.search(&query, Asker::Overlay).unwrap();
    assert_ne!(latest.load(Ordering::SeqCst), ticket);
    // Searches of different askers do not disturb each other.
    let main_before = fixture.history.searches[Asker::Main as usize].load(Ordering::SeqCst);
    fixture.history.search(&query, Asker::Overlay).unwrap();
    assert_eq!(
        fixture.history.searches[Asker::Main as usize].load(Ordering::SeqCst),
        main_before
    );

    // A search that finds itself overtaken ends as cancelled. It asks
    // between rows, so it takes a search that has many rows to look through.
    let long = Query {
        text: String::from("no such text"),
        ..query.clone()
    };
    let stale = fixture.history.store().search(&long, &|| true).unwrap_err();
    assert!(stale.is_cancelled());
    assert_eq!(
        fixture
            .history
            .search(&query, Asker::Other)
            .unwrap()
            .entries
            .len(),
        10
    );
}

#[test]
fn the_pump_writes_what_the_clipboard_shows() {
    let fixture = fixture();
    let clipboard = MockClipboard::new();
    let history = &fixture.history;
    let settings = &fixture.settings;
    std::thread::scope(|scope| {
        let pump = scope.spawn(|| pump(&clipboard, history, settings));
        while clipboard.listeners() == 0 {
            std::thread::yield_now();
        }
        clipboard.push(RawClip::text("from another program"));
        clipboard.push(RawClip::text("and one more"));
        clipboard.close();
        pump.join().unwrap().unwrap();
    });
    assert_eq!(fixture.history.count().unwrap(), 2);
}

#[test]
fn clearing_the_clipboard_wipes_the_secrets_kept_in_memory() {
    let fixture = fixture();
    let clipboard = MockClipboard::new();
    let secret = fixture.copy(TOKEN);
    assert!(secret.id < 0);
    let note = fixture.copy("a note");
    clipboard.write_text("on the clipboard").unwrap();

    fixture
        .history
        .clear_clipboard(&clipboard, &fixture.settings, false)
        .unwrap();
    assert_eq!(clipboard.written(), None);
    assert_eq!(clipboard.system_history_cleared(), 0);
    assert_eq!(fixture.history.get(secret.id).unwrap(), None);
    // The history itself is not what this action is about.
    assert_eq!(
        fixture.history.get(note.id).unwrap().unwrap().text,
        "a note"
    );
    assert_eq!(fixture.journal()[0].kind, AuditKind::ClipboardCleared);

    fixture
        .history
        .clear_clipboard(&clipboard, &fixture.settings, true)
        .unwrap();
    assert_eq!(clipboard.system_history_cleared(), 1);
}
