//! How long it takes to tell what a copy is and whether it is a secret.
//! Every copy goes through this before it is stored.
//!
//! ```text
//! cargo bench -p clipit-classifier
//! ```

use std::hint::black_box;

use clipit_classifier::{classify_text, classify_text_with, detect_kind, detect_secret, Options};
use criterion::{criterion_group, criterion_main, Criterion};

/// One sample of every kind of copy, with the name it is reported under.
fn samples() -> Vec<(&'static str, String)> {
    vec![
        ("word", "invoice".to_owned()),
        (
            "sentence",
            "Please send the report before Friday, thank you.".to_owned(),
        ),
        (
            "link",
            "https://github.com/Crazymoralfreak/ClipIt/releases/latest?tab=readme#install"
                .to_owned(),
        ),
        ("email", "anna.petrova@example.com".to_owned()),
        ("colour", "#0f8a6c".to_owned()),
        (
            "path",
            r"C:\Users\anna\Documents\Reports\2026\december.xlsx".to_owned(),
        ),
        (
            "code",
            "fn main() {\n    let total: u64 = (1..=10).sum();\n    println!(\"{total}\");\n}\n"
                .repeat(20),
        ),
        (
            "json",
            r#"{"id": 7, "name": "entry", "tags": ["a", "b"], "nested": {"ok": true}}"#.repeat(20),
        ),
        (
            "token",
            "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U"
                .to_owned(),
        ),
        ("card", "4111 1111 1111 1111".to_owned()),
        ("password-like", "q7!Rk2#mZp9$Lw4x".to_owned()),
        (
            "long prose",
            "The quick brown fox jumps over the lazy dog. Съешь ещё этих мягких булок. ".repeat(400),
        ),
    ]
}

fn classify(c: &mut Criterion) {
    let samples = samples();
    let mut group = c.benchmark_group("classify");
    for (name, text) in &samples {
        group.bench_function(*name, |b| {
            b.iter(|| classify_text(black_box(text)));
        });
    }
    group.finish();
}

fn parts(c: &mut Criterion) {
    let samples = samples();
    let mut group = c.benchmark_group("parts");
    group.bench_function("kind of every sample", |b| {
        b.iter(|| {
            for (_, text) in &samples {
                black_box(detect_kind(black_box(text)));
            }
        });
    });
    group.bench_function("secret in every sample", |b| {
        b.iter(|| {
            for (_, text) in &samples {
                black_box(detect_secret(black_box(text)));
            }
        });
    });
    let everything = Options { passport: true };
    group.bench_function("every sample, passports looked for", |b| {
        b.iter(|| {
            for (_, text) in &samples {
                black_box(classify_text_with(black_box(text), everything));
            }
        });
    });
    group.finish();
}

criterion_group!(benches, classify, parts);
criterion_main!(benches);
