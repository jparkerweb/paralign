# Loose ends
> Part of [AGENTS.md](../AGENTS.md): project guidance for AI coding agents.

- These defaults are estimates: a line's weight when lining up (its non-blank characters, 1 to 20), ignoring daylight
  saving (exactly 1 hour), ignoring time zones (whole hours), picture tolerance (16 of 255), table number tolerance (0),
  16 bytes per row, 3 lines of context.
- Table, byte and picture screens have tests for their calculations but none that click through the screen.
- Only tried by hand on Windows. Mac and Linux builds pass CI but nobody has run them.
- Not built: FTP and cloud folders, zip contents, registry, music tag and version comparisons, three-way folder merge.

`MECHANICS.md` and `mechanics.json`, if present, record where the comparison rules came from. They're research notes on
another program, so they're kept out of git on purpose. Ask the owner before publishing them.
