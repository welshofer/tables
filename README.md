# Tables (personal fork)

This is an independent fork of [Tables](https://github.com/taylorotwell/tables), a beautifully simple, native spreadsheet for macOS by [Taylor Otwell](https://github.com/taylorotwell).

Taylor calls Tables "Apple Notes for Excel." What we love is how well he delivers on that promise. Select a few numbers and their sum and average are right there. Start a formula and click the cells you want to use. Even an agent's edits can be undone one step at a time with Command-Z.

It takes real care to fit that much into an app that still feels as inviting as a blank note. **Thank you, Taylor, for building Tables and sharing the source.** We want to keep that simplicity in everything we add.

## Why we forked Tables

We're keeping a separate fork so we can try ideas for our own workflows without asking Taylor to take them on.

**Chart a selection.** Select a row or column of 2–64 numbers and click the chart icon next to the formula bar, or press Command-Shift-K. For category labels, include the column to the left. The bar chart follows your selection without changing the table. For a trend line that stays in a cell, use Taylor's `SPARK` function.

We also plan to improve everyday editing and keyboard navigation, and to read data from Google Sheets and write changes back.

## Features in the original project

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

## Getting Tables

For the original app, [download Tables from Taylor's releases](https://github.com/taylorotwell/tables/releases/latest/download/Tables.zip), unzip it, and move it to your Applications folder. It requires a Mac with Apple silicon.

This fork is available as source. To run it on a Mac with Rust installed, use `cargo run --locked` from the repository root. It uses the same local storage as the original app.

## Connecting agents to the original app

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
