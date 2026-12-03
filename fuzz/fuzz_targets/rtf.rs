//! `Rich Text Format`: groups, control words, code pages and Unicode
//! escapes on their way to plain text.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| clipit_fuzz::rich_text(data));
