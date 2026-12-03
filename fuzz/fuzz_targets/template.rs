//! Snippet templates: the variables in braces, their formats and defaults,
//! and the braces that are not variables at all.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| clipit_fuzz::template(data));
