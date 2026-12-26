# Default behavior
> Part of [AGENTS.md](../AGENTS.md): project guidance for AI coding agents.

What the person sees the app do. Changing any of these changes something they rely on.

## Folders

- Compared by size and date, unless contents is turned on in **Rules**. Dates within 2 seconds count as equal.
- Files deleted from a folder comparison go to the recycle bin. Files replaced by a copy or a sync don't, so the app
  lists what it will replace and asks first. A new operation that overwrites needs the same list.

## Text

- Changes aren't written to the files until the person saves.
- A whole block: the arrow in the margin beside it.
- One line, or several: point at a line, or drag over a few, then the arrow that appears.
- Part of a line: drag over it in the bottom panel. A marker in the other line shows where it will go. Clicking moves the
  marker, and selecting text there replaces that text. Then the arrow.
- Double-clicking a line edits it.

## Right-click menu (Windows)

Switched on by the person with **Add Paralign to the right-click menu** on the home screen. The entries are *Select left
to compare* and then *Compare with*. On Windows 11 they're under *Show more options*, or shown when Shift is held.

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
