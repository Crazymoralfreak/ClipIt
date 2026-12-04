# Changelog

## [0.0.1]

### Application

- ClipIt lives in the notification area of Windows and in the menu bar of macOS; its menu shows the latest entries. The main window is created when it is opened and let go when it is closed, so nothing is kept in memory while it is not needed.
- Settings: language (eleven languages), light or dark theme, accent color, every shortcut, start with the system, start minimized.
- Updates: a check at startup and on request, a stable and a beta channel. ClipIt tells about a new version and asks before anything is downloaded; the installer is verified by its signature.
- A portable copy keeps its data in the `data` folder next to the program.

### Clipboard history

- What is copied is kept: text, formatted text (HTML and RTF), pictures and lists of files, with the program it was copied from. On Windows a copy is reported by the system; on macOS the clipboard is asked, the less often the longer it stays the same.
- The same copy is kept once and moves to the top. What ClipIt itself puts on the clipboard does not come back into the history.
- Pictures are stored as PNG files; the small copies for lists are made once and removed together with the entry.
- Links, e-mail addresses, colours, paths and code are told apart; code is shown with syntax colours.
- The history has three limits, each of which can be switched off: the age of an entry, the number of entries and the size of all texts and pictures together (100 MB at first). Pinned entries are never removed. When the number or the size reaches its limit, the settings decide what happens: the oldest entries that are not pinned are removed, or new copies are not kept until room is made, and ClipIt tells about it. The settings show how many entries the history holds and how much they take.
- The history is cleared from the main window and from the overlay, after a confirmation; pinned entries stay.
- The largest text and the largest picture to keep are set in the settings.
- Tags are given to entries, renamed and removed.

### Quick paste

- The overlay opens on a shortcut, on the screen under the pointer, and closes when it loses focus. The chosen entry is pasted into the window and at the place where the cursor was: text, formatted text, a picture or files.
- An entry is pasted as it was copied, as plain text, as Markdown or as HTML source, or through an action.
- The first nine entries are pasted by number, in the overlay and, with a shortcut of their own, without opening it. With the modifiers of that shortcut held, several entries are pasted by pressing one digit after another; the numbers stay as they were at the first press until the modifiers are let go.
- Shortcuts are chosen on the first start and in the settings. ClipIt tells when a shortcut is taken by another program and does not let two of its own actions share one.
- Several copies made one after another are gathered into one entry.
- Entries are dragged out of the list into other programs.

### Search

- By words and their beginnings, fuzzy ("gthb" finds "github") or by a regular expression.
- Narrowed by kind, date, tag and pin; ordered by date, by use or by size.
- Entries can be shown in the search of the system (Windows Search, Spotlight). This is off unless turned on, and secrets are never handed over.

### Privacy

- Access tokens, card numbers, taxpayer and insurance numbers and what looks like a password are recognised; passport numbers when asked. A secret is not kept at all, kept in memory for a number of seconds and never written to the disk, or stored under a mask.
- What a password manager marks as hidden is not recorded. Incognito pauses recording; programs on the block list are never recorded.
- The windows of ClipIt can be hidden from screenshots and screen sharing.
- One shortcut empties the clipboard and wipes the secrets kept in memory; the clipboard history of Windows can be emptied with it.
- A journal of actions tells what was copied, pasted and removed, and when. It is off unless turned on, and the text of a secret never gets into it.

### Snippets, actions and scripts

- Snippets with variables: `{date}`, `{time}` and `{datetime}` with a format of your own, `{clipboard}`, `{uuid}`, `{cursor}`, and any other name, which is asked for before pasting and may have a default.
- Transformations of text: case, the styles of names, spaces, Base64, URL coding, JSON, replacement by a regular expression.
- Actions: chains of transformations and scripts, tried on a sample before they are saved.
- Scripts in Lua 5.4, in a sandbox: no files, no network, no system, half a second and 16 MB at most.

### Pictures

- The text on a picture is read by the recognition of the system (OCR).
- A QR code on a picture is read, and a QR code is made of a text.

### Files and the command line

- The history is exported to JSON (everything, can be imported back), CSV or plain text, and imported from them. Secrets are not exported. Snippets are exported and imported as JSON.
- `clipit-cli` works on the same data as the window: `list`, `search`, `get`, `copy`, `add`, `pin`, `tag`, `tags`, `delete`, `clear`, `snippets`, `actions`, `export`, `import`, `journal`, `pause`, `resume`, `status`, `reindex`, `bench`, `paths`, `version`; `--json` prints the result for scripts.
