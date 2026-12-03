//! The classifier: what a copy is (a link, an address, a colour, a path,
//! code) and whether it is a secret (a token, a card, a tax or insurance
//! number, a passport, a password).
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| clipit_fuzz::classifier(data));
