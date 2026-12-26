# Environment
> Part of [AGENTS.md](../AGENTS.md): project guidance for AI coding agents.

- Tried by hand on Windows only. The release workflow builds and tests Mac (arm64, x64) and Linux x64; Linux needs
  `libxkbcommon-dev`, `libgl1-mesa-dev` and `libgtk-3-dev` to build.
- Needs Rust 1.95 or newer (`rust-version` in `Cargo.toml`). On Windows, Rust also needs the Visual Studio C++ build
  tools, which the Rust installer offers to add.
- `cargo run --release` builds and starts the app. The first build takes a few minutes. The result is
  `target/release/paralign.exe`, a single file that runs from anywhere.
- Paths on the command line open a comparison straight away: two to compare (files or folders), three to merge, in the
  order left, right, original. With `cargo run`, put them after `--`:

  ```sh
  paralign left.txt right.txt
  paralign folder-a folder-b
  paralign mine.txt theirs.txt original.txt
  cargo run --release -- samples/before samples/after
  ```

- Git doesn't keep file dates, so run `python samples/make_samples.py` from the project's top folder after a fresh
  clone, before comparing the samples.
- Kept and recent sessions and settings are stored in `%APPDATA%\Paralign\sessions.json` (`src/store.rs`).
  Screenshot mode neither reads nor writes them.
- Update downloads go to a `paralign-update-*` folder in the temp folder (`src/update.rs`); old ones are swept at
  start.
- The right-click menu entries live in the current user's registry and remember where the app is. Opening the app from a
  new place updates them.
