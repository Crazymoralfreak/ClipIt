//! ClipIt core: what every other crate agrees on.
//!
//! Nothing here reads or writes anything: no files, no clipboard, no clock.
//! That keeps the crate the same on every system and lets its tests run under
//! Miri.

#![forbid(unsafe_code)]

pub mod entry;
pub mod error;
pub mod formats;
pub mod fuzzy;
pub mod hotkey;
pub mod model;
pub mod template;
pub mod transform;

pub use crate::entry::{
    hash_bytes, hash_text, preview_of, ContentKind, Entry, NewEntry, SecretKind, PREVIEW_CHARS,
};
pub use crate::error::{Error, Result, CANCELLED};
pub use crate::model::{
    tag_name, Action, AuditEvent, AuditKind, NewAuditEvent, PasteAs, Script, SearchMode, Snippet,
    Sort, Step, Tag,
};
pub use crate::transform::{apply_chain, Transform};
