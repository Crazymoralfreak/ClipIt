use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};

use clipit_core::{
    hash_bytes, hash_text, AuditKind, ContentKind, Entry, NewAuditEvent, NewEntry, SearchMode,
    SecretKind, Sort, Step, Transform,
};
use proptest::prelude::*;
use rusqlite::Connection;

use super::*;

/// Whether the bytes are anywhere in the files of a folder.
fn on_disk(folder: &Path, needle: &[u8]) -> bool {
    fs::read_dir(folder).unwrap().flatten().any(|file| {
        let path = file.path();
        if path.is_dir() {
            on_disk(&path, needle)
        } else {
            fs::read(&path)
                .unwrap()
                .windows(needle.len())
                .any(|window| window == needle)
        }
    })
}

#[test]
fn what_is_removed_is_gone_from_the_files_of_the_database() {
    let folder = tempfile::tempdir().unwrap();
    let store = Store::open(
        &folder.path().join("history.db"),
        &folder.path().join("blobs"),
    )
    .unwrap();
    let secret = "correct-horse-battery-staple-0451";
    let note = "an ordinary note to be removed";
    let kept = "a note that stays";
    let (masked, _) = store
        .upsert(
            NewEntry {
                masked: true,
                secret: SecretKind::Password,
                preview: String::from("masked"),
                ..NewEntry::text(secret)
            },
            1,
        )
        .unwrap();
    let (plain, _) = store.upsert(NewEntry::text(note), 2).unwrap();
    store.upsert(NewEntry::text(kept), 3).unwrap();
    assert!(on_disk(folder.path(), secret.as_bytes()));
    assert!(on_disk(folder.path(), note.as_bytes()));

    assert_eq!(store.delete_many(&[masked.id, plain.id]).unwrap(), 2);
    assert!(!on_disk(folder.path(), secret.as_bytes()));
    assert!(!on_disk(folder.path(), note.as_bytes()));
    assert!(on_disk(folder.path(), kept.as_bytes()));

    // A secret that the limits push out is wiped as well.
    store
        .upsert(
            NewEntry {
                masked: true,
                secret: SecretKind::Token,
                preview: String::from("masked"),
                ..NewEntry::text(secret)
            },
            4,
        )
        .unwrap();
    store.upsert(NewEntry::text("newer"), 5).unwrap();
    store.upsert(NewEntry::text("newest"), 6).unwrap();
    assert_eq!(store.free(2, 0).unwrap(), 2);
    assert!(!on_disk(folder.path(), secret.as_bytes()));
}

fn store() -> (tempfile::TempDir, Store) {
    let folder = tempfile::tempdir().unwrap();
    let store = open(&folder);
    (folder, store)
}

fn open(folder: &tempfile::TempDir) -> Store {
    Store::open(
        &folder.path().join("history.db"),
        &folder.path().join("blobs"),
    )
    .unwrap()
}

fn text_entry(text: &str) -> NewEntry {
    NewEntry {
        source_app: String::from("test"),
        ..NewEntry::text(text)
    }
}

fn image_entry(bytes: &[u8]) -> NewEntry {
    NewEntry {
        kind: ContentKind::Image,
        preview: String::from("image"),
        hash: hash_bytes(bytes),
        size_bytes: bytes.len() as u64,
        image_bytes: Some(bytes.to_vec()),
        image_ext: Some(String::from("png")),
        ..NewEntry::text("")
    }
}

fn secret_entry(text: &str) -> NewEntry {
    NewEntry {
        secret: SecretKind::Token,
        masked: true,
        ..NewEntry::text(text)
    }
}

fn all(limit: u32) -> Query {
    Query {
        limit,
        ..Query::default()
    }
}

fn find(text: &str, mode: SearchMode) -> Query {
    Query {
        text: text.to_owned(),
        mode,
        full: true,
        ..all(50)
    }
}

fn texts(page: &Page) -> Vec<&str> {
    page.entries
        .iter()
        .map(|entry| entry.text.as_str())
        .collect()
}

fn previews(page: &Page) -> Vec<&str> {
    page.entries
        .iter()
        .map(|entry| entry.preview.as_str())
        .collect()
}

#[test]
fn the_same_copy_moves_to_the_top_instead_of_being_kept_twice() {
    let (_folder, store) = store();
    let (first, existed) = store.upsert(text_entry("hello world"), 1000).unwrap();
    assert!(!existed);
    store.upsert(text_entry("other note"), 1500).unwrap();
    let (again, existed) = store.upsert(text_entry("hello world"), 2000).unwrap();
    assert!(existed);
    assert_eq!(first.id, again.id);
    assert_eq!(again.used_at, 2000);
    assert_eq!(again.uses, 1);
    assert_eq!(store.count().unwrap(), 2);
    assert_eq!(
        previews(&store.list(&all(10)).unwrap()),
        ["hello world", "other note"]
    );
}

#[test]
fn a_list_comes_without_the_text_unless_asked_for_it() {
    let (_folder, store) = store();
    let (entry, _) = store.upsert(text_entry("long text"), 1).unwrap();
    let short = store.list(&all(10)).unwrap();
    assert_eq!(short.entries[0].text, "");
    assert_eq!(short.entries[0].preview, "long text");
    let full = store
        .list(&Query {
            full: true,
            ..all(10)
        })
        .unwrap();
    assert_eq!(full.entries[0].text, "long text");
    assert_eq!(store.get(entry.id).unwrap().unwrap().text, "long text");
}

#[test]
fn formatting_is_kept_and_added_by_a_later_copy() {
    let (_folder, store) = store();
    let (plain, _) = store.upsert(text_entry("bold"), 1).unwrap();
    assert!(!plain.rich);
    assert_eq!(
        store.forms(plain.id).unwrap(),
        Some((String::new(), String::new()))
    );
    let rich = NewEntry {
        html: String::from("<b>bold</b>"),
        ..text_entry("bold")
    };
    let (again, existed) = store.upsert(rich, 2).unwrap();
    assert!(existed);
    assert!(again.rich);
    // A plain copy of the same text does not take the formatting away.
    let (third, _) = store.upsert(text_entry("bold"), 3).unwrap();
    assert!(third.rich);
    assert_eq!(
        store.forms(plain.id).unwrap(),
        Some((String::from("<b>bold</b>"), String::new()))
    );
    assert_eq!(store.forms(999).unwrap(), None);
}

#[test]
fn pages_follow_one_another_without_gaps_or_repeats() {
    let (_folder, store) = store();
    for index in 0..25 {
        store
            .upsert(text_entry(&format!("entry {index:02}")), 1000 + index)
            .unwrap();
    }
    // Rows used at the same moment are told apart by their numbers.
    for index in 25..30 {
        store
            .upsert(text_entry(&format!("entry {index:02}")), 5000)
            .unwrap();
    }
    let (pinned, _) = store.upsert(text_entry("pinned"), 1).unwrap();
    store.pin(pinned.id, true).unwrap();

    let mut seen = Vec::new();
    let mut query = all(7);
    loop {
        let page = store.list(&query).unwrap();
        seen.extend(page.entries.iter().map(|entry| entry.preview.clone()));
        match page.next {
            Some(next) => query.after = Some(next),
            None => break,
        }
    }
    let mut expected = vec![String::from("pinned")];
    expected.extend((0..30).rev().map(|index| format!("entry {index:02}")));
    assert_eq!(seen, expected);
}

#[test]
fn a_list_is_sorted_by_use_count_or_size_with_pins_first() {
    let (_folder, store) = store();
    let (small, _) = store.upsert(text_entry("a"), 1).unwrap();
    let (large, _) = store.upsert(text_entry("a large one"), 2).unwrap();
    let (medium, _) = store.upsert(text_entry("medium"), 3).unwrap();
    store.touch_used(small.id, 4).unwrap();
    store.touch_used(small.id, 5).unwrap();
    store.touch_used(large.id, 6).unwrap();

    let by = |sort| {
        let page = store
            .list(&Query {
                sort,
                full: true,
                ..all(10)
            })
            .unwrap();
        page.entries
            .into_iter()
            .map(|entry| entry.text)
            .collect::<Vec<_>>()
    };
    assert_eq!(by(Sort::Recent), ["a large one", "a", "medium"]);
    assert_eq!(by(Sort::Frequent), ["a", "a large one", "medium"]);
    assert_eq!(by(Sort::Largest), ["a large one", "medium", "a"]);
    store.pin(medium.id, true).unwrap();
    assert_eq!(by(Sort::Frequent), ["medium", "a", "a large one"]);
}

#[test]
fn a_list_is_narrowed_by_kind_time_and_pin() {
    let (_folder, store) = store();
    store.upsert(text_entry("old text"), 100).unwrap();
    store.upsert(text_entry("new text"), 300).unwrap();
    let link = NewEntry {
        kind: ContentKind::Link,
        ..text_entry("https://example.com")
    };
    let (link, _) = store.upsert(link, 200).unwrap();
    store.upsert(image_entry(b"picture"), 250).unwrap();

    let page = |query: Query| store.list(&query).unwrap();
    assert_eq!(
        previews(&page(Query {
            kinds: vec![ContentKind::Link, ContentKind::Image],
            ..all(10)
        })),
        ["image", "https://example.com"]
    );
    assert_eq!(
        previews(&page(Query {
            since: Some(200),
            until: Some(300),
            ..all(10)
        })),
        ["image", "https://example.com"]
    );
    store.pin(link.id, true).unwrap();
    assert_eq!(
        previews(&page(Query {
            pinned_only: true,
            ..all(10)
        })),
        ["https://example.com"]
    );
}

#[test]
fn words_are_found_by_their_beginnings_in_any_order() {
    let (_folder, store) = store();
    store.upsert(text_entry("Привет, большой мир"), 1).unwrap();
    store.upsert(text_entry("hello big world"), 2).unwrap();
    store.upsert(text_entry("say \"quoted\" thing"), 3).unwrap();

    let found = |text: &str| {
        let page = store
            .search(&find(text, SearchMode::Words), &|| false)
            .unwrap();
        page.entries
            .into_iter()
            .map(|entry| entry.text)
            .collect::<Vec<_>>()
    };
    assert_eq!(found("wor hel"), ["hello big world"]);
    assert_eq!(found("МИР прив"), ["Привет, большой мир"]);
    assert_eq!(found("\"quoted\""), ["say \"quoted\" thing"]);
    assert_eq!(found("hello missing"), [] as [&str; 0]);
    // Nothing to look for: the list as it is.
    assert_eq!(found(" \"\" ").len(), 3);
}

#[test]
fn letters_in_order_find_the_closest_text_first() {
    let (_folder, store) = store();
    store.upsert(text_entry("configuration"), 1).unwrap();
    store.upsert(text_entry("cfg"), 2).unwrap();
    store.upsert(text_entry("unrelated"), 3).unwrap();
    store.upsert(secret_entry("cfg-secret-token"), 4).unwrap();

    let page = store
        .search(&find("cfg", SearchMode::Fuzzy), &|| false)
        .unwrap();
    assert_eq!(texts(&page), ["cfg", "configuration"]);
    assert_eq!(page.next, None);
}

#[test]
fn a_regular_expression_is_matched_against_the_whole_text() {
    let (_folder, store) = store();
    let long = format!("{}needle-42", "x".repeat(2000));
    store.upsert(text_entry(&long), 1).unwrap();
    store.upsert(text_entry("Needle-7"), 2).unwrap();
    store.upsert(text_entry("haystack"), 3).unwrap();
    store.upsert(secret_entry("needle-99"), 4).unwrap();

    let page = store
        .search(&find(r"needle-\d+$", SearchMode::Regex), &|| false)
        .unwrap();
    assert_eq!(texts(&page), ["Needle-7", long.as_str()]);

    let error = store
        .search(&find("(", SearchMode::Regex), &|| false)
        .unwrap_err();
    assert_eq!(error.code, "badRegex");
}

#[test]
fn a_regular_expression_search_goes_on_from_the_last_match() {
    let (_folder, store) = store();
    for index in 0..20 {
        let text = if index % 2 == 0 { "even" } else { "odd" };
        store
            .upsert(text_entry(&format!("{text} {index:02}")), index)
            .unwrap();
    }
    let mut query = Query {
        limit: 4,
        ..find("^even", SearchMode::Regex)
    };
    let mut seen = Vec::new();
    loop {
        let page = store.search(&query, &|| false).unwrap();
        seen.extend(page.entries.iter().map(|entry| entry.text.clone()));
        match page.next {
            Some(next) => query.after = Some(next),
            None => break,
        }
    }
    let expected: Vec<String> = (0..20)
        .rev()
        .filter(|index| index % 2 == 0)
        .map(|index| format!("even {index:02}"))
        .collect();
    assert_eq!(seen, expected);
}

/// A history large enough to be looked through on several threads and to
/// have words the index names for thousands of entries.
#[test]
fn a_large_history_is_searched_the_same_way_as_a_small_one() {
    let (_folder, store) = store();
    let count = 9000_i64;
    for index in 0..count {
        let text = match index % 3 {
            0 => format!("common word in row {index:05}"),
            1 => format!("another line {index:05}"),
            _ => format!("third kind of text {index:05}"),
        };
        store.upsert(text_entry(&text), index).unwrap();
    }
    store.upsert(text_entry("the only needle"), count).unwrap();
    store
        .upsert(secret_entry("needle under a mask"), count + 1)
        .unwrap();

    // A word in a third of the entries: the pages follow the order of the
    // list and go on one after another to the end.
    let mut query = Query {
        limit: 500,
        ..find("common", SearchMode::Words)
    };
    let mut seen = Vec::new();
    loop {
        let page = store.search(&query, &|| false).unwrap();
        seen.extend(page.entries.iter().map(|entry| entry.id));
        match page.next {
            Some(next) => query.after = Some(next),
            None => break,
        }
    }
    assert_eq!(seen.len(), 3000);
    assert!(seen.windows(2).all(|pair| pair[0] > pair[1]));
    // The filters still apply when the list is walked instead of the index.
    let recent = Query {
        since: Some(count - 30),
        ..find("common", SearchMode::Words)
    };
    assert_eq!(store.search(&recent, &|| false).unwrap().entries.len(), 10);

    // A rare word, a row of letters and a pattern find the one entry
    // wherever it is among the ranges the threads take.
    for (text, mode) in [
        ("needle", SearchMode::Words),
        ("onlyneedle", SearchMode::Fuzzy),
        ("^the only ne+dle$", SearchMode::Regex),
    ] {
        let page = store.search(&find(text, mode), &|| false).unwrap();
        assert_eq!(texts(&page), ["the only needle"], "{mode:?}");
    }

    // A pattern with many matches: the newest come first, page after page.
    let mut query = Query {
        limit: 400,
        ..find(r"^another line \d+$", SearchMode::Regex)
    };
    let first = store.search(&query, &|| false).unwrap();
    assert_eq!(first.entries.len(), 400);
    assert_eq!(first.entries[0].text, format!("another line {:05}", 8998));
    query.after = first.next;
    let second = store.search(&query, &|| false).unwrap();
    assert_eq!(second.entries[0].text, format!("another line {:05}", 7798));

    // The closest of thousands of matches by letters come first.
    let page = store
        .search(&find("row00009", SearchMode::Fuzzy), &|| false)
        .unwrap();
    assert_eq!(page.entries[0].text, "common word in row 00009");

    // Every thread asks whether the search is still wanted.
    let asked = AtomicUsize::new(0);
    let cancelled = || {
        asked.fetch_add(1, Ordering::SeqCst);
        true
    };
    for mode in [SearchMode::Fuzzy, SearchMode::Regex] {
        let error = store.search(&find("zzz", mode), &cancelled).unwrap_err();
        assert!(error.is_cancelled(), "{mode:?}");
    }
    assert!(asked.load(Ordering::SeqCst) >= 2);
}

#[test]
fn a_search_nobody_waits_for_stops() {
    let (_folder, store) = store();
    for index in 0..600 {
        store
            .upsert(text_entry(&format!("row {index}")), index)
            .unwrap();
    }
    let asked = AtomicUsize::new(0);
    let cancelled = || {
        asked.fetch_add(1, Ordering::SeqCst);
        true
    };
    for mode in [SearchMode::Fuzzy, SearchMode::Regex] {
        let error = store.search(&find("zzz", mode), &cancelled).unwrap_err();
        assert!(error.is_cancelled());
    }
    assert_eq!(asked.load(Ordering::SeqCst), 2);
}

#[test]
fn a_masked_secret_is_not_found_by_its_content() {
    let (_folder, store) = store();
    let secret = "sk-abcdefghijklmnopqrstuvwxyz";
    let (entry, _) = store.upsert(secret_entry(secret), 1).unwrap();
    for mode in [SearchMode::Words, SearchMode::Fuzzy, SearchMode::Regex] {
        let page = store
            .search(&find("abcdefghijklmnopqrstuvwxyz", mode), &|| false)
            .unwrap();
        assert_eq!(page.entries, [] as [Entry; 0], "{mode:?}");
    }
    assert_eq!(store.secrets().unwrap(), [(entry.id, SecretKind::Token)]);
}

#[test]
fn old_entries_go_and_pinned_ones_stay() {
    let (_folder, store) = store();
    let (keep, _) = store.upsert(text_entry("keep"), 1000).unwrap();
    store.pin(keep.id, true).unwrap();
    store.upsert(text_entry("old"), 1000).unwrap();
    store.upsert(text_entry("fresh"), 5000).unwrap();
    assert_eq!(store.purge_older(5_000).unwrap(), 1);
    assert!(store.get(keep.id).unwrap().is_some());

    for index in 0..10 {
        store
            .upsert(text_entry(&format!("extra {index}")), 6000 + index)
            .unwrap();
    }
    // Twelve rows, five allowed: the seven oldest unpinned ones go.
    assert_eq!(store.usage().unwrap().entries, 12);
    assert_eq!(store.free(7, 0).unwrap(), 7);
    assert_eq!(
        previews(&store.list(&all(10)).unwrap()),
        ["keep", "extra 9", "extra 8", "extra 7", "extra 6"]
    );
    // A removed entry is not found by its words either.
    let page = store
        .search(&find("fresh", SearchMode::Words), &|| false)
        .unwrap();
    assert_eq!(page.entries, [] as [Entry; 0]);

    assert_eq!(store.clear_unpinned().unwrap(), 4);
    assert_eq!(store.count().unwrap(), 1);
}

#[test]
fn a_picture_file_lives_as_long_as_its_entry() {
    let (folder, store) = store();
    let bytes = b"fakepng";
    let hash = hash_bytes(bytes);
    let (entry, _) = store.upsert(image_entry(bytes), 6000).unwrap();
    let blob = folder.path().join("blobs").join(format!("{hash}.png"));
    assert!(blob.is_file());
    assert_eq!(store.blob_path(entry.image_path.as_deref().unwrap()), blob);
    assert_eq!(store.blobs_bytes().unwrap(), bytes.len() as u64);

    // The small copies of a picture go away with the picture, those of another stay.
    let thumb = store.thumb_path(&format!("{hash}.png"), 96);
    let other = store.thumb_path("another.png", 96);
    fs::create_dir_all(thumb.parent().unwrap()).unwrap();
    fs::write(&thumb, b"small").unwrap();
    fs::write(&other, b"small").unwrap();
    assert!(store.delete(entry.id).unwrap());
    assert!(!store.delete(entry.id).unwrap());
    assert!(!blob.exists());
    assert!(!thumb.exists());
    assert!(other.is_file());
}

#[test]
fn the_oldest_entries_go_when_room_is_asked_for() {
    let (_folder, store) = store();
    let (first, _) = store.upsert(image_entry(&[1; 400]), 1).unwrap();
    let (second, _) = store.upsert(image_entry(&[2; 400]), 2).unwrap();
    let (third, _) = store.upsert(image_entry(&[3; 400]), 3).unwrap();
    let (note, _) = store.upsert(text_entry("a note"), 4).unwrap();
    store.pin(first.id, true).unwrap();
    assert!(store.knows(&note.hash).unwrap() && !store.knows("no such hash").unwrap());
    assert_eq!(
        store.usage().unwrap(),
        Usage {
            entries: 4,
            bytes: 1206,
            pinned_entries: 1,
            pinned_bytes: 400,
        }
    );
    assert_eq!(store.free(0, 0).unwrap(), 0);
    // Three hundred bytes are too many: the oldest entry that is not pinned
    // goes, whole, and its picture with it.
    assert_eq!(store.free(0, 300).unwrap(), 1);
    assert!(store.get(first.id).unwrap().is_some());
    assert!(store.get(second.id).unwrap().is_none());
    assert!(store.get(third.id).unwrap().is_some());
    assert_eq!(store.blobs_bytes().unwrap(), 800);
    // Both are asked for: entries go until both are met.
    assert_eq!(store.free(1, 401).unwrap(), 2);
    // Nothing but the pinned entry is left, and it stays whatever is asked.
    assert_eq!(store.free(5, 5000).unwrap(), 0);
    assert_eq!(
        store.usage().unwrap(),
        Usage {
            entries: 1,
            bytes: 400,
            pinned_entries: 1,
            pinned_bytes: 400,
        }
    );
    let (_empty_folder, empty) = self::store();
    assert_eq!(empty.usage().unwrap(), Usage::default());
}

#[test]
fn tags_are_given_filtered_by_renamed_and_removed() {
    let (_folder, store) = store();
    let (first, _) = store.upsert(text_entry("first"), 1).unwrap();
    let (second, _) = store.upsert(text_entry("second"), 2).unwrap();
    let names = |names: &[&str]| {
        names
            .iter()
            .map(|name| (*name).to_owned())
            .collect::<Vec<_>>()
    };

    let tagged = store
        .set_tags(first.id, &names(&["Работа", " #код ", "работа", ""]))
        .unwrap()
        .unwrap();
    assert_eq!(tagged.tags, ["код", "Работа"]);
    store.set_tags(second.id, &names(&["РАБОТА"])).unwrap();
    assert_eq!(store.set_tags(999, &names(&["x"])).unwrap(), None);

    let tags = store.tags().unwrap();
    assert_eq!(
        tags.iter()
            .map(|tag| (tag.name.as_str(), tag.count))
            .collect::<Vec<_>>(),
        [("код", 1), ("Работа", 2)]
    );
    let with = |tag: &str| {
        let page = store
            .list(&Query {
                tag: Some(tag.to_owned()),
                ..all(10)
            })
            .unwrap();
        page.entries
            .into_iter()
            .map(|entry| entry.preview)
            .collect::<Vec<_>>()
    };
    assert_eq!(with("работа"), ["second", "first"]);
    assert_eq!(with("код"), ["first"]);

    // Renaming to the name of another tag makes one tag of the two.
    let code = tags.iter().find(|tag| tag.name == "код").unwrap().id;
    let work = tags.iter().find(|tag| tag.name == "Работа").unwrap().id;
    store.rename_tag(code, "работа").unwrap();
    assert_eq!(store.tags().unwrap().len(), 1);
    assert_eq!(store.get(first.id).unwrap().unwrap().tags, ["Работа"]);
    store.rename_tag(work, "Дом").unwrap();
    assert_eq!(with("дом"), ["second", "first"]);
    assert_eq!(store.rename_tag(work, " ").unwrap_err().code, "emptyName");
    assert_eq!(store.rename_tag(999, "x").unwrap_err().code, "notFound");

    // A tag goes when the last entry that carried it does.
    store.set_tags(first.id, &[]).unwrap();
    store.delete(second.id).unwrap();
    assert_eq!(store.tags().unwrap(), []);

    store.set_tags(first.id, &names(&["one"])).unwrap();
    let one = store.tags().unwrap()[0].id;
    assert!(store.delete_tag(one).unwrap());
    assert!(!store.delete_tag(one).unwrap());
    assert_eq!(store.get(first.id).unwrap().unwrap().tags, [] as [&str; 0]);
}

#[test]
fn an_imported_entry_keeps_its_past_and_is_not_added_twice() {
    let (_folder, store) = store();
    let origin = Origin {
        created_at: 10,
        used_at: 20,
        uses: 3,
        pinned: true,
        tags: vec![String::from("imported")],
    };
    assert!(store.import(&text_entry("from a file"), &origin).unwrap());
    assert!(!store.import(&text_entry("from a file"), &origin).unwrap());
    let page = store
        .list(&Query {
            full: true,
            ..all(10)
        })
        .unwrap();
    let entry = &page.entries[0];
    assert_eq!(
        (entry.created_at, entry.used_at, entry.uses, entry.pinned),
        (10, 20, 3, true)
    );
    assert_eq!(entry.tags, ["imported"]);
    let found = store
        .search(&find("file", SearchMode::Words), &|| false)
        .unwrap();
    assert_eq!(texts(&found), ["from a file"]);
}

#[test]
fn snippets_are_kept_changed_and_removed() {
    let (_folder, store) = store();
    let tags = vec![
        String::from("mail"),
        String::from("Mail"),
        String::from("work"),
    ];
    let greeting = store
        .save_snippet(None, "  Greeting \n", "Hello, {name}!", &tags, 100)
        .unwrap();
    assert_eq!(greeting.name, "Greeting");
    assert_eq!(greeting.tags, ["mail", "work"]);
    assert_eq!((greeting.created_at, greeting.updated_at), (100, 100));
    store
        .save_snippet(None, "address", "Street 1", &[], 150)
        .unwrap();

    let changed = store
        .save_snippet(Some(greeting.id), "Greeting", "Hi, {name}!", &[], 200)
        .unwrap();
    assert_eq!(changed.body, "Hi, {name}!");
    assert_eq!((changed.created_at, changed.updated_at), (100, 200));
    store.snippet_used(greeting.id).unwrap();
    assert_eq!(store.snippet(greeting.id).unwrap().unwrap().uses, 1);

    assert_eq!(
        store
            .snippets()
            .unwrap()
            .iter()
            .map(|snippet| snippet.name.as_str())
            .collect::<Vec<_>>(),
        ["address", "Greeting"]
    );
    assert_eq!(
        store.save_snippet(None, " ", "x", &[], 1).unwrap_err().code,
        "emptyName"
    );
    let huge = "x".repeat(MAX_BODY_BYTES + 1);
    assert_eq!(
        store
            .save_snippet(None, "big", &huge, &[], 1)
            .unwrap_err()
            .code,
        "tooLarge"
    );
    assert_eq!(
        store
            .save_snippet(Some(999), "gone", "x", &[], 1)
            .unwrap_err()
            .code,
        "notFound"
    );
    assert!(store.delete_snippet(greeting.id).unwrap());
    assert!(!store.delete_snippet(greeting.id).unwrap());
    assert_eq!(store.snippets().unwrap().len(), 1);
}

#[test]
fn a_script_used_by_an_action_cannot_be_removed() {
    let (_folder, store) = store();
    let script = store
        .save_script(None, "shout", "return text:upper()", 1)
        .unwrap();
    let steps = vec![
        Step::Transform(Transform::Trim),
        Step::Script { script: script.id },
    ];
    let action = store
        .save_action(None, "Clean and shout", &steps, 2)
        .unwrap();
    assert_eq!(action.steps, steps);
    assert_eq!(store.action(action.id).unwrap().unwrap(), action);
    assert_eq!(store.actions().unwrap(), std::slice::from_ref(&action));

    let error = store.delete_script(script.id).unwrap_err();
    assert_eq!(error.code, "scriptInUse");
    assert_eq!(error.params["name"], "Clean and shout");

    let renamed = store
        .save_action(
            Some(action.id),
            "Clean",
            &[Step::Transform(Transform::Trim)],
            3,
        )
        .unwrap();
    assert_eq!((renamed.name.as_str(), renamed.updated_at), ("Clean", 3));
    assert!(store.delete_script(script.id).unwrap());
    assert_eq!(store.scripts().unwrap(), []);
    assert_eq!(store.script(script.id).unwrap(), None);

    assert_eq!(
        store.save_action(None, "empty", &[], 4).unwrap_err().code,
        "noSteps"
    );
    let many = vec![Step::Transform(Transform::Trim); MAX_STEPS + 1];
    assert_eq!(
        store.save_action(None, "many", &many, 4).unwrap_err().code,
        "tooManySteps"
    );
    assert!(store.delete_action(action.id).unwrap());
    assert_eq!(store.actions().unwrap(), []);

    let changed = store
        .save_script(Some(999), "gone", "return text", 5)
        .unwrap_err();
    assert_eq!(changed.code, "notFound");
}

#[test]
fn the_journal_keeps_actions_without_the_content_of_secrets() {
    let (_folder, store) = store();
    let copied = NewAuditEvent {
        content: Some(ContentKind::Text),
        preview: "x".repeat(500),
        app: String::from("notepad.exe"),
        size_bytes: 500,
        ..NewAuditEvent::of(AuditKind::Copied, 1)
    };
    store.record(&copied, 10).unwrap();
    let secret = NewAuditEvent {
        content: Some(ContentKind::Text),
        preview: String::from("hunter2"),
        secret: true,
        ..NewAuditEvent::of(AuditKind::Pasted, 1)
    };
    store.record(&secret, 20).unwrap();
    store
        .record(&NewAuditEvent::of(AuditKind::HistoryCleared, 12), 30)
        .unwrap();

    let journal = store.journal(10, None).unwrap();
    assert_eq!(
        journal.iter().map(|line| line.kind).collect::<Vec<_>>(),
        [
            AuditKind::HistoryCleared,
            AuditKind::Pasted,
            AuditKind::Copied
        ]
    );
    assert_eq!(journal[0].count, 12);
    assert_eq!(journal[0].content, None);
    assert!(journal[1].secret);
    assert_eq!(journal[1].preview, "");
    assert_eq!(journal[2].preview.chars().count(), 80);
    assert_eq!(journal[2].app, "notepad.exe");

    let older = store.journal(10, Some(journal[1].id)).unwrap();
    assert_eq!(older.len(), 1);
    assert_eq!(older[0].kind, AuditKind::Copied);
    assert_eq!(store.clear_journal().unwrap(), 3);
    assert_eq!(store.journal(10, None).unwrap(), []);
}

#[test]
fn the_journal_drops_its_oldest_lines() {
    let (_folder, store) = store();
    let extra = 5;
    for index in 0..MAX_AUDIT_ROWS + extra {
        store
            .record(&NewAuditEvent::of(AuditKind::Copied, 1), index)
            .unwrap();
    }
    let mut total = 0;
    let mut before = None;
    let mut oldest = i64::MAX;
    loop {
        let page = store.journal(500, before).unwrap();
        let Some(last) = page.last() else {
            break;
        };
        total += page.len() as i64;
        before = Some(last.id);
        oldest = last.at;
    }
    assert_eq!(total, MAX_AUDIT_ROWS);
    assert_eq!(oldest, extra);
}

#[test]
fn a_file_of_the_first_version_is_brought_up_to_date() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("history.db");
    {
        let mut conn = Connection::open(&path).unwrap();
        schema::migrate_to(&mut conn, 1).unwrap();
        assert_eq!(schema::version(&conn).unwrap(), 1);
        // The rows as the first version wrote them.
        for (id, text, masked) in [(1, "plain words here", 0), (2, "sk-secret-token", 1)] {
            conn.execute(
                "INSERT INTO entries (id, kind, text, preview, hash, secret, masked,
                    size_bytes, created_at, used_at)
                 VALUES (?1, 'text', ?2, ?2, ?3, ?4, ?5, 10, 100, 100 + ?1)",
                rusqlite::params![
                    id,
                    text,
                    hash_text(text),
                    if masked == 1 { "token" } else { "none" },
                    masked
                ],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO entries_fts(rowid, preview, text) VALUES (?1, ?2, ?3)",
                rusqlite::params![
                    id,
                    if masked == 1 { "[secret]" } else { text },
                    if masked == 1 { "" } else { text }
                ],
            )
            .unwrap();
        }
        conn.execute(
            "INSERT INTO entries (id, kind, text, preview, hash, size_bytes, created_at,
                used_at, image_path)
             VALUES (3, 'image', '', 'Picture 2x2', 'abc', 7, 100, 50, 'abc.png')",
            [],
        )
        .unwrap();
    }

    let store = open(&folder);
    assert_eq!(store.count().unwrap(), 3);
    let page = store
        .list(&Query {
            full: true,
            ..all(10)
        })
        .unwrap();
    assert_eq!(texts(&page), ["sk-secret-token", "plain words here", ""]);
    assert!(page
        .entries
        .iter()
        .all(|entry| !entry.rich && entry.tags.is_empty()));

    let found = |text: &str| {
        let page = store
            .search(&find(text, SearchMode::Words), &|| false)
            .unwrap();
        page.entries.len()
    };
    assert_eq!(found("words"), 1);
    assert_eq!(found("picture"), 1);
    // The word the first version put in place of a secret is gone from the index.
    assert_eq!(found("secret"), 0);

    // Everything the second version added works on the old file.
    store.set_tags(1, &[String::from("old")]).unwrap();
    store.save_snippet(None, "s", "b", &[], 1).unwrap();
    store
        .record(&NewAuditEvent::of(AuditKind::Imported, 3), 1)
        .unwrap();
    assert!(store.delete(1).unwrap());
    assert_eq!(found("words"), 0);
    drop(store);

    // Opening the file again changes nothing.
    let store = open(&folder);
    assert_eq!(store.count().unwrap(), 2);
    assert_eq!(store.snippets().unwrap().len(), 1);
    drop(store);
    let conn = Connection::open(&path).unwrap();
    assert_eq!(schema::version(&conn).unwrap(), SCHEMA_VERSION);
}

#[test]
fn a_file_of_a_newer_version_is_not_touched() {
    let folder = tempfile::tempdir().unwrap();
    drop(open(&folder));
    let path = folder.path().join("history.db");
    Connection::open(&path)
        .unwrap()
        .execute(
            "UPDATE meta SET value = ?1 WHERE key = 'schema_version'",
            [(SCHEMA_VERSION + 1).to_string()],
        )
        .unwrap();
    let Err(error) = Store::open(&path, &folder.path().join("blobs")) else {
        panic!("a newer file was opened");
    };
    assert_eq!(error.code, "newerFile");
    assert_eq!(error.params["version"], (SCHEMA_VERSION + 1).to_string());
}

#[test]
fn reading_goes_on_while_something_is_written() {
    let (_folder, store) = store();
    for index in 0..200 {
        store
            .upsert(text_entry(&format!("row {index}")), index)
            .unwrap();
    }
    std::thread::scope(|scope| {
        let writer = scope.spawn(|| {
            for index in 200..400 {
                store
                    .upsert(text_entry(&format!("row {index}")), index)
                    .unwrap();
            }
        });
        let readers: Vec<_> = (0..4)
            .map(|_| {
                scope.spawn(|| {
                    for _ in 0..50 {
                        let page = store.list(&all(100)).unwrap();
                        assert_eq!(page.entries.len(), 100);
                        let found = store
                            .search(&find("row", SearchMode::Words), &|| false)
                            .unwrap();
                        assert_eq!(found.entries.len(), 50);
                    }
                })
            })
            .collect();
        writer.join().unwrap();
        for reader in readers {
            reader.join().unwrap();
        }
    });
    assert_eq!(store.count().unwrap(), 400);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// Whatever the rows and the size of a page, reading page after page
    /// gives every row once, in the order of one big page.
    #[test]
    fn pages_cover_a_list_exactly_once(
        rows in prop::collection::vec((0_i64..6, 0_u8..4, any::<bool>(), 0_usize..40), 1..40),
        limit in 1_u32..9,
        sort in prop::sample::select(vec![Sort::Recent, Sort::Frequent, Sort::Largest]),
    ) {
        let (_folder, store) = store();
        for (index, (used_at, uses, pinned, size)) in rows.iter().enumerate() {
            let text = format!("{index}:{}", "x".repeat(*size));
            let (entry, _) = store.upsert(text_entry(&text), *used_at).unwrap();
            for _ in 0..*uses {
                store.touch_used(entry.id, *used_at).unwrap();
            }
            store.pin(entry.id, *pinned).unwrap();
        }
        let whole = store.list(&Query { sort, ..all(500) }).unwrap();
        prop_assert_eq!(whole.entries.len(), rows.len());

        let mut paged = Vec::new();
        let mut query = Query { sort, ..all(limit) };
        loop {
            let page = store.list(&query).unwrap();
            prop_assert!(page.entries.len() <= limit as usize);
            paged.extend(page.entries);
            match page.next {
                Some(next) => query.after = Some(next),
                None => break,
            }
        }
        prop_assert_eq!(paged, whole.entries);
    }

    /// Whatever is copied and in whatever order, a text is kept once: the
    /// history holds every different text, the last copied first, and knows
    /// how many times each one came again.
    #[test]
    fn a_copy_that_comes_again_is_kept_once(
        copies in prop::collection::vec(prop::sample::select(vec![
            "a", "A", "a ", " a", "a\n", "a\r\n", "б", "Б", "", "ab", "a b", "a\u{a0}b", "😀",
        ]), 1..60),
    ) {
        let (_folder, store) = store();
        let mut expected: Vec<(&str, u32)> = Vec::new();
        for (moment, text) in copies.iter().enumerate() {
            let known = expected.iter().position(|(seen, _)| seen == text);
            let (entry, existed) = store.upsert(text_entry(text), moment as i64).unwrap();
            prop_assert_eq!(existed, known.is_some());
            prop_assert_eq!(entry.text.as_str(), *text);
            let uses = known.map_or(0, |at| expected.remove(at).1 + 1);
            prop_assert_eq!(entry.uses, uses);
            expected.insert(0, (text, uses));
        }
        let page = store.list(&Query { full: true, ..all(500) }).unwrap();
        prop_assert_eq!(store.count().unwrap(), expected.len() as u64);
        let kept: Vec<(&str, u32)> = page
            .entries
            .iter()
            .map(|entry| (entry.text.as_str(), entry.uses))
            .collect();
        prop_assert_eq!(kept, expected);
    }
}
