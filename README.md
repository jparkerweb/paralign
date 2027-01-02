# Paralign

<img src="https://github.com/jparkerweb/paralign/blob/main/banner.jpg?raw=true" alt="banner" style="max-height:350px;">

A desktop app for comparing files and folders side by side, copying changes across, and merging edited copies.
Written in Rust with [egui](https://github.com/emilk/egui). Built and tested on Windows.

## What it does

| Compare | What you can do |
|---|---|
| **Folders** | See what's newer, missing or different, copy either way, and sync (update one side, update both, or mirror) |
| **Text** | Line up two files, copy blocks, selected lines or parts of a line across, edit in place, undo, save a report |
| **Three-way merge** | Join two edited copies using the version they came from, and settle conflicts one at a time |
| **Tables** | Match CSV and TSV rows by key columns, whatever order they're in |
| **Bytes** | Compare any two files byte by byte, with inserted bytes lined up |
| **Pictures** | Highlight changed pixels, blend the two, or slide between them |

It also has light and dark colours, tabs, kept and recent sessions, drag and drop, and optional entries in File
Explorer's right-click menu.

<details>
<summary>More screenshots</summary>

![Comparing two folders](docs/screenshots/folders.png)
![Merging with a conflict](docs/screenshots/merge.png)
![Comparing two tables](docs/screenshots/tables.png)
![Comparing two files byte by byte](docs/screenshots/bytes.png)
![Comparing two pictures in dark colours](docs/screenshots/pictures-dark.png)

</details>

## Install

Download from the [latest release](https://github.com/jparkerweb/paralign/releases/latest), or from the website,
[paralign.equilllabs.com](https://paralign.equilllabs.com), which picks the right file for your computer.

- **Windows installer** (`paralign-vX.Y.Z-windows-x64-setup.exe`): installs for you alone, so it needs no administrator
  password. It can add `paralign` to your PATH so it works in any terminal, and add a desktop shortcut. The right-click
  menu stays off until you turn it on in the app.
- **Windows zip** (`-windows-x64.zip`): unpack it anywhere and run `paralign.exe`. Nothing is installed.
- **Mac** (`-macos-arm64.tar.gz` for Apple silicon, `-macos-x64.tar.gz` for Intel) and **Linux** (`-linux-x64.tar.gz`):
  unpack and run `paralign`. These builds are untested. Linux needs the usual desktop libraries (X11 or Wayland, OpenGL
  and GTK 3).

![Comparing two text files](docs/screenshots/text.png)

## Updates

Paralign looks for a new version when it starts and once a day after that. It reads one small file from GitHub and
sends nothing about you. To turn this off, untick **Look for new versions** on the home screen or in **Help, About
Paralign**.

When a new version is out, a button appears at the right of the menu bar.

- **An installed copy** updates with **Update now**. Paralign downloads the new installer while you keep working and
  checks it, then **Install and reopen** closes Paralign (asking about any unsaved tabs first), updates it and opens it
  again. Other open Paralign windows keep the old version until you close them.
- **Other copies** (the zip and the Mac and Linux archives) show how to update by hand: download the new file from the
  release page and unpack it over the old copy.

Your settings and sessions are kept either way.

## Getting started

You need [Rust](https://rustup.rs) 1.95 or newer. On Windows, Rust also needs the Visual Studio C++ build tools, which
its installer offers to add.

```sh
cargo run --release
```

The first build takes a few minutes. The finished app is `target/release/paralign.exe`, a single file you can put
anywhere.

To open a comparison straight away, pass two paths (or three to merge: left, right, original):

```sh
paralign left.txt right.txt
paralign folder-a folder-b
paralign mine.txt theirs.txt original.txt
```

To try it on the included samples, set their dates first (git doesn't keep them), then compare:

```sh
python samples/make_samples.py
cargo run --release -- samples/before samples/after
```

## Copying text across

- **A whole block:** click the arrow in the margin beside it.
- **One line, or several:** point at a line, or drag over a few, and use the arrow that appears.
- **Part of a line:** drag over it in the bottom panel. A marker in the other line shows where it will go. Click to move
  the marker, or select text there to replace it, then click the arrow.
- **Your own words:** double-click a line to edit it.

Text changes aren't written to your files until you save.

## File Explorer's right-click menu (Windows)

Tick **Add Paralign to the right-click menu** on the home screen. Then right-click a file or folder, choose *Select left
to compare*, right-click another and choose *Compare with*. On Windows 11 the entries are under *Show more options*, or
hold Shift as you right-click.

The menu remembers where the app is. If you move the app, open it once from its new place to update the menu. Untick the
box before deleting the app for good.

## Keys

| Key | Action |
|---|---|
| F7, Shift+F7 | Next, previous difference |
| F8 | Next conflict (merge) |
| Ctrl+Right, Ctrl+Left | Copy to the right, to the left (folders and text) |
| Ctrl+1, Ctrl+2, Ctrl+3 | Use left, original, right (merge) |
| F2 or double-click | Edit a line. In folders, F2 renames |
| F5 | Refresh a folder comparison |
| Ctrl+Z, Ctrl+Y | Undo, redo (text) |
| Ctrl+S | Save |
| Ctrl+W | Close the tab |

## Good to know

- Files deleted from a folder comparison go to the recycle bin. Files replaced by a copy or a sync don't, so check the
  list it shows before you say yes.
- Folders are compared by size and date unless you turn on contents in **Rules**. Dates within 2 seconds count as equal.
- Kept sessions and settings are stored in `%APPDATA%\Paralign`.

Not there yet: FTP and cloud folders, looking inside zip files, registry, music tag and program version comparisons,
and three-way folder merging.

## Working on it

```sh
cargo test     # includes tests that click and type on the real screens
cargo build
```

[AGENTS.md](AGENTS.md) explains how the code is laid out, for people and AI agents alike.

## License

[Apache License 2.0](LICENSE)
