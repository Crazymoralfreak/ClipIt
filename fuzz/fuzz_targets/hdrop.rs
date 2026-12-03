//! `CF_HDROP`: the list of files a file manager copies, in either of its
//! two encodings.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| clipit_fuzz::file_list(data));
