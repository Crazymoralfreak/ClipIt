# Changelog

## [0.0.1]

### Application

- ClipIt lives in the notification area of Windows and in the menu bar of macOS. The main window is created when it is opened and let go when it is closed, so nothing is kept in memory while it is not needed.
- Settings: language (eleven languages), light or dark theme, accent color, start with the system, start minimized.
- Updates: a check at startup and on request, a stable and a beta channel. ClipIt tells about a new version and asks before anything is downloaded; the installer is verified by its signature.
- A portable copy keeps its data in the `data` folder next to the program.
- Command line: `clipit-cli` with `version`, `paths`, `list`, `search`, `add`, `get`, `pin`, `delete`, `clear`, `pause`, `resume`, `bench`, and `--json` for scripts.

### Clipboard history

- Windows clipboard capture, SQLite with FTS5 search, BLAKE3 deduplication.
- Text, images and file lists are captured; an entry shows the program it was copied from.
- Images are stored as PNG files under `blobs` with a separate quota; the small copies for lists are made once and removed together with the entry.
- What ClipIt itself puts on the clipboard does not come back into the history.
- Auto-classification for links, email, colour, paths and code; secret detection for tokens, cards, INN, SNILS and a password heuristic.
- Age and count cleanup; pinned entries are kept.

### Access

- Main window with history, search, filters, pinning and deletion; images have a thumbnail.
- Quick overlay on a user-chosen shortcut; shortcuts are set on first launch and in Settings and are shown the way the keys are labelled (`Ctrl+Shift+V`).
- The overlay opens on the screen under the pointer and closes when it loses focus. The chosen entry is pasted into the window and at the place where the cursor was before the overlay opened: text, an image or files.
- In the overlay: image thumbnails, a colour swatch, the source program and the time; Enter pastes, Shift+Enter pastes files as paths, Ctrl+Enter only copies, Ctrl+1…9 pastes by number, Ctrl+P pins, Ctrl+Delete deletes. The same actions are buttons on the chosen row; the header has incognito, clipboard clear and a way to the main window.
- The "paste as plain text" shortcut pastes the clipboard content without formatting into the active window.
- Quick clipboard clear; blocked process list; incognito mode.
- Secret policy: never keep, keep in memory for N seconds, or store under a mask.

### Snippets and exchange

- Templates with `{{name}}` placeholders and text transform chains.
- JSON export/import of history; a catalog for OS search.
