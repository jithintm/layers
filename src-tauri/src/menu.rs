use tauri::menu::{AboutMetadata, CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Emitter, Manager, Wry};

fn item(app: &AppHandle, id: &str, label: &str, keys: &str) -> tauri::Result<MenuItem<Wry>> {
    MenuItem::with_id(app, id, label, true, (!keys.is_empty()).then_some(keys))
}

pub fn build(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let agents =
        CheckMenuItem::with_id(app, "agents", "Allow AI Agents", true, false, None::<&str>)?;
    app.manage(crate::app::agent::Switch(agents.clone()));
    let line = || PredefinedMenuItem::separator(app);
    Menu::with_items(
        app,
        &[
            &Submenu::with_items(
                app,
                "Layers",
                true,
                &[
                    &PredefinedMenuItem::about(app, None, Some(AboutMetadata::default()))?,
                    &item(app, "checkUpdates", "Check for Updates…", "")?,
                    &line()?,
                    &item(app, "settings", "Settings…", "Cmd+,")?,
                    &item(app, "themes", "Themes…", "")?,
                    &agents,
                    &line()?,
                    &PredefinedMenuItem::services(app, None)?,
                    &line()?,
                    &PredefinedMenuItem::hide(app, None)?,
                    &PredefinedMenuItem::hide_others(app, None)?,
                    &line()?,
                    &item(app, "quit", "Quit Layers", "Cmd+Q")?,
                ],
            )?,
            &Submenu::with_items(
                app,
                "File",
                true,
                &[
                    &item(app, "new", "New Workbook", "Cmd+N")?,
                    &item(app, "newTab", "New Tab", "Cmd+T")?,
                    &item(app, "open", "Open…", "Cmd+O")?,
                    &item(app, "quickOpen", "Quick Open…", "Cmd+P")?,
                    &line()?,
                    &item(app, "save", "Save", "Cmd+S")?,
                    &item(app, "saveAs", "Save As…", "Cmd+Shift+S")?,
                    &item(app, "exportCsv", "Export Sheet as CSV…", "")?,
                    &line()?,
                    &item(app, "odOpen", "Open from OneDrive…", "Cmd+Shift+O")?,
                    &item(app, "odSave", "Upload to OneDrive…", "Cmd+Shift+U")?,
                    &line()?,
                    &item(app, "versions", "Earlier Versions…", "")?,
                    &item(app, "print", "Print…", "Cmd+Alt+P")?,
                    &line()?,
                    &item(app, "closeTab", "Close Tab", "Cmd+W")?,
                    &item(app, "closeWindow", "Close Window", "Cmd+Shift+W")?,
                ],
            )?,
            &Submenu::with_items(
                app,
                "Edit",
                true,
                &[
                    &item(app, "undo", "Undo", "Cmd+Z")?,
                    &item(app, "redo", "Redo", "Cmd+Shift+Z")?,
                    &line()?,
                    &PredefinedMenuItem::cut(app, None)?,
                    &PredefinedMenuItem::copy(app, None)?,
                    &PredefinedMenuItem::paste(app, None)?,
                    &item(app, "pasteValues", "Paste Values Only", "Cmd+Shift+V")?,
                    &item(app, "pasteFormats", "Paste Formatting Only", "Cmd+Alt+V")?,
                    &item(app, "pasteSwapped", "Paste with Rows and Columns Swapped", "")?,
                    &item(app, "selectAll", "Select All", "Cmd+A")?,
                    &line()?,
                    &item(app, "find", "Find…", "Cmd+F")?,
                    &item(app, "replace", "Find and Replace…", "Cmd+Alt+F")?,
                    &item(app, "findNext", "Find Next", "Cmd+G")?,
                    &item(app, "findPrev", "Find Previous", "Cmd+Shift+G")?,
                ],
            )?,
            &Submenu::with_items(
                app,
                "Insert",
                true,
                &[
                    &item(app, "pivot", "Summary Table…", "")?,
                    &item(app, "subtotals", "Subtotals…", "")?,
                    &line()?,
                    &item(app, "figure", "Chart on the Sheet…", "")?,
                    &item(app, "trends", "Trend Lines in Cells…", "")?,
                    &line()?,
                    &item(app, "comment", "Comment…", "")?,
                    &item(app, "link", "Link…", "Cmd+K")?,
                    &item(app, "names", "Names…", "")?,
                ],
            )?,
            &Submenu::with_items(
                app,
                "Format",
                true,
                &[
                    &item(app, "bold", "Bold", "Cmd+B")?,
                    &item(app, "italic", "Italic", "Cmd+I")?,
                    &item(app, "underline", "Underline", "Cmd+U")?,
                    &line()?,
                    &item(app, "painter", "Copy Look onto Other Cells", "")?,
                    &item(app, "rules", "Colour Rules…", "")?,
                ],
            )?,
            &Submenu::with_items(
                app,
                "Data",
                true,
                &[
                    &item(app, "sortAsc", "Sort A → Z", "")?,
                    &item(app, "sortDesc", "Sort Z → A", "")?,
                    &item(app, "sortCustom", "Sort…", "Cmd+Shift+R")?,
                    &item(app, "filter", "Filter", "Cmd+Shift+F")?,
                    &line()?,
                    &item(app, "autoSum", "AutoSum", "Cmd+Alt+T")?,
                    &item(app, "average", "Average", "")?,
                    &item(app, "count", "Count Numbers", "")?,
                    &item(app, "min", "Smallest", "")?,
                    &item(app, "max", "Largest", "")?,
                    &line()?,
                    &item(app, "checks", "Dropdown List and Rules…", "")?,
                    &item(app, "group", "Group Rows", "Cmd+Alt+G")?,
                    &item(app, "ungroup", "Ungroup Rows", "")?,
                    &item(app, "foldAll", "Fold All Groups", "")?,
                    &item(app, "openAll", "Open All Groups", "")?,
                    &line()?,
                    &item(app, "column", "Column Summary", "Cmd+Alt+I")?,
                    &item(app, "convert", "Text to Dates or Numbers…", "")?,
                    &line()?,
                    &item(app, "chart", "Chart…", "Cmd+Shift+C")?,
                    &item(app, "charts", "Charts Beside Sheet", "")?,
                ],
            )?,
            &Submenu::with_items(
                app,
                "View",
                true,
                &[
                    &item(app, "zoomIn", "Zoom In", "Cmd+=")?,
                    &item(app, "zoomOut", "Zoom Out", "Cmd+-")?,
                    &item(app, "zoomReset", "Actual Size", "Cmd+0")?,
                    &line()?,
                    &item(app, "sidebar", "Show or Hide Tabs", "Cmd+\\")?,
                ],
            )?,
            &Submenu::with_items(
                app,
                "Window",
                true,
                &[
                    &PredefinedMenuItem::minimize(app, None)?,
                    &PredefinedMenuItem::maximize(app, None)?,
                    &PredefinedMenuItem::fullscreen(app, None)?,
                    &line()?,
                    &item(app, "nextTab", "Next Tab", "Ctrl+Tab")?,
                    &item(app, "prevTab", "Previous Tab", "Ctrl+Shift+Tab")?,
                    &line()?,
                    &item(app, "tab1", "Tab 1", "Cmd+1")?,
                    &item(app, "tab2", "Tab 2", "Cmd+2")?,
                    &item(app, "tab3", "Tab 3", "Cmd+3")?,
                    &item(app, "tab4", "Tab 4", "Cmd+4")?,
                    &item(app, "tab5", "Tab 5", "Cmd+5")?,
                    &item(app, "tab6", "Tab 6", "Cmd+6")?,
                    &item(app, "tab7", "Tab 7", "Cmd+7")?,
                    &item(app, "tab8", "Tab 8", "Cmd+8")?,
                    &item(app, "tab9", "Last Tab", "Cmd+9")?,
                ],
            )?,
        ],
    )
}

pub fn handle(app: &AppHandle, id: &str) {
    if id == "agents" {
        return crate::app::agent::store_switch(app);
    }
    match app.get_webview_window("main") {
        Some(window) if id == "quit" || id == "closeWindow" => {
            let _ = window.close();
        }
        Some(_) => {
            let _ = app.emit_to("main", "menu", id);
        }
        None if id == "quit" => app.exit(0),
        None => {}
    }
}
