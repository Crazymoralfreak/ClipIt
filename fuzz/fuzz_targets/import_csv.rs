//! Import of a history from CSV: a table of ClipIt or of another program,
//! with quoted fields, either kind of line end and columns in any order.
#![no_main]

use clipit_engine::transfer::Format;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| clipit_fuzz::import(Format::Csv, data));
