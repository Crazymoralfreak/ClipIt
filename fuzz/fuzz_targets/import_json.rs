//! Import of a history from JSON: the file ClipIt exports, with formatted
//! text and pictures inside, or anything that was given its name.
#![no_main]

use clipit_engine::transfer::Format;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| clipit_fuzz::import(Format::Json, data));
