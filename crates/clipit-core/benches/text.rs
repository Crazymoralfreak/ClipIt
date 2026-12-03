//! What the core does with a text, measured: transformations, snippets,
//! the fuzzy match and the reading of rich formats.
//!
//! ```text
//! cargo bench -p clipit-core
//! ```

use std::collections::BTreeMap;
use std::hint::black_box;

use clipit_core::formats::{cf_html, csv, html, rtf};
use clipit_core::fuzzy::Matcher;
use clipit_core::template::{self, Context, Moment};
use clipit_core::{apply_chain, Transform};
use criterion::{criterion_group, criterion_main, Criterion};

/// A page of prose: what a long copy looks like.
fn prose() -> String {
    "The quick brown fox jumps over the lazy dog. Съешь ещё этих мягких булок, да выпей чаю.  \n"
        .repeat(200)
}

fn transforms(c: &mut Criterion) {
    let text = prose();
    let mut group = c.benchmark_group("transform");
    for transform in [
        Transform::Upper,
        Transform::Title,
        Transform::Snake,
        Transform::TrimLines,
        Transform::CollapseSpace,
        Transform::Base64Encode,
        Transform::UrlEncode,
    ] {
        group.bench_function(transform.name(), |b| {
            b.iter(|| transform.apply(black_box(&text)).unwrap());
        });
    }

    let encoded = Transform::Base64Encode.apply(&text).unwrap();
    group.bench_function("base64Decode", |b| {
        b.iter(|| Transform::Base64Decode.apply(black_box(&encoded)).unwrap());
    });

    let json = format!(
        "[{}]",
        (0..500)
            .map(|index| format!(r#"{{"id":{index},"name":"entry {index}","tags":["a","b"]}}"#))
            .collect::<Vec<_>>()
            .join(",")
    );
    group.bench_function("jsonPretty", |b| {
        b.iter(|| Transform::JsonPretty.apply(black_box(&json)).unwrap());
    });

    let replace = Transform::RegexReplace {
        pattern: r"(\w+)@(\w+)\.com".to_owned(),
        replacement: "$2: $1".to_owned(),
    };
    let addresses = "write to anna@example.com or to boris@example.com today\n".repeat(200);
    group.bench_function("regexReplace", |b| {
        b.iter(|| replace.apply(black_box(&addresses)).unwrap());
    });

    let chain = [
        Transform::TrimLines,
        Transform::CollapseSpace,
        Transform::Lower,
    ];
    group.bench_function("chain of three", |b| {
        b.iter(|| apply_chain(black_box(&text), &chain).unwrap());
    });
    group.finish();
}

fn templates(c: &mut Criterion) {
    let body = "Dear {name=colleague},\n\nthe report of {date:%d.%m.%Y} is attached: {clipboard}\n\
                Reference {uuid}, sent at {time}.\n\n{cursor}\n\nRegards, {signature}\n"
        .repeat(20);
    let context = Context {
        now: Moment {
            year: 2026,
            month: 12,
            day: 3,
            hour: 20,
            minute: 30,
            second: 0,
        },
        clipboard: "https://example.com/report.pdf".to_owned(),
        uuid: "5f0c1e5e-7c58-4d0b-9c39-0d1f4a7b2c11".to_owned(),
        values: BTreeMap::from([
            ("name".to_owned(), "Anna".to_owned()),
            ("signature".to_owned(), "Boris".to_owned()),
        ]),
    };

    let mut group = c.benchmark_group("template");
    group.bench_function("parse", |b| {
        b.iter(|| template::parse(black_box(&body)));
    });
    group.bench_function("variables", |b| {
        b.iter(|| template::variables(black_box(&body)));
    });
    group.bench_function("render", |b| {
        b.iter(|| template::render(black_box(&body), &context));
    });
    group.finish();
}

fn fuzzy(c: &mut Criterion) {
    let lines: Vec<String> = (0..2000)
        .map(|index| format!("Invoice {index} for the github repository of project {index}"))
        .collect();
    let mut group = c.benchmark_group("fuzzy");
    for query in ["gthb", "inv proj 19", "накладная"] {
        let matcher = Matcher::new(query);
        group.bench_function(query, |b| {
            b.iter(|| {
                lines
                    .iter()
                    .filter_map(|line| matcher.score(black_box(line)))
                    .count()
            });
        });
    }
    group.finish();
}

fn formats(c: &mut Criterion) {
    let fragment = "<p>Some <b>bold</b> and <i>italic</i> text with a <a href=\"https://example.com\">link</a>.</p>\n\
                    <ul><li>one</li><li>two &amp; three</li></ul>\n"
        .repeat(100);
    let wrapped = cf_html::wrap(&fragment);
    let rich = format!(
        "{{\\rtf1\\ansi\\deff0 {}}}",
        "{\\b Bold} and plain text with a line break\\par ".repeat(200)
    );
    let table = "name,note,amount\n\"Anna, B.\",\"said \"\"hello\"\"\",12.5\n".repeat(500);

    let mut group = c.benchmark_group("formats");
    group.bench_function("CF_HTML fragment", |b| {
        b.iter(|| cf_html::fragment(black_box(wrapped.as_bytes())));
    });
    group.bench_function("HTML to text", |b| {
        b.iter(|| html::to_text(black_box(&fragment)));
    });
    group.bench_function("HTML to Markdown", |b| {
        b.iter(|| html::to_markdown(black_box(&fragment)));
    });
    group.bench_function("RTF to text", |b| {
        b.iter(|| rtf::to_text(black_box(rich.as_bytes())));
    });
    group.bench_function("CSV", |b| {
        b.iter(|| csv::parse(black_box(&table)));
    });
    group.finish();
}

criterion_group!(benches, transforms, templates, fuzzy, formats);
criterion_main!(benches);
