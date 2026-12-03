# Changelog

## [0.0.1]

### Application

- ClipIt lives in the notification area of Windows and in the menu bar of macOS. The main window is created when it is opened and let go when it is closed, so nothing is kept in memory while it is not needed.
- Settings: language (eleven languages), light or dark theme, accent color, start with the system, start minimized.
- Updates: a check at startup and on request, a stable and a beta channel. ClipIt tells about a new version and asks before anything is downloaded; the installer is verified by its signature.
- A portable copy keeps its data in the `data` folder next to the program.
- Command line: `clipit-cli version` and `clipit-cli paths`, with `--json` for scripts.
