//! Entries of the history in the search of macOS (Spotlight).
//!
//! On macOS a program hands its items to the system index and the system
//! opens the program with the identifier of the item the user chose. Other
//! systems have no such index for programs: there the functions do nothing
//! and [`available`] says so.

use clipit_core::Result;

/// One entry as the system search shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// The identifier ClipIt gets back when the user opens the item.
    pub id: String,
    pub title: String,
    /// The text the search looks through.
    pub text: String,
}

/// The name of the index, so that everything ClipIt put there can be removed at once.
pub const DOMAIN: &str = "com.crazymoralfreak.clipit.history";

/// Whether this system has an index a program can add its items to.
pub fn available() -> bool {
    cfg!(target_os = "macos")
}

/// Adds items to the index or replaces those with the same identifier.
pub fn index(items: &[Item]) -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        crate::macos::spotlight::index(items)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = items;
        Ok(())
    }
}

/// Removes items from the index by their identifiers.
pub fn remove(ids: &[String]) -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        crate::macos::spotlight::remove(ids)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = ids;
        Ok(())
    }
}

/// Removes everything ClipIt put into the index.
pub fn clear() -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        crate::macos::spotlight::clear()
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(())
    }
}

#[cfg(all(test, not(target_os = "macos")))]
mod tests {
    use super::*;

    #[test]
    fn a_system_without_an_index_takes_the_calls_and_does_nothing() {
        assert!(!available());
        assert!(index(&[Item {
            id: String::from("1"),
            title: String::from("t"),
            text: String::from("x"),
        }])
        .is_ok());
        assert!(remove(&[String::from("1")]).is_ok());
        assert!(clear().is_ok());
    }
}
