# Tables (personal fork)

This is an independent fork of [Tables](https://github.com/taylorotwell/tables), a beautifully simple, native spreadsheet for macOS by [Taylor Otwell](https://github.com/taylorotwell).

Taylor calls Tables "Apple Notes for Excel." What we love is how well he delivers on that promise. Select a few numbers and their sum and average are right there. Start a formula and click the cells you want to use. Even an agent's edits can be undone one step at a time with Command-Z.

It takes real care to fit that much into an app that still feels as inviting as a blank note. **Thank you, Taylor, for building Tables and sharing the source.** We want to keep that simplicity in everything we add.

## Tables Canvas for Mac

**Canvas is the default Mac window in this fork.** Put several tables and charts on one canvas, drag them into place, and use formulas that refer to other tables. The right inspector follows the selected cells, tables or chart. See [Using Canvas](#using-canvas) for examples.

With Rust and Xcode installed on macOS 27, build and open the fork from the repository root:

```sh
scripts/mac-app.sh --personal
open "dist/Tables Canvas.app"
```

`cargo run --locked` opens the same editor in development. Both forms of `scripts/mac-app.sh` build Canvas; `--personal` always signs just for this Mac. Neither checks for upstream updates. For Taylor's original app, use [his releases](https://github.com/taylorotwell/tables/releases/latest).

**TestFlight.** `scripts/testflight.sh` builds the same app for TestFlight and sends it to App Store Connect with the account that Xcode is signed in to. `--check` stops before that and leaves the signed package in `target/store/package`. It needs XcodeGen (`brew install xcodegen`) and an app for `com.welshofer.tables` in App Store Connect. Commit first, because the build number counts commits. That app runs in Apple’s sandbox, which makes a few things different:

- It has its own library. The first time it opens, it copies the one of the app you built yourself, with its images and Google links, and leaves that as it is. From then on each app keeps its own.
- It only reaches files you open, drop or choose in a dialog, and it can’t change the settings of assistants. **Help → Agents… → Copy Command** gives the command to add there.
- macOS may ask once whether it may use the Google sign-in that the other app keeps in Keychain.

| Window | Storage | Google Sheets |
| --- | --- | --- |
| **Canvas** (default) | The Tables Canvas v4 workspace, including table layouts, charts, images and Google links | Import a spreadsheet as one canvas with a table per tab, bring in later edits, and send yours when you choose. |
| **Classic** (`--classic`) | The independent Tables Local library and its optional sync folder | [Open, refresh or send changes to a single tab](#google-sheets-in-classic). The session link ends at quit. |

## Google Sheets

Click **Google Sheets** at the bottom of the Canvas sidebar, or choose **File → Google Sheets** if the sidebar is hidden. Choose **Sign In with Google** if prompted. No account is needed to work locally.

Search files you’ve already shared with the app, or choose a file from Drive. **Import** creates a canvas, marked with a cloud in the sidebar. **Open Canvas** returns to the existing local copy without overwriting edits. **Refresh** refreshes the file list, not the cells. A saved link identifies the spreadsheet and tabs; nothing is sent until you ask.

**Bring in later edits.** Choose **File → Update from Google Sheets**, or right-click the canvas in the sidebar. Tables takes what changed in Google and keeps what you changed here. Updates to bold or colors leave automatic number formats and decimal preferences alone. When the same cell changed in both places, your version stays and a list opens with both versions side by side. **Use Google’s** takes the other one. A new tab becomes a table at the right, a renamed tab renames its table, and a table whose tab was deleted stays on this Mac, unlinked. One Undo reverses the whole update. An update never sends anything. **Compare with Google Sheets** lists every cell that is different here since the last update. Click one to go to it, or take Google's version. **Open in Google Sheets** shows the current table's tab in your browser.

Inserted columns with unique, unchanged headings keep your local edits, notes, pivot fields, charts, filters and highlighting with their original columns. Columns without those headings, columns reordered in Google Sheets and locally changed headings keep the existing cell-by-cell update.

**Let it run by itself.** **File → Sync Automatically** is off at first and set for each canvas. **Get Updates** takes what is new in Google Sheets about every 20 seconds while the canvas is open. **Get Updates and Send Edits** also sends yours. If a cell was changed on both sides, sending pauses and the footer says **Sync paused**. Click it, choose which version is right, and it goes on. Undoing an update that came from Google pauses it too, so Google Sheets keeps its version. Try it on a copy of your spreadsheet first.

**Send your edits.** Choose **File → Compare with Google Sheets**, check the list, and click **Send**. Tables reads the spreadsheet first. If anyone changed it since your last update, nothing is sent, and the list shows what is new. Afterwards it reads the spreadsheet again and only counts cells Google confirms. Values, formulas, number formats, notes, checkboxes, lists of choices and how a cell looks are sent: bold, italic, underline, strikethrough, size, colors, alignment and wrapping. Only what you changed goes there. Column widths, table names, merged cells, images and what you hide stay on this Mac, and so does a formula that reads a table Google doesn't have. A new table goes there when you choose **File → Add Table to Google Sheets…**, which makes a new tab for it. Deleting a table here never deletes a tab. Cells that Google calculates with functions Tables doesn't support are never replaced.

**Move rows and columns.** Rows and columns of a linked table move as in any other table. **Compare with Google Sheets** then lists them with **New order**, and **Send** moves them there too, as a whole and with everything in them, even what only Google can calculate. **Use Google’s** puts them back. Changes that arrive in the meantime find their rows and columns where they are here. If someone moved or inserted others at the same places in Google Sheets, the table takes the order from there, and the bottom of the window says so. Merged cells, a protected range or a filter there can keep rows or columns in place; then nothing is sent, and you are told why. Rows and columns stay in place from where a pivot table begins in Google Sheets. Tables from Google Sheets are still sorted there, not here.

Google Sheets has no way to lock a spreadsheet, so an edit someone makes in the second between reading and sending could be replaced.

Canvas imports values, supported formulas, cross-tab references and basic formatting. Formulas that Tables can't calculate, or that come out differently here, use Google's calculated values. Merged regions, Google charts and advanced formatting aren't recreated. Cells you merge here stay separate in Google Sheets and look the same there as before; formatting a merged cell formats all of them. If an update puts something into a cell that a merged one covers, the merged cell comes apart and the bottom of the window says so.

**Pivot tables.** A pivot table arrives as the values Google shows. Next to them, Tables adds one of its own with the same fields, such as “Overview (live)”, which follows your data here at once. The one in Google Sheets is never changed, and yours is never sent. It is only added if it comes to the same numbers as Google’s. Otherwise the values stay on their own and the inspector says why: Tables has no counterpart for a formula typed into a pivot table, for groups put together by hand and for a few ways to group dates. A canvas from before gets its pivot tables with the next **File → Update from Google Sheets**, as a step of their own to undo. When someone changes the fields in Google Sheets, updates bring that along until you change them here. If you delete one here, it doesn’t come back. If Google’s reads all rows down to the last one, rows added below them later also count here, even where its range in Google has to be extended first. One that is sorted by the values of a single column there is sorted by its totals here.

For a new Google client, enable the Drive, Sheets and Picker APIs, configure the `https://www.googleapis.com/auth/drive.file` scope and create a Desktop OAuth client. Keep the client JSON outside this repository. Use **Choose Client JSON** in the Google Sheets panel. The client, account and refresh token are stored in macOS Keychain. **Disconnect** leaves local canvases and client setup intact.

## Classic tables

For the single-table editor, run `cargo run --locked -- --classic` or `open -n "dist/Tables Canvas.app" --args --classic`. This opens Tables Local, not a different view of your canvases. Its `tables-local` agent connection only serves classic documents.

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

On macOS, the sidebar uses native vibrancy. Everything else has a solid background, also the totals that float above the grid in short windows. **Reduce Transparency** or **Increase Contrast** makes the sidebar solid, too. Increase Contrast also strengthens grid lines and labels without changing your cell colors.

## Google Sheets in Classic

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

- Over 180 of the functions you already know, from `SUM` and `IF` to `XLOOKUP`.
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

## Using Canvas

Canvas reopens your last project, including zoom, table positions and sizes, formatting, formulas, filters, frozen headers, charts and sidebars. Only a missing workspace starts the **Sales overview** example. A locked, unreadable or newer-format workspace produces an error instead.

Ordinary canvases that are not open wait to calculate their formulas until you visit them. Canvases with Google links, filters, categories or pivot tables still calculate when the library opens; the saved file is read and checked as before.

The workspace is `~/Library/Application Support/com.github.welshofer.tables.canvas.v4/canvases.json`, for the app from TestFlight inside `~/Library/Containers/com.welshofer.tables/Data`. It autosaves about 400 ms after a pause, and at most five seconds after the first unsaved change even if you keep editing or dragging. An unfinished draft and a drag preview stay out of that save; your committed changes are saved in the background without interrupting them. Encoding and writing run in the background, and an unchanged file isn’t written again. Closing or quitting commits the current cell or valid rename, waits for a save already in progress, and saves your latest changes before closing. Only one instance can open the workspace. The app never merges other libraries on its own. When it upgrades a file from an older version, it keeps the original beside it, for example as `canvases.v5.json`. Canvases from before version 6 keep their arrangement and move to the corner as a whole. Older builds don’t open the upgraded file, so they can’t drop what they don’t know, such as notes and hidden rows. Scripted and headless previews use temporary data.

Images are files of their own in the folder `images` beside the library, each kept once and named by a hash of what is in it. The library only mentions them, so it stays small and quick to save. An image that can’t be stored, on a full disk for example, isn’t added, and the message says why. If one from a canvas file can’t be written, everything else is still saved, and Tables names the image and keeps trying. Back up the library and this folder together. When a library opens, files older than a day are removed that neither it mentions, with **Recently Deleted**, nor any older copy of the library beside it.

If a saved entry is damaged, Tables Canvas keeps the rest of your library, repairs what it can, and says what changed at the bottom of the window. It keeps an untouched copy beside the library and tells you where it is; files that aren’t readable JSON or come from a newer version are never replaced.

After a repair, automatic sending to Google Sheets is off. Review your changes before sending them or turning it back on.

Saving checks the captured library before replacing the old file. Smaller tables keep their remaining highlighting and valid remembered settings, so reopening them doesn’t report a repair.

Saving reaches the disk before replacing the library. If saving can’t finish, a clear message stays at the bottom of the window while Tables keeps trying; closing or quitting asks before discarding anything.

When a library opens without repairs, Tables keeps an independent last good copy if it changed: at most one per day and seven in all. If the file isn’t readable JSON, opening offers the latest readable copy, says when it was kept, and preserves the damaged file beside the library; automatic syncing stays off until you review the restored work.

### Canvases and tables

- Click the compose button in the left sidebar to create a canvas with one blank table. Type a name and press Return. Double-click its name or use the pencil to rename it. Search matches canvas and table names.
- **File → New from Template…** starts a canvas from a **Budget**, **Invoice**, **Checklist**, **Planner**, **Grades**, **Trip**, **Loan** or **Inventory**: tables with example entries, working totals and mostly a chart, all of which you can change. Amounts use the currency chosen in Settings. Command-Z takes the new canvas back.
- **File → Save as Template…** keeps a local starting point. Check the values and notes to include. Visible headings and footer labels start checked; other inputs, hidden entries and notes start unchecked. For a recurring invoice, keep the service names but leave quantities and prices blank. Formulas (even hidden ones), formatting, menu choices, rules, captions, text boxes, charts and images stay. Clearing values resets filters, expands groups and drops pivot fields whose source columns disappeared. The template has no Google Sheets connection or scripts.
- Open **File → New from Template… → My Templates** and choose **Use** to make an independent canvas. Rename or delete templates here. **Recently Deleted** keeps them until you recover or permanently delete them. To replace a template, delete it before saving another with its name. This never changes canvases you already made. Templates live in the `templates` folder beside this library, not in its daily copies.
- In a new **Loan** canvas, select the number beside **Years** and drag the slider from 5 to 40 years. The monthly payment, total interest and balance chart change together. You can also type a term or press Return and use the arrow keys.
- After you delete, undo or redo something, the bottom of the window says what happened and which formulas and charts still used what you deleted. The message leaves when you select something else.
- Click the **i** beside a notice to read the whole message in a scrollable panel, even in a narrow window. **Help → Recent Notices…** keeps the last ten for this app session. Long messages stay longer, and VoiceOver speaks a notice once while it remains on screen; Escape closes the panel.
- When nothing matches a search, clear the search to see everything again. A message about an empty paste leaves your cells unchanged.
- Click a canvas to switch projects, or a table name in the sidebar to jump to that table. Charts, text boxes and images appear below its tables in drawing order; click one to select and reveal it. Search and Command-K find them too. Right-click any object here for the same menu as on the canvas, including renaming, editing, duplicating and deleting. With an object selected, Shift-F10 opens its menu; VoiceOver offers **Menu for Chart**, **Menu for Text Box** or **Menu for Image**.
- Drag a canvas name onto the top or bottom half of another canvas name to put it before or after that canvas. Its menu has **Move Up** and **Move Down**, also through Shift-F10 or VoiceOver’s **Menu for Canvas**. Search moves between the visible matches. The open canvas stays open, the order is saved, and one Undo restores it.
- Right-click a canvas to duplicate or delete it. Duplicates are independent of Google Sheets. Right-click an entry in **Recently Deleted** to recover it or delete it permanently.
- Double-click a chart’s sidebar entry to rename its title, an image’s entry to name it, or a text box’s entry to edit its words. Search results stay still through the two clicks, even when a preview is canceled or another draft is kept.
- Click **Add Table** for a blank table with four columns and six rows. Drag its title to move it. Drag the bottom-right handle to add or remove rows and columns. Shrinking stops at occupied cells and cells explicitly referenced by formulas. When a table grows, what it would cover makes room. What you put on top of a table yourself stays there.
- **Table → Show Title** and **Show Caption**, also in the table inspector, choose what is shown above and below a table. Double-click its caption, or Tab to it and press Return, to write a line of explanation; **Edit Caption…** also works from the cells through Quick Actions. Captions move, copy and save with the table; hiding a title keeps its name for formulas and leaves a corner button to select and move it. The saved format is upgraded, and older canvases still open.
- The toolbar’s **Insert** and **Arrange** menus have the same commands as the menu bar. In narrow windows, labels give way to icons with tooltips, and **More → Align Text** keeps alignment within reach; **More → Quick Actions…** finds any command.
- Control-F5 goes to the toolbar’s buttons, even with macOS Keyboard Navigation off. Tab and unmodified arrow keys move between toolbar buttons; Space or Return opens a menu, and Escape returns to an unfinished cell editor or the cells without changing the selection. A menu leaves an unfinished name alone, and refuses a command if its selection changed while it was open.
- Click the two-bar handle beside the column letters or below the row numbers to add one column or row, or drag it to add or remove several with a live preview. Handles appear on the table in use and the one under the pointer; Escape cancels a drag, and Command-Z undoes the whole change. VoiceOver names the buttons **Add Column** and **Add Row**.
- While you drag to add rows above a footer, an outline marks where the footer will move, and the bottom of the window gives its new row number. Totals move when you release; Escape cancels, and one Undo restores the whole change.
- Point at a column letter or row number and click its small arrow for the same menu as a right-click: add, delete, hide, fit, sort, filter, and table options. Selected headings keep their arrows visible; very narrow columns keep the letter instead. Shift-F10 opens the menu for the current selection, and VoiceOver offers **Menu for Column B** or **Menu for Row 2** as a heading action.
- Shift-click or Command-click titles to select multiple tables. Drag one to move the group. Lines appear where edges or centers meet those of other tables and charts, and what you drag snaps to them. Hold Command to place it freely. Open **Arrange** to align two or more tables or distribute three or more with equal gaps. Press Escape to deselect.
- Shift-click table titles, charts, text boxes, shapes or images to select them together, including in the overview. VoiceOver offers **Add to Selection** and **Remove from Selection**. Drag a selected object to move the selection; arrow keys move one point, or ten with Shift. Locked objects stop the whole move. Dragging empty space still pans, Escape cancels a drag, and Tab visits one object at a time.
- Copy, cut, duplicate or delete a mixed selection in one step. Pasting on another canvas keeps its arrangement; charts use copied source tables, or show that their source is missing or changed instead of plotting unrelated cells. A locked member prevents cutting or deleting the whole selection.
- Command-C, Command-X and Command-V also copy, cut and paste one selected chart, text box, shape, image or function plot, here or on another canvas. Copying the words inside a box copies text instead of the whole box; a locked object can be copied but not cut. Finish or cancel **Edit Data** before copying or cutting a chart.
- Copy, cut or duplicate pivot tables separately. A pasted copy of a pivot chart needs its data chosen again, even if its source has since become a plain table; immediate chart duplication keeps the original source.
- **Arrange → Bring to Front** (Shift-Command-F) and **Send to Back** (Shift-Command-B) put tables, charts, text boxes and images in one shared drawing order. Add Option to move one step forward or backward instead. Selecting or moving an object does not change that order. The same commands are in object menus, and Undo takes back the order without moving anything.
- **Arrange → Lock** keeps a table, chart, text box or image from being moved, resized, edited or deleted. Command-L locks the selection, or unlocks it if everything selected is locked; **Unlock** is also in Arrange and object menus. A small lock marks the handles, and the inspector offers **Unlock**. Locks are saved and can be undone; copying and reading still work. Agents and scripts receive the same locked-object message. Updates from Google Sheets and recalculation still flow into locked tables and their charts.
- **Insert → Shape** adds a rectangle, rounded rectangle, oval, line or arrow. The inspector offers line colors and widths; closed shapes also have fill and text controls, including **Clear Text** without deleting the shape. Shapes use the same movement, resizing, drawing order, duplication, deletion, locks and Undo as text boxes, and are saved with the canvas.
- Press Command-Z to take back any change to your canvases, one action at a time: edits, moves, resizes, sorting, formatting, charts, and canvases you added or deleted. Shift-Command-Z puts it back. Undo shares unchanged cells rather than copying a whole large table for each edit. It lasts until you quit, and can't bring back a canvas you deleted permanently.
- **Edit → Undo** and **Redo** name the action, such as **Undo Typing**, **Undo Paste** or **Redo Move Table**; an unnamed change simply says **Undo**.
- With a table title selected, press Delete to remove the table, Command-D to duplicate it, or the arrow keys to nudge it (add Shift for ten points). Cut, copy and paste work on whole tables too, including into another canvas. Right-click a title for the same commands. The deletion notice counts formulas that still read the table, including INDIRECT and FORMULATEXT. Formulas that read a deleted table show `#REF!` and recover if a table with that name returns.
- **File → Open…** (Command-O), also in Quick Actions, opens an Excel workbook as a new canvas with a table for every worksheet. You can also drop an `.xlsx` file from the Finder. Ordinary formulas remain editable, also those that fill several cells; the message counts formulas kept as saved values. Text styles, number formats, alignment, wrapping and colors come with the cells; colors use the closest canvas palette shade, and unfilled dark text adapts to Light and Dark Mode. Excel’s **General** format stays General, so a formula doesn’t inherit a percentage or date display from another cell. Merged cells stay merged, unless something would be hidden under them. A merged title that is wider than its table ends with it if the workbook would otherwise exceed 702 columns. Open one workbook at a time, separately from CSV files.
- You can keep working while Tables reads and calculates an Excel workbook. Choose **Cancel** at the bottom of the window to stop opening it. If you type or change your selection, Tables waits for you to choose **Open** there before switching canvases. Choosing another file replaces a pending import. Files that arrived while a script was running open in order once it finishes. No partial workbook is added, and Command-Z removes a completed import in one step.
- If up to 2,000 formulas lack saved results, Tables can offer **Calculate a Copy** for simple arithmetic (`+`, `-`, `*`, `/`), `SUM`, `AVERAGE`, `MIN`, `MAX`, `MEDIAN` and `PRODUCT` with known numeric inputs on the same sheet. `COUNT` can use cell references, ranges and unsigned numbers, but not expressions that might hide an error.
  `ABS`, `INT` and `SIGN` work on single numbers. `ROUND`, `ROUNDUP`, `ROUNDDOWN` and `TRUNC` accept a whole number from -15 to 15 for decimal places, not a reference or expression. `TRUNC` can also omit the places argument.
  `SUMPRODUCT` can total quantities times prices, for example `SUMPRODUCT(A2:A8,B2:B8)`. Use two or more explicit numeric ranges with the same number of rows and columns.
  **Cancel** leaves your library alone. The copy is marked **(Calculated)**; **Help → Recent Notices…** lists the original cells calculated locally. Results may differ from Excel. If an input is blank, text, a date, circular or otherwise uncertain, recalculate and save in Excel first. Opening a workbook never changes the original file.
- **File → Import CSV…** makes a table of each file you choose, as does opening a CSV or tab-separated file. You can also drop those files where you want them. **File → Export Table as CSV…** saves the visible rows as they are shown.
- **File → Print…** (Command-P) and **Export as PDF…** first offer Letter or A4 paper, portrait or landscape, and Fit to One Page Wide or 100%. The PDF looks like the canvas in light mode: table styles, fills, highlights, text styles, borders, checkboxes, stars, shapes and charts. Table text can be selected, heading rows repeat on every page, pages are numbered, and images stay sharp. What is in front on the canvas is in front on paper. Finish **Edit Data** with **Done** or **Cancel** before printing a chart. Hidden rows and columns are left out, and rows and merged cells stay whole where possible. Text can run over empty neighboring cells, including onto the next 100% page; numbers that don’t fit show ### instead of losing digits. Tab moves through the options, Space or Return chooses, and Escape cancels without changing the selection.
- Excel imports keep gridline visibility, custom row heights and a frozen first row or column. Rows at the default height or exactly as tall as their wrapped text still grow with the text. When a worksheet splits into tables, only the ones that include that first row or column keep it frozen. Split panes and freezes of several rows or columns aren’t recreated.
- Independent Excel regions separated by empty rows or columns become separate tables, keeping meaningful colored blanks. Original layouts stay together for hidden helper blocks, position-dependent references, conditional totals or blank counts, the column limit, or any changed calculation.
- Excel workbooks without cell styles also keep **General** for formula results rather than choosing dates, percentages or currency automatically.
- Classic Excel **Notes** open as editable cell notes, including on otherwise empty cells. Choose **Insert → Note…** to read or edit one. Tables keeps the text, not author metadata, rich formatting or live discussion threads. **File → Export to Excel with All Notes…** includes every cell note, even in hidden rows and columns, under the author “Tables Canvas”. This choice applies to one copy only. Regular Excel exports, including Share and AppleScript, leave notes out.
- If a formula becomes a value when you open or export an Excel workbook, click the **i** beside the message or choose **Help → Recent Notices…**. The details count the reasons and show up to five addresses in the workbook, not the formulas or their contents. A formula that fills several cells counts once.
- Short lists of plain words stay editable as pop-up menus in Tables and drop-downs in Excel. A list applied to several ranges, such as B2:B3 and B5:B6, leaves the gap at B4 alone. You can still type something else. Lists must fit 100 choices and 255 characters including separators and quotes. Named ranges, enforced validation, formulas, dates, numbers and choices containing commas keep their cell contents without a menu. If any part of a list is unsupported, the full notice counts the omitted list once.
- **File → Export to Excel…** saves the canvas as one workbook, with a sheet for each table, its values, supported formulas, number formats, text styles, colors, sizes, merged cells, and hidden or frozen rows and columns. Formulas whose results fill several cells, such as `=SORT(A2:A9)`, fill them in Excel 2021 and newer, too. Pivot tables and formulas that Excel calculates differently export as values; formula text is saved as its displayed text. Highlighting keeps its current colors, not editable rules. The full notice counts omitted canvas objects. If Excel’s format or size limits would be exceeded, nothing is written and the message explains why.
- Excel gets the first supported **Column**, **Bar**, **Line**, **Area**, **Pie** or **Donut** chart beside each table. Try **Planner**: change the hours for Monday in Excel and the top bar follows the new value. The chart links to the headings, categories and amounts, not the footer. Use one visible, unmerged block with text headings, text categories on the left and a number in each plotted cell. Keep the title and labels to 255 characters each.
- Pie and donut charts link only to the series shown under **Values**. Each row needs a positive amount, with at most eight categories. Charts that combine slices into **Other** or skip nonpositive amounts stay in Canvas. The donut’s center total stays in Canvas too.
- Stacks, mixed series, custom axes, value labels, trends, grouped and pivot tables’ charts, and other chart types stay in Canvas, as do text boxes and images. Keep the `.tablescanvas` file: opening an Excel workbook in Tables brings in the worksheets, not the charts. The opening notice counts worksheets with skipped drawings. Keep the original workbook for charts, images and shapes.
- Tables can save an Excel copy larger than it can open. If the workbook exceeds 64 MiB or an individual part such as a worksheet exceeds 16 MiB, the export message warns you to keep an editable Canvas copy.
- While you’re typing in a cell or the formula bar, **File → Export to Excel…** and **Share → Excel Workbook** include the edit in the copy without committing it here. You can keep typing after saving or canceling. Choosing **Export to Excel** in Quick Actions finishes the edit first.
- **Share** in the toolbar, **File → Share a Copy…** or Shift-Command-E offers an editable canvas, an Excel workbook with supported charts, a PDF including charts and images, or the current table as CSV. Copies are saved locally; no account or access change is needed. The toolbar and shortcut keep a cell draft, and canceling returns to it; finish renaming and chart-data editing before sharing. Share is also searchable in Quick Actions, which finishes the current cell as usual.
- **Includes Hidden Data** in Share means the Excel workbook will also contain hidden rows and columns, filtered-out rows and the contents of collapsed groups. To leave data out, remove it from a separate copy before exporting.
- **File → Export as Canvas…** saves one complete `.tablescanvas` file with its tables, charts, text boxes, images, formulas, styles, notes, rules, pivots and layout, but no Google connection or other canvases. An unfinished cell edit is included without changing the live editor; finish other editors first. Open it with **File → Open…**, from the Finder, or by dropping it to create a new independent copy; one Undo removes the import. The original file is unchanged, and damaged pivot sources are refused.
- Select a table title and paste rows from another app to make a new table.
- **Table → New Table from Selection** copies the visible selected cells into an independent table beside the source. You can also drag the selection’s border onto empty canvas space; an outline previews the whole table, and Escape cancels. The original cells and clipboard stay unchanged. Formulas read the copied cells in the new table, and cells that you didn’t select in the original one; recognized closing totals read the copied visible amounts, with or without a footer. Formats, notes, widths, heights and table style come along, and default rows stay automatic; highlighting keeps its current look rather than its rules. One Undo removes the new table.
- An empty external clipboard leaves your cells alone. Copying a blank cell in Tables and pasting it still clears the destination, with one Undo to bring it back.
- A canvas begins in its top left corner, as in Numbers, and goes on without end to the right and down. At any zoom, the first table there is a quarter inch from the edges. Nothing can be dragged or scrolled past them.
- Drag empty canvas space or scroll to pan. Pinch to zoom, or hold Option and scroll: up zooms in, down zooms out. Zooming back always returns to where you began, until you point, scroll or click somewhere else. **Fit** shows everything without moving it. **Gather** arranges the tables, charts, text boxes and images from the corner on and fits them. **Reset Layout** arranges them at the current zoom.
- Below 25%, table cards take the keyboard instead of unseen cells: typing and Delete leave their values alone, and Return opens the focused table. At a readable zoom, typing brings a selected cell back into view if you have scrolled away.

### Pivot tables

Select a table, or any cell in it, and choose **Insert → Pivot Table**. A new table next to it groups the rows and sums up the numbers: a list of expenses becomes one line for each category with its total. It is always up to date, and formulas and charts can use its cells. Its own cells can’t be typed over, since they come from the source.

Double-click a pivot value, or choose **Show Source Rows** in its menu, to add a table with the source records behind that group, including totals. The new table keeps their headings and formatting as values, follows the pivot’s filters and limits, and is one step to undo.
Its caption says that it is a copy from when the table was created, not a live view of later edits.

**Table → Convert to Plain Table** keeps a pivot’s values and formatting as ordinary editable cells, no longer linked to the source; one Undo restores the pivot. Repeated parent names are filled in so sorting keeps every row in its original group. If a chart or another pivot table reads it, turn off **Subtotals** first, as they would count those as well. Charts keep their group names and values, including numeric group names. Copy cells or the pivot’s title and use **Paste Values** in destination cells to keep the copied amounts and identifiers without copying the pivot definition. Calculation errors remain errors.

Under **Values**, choose **Add Field → Calculated Value…** and type a name and arithmetic, such as `Profit = Sales - Costs`, then `Margin = Profit / Sales`. Calculations use each group’s aggregates, not individual source rows, and totals recalculate the expression rather than adding ratios. Use unique value names; names with spaces can be quoted. Accepted names stay bound to their values when fields or source columns move, or another copy of a source value is added. A calculation can use earlier calculations, but not itself or later ones. Its field menu edits the calculation, changes Show As, or moves it within Values; one Undo reverses an edit. Agents can pass the same definitions as `calculated` in `summarize_table`.

`GETPIVOTDATA("Sales", 'Orders Pivot'::A1, "Region", "North")` reads a result by its group names, even when groups move. Leave out the field/item pairs for the grand total; fields and items can come from other cells. Amounts are combined from their source records, so parent averages stay right. Use the value’s full caption when it appears more than once, and shown names such as “March 2026” for grouped dates; repeated date fields can be named “Date [Month]”. Missing or ambiguous groups give `#N/A`. Clicking a pivot value while typing a formula still writes an ordinary cell reference.
Excel exports write these reads as values; they remain local when sending to Google Sheets.

For a new or empty pivot, **Suggestions** offers up to four useful arrangements, such as sales by month, an average, or several amounts together. Click one to apply it, keeping your layout choices; one Undo restores the previous arrangement. Suggestions disappear once you customize the fields.

Tables picks what is most likely wanted: rows for the first column that repeats itself, and sums for up to three columns of numbers. Change that in the inspector while the pivot table or one of its cells is selected:

- **Add Field** beside **Rows** or **Columns** groups by another column of the source. Several of them group within each other.
- **Add Field** beside **Values** sums up a column. Click the field to count instead, also only numbers or only different values, or for the average, median, minimum, maximum, product, standard deviation or variance. The same column can be there more than once.
- Drag fields between **Rows**, **Columns**, **Values** and **Filter**, or within a list; the insertion line shows where they will land. Click a field for the same moves in its menu, including with the keyboard or VoiceOver. The × takes it out.

In a value’s menu, **Show As** shows a share of the grand, row, column or parent total, a running total, a difference or percent difference from the previous group, or a rank (largest is first). Comparisons follow the innermost row groups, starting again inside each parent, or columns if there are no rows; a zero denominator leaves a blank. Add a value twice to see its amount and its share together. Agents use the same `show_as` choices in `summarize_table`.

Pivot totals add decimals accurately and keep small remainders; ranks are plain whole numbers, and differences between dates are numbers of days. **% of Parent Group** uses the outer column group when there are no row fields, and becomes **% of Grand Total** if moving fields removes the parent. A calculated total that nearly cancels may ask you to choose **Values** instead of showing unreliable shares.

In a row or column field’s menu, **Sort** orders names or a value, and **Show** keeps the top or bottom 5 or 10 groups by a value. **Filter → Add Field** gives a checked list of source values: new values count unless you used **Deselect All** to choose only specific ones. Agents can give each group `sort` and `top` options (with any positive count and a zero-based value index) and add `filter` entries to `summarize_table`, including numeric and date rules.
Choose **Top…** or **Bottom…** to type another number of groups. Sort and Show list each aggregation once even when it is also shown as a share; the inspector explains that the source table’s filter does not exclude records from the pivot. Field changes pan only as needed to keep a growing pivot in view, without moving objects or changing zoom.

Limits leave out unselected groups, so totals cover only what remains. Combining the rest into **Other** isn’t available yet: turn off **Include Other** or choose **All** if an older choice requests it. Filter lists leave out totals and rows with no field or value data, whether or not there is a header row; filters whose source column is gone are ignored.

A pivot that reads another pivot follows each generated column by its heading and date grouping. A field or filter whose column disappears is ignored until that column returns, even after sorting the source groups or reopening the canvas. Duplicate headings keep their order within the same-name group; give independent measures unique source headings before rearranging them. If the number of duplicate columns changes, the pivot asks for unique headings rather than guessing.

**Layout** in the inspector chooses grand totals at the right and bottom, repeated group names and zeros for blank values; undefined comparisons still stay blank. Turning totals off hides their cells without changing references. New pivots fit their column widths until you resize them yourself. Agents can give `summarize_table` the same `layout` choices.

**Subtotals** in **Layout** adds a row or column such as “West Total” for each group that has others within it. The menu of a field does that for one level. A subtotal comes from the source records, so an average is the average of all of them. Differences and ranks leave subtotals blank, and charts and other pivot tables that read this one don’t count them again; if you delete its source while they do, it becomes an ordinary table without them. Agents can give a group `subtotals`.

**Source Rows** at the top of the inspector says which rows of the source count, if there is something else above or below them. Type the row with the headings and the last one, such as `3-40`, or `3-End` for everything after it, or `All`. The last two leave out a total that closes the table; in rows that you name, it counts like any other. Rows that you add between them, delete or move to their category take the last one along.

**Insert → Chart** uses pivot groups as category names and values as series, leaving out grand totals. Several row fields are named together (“North · March”), and a chart of all groups follows when they appear or disappear. A pie or donut keeps its chosen value when other values move or are removed.
If a selected range’s groups disappear or no longer fit one rectangle, the chart asks you to choose a new data range instead of showing unrelated values.

Click a date field in **Rows** or **Columns** to group it by **Day**, **Week**, **Month**, **Quarter**, **Year** or **Weekday**, and by **Hour** if there are times. **Month of the Year** and **Quarter of the Year** bring the same months of all years together. A new field starts with what fits its dates best. Add the same field again for months within years. **Group Numbers by Range** puts numbers into groups of the size you type: with 10, the number 9.99 is in **0–10** and 10 is in **10–20**.

Times without dates offer **Hour**, with names such as “9 AM”; durations stay unique or use number ranges, and the same number field can appear twice with different range sizes. Press Return to keep a range size or Escape to cancel it; unfinished drafts end when you leave the field or undo, and never follow a field that moves or goes away.

Decimal range borders use the same rounding as **FLOOR**.

A row with totals at the end of the source isn’t counted again. Closing Sum, Average, Minimum, Maximum and Count formulas use only cells above in their own column, including separate cells with gaps; they stay out of pivot tables and automatic charts, even with one item, and stay in place when you sort. Sorting keeps formulas with the amounts they read; sorts that would separate a formula’s range or make a data row look like a total are refused before anything moves. Other calculations stay data, and “Grand Total” is a closing label too. For other totals, turn on **Table → Footer Row** for the source; its charts follow rows added above the footer. When columns are added to the source or deleted there, a pivot table goes along. Copied together with its source, it reads the copy. If you delete the source, it stays as an ordinary table with what it showed last, as if you had converted it.

### Categories

Categories keep the rows of a table together by what is in a column, with a summary row above each group, as in Apple Numbers.

- Select a cell in the column and choose **Organize → Add Category for “Channel”**, or right-click the heading of the column. The rows move to their groups for good, as when you sort them: formulas, charts and pivot tables follow, and one Undo takes them back. Blank values come last. The header row and the footer stay outside, and a closing total becomes the footer, so that new rows go above it.
- A table can have up to three categories, such as months and then channels. **Organize → Category Options…** opens them on the inspector’s **Organize** page. There you add and remove them, turn one to descending, and group dates by day, week, month, quarter or year. Clear **Group Rows** to turn them all off, and check it to have them back as they were. The rows stay where they are when you remove categories or turn them off.
- A summary row has the name of its group, the number of its rows, and what sums up the columns. Click it below a column and choose **Subtotal**, **Average**, **Minimum**, **Maximum**, **Count** or **None** for all groups of that level. Only columns with currency start with a subtotal. Summaries count the rows that a filter lets through, and a group without any is left out.
- Click the name of a group to collapse or expand it, and Option-click it for all groups of that level. **Organize → Collapse All Groups** and **Expand All Groups** are for the whole table. Collapsed rows are out of sight like filtered ones: copying, filling, finding and formatting leave them out. Formulas, charts and sorting go on using them. What is collapsed is saved.
- With the keyboard, the Up and Down arrows also stop at summary rows. There, Left collapses and Right expands, with Option for the whole level. Space or Return does either, Tab goes on to the summaries, where Return opens the choices, and Escape goes back to the cell.
- When you enter another value in a category’s column, the row moves to that group and the selection goes with it. After a new row at the end, Return and Tab go on to a blank row there, so that you can type one row after the other. A row that you add above or below another one begins with its values. Drag rows by their headings into another group, or use **Move Rows Up** and **Move Rows Down** in the **Table** menu, and they take the values of the rows there. Sorting stays inside the groups; sorting by a category’s own column turns the groups.
- A row that comes to another group joins the ranges it comes into, like an inserted one. It stays where it is, as a group of its own, if moving it would pull apart a range that a formula, a chart or a highlighting rule uses, or if the canvas is linked to Google Sheets. A message says why, and a new category that would do so is refused.
- Printing and PDF show the groups as they are on screen. CSV, Excel and Google Sheets get all rows, also those of collapsed groups, but no summary rows. Cells merged within a row go to its group with it; unmerge those that span several rows first. Locked tables stay as they are, and pivot tables have groups of their own.

### Selection and formatting

- **Insert → Total → Sum** (Shift-Command-T) totals selected columns below all the table’s data or in its footer, or a single selected row to its right; **Average**, **Minimum**, **Maximum** and **Count** work the same way. Existing matching totals are selected instead of repeated, and closing totals never count twice. Empty cells find the visible numbers above or to the left, skipping rows and columns hidden by hand or a filter; a visible gap ends the run, and hidden rows and checkboxes aren’t counted. Occupied cells aren’t replaced, row totals stay in their row, and one Undo takes back new totals. If cells between totals are occupied, only the first total is selected so Delete won’t clear other data. A filter that would hide the result must be changed or cleared first. The shortcuts leave an unfinished edit alone; choosing a total from Quick Actions works too.
  A column total inserted while a filter is on uses **SUBTOTAL** and says that it follows visible rows, including when the filter changes or is cleared. Existing matching totals are reused, and unrelated formulas and notes stay.
  Insert a total again to update a closing subtotal in place, including from the next blank row. It keeps its original range across missing values; older separate-run totals can be updated too. Notes and compatible number formats stay, and one Undo restores the previous total.
- **Table → Convert Formulas to Values** keeps the current results of selected visible formulas as fixed numbers, text or TRUE/FALSE values without using the clipboard. Formatting and notes stay. It skips errors, links, controls, merged cells, sparklines and formulas that fill multiple cells. Command-Z restores the formulas in one step.
- Drag the dot at the corner of a selection to fill more cells. Scroll meanwhile to go on past the edge of the window. Numbers, dates and names such as *Week 1* or *Mon* go on, formulas follow their cells, and anything else repeats. Double-click the dot to fill down beside the next column. **Table → Fill Down** (Control-D) and **Fill Right** (Control-R) copy instead.
- **Table → Autofill Cells** does the same as the dot from the menu: **Autofill Down** (Control-Shift-D), **Autofill Right** (Control-Shift-R), **Up** and **Left**. Select the first cells of a series together with the empty ones to fill. If you only select the first cells, it goes on as far as the column beside them does, or else to the end of the table. It never writes over anything.
- Two cells say how far apart the next ones are: 1 and 4 go on with 7 and 10, and *Mon* and *Wed* with *Fri*. One number alone repeats, while one date, day, month or numbered name goes on by one. Autofill knows calendars: January 31 and February 28 go on with March 31, *January 2026* with *February 2026*, *Q4 2026* with *Q1 2027*, and *2025/26* with *2026/27*. *INV-0099* goes on with *INV-0100*, *1st* with *2nd*, *A* and *B* with *C*, and *5 km* and *10 km* with *15 km*.
- Drag a selection’s thin border to move its cells, including to another table; hold Option when dropping to copy. The outline follows scrolling, Escape cancels, and one undo restores both tables. Hidden destinations use exact lists in simple totals; partial or unsupported formula and chart ranges, filters, and Google-linked canvases are refused before any cells change. Scroll with the wheel during a drag; automatic edge scrolling is not yet available.
- Border dragging moves the cells selected now: whole-row or whole-column formulas become fixed ranges of those moved cells. Result cells in ordinary conditional-total or lookup ranges stay in place; other cells can move when their explicit references can follow.
- Computed or dynamic result ranges keep the old cut-and-paste behavior rather than following moved cells; adjust those formulas yourself before moving their data.
- The fill dot is hidden while the border is being dragged, then returns when the drag ends.
- Every command is in the menu bar, dimmed when it doesn’t apply to what’s selected. Commands finish a cell edit first; if a filter then changes the selection, nothing else is changed and you can choose the command again. Press Command-K for **Quick Actions** to find any of them by typing a few letters. Type a cell such as `B120`, a range or a table’s name there to go to it. Option with an arrow key adds a row or column on that side of the selection.
- Opening **Quick Actions** leaves what you’re typing alone; Escape returns to the same field and cursor. Choosing a command that changes the table finishes your entry first, as a separate Undo step.
- To log a fixed value, select one empty cell and choose **Insert → Date and Time → Current Date**, **Current Time** or **Timestamp**. You can also press Command-K and type `timestamp`. A timestamp widens a default column if needed, but keeps a width you set. These are local date and time values you can sort or use in formulas. They stay fixed when the sheet recalculates; use `TODAY()` or `NOW()` instead for a changing value.
- While you type in a field, **Edit → Delete**, **Undo** and **Redo** act on that text, not the cells or object behind it. Unrelated editing commands are dimmed while you write a note, caption or text box, or set a number or size in the inspector; text box styling and commands for looking around remain available.
- **Help → Keyboard Shortcuts** lists the menu shortcuts and ways to move, edit and zoom, grouped by category. Search by command or by keys such as “command shift t,” “option up” or “command -,” use the arrow keys to read the list, and press Escape to return to the same unfinished cell, note, text box, name, caption or inspector field and cursor; VoiceOver reads the selected shortcut. Control-F5 goes to the toolbar; F6 moves between the canvas and inspector.
- **Tables Canvas → Settings…** (Command-comma) chooses the appearance, currency for new **Currency** formats, new tables’ size and header row, and text completion. **Done** saves these choices on this Mac, independently of the library; existing tables and formats stay as they are. **Cancel** or Escape returns to an unfinished cell, name or caption with its focus and selection preserved.
  The centered panel has segmented Appearance and Currency choices, checkboxes and rounded number fields; **Done** is the default button, while Space activates a focused **Cancel** button.
- Arrow keys, Return and Tab move between cells and keep the active one in view. Return in the last row adds a row, and so does Tab from the last cell, unless that row holds totals. After a run of Tabs, Return goes back to the column where you began. Command with an arrow jumps to the edge of the data, and Shift extends the selection. Command-A selects the table’s cells, and pressed again selects every table.
- Press Escape from a cell to select its table, then Tab or Shift-Tab to visit tables, charts and text boxes. Escape returns to the cells you left; Return edits the selected object. Press F6, or choose **View → Focus Inspector**, to reach the inspector, Tab through its controls, and press F6 to return without changing the selection. This also works with Keyboard Navigation off in System Settings, and VoiceOver follows each selected object.
- New rows go on like the ones above. They look the same, with currencies, checkboxes and highlighting rules, and as soon as you enter something, they get the formulas that the two rows above share. Rows with totals and rows that differ from each other don’t go on.
- While you type text, the nearest matching text in the same column offers its ending as selected text. Return or Tab accepts it, typing replaces it, and Delete declines it. Hidden rows, headings, totals, numbers, formulas and entries starting with an apostrophe aren’t used, even as sources for other entries. Equivalent accent spellings match on Mac, and your typed spelling is kept. **Edit → Complete While Typing** turns this off and remembers your choice. Typing a fraction or date over the same text reads it as a new entry; opening an edit and leaving it unchanged does nothing.
- New columns use the shared formatting of their neighbors, whether added by a handle or a menu. Growth handles follow frozen headings, and shrinking keeps cells with notes and uses the row boundaries from the start of the drag.
- Columns added by pasting, scripts or agents take the same shared look and width as visible neighboring columns. Highlighting rules spanning several columns grow with them; rules for one column and notes stay with their original cells.
- Numbers supplied by scripts stay numbers rather than becoming dates when a new column takes on a date format.
- Heading menus account for hidden rows and columns, stay reachable after scrolling, and keep filter choices available even when nothing matches. Shift-F10 returns to actual size from the overview to show the selected row or column’s menu. Filtered columns have a filled marker and VoiceOver says “filtered”; fit counts only visible columns, and adding below a footer is named **Add Row Above Footer**.
- **VoiceOver** goes where the selection goes and reads each cell with its value. It can press cells, headings, titles and charts, which selects them, and pressing the cell it is at edits it. It says how far a merged cell goes. It passes over handles that only a pointer can drag, since menus, buttons and the inspector do the same, and the inspector’s sections are headings to jump between.
- Web and mail addresses typed as text show as underlined links, shortened to fit their cell. An ordinary click selects the cell; Command-click opens the link through your Mac. **Edit → Open Link** (Option-Command-O) and **Copy Link**, or the cell’s menu, work with the keyboard too. Use `HYPERLINK(address, text)` as the cell’s outer function to give a link a name; other formulas return text, not links. VoiceOver says “link”, and only HTTP, HTTPS and mail links can open.
- Command-F searches the visible cells of every table by input, formula or displayed result, including cells filled by a formula elsewhere, and marks what it finds. Return and Shift-Return move between hits. Option-Command-F also replaces, one hit at a time or all at once. Each cell is replaced just once per search, even if its new text matches again. Search for a different phrase to revisit those cells without closing Find. Replace changes what was typed and never a calculated result.
- **Edit → Find → Find in Notes…** searches just the notes in visible cells, including on locked tables. Type a phrase and press Return, or leave the field empty to browse all notes. Return and Shift-Return move between matches and show a preview. Escape closes the search and restores your ordinary Find query. To edit a note, close Find and press Option-Command-M.
- **Edit → Find → Next Error** and **Previous Error** visit errors in reading order across the canvas, skipping hidden cells and wrapping at the end. The cell inspector explains the error and offers a source address for direct arithmetic and common totals; press Return or use VoiceOver to follow it. Errors about a value’s type, and formulas with error-catching or lookup functions, keep their explanation without guessing which input caused it.
- **View → Show References** keeps colored outlines around the selected formula’s inputs and marks formulas that use the selected cell across the canvas. The cell inspector lists both; click an address, or reach it with F6 and Tab and press Return, to go there. The view switch lasts until you turn it off or quit; it doesn’t change the cells.
- Drag across cells, row numbers or column letters to select a range. Shift-click to extend it. Click the top-left grid corner to select all cells in a table. Click a footer total to copy it.
- Command-click column letters or row numbers to select several that aren’t next to each other, or to take one out again. Command-drag adds or removes a whole run, and Shift-click moves the end of the last one. Formatting, resizing, hiding, adding, deleting, clearing, highlighting and totals then go to each of them, and the footer sums up all. Copies arrive side by side; a formula that reads cells you didn’t select arrives as its value. A copied cell, or a column copied for columns of the same height, is pasted into each. **New Table from Selection** and charts take just the selected columns. Moving, filling and merging need neighbors. VoiceOver offers **Add to Selection** and **Remove from Selection** at each heading.
- Select whole rows or columns, then use **Table → Move Rows Up / Down** or **Move Columns Left / Right**, also in heading menus, with Control-Command-arrow keys; one undo restores everything, including formulas, charts, styles, and sizes. Headers, footers and inferred closing totals stay in place. Formulas follow their cells. If a range takes in or loses some by a move and a result changes, the bottom of the window says where, and Undo takes it back. Clear filters before moving. In a canvas [linked to Google Sheets](#google-sheets), the new order goes there with your other edits. Undo or redo cancels any waiting cut.
- Click a row number or column letter, or select several next to each other, and then drag one of the selected headings to move them. A line shows where they will land, including while scrolling past frozen headings. You can hold the pointer still and scroll to the destination. Escape cancels, and clicking without dragging selects only that row or column as before. If they can’t move, the bottom of the window says why.
- **Table → Merge Cells** (Control-Command-M) makes one cell of two or more adjacent cells, such as a title above all columns. If only one of them has something in it, the merged cell keeps that with its format, also a formula. The texts of several are joined, with spaces between columns and a new line for each row. The look is that of the top left cell. **Unmerge Cells** (Control-Shift-Command-M) takes it apart again and leaves the content in the top left cell. The others look as they did before, with any formatting you gave the merged cell. Both are also in the cells’ menu and in Quick Actions, and each is one Undo.
  A merged cell is one cell for the pointer, the keyboard and VoiceOver, with the address of its top left cell. Formulas, charts, filters and pivot tables find its content there and blanks in the rest. A selection takes in all of it, while a row or column chosen by its heading stays just that. Header cells, footer cells and body cells can’t be merged with each other, and neither can whole rows or columns chosen by their headings. Whatever would leave a merged cell only partly in a header or the footer is refused too, such as turning on a header or deleting the row above.
  Merged cells come along when you copy, cut, fill, move, duplicate or transpose them, and when you sort. One cell pasted into a merged cell keeps it merged; several cells take its place, but only if they cover all of it. Rows or columns inserted between its cells make it larger, and deleting some of them makes it smaller. What would tear it apart is refused, such as moving one of its rows, or sorting while cells span several rows: unmerge those first. For the same reason, cells of several rows can’t be merged in a table with [categories](#categories).
- **Format → Wrap Text** breaks long text into lines, and the row grows with it. While you type, the field grows with the text, and Option-Return starts a new line. Drag the line below a row number to give a row its own height. Double-click it, or choose **Table → Fit Selected Rows**, to fit the text again. With several rows selected, the line below one of them sizes or fits all.
- **Format → Borders**, or **Borders** below the cell inspector’s color swatches, offers an outline, inside lines, all lines or a single side. Choose a line style and color, then apply the borders; **None** removes them. Thin, thick and dashed lines appear over fills, the latest choice wins a shared edge, and borders copy, move, sort and save with their cells. They stay editable in Excel on visible, unmerged cells. Borders on hidden and merged cells, diagonal lines and other unsupported styles are left out; see the full notice for details.
  Frozen heading dividers keep their usual gray line; unfreeze the heading to see custom borders along that edge.
- Type `9:30 AM`, `14:05` or `1/5/2026 7:08 PM` for a time, and `26:05` for a length of time above a day. Dates before 1900 keep their times too. A date opens for editing as `Jan 5, 2026`, also if it came from Google Sheets.
- Clock rates are numbers: `=TIME(1,30,0)*24*50` is 75, including in scripts. Adding a duration keeps a clock time, and subtracting two clocks gives a duration; multiplying or dividing a duration by a number keeps its units. Calendar appointments keep their date when adjusted by a duration, and scripts retain fractional seconds in clocks and durations.
- **Format → Duration** offers styles such as `1:05:00`, `1h 5m` and `65m`, with **Largest Unit** and **Smallest Unit** choices for hours, minutes and seconds in the cell inspector. Clock entries, `TIME` and date differences keep their numeric values, and duration styles copy, save and sync with Google Sheets.
- **Format → Number** includes scientific notation such as `1.23E+04`; use **More Decimals** or **Fewer Decimals** to choose the precision. **Format → Fraction**, or **Fraction** in the cell inspector, offers the nearest fraction with up to one, two or three digits, or halves, quarters, eighths, sixteenths, tenths and hundredths. Type `1 3/4` for 1.75; `3/4` alone stays text, and full dates work as before. Fractions round only what you see; formulas use the full number.
- **Format → Numeral System** and the cell inspector show numbers in bases 2 through 36, with minimum places and minus signs or two’s complement (bases 2, 8 and 16); only what you see is rounded. The choice is copied and saved, and agents can use `format_cells` with `format: "Numeral System"`, `base`, `places` and `negative`; Google Sheets keeps ordinary numbers while this format stays on your Mac.
- **Format → Custom Number Format…**, or **Data Format → Custom** in the cell inspector, lets you type a pattern with a live example and choose ready-made number, date and time formats. Return applies it in one undo step, Escape cancels, and unfinished patterns show a plain-English message; patterns from Google Sheets open in the same editor. Undoing all typing and clicking away keeps the original cell formats.
- The cell inspector’s **Data Format** pop-up names the current format and shows only its settings, including styles, decimals, thousands separators and numeral bases. Horizontal and vertical icons share **Alignment**, **Wrap Text** is a checkbox, and the color swatches stay close at hand.
- Text that is longer than its cell runs on over empty cells beside it. A number that doesn’t fit shows fewer decimals, or **###** if it can’t. Point at the cell to see all of it, or make the column wider.
- Whole numbers through sixteen digits show in full when the cell is wide enough, and functions such as **DECIMAL** receive all of those digits. Chart axes use **K**, **M**, **B** or compact scientific notation for large or tiny values.
- Drag the divider between column letters to resize a column. Double-click the divider to fit its contents. With several columns selected, the divider of one of them gives all the same width, or fits each to its own contents. **Fit Selected Columns** in the menu of a heading does that as well.
- **Table → Distribute Columns Evenly** or **Distribute Rows Evenly** gives the selected visible columns or rows equal sizes. The inspector’s **Column Width** and **Row Height** fields set their size in points (widths are rounded to whole points), with **Fit** beside each; hidden rows and columns are left alone, and one Undo restores the previous sizes.
- Use the top toolbar for number format, bold, italic and alignment. Open **Format** for decimals, text color and fill. The **Format** menu has underline (Command-U), strikethrough (Shift-Command-X) and the text size as well, and rows grow with it. It also has currencies, date and time styles, durations and number styles. Typing `€5`, `£5` or `5 €` sets the currency, and totals keep it. Number formats from Google Sheets look the same here and go back unchanged. Selecting a table title shows the table inspector.
- The inspector’s toolbar button is always **Format**. Selected tables open with **Table** and **Arrange** tabs; charts have **Chart** and **Arrange**, and text boxes **Text** and **Arrange**. **Arrange** has the width, height and position of a chart, function plot, shape, text box or image as numbers; Tab goes from one to the next. A text box is as high as its lines need. Each kind remembers its tab for this app session; F6 and Tab reach both pages and their controls.
- Select a table and choose one of the eight pictures under **Table Style** in its inspector to change its headers, footer, body, alternating rows, outline and lines. One Undo restores its previous look, and your individual cell formats stay; designs also copy and save with the table and remain local to this Mac.
- **Format → Copy Style** (Option-Command-C) takes the look of a cell, text box or table. **Paste Style** (Option-Command-V) gives it to what you select next. Values and number formats stay as they are.
- **Format → Checkbox**, **Star Rating** and **Pop-Up Menu** make cells you click. Space works the selected ones. A pop-up menu starts with the values its cells hold, collecting up to 100 choices. Choosing **Pop-Up Menu** again keeps existing choices first, including ones no cell currently uses. Edit its choices in the inspector. Checkboxes and lists of choices come from Google Sheets and go back there.
- **Format → Stepper** keeps an ordinary number and shows small up and down buttons in the selected cell; set **Minimum**, **Maximum** and **Step** in the inspector, press Space or Return to use Up and Down, and Escape to return to the cells. Each change is one Undo, formulas and charts follow, and the control copies and saves with its cell; the saved format is upgraded and older canvases still open, while the control itself stays local to this Mac.
- **Format → Slider** shows a slider beside the selected cell, using the same limits and step. Formulas and charts follow as you drag, the whole drag is one Undo, and Escape cancels it; Space or Return opens arrow-key adjustment, with Escape returning to the cells.
- **View → Heatmap** compares numbers in a selection using five shades. Select one cell to compare its column, or select a range to compare it as a whole. Choose **Blue**, **Teal**, **Orange to Blue** or **Purple to Green** (also in Command-K). The scale follows visible numbers in ordinary tables, excluding headers, footers and recognized closing totals. Equal values get the same shade. Click the low-to-high key beside the formula bar or choose **Off** to restore the original colors. This view doesn’t change saved formatting, copied values, printouts or exports.
- **Format → Highlight Cells…** colors cells by their value, such as amounts below zero, dates before a day, or text that contains a word. The first rule that fits wins. Rules from Google Sheets come along. Rules you make here stay here.
  Filters and highlighting also have **Matches Exactly** for text, preserving case, spaces and leading zeroes, and **Today**, **This Week**, **This Month**, **This Year** and **In the Last Days**. Date rules use local calendar days, including timestamps through the last second of a day; weeks begin on Sunday, and the chosen number of days includes today. They update when the day changes, waiting until an unfinished edit ends, and save and undo with the table.
  **Top Values** and **Bottom Values** use the body of the selected range or filtered column, leaving out headings, closing totals and manually hidden rows. They include ties at the chosen count, and calculated multi-cell results participate too. Clear a group-based rule before choosing individual values.

  Large tables draw only the cells near the window. Scrolling reuses how unchanged values are shown, and numeric highlighting rules prepare their comparisons once per table rather than for every cell.
- **Insert → Note…** (Option-Command-M) writes a note beside a cell. Press Command-Return or click **Done** to keep it. A cell with a note has a mark in its corner; rest the pointer on it to read. Notes stay with their cell when you sort. Those from Google Sheets come along, and yours go there with your edits.
- Note cards stay at a readable size inside the canvas, including at 200% and while scrolling. Tab and Shift-Tab move between the note, **Delete** and **Done**, even with Keyboard Navigation off; Return or Space presses a button, and Escape cancels the draft.
  Press Escape to cancel the edit and leave the saved note unchanged.
- Click a table title to finish a note, then use Tab to visit objects. Clicking a checkbox or star after typing in a text box returns the keyboard to the cells, so Tab and Space keep working there.
- Escape ends one thing at a time: first a waiting copy or cut, or a message, then the cell selection. From an inspector button, Escape returns to the canvas without changing your selection, as F6 does.
- Right-click a selection to copy it as CSV or paste just the values (Shift-Command-V). Regular paste carries formulas and styles. A cut pasted into another canvas leaves the original cells intact.
- A dashed outline marks copied or cut cells. Edits elsewhere and undo keep a cut ready; changing or moving its cells removes the outline. Escape ends the copy or cut wherever the keyboard is, without losing your selection or draft.
- Regular **Copy** also puts a formatted HTML table on the clipboard for Mail, Pages and Word, with displayed number formats, bold, colors, alignment and merged cells. Selected visible cells and copied whole tables keep plain text too; HTML carries values rather than live formulas, notes or controls, and very large selections use plain text.
- **Edit → Paste Transposed** turns copied values or tab-separated text on their side; copy rather than cut, and copy values rather than formulas. **Paste Formats Only** takes formatting, including number formats, from cells copied in Tables without their values or notes. It needs room in the existing table and refuses Plain Text formatting that would change numbers or formulas.
- **Table → Transpose** turns a plain table’s rows into columns, keeping its values, notes, merged cells and cell formatting; header and frozen-row settings become column settings and vice versa. It refuses footers, hidden or filtered data, categories, rules, custom sizes, Google-linked tables, pending cuts and formula or chart dependencies rather than changing their meaning. Use a separate copy of the values for those tables.
- Select one column and choose **Table → Split Column…** to preview literal text split by a comma, space or your own separator. New columns go on its right without overwriting neighbours; the first part keeps its note, cell formatting follows the parts, and one Undo takes it back. Only visible text values are split: headers, footers, hidden rows, formulas, numbers, controls and cells that span columns stay, and quotes have no special meaning. Turn off **Header Column** before splitting that column.
  **Trim Parts** is on by default, so “Lee, Jo” and “Lee,Jo” split the same way and **Delete Duplicate Rows** recognizes their matching parts. Turn it off to keep spaces, and type the resulting column headings in the panel.
- Select cells in at least two data columns, then **Table → Join Columns** with a space, comma and space, or no separator. A new column to the right holds the joined visible values as text; empty values are omitted, original cells and notes stay, and one Undo takes it back. Header rows and columns, footers and hidden cells are not joined, and neither are rows with a merged cell that goes on past the selection; rows with errors or trends are counted as skipped.
- **Table → Clean Up Text** trims leading and trailing whitespace and repeated spaces, or changes selected text values to uppercase, lowercase or title case. Internal line breaks, text codes, cell formatting and notes stay; headers, footers, hidden cells, numbers and controls are left alone. Formulas are skipped and counted, and one Undo takes it back.
- **Table → Find Empty Rows…** previews the visible body rows with no typed values or notes, including hidden columns, before deleting them in one Undo. Headers, footers, hidden rows, formulas, notes and rows that share a merged cell stay; formatting alone does not protect an empty row, and one visible body row is kept if all are empty. Finish any table cut, then copy a cell to clear the table copy before removing rows.
- **Table → Delete Duplicate Rows…** previews how many visible body rows match by all columns or the columns you check, then keeps the first. Formatting is ignored and text must match exactly. Headers, footers and recognized closing totals stay, including a last filled row labelled “Total” or “Grand Total”. Rows with no checked value stay, and errors in checked columns are counted as skipped. Cells that span several rows have to be unmerged before one of these rows can go. Whole duplicate rows, including their notes, are deleted in one Undo; Google-linked tables and pending cuts must be copied or finished first.
- Select rows or columns and choose **Table → Hide Rows** or **Hide Columns**, or right-click their headings. A **⋯** in the headings marks the place. Click it to bring back what is hidden there, or choose **Show All Rows** or **Show All Columns**. What is hidden in a spreadsheet from Google is hidden here as well. Formulas go on reading hidden cells. Copying, pasting, deleting, styling, filling, finding, charts and totals leave them out. Sorting takes hidden columns along, so that rows stay together.
- **Table → Header Row**, **Header Column** and **Footer Row** mark the first row, the first column and the last row. A footer stays last when you sort, filter, paste or add rows, and its totals take in the rows added above it. Charts and the totals of a selection leave it out. Totals also count a row inserted above the first one. If you delete all rows above a footer or a closing row of totals, one empty row stays and keeps the formulas that the rows shared, so totals, charts and new entries go on working.
  Turning on **Footer Row** keeps an existing closing total or empty last row. If that row is still an entry, Tables adds an empty footer below it instead, with one Undo for the whole change; a table at its row limit asks you to make room first.
- Right-click a heading to freeze the first row or column while panning. Use **Filter by** on a column to show a single value, blanks or nonblanks. For more, open **Organize** in the inspector: check the values to show, or make a rule such as *Greater than 100*. Rows have to pass the filters of all columns. Click **Clear filter** in the title to restore all rows. The same page sorts by several columns: add them in order, then click **Sort Now**, and again after the table changed. Selection totals, copying and charts use visible rows. Formulas still read hidden cells at their original addresses.

  Numeric filters compare the amounts directly and prepare each comparison once, so larger filtered tables do not repeatedly work out how every number should look.

### Text boxes

**Edit → Spelling and Grammar → Check Spelling While Typing** remembers your choice and marks words in text boxes, notes and the cell being edited using your Mac’s dictionary. Open a marked word’s menu for up to five suggestions, **Learn Spelling**, or **Ignore** for this session. Codes, capitals, numbers, web and mail addresses, and formulas are left alone. **Check Document Now** (Command-;) selects the next misspelled word in visible plain-text cells, table titles, text boxes, chart titles and descriptions of images.
Manual checking still offers corrections when checking while typing is off, and leaves generated pivot results alone.

**Insert → Text Box**, in the toolbar or menu bar, adds a heading or an explanation beside your tables. Type, then press Command-Return or Escape, or click elsewhere, to keep it. Double-click it or press Return to go on. Drag a side to change its width; its height follows. The commands for text in the menus and the inspector set its size, style and colors, also while you type. It is moved, lined up, duplicated and deleted like a chart, and stays on this Mac.

### Images

**Insert → Image…**, also in Quick Actions, puts photos, screenshots or logos beside your tables: PNG, JPEG, GIF, WebP, HEIC or TIFF files. You can also paste a picture that you copied in another app, or drop image files from the Finder where you want them. A new image is in front of everything, no larger than it really is and at most 480 points wide. Photos are the right way up, and an animation shows its first frame.

Drag an image to move it, and a corner or side to resize it; it keeps its proportions. Turn off **Constrain Proportions** on the inspector’s **Arrange** page to stretch it, with Shift to keep them for one drag, or choose **Original Size** for one point per pixel. The **Image** page has **Replace…**, which keeps the place and look of the old image, **Opacity**, and a **Description** that VoiceOver reads instead of the name. Return goes to the description of the selected image. In the sidebar an image has the name of its file until you give it another.

Images are lined up, layered, locked, copied, duplicated, printed and undone like charts, and look the same in Light and Dark Mode. Copy one to paste its original file into another app. They are included in `.tablescanvas` files, but not in Excel workbooks or Google Sheets.

A file can have up to 50 MB and 100 megapixels, and up to 100 files can be added at once. They are read in the background, a few at a time, so you can go on working; Command-Z cancels them until they are there, and then takes back all of them together. Quitting waits for them. The app only reads the images near the window, no larger than they are drawn. If the file of an image is lost or damaged, a quiet box says **This image is missing**, and everything else on the canvas works as before. **Replace…** or adding the same file again brings it back.

### Function plots

**Insert → Function Plot** draws a function such as `sin(x)` or `x^2 - 4`. Type in the inspector and the curve follows; Return keeps it and Escape cancels. Move, resize, duplicate and rename it like a chart, or double-click the curve to edit it.

**Add Function** draws up to six functions together, each with its own color and a legend. Use the × beside a function to remove it; Undo brings it back, including what you had just typed. A mistake in one function does not hide the others.

Curves stay above axis labels, and a number that would cross a curve is left out so the line stays unbroken.

Functions use math notation: `-x^2` is negative, `2x` multiplies and angles are in radians. Powers, roots, logarithms, trigonometric functions, `abs`, `sign`, `floor`, `min`, `max`, and `pi` are available; `x!` has values at whole numbers. A new plot shows x from −10 to 10, with automatic vertical axes and breaks at poles or jumps.

Under **Axes**, choose where x and y begin and end with numbers such as `0`, `2pi` or `1/3`. Tab goes to the next end, and each change is one Undo. An empty x field returns to its default; an empty y field is automatic. If one end passes the other, the opposite end moves along. **Reset Axes** restores the original range.

### Linked charts

For a trend inside a cell, enter `=SPARK(B2:B6)`. The line follows the numbers, with a dot at the latest value. VoiceOver reads the first and last plotted values. Editing or **View → Show Formulas** shows the formula instead. Text copies, Excel and print keep the small block characters.

Select Revenue A1 through D5 and choose **Insert → Chart → Column** to compare sales, costs and profit by channel. For separate columns, such as only the channel and its profit, Command-click their letters first. A chart follows changes to its source values, including calculated results. With one cell or a table title selected, **Insert → Chart** uses the table and skips a recognized closing total.

Charts use their source table’s name. If the canvas has only its original **Table1**, they use the canvas name instead; your own chart title always stays.

Drag inside a chart to move it or nudge it with the arrow keys. Drag an **edge** to change one dimension or a **corner** to change both. The opposite side stays fixed. The plot, labels and legend adapt while you drag, and the footer shows the size in points. Press Escape during the drag to undo it.

Select a chart and choose **Chart Type** in the right sidebar. **Column** (the default), horizontal **Bar**, **Line** and **Area** show all numeric series. Columns, bars and areas can be stacked. Turn on **Value Labels** to label each mark where there is room, or hide the **Legend**. **Pie** and **Donut** show one series chosen under **Values**. They use positive values from visible rows. With more than eight categories, the seven largest get their own slices and the rest share **Other**. Switching types keeps the chart in place and preserves its full source range.

On a selected pie or donut chart of an ordinary table, use the arrows beside the title to step through visible series without opening Format. Space goes to the next series and Shift-Space goes back, wrapping at either end. The arrow keys still move the chart. The controls stay off paper and disappear when you edit the data range or lock the chart.

Automatic charts choose amounts rather than dates and times beside them. Dates and times still work as category names, scatter coordinates, an explicit **Values** choice for pie and donut, or the values of a range with no other numbers.

Turn off **Gridlines** in the chart inspector for a cleaner plot; axis labels, marks and the zero axis stay visible. The choice is copied, saved and undone with the chart.

Currency axes use familiar amounts such as **$15,000** and **-$5,000**. Where space is tight, they use **$15K** or smaller text to keep nearby balances distinct, without moving the plot or changing its dates.

Value axes are labeled in round steps, such as $3,000, $6,000 and $9,000, in whole numbers for things that are counted, and in minutes or hours for durations. Use **Axis** beside **Edit Data** in the chart inspector for 2–16 evenly spaced intervals, or **Automatic** to fit the chart’s size. Choose **Minimum** or **Maximum**, type a number and press Return; leave it empty for **Automatic**. The choice is copied, saved and undone, and marks stop at the plot’s edge; scatter charts keep their X axis unchanged.

When values differ by factors of ten or more, choose **Logarithmic Value Axis** from **Axis**: every power of ten takes the same room, so small values stay visible beside large ones. Scatter charts offer it for X and Y separately. Zero and negative values have no place on such an axis; they aren’t shown, and the inspector says so. A logarithmic axis and stacking replace each other.

Choose **X Axis Title** or **Y Axis Title** from **Axis** to name what each axis measures. Press Return to finish or Escape to cancel; an empty title removes it. Titles are copied, saved and undone with the chart.

Click a series in a column, bar, line, area or scatter chart’s legend or **Data Series** list to choose its palette color, or **Automatic**. Tab and Return or VoiceOver reach the same menu; colors are copied, saved and undone, and follow their columns when columns are inserted, moved or deleted.

Charts of pivot tables keep automatic series colors. Previewing data from another table uses that table’s automatic colors, just as it does after you click **Done**.

For charts with axes, **Legend Position** in the inspector chooses **None**, **Top**, **Bottom** or **Right**. Legends reserve their own space, and the choice is copied, saved and undone; the **Legend** switch still hides and shows the last chosen position.

Column, line and scatter charts can show a dashed **Linear Trend Line**, with **Equation and R²** in the inspector. Fits use visible source rows and omit missing pairs; turn off stacking and finish **Edit Data** first. For column and line charts, x is the category number, starting at 1; scatter uses its numeric X values (date numbers for dates). These choices are copied, saved and undone.

Equations for nearby timestamps are centered on an observed X value so subtracting large numbers does not lose the measured change.

In a column chart’s **Data Series** list, choose **Column** or **Line** beside each series to combine both on one value axis. Choosing Line turns off stacking; missing line values leave gaps. Types follow inserted, moved and deleted columns, are copied, saved and undone, and the keyboard and VoiceOver use the same menu. Pivot charts keep column series.

**Insert → Chart → Scatter**, or **Scatter** in the inspector, uses the first visible numeric column for X values and each later numeric column for a series of points; dates, timestamps, clocks and durations work too, while missing pairs, hidden rows and footers stay out. From the cells, Command-K and `scatter` inserts one, and Tab, Space and VoiceOver choose its type; Scatter shows points without value labels.

Double-click a chart’s title to give it one of its own. Empty it to use the name of the table again.

Click **Edit Data** to see the matching series or slice colors in the table. Drag across another range to preview it. Click **Done** to keep the change or press Escape to cancel. Returning to that chart through the sidebar keeps the range you are previewing. Its entry and Quick Actions use the title on the chart. Each chart uses one rectangular range from one table. Removing a chart leaves its data intact.

Chart size, position, type and series selection autosave with the canvas. Charts saved before resizing was available open at 424 × 260 points. Builds predating the chart type picker cannot open the current workspace format.

### Linked formulas

`SEARCH` ignores case and accepts `?` for one character and `*` for any run; use `~?`, `~*` or `~~` for those characters themselves. `FIND` remains literal and case-sensitive. Both report positions in the original text.

`CUMIPMT` and `CUMPRINC` need a positive rate and principal; timing is 0 for payments at the end or 1 at the start. `DB` includes the final part of the year when the first year is partial: `=DB(1000000,100000,6,7,7)` is 15,845.10.

In Tables Canvas, **DURATION** combines optional weeks, days, hours, minutes, seconds and milliseconds, without wrapping after 24 hours. **DUR2DAYS**, **DUR2HOURS**, **DUR2MINUTES**, **DUR2SECONDS**, **DUR2MILLISECONDS** and **DUR2WEEKS** return plain numbers; **STRIPDURATION** returns days without duration formatting. Durations use days for arithmetic and export to Excel as calculated values, not financial DURATION formulas; imported financial durations keep their saved values. Classic leaves duration functions unsupported, preserving previously imported formula text instead of interpreting financial durations as elapsed time. They stay local for Google; Classic refuses incompatible financial-duration imports or sends without changing Google’s cells.

**WORKDAY.INTL** and **NETWORKDAYS.INTL** accept weekend codes or a seven-character Monday-first workweek, where 1 means off and 0 means working, plus an optional holiday range. For example, weekend code 7 makes Friday and Saturday days off.

**REGEXMATCH**, **REGEXEXTRACT** and **REGEXREPLACE** check, extract or replace text using classes, groups, alternatives, anchors and greedy or lazy repetition; `(?i)` ignores case, and `\d`, `\w`, `\s` and `\b` use familiar digit, word, space and word-boundary rules. Counted repetition such as `\d{3}` or `a{2,4}?` works too, with counts up to 1,000. Extraction accepts at most one capturing group and otherwise returns the whole match; replacement keeps captures with `$0` through `$9` and inserts a literal dollar sign with `$$`. Empty matches advance without replacing one immediately after a nonempty match. Invalid patterns refuse, and oversized or expensive patterns stop with “This formula needs too much calculation.” These formulas export to Excel as values and stay local for Google; Classic refuses to send a table containing them without changing Google’s cells. Numbers’ REGEX objects and REGEX.EXTRACT, capture-group spills, backreferences, lookarounds, POSIX classes and Unicode property escapes aren’t supported.

Use `WRAPROWS` or `WRAPCOLS` to arrange a list and `EXPAND` to pad a result to a larger rectangle. `FREQUENCY` counts numbers by bin limits; `XLOOKUP` can return a whole matching row or column, and `XMATCH` can return positions for a row or column of lookup values inside another formula.

**View → Show Formulas** (Control-`) shows the written formula in each cell instead of its result, shortened like text when it is long. Turn it off to see results again. This view choice lasts for the app session; it isn’t saved, copied or exported, and VoiceOver reads the formula as well as its result.

Use `LAMBDA` to name a calculation for `MAP`, `REDUCE`, `SCAN`, `BYROW`, `BYCOL` or `MAKEARRAY`, such as `=SUM(MAP(B2:B50,LAMBDA(amount,amount*2)))`. Parameter names are offered while typing, and a lambda can be called directly, such as `=LAMBDA(x,x*2)(5)`; deeply nested calls or more than 100,000 callback steps stop with a calculation-limit error.

Inside a callback, `SUMIF`, `AVERAGEIF` and `LOOKUP` need written source and result ranges rather than parameter names. Callback formulas export to Excel as calculated values with a notice.

Use `TEXTSPLIT` to split text into rows and columns, or Google’s `SPLIT` for columns. `TEXTBEFORE` and `TEXTAFTER` select text around a delimiter; negative instance numbers count from the end, and optional fallbacks handle missing delimiters.

`=TEXTBETWEEN("Order [Blue] ready","[","]")` returns `Blue`. Matching ignores case and uses literal delimiters. To pick the last bracketed field in A1, use `=TEXTBETWEEN(A1,"[","]",-1)`. The optional fifth argument counts closing delimiters only after the chosen opening. A missing match gives `#N/A`. Excel gets the calculated text; keep this formula local for Google Sheets.

Use `FILTER`, `SORT`, `UNIQUE`, `SEQUENCE` and `TRANSPOSE` inside formulas, such as `=SUM(FILTER(B2:B50,B2:B50>100))` or `=ROWS(UNIQUE(A2:A50))`. Arithmetic and comparisons work on whole ranges, and `IF`, `IFERROR`, `IFNA`, `IFS`, `SWITCH`, `CHOOSE` and `LET` keep their results without calculating unused branches. Several-cell results fill empty cells to the right and below inside their table. A result blocked by other cells or a merged cell, or a table that is too small, shows `#SPILL!`; nothing is overwritten or grown automatically.

Use `TAKE`, `DROP`, `CHOOSECOLS` and `CHOOSEROWS` to select part of a result, `HSTACK` and `VSTACK` to join results, and `TOCOL` or `TOROW` to read them in one line. `SORTBY` sorts by separate column ranges, `SORT` accepts additional column-and-order pairs, and zero in `INDEX` returns a whole row or column; use these inside another formula, such as `=SUM(TAKE(SORT(B2:B50),5))`.

Google keeps its calculated values for these selection functions and for `INDEX` without explicit positive row and column numbers; these formulas aren’t sent from Canvas until their array dimensions can be translated reliably.

Select Revenue B2, type `5000`, and press Return. Summary B2 should change from $12,000 to $12,200. To build the formula yourself, select Summary B2, type `=SUM(`, drag from Revenue B2 to B5, then type `)` and press Return. Double-click a cell or use the formula bar to edit an existing formula.

An edit recalculates just the cells that depend on it, including in other tables and those that read a result filling several cells. Random numbers, the current date and time, `SUBTOTAL`, `GETPIVOTDATA` and ranges that a formula works out itself, as with `INDIRECT`, update on every edit. The whole canvas is calculated again when a table gets another name or size, while formulas read each other in a circle or results that fill several cells could get in each other’s way, and when an edit changes how far whole columns such as `A:A` reach. A result takes its number format from the cells it reads, whatever was calculated first.

Every formula in a circular reference shows `#CIRC!`, whether you just edited the cells or reopened the canvas. Other cells that read the circle follow the usual error rules, so `IFERROR` can catch it.

The ranges in **SUMIFS**, **AVERAGEIFS**, **COUNTIFS**, **MINIFS** and **MAXIFS** must have the same rows and columns, or they show `#VALUE!`. **COUNTIF** treats empty text as blank, like **COUNTBLANK**, and **SUMPRODUCT** reports an error even beside a blank cell.

Conditional totals and lookups that use **SEQUENCE** wait for every source formula they need, including cells beyond the written starting cell. Generated totals take their number format from contributing cells. Editing and reopening give the same answer, and every member of a circular reference still shows `#CIRC!`.

You can type × ÷ ≤ ≥ and ≠, as in Numbers. Return changes them to the signs that Google Sheets and Excel read too. While you type a formula, a list offers the functions and tables that can finish the word. Use the arrow keys and press Return or Tab, or click one. Escape puts the list away. Inside a function its arguments appear, with the current one marked.

Function names with dots, such as **NORM.DIST**, stay in the suggestions after you type the dot. The current function’s arguments stay visible beneath suggestions, with the current one in bold, even inside nested functions.

**LET** gives names to values, so a long formula reads well: `=LET(net, SUM(B2:B5), tax, net*20%, net+tax)`. Each name counts in everything that follows it, can stand for a range of cells, and is offered while you type.

**ADDRESS** makes an address: `=ADDRESS(2, 2)` gives `$B$2`; optional arguments choose relative addresses, R1C1 notation and a table name. **FORMULATEXT** shows what was typed in a formula cell, including across tables: `=FORMULATEXT(Revenue::D2)`. It follows edited formulas, renamed tables and inserted rows, and returns `#N/A` for a cell without a formula. These two functions stay local when sending to Google Sheets.

**INDIRECT** reads one cell whose address is text: `=INDIRECT("Revenue::B2")`, or `=INDIRECT("R2C2", FALSE)` for R1C1 notation. The chosen cell recalculates and keeps its number format; address text deliberately stays fixed when tables are renamed or rows are inserted. It stays local in Google Sheets and exports as its current value in Excel. Range addresses and **OFFSET** are not available yet.

Functions for statistics cover correlation and regression, covariance, percentiles and ranks, skewness and kurtosis, and the normal and Student’s t distributions with their inverses and confidence intervals. **NORM.S.DIST** takes other arguments in Google Sheets, so a cell with it isn’t sent there. Use **NORMSDIST** instead.

**CHISQ.DIST**, **CHISQ.DIST.RT**, **CHISQ.INV**, **CHISQ.INV.RT** and **CHISQ.TEST** cover chi-square probabilities and tests of observed counts. **F.DIST**, **F.DIST.RT**, **F.INV**, **F.INV.RT** and **F.TEST** compare variation in samples; the older CHIDIST, CHIINV, CHITEST, FDIST, FINV and FTEST names work too.

**GAMMA.DIST/INV**, **BETA.DIST/INV**, **LOGNORM.DIST/INV**, **EXPON.DIST** and **WEIBULL.DIST** model waiting times, shares and lifetimes. **BINOM.DIST**, **POISSON.DIST**, **NEGBINOM.DIST** and **HYPGEOM.DIST** calculate chances for counts and samples; the older Excel spellings work too, with their original arguments. BINOM.INV and CRITBINOM are not available yet.

**FLOOR**, **CEILING**, **ROUNDDOWN**, **ROUNDUP**, **INT**, **MOD** and **QUOTIENT** count in decimals, as on paper: `=MOD(0.3, 0.1)` is 0 and `=FLOOR(5226323.1, 75.4)` is exactly 5226275.6.

**SUMX2MY2**, **SUMX2PY2** and **SUMXMY2** compare paired measurements, and **SERIESSUM** adds a power series. **MULTINOMIAL**, **COMBINA**, **PERMUTATIONA** and **FACTDOUBLE** count arrangements; **SEC**, **CSC**, **COT**, their hyperbolic forms and their inverses work with angles and ratios.

Excel receives calculated values for unsupported inverse names and undefined reciprocal angles. SEC, CSC, COT and the unsupported inverse names stay local when sending changes to Google Sheets.

**SUBTOTAL(109, B2:B50)** adds visible sales, leaving out filtered and hidden rows and other totals; function numbers 1–11 include manually hidden rows, while 101–111 skip them. **AGGREGATE** adds median, rank and percentile calculations with options to leave out hidden rows, errors and other totals. These totals stay local for Google. Excel keeps the five visible column totals (sum, average, count, minimum and maximum) as live `SUBTOTAL` formulas over one range of plain numbers or blanks above the total. Filtered rows arrive hidden, so unhiding them updates the total. Other subtotals and `AGGREGATE` export as values.

Both use function numbers 1 average, 2 count numbers, 3 count filled cells, 4 maximum, 5 minimum, 6 product, 7–8 sample/population standard deviation, 9 sum and 10–11 sample/population variance. AGGREGATE adds 12 median, 13 mode, 14 large, 15 small, 16 percentile, 17 quartile and 18–19 exclusive percentile/quartile; the last six also need a position or share. Its options are 0 skip other totals, 1 skip hidden rows and totals, 2 skip errors and totals, 3 skip all three, 4 keep them, 5 skip hidden rows, 6 skip errors and 7 skip hidden rows and errors; filtered rows are always left out for written references.

**CONVERT** changes a number from one unit to another, as in `=CONVERT(5, "mi", "km")`: lengths, areas, volumes, weights, times, speeds, temperatures, pressure, force, energy, power and data, with prefixes such as k and Mi. **BASE**, **DEC2HEX** and their relatives, **BITAND** and the other bitwise functions, **ROMAN** and **ARABIC** work with other number systems.

Unit names include `day`, `bushel`, `Pica2` and `Pica3` (also with `^`), and `u` uses the CODATA 2022 atomic mass. Bit shifts require a whole-number shift from −53 to 53.

Select a formula cell to see its references in the formula bar; **View → Show References** keeps matching outlines in the source tables when you aren’t editing. Click **ƒx** to search functions by name or description. Click a result or press Return to insert it, then drag across the cells to use as its argument.

Equal samples have exactly zero variance and standard deviation, including decimals such as 0.1. Regression and covariance keep small differences between large amounts; Student’s t probabilities stay accurate with very large samples, and **GAMMA** keeps its accuracy near negative whole numbers. Trimmed means and exclusive percentiles ignore rounding noise at their boundaries.

Double-click the Revenue title or click its pencil. Rename it to **Net sales** and press Return. Summary B2 updates to `=SUM('Net sales'::B2:B5)` and keeps the same value. Table names are unique within a canvas, ignoring case. Formulas refer to tables on the same canvas.

Canvas supports up to 100 columns and 2,000 rows per table, with a combined limit of 702 columns. Imports trim trailing unused rows and columns and reject grid responses over 32 MiB. The internal workbook container reader checks stored and compressed ZIP entries in memory, including checksums and limits on file counts, expansion and total size; it never extracts files. Its XML reader preserves text and checks document size, depth and attributes without reading external entities. Excel parts keep literal strings, booleans, supported errors and dates in either date system without following external relationships. Unsupported Excel errors are refused rather than changed to text. The workbook reader assembles all sheets before returning a new canvas and keeps ordinary formulas live; calculations that differ or depend on workbook names use their saved values. Missing results require explicit approval and a complete numeric dependency chain; otherwise open and save the file in Excel first. `COLUMN()` is unavailable because the temporary calculation sheet uses different column numbers. Run `cargo test --locked canvas` for the interaction and calculation tests.

### Assistant

**View → Show Assistant** (Option-Command-A) or **Assistant** in the toolbar opens a conversation beside the canvas. Say what you want in your own words: “Which channel has the best margin?”, “Sort this by date and show the amounts in euros”, “What’s wrong with these errors?”, “Suggest a chart”, “Put these tables side by side with a title above them”, or “How do I freeze the header row?” In **Quick Actions**, type a sentence and choose **Ask the Assistant**.

- **Your own key.** The assistant thinks with OpenAI, Claude or Gemini, using a key that you create there. Tables asks that service directly; there is no server in between and no account with us. The key stays in your Keychain. Choose the service and the model below the field, or change the key under **Assistant Settings…** in the same menu. Conversations aren’t saved: they end with **New Conversation** or when you quit.
- **What leaves your Mac.** Your words, what is open and selected, and the cells the assistant reads for your request go to the service you chose, which bills your account there. Below the field you see about what the conversation has cost so far, at list prices. OpenAI and Anthropic don’t train their models with this, and neither does Google with a paid key.
- **What it can do.** It reads and sums up tables, writes cells and formulas, sorts, filters, groups and formats, finds the reason for formula errors, makes and changes charts and function plots, and adds, moves, aligns and deletes tables, text boxes, shapes and images. It can’t run scripts, open or save files, or change anything outside your canvases.
- **Undo.** Everything it changed for one message is one Command-Z, unless you changed something yourself in between. Every step is listed in the conversation. **Stop** or Escape ends its work; what it has done so far stays, and can be undone. While you type in a cell, it waits.
- **Suggestions.** When there are several good ways, it shows them as buttons. Choose one, or write something else.
- **Facts about countries**, such as GDP, population or inflation, come straight from the World Bank, exactly as published, with the source below the table. No model touches the numbers. They are yearly, and Taiwan isn’t in that data.
- **Research** finds other facts on the web and puts them into a table with a link to the source in every row. The model only searches. Tables then opens each page itself and looks for every value next to the name of its row. A value that the page contradicts is left out, and a value that can’t be checked, because the page doesn’t open or isn’t clear, is orange; the notes in these cells say why. The line below the table says how many values were confirmed, and the note on the first heading says what was asked. A research takes a few minutes and costs about a dollar. It needs OpenAI or Claude, because Google’s terms don’t allow keeping what its search finds.
- It can still misunderstand you or its sources. Check what matters before you rely on it.

### Agents

Use `show_canvas` to get a PNG of a canvas, table, chart or image at a chosen pixel size. It fits the app’s real views in light mode without opening a window or changing your camera, data or undo; large canvases use the overview. Close Edit Data before requesting a picture; graphics failures return an error rather than closing the app. MCP returns an image block and metadata, while scripts and the command line return the PNG as base64 in `data`. Pictures are made in memory, not in the source folder or the folder where the app was started.

Choose Help > Agents… to allow local agents to Read and Change (the default), Read Only, or turn them Off on this Mac. Read Only also prevents switching canvases; agents can inspect an inactive table by its id without moving your view. The setting is saved separately from canvases, takes effect on the next call, and hides disallowed tools. The panel works with Tab, Space and Escape; unreadable settings disable agent access rather than replacing the file.
Access choices share one segmented control; the panel fits its contents and scrolls longer lists, with **Done** always at the bottom right. Return finishes without changing access; Space activates a focused segment.

Tools that read describe their results (`outputSchema`) and return them as `structuredContent` as well as text; a picture comes as an image with its name and size. Every tool has a title and says whether it only reads, whether it can replace or delete something, and whether it is safe to repeat. `format_table` isn’t safe to repeat by name once it renamed the table, so use its id.

The same panel can connect Claude Desktop and an existing Codex configuration, keeping the classic Tables connection and other settings. It backs up each existing file before changing it and never replaces unreadable or malformed settings, unresolved settings links, or a connection whose server fields changed meanwhile. Open Codex once to create its configuration first. Restart the assistant afterward. Copy Command supplies the local MCP command for Claude Code, Cursor, VS Code, Copilot and other assistants; those configurations are not edited automatically. The app from [TestFlight](#tables-canvas-for-mac) can’t edit any of them, so it only has Copy Command.

The same panel keeps the latest 50 agent changes on this Mac, with time (UTC), agent, action and table or canvas; choose a row to go there. It stores identities and tool names, never cell values or arguments. A batch is one record and goes to its unique affected table, or its changed canvas when several tables changed. Agent edits are named in Edit and Quick Actions, such as “Undo Changes by Claude”; each still undoes once and named menu commands wait for unfinished edits. Failed calls, reads and unchanged calls are not recorded. Changes by [AppleScript](#applescript) are listed here as well. Headless runs keep separate temporary access and audit settings.

Agents can create, open, rename and duplicate canvases with the canvas tools. `delete_canvas` requires both the exact id and current name from `list_canvases`, and only moves the canvas to Recently Deleted; it never deletes permanently. Data changes are one Command-Z, copies have independent ids, and deleting the last canvas leaves a blank one. Canvas tools wait for Find and Replace to close; in-app scripts may rename a canvas but cannot switch or delete canvases while running.

Use `edit` to apply up to 20 supported editing calls together, such as entering amounts, formatting them and making a table. Calls run in order and return each reply; a failed call or a net-unchanged batch leaves the canvas and redo untouched. The whole batch is one Command-Z. Reading calls and nested batches are not accepted.

An agent can use `check_formula` to preview a formula in a cell without writing it, and `find_cells` to find displayed text, numbers or formulas, including hidden cells. `describe_functions` explains a catalogue of common functions by name or topic, with arguments and working examples. Formula previews use the current calculation time and list direct referenced ranges, not an execution trace.

Ask an agent to sort by several columns with `sort_table`, or combine displayed values and the app’s text, number and date rules with `filter_table`. Use a heading or letter; when a letter also names another heading, use `column:B` to choose column B, just as for charts and `summarize_table`. Each call is one Command-Z. Empty `by` clears the saved sort without restoring an older order; empty `filters` clears filtering, without removing manual hides or changing cell addresses. Sort linked tables in Google Sheets so every cell moves together.

`group_table` sets the categories of a table: up to three columns with their order, the span of dates and what the summary rows show, which groups are collapsed, and whether categories are on. Empty `by` removes them. `read_table` then also returns `categories`, with each group’s name, rows, count and summaries; `hidden_rows` includes the rows of collapsed groups. If what an agent writes sends rows to another group, the reply says in `moved_rows` from where to where each row of the table went, and in `rows_stay` why some couldn’t. As in the menu, categories are refused where rows would have to move on a canvas linked to Google Sheets.

When an agent reads part of a table, `headings` still names the whole table and `range_headings` names just the columns in the returned rows. Both use the displayed header row, for plain values, displayed text and exact inputs.

Ask an agent to insert, delete, hide or show rows such as `3:5` or columns such as `B:C` with `edit_rows` and `edit_columns`. References follow the same edits as the menus, each call is one Command-Z, and deletions report what was removed. Deleting a header or footer requires its name, `header` or `footer`; showing a range removes only its manual hides. Moving rows and columns is not yet offered.

Tables Canvas speaks [MCP](https://modelcontextprotocol.io), so an agent on this Mac can read your canvases (names, sizes, values, formulas, formatting and notes), sum them up by groups, work out math functions, write cells, add rows and make tables. To add it to Claude Code or Codex:

```sh
claude mcp add tables-canvas -- "$PWD/dist/Tables Canvas.app/Contents/MacOS/Tables" --canvas mcp
codex mcp add tables-canvas -- "$PWD/dist/Tables Canvas.app/Contents/MacOS/Tables" --canvas mcp
```

Then ask for something like "Which channel in my Sales overview has the best margin?" or "Add these receipts to Expenses." What an agent changes shows at once, with a line at the bottom that names it, and each change is one Command-Z. While you type in a cell or drag something, an agent has to wait. The app opens behind your window if it is closed. Only programs that run as you can reach it, through a file beside your workspace and not over the network. Canvases with **Sync Automatically** keep syncing with Google Sheets for as long as the app is open, also when an agent opened it.

Agents can run saved scripts with `list_scripts` and `run_script`, then read their output and error line with `read_script_output`. `stop_script` or Escape stops even an endless loop; changes already made stay available to undo. Scripts run in the background and can also be called from Terminal with `tc call run_script '{"script":"Monthly Report"}'`.

If a stopped script made changes, finish with **Keep Changes** or **Undo Changes**; agents use `resolve_script` for the same choice. Invalid pivot options name their field and place with the allowed choices, and an unknown color offers a few nearby names instead of the whole palette.

A saved script’s edits are one undo step, named for the script. If it stops after making changes, choose **Keep Changes** or **Undo Changes**; agents use `resolve_script` with `keep: true` or `false` when `read_script_output` reports `needs_choice`. Other edits wait until that choice is made.

Ask “Show these as euros” or “Make these cells bold.” `format_cells` changes number formats, currency, decimals, colors, alignment, wrapping and text styles using the sparse `Style` fields from `read_table`; several ranges are one Command-Z. It cannot set checkbox, rating or pop-up menu formats: existing controls keep their format and choices, even when `clear: true` resets their look. Literal text and omitted decimals stay unchanged; invalid, unchanged, busy or selection-hiding requests are refused.

Ask “Merge the title over all columns.” `merge_cells` makes one cell of a `range` of a `table`, or takes the merged cells in it apart with `unmerge: true`, by the rules of the menu and as one Command-Z. `read_table` lists them in `merged`, such as `["A1:D1"]`. Write to the first cell; values for the cells it covers are refused rather than hidden.

Ask “Make the header green” or “Rename this table and fit column C.” `format_table` sets names, headers, a footer, alternating rows, gridlines, colors, widths and frozen headings as one undo step; names must be unique, a footer needs two rows, and each column gets one width. Pivot cells and headings keep following their source.

Ask “Chart this revenue.” `create_chart` adds a linked chart and `change_chart` changes its title, type, data or supported options without moving your view or selection; omitted fields stay as they are. Use `column:B` for a series when a heading conflicts with a column letter; reported series identifiers can be reused. Pie and Donut charts do not offer stacking, value-label or legend settings. `list_canvases` keeps titles in `charts` and adds `objects` with permanent ids and details for charts, text boxes and images. For an image these are its name, file name, description and opacity. Every table and object also has its `frame`: its place and size in points. Agents and scripts don’t read files. Older files open with repaired ids saved immediately, and duplicates get new ids.

Ask “Plot sin(x) and cos(x).” `create_plot` takes one to six `functions`, optional `x_range`, `y_range`, `canvas` and `title`; null y ends stay automatic. A mistake creates nothing, and `list_canvases` → `objects` reports the functions and ranges. Scripts use `canvas.addPlot(["sin(x)"], {xRange: [-5, 5], title: "Sine"})` and read current details from `canvas.objects`; `canvas.charts` stays a list of titles.

Charts need visible numbers; Pie and Donut need positive values, and `series` applies only to those two types. Width requests name the hidden columns they left unchanged. `create_text` accepts `title` as well as `text`, but not both.

Ask “Add a bold heading” or “Write an explanation beside these tables.” `create_text` makes a text box with its words, size and bold style; `change_text` changes one by its `text_box` id without moving your view, selection or inspector. Give either `text` or its `title` alias, not both; use `change_chart` for charts. Each change is one undo step and is saved with the canvas.

Ask “Put these tables side by side” or “Move the chart below Revenue.” `arrange_objects` moves, aligns, spreads, resizes, layers and locks tables, charts, text boxes, shapes and images, by id or table name, as one undo step; `next_to` and `side` put them beside another object. Tables are as large as their cells, so they can’t be resized this way. `create_shape` adds a rectangle, oval, line or arrow, with text in closed shapes. `change_object` changes the colors and lines of shapes, the fill and color of text boxes, and the description and opacity of images. `delete_objects` deletes any of these and says which formulas still read a deleted table. Locked objects have to be unlocked first.

Ask “How do I freeze the first row here?” `app_help` finds the menu commands with their shortcuts and the parts of this guide for a few English words.

### Command line

Scripts in Terminal can work with your canvases as well. The app’s program has commands for that; give its long path a short name first:

```sh
alias tc='"/Applications/Tables Canvas.app/Contents/MacOS/Tables" --canvas'
tc list
```

```text
Sales overview (open)
  Revenue  A1:D6
  Summary  A1:D6
```

```sh
tc read Revenue B2:D9                          # what the cells show, as CSV
tc read Revenue --formulas --markdown          # what was typed, as a Markdown table
tc write Revenue B2 '=SUM(B3:B5)' 12 yes       # a row of cells
curl -fsS https://example.com/prices.csv | tc add Prices
tc create Prices --footer < prices.csv
```

- **Reading.** `read TABLE [RANGE]` prints CSV. `--tsv`, `--json` and `--markdown` choose another form.
- **Writing.** `write TABLE START` and `add TABLE` take values after them. Without any they read rows from standard input, as `create NAME` does: CSV, or with `--tsv` or `--json` tab-separated text or a JSON list of rows. Values count as if you typed them. They print where they wrote and what the formulas there come to. Put `--` before a value that looks like an option.
- **Names.** A table on the open canvas comes first. `list --json` has ids for names that occur twice, and `create --canvas-name` chooses the canvas.
- **Everything else.** `tools` lists what agents can do, and `call TOOL '{…}'` runs one of those and prints its JSON. `help` has more examples.

On a Mac, `run` also runs JavaScript. Give it a file and any arguments, use `-` to read a script from standard input, or write a short script after `--eval`:

```sh
tc run report.js March 2026
tc run - < report.js
tc run --eval 'print(canvas.table("Revenue").cell("B2").value)'
```

For example, `report.js` can read two rows and add their total:

```js
const sales = canvas.table("Revenue");
const rows = sales.rows;
sales.add({Channel: args[0], Sales: rows[0].Sales + rows[1].Sales});
print("Added", args[0]);
```

The [Scripting Guide](#scripting-guide) below describes all script objects with short examples. **Help → Scripting Guide** shows that same text in the app, with a copy button for each example.

Use `tc run --one-step report.js` (also with `-` or `--eval`) to run in the app as one named undo action without saving a script. Output streams to Terminal; the app shows a short preview. Control-C or **Stop** interrupts the run. After an error with changes, Terminal exits with code 1 (130 after Control-C) and the app asks **Keep Changes** or **Undo Changes**; `tc call resolve_script '{"keep":false}'` makes the same choice. Without `--one-step`, each tool call keeps its usual undo step.

What a command changes shows at once, and each command is one Command-Z. While you type in a cell, it is refused. Errors go to standard error. The exit code is 1 if something went wrong in the app and 2 if the command itself is wrong. A formula that ends in an error is reported, but was written.

### Scripts in the app

Choose **Scripts → New Script…** for a monospaced JavaScript editor with line numbers and undo. Scripts are saved with your library; **Edit Script…** opens them again. Command-F finds exact text, and Return or Command-G finds the next match. Tab moves between the editor and its controls.

Saved scripts appear by name in **Scripts** and as **Run Name** in Quick Actions. Choosing one opens its output and runs it against the current canvas. In a script’s options menu, **Shortcut** assigns Control-Command-1 through 9 or **None**; each shortcut belongs to one active script and is saved with the library.

Click **Run** or press Command-R to run against the open canvas; **Stop** or Escape stops it. A file that you open meanwhile waits until the script is done. Output and errors appear below the editor, with the error line marked. Double-click the name to rename it. The script list has a **+** and a menu for Rename, Duplicate and Delete; deleted scripts stay in **Recently Deleted** until you recover them, and Command-Z in a deleted script brings it back.

**Copy Script** copies the whole script and shows a Terminal command using the app’s full path. Close the editor before running that command. Escape or **Done** returns to the same cells. Scripts save as you type; an empty or repeated name keeps the previous name without losing the script’s text.

### Scripting Guide

Choose **Help → Scripting Guide**, or find it in Quick Actions, to read and copy these examples. Copying never runs a script. Done or Escape returns to the same cells or unfinished text. The app reads this section directly, so there is one source for the guide.

<!-- scripting-guide:start -->
#### Run and Output

Choose Scripts → New Script…, paste an example and choose Run (Command-R). `print` writes a line and shows objects as JSON; `args` holds the arguments given in Terminal. All changes of one run are one undo step, and Stop or Escape ends it. The examples use the first table on the open canvas, so check names and ranges before you run one that writes.

```js
print("Hello from Tables.");
print("Arguments:", args);
```

#### Canvases and Charts

`canvas` is the open canvas, and `canvases` lists all of them with their names, ids and which one is `open`. `canvasNamed` finds one by name or id; use the id if several have the same name. `tables` lists its tables, `objects` its charts, function plots and text with their ids, kinds and titles, and `charts` just the titles. Every list is a fresh one. Change charts with `tool`, described below.

```js
for (const page of canvases) {
    print(page.name, page.id, page.open);
}
const page = canvasNamed(canvas.id);
print(page.tables.map(table => table.name));
print(page.objects.map(object => [object.kind, object.title, object.id]));
```

#### Function Plots

`canvas.addPlot` draws one to six functions of x. `xRange` sets both ends of the x axis; in `yRange`, `null` keeps an end automatic. The new plot is in `objects`, too.

```js
const plot = canvas.addPlot(["sin(x)", "cos(x)"],
    {xRange: [-5, 5], yRange: [-2, null], title: "Waves"});
print(plot.id, plot.title);
```

#### Tables

`canvas.table` finds a table by name or id. A table has a `name`, an `id`, a `size` and the range in use, `used`; `pivot_of` names the source of a pivot table. Tables are read whole, however large they are. Get fresh lists after you change something.

```js
const table = canvas.table(canvas.tables[0].id);
print(table.name, table.id, table.size, table.used);
print(table.header);
print(table.rows.slice(0, 2));
```

#### Cells

`cell` gives a single cell. Its `value` is a number, text, `true`, `false` or `null`, and `text` is what the cell shows, which can’t be set. Dates are text such as “2026-03-01”; a timestamp needs a time after the T. Setting `value` works like typing: “=A2*2” is a formula, “12%” a percentage, and an apostrophe keeps text as it is. `null` empties the cell. `input` is what was typed; set it to copy a value or formula exactly, whatever the cell’s format.

```js
const cell = canvas.tables[0].cell("B2");
print(cell.value, cell.text, cell.input);
cell.input = "'007";
print(cell.value);
```

#### Ranges

`range` gives a rectangle such as B2:C3. `values` is a list of rows, and `inputs` has what was typed in the same shape. Set either with rows that fit the rectangle. Numbers are values, not formatted text. `clear` empties the cells and keeps their formatting and notes. `merge` makes one cell of them, by the rules of **Merge Cells**, and `unmerge` takes it apart.

```js
const cells = canvas.tables[0].range("B2:C3");
print(cells.values);
cells.values = [[12, true], [null, "Tea"]];
print(cells.inputs);
```

#### Headings and Records

`header` has the headings as shown. `columns` lists whole columns with their `name`, and `find` finds one by heading or letter; both include the header and footer. `rows` gives one object per row, without header and footer, using the headings as names. Empty or repeated headings use column letters. `add` takes an object by heading or a list of rows. Headings you leave out keep the formulas shared by the rows above; an empty string or `null` stays blank.

```js
const table = canvas.tables[0];
const first = table.columns[0];
print(first.name, table.find(first.name).values);
print(table.rows.slice(0, 2));
table.add({[first.name]: "New Record"});
```

#### Categories

`categories` tells which columns the rows of a table are grouped by, and lists each group with its `name`, `rows`, `count` and `summaries`; it is `null` without any. `group_table` sets them, as **Add Category** does, and an empty `by` removes them. A row whose value you change goes to its new group once the script is done, so all rows keep their numbers until then.

```js
const table = canvas.addTable("Orders " + (canvas.tables.length + 1),
    [["Channel", "Amount"], ["Online", "$10"], ["Retail", "$20"], ["Online", "$30"]],
    {header: true});
tool("group_table", {table: table.id,
    by: [{column: "Channel", summaries: {Amount: "subtotal"}}]});
for (const group of table.categories.groups) {
    print(group.name[0], group.rows, group.count, group.summaries.B);
}
```

#### Create a Table

`canvas.addTable` makes a table from a name and rows of values. `header` and `footer` can be `true` or `false`. The name must be a new one, which this example finds. Text counts as typed, so put an apostrophe before text that looks like a formula.

```js
const names = canvas.tables.map(table => table.name.toLowerCase());
let name = "Script Report", number = 2;
while (names.includes(name.toLowerCase())) name = "Script Report " + number++;
const table = canvas.addTable(name,
    [["Item", "Price"], ["Tea", 4]], {header: true, footer: false});
print(table.name);
```

#### Familiar Method Names

Names from other spreadsheets work, too: `getTable`, `getTables`, `getRange` and `getCell` are `table`, `tables`, `range` and `cell`. `getValues`, `setValues`, `getValue` and `setValue` are `values` and `value`, `getInputs` and `setInputs` are `inputs`, and `getDisplayValues` and `getDisplayValue` give the text shown. `clearContent` is `clear`, `breakApart` is `unmerge`, and `addRows` is `add`. The set methods return the range, so calls can be chained.

```js
const table = canvas.getTable(canvas.getTables()[0].id);
const cells = table.getRange("B2:B3");
print(cells.getValues(), cells.getInputs(), cells.getDisplayValues());
print(table.getCell("B2").getValue());
```

#### Tools and Errors

`tool` runs any tool that agents have, with its name and an object. `tables --canvas tools` in Terminal lists them: inserting rows, sorting, formatting, adding charts and more. `summarize_table` totals rows by group without changing anything. Use `try` and `catch` to handle a tool’s error; otherwise the script stops, its line is marked, and you choose Keep Changes or Undo Changes. A mistake in a formula stays in its cell. Scripts have no access to files, the network or other programs. In Terminal, `tables --canvas run report.js` runs a file; add `--one-step` for a single undo step.

```js
const table = canvas.tables[0];
try {
    const summary = tool("summarize_table", {
        table: table.id, by: [table.columns[0].name],
        values: [{column: table.columns[1].name, how: "sum"}],
        plain: true
    });
    print(summary.rows);
} catch (error) {
    print(error.message);
}
```
<!-- scripting-guide:end -->

### AppleScript

AppleScript can work with your canvases too, from Script Editor, Shortcuts or `osascript`. The words are those of Apple Numbers, with a canvas in place of its document and sheets; choose **File → Open Dictionary…** in Script Editor to see them all. JavaScript for Automation has the same words. If the app is closed, a script opens it.

```applescript
tell application "Tables Canvas"
	tell table "Revenue" of canvas "Sales overview"
		set value of cell "B2" to 5000
		get {value, formula, formatted value} of cell "D2"
		--> {3100, "=B2-C2", "$3,100.00"}
		get value of every cell of row 2
		--> {"Online", 5000, 1900, 3100}
		get value of cell 1 of (every row whose value of cell 2 > 3000)
		--> {"Online", "Retail", "Total"}
	end tell
end tell
```

This one makes a table with a footer, adds a row above it and saves an Excel workbook:

```applescript
tell application "Tables Canvas"
	tell current canvas
		set prices to make new table with properties {name:"Prices", footer row count:1} with data {{"Item", "Price"}, {"Tea", 4}, {"Coffee", 6}, {"Total", "=SUM(B2:B3)"}}
		make new row at end of prices with data {"Cocoa", 5}
		set format of column "Price" of prices to currency
		sort prices by column "Price" direction descending
		get value of every cell of prices
		--> {"Item", "Price", "Coffee", 6, "Cocoa", 5, "Tea", 4, "Total", 15}
	end tell
	export current canvas to POSIX file "/Users/me/Desktop/Prices.xlsx" as Excel
end tell
```

- **Names.** Canvases and tables have names and numbers, also from the end, as in `table -1`. Rows have numbers, columns a letter and a heading, cells and ranges an address. If the letter of one column is the heading of another, use the number, as in `column 2`. `first`, `last`, `every`, `whose`, `count` and `exists` work as in other apps. Say which canvas a table is on, as in `table 1 of current canvas`. A table that you keep in a variable stays the same one when its name changes.
- **Values.** A cell has a number, text, a date, `true` or `false`, or `missing value` if it is empty. Text counts as typed: `"=A2*2"` is a formula and `"12%"` a percentage. Fill many cells at once with a list of rows, as in `set value of every cell of range "A2:B3" to {{"Tea", 4}, {"Coffee", 6}}`. That is one Command-Z and much faster than a loop. `value of every cell of every row of range "A2:B3"` gives such a list.
- **Tables.** Change the `name`, `row count`, `column count`, `header row count` or `footer row count` of a table, or its `locked`. `make`, `delete`, `clear`, `sort`, `add row above` and `add column after` do the rest. A new row with data goes below the last one that has any, and above a footer. In a table with [categories](#categories) all rows keep their numbers while a script is at work. They go to their groups two seconds after its last change. A deleted canvas goes to **Recently Deleted**.
- **Looks.** Set the `format`, `alignment`, `font size`, `text color` or `background color` of cells, rows, columns and ranges, the `width` of a column and the `height` of a row. Colors become the nearest one that the app has. `currency` is the one from **Settings**, but amounts that have a currency keep it. As in the app, hidden cells keep their look, and `clear` leaves them alone. Checkboxes, menus and other controls are made in the app.
- **Files.** `export` saves a canvas as `Excel`, `PDF` or `Tables Canvas`, or a table as `CSV`, and replaces a file with the same name. `open` takes all of these but PDF. While an Excel workbook is opening or waiting for a decision, AppleScript commands return error -47 rather than acting on the previous canvas. Retry after the workbook opens or you cancel.
- **JavaScript.** `do JavaScript "return canvas.tables.length"` runs JavaScript with the same objects as [on the command line](#command-line), and gets what it returns. `run saved script "Monthly Report"` runs one from the **Scripts** menu, and gets what it prints. Both take arguments, as in `with arguments {"March", "2026"}`. This way AppleScript can also use the tools that agents have for a canvas, such as those for charts. All that a script changes is one Command-Z, and nothing stays of one that fails. If it takes longer than two minutes, put it between `with timeout of 600 seconds` and `end timeout`.

Each change is one Command-Z, and **Help → Agents… → Recent Changes** lists it. While you type in a cell or drag something, changes are refused with the error number -47, and a script can try again a moment later. Locked tables and the cells of pivot tables stay as they are. macOS asks you once for each app that wants to control Tables Canvas, and keeps your answer under **Privacy & Security → Automation** in System Settings. The access that you give agents doesn’t apply to AppleScript. AppleScript can’t print, duplicate or move anything, and has no words of its own for charts and text boxes.
