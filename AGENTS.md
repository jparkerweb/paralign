# Notes for whoever works on Paralign next

Paralign is a Rust and egui desktop app that compares files and folders side by side, copies changes across, and merges
edited copies. Explain changes to the owner in plain words.

## How to use this file

This page holds what applies to every change. The sections after it give a short summary and a link to their details in
`.agents-docs/`: open the ones your task touches. README.md is written for people using the app. Everything needed to
work on it is here or in those files.

## What it does

| Screen | What you can do |
|---|---|
| Folders | See what's newer, missing or different, copy either way, and sync (update one side, update both, or mirror) |
| Text | Line up two files, copy blocks, selected lines or parts of a line across, edit in place, undo, save a report |
| Three-way merge | Join two edited copies using the version they came from, and settle conflicts one at a time |
| Tables | Match CSV and TSV rows by key columns, whatever order they're in |
| Bytes | Compare any two files byte by byte, with inserted bytes lined up |
| Pictures | Highlight changed pixels, blend the two, or slide between them |

Also: light and dark colours, tabs, kept and recent sessions, drag and drop, and optional entries in File Explorer's
right-click menu.

## Things to keep true

- **Don't lose people's files.** Copies go through a temporary part file, deletes go to the recycle bin, and nothing in
  the text, table or merge screens is written before saving. Keep new file operations in `folder.rs`, with a test.
- Text must come back byte for byte when unchanged: encoding, line endings and a missing last newline included.
- Lines hidden by a filter are never changed by a copy.
- Several windows can be open at once. Change the store only through `Store::change`, which picks up what another
  window saved.
- Only the person switches the right-click menu on. Tests use a throwaway registry file (`RegKey::load_app_key`), never
  the real one.
- Slow work (scans, copies, content checks) runs on its own thread and reports through a channel.
- The only network calls are `version.json` (and only while the update switch is on), and, after Update now, the
  installer and checksum list from Paralign's own releases. Don't add others.
- For a new interaction, add a test in `screen_tests.rs`. It finds things on screen by the text they show.

## Style

- Plain, short wording on screen and in comments. No em dashes anywhere.
- No AI attribution lines in commit messages.
- Its own name, look and wording: don't copy another product's text, icons or logos.

## Environment

Tried on Windows only; each release also builds and tests Mac and Linux in CI. Rust 1.95 or newer with the Visual
Studio C++ build tools. Sessions are kept in `%APPDATA%\Paralign`. Two or three paths on the command line open a
comparison or a merge.

Details: [Environment](./.agents-docs/AGENTS-environment.md)

## Commands

`cargo build`, `cargo test`, and `python samples/make_samples.py` after a fresh clone. The app can take a picture of any
screen and exit, so a visual change can be checked without the mouse.

Details: [Commands](./.agents-docs/AGENTS-commands.md)

## Releases

A pushed `vX.Y.Z` tag runs `.github/workflows/release.yml`. `CHANGELOG.md`, `Cargo.toml`, `Cargo.lock` and
`version.json` must all agree on the version (`scripts/release-notes.sh` checks). Use the `paralign-publish` skill in
`.claude/skills/` to cut a release.

Details: [Releases](./.agents-docs/AGENTS-releases.md)

## Test map

Which tests to run for the files you changed.

Details: [Test map](./.agents-docs/AGENTS-test-map.md)

## Layout

One file per job in `src/`, one file per screen in `src/views/`, all screens behind the `View` trait.

Details: [Layout](./.agents-docs/AGENTS-layout.md)

## Default behavior

How folders are judged, what goes to the recycle bin and what doesn't, how text is copied across, and the keys.

Details: [Default behavior](./.agents-docs/AGENTS-default-behavior.md)

## egui 0.38

Its API differs from most examples online. Check the installed source before trusting memory.

Details: [egui 0.38](./.agents-docs/AGENTS-egui-0-38.md)

## Loose ends

Defaults that are only estimates, screens without click-through tests, Windows only, and what isn't built yet.

Details: [Loose ends](./.agents-docs/AGENTS-loose-ends.md)

## Keeping this file current

The `Failure log` section below is a recording of mistakes made by previous AI Agents while working with this code base.

When you make a mistake, get corrected, or discover something about this codebase that wasn't written down:

1. Add one line to the `Failure log` below, describing the correct behavior and why.
2. A rule is a suggestion with its reason; word it hard ("Never", "Always") only where breaking it loses data or work, leaks a secret, or breaks the build or a shipped contract, and give the reason there too.
3. Keep it specific to this repo. General advice belongs nowhere.
4. If this fix is a workflow rather than a rule, put it in `.claude/skills/` and link it from here.
5. Include the change in the same commit and mention it in your summary.
6. A rule broken twice becomes an automated check (a test, a lint rule or a script), not more prose.
7. Before adding a line, look for one on the same topic: sharpen or extend that one rather than adding a near-duplicate.
8. Keep the log to 17 entries at most. Over the cap, first merge entries that share a cause, then drop the lowest-value ones: one-offs unlikely to recur, rules a test or script now enforces, and entries about code that no longer exists.

## Failure log

- Don't start a build from `target/` without `--screenshot` while the right-click menu is on: `App::new` calls `Explorer::refresh`, which repoints the owner's real menu entries from the installed app to that build. Check a normal start in a copy with that call removed, and with `APPDATA` set to a throwaway folder.
