//! The history in SQLite, measured: taking a copy in, reading a page of the
//! list and the three kinds of search, on a history of twenty thousand
//! entries. The budgets themselves are checked by `clipit-cli bench` on a
//! hundred thousand; this is for seeing what a change did.
//!
//! ```text
//! cargo bench -p clipit-storage
//! ```

use std::hint::black_box;

use clipit_core::{NewEntry, SearchMode, Sort};
use clipit_storage::{Query, Store};
use criterion::{criterion_group, criterion_main, BatchSize, Criterion};
use tempfile::TempDir;

const ENTRIES: usize = 20_000;
const PAGE: u32 = 50;

const WORDS: [&str; 16] = [
    "invoice",
    "report",
    "meeting",
    "github",
    "release",
    "draft",
    "address",
    "password",
    "budget",
    "накладная",
    "отчёт",
    "встреча",
    "договор",
    "письмо",
    "черновик",
    "адрес",
];

/// The text of the entry with this number: a few words and the number, so
/// no two are the same.
fn text_of(index: usize) -> String {
    let first = WORDS[index % WORDS.len()];
    let second = WORDS[(index / WORDS.len()) % WORDS.len()];
    let third = WORDS[(index / 7) % WORDS.len()];
    format!(
        "{first} {second} number {index} about the {third} of project {}",
        index % 97
    )
}

fn filled() -> (TempDir, Store) {
    let folder = tempfile::tempdir().expect("a temporary folder");
    let store = Store::open(
        &folder.path().join("history.db"),
        &folder.path().join("blobs"),
    )
    .expect("an empty history");
    for index in 0..ENTRIES {
        store
            .upsert(NewEntry::text(text_of(index)), index as i64)
            .expect("an entry is stored");
    }
    (folder, store)
}

fn query(text: &str, mode: SearchMode) -> Query {
    Query {
        text: text.to_owned(),
        mode,
        sort: Sort::Recent,
        limit: PAGE,
        ..Query::default()
    }
}

fn insert(c: &mut Criterion) {
    let (_folder, store) = filled();
    let mut next = ENTRIES;
    let mut group = c.benchmark_group("insert");
    group.bench_function("a new entry", |b| {
        b.iter_batched(
            || {
                next += 1;
                (NewEntry::text(text_of(next)), next as i64)
            },
            |(entry, now)| store.upsert(entry, now).expect("an entry is stored"),
            BatchSize::SmallInput,
        );
    });
    group.bench_function("a copy of an old entry", |b| {
        b.iter_batched(
            || {
                next += 1;
                (NewEntry::text(text_of(next % ENTRIES)), next as i64)
            },
            |(entry, now)| store.upsert(entry, now).expect("an entry is stored"),
            BatchSize::SmallInput,
        );
    });
    group.finish();
}

fn list(c: &mut Criterion) {
    let (_folder, store) = filled();
    let mut group = c.benchmark_group("list");
    for (name, sort) in [
        ("recent", Sort::Recent),
        ("frequent", Sort::Frequent),
        ("largest", Sort::Largest),
    ] {
        let first = Query {
            sort,
            limit: PAGE,
            ..Query::default()
        };
        group.bench_function(name, |b| {
            b.iter(|| store.list(black_box(&first)).expect("a page"));
        });
    }
    let first = store
        .list(&Query {
            limit: PAGE,
            ..Query::default()
        })
        .expect("a page");
    let second = Query {
        limit: PAGE,
        after: first.next,
        ..Query::default()
    };
    group.bench_function("the second page", |b| {
        b.iter(|| store.list(black_box(&second)).expect("a page"));
    });
    group.finish();
}

fn search(c: &mut Criterion) {
    let (_folder, store) = filled();
    let never = || false;
    let mut group = c.benchmark_group("search");
    group.sample_size(30);
    for (name, text, mode) in [
        ("words, common", "invoice", SearchMode::Words),
        ("words, rare", "number 19999", SearchMode::Words),
        ("words, Russian prefix", "наклад", SearchMode::Words),
        ("words, nothing", "zyxquo", SearchMode::Words),
        ("fuzzy", "gthb prj", SearchMode::Fuzzy),
        ("fuzzy, nothing", "qqzzxx", SearchMode::Fuzzy),
        ("regex", r"number 1\d{3}7\b", SearchMode::Regex),
    ] {
        let asked = query(text, mode);
        group.bench_function(name, |b| {
            b.iter(|| store.search(black_box(&asked), &never).expect("a page"));
        });
    }
    group.finish();
}

criterion_group!(benches, insert, list, search);
criterion_main!(benches);
