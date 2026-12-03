//! `CF_DIB`: a bitmap without a file header, as a screenshot or a picture
//! copied from a program lies on the clipboard.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| clipit_fuzz::bitmap(data));
