//! Addresses of ClipIt: `clipit://entry/<number>` opens an entry in the main
//! window. The search of the system leads to entries through them.
//!
//! On Windows the address reaches ClipIt as an argument of a new copy, which
//! hands it to the running one. For that the kind of address is written
//! into the registry of the user while the search of the system is on, and
//! removed when it is turned off. On macOS the kind of address is declared
//! in `Info.plist` and the system delivers it as an event.

use clipit_core::Result;
use clipit_engine::os_search;

/// The entry an argument of the command line asks to open.
pub fn entry_in(arguments: &[String]) -> Option<i64> {
    arguments
        .iter()
        .skip(1)
        .find_map(|argument| os_search::entry_of_link(argument))
}

#[cfg(windows)]
mod registry {
    use std::env;
    use std::io;
    use std::path::Path;

    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    /// Where the user's own kinds of addresses are kept.
    const CLASSES: &str = r"Software\Classes";
    const SCHEME: &str = "clipit";
    const COMMAND: &str = r"shell\open\command";

    /// What the system runs for an address: this program with the address.
    pub fn command(program: &Path) -> String {
        format!("\"{}\" \"%1\"", program.display())
    }

    fn written(classes: &RegKey) -> Option<String> {
        classes
            .open_subkey(format!(r"{SCHEME}\{COMMAND}"))
            .and_then(|key| key.get_value::<String, _>(""))
            .ok()
    }

    /// Makes the addresses of ClipIt open this copy of it.
    pub fn register_in(classes_path: &str, program: &Path) -> io::Result<()> {
        let (classes, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(classes_path)?;
        let command = command(program);
        // Written at every start; nothing is touched when it is in place.
        if written(&classes).as_deref() == Some(command.as_str()) {
            return Ok(());
        }
        let (scheme, _) = classes.create_subkey(SCHEME)?;
        scheme.set_value("", &"URL:ClipIt")?;
        scheme.set_value("URL Protocol", &"")?;
        let (open, _) = scheme.create_subkey(COMMAND)?;
        open.set_value("", &command)
    }

    /// Takes the addresses back, unless another copy of ClipIt has them.
    pub fn unregister_in(classes_path: &str, program: &Path) -> io::Result<()> {
        let Ok(classes) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(classes_path) else {
            return Ok(());
        };
        if written(&classes).as_deref() != Some(command(program).as_str()) {
            return Ok(());
        }
        classes.delete_subkey_all(SCHEME)
    }

    pub fn register() -> io::Result<()> {
        register_in(CLASSES, &env::current_exe()?)
    }

    pub fn unregister() -> io::Result<()> {
        unregister_in(CLASSES, &env::current_exe()?)
    }
}

/// Makes the system open the addresses of ClipIt with this copy, or stops
/// it doing so.
#[cfg(windows)]
pub fn set_registered(registered: bool) -> Result<()> {
    if registered {
        registry::register()?;
    } else {
        registry::unregister()?;
    }
    Ok(())
}

/// macOS learns the kind of address from the application bundle.
#[cfg(not(windows))]
pub fn set_registered(_registered: bool) -> Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_among_the_arguments_names_an_entry() {
        let arguments = |list: &[&str]| -> Vec<String> {
            list.iter().map(|argument| (*argument).to_owned()).collect()
        };
        assert_eq!(
            entry_in(&arguments(&["ClipIt.exe", "clipit://entry/42"])),
            Some(42)
        );
        assert_eq!(
            entry_in(&arguments(&[
                "ClipIt.exe",
                "--autostart",
                "clipit://entry/7/"
            ])),
            Some(7)
        );
        // The program itself is never an address, and other addresses are not ours.
        assert_eq!(entry_in(&arguments(&["clipit://entry/1"])), None);
        assert_eq!(
            entry_in(&arguments(&["ClipIt.exe", "https://entry/1"])),
            None
        );
        assert_eq!(
            entry_in(&arguments(&["ClipIt.exe", "clipit://entry/-1"])),
            None
        );
    }

    #[cfg(windows)]
    #[test]
    fn the_registry_gets_the_address_and_gives_it_back() {
        use std::path::Path;

        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;

        // A place of its own, so the test leaves the real addresses alone.
        let classes = format!(r"Software\ClipIt-test-{}\Classes", std::process::id());
        let root = format!(r"Software\ClipIt-test-{}", std::process::id());
        let program = Path::new(r"C:\Programs\Clip It\ClipIt.exe");
        let other = Path::new(r"D:\Portable\ClipIt.exe");
        let read = || {
            RegKey::predef(HKEY_CURRENT_USER)
                .open_subkey(format!(r"{classes}\clipit\shell\open\command"))
                .and_then(|key| key.get_value::<String, _>(""))
                .ok()
        };

        registry::register_in(&classes, program).unwrap();
        assert_eq!(
            read().as_deref(),
            Some(r#""C:\Programs\Clip It\ClipIt.exe" "%1""#)
        );
        let scheme = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey(format!(r"{classes}\clipit"))
            .unwrap();
        assert_eq!(scheme.get_value::<String, _>("URL Protocol").unwrap(), "");
        registry::register_in(&classes, program).unwrap();

        // Another copy does not take away what is not its own.
        registry::unregister_in(&classes, other).unwrap();
        assert!(read().is_some());
        registry::unregister_in(&classes, program).unwrap();
        assert_eq!(read(), None);
        registry::unregister_in(&classes, program).unwrap();

        RegKey::predef(HKEY_CURRENT_USER)
            .delete_subkey_all(&root)
            .unwrap();
    }
}
