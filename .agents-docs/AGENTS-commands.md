# Commands
> Part of [AGENTS.md](../AGENTS.md): project guidance for AI coding agents.

```sh
cargo build
cargo test
cargo run --release                # build and start the app
python samples/make_samples.py    # sets the samples' dates after a fresh clone
```

To see a screen without using the mouse, have the app take a picture of itself and exit:

```sh
target/debug/paralign --screenshot shots/a.png --view text samples/blocks/left.py samples/blocks/right.py
```

| Option | Meaning |
|---|---|
| `--view folder\|text\|merge\|table\|hex\|picture` | Which screen. Otherwise it's judged from the files |
| `--size 780x500`, `--dark` | Window size, dark colours |
| `--rows 15-20` | Text only: start with these rows selected, counted from 0 |
| `--chars 30-45` | Text only, with `--rows`: characters selected in the bottom panel's lower line |

Check a visual change at a small size and in dark colours too. `shots/` is ignored by git. In this mode the app neither
reads nor writes the person's saved sessions.
