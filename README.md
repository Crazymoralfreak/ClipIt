# ClipIt

[Русский](README.ru.md)

A clipboard manager for Windows and macOS: a history of what you copied, search, snippets and quick paste. Everything stays on your computer. There is no account, and the application goes online for one thing only: to ask whether a newer version is out.

The interface is available in Chinese (Simplified), English, French, German, Japanese, Korean, Polish, Portuguese, Russian, Spanish and Turkish.

> The application is being built: there is no release yet. What is done is written down in the [change log](CHANGELOG.md).

## Download

The latest version is on the [releases](https://github.com/Crazymoralfreak/ClipIt/releases/latest) page:

- `ClipIt_<version>_x64-setup.exe` and `ClipIt_<version>_arm64-setup.exe` are the Windows installers. They install for the current user and need no administrator rights.
- `ClipIt_<version>_x64-portable.zip` and `ClipIt_<version>_arm64-portable.zip` are the portable version. Unpack the `ClipIt` folder anywhere and run `ClipIt.exe`. The file `portable` next to the program means it keeps all its data in the `data` folder beside itself.
- `ClipIt_<version>_MacOS_Silicon.dmg` and `ClipIt_<version>_MacOS_Intel.dmg` are the macOS disk images for Apple Silicon and Intel. The image is signed locally, without an Apple certificate, so Gatekeeper asks before the first open.

The files are not signed with a code-signing certificate, so Windows SmartScreen shows a warning on the first start.

## What it does

- **History.** Text, formatted text (HTML and RTF), pictures and lists of files are kept as they are copied, with the program they came from. The same copy is kept once and moves to the top. ClipIt tells links, e-mail addresses, colours, paths and code apart; code is shown with syntax colours. The age of an entry, the number of entries and the size of the whole history (100 MB at first) are limited in the settings; when a limit is reached, the oldest entries are removed or, if you choose so, new copies are not kept until you make room. Pinned entries always stay.
- **Quick paste.** A shortcut opens the overlay over the program you are in: type to search, press Enter, and the entry is pasted where you were typing. It can be pasted as it was copied, as plain text, as Markdown or as HTML source, or through an action. The first nine entries are pasted by number, with the overlay or without it. Entries can be dragged out into other programs.
- **Search.** By words and their beginnings, fuzzy ("gthb" finds "github") or by a regular expression; narrowed by kind, date, tag and pin; ordered by date, by use or by size.
- **Snippets.** Texts kept to be pasted again, with variables: the date and time in any format, the clipboard, a new UUID, the place of the cursor, and values asked for before pasting.
- **Actions and scripts.** A chain of steps applied to a text on its way: case, spaces, Base64, URL coding, JSON, replacement by a regular expression, or your own script in Lua, which runs in a sandbox without files, network or the system.
- **Gathering copies.** Several copies made one after another become one entry.
- **Pictures.** The text on a picture is read by the recognition of the system (OCR), QR codes are read and made.
- **Tags, the journal, files.** Entries are tagged. A journal tells what was copied, pasted and removed, and when. The history is exported to JSON, CSV or plain text and imported back.
- **Notification area.** ClipIt lives as an icon in the notification area of Windows and in the menu bar of macOS, with the latest entries in its menu. The main window is created when it is opened and let go when it is closed: while it is not needed, it holds no memory.
- **Settings.** Language, light or dark theme, accent color, every shortcut, start with the system, start minimized.
- **Updates.** A check at startup and on request, a stable and a beta channel.
- **Command line.** `clipit-cli` works on the same data folder as the window.

## Privacy

- ClipIt sends nothing you copied anywhere. The only network request is the question to GitHub about a newer version; it can be switched off in the settings.
- This is a property of the build, not a promise: the crates under `crates/` cannot depend on network libraries (`npm run network:check`), and an HTTP client is allowed to the update module alone (`deny.toml`).
- **Secrets.** Access tokens, card numbers, taxpayer and insurance numbers and what looks like a password are recognised. You choose what happens to them: they are not kept at all, kept in memory for a number of seconds (30 unless changed) and never written to the disk, or stored under a mask.
- What a password manager marks as hidden is never recorded. Incognito pauses recording, and programs on the block list are never recorded.
- The windows of ClipIt can be hidden from screenshots and screen sharing.
- One shortcut empties the clipboard and wipes the secrets kept in memory; a setting makes it empty the clipboard history of Windows (Win+V) as well.
- Showing entries in the search of the system (Windows Search, Spotlight) is off unless you turn it on, and secrets are never handed over.
- The history is a SQLite file in the data folder. It is not encrypted: it is protected the way your other files are, by your account in the system.

## Updates

At startup an installed copy asks GitHub whether a newer version is out. ClipIt tells about the version it found and asks whether to install it: "Update", "Later" or "Skip this version". Nothing is downloaded without consent. After consent the installer is downloaded, its signature is verified and it is run; after the installation ClipIt starts again. The history and the settings are kept.

- The check can be switched off in the settings. Without it ClipIt does not contact GitHub on its own.
- The beta channel in the settings offers pre-releases too.
- The portable version does not update itself: it only tells that a newer version is out.
- After an update the "What's new" window shows the changes of the new version from `CHANGELOG.md`; the whole history is on the "About" page.

## Command line

`clipit-cli` is a console program next to `ClipIt.exe`. `ClipIt.exe` understands the same commands: when its first argument is a command, it is run without opening the window.

```
clipit-cli list --limit 20
clipit-cli search invoice --mode fuzzy --kind link,text --since 7d
clipit-cli add "some text"
clipit-cli get 42
clipit-cli copy 42 --as plain --transform trim,upper
clipit-cli tag 42 work later
clipit-cli snippets render greeting --set name=Anna
clipit-cli export history.json
clipit-cli import history.csv
clipit-cli status --json
clipit-cli help
```

- The commands: `list`, `search`, `get`, `copy`, `add`, `pin`, `tag`, `tags`, `delete`, `clear`, `snippets`, `actions`, `export`, `import`, `journal`, `pause`, `resume`, `status`, `reindex`, `bench`, `paths`, `version`. `clipit-cli help` describes every one and its options.
- `--json` prints the result for scripts. The exit code is 0 on success, 1 when the command failed, 2 when the command line is wrong.
- The variable `CLIPIT_DATA_DIR` names another data folder, so a script can work on a history of its own without touching yours.
- `ClipIt.exe` is a window program, so interactive `cmd` and PowerShell do not wait for it and show the prompt before its output ends. Use `clipit-cli` in scripts.

## Requirements

- Windows 10 version 1809 or later, or Windows 11, x64 or ARM64. macOS 11 or later, Apple Silicon or Intel.
- The WebView2 runtime. Windows 11 always has it. On a machine without WebView2 the installer downloads it; the portable version does not start without it.

## Data

The history (`history.db` and the pictures in `blobs`), the settings and the log files are in `%AppData%\ClipIt` (on macOS, in `~/Library/Application Support/ClipIt`). The portable version keeps them in the `data` folder next to `ClipIt.exe`. Only one copy runs at a time; a second start opens the window of the first.

Uninstalling leaves the folder in place. A separate checkbox in the uninstaller removes it; it is off by default.

## Building

You need:

- Node.js 20.19 or later (or 22.12 and later);
- Rust 1.98 or later;
- on Windows, the Microsoft C++ Build Tools.

```
npm install
npm run tauri build
```

After the build:

- the installer: `target\release\bundle\nsis\ClipIt_<version>_x64-setup.exe`;
- the program: `target\release\ClipIt.exe`.

`npm run portable` builds the program and puts a portable copy into `portable\ClipIt`: `ClipIt.exe`, `clipit-cli.exe`, the licence and an empty file named `portable`. Git ignores the `portable` folder at the root of the repository.

Development mode:

```
npm run tauri dev
```

## Releasing a version

1. Put the new version number into three files: `package.json`, `src-tauri/tauri.conf.json` and the root `Cargo.toml` (`[workspace.package]`), and add a section for the version to `CHANGELOG.md` and `CHANGELOG.ru.md`.
2. Commit the changes and tag that commit `v<version>`, for example `v1.1.0`.
3. Push the tag to GitHub.

The tag starts `.github/workflows/release.yml`. It checks that the number in the tag matches the number in the three files and runs the checks. Then `.github/workflows/platforms.yml` builds four targets: Windows x64 and ARM64, macOS Apple Silicon and Intel. Every build is optimized by a profile collected from `clipit-cli bench` on the same machine (PGO), signed, started with `clipit-cli` commands and measured against the size budget (the program is under 21 MB). After that the installers, the portable archives, the disk images and `latest.json` are attached to the release of the tag. The description of the release is the section of the version in `CHANGELOG.md`.

The same workflow can be started by hand (Actions → Release → Run workflow). That is a rehearsal: everything is built, signed and checked, `latest.json` and the description of the release stay as artifacts, and nothing is published.

`latest.json` describes an update: the version number, and for every system the address of its package and the signature of that package. Installed copies read it from `releases/latest/download/latest.json`, so they see an update only in the release GitHub considers the latest: not in a draft and not in a pre-release. When the package or the signature of even one system is missing, the release is not published.

A tag with a suffix, such as `v1.1.0-beta.1`, makes a pre-release. Copies on the beta channel read the manifest of the permanent release `beta-channel`, which every release refreshes, and only forward.

### The update signing key

The application installs only an update whose signature matches the public key in `src-tauri/tauri.conf.json` (`plugins.updater.pubkey`). The private key and its password are not in the repository, and `.gitignore` keeps `*.key` files out. They are kept in two places:

- the GitHub Actions secrets `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`;
- on the author's computer, in `%USERPROFILE%\.tauri`: `clipit-updater.key`, `clipit-updater.key.pub` and `clipit-updater.password.txt`.

If the private key is lost, copies already installed cannot be updated: a version with a new public key has to be released and installed by hand.

Signing is switched on by `src-tauri/tauri.release.conf.json`, which only the release build uses. An ordinary local build needs no key; its installer is not signed.

## Checks

```
npm run typecheck
npm run i18n:check
npm run version:check
npm run licenses:check
npm run network:check
npm test
cargo fmt --all --check
cargo clippy --workspace --all-targets
cargo test --workspace
```

`.github/workflows/ci.yml` runs them on every push and pull request, on Windows and macOS, together with:

- **The clipboard of the system.** `crates/clipit-capture/tests/live.rs` copies with another program (PowerShell, `pbcopy`) and checks that ClipIt captured it, then writes and checks that the other program reads it. The tests take the clipboard of the machine, so they do nothing unless `CLIPIT_LIVE_CLIPBOARD=1` is set.
- **Coverage.** `cargo llvm-cov` over the core, the classifier, the storage, the engine and the command line; less than 85 % of the lines is an error.
- **Miri.** The unit tests of the core and of the classifier in an interpreter that finds undefined behaviour.
- **Dependencies.** `cargo deny` (licences, sources, the ban on network libraries — `deny.toml`) and `cargo audit`.
- **Workflows.** `actionlint` checks the files in `.github/workflows` themselves.

Two more workflows run on a schedule:

- **Fuzzing** (`fuzz.yml`, every night). libFuzzer feeds made-up inputs to everything ClipIt reads that it did not write: the classifier, the snippet templates, the clipboard formats (`HTML Format`, bitmaps, lists of files, RTF) and the import of JSON and CSV. The targets are in `fuzz/`, a workspace of its own for the nightly compiler: `cargo +nightly fuzz run classifier`. The inputs found are kept between the runs.
- **Benchmarks** (`bench.yml`, every week). `cargo bench` measures the parts (criterion); `clipit-cli bench` builds a history of 100 000 entries and fails when a copy, the list or a search is slower than its budget or the database is larger than 100 MB; the size of the program is checked against 21 MB.

`src/licenses.json`, the list on the "About" page, is generated from `Cargo.lock` and `package.json` by `npm run licenses`. The icons in `src-tauri/icons` are drawn by `npm run icons`.

## Layout

- `crates/clipit-core` — what needs no input or output: the models, an error with a code the dictionaries translate, the transformations, the snippet templates, the fuzzy match, shortcuts, and the readers of the clipboard formats.
- `crates/clipit-classifier` — what a copy is and whether it is a secret.
- `crates/clipit-storage` — the history in SQLite: the schema and its migrations, the lists by pages, the three kinds of search, the pictures, the size of the history and the making of room in it.
- `crates/clipit-capture` — the clipboard of each system behind one trait: watching, reading, writing, the paste keystroke and dragging out.
- `crates/clipit-engine` — the engine without a window: the data folder and the portable mode, the settings, the path of a copy into the history, secrets, pasting, snippets, actions and Lua scripts, OCR and QR, export and import, the journal, the log.
- `crates/clipit-cli` — the command line.
- `src-tauri` — the application: the windows, the icon in the notification area, the shortcuts, autostart, updates, commands for the interface.
- `src` — the interface in React and TypeScript: screens in `features`, shared elements in `ui`, dictionaries in `i18n`, types mirroring the Rust model in `types`.
- `fuzz` — the fuzz targets and the inputs they start from.
- `scripts` — the checks and the release build.

## License

MIT, see [LICENSE](LICENSE). The licenses of the libraries ClipIt is built from are listed on the "About" page.
