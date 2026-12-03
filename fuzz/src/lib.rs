//! What every fuzz target does with the bytes it is given: reads them the
//! way ClipIt reads what is on the clipboard and what is in a file it is
//! asked to import.
//!
//! Nothing of it is ClipIt's own: a copy comes from any program, a file from
//! anywhere. A refusal is the expected answer to most inputs. What the
//! fuzzer looks for is everything else: a panic, an overflow, a read out of
//! bounds, an allocation the input should not be able to ask for, a loop
//! that does not end. Where an answer has to hold something, that is
//! checked too.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;

use clipit_classifier::{classify_text_with, Options};
use clipit_core::formats::{cf_html, hdrop, html, rtf};
use clipit_core::template::{self, Context, Moment, Segment};
use clipit_engine::transfer::{self, Format};
use clipit_engine::{pictures, History, Paths, Settings};
use tempfile::TempDir;

/// The side of a bitmap the fuzzer is let to ask for. The reader refuses a
/// bitmap that needs more than half a gigabyte, and a test holds it to
/// that; anything under it is taken, and a run that takes hundreds of
/// megabytes for every input tries a few inputs a second.
const BITMAP_SIDE: u64 = 2048;

/// How many files are imported into one history before it is thrown away
/// for an empty one, so that a run does not slow down as its history grows.
const IMPORTS_PER_HISTORY: u32 = 256;

/// Tells what a copy is, with and without the signs that are off by default.
pub fn classifier(data: &[u8]) {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    for passport in [false, true] {
        let options = Options { passport };
        let found = classify_text_with(text, options);
        assert_eq!(found.masked, found.secret.is_secret());
        // White space around a copy changes nothing.
        assert_eq!(classify_text_with(text.trim(), options), found);
    }
}

/// Takes a snippet apart and fills it in.
pub fn template(data: &[u8]) {
    let Ok(body) = std::str::from_utf8(data) else {
        return;
    };
    let segments = template::parse(body);
    assert!(segments
        .iter()
        .all(|segment| *segment != Segment::Text(String::new())));
    let asked = template::variables(body);
    let context = Context {
        now: Moment {
            year: 2026,
            month: 12,
            day: 3,
            hour: 9,
            minute: 5,
            second: 7,
        },
        clipboard: String::from("copied"),
        uuid: String::from("5f0c1e5e-7c58-4d0b-9c39-0d1f4a7b2c11"),
        // Every other name is answered, so that the defaults and the
        // answers are both gone through.
        values: asked
            .iter()
            .step_by(2)
            .map(|variable| (variable.name.clone(), String::from("answer")))
            .collect::<BTreeMap<_, _>>(),
    };
    let rendered = template::render(body, &context);
    if let Some(back) = rendered.cursor_back {
        assert!(back <= rendered.text.chars().count());
    }
}

/// Reads the `HTML Format` of the Windows clipboard, and makes text and
/// Markdown of the fragment as a paste without formatting does.
pub fn clipboard_html(data: &[u8]) {
    let fragment = cf_html::fragment(data);
    let _ = html::to_text(&fragment);
    let _ = html::to_markdown(&fragment);
    let _ = html::unescape(&fragment);
    // What ClipIt writes back is read as what it was. Taking the marks out
    // of a fragment can leave the halves of a mark side by side, and the
    // next reading takes that one out as well.
    let block = cf_html::wrap(&fragment);
    let expected = fragment
        .replace("<!--StartFragment-->", "")
        .replace("<!--EndFragment-->", "");
    assert_eq!(cf_html::fragment(block.as_bytes()), expected.trim());
}

/// Reads a bitmap of the clipboard and does what the history does with it.
pub fn bitmap(data: &[u8]) {
    // The width and the height follow the size of the header, four bytes each.
    if let Some(header) = data.get(..12) {
        let side = |at: usize| {
            let bytes = [header[at], header[at + 1], header[at + 2], header[at + 3]];
            u64::from(i32::from_le_bytes(bytes).unsigned_abs())
        };
        if side(4) > BITMAP_SIDE || side(8) > BITMAP_SIDE {
            return;
        }
    }
    let Ok(image) = pictures::decode_dib(data) else {
        return;
    };
    let small = pictures::thumbnail(&image, 96).expect("a read picture is made smaller");
    pictures::decode_png(&small).expect("the small copy is a picture");
    // The bitmap ClipIt gives back to the clipboard is the same picture.
    let back = pictures::decode_dib(&pictures::to_dib(&image)).expect("a written bitmap is read");
    assert_eq!(
        (back.width(), back.height()),
        (image.width(), image.height())
    );
}

/// Reads the list of files a file manager copies.
pub fn file_list(data: &[u8]) {
    let Some(files) = hdrop::parse(data) else {
        return;
    };
    assert!(!files.is_empty());
    assert!(files.iter().all(|name| !name.is_empty()));
    assert_eq!(hdrop::parse(&hdrop::build(&files)), Some(files));
}

/// Makes text of an RTF document of the clipboard.
pub fn rich_text(data: &[u8]) {
    let _ = rtf::to_text(data);
}

/// A history in a folder of its own, for the files the fuzzer makes up.
struct Desk {
    // Closed before the folder is removed: the fields go in this order.
    history: History,
    folder: TempDir,
    imports: u32,
}

impl Desk {
    fn new() -> Self {
        let folder = tempfile::tempdir().expect("a temporary folder");
        let history = History::open(&Paths::at(folder.path().join("data"))).expect("a history");
        Self {
            history,
            folder,
            imports: 0,
        }
    }
}

thread_local! {
    static DESK: RefCell<Option<Desk>> = const { RefCell::new(None) };
}

/// Imports a file of the given format into a history, the way the window
/// and the command line do: from the disk, through every check on the way.
pub fn import(format: Format, data: &[u8]) {
    DESK.with_borrow_mut(|desk| {
        if desk
            .as_ref()
            .is_some_and(|desk| desk.imports >= IMPORTS_PER_HISTORY)
        {
            *desk = None;
        }
        let desk = desk.get_or_insert_with(Desk::new);
        desk.imports += 1;
        let file = desk.folder.path().join("import");
        fs::write(&file, data).expect("the file is written");
        let before = desk.history.count().expect("the history is counted");
        if let Ok(imported) = transfer::import(&desk.history, &Settings::default(), format, &file) {
            // What an import says it added is what the history grew by.
            let after = desk.history.count().expect("the history is counted");
            assert!(after <= before + imported.added);
        }
    });
}

/// The inputs every target starts from are read here by a stable compiler,
/// with the tests of the workspace: a target that fails on its own seeds
/// would fail every night, and a seed that is refused at the door teaches
/// the fuzzer nothing.
#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    /// The files of `seeds/<target>`, with their bytes.
    fn seeds(target: &str) -> Vec<(PathBuf, Vec<u8>)> {
        let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("seeds")
            .join(target);
        let mut files: Vec<PathBuf> = fs::read_dir(&folder)
            .unwrap_or_else(|error| panic!("{}: {error}", folder.display()))
            .map(|file| file.unwrap().path())
            .collect();
        files.sort();
        assert!(!files.is_empty(), "{} has no seeds", folder.display());
        files
            .into_iter()
            .map(|file| {
                let bytes = fs::read(&file).unwrap();
                (file, bytes)
            })
            .collect()
    }

    #[test]
    fn every_target_takes_its_seeds() {
        type Target = fn(&[u8]);
        let targets: [(&str, Target); 8] = [
            ("classifier", classifier),
            ("template", template),
            ("cf_html", clipboard_html),
            ("dib", bitmap),
            ("hdrop", file_list),
            ("rtf", rich_text),
            ("import_json", |data| import(Format::Json, data)),
            ("import_csv", |data| import(Format::Csv, data)),
        ];
        for (target, run) in targets {
            for (_, bytes) in seeds(target) {
                run(&bytes);
                // A piece of a seed is what the fuzzer tries first.
                for cut in [
                    bytes.len() / 3,
                    bytes.len() / 2,
                    bytes.len().saturating_sub(1),
                ] {
                    run(&bytes[..cut]);
                    run(&bytes[cut..]);
                }
            }
        }
    }

    #[test]
    fn the_seeds_are_what_they_are_named_after() {
        for (file, bytes) in seeds("dib") {
            let image = pictures::decode_dib(&bytes)
                .unwrap_or_else(|error| panic!("{}: {error}", file.display()));
            assert_eq!(
                (image.width(), image.height()),
                (2, 2),
                "{}",
                file.display()
            );
        }
        for (file, bytes) in seeds("hdrop") {
            let files = hdrop::parse(&bytes).unwrap_or_else(|| panic!("{}", file.display()));
            assert_eq!(files.len(), 2, "{}", file.display());
        }
        for (file, bytes) in seeds("cf_html") {
            let fragment = cf_html::fragment(&bytes);
            assert!(fragment.starts_with('<'), "{}: {fragment}", file.display());
            assert!(
                !fragment.contains("<body"),
                "{}: {fragment}",
                file.display()
            );
        }
        for (file, bytes) in seeds("rtf") {
            let text = rtf::to_text(&bytes);
            assert!(
                text.contains("Bold and italic text"),
                "{}: {text}",
                file.display()
            );
            assert!(text.contains("Привет, мир"), "{}: {text}", file.display());
        }
        for (file, bytes) in seeds("template") {
            let body = String::from_utf8(bytes).unwrap();
            assert!(
                template::parse(&body)
                    .iter()
                    .any(|segment| !matches!(segment, Segment::Text(_))),
                "{}",
                file.display()
            );
        }
        for (target, format) in [("import_json", Format::Json), ("import_csv", Format::Csv)] {
            for (file, _) in seeds(target) {
                let folder = tempfile::tempdir().unwrap();
                let history = History::open(&Paths::at(folder.path().join("data"))).unwrap();
                let imported = transfer::import(&history, &Settings::default(), format, &file)
                    .unwrap_or_else(|error| panic!("{}: {error}", file.display()));
                assert!(imported.added > 0, "{}: {imported:?}", file.display());
                assert_eq!(
                    history.count().unwrap(),
                    imported.added,
                    "{}",
                    file.display()
                );
            }
        }
    }
}
