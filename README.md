# ClipIt

[Русский](README.ru.md)

A clipboard manager for Windows and macOS: a history of what you copied, search, snippets and quick paste. Everything stays on your computer. There is no account, and the application goes online for one thing only: to ask whether a newer version is out.

The interface is available in Chinese (Simplified), English, French, German, Japanese, Korean, Polish, Portuguese, Russian, Spanish and Turkish.

> The application is being built. This version has the frame: the icon in the notification area, the settings, updates and the command line. Features arrive in stages, each written down in the [change log](CHANGELOG.md).

## Download

The latest version is on the [releases](https://github.com/Crazymoralfreak/ClipIt/releases/latest) page:

- `ClipIt_<version>_x64-setup.exe` and `ClipIt_<version>_arm64-setup.exe` are the Windows installers. They install for the current user and need no administrator rights.
- `ClipIt_<version>_x64-portable.zip` and `ClipIt_<version>_arm64-portable.zip` are the portable version. Unpack the `ClipIt` folder anywhere and run `ClipIt.exe`. The file `portable` next to the program means it keeps all its data in the `data` folder beside itself.
- `ClipIt_<version>_MacOS_Silicon.dmg` and `ClipIt_<version>_MacOS_Intel.dmg` are the macOS disk images for Apple Silicon and Intel. The image is signed locally, without an Apple certificate, so Gatekeeper asks before the first open.

The files are not signed with a code-signing certificate, so Windows SmartScreen shows a warning on the first start.

## What it does

- **Notification area.** ClipIt lives as an icon in the notification area of Windows and in the menu bar of macOS. The main window is created when it is opened and let go when it is closed: while it is not needed, it holds no memory.
- **Settings.** Language, light or dark theme, accent color, start with the system, start minimized.
- **Updates.** A check at startup and on request, a stable and a beta channel.
- **Command line.** `clipit-cli` works on the same data folder as the window.

## Privacy

- ClipIt sends nothing you copied anywhere. The only network request is the question to GitHub about a newer version; it can be switched off in the settings.
- This is a property of the build, not a promise: the crates under `crates/` cannot depend on network libraries (`npm run network:check`), and an HTTP client is allowed to the update module alone (`deny.toml`).

## Updates

At startup an installed copy asks GitHub whether a newer version is out. ClipIt tells about the version it found and asks whether to install it: "Update", "Later" or "Skip this version". Nothing is downloaded without consent. After consent the installer is downloaded, its signature is verified and it is run; after the installation ClipIt starts again. The history and the settings are kept.

- The check can be switched off in the settings. Without it ClipIt does not contact GitHub on its own.
- The beta channel in the settings offers pre-releases too.
- The portable version does not update itself: it only tells that a newer version is out.
- After an update the "What's new" window shows the changes of the new version from `CHANGELOG.md`; the whole history is on the "About" page.

## Command line

`clipit-cli` is a console program next to `ClipIt.exe`. `ClipIt.exe` understands the same commands: when its first argument is a command, it is run without opening the window.

```
clipit-cli version
clipit-cli paths --json
clipit-cli help
```

- `--json` prints the result for scripts. The exit code is 0 on success, 1 when the command failed, 2 when the command line is wrong.
- The variable `CLIPIT_DATA_DIR` names another data folder, so a script can work on a history of its own without touching yours.
- `ClipIt.exe` is a window program, so interactive `cmd` and PowerShell do not wait for it and show the prompt before its output ends. Use `clipit-cli` in scripts.

## Requirements

- Windows 10 version 1809 or later, or Windows 11, x64 or ARM64. macOS 11 or later, Apple Silicon or Intel.
- The WebView2 runtime. Windows 11 always has it. On a machine without WebView2 the installer downloads it; the portable version does not start without it.

## Data

Settings and log files are in `%AppData%\ClipIt` (on macOS, in `~/Library/Application Support/ClipIt`). The portable version keeps them in the `data` folder next to `ClipIt.exe`. Only one copy runs at a time; a second start opens the window of the first.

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

The tag starts `.github/workflows/release.yml`. It checks that the number in the tag matches the number in the three files and runs the checks. Then `.github/workflows/platforms.yml` builds four targets: Windows x64 and ARM64, macOS Apple Silicon and Intel. Every build is signed, started with `clipit-cli` commands and measured against the size budget (the program is under 15 MB). After that the installers, the portable archives, the disk images and `latest.json` are attached to the release of the tag. The description of the release is the section of the version in `CHANGELOG.md`.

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

- **Coverage.** `cargo llvm-cov` over the crates without a window; less than 85 % of the lines is an error.
- **Miri.** The unit tests of the core in an interpreter that finds undefined behaviour.
- **Dependencies.** `cargo deny` (licences, sources, the ban on network libraries — `deny.toml`) and `cargo audit`.
- **Workflows.** `actionlint` checks the files in `.github/workflows` themselves.

`src/licenses.json`, the list on the "About" page, is generated from `Cargo.lock` and `package.json` by `npm run licenses`. The icons in `src-tauri/icons` are drawn by `npm run icons`.

## Layout

- `crates/clipit-core` — shared types: an error with a code the dictionaries translate.
- `crates/clipit-engine` — the engine without a window: the data folder and the portable mode, settings, versioned storage with migrations, the log.
- `crates/clipit-cli` — the command line.
- `src-tauri` — the application: the window, the icon in the notification area, autostart, updates, commands for the interface.
- `src` — the interface in React and TypeScript: screens in `features`, shared elements in `ui`, dictionaries in `i18n`, types mirroring the Rust model in `types`.
- `scripts` — the checks and the release build.

## License

MIT, see [LICENSE](LICENSE). The licenses of the libraries ClipIt is built from are listed on the "About" page.
