//! ClipIt core: what every other crate agrees on.
//!
//! Nothing here reads or writes anything: no files, no clipboard, no clock.
//! That keeps the crate the same on every system and lets its tests run under
//! Miri.

#![forbid(unsafe_code)]

pub mod error;

pub use crate::error::{Error, Result, CANCELLED};
