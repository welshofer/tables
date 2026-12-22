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

Run `cargo run --locked -- --canvas` on macOS. The first launch opens **Sales overview** with two linked tables. Later launches reopen your last canvas. Each canvas remembers table positions and sizes, column widths, formatting, formulas, filters, frozen headers, linked charts, selection and pan. The workspace also remembers the window size and open sidebars.

Tables autosaves locally to `~/Library/Application Support/app.tables/canvases.json` about 400 ms after a change. Look for **Saved** in the footer. Closing or quitting commits the current cell or valid rename and saves immediately. The workspace is separate from ordinary Tables documents and folder sync. Only one instance can open it at a time. Scripted and headless previews always use a temporary workspace.

### Canvases and tables

- Click the compose button in the left sidebar to create a canvas with one blank table. Type a name and press Return. Use the pencil to rename it. Search matches canvas and table names.
- Click a canvas to switch projects. Right-click to duplicate or delete it. Right-click an entry in **Recently Deleted** to recover it or delete it permanently.
- Click **Add Table** for a blank table with four columns and six rows. Drag its title to move it. Drag the bottom-right handle to add or remove rows and columns. Shrinking stops at occupied cells and cells explicitly referenced by formulas.
- Shift-click or Command-click titles to select multiple tables. Drag one to move the group. Open **Arrange** to align two or more tables or distribute three or more with equal gaps. Press Escape to deselect.
- Drag empty canvas space or scroll to pan. **Reset layout** arranges the tables and charts again and keeps their sizes and edits. Drag the canvas name or unused top toolbar space to move the window.

### Selection and formatting

- Drag across cells, row numbers or column letters to select a range. Shift-click to extend it. Click the top-left grid corner to select all cells in a table. The footer counts filled cells and shows the sum and average of numeric selections.
- Drag the divider between column letters to resize a column. Double-click the divider to fit its contents.
- Use the top toolbar for number format, bold, italic and alignment. Open **Format** for decimals, text color and fill. Selecting a table title switches the inspector to arrangement and table styles.
- Right-click a cell or selection to cut, copy, paste, sort, clear contents or formatting, or insert and delete rows and columns. A cut pasted into another canvas leaves the original cells intact.
- Right-click a heading to freeze the first row or column while panning. Use **Filter by** on a column to show a single displayed value, blanks or nonblanks. Each table supports one filter. Click **Clear filter** in its title to restore all rows. Selection totals, copying and charts use visible rows. Formulas still read hidden cells at their original addresses.

### Linked charts

Select Revenue A1 through D5 and click **Add Chart** to compare sales, costs and profit by channel. A chart follows changes to its source values, including calculated results. With one cell or a table title selected, **Add Chart** uses the table and skips a recognized closing total.

Drag inside a chart to move it or nudge it with the arrow keys. Drag an **edge** to change one dimension or a **corner** to change both. The opposite side stays fixed. The plot, labels and legend adapt while you drag, and the footer shows the size in points. Press Escape during the drag to undo it.

Select a chart and choose **Chart type** in the right sidebar. **Column** (the default), horizontal **Bar** and **Line** show all numeric series. **Pie** and **Donut** show one series chosen under **Values**. They use positive values from visible rows. With more than eight categories, the seven largest get their own slices and the rest share **Other**. Switching types keeps the chart in place and preserves its full source range.

Click **Edit Data** to see the matching series or slice colors in the table. Drag across another range to preview it. Click **Done** to keep the change or press Escape to cancel. Each chart uses one rectangular range from one table. Removing a chart leaves its data intact.

Chart size, position, type and series selection autosave with the canvas. Charts saved before resizing was available open at 424 × 260 points. Builds predating the chart type picker cannot open the current workspace format.

### Linked formulas

Select Revenue B2, type `5000`, and press Return. Summary B2 should change from $12,000 to $12,200. To build the formula yourself, select Summary B2, type `=SUM(`, drag from Revenue B2 to B5, then type `)` and press Return. Double-click a cell or use the formula bar to edit an existing formula.

Select a formula cell to see its references in the formula bar and matching outlines in the source tables. Click **ƒx** to search functions by name or description. Click a result or press Return to insert it, then drag across the cells to use as its argument.

Double-click the Revenue title or click its pencil. Rename it to **Net sales** and press Return. Summary B2 updates to `=SUM('Net sales'::B2:B5)` and keeps the same value. Table names are unique within a canvas, ignoring case. Formulas refer to tables on the same canvas.

The prototype renders up to 26 columns and 100 rows per table. Each canvas uses a temporary calculation sheet with a combined limit of 702 columns. `COLUMN()` is unavailable because the temporary column numbers differ. Run `cargo test --locked canvas` for the interaction and calculation tests.
