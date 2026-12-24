<img src="src/icons/layers-dusk.svg" width="96" alt="Layers icon" />

# Layers

![Layers showing a sample wholesale orders workbook, with other files open as tabs](docs/screenshot.png)

A spreadsheet app for macOS. Tauri 2, React with [uiarc](https://github.com/kuratlielia/uiarc) components, and the [IronCalc](https://github.com/ironcalc/ironcalc) engine.

## Install

    curl -fsSL https://raw.githubusercontent.com/jithintm/layers/main/install.sh | sh

This puts the latest version in Applications. Run it again to update; your files and settings are not touched.

Or download `Layers-macos-universal.zip` from the [latest release](https://github.com/jithintm/layers/releases/latest), unzip it and move Layers to Applications. It needs macOS 12 or later. Layers is not signed with an Apple developer certificate, so macOS blocks a copy downloaded in a browser the first time: open System Settings, Privacy & Security, and choose Open Anyway.

## Build

    npm install
    npm run build
    open src-tauri/target/release/bundle/macos/Layers.app

`npm test` runs the core tests. Set `LAYERS_FIXTURES` to a folder holding `in.xlsx`, `old.xls` and `doc.ods` to include the import tests.

Layers was called Sheaf until 0.2.0. Its settings and recovery copies still use the old name (`dev.sheaf.app`), so nothing has to be moved.

## Files

| Format | Open | Save |
|---|---|---|
| xlsx | yes | yes |
| csv, tsv | yes | yes, one sheet, values only |
| xlsm, xltx | yes | as xlsx (macros are not kept) |
| xls, xlsb | values and formulas, no formatting | as xlsx |
| ods | values only | as xlsx |

Saving an xlsx file changes only the parts you edited, so images and anything else Layers does not show stay in the file. The result is read back and checked before it replaces the original. If an edit makes that impossible, Layers says what would be lost and asks first. Macros are not kept.

## Tabs

Every workbook opens as a tab in one window, listed in a sidebar. There is no title bar.
Drag a tab to reorder it. If Layers quits unexpectedly, your open tabs and unsaved changes come back next time; the file itself is not written without a save, unless you turn on Save by itself.
Collapse the sidebar with its button or ⌘\\; while collapsed, move to the left edge to peek at it.
⌘T or ⌘N new tab, ⌘W close tab, ⇧⌘W close window, ⌃Tab / ⌃⇧Tab next and previous, ⌘1–⌘9 jump to a tab.

## Insert

The Insert button, and the Insert menu, add these. Each is one ⌘Z and is saved in the xlsx file.

- **Summary table**: drag column names to group and total a table, down the side and across the top. It goes on its own sheet. When the table changes, a line above the summary offers to refresh it. Other apps see plain numbers, not a PivotTable, and PivotTables made in Excel can't be changed here.
- **Subtotals** and **groups**: a total under each group, and arrows beside the row numbers to fold rows.
- **Charts on the sheet**: column, bar, line and pie. Charts made in Excel show where Excel put them; kinds Layers can't draw show as an empty frame and stay in the file.
- **Trend lines**: small charts inside cells.
- **Dropdown lists**: every cell with a list has an arrow (or ⌥↓). Start typing to narrow the list, then Enter. Give each choice a color; colors are saved as ordinary color rules, so Excel shows them too. Anything not on the list is refused, or asked about. **Rules** do the same for numbers, dates and text length.
- **Comments** (⇧F2), **links** (⌘K; ⌘-click opens one, only web and mail addresses) and **names** for ranges. Typing a new name in the address box names the selection. Conversations made in Excel can be read, not changed.

## Saving by itself and earlier versions

Each save first keeps the version it replaces, up to 30 for a file and 500 MB in all, in a private folder on this Mac. File, Earlier Versions opens one as a copy. Save by itself, in Settings, is off until you turn it on. It saves an xlsx file a few seconds after the last change, and never when something would be lost, when the file changed on disk, or for files from OneDrive sign-in.

## Keys

⇧⌘F, or the filter button, puts a filter on the selected table. Click the arrow in a header cell to choose values. Edits, copy and delete only touch rows on screen. What is filtered shows above the sheet; click ✕ there to clear it. A filter you add in Layers is not saved in the file (one the file already had stays in it), and SUBTOTAL still counts hidden rows.

⌘P opens Quick Open. It lists recent and nearby spreadsheets, and typing searches every file name in your home folder and external drives through Spotlight. Spreadsheets open in Layers; other files open in their usual app. ⌘O opens the macOS file dialog.

⌘ with an arrow key jumps to the edge of the data. The address box takes a cell, a range, a sheet name or `Sheet!A1`. ⌘= and ⌘- zoom, ⌘0 resets.

⌘F finds and ⌥⌘F replaces, in one sheet or all of them. ⌥⌘T adds a total; the Σ button also has average, count, smallest and largest. The brush copies a look onto other cells; double-click it to paint many. Typing text offers entries already in the column: Enter takes the grey ending, Backspace drops it. Click a total in the bottom bar to copy it. Typing a formula shows matching functions, names and sheets, and colours the cells it uses.

⌥⌘I shows a summary of the selected column. A small wand on a column heading means it has dates or numbers stored as text; click it to preview and fix them. Colour rules, in the right-click menu, show on the sheet while you choose them. ⌥⌘P prints.

⇧⌘V pastes values only and ⌥⌘V formatting only. The right-click menu also pastes with rows and columns swapped, as values.

Enter commits. Shift+Enter or Option+Enter adds a line inside the cell.

## Appearance

⌘, opens Settings. Layers follows the light or dark mode of your Mac; choose Light or Dark there to set it for Layers alone. The slider below makes light mode yellower, or dark mode lighter; each remembers its own setting.

Themes (in the Layers menu, or the button in Settings) has 23 looks, from gradients such as Aurora and Sunset to Catppuccin, Nord and Rosé Pine, each in light and dark. Customize makes your own: the sheet's background, text, grid lines and accent, the colors of cells named in a formula, and the window gradient. See-through cells lets the window colors show behind the cells. Work area > Own color does the opposite: the cells become one solid color, and the gradient stays around them. Text is adjusted until it reads, whatever you pick; cells with their own colors, printing and saved charts are not touched.

You can also pick the Dusk or Night app icon. It changes in the Dock at once and on the app itself, so it stays after you quit and after updates.

## Updates

Once a day, and when you choose Layers, Check for Updates, Layers asks GitHub whether a newer release is out. Only the request itself is sent. Update downloads it and puts it in place while Layers keeps running; only a file signed with the release key is accepted. Restart then opens the new version with the same tabs and unsaved changes; filters and undo history start afresh. The same line appears if you replace the app in Applications yourself.

To publish: raise `version` in `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml` and `package.json`, commit, then push a tag such as `v0.2.0`. GitHub builds, signs and publishes it, using the `TAURI_SIGNING_PRIVATE_KEY` and `LAYERS_CERTIFICATE` repository secrets.

`scripts/build-signed.sh` builds the app signed with its own certificate, so macOS sees each version as the same app and keeps the folder access you allowed. A plain `npx tauri build` works without the certificate, but macOS then asks about each folder again.

## Charts

⇧⌘C, or Insert, Chart from a table, opens the chart screen. Layers finds the tables in the workbook; tick one, or several to add them together by matching headings. Choose what to show, what to group by (dates can be grouped by day, month or year), and pie, bars or line. Copy or save the chart as a picture, or add its numbers as a new sheet. Put in the file adds that sheet with the chart beside it, so Excel shows it too. Keep beside sheet puts a chart next to the grid, where it follows your edits. Kept charts are stored by Layers on this Mac, not in the workbook, and rows hidden by a filter are left out.

## Agents

Claude Code and other agents that speak MCP can read, total and edit the workbooks open in Layers, unsaved changes included, and get a picture of cells to check how they look. No AI is built in, and this is off until you turn it on:

1. In the menu bar, choose Layers, Allow AI Agents.
2. Add Layers to your agent. For Claude Code:

       claude mcp add --scope user layers -- /Applications/Layers.app/Contents/MacOS/layers mcp

Every edit shows in the window at once and is one ⌘Z. Nothing is written to disk until the agent calls its save tool, which never replaces another file and refuses to save over an original that would lose content. Whatever an agent reads goes to that agent's provider. While the switch is on, any program running under your macOS account can connect.

## OneDrive

With the OneDrive app installed, use File, Open from OneDrive, to work in its synced folder. Without it, the Advanced option in that dialog signs in through Microsoft Graph and needs a Microsoft Entra client ID. That path is tested against a mock server only.

## Third party

`src/registry` and `src/lib` come from uiarc (MIT, see `src/registry/LICENSE.uiarc`), with a right-click-only option added to the context menu. `vendor/ironcalc` is IronCalc 0.9.1 (MIT or Apache 2.0) with a fix for absolute comment paths, and `vendor/ironcalc_base` is its core with fixes that keep text such as `001` a text (see its `CHANGES-SHEAF.md`). `vendor/xlsx-patch` comes from [GridPath](https://github.com/pixelsmasher13/gridpath) (Apache 2.0); its changes are listed in `vendor/xlsx-patch/CHANGES-SHEAF.md`.
