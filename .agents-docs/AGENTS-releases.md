# Releases
> Part of [AGENTS.md](../AGENTS.md): project guidance for AI coding agents.

- Use the `paralign-publish` skill (`.claude/skills/paralign-publish/SKILL.md`) for the whole flow: pick the version, draft the CHANGELOG entry, bump the version files, push the tag, and watch the run.
- **Four files carry the version and must agree:** `CHANGELOG.md` (top `## vX.Y.Z (YYYY-MM-DD)` heading), `Cargo.toml`, `Cargo.lock` (the `paralign` package entry) and `version.json` (which also holds the release date; each release attaches a copy, and the app's update check in `src/updates.rs` downloads it). `scripts/release-notes.sh` fails the release if they don't.
- Run `bash scripts/set-version.sh X.Y.Z` to set the version in `Cargo.toml`, `Cargo.lock` and `version.json` (write the CHANGELOG entry yourself first).
- **CHANGELOG entries** are newest first, with sections in the order Added, Changed, Fixed. The top entry becomes the GitHub release notes, so write it for users, in plain words.
- **The workflow** (`.github/workflows/release.yml`) runs on a pushed `vX.Y.Z` tag: tests and builds on Windows x64, macOS arm64, macOS x64 and Linux x64, builds and tests the Windows installer (`installer/paralign.iss`), drafts the release, attaches every file, then publishes. Started by hand (`workflow_dispatch`) it is a trial run that publishes nothing.
- **The app depends on the release's file names.** `src/update.rs` downloads `paralign-vX.Y.Z-windows-x64-setup.exe` and finds its line in `SHA256SUMS.txt` by that exact name; `src/views/update.rs` names the endings of the other files. The website's download button (`docs/page.js`, `ENDINGS`) looks for the same endings. Renaming one breaks updating in every copy already installed. The installer's `AppId` must match the one in `src/update.rs`.
- Windows builds are linked with a static C runtime (`+crt-static`, set in `.cargo/config.toml`) so nothing needs installing first.
- Never push a tag or publish a release unless the user asks.
