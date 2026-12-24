//! What an agent can do to the open workbooks, and the private socket it asks through.
use std::sync::atomic::{AtomicBool, Ordering};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::mpsc::{sync_channel, SyncSender};

use super::*;
use crate::doc::{SortKey, MAX_COL, MAX_ROW};
use crate::tools::{parse_range, sheet_index};
use crate::query::{self, column_index, raw, Condition, Measure, Query, Source};

const READ_CELLS: i32 = 5_000;
const WRITE_CELLS: usize = 20_000;
const SPREADSHEETS: [&str; 8] = ["xlsx", "xlsm", "xltx", "xls", "xlsb", "ods", "csv", "tsv"];

/// A tool's answer, and the tab the window has to redraw because of it.
pub struct Outcome {
    pub value: Value,
    changed: Option<(u32, String)>,
}

fn read(value: Value) -> Res<Outcome> {
    Ok(Outcome {
        value,
        changed: None,
    })
}

type Painted = Res<Value>;
/// Pictures the window was asked to draw, by number.
static WANTED: Mutex<(u64, Option<HashMap<u64, SyncSender<Painted>>>)> = Mutex::new((0, None));

/// Asks the window to draw cells. The workbooks must not be locked here: the window reads them to draw.
fn picture(app: &AppHandle, what: &Value) -> Painted {
    let (send, receive) = sync_channel(1);
    let id = {
        let mut wanted = lock(&WANTED);
        wanted.0 += 1;
        let id = wanted.0;
        wanted.1.get_or_insert_default().insert(id, send);
        id
    };
    let mut ask = what.clone();
    ask["id"] = json!(id);
    let sent = app.emit_to("main", "picture", ask).map_err(|e| e.to_string());
    let result = sent.and_then(|_| {
        receive
            .recv_timeout(std::time::Duration::from_secs(20))
            .map_err(|_| "Layers could not draw the picture in time. Use read_cells, or ask the user to bring the Layers window to the front and try again.".to_string())?
    });
    if let Some(all) = &mut lock(&WANTED).1 {
        all.remove(&id);
    }
    result
}

/// The window's answer: a PNG and the cells on it, or why there is none.
#[tauri::command]
pub fn picture_done(id: u64, data: Option<String>, range: Option<Range>, whole: Option<Range>, error: Option<String>) {
    let send = lock(&WANTED).1.as_mut().and_then(|all| all.remove(&id));
    let png = data.as_deref().and_then(|d| d.strip_prefix("data:image/png;base64,"));
    let painted = match (png, range) {
        (Some(png), Some(range)) => Ok(json!({ "png": png, "range": range_name(range), "whole": whole.map(range_name) })),
        _ => Err(error.unwrap_or("Layers could not draw the picture.".into())),
    };
    if let Some(send) = send {
        let _ = send.try_send(painted);
    }
}

/// The "Allow AI Agents" menu item.
pub struct Switch(pub tauri::menu::CheckMenuItem<tauri::Wry>);

pub fn allowed(app: &AppHandle) -> bool {
    settings(app).agents
}

/// Saves the switch. If that fails the tick goes back to what is stored.
pub fn store_switch(app: &AppHandle) {
    let switch = &app.state::<Switch>().0;
    let mut s = settings(app);
    s.agents = switch.is_checked().unwrap_or(false);
    if store_settings(app, &s).is_err() {
        let _ = switch.set_checked(allowed(app));
    }
}

const OFF: &str =
    "Agent access is off. The user can turn it on in the menu bar: Layers > Allow AI Agents.";

pub fn socket_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("LAYERS_SOCKET") {
        return Some(path.into());
    }
    let home = PathBuf::from(std::env::var_os("HOME")?);
    Some(home.join("Library/Application Support/dev.sheaf.app/agent.sock"))
}

static LISTENING: AtomicBool = AtomicBool::new(false);

/// Frees the socket for the Layers that is about to replace this one.
pub fn release() {
    if LISTENING.swap(false, Ordering::SeqCst) {
        if let Some(path) = socket_path() {
            let _ = fs::remove_file(path);
        }
    }
}

/// Serves agents until the app quits. A second copy of the app leaves the first one's socket alone.
pub fn listen(app: AppHandle) {
    let start = || -> std::io::Result<Option<UnixListener>> {
        let Some(path) = socket_path() else {
            return Ok(None);
        };
        if UnixStream::connect(&path).is_ok() {
            return Ok(None);
        }
        let _ = fs::remove_file(&path);
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let listener = UnixListener::bind(&path)?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
        Ok(Some(listener))
    };
    let listener = match start() {
        Ok(Some(listener)) => listener,
        Ok(None) => return,
        Err(e) => return eprintln!("Agents can't connect: {e}"),
    };
    LISTENING.store(true, Ordering::SeqCst);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let app = app.clone();
            std::thread::spawn(move || answer(&app, stream));
        }
    });
}

fn answer(app: &AppHandle, stream: UnixStream) {
    let Ok(mut out) = stream.try_clone() else {
        return;
    };
    for line in BufReader::new(stream).lines() {
        let Ok(line) = line else { return };
        let request: Value = serde_json::from_str(&line).unwrap_or_default();
        let tool = request["tool"].as_str().unwrap_or_default();
        if !allowed(app) {
            if writeln!(out, "{}", json!({ "error": OFF })).is_err() {
                return;
            }
            continue;
        }
        let result = catch_unwind(AssertUnwindSafe(|| {
            call(
                &mut lock(&app.state::<App>().tabs),
                tool,
                &request["arguments"],
            )
        }))
        .unwrap_or_else(|_| Err("Layers could not do that.".into()))
        .and_then(|mut outcome| {
            if tool == "see_cells" {
                let mut painted = picture(app, &outcome.value)?;
                painted["sheet"] = outcome.value["name"].take();
                if painted["whole"].is_string() && painted["range"] != painted["whole"] {
                    painted["cut"] = painted["whole"].take();
                }
                outcome.value = painted;
            }
            Ok(outcome)
        });
        let reply = match result {
            Ok(outcome) => {
                if tool == "open_workbook" || tool == "save_workbook" {
                    if let Some(path) = outcome.value["path"].as_str() {
                        remember(app, Path::new(path));
                    }
                }
                if let Some((tab, note)) = outcome.changed {
                    let _ = app.emit_to(
                        "main",
                        "changed",
                        json!({ "tab": tab, "note": format!("An agent {note}") }),
                    );
                }
                json!({ "ok": outcome.value })
            }
            Err(message) => json!({ "error": message }),
        };
        if writeln!(out, "{reply}").is_err() {
            return;
        }
    }
}

fn column_name(mut c: i32) -> String {
    let mut name = String::new();
    while c > 0 {
        name.insert(0, (b'A' + ((c - 1) % 26) as u8) as char);
        c = (c - 1) / 26;
    }
    name
}

fn cell_name(r: i32, c: i32) -> String {
    format!("{}{r}", column_name(c))
}

fn range_name(range: Range) -> String {
    let (a, b) = (cell_name(range.r0, range.c0), cell_name(range.r1, range.c1));
    if a == b {
        a
    } else {
        format!("{a}:{b}")
    }
}

fn text<'a>(args: &'a Value, key: &str) -> Res<&'a str> {
    args[key]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("\"{key}\" is missing."))
}

fn list<T: serde::de::DeserializeOwned>(args: &Value, key: &str) -> Res<Vec<T>> {
    match &args[key] {
        Value::Null => Ok(Vec::new()),
        value => serde_json::from_value(value.clone()).map_err(|e| format!("\"{key}\": {e}")),
    }
}

/// The range in `key`, which may name its sheet: `Orders!A1:B2`.
fn target(doc: &Doc, args: &Value, key: &str) -> Res<Range> {
    let given = text(args, key)?;
    let (sheet, cells) = match given.rsplit_once('!') {
        Some((sheet, cells)) => (Some(sheet.trim_matches('\'')), cells),
        None => (args["sheet"].as_str(), given),
    };
    parse_range(sheet_index(doc, sheet)?, cells)
}

fn sheet_name(doc: &Doc, sheet: u32) -> String {
    doc.sheets()
        .into_iter()
        .nth(sheet as usize)
        .map(|s| s.name)
        .unwrap_or_default()
}

fn describe(tabs: &Tabs, id: u32) -> Res<Value> {
    let s = tabs.sessions.get(&id).ok_or("That tab is closed.")?;
    let mut sheets = Vec::new();
    for sheet in s.doc.sheets() {
        let (rows, cols) = s.doc.used(sheet.index)?;
        let mut entry =
            json!({ "name": sheet.name, "used": format!("A1:{}", cell_name(rows, cols)) });
        if sheet.hidden {
            entry["hidden"] = json!(true);
        }
        if let Some(f) = s.doc.filter(sheet.index) {
            entry["rowsHiddenByFilter"] = json!(f.hidden.len());
        }
        sheets.push(entry);
    }
    Ok(json!({
        "workbook": id,
        "name": s.name,
        "path": s.path,
        "onScreen": tabs.active == id,
        "unsavedChanges": s.doc.dirty(),
        "sheets": sheets,
    }))
}

fn no_hidden(doc: &Doc, range: Range) -> Res<()> {
    if doc.has_hidden(range.sheet, range.r0, range.r1) {
        return Err(
            "A filter is hiding rows in that range. Ask the user to remove the filter first."
                .into(),
        );
    }
    Ok(())
}

fn read_cells(doc: &Doc, args: &Value) -> Res<Value> {
    let range = if args["range"].is_null() {
        parse_range(sheet_index(doc, args["sheet"].as_str())?, "A1:XFD1048576")?
    } else {
        target(doc, args, "range")?
    };
    let range = doc.clamp_to_used(range)?;
    let width = range.c1 - range.c0 + 1;
    let last = range.r1.min(range.r0 + (READ_CELLS / width).max(1) - 1);
    let show = args["show"].as_str().unwrap_or("text");
    let (mut rows, mut hidden, mut size) = (Vec::new(), Vec::new(), 0);
    let mut end = range.r0;
    for r in range.r0..=last {
        let mut row = Vec::new();
        for c in range.c0..=range.c1 {
            row.push(match show {
                "text" => json!(doc.model.get_formatted_cell_value(range.sheet, r, c)?),
                "values" => raw(doc, range.sheet, r, c)?,
                "formulas" => json!(doc.content(range.sheet, r, c)?),
                _ => return Err("\"show\" is text, values or formulas.".into()),
            });
        }
        if doc.is_hidden(range.sheet, r) {
            hidden.push(r);
        }
        let row = json!({ "row": r, "cells": row });
        size += row.to_string().len();
        rows.push(row);
        end = r;
        if size > 60_000 {
            break;
        }
    }
    let mut out = json!({
        "sheet": sheet_name(doc, range.sheet),
        "range": range_name(Range { r1: end, ..range }),
        "rows": rows,
    });
    if end < range.r1 {
        out["truncated"] = json!(format!(
            "Not all rows fit. Continue with range {}.",
            range_name(Range {
                r0: end + 1,
                ..range
            })
        ));
    }
    if !hidden.is_empty() {
        out["rowsHiddenByFilter"] = json!(hidden);
    }
    Ok(out)
}

fn find_cells(doc: &Doc, args: &Value) -> Res<Value> {
    let needle = text(args, "query")?.to_lowercase();
    let only = args["sheet"]
        .as_str()
        .map(|name| sheet_index(doc, Some(name)))
        .transpose()?;
    let (mut found, mut total) = (Vec::new(), 0);
    for sheet in doc.sheets() {
        if only.is_some_and(|i| i != sheet.index) {
            continue;
        }
        let (rows, cols) = doc.used(sheet.index)?;
        for r in 1..=rows {
            for c in 1..=cols {
                let shown = doc.model.get_formatted_cell_value(sheet.index, r, c)?;
                if shown.to_lowercase().contains(&needle) {
                    total += 1;
                    if found.len() < 100 {
                        found.push(
                            json!({ "sheet": sheet.name, "cell": cell_name(r, c), "text": shown }),
                        );
                    }
                }
            }
        }
    }
    Ok(json!({ "total": total, "matches": found }))
}

/// How a JSON value is typed into a cell.
fn typed(value: &Value) -> Res<String> {
    Ok(match value {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Bool(b) => b.to_string().to_uppercase(),
        Value::Number(n) => n.to_string(),
        _ => return Err("A cell takes text, a number, true, false or null.".into()),
    })
}

fn inputs(doc: &Doc, args: &Value) -> Res<(u32, Vec<(i32, i32, String)>)> {
    let mut cells = Vec::new();
    let mut push = |r: i32, c: i32, value: &Value| -> Res<()> {
        if r > MAX_ROW || c > MAX_COL {
            return Err("That goes past the edge of the sheet.".into());
        }
        cells.push((r, c, typed(value)?));
        Ok(())
    };
    let sheet = if args["start"].is_string() {
        let start = target(doc, args, "start")?;
        for (r, row) in (start.r0..).zip(list::<Vec<Value>>(args, "rows")?) {
            for (c, value) in (start.c0..).zip(row) {
                push(r, c, &value)?;
            }
        }
        start.sheet
    } else {
        let sheet = sheet_index(doc, args["sheet"].as_str())?;
        for (name, value) in args["cells"].as_object().into_iter().flatten() {
            let at = parse_range(sheet, name)?;
            if (at.r0, at.c0) != (at.r1, at.c1) {
                return Err(format!("\"{name}\" is not a single cell."));
            }
            push(at.r0, at.c0, value)?;
        }
        sheet
    };
    match cells.len() {
        0 => Err("Give \"start\" with \"rows\", or \"cells\".".into()),
        n if n > WRITE_CELLS => Err(format!(
            "That is {n} cells. Write at most {WRITE_CELLS} at a time."
        )),
        _ => Ok((sheet, cells)),
    }
}

/// What the cells show after a write, so the agent sees errors and reinterpreted text.
fn readback(doc: &Doc, sheet: u32, cells: &[(i32, i32, String)]) -> Res<Value> {
    let (mut shown, mut errors, mut changed) = (serde_json::Map::new(), Vec::new(), Vec::new());
    for (r, c, input) in cells {
        let name = cell_name(*r, *c);
        let text = doc.model.get_formatted_cell_value(sheet, *r, *c)?;
        if doc.kind(sheet, *r, *c)? == "error" {
            if errors.len() < 50 {
                errors.push(json!(format!("{name}: {text}")));
            }
        } else if !input.starts_with(['=', '\'']) && text != *input && changed.len() < 50 {
            changed.push(json!(format!("{name}: \"{input}\" shows as \"{text}\"")));
        }
        if shown.len() < 200 {
            shown.insert(name, json!(text));
        }
    }
    let mut out = json!({ "written": cells.len(), "nowShows": shown });
    if !errors.is_empty() {
        out["errors"] = json!(errors);
    }
    if !changed.is_empty() {
        out["reinterpreted"] = json!(changed);
        out["hint"] = json!("Start the value with ' to keep it exactly as text.");
    }
    Ok(out)
}

fn styles(args: &Value) -> Res<Vec<(&'static str, String)>> {
    let mut out = Vec::new();
    for (key, path) in [
        ("bold", "font.b"),
        ("italic", "font.i"),
        ("underline", "font.u"),
        ("wrap", "alignment.wrap_text"),
    ] {
        if let Some(on) = args[key].as_bool() {
            out.push((path, on.to_string()));
        }
    }
    for (key, path) in [
        ("textColor", "font.color"),
        ("fillColor", "fill.color"),
        ("numberFormat", "num_fmt"),
        ("align", "alignment.horizontal"),
    ] {
        if let Some(value) = args[key].as_str() {
            out.push((path, value.to_string()));
        }
    }
    if out.is_empty() {
        return Err("Say what formatting to apply.".into());
    }
    Ok(out)
}

/// Makes the change and returns the answer with a short note for the user.
fn change(s: &mut Session, tool: &str, args: &Value) -> Res<(Value, String)> {
    let doc = &mut s.doc;
    Ok(match tool {
        "write_cells" => {
            let (sheet, cells) = inputs(doc, args)?;
            doc.set_inputs(sheet, &cells)?;
            let rows = cells.iter().map(|c| c.0);
            let cols = cells.iter().map(|c| c.1);
            let area = range_name(Range {
                sheet,
                r0: rows.clone().min().unwrap_or(1),
                c0: cols.clone().min().unwrap_or(1),
                r1: rows.max().unwrap_or(1),
                c1: cols.max().unwrap_or(1),
            });
            let note = format!("changed {}!{area}", sheet_name(doc, sheet));
            (readback(doc, sheet, &cells)?, note)
        }
        "clear_cells" => {
            let range = doc.clamp_to_used(target(doc, args, "range")?)?;
            no_hidden(doc, range)?;
            doc.clear(range, "contents")?;
            let area = range_name(range);
            (json!({ "cleared": area }), format!("cleared {area}"))
        }
        "format_cells" => {
            let range = doc.clamp_to_used(target(doc, args, "range")?)?;
            no_hidden(doc, range)?;
            doc.set_styles(range, &styles(args)?)?;
            let area = range_name(range);
            (json!({ "formatted": area }), format!("formatted {area}"))
        }
        "sort_range" => {
            let range = doc.clamp_to_used(target(doc, args, "range")?)?;
            let column = text(args, "column")?;
            let column = column_index(column)
                .filter(|c| (range.c0..=range.c1).contains(c))
                .ok_or_else(|| format!("Column \"{column}\" is not in {}.", range_name(range)))?;
            let key = SortKey {
                column,
                ascending: !args["descending"].as_bool().unwrap_or(false),
            };
            doc.sort(range, &[key], args["header"].as_bool().unwrap_or(true))?;
            let area = range_name(range);
            (json!({ "sorted": area }), format!("sorted {area}"))
        }
        "insert_or_delete" => {
            let op = match text(args, "action")? {
                "insert_rows" => "insertRows",
                "delete_rows" => "deleteRows",
                "insert_columns" => "insertCols",
                "delete_columns" => "deleteCols",
                other => return Err(format!("Unknown action \"{other}\".")),
            };
            let range = target(doc, args, "at")?;
            let rows = op.ends_with("Rows");
            let whole = if rows {
                (range.c0, range.c1) == (1, MAX_COL)
            } else {
                (range.r0, range.r1) == (1, MAX_ROW)
            };
            if !whole {
                return Err(
                    "\"at\" is whole rows such as 5:7, or whole columns such as B:C.".into(),
                );
            }
            if op == "deleteRows" {
                no_hidden(doc, range)?;
            }
            let (at, count) = if rows {
                (range.r0, range.r1 - range.r0 + 1)
            } else {
                (range.c0, range.c1 - range.c0 + 1)
            };
            doc.structure(range.sheet, op, at, count)?;
            let at = text(args, "at")?;
            let verb = if op.starts_with("insert") {
                "inserted"
            } else {
                "deleted"
            };
            let what = if rows { "rows" } else { "columns" };
            (json!({ verb: at }), format!("{verb} {what} {at}"))
        }
        "add_sheet" => {
            let name = text(args, "name")?;
            doc.add_sheet(name)?;
            (json!({ "added": name }), format!("added the sheet {name}"))
        }
        "rename_sheet" => {
            let (from, to) = (text(args, "sheet")?, text(args, "name")?);
            let sheet = sheet_index(doc, Some(from))?;
            doc.sheet_op("rename", sheet, to)?;
            (json!({ "renamed": to }), format!("renamed {from} to {to}"))
        }
        _ => return Err(format!("Unknown tool \"{tool}\".")),
    })
}

fn save(tabs: &mut Tabs, id: u32, args: &Value) -> Res<Outcome> {
    let path = match args["path"].as_str() {
        None => None,
        Some(path) => {
            let path = PathBuf::from(path);
            if !path.is_absolute() {
                return Err("\"path\" must be a full path.".into());
            }
            if fs::symlink_metadata(&path).is_ok() {
                return Err(format!(
                    "{} already exists. Choose a new name.",
                    path.display()
                ));
            }
            Some(path)
        }
    };
    let s = tabs.sessions.get(&id).ok_or("That tab is closed.")?;
    if path.is_none() && s.remote.is_some() {
        return Err("That workbook came from OneDrive. Ask the user to save it with ⌘S.".into());
    }
    let sheet = sheet_index(&s.doc, args["sheet"].as_str())?;
    let warnings = s.warnings.join(", ");
    let result = tabs.save_file(id, path.clone(), sheet, false)?;
    match result["status"].as_str() {
        Some("needsPath") => Err("It has no file yet. Give \"path\".".into()),
        Some("lossy") => Err(format!(
            "Saving over the original would remove: {warnings}. Save to a new \"path\", or ask the user to save it themselves."
        )),
        Some("exported") => read(json!({
            "exported": path,
            "note": "Only that sheet was written. The workbook itself is not saved.",
        })),
        _ => Ok(Outcome {
            value: json!({ "saved": true, "path": result["info"]["path"] }),
            changed: Some((id, "saved the workbook.".into())),
        }),
    }
}

fn open(tabs: &mut Tabs, args: &Value) -> Res<Outcome> {
    let path = Path::new(text(args, "path")?);
    if !path.is_absolute() {
        return Err("\"path\" must be a full path.".into());
    }
    let ext = files::extension(&file_name(path));
    if !SPREADSHEETS.contains(&ext.as_str()) {
        return Err(format!("Layers opens {} files.", SPREADSHEETS.join(", ")));
    }
    let real = fs::canonicalize(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let open = tabs
        .sessions
        .iter()
        .find(|(_, s)| s.path.as_ref() == Some(&real))
        .map(|(id, s)| (*id, s.editing));
    let before = tabs.active;
    let id = match open {
        // Reloading would drop what the user is typing.
        Some((id, true)) => id,
        // Never takes over the blank tab the user may be about to type in.
        None => {
            let mut fresh = Tabs {
                next: tabs.next,
                ..Tabs::default()
            };
            let id = fresh.open_file(None, &real)?;
            tabs.next = fresh.next;
            tabs.order.push(id);
            tabs.sessions.extend(fresh.sessions);
            id
        }
        Some(_) => tabs.open_file(None, &real)?,
    };
    // The user keeps the tab they are on, unless it is the one that was reloaded.
    tabs.active = if tabs.sessions.contains_key(&before) {
        before
    } else {
        id
    };
    let mut value = describe(tabs, id)?;
    if let Some(s) = tabs.sessions.get(&id).filter(|s| !s.losses().is_empty()) {
        value["notKeptOnSave"] = json!(s.losses());
    }
    Ok(Outcome {
        value,
        changed: Some((id, "opened this workbook.".into())),
    })
}

fn call(tabs: &mut Tabs, tool: &str, args: &Value) -> Res<Outcome> {
    match tool {
        "list_workbooks" => {
            let all = tabs
                .order
                .iter()
                .map(|id| describe(tabs, *id))
                .collect::<Res<Vec<_>>>()?;
            return read(json!({ "workbooks": all }));
        }
        "open_workbook" => return open(tabs, args),
        "new_workbook" => {
            let before = tabs.active;
            let id = tabs.push(Session::blank()?);
            if tabs.sessions.contains_key(&before) {
                tabs.active = before;
            }
            return Ok(Outcome {
                value: describe(tabs, id)?,
                changed: Some((id, "made this workbook.".into())),
            });
        }
        _ => {}
    }
    let id = args["workbook"]
        .as_u64()
        .and_then(|id| u32::try_from(id).ok())
        .ok_or("\"workbook\" is missing. Take it from list_workbooks.")?;
    let s = tabs
        .sessions
        .get_mut(&id)
        .ok_or("That workbook is no longer open. Call list_workbooks again.")?;
    match tool {
        "read_cells" => return read(read_cells(&s.doc, args)?),
        "see_cells" => {
            let range = if args["range"].is_null() {
                parse_range(sheet_index(&s.doc, args["sheet"].as_str())?, "A1:XFD1048576")?
            } else {
                target(&s.doc, args, "range")?
            };
            let range = if args["range"].is_null() || range.r1 == MAX_ROW || range.c1 == MAX_COL { s.doc.clamp_to_used(range)? } else { range };
            return read(json!({ "tab": id, "range": range, "all": args["range"].is_null(), "asked": range_name(range), "name": sheet_name(&s.doc, range.sheet) }));
        }
        "find_cells" => return read(find_cells(&s.doc, args)?),
        "aggregate" => {
            let range = s.doc.clamp_to_used(target(&s.doc, args, "range")?)?;
            let query = Query {
                group_by: list(args, "groupBy")?,
                measures: list::<Measure>(args, "calculate")?,
                conditions: list::<Condition>(args, "where")?,
                limit: 500,
                period: None,
                visible_only: false,
            };
            let mut value = query::aggregate(
                &s.doc,
                &[Source {
                    range,
                    name: String::new(),
                }],
                &query,
            )?;
            value["range"] = json!(range_name(range));
            return read(value);
        }
        "save_workbook" => return save(tabs, id, args),
        _ => {}
    }

    // Moving cells under a half-typed entry would send it to the wrong place.
    if s.editing && !matches!(tool, "write_cells" | "format_cells") {
        return Err("The user is typing in a cell. Try again in a moment.".into());
    }
    let before = s.doc.revision;
    let (value, note) = if tool == "undo" {
        if s.agent.1 == 0 || s.agent.0 != before {
            return Err(
                "There is no change of yours left to undo, or the user changed something after it."
                    .into(),
            );
        }
        s.doc.undo()?;
        s.agent = (s.doc.revision, s.agent.1 - 1);
        (json!({ "undone": true }), "undid its change.".to_string())
    } else {
        let done = change(s, tool, args)?;
        if s.doc.revision != before {
            let mine = if s.agent.0 == before { s.agent.1 } else { 0 };
            s.agent = (s.doc.revision, mine + 1);
        }
        (done.0, format!("{}. ⌘Z to undo.", done.1))
    };
    Ok(Outcome {
        value,
        changed: Some((id, note)),
    })
}

#[cfg(test)]
#[path = "agent_tests.rs"]
mod tests;
