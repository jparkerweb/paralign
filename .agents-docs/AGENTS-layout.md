# Layout
> Part of [AGENTS.md](../AGENTS.md): project guidance for AI coding agents.

| File | Holds |
|---|---|
| `src/main.rs` | Window, menu, tabs, home screen, command line, screenshots |
| `src/align.rs` | Lining up lines (scored grid, Myers, patience) and characters within a line |
| `src/doc.rs` | Loading and saving text, keeping its encoding and line endings |
| `src/text_rules.rs` | What counts as an unimportant text difference |
| `src/folder.rs` | Scanning, judging, sync plans, and every operation that changes files on disk |
| `src/store.rs` | Kept and recent sessions in `%APPDATA%\Paralign\sessions.json` |
| `src/explorer.rs` | File Explorer's right-click entries (Windows registry, current user only) |
| `src/updates.rs` | The version, comparing versions, when to check, and the check for a newer release |
| `src/fetch.rs` | Finding and running curl: text with a time limit, file downloads with progress and cancel |
| `src/update.rs` | Update now: install folder, checksum check, and the download job that reports through a channel |
| `src/icon.rs`, `assets/icon.ico`, `build.rs` | The logo drawing, the `.ico` file and its drift test, embedding on Windows |
| `installer/paralign.iss` | The Windows installer script (Inno Setup) |
| `scripts/` | `set-version.sh`, `release-notes.sh`, and the installer build and test scripts |
| `.github/workflows/release.yml` | Test, build, pack and publish on a version tag |
| `docs/` | The website, hand-written with no build step. GitHub Pages serves it from `main`, so a push there changes the live site. `themes.css` is copied by hand from `src/theme.rs`. The page works stacked without scripts; `page.js` adds the tabs and the download button. README.md shows pictures from `docs/screenshots/` too |
| `src/theme.rs` | Colours, fonts, hand-drawn icons, toolbar buttons |
| `src/views/` | One file per screen, all behind the `View` trait in `mod.rs` |
| `src/views/screen_tests.rs` | Works the real screens with clicks and keys, without a window |
