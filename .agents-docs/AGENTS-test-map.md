# Test map
> Part of [AGENTS.md](../AGENTS.md): project guidance for AI coding agents.

`cargo test` runs everything (57 tests, the screen tests included). To run one area, pass its filters after `--`. A
change to a `Shared: yes` area can affect every screen, so run all the tests.

| Area | Paths | Run | Shared |
|---|---|---|---|
| Lining up lines | `src/align.rs` | `cargo test` | yes |
| Text loading and rules | `src/doc.rs`, `src/text_rules.rs` | `cargo test -- doc:: text_rules:: views::text views::screen_tests` | no |
| Folders and file operations | `src/folder.rs`, `src/views/folders.rs` | `cargo test -- folder:: views::screen_tests::copy_and_sync_folders_by_hand` | no |
| Right-click menu | `src/explorer.rs` | `cargo test -- explorer::` | no |
| Text and merge screens | `src/views/text.rs`, `src/views/merge.rs` | `cargo test -- views::text views::merge views::screen_tests` | no |
| Table, byte and picture screens | `src/views/table.rs`, `src/views/hex.rs`, `src/views/picture.rs` | `cargo test -- views::table views::hex views::picture` | no |
| Updates | `src/updates.rs`, `src/fetch.rs`, `src/update.rs`, `src/views/about.rs`, `src/views/update.rs` | `cargo test -- updates:: fetch:: update:: views::screen_tests` | no |
| Release files | `scripts/`, `installer/`, `.github/workflows/release.yml`, `version.json`, `CHANGELOG.md` | `bash scripts/release-notes.sh` | no |
| Screen tests | `src/views/screen_tests.rs` | `cargo test -- views::screen_tests` | no |
| Window, theme, store, shared screen code | `src/main.rs`, `src/icon.rs`, `build.rs`, `src/theme.rs`, `src/store.rs`, `src/views/mod.rs` | `cargo test` | yes |
| Build settings | `Cargo.toml`, `Cargo.lock` | `cargo test` | yes |
