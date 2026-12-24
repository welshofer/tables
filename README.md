# Tables (personal fork)

This is an independent fork of [Tables](https://github.com/taylorotwell/tables), a beautifully simple, native spreadsheet for macOS by [Taylor Otwell](https://github.com/taylorotwell).

Taylor calls Tables "Apple Notes for Excel." What we love is how well he delivers on that promise. Select a few numbers and their sum and average are right there. Start a formula and click the cells you want to use. Even an agent's edits can be undone one step at a time with Command-Z.

It takes real care to fit that much into an app that still feels as inviting as a blank note. **Thank you, Taylor, for building Tables and sharing the source.** We want to keep that simplicity in everything we add.

## What's in this fork

We're keeping a separate fork so we can try ideas for our own workflows without asking Taylor to take them on.

For a separate Mac app, [build Tables Local](#getting-tables). To connect a spreadsheet, see [Google Sheets](#google-sheets). No Google account is needed to work locally.

### Everyday editing

**Quick Actions.** Press Command-K and type a few words like `fit columns` or `rows mint`. Use the arrow keys and Return, or click a result. Escape closes the panel.

**Start from a template.** Shift-Command-N opens a chooser for Taylor's four original examples. Each choice makes a fresh table, even if you’ve edited or deleted the original. Command-N still opens a blank table.

**Go to a cell.** Press Command-L or click the address beside the formula bar. Type an address in the current table, such as `G40`, `B2:D20` or `B:C`, and press Return.

Tables remembers where you scrolled in each table while the app stays open. On your Mac, reopening the app restores the last table, zoom and sidebar setting.

Tables saves as you work. If local storage is unavailable, keep the app open and fix the storage problem. Tables retries automatically, or you can click **Retry** or press Command-S. If a normal close or quit still can’t save, the Mac app asks before discarding unsaved changes.

**Select data.** Shift-Command-A selects from A1 through the last used row and column. Use **Table → Select Rows** or **Select Columns** to expand an existing range.

**Find in Table.** Press Command-F, type part of a value or formula, and press Return. Command-G advances to the next match, and Shift-Command-G goes back. Escape returns to the grid.

**Paste Values.** Shift-Command-V pastes the results captured at copy time, without shifting formulas or replacing the destination’s formatting. Regular paste still carries formulas and styles.

### Import and export

**Import files.** Open a UTF-8 CSV or tab-separated file with Command-O. Tables recognizes consistent semicolon-separated CSV rows and accepts a first line such as `sep=;` or `sep=,` to choose the delimiter explicitly. It reports incomplete quoted fields or files beyond 702 columns or 100,000 rows instead of importing a partial table.

To share just part of a table, select the cells and choose **File → Export Selection as CSV** or right-click and choose **Copy Selection as CSV**. Both use displayed values, not formula source.

### Charts and table styling

**Chart a selection.** Select a row or column of 2–64 numbers and click the chart icon next to the formula bar, or press Command-Shift-K. For category labels, include the column to the left. Switch between bars and a line to compare amounts or see a trend. The chart follows your selection without changing the table. For a trend line that stays in a cell, use Taylor's `SPARK` function.

Click **Pin Chart Range** to keep plotting the same cell addresses while you edit. The chart still recalculates. Click its range to jump back to the source cells. Unpin it, close the chart or switch tables to follow the selection again.

**File → Export Chart as SVG** saves the whole series, including labels below the visible part of the inspector, in a scalable image. It uses the pinned range if there is one.

**Alternate row colors.** Choose **More → Alternating Rows** to give the table a subtle stripe in Graphite, Mint, Sky or Lavender. Bands grow with the data and sit underneath your own cell colors. Choose **Plain** to remove them.

**Fit columns.** Select several columns and choose **Table → Fit Selected Columns**. Double-click a divider to fit a single column.

**Insert Total** needs empty, formula-ready cells below the numeric columns. If any destination is occupied, the whole selection is left alone.

To use a result elsewhere without inserting a formula, click a total in the footer in taller windows or right-click a selection and choose **Copy Calculation**. The menu shows the results before you copy.

### Mac workspace

In narrow windows, use **More → Alignment** to align cells. The wider toolbar also offers one-click alignment and Find.

**Zoom.** Use Command-Plus and Command-Minus to scale the workspace from 80% to 120%. Command-0 or a click on the zoom percentage restores actual size.

On macOS, the sidebar uses native vibrancy and the selection footer uses Liquid Glass. In short windows, totals float on a solid background to leave space for the grid. **Reduce Transparency** or **Increase Contrast** switches both surfaces to solid backgrounds. Increase Contrast also strengthens grid lines and labels without changing your cell colors.

## Google Sheets

**Open a Google Sheet (Mac).** Choose **File → Open Google Sheet**, paste the address of a tab from your browser (including `gid=`), and click **Open**. This makes a new local copy in your usual Tables storage, including any folder you sync. It imports entered values and formulas, including date and percent display hints, but not other styles, other tabs or Google-only calculations. Opening never writes to Google.

### Set up access

This optional feature uses [Google Cloud CLI application default credentials](https://cloud.google.com/docs/authentication/set-up-adc-local-dev-environment). Install `gcloud` in `/opt/homebrew/bin` or `/usr/local/bin`, enable the Sheets API in your Google Cloud project, and create a Desktop OAuth client. Keep its downloaded file outside this repository. Sign in once in Terminal:

```sh
gcloud auth application-default login --client-id-file=/path/to/client.json --scopes=https://www.googleapis.com/auth/spreadsheets.readonly
```

This sets the Google Cloud CLI's local application default credentials, which other apps may also use. Imports are limited to 50,000 entries, 8 MB and the range A1:ZZ100000.

### Refresh and resolve conflicts

**Refresh** brings changes from that tab into the imported table in one undoable step. If both copies changed, Tables asks before combining edits by cell address. Cancel if either copy has been sorted or rows or columns have moved. If both copies changed the same cell differently, refresh stops before changing anything. The link lasts until you choose **Unlink**, quit, delete the table or replace it through folder sync. Your local copy stays in Tables.

On a linked table, **More → Open in Google Sheets** takes you back to that tab. **Copy Google Sheets Link** copies its address without changing anyone’s access.

After a conflict, **Keep Google Copy** saves the incoming version as a separate, unlinked table for comparison. The original keeps your edits and undo history. **Dismiss** discards only the incoming preview.

### Send changes or enable two-way sync

**Send Changes** is optional. To enable writes, sign in using the same command with `https://www.googleapis.com/auth/spreadsheets` instead of the read-only scope. Check the tab name and ID, then use **Previous** and **Next** to review each proposed change before you confirm. Quotation marks distinguish text from a formula. **Cancel** leaves both copies alone.

Tables sends only changed cell inputs by address (up to 500 changes or 512 KB). It does not add rows or columns, copy styles, or preserve rich text runs on edited cells. Avoid concurrent edits: Tables checks Google before sending and reads back afterward, but Google doesn't lock the tab between those requests. Refresh if the result is uncertain.

**Live Sync** is off by default. With write access and no unsent changes, choose **Live Sync → Enable Live Sync** on an imported tab. While that table is open, Tables checks Google every 30 seconds and sends cell changes after two quiet seconds. This includes clears, undo and changes by connected agents. Avoid sorting or moving rows in either app during live sync.

Choose **Sync Now** to send pending changes or check Google immediately. Conflicts and errors pause automation. **Pause** stops future requests, not a send already underway. Wait for changes to finish before quitting: links and unsent requests do not resume on launch.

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

**Run this fork alongside the original.** With Rust and Xcode installed on macOS 27, run `scripts/mac-app.sh --personal` to build `dist/Tables Local.app`. For development, use `cargo run --locked --features personal`. This variant has separate local storage, a separate `tables-local` agent connection and no upstream updater. It does not copy your existing tables. Pick a different sync folder to keep the two libraries independent.

The original build mode (`cargo run --locked` without `personal`) still uses the original app's local storage. Do not run both against the same library at once.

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
