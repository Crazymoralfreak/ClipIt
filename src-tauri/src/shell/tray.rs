//! The tray icon and its menu: open the window, the ten latest entries (a
//! click puts one back on the clipboard), pause the recording, empty the
//! clipboard, quit. On macOS it is the icon in the menu bar.

use tauri::image::Image;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Wry};

use clipit_core::{ContentKind, Entry};

use super::text::text;
use super::window;

const TRAY_ID: &str = "main";

pub const OPEN: &str = "open";
pub const PAUSE: &str = "pause";
pub const CLEAR: &str = "clear";
pub const QUIT: &str = "quit";
/// The id of the item of an entry is this and the number of the entry.
const ENTRY: &str = "entry:";

/// How many of the latest entries the menu shows.
pub const ENTRIES: u32 = 10;
/// How many characters of an entry fit into a line of the menu.
const LABEL_CHARS: usize = 48;

/// The letter alone, in black: macOS colours it for a light or a dark menu bar.
const TEMPLATE_ICON: &[u8] = include_bytes!("../../icons/tray-template.png");

/// What the menu is built of.
#[derive(Clone, Debug, Default)]
pub struct Content {
    pub lang: String,
    /// The latest entries, the latest first.
    pub entries: Vec<Entry>,
    /// The recording of the clipboard is paused.
    pub paused: bool,
}

/// The entry an item of the menu stands for.
pub fn entry_of(id: &str) -> Option<i64> {
    id.strip_prefix(ENTRY)?.parse().ok()
}

/// One line of the menu for an entry: its first characters on one line.
fn label(lang: &str, entry: &Entry) -> String {
    if entry.kind == ContentKind::Image {
        return text(lang, "native.tray.image", &[("size", &entry.preview)]);
    }
    let line = entry
        .preview
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let mut label: String = line.chars().take(LABEL_CHARS).collect();
    if line.chars().count() > LABEL_CHARS {
        label.push('…');
    }
    // An ampersand marks the letter of a shortcut in a menu of Windows.
    label.replace('&', "&&")
}

fn build_menu(app: &AppHandle, content: &Content) -> tauri::Result<Menu<Wry>> {
    let lang = content.lang.as_str();
    let item =
        |id: &str, key: &str| MenuItem::with_id(app, id, text(lang, key, &[]), true, None::<&str>);
    let menu = Menu::new(app)?;
    menu.append(&item(OPEN, "native.tray.open")?)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    if content.entries.is_empty() {
        menu.append(&MenuItem::new(
            app,
            text(lang, "native.tray.empty", &[]),
            false,
            None::<&str>,
        )?)?;
    }
    for entry in &content.entries {
        menu.append(&MenuItem::with_id(
            app,
            format!("{ENTRY}{}", entry.id),
            label(lang, entry),
            true,
            None::<&str>,
        )?)?;
    }
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&CheckMenuItem::with_id(
        app,
        PAUSE,
        text(lang, "native.tray.pause", &[]),
        true,
        content.paused,
        None::<&str>,
    )?)?;
    menu.append(&item(CLEAR, "native.tray.clear")?)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&item(QUIT, "native.tray.quit")?)?;
    Ok(menu)
}

/// Creates the icon. `on_menu` gets the id of the chosen item.
pub fn create(
    app: &AppHandle,
    content: &Content,
    on_menu: impl Fn(&AppHandle, &str) + Send + Sync + 'static,
) -> tauri::Result<()> {
    // An icon of the menu bar opens its menu with either button; in the tray
    // of Windows the left button opens the window.
    let menu_bar = cfg!(target_os = "macos");
    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("ClipIt")
        .menu(&build_menu(app, content)?)
        .show_menu_on_left_click(menu_bar)
        .on_menu_event(move |app, event| on_menu(app, event.id().as_ref()))
        .on_tray_icon_event(move |tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                if !menu_bar {
                    window::show_main(tray.app_handle());
                }
            }
        });
    if menu_bar {
        builder = builder.icon_templated(Image::from_bytes(TEMPLATE_ICON)?);
    } else if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

/// Rebuilds the menu. Safe to call from any thread: the work is posted to
/// the main one.
pub fn set_menu(app: &AppHandle, content: Content) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let (Some(tray), Ok(menu)) = (handle.tray_by_id(TRAY_ID), build_menu(&handle, &content))
        {
            let _ = tray.set_menu(Some(menu));
        }
    });
}

#[cfg(test)]
mod tests {
    use clipit_core::SecretKind;

    use super::*;

    fn entry(kind: ContentKind, preview: &str) -> Entry {
        Entry {
            id: 7,
            kind,
            text: String::new(),
            preview: preview.to_owned(),
            hash: String::new(),
            source_app: String::new(),
            language: String::new(),
            pinned: false,
            secret: SecretKind::None,
            masked: false,
            uses: 0,
            size_bytes: 0,
            created_at: 0,
            used_at: 0,
            image_path: None,
            rich: false,
            tags: Vec::new(),
        }
    }

    #[test]
    fn an_entry_is_one_short_line_of_the_menu() {
        assert_eq!(
            label(
                "en",
                &entry(ContentKind::Text, "first line\n\tsecond  line")
            ),
            "first line second line"
        );
        let long = label("en", &entry(ContentKind::Text, &"word ".repeat(40)));
        assert_eq!(long.chars().count(), LABEL_CHARS + 1);
        assert!(long.ends_with('…'));
        assert_eq!(
            label(
                "en",
                &entry(ContentKind::Link, "https://a.example/?a=1&b=2")
            ),
            "https://a.example/?a=1&&b=2"
        );
        let picture = label("en", &entry(ContentKind::Image, "640×480"));
        assert!(picture.contains("640×480") && picture != "640×480");
    }

    #[test]
    fn an_item_of_the_menu_names_its_entry() {
        assert_eq!(entry_of("entry:42"), Some(42));
        assert_eq!(entry_of("entry:-3"), Some(-3));
        assert_eq!(entry_of("entry:"), None);
        assert_eq!(entry_of(OPEN), None);
    }
}
