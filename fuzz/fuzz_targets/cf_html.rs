//! `HTML Format` of the Windows clipboard: the header with its offsets, the
//! marks of the fragment, and the markup itself on its way to text and to
//! Markdown.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| clipit_fuzz::clipboard_html(data));
