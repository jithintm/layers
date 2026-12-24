use super::*;
use crate::mcp;

fn ask(tabs: &mut Tabs, tool: &str, args: Value) -> Res<Value> {
    call(tabs, tool, &args).map(|o| o.value)
}

/// A user's blank tab on screen, and a table in another one.
fn table() -> (Tabs, u32) {
    let mut tabs = Tabs::default();
    tabs.push(Session::blank().unwrap());
    let id = ask(&mut tabs, "new_workbook", json!({})).unwrap()["workbook"]
        .as_u64()
        .unwrap() as u32;
    let rows = json!([
        ["Item", "City", "Cost", "Date"],
        ["Rent", "Pune", 100, "2026-01-05"],
        ["Food", "Kochi", 20.5, "2026-02-01"],
        ["Net", "Pune", 30, "2026-03-01"],
        ["Tea", "Kochi", "n/a", "2026-03-09"]
    ]);
    ask(
        &mut tabs,
        "write_cells",
        json!({ "workbook": id, "start": "A1", "rows": rows }),
    )
    .unwrap();
    (tabs, id)
}

fn hide_pune(tabs: &mut Tabs, id: u32) {
    let doc = &mut tabs.sessions.get_mut(&id).unwrap().doc;
    let range = parse_range(0, "A1:D5").unwrap();
    doc.apply(Edit::Filter { range }).unwrap();
    doc.apply(Edit::FilterColumn {
        sheet: 0,
        col: 2,
        excluded: vec!["Pune".into()],
    })
    .unwrap();
}

#[test]
fn reads_ranges() {
    let r = |s: &str| parse_range(0, s).map(range_name);
    assert_eq!(r("b4:$D$9").unwrap(), "B4:D9");
    assert_eq!(r("D9:B4").unwrap(), "B4:D9");
    assert_eq!(r("AA10").unwrap(), "AA10");
    assert_eq!(r("B:C").unwrap(), "B1:C1048576");
    assert_eq!(r("4:9").unwrap(), "A4:XFD9");
    for bad in ["", "4B", "A0", "A1:B", "ZZZZ1", "A1:B2:C3", "é1"] {
        assert!(r(bad).is_err(), "{bad}");
    }
}

#[test]
fn a_write_is_one_undo_step_and_reports_what_happened() {
    let (mut tabs, id) = table();
    let out = ask(
        &mut tabs,
        "write_cells",
        json!({ "workbook": id, "cells": { "F1": "00123", "F2": "'00123", "F3": "=SUM(C2:C4)", "F4": "=1/0" } }),
    )
    .unwrap();
    assert_eq!(out["nowShows"]["F1"], "123");
    assert_eq!(out["nowShows"]["F2"], "00123");
    assert_eq!(out["nowShows"]["F3"], "150.5");
    assert_eq!(out["errors"], json!(["F4: #DIV/0!"]));
    assert_eq!(out["reinterpreted"].as_array().unwrap().len(), 1);
    ask(&mut tabs, "undo", json!({ "workbook": id })).unwrap();
    let doc = &tabs.sessions[&id].doc;
    assert_eq!(doc.content(0, 3, 6).unwrap(), "");
    assert_eq!(doc.content(0, 1, 1).unwrap(), "Item");
}

#[test]
fn undo_never_touches_the_users_changes() {
    let (mut tabs, id) = table();
    tabs.sessions
        .get_mut(&id)
        .unwrap()
        .doc
        .set_input(0, 9, 1, "mine")
        .unwrap();
    assert!(ask(&mut tabs, "undo", json!({ "workbook": id })).is_err());
    let write = json!({ "workbook": id, "cells": { "A10": 1 } });
    ask(&mut tabs, "write_cells", write).unwrap();
    ask(&mut tabs, "undo", json!({ "workbook": id })).unwrap();
    assert!(ask(&mut tabs, "undo", json!({ "workbook": id })).is_err());
    assert_eq!(tabs.sessions[&id].doc.content(0, 9, 1).unwrap(), "mine");
}

#[test]
fn aggregates_every_row_even_when_filtered() {
    let (mut tabs, id) = table();
    hide_pune(&mut tabs, id);
    let out = ask(
        &mut tabs,
        "aggregate",
        json!({ "workbook": id, "range": "A1:D5", "groupBy": ["city"],
            "calculate": [{ "op": "sum", "column": "Cost" }, { "op": "count" }, { "op": "max", "column": "D" }] }),
    )
    .unwrap();
    assert_eq!(out["rowsMatched"], 4);
    assert_eq!(out["result"][0]["city"], "Kochi");
    assert_eq!(out["result"][0]["sum(Cost)"], 20.5);
    assert_eq!(out["result"][1]["sum(Cost)"], 130);
    assert_eq!(out["result"][1]["count"], 2);
    assert_eq!(out["nonNumericCellsSkipped"]["sum(Cost)"], 1);
}

#[test]
fn aggregate_conditions() {
    let (mut tabs, id) = table();
    let mut count = |k: Value| {
        ask(
            &mut tabs,
            "aggregate",
            json!({ "workbook": id, "range": "A:D", "calculate": [{ "op": "count" }], "where": [k] }),
        )
        .map(|v| v["rowsMatched"].as_u64().unwrap())
    };
    let where_ = |c: &str, op: &str, v: Value| json!({ "column": c, "op": op, "value": v });
    assert_eq!(count(where_("Cost", ">", json!(25))), Ok(2));
    assert_eq!(count(where_("Date", ">=", json!("2026-03-01"))), Ok(2));
    assert_eq!(count(where_("City", "=", json!("pune"))), Ok(2));
    assert_eq!(count(where_("City", "!=", json!("Pune"))), Ok(2));
    assert_eq!(count(where_("Item", "contains", json!("e"))), Ok(3));
    assert!(count(where_("Price", "=", json!(1)))
        .unwrap_err()
        .contains("Item, City, Cost, Date"));
}

#[test]
fn long_reads_say_where_to_continue() {
    let (mut tabs, id) = table();
    let rows: Vec<Value> = (0..3000).map(|i| json!([i, i, i])).collect();
    ask(
        &mut tabs,
        "write_cells",
        json!({ "workbook": id, "start": "A1", "rows": rows }),
    )
    .unwrap();
    let mut next = "A1:C3000".to_string();
    let mut seen = 0;
    loop {
        let out = ask(
            &mut tabs,
            "read_cells",
            json!({ "workbook": id, "range": next, "show": "values" }),
        )
        .unwrap();
        for row in out["rows"].as_array().unwrap() {
            assert_eq!(row["cells"][0], seen);
            seen += 1;
        }
        let Some(more) = out["truncated"].as_str() else {
            break;
        };
        next = more
            .rsplit(' ')
            .next()
            .unwrap()
            .trim_end_matches('.')
            .to_string();
    }
    assert_eq!(seen, 3000);
}

#[test]
fn reads_mark_filtered_rows_and_clearing_them_is_refused() {
    let (mut tabs, id) = table();
    hide_pune(&mut tabs, id);
    let out = ask(&mut tabs, "read_cells", json!({ "workbook": id })).unwrap();
    assert_eq!(out["rows"].as_array().unwrap().len(), 5);
    assert_eq!(out["rowsHiddenByFilter"], json!([2, 4]));
    for (tool, args) in [
        ("clear_cells", json!({ "workbook": id, "range": "A1:D5" })),
        (
            "insert_or_delete",
            json!({ "workbook": id, "action": "delete_rows", "at": "2:3" }),
        ),
    ] {
        assert!(ask(&mut tabs, tool, args).unwrap_err().contains("filter"));
    }
}

#[test]
fn nothing_moves_while_the_user_types() {
    let (mut tabs, id) = table();
    tabs.sessions.get_mut(&id).unwrap().editing = true;
    let sort = json!({ "workbook": id, "range": "A1:D5", "column": "C" });
    assert!(ask(&mut tabs, "sort_range", sort.clone()).is_err());
    let write = json!({ "workbook": id, "cells": { "H1": 1 } });
    assert!(ask(&mut tabs, "write_cells", write).is_ok());
    tabs.sessions.get_mut(&id).unwrap().editing = false;
    assert!(ask(&mut tabs, "sort_range", sort).is_ok());
}

#[test]
fn edits_sheets_rows_and_looks() {
    let (mut tabs, id) = table();
    ask(
        &mut tabs,
        "add_sheet",
        json!({ "workbook": id, "name": "Sum up" }),
    )
    .unwrap();
    let write = json!({ "workbook": id, "start": "'Sum up'!B2", "rows": [["=Sheet1!C2*2"]] });
    let out = ask(&mut tabs, "write_cells", write).unwrap();
    assert_eq!(out["nowShows"]["B2"], "200");
    ask(
        &mut tabs,
        "insert_or_delete",
        json!({ "workbook": id, "action": "insert_rows", "at": "1:2" }),
    )
    .unwrap();
    let doc = &tabs.sessions[&id].doc;
    assert_eq!(doc.content(0, 3, 1).unwrap(), "Item");
    assert_eq!(doc.content(1, 2, 2).unwrap(), "=Sheet1!C4*2");
    ask(
        &mut tabs,
        "format_cells",
        json!({ "workbook": id, "range": "A3:D3", "bold": true, "fillColor": "#1F7A5A", "align": "center" }),
    )
    .unwrap();
    let look = |tabs: &Tabs| {
        let doc = &tabs.sessions[&id].doc;
        doc.cells(parse_range(0, "A3").unwrap()).unwrap()[0]
            .s
            .clone()
    };
    assert_eq!(look(&tabs)["font"]["b"], true);
    assert_eq!(look(&tabs)["fill"]["color"], "#1F7A5A");
    ask(&mut tabs, "undo", json!({ "workbook": id })).unwrap();
    assert_ne!(look(&tabs)["font"]["b"], true);
    assert!(ask(
        &mut tabs,
        "add_sheet",
        json!({ "workbook": id, "name": "Sum up" })
    )
    .is_err());
    assert_eq!(tabs.sessions[&id].doc.sheets().len(), 2);
}

#[test]
fn opens_and_saves_without_disturbing_the_user() {
    let dir = std::env::temp_dir().join(format!("layers-agent-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let dir = fs::canonicalize(dir).unwrap();
    let file = dir.join("a.xlsx");

    let (mut tabs, id) = table();
    let user = tabs.active;
    assert!(ask(&mut tabs, "save_workbook", json!({ "workbook": id })).is_err());
    let save = json!({ "workbook": id, "path": file });
    ask(&mut tabs, "save_workbook", save.clone()).unwrap();
    assert!(ask(&mut tabs, "save_workbook", save)
        .unwrap_err()
        .contains("exists"));
    tabs.close(id);

    let opened = ask(&mut tabs, "open_workbook", json!({ "path": file })).unwrap();
    let id = opened["workbook"].as_u64().unwrap() as u32;
    assert_eq!(tabs.active, user);
    assert!(tabs.sessions[&user].untouched());
    assert_eq!(opened["sheets"][0]["used"], "A1:D5");

    let again = ask(&mut tabs, "open_workbook", json!({ "path": file })).unwrap();
    assert_eq!(again["workbook"], id);
    assert_eq!(tabs.order.len(), 2);

    let s = tabs.sessions.get_mut(&id).unwrap();
    s.save_in_place = false;
    s.original = None;
    s.warnings = vec!["charts".into()];
    let before = fs::read(&file).unwrap();
    assert!(ask(&mut tabs, "save_workbook", json!({ "workbook": id }))
        .unwrap_err()
        .contains("charts"));
    assert_eq!(fs::read(&file).unwrap(), before);

    let secret = dir.join("notes.txt");
    fs::write(&secret, "x").unwrap();
    assert!(ask(&mut tabs, "open_workbook", json!({ "path": secret })).is_err());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn every_advertised_tool_exists() {
    let (mut tabs, id) = table();
    for tool in mcp::tools().as_array().unwrap() {
        let name = tool["name"].as_str().unwrap();
        if let Err(message) = ask(&mut tabs, name, json!({ "workbook": id })) {
            assert!(!message.contains("Unknown tool"), "{name}");
        }
    }
}

#[test]
fn speaks_both_protocol_versions() {
    let run = |name: &str, _: &Value| match name {
        "undo" => Err("no".to_string()),
        _ => Ok(json!({ "fine": true })),
    };
    let send = |m: Value| mcp::respond(&m, &run);
    let old = send(json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18" } })).unwrap();
    assert_eq!(old["result"]["protocolVersion"], "2025-06-18");
    assert!(send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).is_none());

    let meta = |v: &str| json!({ "io.modelcontextprotocol/protocolVersion": v });
    let new = send(json!({ "jsonrpc": "2.0", "id": "d", "method": "server/discover", "params": { "_meta": meta("2026-07-28") } })).unwrap();
    assert_eq!(new["result"]["resultType"], "complete");
    assert_eq!(new["result"]["supportedVersions"][0], "2026-07-28");
    let bad = send(json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": { "_meta": meta("1900-01-01") } })).unwrap();
    assert_eq!(bad["error"]["code"], -32022);

    let call = |name: &str| {
        send(json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": name } })).unwrap()
    };
    assert_eq!(call("list_workbooks")["result"]["isError"], false);
    assert_eq!(call("undo")["result"]["isError"], true);
    assert_eq!(call("nope")["error"]["code"], -32602);
}

#[test]
fn a_picture_is_asked_for_and_sent_as_one() {
    let (mut tabs, id) = table();
    let all = ask(&mut tabs, "see_cells", json!({ "workbook": id })).unwrap();
    assert_eq!((all["asked"].as_str(), all["tab"].as_u64()), (Some("A1:D5"), Some(id as u64)));
    let part = ask(&mut tabs, "see_cells", json!({ "workbook": id, "range": "B2:F9" })).unwrap();
    assert_eq!((part["asked"].as_str(), part["name"].as_str()), (Some("B2:F9"), Some("Sheet1")));
    assert!(ask(&mut tabs, "see_cells", json!({ "workbook": id, "sheet": "Nope" })).is_err());

    let (send, receive) = sync_channel(1);
    lock(&WANTED).1.get_or_insert_default().insert(9_999, send);
    picture_done(9_999, Some("data:image/png;base64,QUJD".into()), Some(parse_range(0, "A1:B2").unwrap()), None, None);
    let mut painted = receive.recv().unwrap().unwrap();
    assert_eq!(painted, json!({ "png": "QUJD", "range": "A1:B2", "whole": null }));
    picture_done(9_999, None, None, None, Some("late".into()));

    painted["sheet"] = json!("Sheet1");
    painted["cut"] = json!("A1:B900");
    let run = |_: &str, _: &Value| Ok(painted.clone());
    let reply = mcp::respond(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "see_cells" } }), &run).unwrap();
    assert_eq!(reply["result"]["content"][0], json!({ "type": "image", "data": "QUJD", "mimeType": "image/png" }));
    assert!(reply["result"]["content"][1]["text"].as_str().unwrap().starts_with("Sheet1!A1:B2 of A1:B900"));
}
