## Tables

Tables is a minimal, native spreadsheet app for macOS. It's like Apple Notes for Excel.

- Over 100 of the functions you already know, from `SUM` and `IF` to `XLOOKUP`.
- Currency, percent and date formats, text styles, and cell colors.
- Sorting, filling, and undo.
- CSV import and export.
- Tables kept on your Mac, or in Dropbox, iCloud Drive or any other folder you choose.
- A built-in MCP server, so you can modify tables from Claude or ChatGPT.

Tables is written in Rust with [Rune](https://github.com/anomalyco/rune).

<p align="center">
<picture>
<source media="(prefers-color-scheme: dark)" srcset="assets/screenshot-dark.png">
<img src="assets/screenshot-light.png" width="750" alt="Tables showing a monthly budget">
</picture>
</p>

## Installing Tables

[Download Tables](https://github.com/taylorotwell/tables/releases/latest/download/Tables.zip), unzip it, and move it to your Applications folder. It requires a Mac with Apple silicon.

## Connecting Your Agents

Tables speaks [MCP](https://modelcontextprotocol.io), so an agent can read, create and edit your tables while you watch. Command-Z takes back an agent's edits one step at a time, and agents can't delete a table.

To add Tables to Claude Code:

```bash
claude mcp add --scope user tables -- /Applications/Tables.app/Contents/MacOS/Tables mcp
```

To add Tables to Codex:

```bash
codex mcp add tables -- /Applications/Tables.app/Contents/MacOS/Tables mcp
```

Then ask for something like "Make a table comparing these three quotes". Tables opens by itself if it is closed.

## Trying the canvas prototype

Run `cargo run --locked -- --canvas` on macOS. The canvas starts with Revenue and Summary. It leaves your saved tables alone and discards the session when you close the window.

- Click **Add Table** to create a blank table with four columns and six rows. Start typing in A1.
- Drag a title to move a table. Drag empty space or scroll to pan. **Reset layout** arranges all tables again and keeps your edits and table sizes.
- Drag the bottom-right handle to add or remove whole rows and columns. Shrinking stops at occupied cells and cells explicitly referenced by formulas.
- Select Revenue B2, type `5000`, and press Return. Summary B2 should change from $12,000 to $12,200.
- To build that formula yourself, select Summary B2, type `=SUM(`, drag from Revenue B2 to B5, then type `)` and press Return. The formula reads `=SUM(Revenue::B2:B5)`.
- Double-click a title or click its pencil to rename a table. Names must be unique, ignoring case. Rename Revenue to **Net sales** and press Return. Summary B2 updates to `=SUM('Net sales'::B2:B5)` and keeps the same value.
- Double-click a cell or click the formula bar to edit the existing input. Escape cancels the edit.

The prototype renders up to 26 columns and 100 rows per table. All tables share a temporary calculation sheet with a combined limit of 702 columns. `COLUMN()` is unavailable because the temporary column numbers differ. Run `cargo test --locked canvas` for the interaction and calculation tests.
