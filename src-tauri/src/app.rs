//! The application core of the window mode: owns the engine and everything
//! that lives outside the web view.
//!
//! Locks of this module are never held across a call that waits for the main
//! thread (windows, tray): the main thread may be waiting for the same lock
//! in a tray handler.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Window, WindowEvent};
use tauri_plugin_autostart::ManagerExt;
#[cfg(windows)]
use windows::Win32::Globalization::GetUserDefaultUILanguage;

use clipit_capture::{focus, Clipboard};
use clipit_core::hotkey::QUICK_SLOTS;
use clipit_core::{ContentKind, Entry, Error, PasteAs, Result, Step};
use clipit_engine::history::now_ms;
use clipit_engine::{ocr, Engine, HistoryUsage, HotkeyAction, Paths, Query, Settings, Taken};

use crate::links;
use crate::shell::hotkeys::{BindingStatus, QuickSeries, Registry};
use crate::shell::text::{error_text, known_language, text};
use crate::shell::{menu, notify, tray, window};
use crate::update::{self, Tracker};

/// Passed by the autostart entry: start in the tray, without the window.
pub const AUTOSTART_FLAG: &str = "--autostart";

/// The title of every notification.
const NAME: &str = "ClipIt";
/// A window that was just pasted into is still reading the clipboard: the
/// next paste, into another window or of another entry, gets its turn
/// after this.
const BETWEEN_PASTES: Duration = Duration::from_millis(150);
/// How often, during a series of quick pastes, the keys are looked at: the
/// series ends when the modifiers are let go.
pub const SERIES_WATCH: Duration = Duration::from_millis(10);
/// Many copies in a row rebuild the menu of the tray once.
const REFRESH_PAUSE: Duration = Duration::from_millis(600);
/// What the limits of the settings no longer have room for is removed this often.
const PURGE_EVERY: Duration = Duration::from_hours(1);
/// The first removal after the start, when nothing competes with it any more.
const FIRST_PURGE: Duration = Duration::from_mins(1);
/// A secret is looked for a moment after its time has run out.
const SECRET_MARGIN: Duration = Duration::from_millis(250);

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    pub data_dir: String,
    pub portable: bool,
    /// The copy was put in place by the installer and can update itself.
    pub installed: bool,
    /// The operating system: `windows`, `macos` or `linux`.
    pub platform: &'static str,
    pub system_language: String,
    /// Language of the interface: the setting, or the system language.
    pub language: String,
    /// The languages the system can read text on pictures in; empty when it cannot.
    pub ocr_languages: Vec<String>,
    /// The search of the system can be offered the entries.
    pub os_search: bool,
    /// ClipIt may press the paste shortcut in other programs. On macOS that
    /// needs a permission; without it an entry is only put on the clipboard.
    pub can_paste: bool,
}

/// One change of the history, told to every window so that a list moves
/// one row instead of being read again.
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Change {
    /// An entry is new or changed: it belongs where its order puts it now.
    Upsert {
        entry: Box<Entry>,
    },
    Removed {
        id: i64,
    },
    /// More changed than one row: the lists are read again.
    Reset,
}

impl Change {
    pub fn upsert(entry: Entry) -> Self {
        Self::Upsert {
            entry: Box::new(entry),
        }
    }
}

/// The gathering of several copies into one entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchState {
    pub active: bool,
    /// How many texts are gathered so far.
    pub count: usize,
}

/// What switching the gathering did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "outcome", rename_all = "camelCase")]
pub enum Batch {
    Started,
    /// The gathered texts became one entry, which is on the clipboard.
    Joined {
        count: usize,
    },
    /// Nothing was copied while the gathering was on.
    Empty,
}

/// What a paste did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pasted {
    /// How many windows got the entry.
    pub windows: u32,
    /// ClipIt may not paste on this system yet: the entry is on the
    /// clipboard for a paste by hand.
    pub copy_only: bool,
}

/// Work for the thread that keeps things in order behind the interface.
enum Chore {
    /// The history changed: the tray and the search of the system follow.
    Changed,
    /// A secret with this number is kept in memory and will run out.
    Secret(i64),
}

pub struct Core {
    app: AppHandle,
    pub engine: Arc<Engine>,
    pub updates: Tracker,
    /// System clipboard watcher; kept alive for the whole process.
    pub clipboard: Arc<dyn Clipboard>,
    pub hotkeys: Registry,
    /// The window the user was typing in when the overlay opened: an entry
    /// chosen in the overlay is pasted there.
    paste_target: Mutex<Option<focus::Target>>,
    /// What the digits of quick paste stand for while the modifiers are held.
    quick_series: Mutex<QuickSeries>,
    /// An entry the main window is to show as soon as it is ready.
    pending_entry: Mutex<Option<i64>>,
    /// The user was told that the history has no room; said once until a
    /// copy is kept again.
    full_told: AtomicBool,
    chores: Mutex<Sender<Chore>>,
    quitting: AtomicBool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn with_core(app: &AppHandle, action: impl FnOnce(&Arc<Core>)) {
    if let Some(core) = app.try_state::<Arc<Core>>() {
        action(core.inner());
    }
}

/// A dictionary code, English when ClipIt has no dictionary for this one.
fn dictionary(code: &str) -> &'static str {
    match code {
        "zh" => "zh",
        "de" => "de",
        "es" => "es",
        "fr" => "fr",
        "ja" => "ja",
        "ko" => "ko",
        "pl" => "pl",
        "pt" => "pt",
        "ru" => "ru",
        "tr" => "tr",
        _ => "en",
    }
}

/// Language of the system interface when ClipIt has a dictionary for it,
/// English for any other.
#[cfg(windows)]
pub fn system_language() -> &'static str {
    const PRIMARY_LANGUAGE_MASK: u16 = 0x3FF;
    // SAFETY: no preconditions.
    let language = unsafe { GetUserDefaultUILanguage() } & PRIMARY_LANGUAGE_MASK;
    // Primary language ids from WinNls.h.
    let code = match language {
        0x04 => "zh",
        0x07 => "de",
        0x0A => "es",
        0x0C => "fr",
        0x11 => "ja",
        0x12 => "ko",
        0x15 => "pl",
        0x16 => "pt",
        0x19 => "ru",
        0x1F => "tr",
        _ => "en",
    };
    dictionary(code)
}

/// Language of the system interface when ClipIt has a dictionary for it,
/// English for any other. `LANG` looks like `ru_RU.UTF-8`.
#[cfg(not(windows))]
pub fn system_language() -> &'static str {
    let raw = std::env::var("LC_ALL")
        .or_else(|_| std::env::var("LANG"))
        .unwrap_or_default();
    let code = raw.split(['_', '.', '@']).next().unwrap_or("en");
    dictionary(code)
}

/// Whether the settings differ in what decides which entries are kept.
fn keeping_differs(old: &Settings, new: &Settings) -> bool {
    new.secret_policy != old.secret_policy
        || new.secret_ttl_secs != old.secret_ttl_secs
        || new.store_weak_secrets != old.store_weak_secrets
        || new.history_max_age_days != old.history_max_age_days
        || new.history_max_entries != old.history_max_entries
        || new.history_max_mb != old.history_max_mb
        || new.history_overflow != old.history_overflow
}

impl Core {
    /// Builds the core and puts it into the app state. Called once, from `setup`.
    fn create(app: &AppHandle, engine: Arc<Engine>, clipboard: Arc<dyn Clipboard>) -> Arc<Core> {
        let (chores, work) = mpsc::channel();
        let core = Arc::new(Core {
            app: app.clone(),
            engine,
            updates: Tracker::new(),
            clipboard,
            hotkeys: Registry::default(),
            paste_target: Mutex::new(None),
            quick_series: Mutex::default(),
            pending_entry: Mutex::new(None),
            full_told: AtomicBool::new(false),
            chores: Mutex::new(chores),
            quitting: AtomicBool::new(false),
        });
        app.manage(Arc::clone(&core));
        start_housekeeping(&core, work);
        core
    }

    pub fn app(&self) -> &AppHandle {
        &self.app
    }

    pub fn paths(&self) -> &Paths {
        &self.engine.paths
    }

    pub fn lang(&self) -> String {
        let language = self.engine.settings().language;
        if known_language(&language) {
            language
        } else {
            system_language().to_owned()
        }
    }

    pub fn info(&self) -> AppInfo {
        AppInfo {
            version: self.app.package_info().version.to_string(),
            data_dir: self.paths().root.display().to_string(),
            portable: self.paths().portable,
            installed: update::installed_copy(),
            platform: std::env::consts::OS,
            system_language: system_language().to_owned(),
            language: self.lang(),
            ocr_languages: ocr::languages(),
            os_search: self.engine.os_search.available(),
            can_paste: focus::can_paste(),
        }
    }

    /// Shows a notification in the language of the interface.
    fn say(&self, key: &str, params: &[(&str, &str)]) {
        notify(&self.app, NAME, &text(&self.lang(), key, params));
    }

    fn chore(&self, chore: Chore) {
        // The thread that takes the work lives as long as the process.
        let _ = lock(&self.chores).send(chore);
    }

    /// Tells every window about a change of the history, and lets the tray
    /// and the search of the system follow it.
    pub fn changed(&self, change: Change) {
        if let Change::Upsert { entry } = &change {
            if entry.id < 0 {
                self.chore(Chore::Secret(entry.id));
            }
        }
        let _ = self.app.emit("history:changed", &change);
        self.chore(Chore::Changed);
    }

    /// Tells every window that the snippets, scripts, actions or tags changed.
    pub fn library_changed(&self, what: &str) {
        let _ = self.app.emit("library:changed", what);
    }

    /// Checks, applies and stores new settings. Returns what was stored.
    ///
    /// A shortcut another program has is refused with `hotkeyTaken` and the
    /// old shortcuts stay. Settings that would remove kept secrets are
    /// refused with `secretsWillBeRemoved` unless `confirmed`.
    pub fn set_settings(&self, mut new: Settings, confirmed: bool) -> Result<Settings> {
        let old = self.engine.settings();
        let language = new.language.trim().to_owned();
        new.language = if language.is_empty() || known_language(&language) {
            language
        } else {
            old.language.clone()
        };
        new.normalize();
        self.hotkeys.change(&self.app, &old, &new)?;
        let saved = match self.engine.set_settings(new, confirmed) {
            Ok(saved) => saved,
            Err(error) => {
                self.hotkeys.apply(&self.app, &old);
                return Err(error);
            }
        };
        if saved.autostart != old.autostart {
            let manager = self.app.autolaunch();
            let switched = if saved.autostart {
                manager.enable()
            } else {
                manager.disable()
            };
            if let Err(error) = switched {
                // The setting says what is true: the system did not take the change.
                let autostart = old.autostart;
                let kept = self
                    .engine
                    .update_settings(|settings| settings.autostart = autostart)
                    .unwrap_or_else(|_| saved.clone());
                self.settings_changed(&old, &kept);
                return Err(Error::new("autostartFailed").detail(error));
            }
        }
        self.settings_changed(&old, &saved);
        Ok(saved)
    }

    /// Makes everything outside the engine agree with new settings and
    /// tells every window about them.
    fn settings_changed(&self, old: &Settings, new: &Settings) {
        if new.language != old.language || new.incognito != old.incognito {
            self.refresh_tray();
        }
        if new.screen_protection != old.screen_protection {
            window::protect(&self.app, new.screen_protection);
        }
        if new.os_search != old.os_search {
            if let Err(error) = links::set_registered(new.os_search) {
                tracing::warn!("the addresses of ClipIt were not registered: {error}");
            }
        }
        let _ = self.app.emit("settings:changed", new);
        if new.bindings() != old.bindings() {
            let _ = self.app.emit("hotkeys:changed", self.hotkeys.status());
        }
        if keeping_differs(old, new) {
            // New limits are applied at once, not at the next copy.
            if let Err(error) = self.engine.history.purge(new, now_ms()) {
                tracing::warn!("the history was not trimmed: {error}");
            }
            self.changed(Change::Reset);
        }
    }

    /// A copy found no room in the history: every window shows it, and the
    /// user is told once, not at every copy.
    fn no_room(&self) {
        let _ = self.app.emit("history:full", ());
        if !self.full_told.swap(true, Ordering::SeqCst) {
            self.say("native.notify.historyFull", &[]);
        }
    }

    /// How much the history holds and whether a new copy has room in it.
    pub fn history_usage(&self) -> Result<HistoryUsage> {
        self.engine.history.usage(&self.engine.settings())
    }

    /// Takes in the settings another process saved: the command line pauses
    /// the capture or changes a limit while the window is running.
    fn follow_outside_settings(&self) {
        let old = self.engine.settings();
        if !self.engine.refresh_settings() {
            return;
        }
        let new = self.engine.settings();
        if new.bindings() != old.bindings() {
            self.hotkeys.apply(&self.app, &new);
        }
        self.settings_changed(&old, &new);
    }

    /// Asks the system for every shortcut of the settings and tells the
    /// user about the ones another program has.
    fn register_hotkeys(&self) {
        let statuses = self.hotkeys.apply(&self.app, &self.engine.settings());
        let _ = self.app.emit("hotkeys:changed", &statuses);
        let taken: Vec<&BindingStatus> = statuses
            .iter()
            .filter(|status| !status.registered)
            .collect();
        if let Some(first) = taken.first() {
            self.say("native.notify.hotkeyTaken", &[("keys", &first.keys)]);
        }
    }

    /// Turns the recording of the clipboard off or on and tells every window.
    pub fn set_incognito(&self, enabled: bool) -> Result<Settings> {
        let old = self.engine.settings();
        let saved = self
            .engine
            .update_settings(|settings| settings.incognito = enabled)?;
        self.settings_changed(&old, &saved);
        Ok(saved)
    }

    /// Empties the system clipboard and wipes the secrets kept in memory.
    pub fn clear_clipboard(&self) -> Result<()> {
        let settings = self.engine.settings();
        let cleared = self.engine.history.clear_clipboard(
            self.clipboard.as_ref(),
            &settings,
            settings.clear_windows_history,
        );
        // The secrets are gone whatever the clipboard answered.
        self.changed(Change::Reset);
        cleared
    }

    /// Removes everything that is not pinned.
    pub fn clear_history(&self) -> Result<u64> {
        let removed = self
            .engine
            .history
            .clear_unpinned(&self.engine.settings())?;
        self.changed(Change::Reset);
        Ok(removed)
    }

    /// Remembers the window that has the keyboard, before the overlay takes it.
    pub fn remember_paste_target(&self) {
        *lock(&self.paste_target) = focus::current();
    }

    /// Notes that an entry was given back and moves it up in every list.
    fn note_used(&self, id: i64, app: &str) {
        match self.engine.history.used(id, app, &self.engine.settings()) {
            Ok(Some(entry)) => self.changed(Change::upsert(entry)),
            Ok(None) => {}
            Err(error) => tracing::warn!("the use of an entry was not noted: {error}"),
        }
    }

    /// Puts an entry on the clipboard, in the form asked for and after the
    /// steps of an action, and moves it to the top of the history.
    pub fn copy_entry(&self, id: i64, form: PasteAs, steps: &[Step]) -> Result<()> {
        self.engine
            .history
            .payload_with(id, form, steps)?
            .write(self.clipboard.as_ref())?;
        // ClipIt's own writes are not captured, so the entry is moved up here.
        self.note_used(id, "");
        Ok(())
    }

    /// Gives the keyboard to each window in turn and presses the paste
    /// shortcut in it. Returns the programs that got the paste. The overlay
    /// is put away once the first window has the keyboard: the system lets
    /// only the program in front choose who comes next.
    fn paste_into(&self, targets: &[focus::Target]) -> Result<Vec<String>> {
        let mut programs = Vec::new();
        for (index, target) in targets.iter().enumerate() {
            let front = focus::activate(*target);
            if index == 0 {
                window::hide_overlay(&self.app);
            }
            if !front {
                continue;
            }
            focus::send_paste()?;
            programs.push(focus::app_name(*target));
            if index + 1 < targets.len() {
                thread::sleep(BETWEEN_PASTES);
            }
        }
        window::hide_overlay(&self.app);
        Ok(programs)
    }

    /// Pastes an entry. Without `targets` it goes where the user was typing
    /// before the overlay opened; with them, into each of the windows in
    /// turn. When no window takes it, or ClipIt may not paste on this
    /// system yet, the entry stays on the clipboard for a paste by hand.
    pub fn paste_entry(
        &self,
        id: i64,
        form: PasteAs,
        steps: &[Step],
        targets: Option<Vec<focus::Target>>,
    ) -> Result<Pasted> {
        self.engine
            .history
            .payload_with(id, form, steps)?
            .write(self.clipboard.as_ref())?;
        let targets =
            targets.unwrap_or_else(|| lock(&self.paste_target).take().into_iter().collect());
        let copy_only = !focus::can_paste();
        let programs = if copy_only {
            window::hide_overlay(&self.app);
            Vec::new()
        } else {
            self.paste_into(&targets)?
        };
        if programs.is_empty() {
            self.note_used(id, "");
        }
        for program in &programs {
            self.note_used(id, program);
        }
        Ok(Pasted {
            windows: programs.len() as u32,
            copy_only,
        })
    }

    /// Pastes a text ClipIt made itself (a filled-in snippet) where the
    /// user was typing before the overlay opened, and moves the cursor
    /// `cursor_back` characters back from its end.
    pub fn paste_text(&self, text: &str, cursor_back: Option<usize>) -> Result<Pasted> {
        self.clipboard.write_text(text)?;
        let targets: Vec<focus::Target> = lock(&self.paste_target).take().into_iter().collect();
        let copy_only = !focus::can_paste();
        let programs = if copy_only {
            window::hide_overlay(&self.app);
            Vec::new()
        } else {
            self.paste_into(&targets)?
        };
        if let (false, Some(back)) = (programs.is_empty(), cursor_back) {
            focus::send_cursor_back(back)?;
        }
        Ok(Pasted {
            windows: programs.len() as u32,
            copy_only,
        })
    }

    /// Pastes an entry into the window that has the keyboard right now: a
    /// shortcut was pressed there. The shortcuts are handled one at a time,
    /// and the next one waits here until the window has read the clipboard:
    /// the user may press them one after another without letting go of the
    /// modifiers.
    fn paste_here(&self, id: i64, form: PasteAs) -> Result<()> {
        self.engine
            .history
            .payload(id, form)?
            .write(self.clipboard.as_ref())?;
        if !focus::can_paste() {
            self.note_used(id, "");
            self.say("native.notify.copyOnly", &[]);
            return Ok(());
        }
        let program = focus::current().map_or_default(focus::app_name);
        focus::send_paste()?;
        self.note_used(id, &program);
        // The keys are followed meanwhile: the user may let go of them now.
        let rested = Instant::now() + BETWEEN_PASTES;
        while Instant::now() < rested {
            thread::sleep(SERIES_WATCH);
            self.quick_series_goes_on();
        }
        Ok(())
    }

    /// Pastes the entry in this row of the list, counted from one. While
    /// the user keeps the modifiers held, the rows are the ones of the first
    /// press: the entries that were pasted since do not move the others.
    fn quick_paste(&self, slot: u8) -> Result<()> {
        let entry = lock(&self.quick_series).entry(slot, || {
            let page = self.engine.history.list(&Query {
                limit: u32::from(QUICK_SLOTS),
                ..Query::default()
            })?;
            Ok(page.entries.iter().map(|entry| entry.id).collect())
        })?;
        if let Some(id) = entry {
            return self.paste_here(id, PasteAs::Original);
        }
        self.say("native.notify.noEntry", &[("slot", &slot.to_string())]);
        Ok(())
    }

    /// Ends the series of quick pastes once the user has let go of the
    /// modifiers. Tells whether a series goes on.
    pub fn quick_series_goes_on(&self) -> bool {
        lock(&self.quick_series).follow(focus::modifier_held)
    }

    /// Pastes the entry that was copied or used last as text without formatting.
    fn paste_latest_plain(&self) -> Result<()> {
        match self.engine.history.latest()? {
            Some(entry) if entry.kind == ContentKind::Image => Err(Error::new("notText")),
            Some(entry) => self.paste_here(entry.id, PasteAs::Plain),
            None => {
                self.say("native.notify.nothingToPaste", &[]);
                Ok(())
            }
        }
    }

    pub fn batch_state(&self) -> BatchState {
        let count = self.engine.history.batch_count();
        BatchState {
            active: count.is_some(),
            count: count.unwrap_or(0),
        }
    }

    fn batch_changed(&self) {
        let _ = self.app.emit("batch:changed", self.batch_state());
    }

    /// Starts the gathering of several copies into one entry, or ends it:
    /// the gathered texts become one entry, which is put on the clipboard.
    pub fn toggle_batch(&self) -> Result<Batch> {
        let history = &self.engine.history;
        let Some(count) = history.batch_count() else {
            history.batch_start();
            self.batch_changed();
            return Ok(Batch::Started);
        };
        let joined = history.batch_finish(&self.engine.settings());
        self.batch_changed();
        let Some(entry) = joined? else {
            return Ok(Batch::Empty);
        };
        history
            .payload(entry.id, PasteAs::Plain)?
            .write(self.clipboard.as_ref())?;
        self.changed(Change::upsert(entry));
        Ok(Batch::Joined { count })
    }

    /// Does what a global shortcut asks for. The user may be looking at
    /// another program: what was done, or why not, is told in a notification.
    pub fn run(&self, action: HotkeyAction) {
        let done = match action {
            HotkeyAction::Overlay => {
                window::toggle_overlay(&self.app);
                Ok(())
            }
            HotkeyAction::QuickPaste(slot) => self.quick_paste(slot),
            HotkeyAction::ClearClipboard => self
                .clear_clipboard()
                .map(|()| self.say("native.notify.clipboardCleared", &[])),
            HotkeyAction::PastePlain => self.paste_latest_plain(),
            HotkeyAction::Incognito => {
                let enabled = !self.engine.settings().incognito;
                self.set_incognito(enabled).map(|_| {
                    let key = if enabled {
                        "native.notify.incognitoOn"
                    } else {
                        "native.notify.incognitoOff"
                    };
                    self.say(key, &[]);
                })
            }
            HotkeyAction::Batch => self.toggle_batch().map(|batch| match batch {
                Batch::Started => self.say("native.notify.batchStarted", &[]),
                Batch::Joined { count } => {
                    self.say(
                        "native.notify.batchJoined",
                        &[("count", &count.to_string())],
                    );
                }
                Batch::Empty => self.say("native.notify.batchEmpty", &[]),
            }),
            HotkeyAction::OpenMain => {
                window::hide_overlay(&self.app);
                window::show_main(&self.app);
                Ok(())
            }
        };
        if let Err(error) = done {
            tracing::warn!("the shortcut of {action:?} failed: {error}");
            notify(&self.app, NAME, &error_text(&self.lang(), &error));
        }
    }

    /// Brings the main window to the front with this entry shown in it.
    pub fn open_entry(&self, id: i64) {
        *lock(&self.pending_entry) = Some(id);
        window::hide_overlay(&self.app);
        window::show_main(&self.app);
        // A window that is there already learns about the entry from the
        // event; one that is being made asks when it is ready. Both take
        // the entry from the same place, so it is opened once.
        let _ = self.app.emit_to(window::MAIN, "entry:open", ());
    }

    /// The entry the main window was asked to show, handed over once.
    pub fn take_pending_entry(&self) -> Option<i64> {
        lock(&self.pending_entry).take()
    }

    fn tray_content(&self) -> tray::Content {
        let entries = self
            .engine
            .history
            .recent(tray::ENTRIES)
            .unwrap_or_else(|error| {
                tracing::warn!("the latest entries could not be read: {error}");
                Vec::new()
            });
        tray::Content {
            lang: self.lang(),
            entries,
            paused: self.engine.settings().incognito,
        }
    }

    /// Shows the menus outside the window as they are now: in the language
    /// of the interface, with the latest entries.
    pub fn refresh_tray(&self) {
        tray::set_menu(&self.app, self.tray_content());
        if cfg!(target_os = "macos") {
            menu::set(&self.app, self.lang());
        }
    }

    pub fn is_quitting(&self) -> bool {
        self.quitting.load(Ordering::SeqCst)
    }

    /// Ends the process. The work goes to another thread: the caller may be a
    /// handler of the main thread, which the exit itself needs.
    pub fn quit(self: &Arc<Self>) {
        if self.quitting.swap(true, Ordering::SeqCst) {
            return;
        }
        let core = Arc::clone(self);
        thread::spawn(move || core.app.exit(0));
    }
}

/// Runs `work` on a thread of its own, named for the logs.
fn background(name: &str, work: impl FnOnce() + Send + 'static) {
    if let Err(error) = thread::Builder::new().name(name.to_owned()).spawn(work) {
        tracing::warn!("the thread {name} was not started: {error}");
    }
}

/// Creates the core and the tray icon, and shows the main window unless
/// started by the autostart entry.
pub fn setup(
    app: &AppHandle,
    engine: Arc<Engine>,
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let clipboard: Arc<dyn Clipboard> = match clipit_capture::system() {
        Ok(clipboard) => Arc::from(clipboard),
        Err(error) => {
            tracing::warn!("clipboard watcher unavailable: {error}");
            Arc::new(clipit_capture::MockClipboard::new())
        }
    };
    let core = Core::create(app, engine, clipboard);
    tracing::info!(version = %app.package_info().version, "ClipIt started");
    tray::create(app, &core.tray_content(), tray_menu)?;
    if cfg!(target_os = "macos") {
        menu::set(app, core.lang());
    }
    start_clipboard_watch(&core);
    window::ensure_overlay(app);
    // The system answers about shortcuts through this thread, which is busy
    // with the start: the asking waits on another one.
    let registering = Arc::clone(&core);
    background("clipit-hotkeys", move || registering.register_hotkeys());

    let settings = core.engine.settings();
    if settings.os_search {
        // The program may have been moved since the addresses were written.
        if let Err(error) = links::set_registered(true) {
            tracing::warn!("the addresses of ClipIt were not registered: {error}");
        }
    }
    let arguments: Vec<String> = std::env::args().collect();
    if let Some(entry) = links::entry_in(&arguments) {
        core.open_entry(entry);
    } else if !arguments.iter().any(|argument| argument == AUTOSTART_FLAG)
        && !settings.start_minimized
    {
        window::show_main(app);
    }
    update::check_at_startup(&core);
    Ok(())
}

/// Watches the system clipboard and stores captures in the history.
fn start_clipboard_watch(core: &Arc<Core>) {
    let core = Arc::clone(core);
    background("clipit-history", move || {
        let Ok(captures) = core.clipboard.watch() else {
            tracing::warn!("clipboard watch channel was not opened");
            return;
        };
        while let Ok(raw) = captures.recv() {
            core.follow_outside_settings();
            match core.engine.history.take(raw, &core.engine.settings()) {
                Ok(Taken::Kept(entry)) => {
                    // What was just copied is the first row: the digits of
                    // quick paste are counted anew.
                    lock(&core.quick_series).end();
                    core.full_told.store(false, Ordering::SeqCst);
                    core.changed(Change::Upsert { entry });
                    if core.engine.history.batch_count().is_some() {
                        core.batch_changed();
                    }
                }
                Ok(Taken::Skipped) => {}
                Ok(Taken::NoRoom) => core.no_room(),
                Err(error) => tracing::warn!("clipboard ingest failed: {error}"),
            }
        }
    });
}

/// What the thread behind the interface has to do and when.
struct Schedule {
    /// When the tray and the search of the system follow the history.
    refresh: Option<Instant>,
    /// The secrets kept in memory, with the moment each is looked for.
    secrets: Vec<(Instant, i64)>,
    purge: Instant,
}

impl Schedule {
    fn new(now: Instant) -> Self {
        Self {
            refresh: None,
            secrets: Vec::new(),
            purge: now + FIRST_PURGE,
        }
    }

    /// The moment the nearest piece of work is due.
    fn next(&self) -> Instant {
        self.secrets
            .iter()
            .map(|(due, _)| *due)
            .chain(self.refresh)
            .fold(self.purge, Instant::min)
    }

    fn take(&mut self, chore: Chore, now: Instant, secret_life: Duration) {
        match chore {
            // Many changes in a row are followed once, soon after the first.
            Chore::Changed => {
                self.refresh.get_or_insert(now + REFRESH_PAUSE);
            }
            // A secret copied again lives from that moment.
            Chore::Secret(id) => self.watch_secret(id, now + secret_life + SECRET_MARGIN),
        }
    }

    fn watch_secret(&mut self, id: i64, due: Instant) {
        self.secrets.retain(|(_, known)| *known != id);
        self.secrets.push((due, id));
    }

    fn refresh_due(&mut self, now: Instant) -> bool {
        let due = self.refresh.is_some_and(|at| at <= now);
        if due {
            self.refresh = None;
        }
        due
    }

    /// The secrets whose time has come, taken off the list.
    fn secrets_due(&mut self, now: Instant) -> Vec<i64> {
        let (due, waiting): (Vec<_>, Vec<_>) = std::mem::take(&mut self.secrets)
            .into_iter()
            .partition(|(at, _)| *at <= now);
        self.secrets = waiting;
        due.into_iter().map(|(_, id)| id).collect()
    }

    fn purge_due(&mut self, now: Instant) -> bool {
        let due = self.purge <= now;
        if due {
            self.purge = now + PURGE_EVERY;
        }
        due
    }
}

/// Keeps things in order behind the interface: the tray and the search of
/// the system follow the history, a secret that ran out leaves the lists,
/// and once an hour the limits of the settings are applied. The thread
/// sleeps until the nearest of these is due.
fn start_housekeeping(core: &Arc<Core>, work: Receiver<Chore>) {
    let core = Arc::clone(core);
    background("clipit-housekeeping", move || {
        let mut schedule = Schedule::new(Instant::now());
        loop {
            let wait = schedule.next().saturating_duration_since(Instant::now());
            let secret_life =
                || Duration::from_secs(u64::from(core.engine.settings().secret_ttl_secs));
            match work.recv_timeout(wait) {
                Ok(chore) => schedule.take(chore, Instant::now(), secret_life()),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            let now = Instant::now();
            for id in schedule.secrets_due(now) {
                match core.engine.history.get(id) {
                    Ok(None) => core.changed(Change::Removed { id }),
                    // Copied again in the meantime: it has more time to live.
                    Ok(Some(_)) => schedule.watch_secret(id, now + secret_life() + SECRET_MARGIN),
                    Err(error) => tracing::warn!("a secret could not be looked for: {error}"),
                }
            }
            if schedule.purge_due(now) {
                match core.engine.history.purge(&core.engine.settings(), now_ms()) {
                    Ok(0) => {}
                    Ok(_) => core.changed(Change::Reset),
                    Err(error) => tracing::warn!("the history was not trimmed: {error}"),
                }
            }
            if schedule.refresh_due(now) {
                core.refresh_tray();
                if let Err(error) = core.engine.sync_os_search() {
                    tracing::warn!("the search of the system was not updated: {error}");
                }
            }
        }
    });
}

/// A second copy was started: the running one comes to the front, with the
/// entry the copy was asked to open.
pub fn second_instance(app: &AppHandle, arguments: &[String]) {
    if let Some(entry) = links::entry_in(arguments) {
        with_core(app, |core| core.open_entry(entry));
        return;
    }
    if arguments.iter().any(|argument| argument == AUTOSTART_FLAG) {
        return;
    }
    window::show_main(app);
}

/// What only macOS sends: a click on the icon in the Dock while the window
/// is closed, and an address of ClipIt opened in another program.
#[cfg(target_os = "macos")]
pub fn mac_event(app: &AppHandle, event: &tauri::RunEvent) {
    match event {
        tauri::RunEvent::Reopen { .. } => window::show_main(app),
        tauri::RunEvent::Opened { urls } => {
            let entry = urls
                .iter()
                .find_map(|url| clipit_engine::os_search::entry_of_link(url.as_str()));
            if let Some(entry) = entry {
                with_core(app, |core| core.open_entry(entry));
            }
        }
        _ => {}
    }
}

/// An item of the tray menu, or of the menu bar of macOS, was chosen. Runs
/// on the main thread, so what touches the clipboard goes to another one.
fn tray_menu(app: &AppHandle, id: &str) {
    with_core(app, |core| {
        if id == tray::OPEN {
            window::show_main(app);
        } else if id == tray::QUIT {
            if let Some(window) = app.get_webview_window(window::MAIN) {
                window::remember(&window, true);
            }
            core.quit();
        } else if id == tray::PAUSE {
            let core = Arc::clone(core);
            background("clipit-tray", move || {
                let paused = !core.engine.settings().incognito;
                if let Err(error) = core.set_incognito(paused) {
                    tracing::warn!("the recording was not switched: {error}");
                }
            });
        } else if id == tray::CLEAR {
            let core = Arc::clone(core);
            background("clipit-tray", move || {
                if let Err(error) = core.clear_clipboard() {
                    notify(core.app(), NAME, &error_text(&core.lang(), &error));
                }
            });
        } else if let Some(entry) = tray::entry_of(id) {
            let core = Arc::clone(core);
            background("clipit-tray", move || {
                if let Err(error) = core.copy_entry(entry, PasteAs::Original, &[]) {
                    notify(core.app(), NAME, &error_text(&core.lang(), &error));
                }
            });
        }
    });
}

/// Closing the main window lets it go: ClipIt stays in the tray and the web
/// view gives its memory back. With that setting off, closing quits. A resize
/// is remembered for the next time the window opens.
pub fn window_event(closing: &Window, event: &WindowEvent) {
    if closing.label() == window::OVERLAY {
        match event {
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                let _ = closing.hide();
            }
            // The overlay is a menu: a click elsewhere puts it away.
            WindowEvent::Focused(false) => {
                let _ = closing.hide();
            }
            _ => {}
        }
        return;
    }
    if closing.label() != window::MAIN {
        return;
    }
    let app = closing.app_handle();
    match event {
        WindowEvent::CloseRequested { .. } => {
            if let Some(window) = app.get_webview_window(window::MAIN) {
                window::remember(&window, true);
            }
            with_core(app, |core| {
                if !core.engine.settings().close_to_tray {
                    core.quit();
                }
            });
        }
        WindowEvent::Resized(_)
        | WindowEvent::Moved(_)
        | WindowEvent::ScaleFactorChanged { .. } => {
            if let Some(window) = app.get_webview_window(window::MAIN) {
                window::remember(&window, false);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use clipit_engine::Overflow;

    use super::*;

    #[test]
    fn the_system_language_is_one_clipit_has_a_dictionary_for() {
        assert!(known_language(system_language()));
        assert_eq!(dictionary("ru"), "ru");
        assert_eq!(dictionary("xx"), "en");
    }

    #[test]
    fn the_work_behind_the_interface_is_done_when_it_is_due() {
        const NONE: [i64; 0] = [];
        let start = Instant::now();
        let life = Duration::from_secs(30);
        let mut schedule = Schedule::new(start);
        assert_eq!(schedule.next(), start + FIRST_PURGE);

        // Many changes in a row are followed once, soon after the first.
        schedule.take(Chore::Changed, start, life);
        schedule.take(Chore::Changed, start + Duration::from_millis(300), life);
        assert_eq!(schedule.next(), start + REFRESH_PAUSE);
        assert!(!schedule.refresh_due(start + Duration::from_millis(599)));
        assert!(schedule.refresh_due(start + REFRESH_PAUSE));
        assert!(!schedule.refresh_due(start + REFRESH_PAUSE));

        // A secret is looked for when its time has run out, and a second
        // copy of it moves that moment.
        schedule.take(Chore::Secret(-1), start, life);
        schedule.take(Chore::Secret(-2), start + Duration::from_secs(5), life);
        schedule.take(Chore::Secret(-1), start + Duration::from_secs(10), life);
        assert_eq!(
            schedule.next(),
            start + Duration::from_secs(35) + SECRET_MARGIN
        );
        assert_eq!(schedule.secrets_due(start + Duration::from_secs(34)), NONE);
        assert_eq!(schedule.secrets_due(start + Duration::from_secs(36)), [-2]);
        assert_eq!(schedule.secrets_due(start + Duration::from_secs(41)), [-1]);
        assert_eq!(schedule.secrets_due(start + Duration::from_secs(99)), NONE);

        // The limits are applied a minute after the start and then hourly.
        assert!(!schedule.purge_due(start + Duration::from_secs(59)));
        let first = start + FIRST_PURGE;
        assert!(schedule.purge_due(first));
        assert!(!schedule.purge_due(first + Duration::from_mins(59)));
        assert_eq!(schedule.next(), first + PURGE_EVERY);
        assert!(schedule.purge_due(first + PURGE_EVERY));
    }

    #[test]
    fn only_settings_that_decide_what_is_kept_reload_the_lists() {
        let old = Settings::default();
        let cosmetic = Settings {
            language: String::from("de"),
            incognito: true,
            hotkey_overlay: String::from("Ctrl+Shift+KeyV"),
            ..old.clone()
        };
        assert!(!keeping_differs(&old, &cosmetic));
        let stricter = Settings {
            history_max_entries: Some(500),
            ..old.clone()
        };
        assert!(keeping_differs(&old, &stricter));
        let weak = Settings {
            store_weak_secrets: false,
            ..old.clone()
        };
        assert!(keeping_differs(&old, &weak));
        let smaller = Settings {
            history_max_mb: Some(10),
            ..old.clone()
        };
        assert!(keeping_differs(&old, &smaller));
        let nothing_removed = Settings {
            history_overflow: Overflow::Stop,
            ..old.clone()
        };
        assert!(keeping_differs(&old, &nothing_removed));
    }

    #[test]
    fn the_interface_gets_changes_in_the_shape_it_reads() {
        let removed = serde_json::to_value(Change::Removed { id: -4 }).unwrap();
        assert_eq!(removed, serde_json::json!({ "kind": "removed", "id": -4 }));
        let reset = serde_json::to_value(Change::Reset).unwrap();
        assert_eq!(reset, serde_json::json!({ "kind": "reset" }));
        let joined = serde_json::to_value(Batch::Joined { count: 3 }).unwrap();
        assert_eq!(
            joined,
            serde_json::json!({ "outcome": "joined", "count": 3 })
        );
        let pasted = serde_json::to_value(Pasted {
            windows: 2,
            copy_only: false,
        })
        .unwrap();
        assert_eq!(
            pasted,
            serde_json::json!({ "windows": 2, "copyOnly": false })
        );
    }
}
