# Sheaf

![Sheaf showing a sample wholesale orders workbook, with other files open as tabs](docs/screenshot.png)

A spreadsheet app for macOS. Tauri 2, React with [uiarc](https://github.com/kuratlielia/uiarc) components, and the [IronCalc](https://github.com/ironcalc/ironcalc) engine.

## Build

    npm install
    npm run build
    open src-tauri/target/release/bundle/macos/Sheaf.app

`npm test` runs the core tests. Set `SHEAF_FIXTURES` to a folder holding `in.xlsx`, `old.xls` and `doc.ods` to include the import tests.

## Files

| Format | Open | Save |
|---|---|---|
| xlsx | yes | yes |
| csv, tsv | yes | yes, one sheet, values only |
| xlsm, xltx | yes | as xlsx (macros are not kept) |
| xls, xlsb | values and formulas, no formatting | as xlsx |
| ods | values only | as xlsx |

Charts, images, comments, data validation, filters, pivot tables and macros are not kept. Sheaf detects these on open and will not overwrite the original without confirmation.

## Tabs

Every workbook opens as a tab in one window, listed in a sidebar. There is no title bar.
Collapse the sidebar with its button or ⌘\\; while collapsed, move to the left edge to peek at it.
⌘T or ⌘N new tab, ⌘W close tab, ⇧⌘W close window, ⌃Tab / ⌃⇧Tab next and previous, ⌘1–⌘9 jump to a tab.

## Keys

⇧⌘F, or the filter button, puts a filter on the selected table. Click the arrow in a header cell to choose values. Edits, copy and delete only touch rows on screen. Filters are not saved in the file, and SUBTOTAL still counts hidden rows.

⌘P opens Quick Open. It lists recent and nearby spreadsheets, and typing searches every file name in your home folder and external drives through Spotlight. Spreadsheets open in Sheaf; other files open in their usual app. ⌘O opens the macOS file dialog.

Enter commits. Shift+Enter or Option+Enter adds a line inside the cell.

## OneDrive

With the OneDrive app installed, use File, Open from OneDrive, to work in its synced folder. Without it, the Advanced option in that dialog signs in through Microsoft Graph and needs a Microsoft Entra client ID. That path is tested against a mock server only.

## Third party

`src/registry` and `src/lib` come from uiarc (MIT, see `src/registry/LICENSE.uiarc`), with a right-click-only option added to the context menu. `vendor/ironcalc` is IronCalc 0.9.1 (MIT or Apache 2.0) with a fix for absolute comment paths.
