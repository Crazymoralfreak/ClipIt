//! The main window. It does not exist while ClipIt sits in the tray: it is
//! created when it is asked for and let go when it is closed, so the web view
//! holds no memory in between.
//!
//! The overlay is the other window: a small list at hand. It is made hidden
//! at the start and kept, so the shortcut shows it at once. It loads a page
//! of its own, much lighter than the one of the main window.
//!
//! The size and place the user chose are stored in the settings and put back
//! the next time the window opens.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, PhysicalPosition, WebviewUrl,
    WebviewWindow, WebviewWindowBuilder,
};

use clipit_engine::settings::{MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH};

use crate::app::{with_core, Core};

pub const MAIN: &str = "main";
pub const OVERLAY: &str = "overlay";

const TITLE: &str = "ClipIt";
/// The page of the overlay: a bundle of its own beside the main one.
const OVERLAY_PAGE: &str = "overlay.html";
/// The size of a window nobody has resized yet, in logical pixels.
const DEFAULT_WIDTH: f64 = 1080.0;
const DEFAULT_HEIGHT: f64 = 700.0;
const OVERLAY_WIDTH: f64 = 480.0;
const OVERLAY_HEIGHT: f64 = 560.0;
/// A drag reports many sizes; the settings are written once it has settled.
const SAVE_PAUSE: Duration = Duration::from_millis(400);

static LAST_SAVE: AtomicU64 = AtomicU64::new(0);
static SAVE_WAITING: AtomicBool = AtomicBool::new(false);

/// The main window, created when it is not there.
fn main_window(app: &AppHandle) -> Option<WebviewWindow> {
    if let Some(window) = app.get_webview_window(MAIN) {
        return Some(window);
    }
    match create(app) {
        Ok(window) => Some(window),
        Err(error) => {
            // Two requests at once: the other one made the window.
            let existing = app.get_webview_window(MAIN);
            if existing.is_none() {
                tracing::error!("the main window could not be created: {error}");
            }
            existing
        }
    }
}

/// Brings the main window to the front, creating it when it is not there.
pub fn show_main(app: &AppHandle) {
    let Some(window) = main_window(app) else {
        return;
    };
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
}

/// Whether the windows are to be kept out of screenshots and recordings.
fn protected(app: &AppHandle) -> bool {
    app.try_state::<Arc<Core>>()
        .is_some_and(|core| core.engine.settings().screen_protection)
}

/// Keeps the windows of ClipIt out of screenshots and screen recordings, or
/// lets them in again.
pub fn protect(app: &AppHandle, protected: bool) {
    for label in [MAIN, OVERLAY] {
        if let Some(window) = app.get_webview_window(label) {
            let _ = window.set_content_protected(protected);
        }
    }
}

/// Ensures the overlay window exists (created hidden at startup for fast open).
pub fn ensure_overlay(app: &AppHandle) {
    if app.get_webview_window(OVERLAY).is_some() {
        return;
    }
    match WebviewWindowBuilder::new(app, OVERLAY, WebviewUrl::App(OVERLAY_PAGE.into()))
        .title(TITLE)
        .inner_size(OVERLAY_WIDTH, OVERLAY_HEIGHT)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .decorations(false)
        .shadow(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .content_protected(protected(app))
        .visible(false)
        .build()
    {
        Ok(_) => {}
        Err(error) => tracing::error!("the overlay window could not be created: {error}"),
    }
}

/// Where the overlay goes on a screen: in the middle, a third of the way
/// down, in physical pixels. `screen` is the position and the size of the
/// screen, `scale` its pixels per logical pixel.
fn overlay_place(screen: (i32, i32, u32, u32), scale: f64) -> PhysicalPosition<i32> {
    let (left, top, width, height) = screen;
    let own_width = OVERLAY_WIDTH * scale;
    let own_height = OVERLAY_HEIGHT * scale;
    let x = f64::from(left) + ((f64::from(width) - own_width) / 2.0).max(0.0);
    let y = f64::from(top) + ((f64::from(height) - own_height) / 3.0).max(0.0);
    PhysicalPosition::new(x.round() as i32, y.round() as i32)
}

/// Shows the overlay on the screen the pointer is on, or hides it. The window
/// the user was typing in is remembered first: a chosen entry is pasted there.
pub fn toggle_overlay(app: &AppHandle) {
    ensure_overlay(app);
    let Some(window) = app.get_webview_window(OVERLAY) else {
        return;
    };
    if window.is_visible().unwrap_or(false) {
        let _ = window.hide();
        return;
    }
    with_core(app, |core| core.remember_paste_target());
    let monitor = app
        .cursor_position()
        .ok()
        .and_then(|pointer| app.monitor_from_point(pointer.x, pointer.y).ok().flatten())
        .or_else(|| window.current_monitor().ok().flatten());
    if let Some(monitor) = monitor {
        let (position, size) = (monitor.position(), monitor.size());
        let place = overlay_place(
            (position.x, position.y, size.width, size.height),
            monitor.scale_factor().max(0.1),
        );
        let _ = window.set_position(place);
    }
    let _ = window.show();
    let _ = window.set_focus();
    // The window is kept between uses: it starts every time from a clean search.
    let _ = app.emit_to(OVERLAY, "overlay:shown", ());
}

pub fn hide_overlay(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(OVERLAY) {
        let _ = window.hide();
    }
}

pub fn overlay_visible(app: &AppHandle) -> bool {
    app.get_webview_window(OVERLAY)
        .is_some_and(|window| window.is_visible().unwrap_or(false))
}

/// Whether the main window exists, shown or not.
pub fn main_exists(app: &AppHandle) -> bool {
    app.get_webview_window(MAIN).is_some()
}

/// A minimized window still reports itself as visible, so both are checked.
pub fn main_visible(app: &AppHandle) -> bool {
    app.get_webview_window(MAIN).is_some_and(|window| {
        window.is_visible().unwrap_or(false) && !window.is_minimized().unwrap_or(false)
    })
}

/// Builds the window hidden, with the size it had the last time.
fn create(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let window = WebviewWindowBuilder::new(app, MAIN, WebviewUrl::App("index.html".into()))
        .title(TITLE)
        .inner_size(DEFAULT_WIDTH, DEFAULT_HEIGHT)
        .min_inner_size(f64::from(MIN_WINDOW_WIDTH), f64::from(MIN_WINDOW_HEIGHT))
        .content_protected(protected(app))
        .visible(false)
        .build()?;
    restore(app, &window);
    Ok(window)
}

/// Writes the current size. A drag writes once it has settled; closing writes at once.
pub fn remember(window: &WebviewWindow, immediate: bool) {
    if immediate {
        save(window);
        return;
    }
    let now = millis();
    let last = LAST_SAVE.load(Ordering::Relaxed);
    if now.saturating_sub(last) >= SAVE_PAUSE.as_millis() as u64 {
        save(window);
        return;
    }
    if SAVE_WAITING.swap(true, Ordering::Relaxed) {
        return;
    }
    let app = window.app_handle().clone();
    thread::spawn(move || {
        thread::sleep(SAVE_PAUSE);
        SAVE_WAITING.store(false, Ordering::Relaxed);
        if let Some(window) = app.get_webview_window(MAIN) {
            save(&window);
        }
    });
}

/// Puts a stored size back before the window is shown.
fn restore(app: &AppHandle, window: &WebviewWindow) {
    let Some(core) = app.try_state::<Arc<Core>>() else {
        return;
    };
    let settings = core.engine.settings();
    if !settings.window_remembered {
        return;
    }
    let width = f64::from(settings.window_width.max(MIN_WINDOW_WIDTH));
    let height = f64::from(settings.window_height.max(MIN_WINDOW_HEIGHT));
    let _ = window.set_size(LogicalSize::new(width, height));
    if on_screen(window, settings.window_x, settings.window_y, width, height) {
        let _ = window.set_position(LogicalPosition::new(
            f64::from(settings.window_x),
            f64::from(settings.window_y),
        ));
    }
    if settings.window_maximized {
        let _ = window.maximize();
    }
}

fn save(window: &WebviewWindow) {
    let Some(core) = window.app_handle().try_state::<Arc<Core>>() else {
        return;
    };
    // A minimized window reports a place far off the screen.
    if window.is_minimized().unwrap_or(false) {
        return;
    }
    let scale = window.scale_factor().unwrap_or(1.0).max(0.1);
    let maximized = window.is_maximized().unwrap_or(false);
    let size = window.inner_size().ok();
    let place = window.outer_position().ok();
    LAST_SAVE.store(millis(), Ordering::Relaxed);
    let _ = core.engine.update_settings(|settings| {
        settings.window_remembered = true;
        settings.window_maximized = maximized;
        // A maximized window reports the screen size. Keep the size it had before.
        if maximized {
            return;
        }
        if let Some(size) = size {
            settings.window_width = (f64::from(size.width) / scale).round() as u32;
            settings.window_height = (f64::from(size.height) / scale).round() as u32;
        }
        if let Some(place) = place {
            settings.window_x = (f64::from(place.x) / scale).round() as i32;
            settings.window_y = (f64::from(place.y) / scale).round() as i32;
        }
    });
}

/// Whether the title bar would land on a connected screen.
fn on_screen(window: &WebviewWindow, x: i32, y: i32, width: f64, height: f64) -> bool {
    let Ok(monitors) = window.available_monitors() else {
        return true;
    };
    if monitors.is_empty() {
        return true;
    }
    let right = f64::from(x) + width;
    let bottom = f64::from(y) + height.min(80.0);
    monitors.iter().any(|monitor| {
        let scale = monitor.scale_factor().max(0.1);
        let left = f64::from(monitor.position().x) / scale;
        let top = f64::from(monitor.position().y) / scale;
        let far = left + f64::from(monitor.size().width) / scale;
        let low = top + f64::from(monitor.size().height) / scale;
        right > left + 80.0 && f64::from(x) < far - 80.0 && bottom > top && f64::from(y) < low
    })
}

fn millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| {
            u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_overlay_opens_on_the_screen_it_is_asked_for() {
        // A second screen to the left of the main one, at 150 %.
        let place = overlay_place((-2560, 0, 2560, 1440), 1.5);
        assert_eq!(place.x, -2560 + (2560 - 720) / 2);
        assert_eq!(place.y, (1440 - 840) / 3);
        // A screen smaller than the overlay: the corner stays on the screen.
        let small = overlay_place((100, 50, 300, 200), 1.0);
        assert_eq!((small.x, small.y), (100, 50));
    }
}
