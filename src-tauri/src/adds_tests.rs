use serde_json::{json, Value};

use super::web;
use crate::doc::{Doc, Edit, Range};
use crate::extras::read;
use crate::files::{open_bytes, to_bytes};

const LISTS: &[u8] = include_bytes!("fixtures/lists.xlsx");

fn doc(rows: &[&[&str]]) -> Doc {
    let mut d = Doc::blank().unwrap();
    for (r, row) in rows.iter().enumerate() {
        for (c, v) in row.iter().enumerate() {
            d.set_input(0, r as i32 + 1, c as i32 + 1, v).unwrap();
        }
    }
    d
}
fn at(r0: i32, c0: i32, r1: i32, c1: i32) -> Range {
    Range { sheet: 0, r0, c0, r1, c1 }
}
fn edit(d: &mut Doc, v: Value) {
    d.apply(serde_json::from_value::<Edit>(v).unwrap()).unwrap();
}
fn fails(d: &mut Doc, v: Value) -> String {
    d.apply(serde_json::from_value::<Edit>(v).unwrap()).unwrap_err()
}
fn text(d: &Doc, sheet: u32, r: i32, c: i32) -> String {
    d.model.get_formatted_cell_value(sheet, r, c).unwrap()
}
/// Saves both ways and opens the result.
fn again(d: &Doc, original: Option<&[u8]>) -> Doc {
    let bytes = match original {
        Some(o) => crate::preserve::save(o, "a.xlsx", d).unwrap(),
        None => to_bytes(d, "a.xlsx", 0).unwrap(),
    };
    if let Ok(dir) = std::env::var("LAYERS_KEEP") {
        let name = std::thread::current().name().unwrap_or("x").replace("::", "-");
        std::fs::write(format!("{dir}/{name}{}.xlsx", if original.is_some() { "-kept" } else { "" }), &bytes).unwrap();
    }
    open_bytes("a.xlsx", &bytes).unwrap().doc
}
fn plain(d: &Doc) -> Vec<u8> {
    to_bytes(d, "a.xlsx", 0).unwrap()
}
const SALES: &[&[&str]] = &[
    &["City", "Item", "Date", "Sales"],
    &["Pune", "Tea", "2026-01-05", "10"],
    &["Kochi", "Tea", "2026-01-20", "20"],
    &["Pune", "Rice", "2026-02-03", "30"],
    &["Kochi", "Rice", "2026-02-09", "5"],
    &["Pune", "Tea", "2026-02-11", "2"],
];

#[test]
fn comments_are_written_moved_undone_and_saved() {
    for opened in [false, true] {
        let mut d = doc(&[&["a"], &["b"], &["c"]]);
        let original = plain(&d);
        if opened {
            d = open_bytes("a.xlsx", &original).unwrap().doc;
        }
        edit(&mut d, json!({ "type": "note", "sheet": 0, "r": 2, "c": 1, "text": "Check <this> & that\nsoon" }));
        edit(&mut d, json!({ "type": "note", "sheet": 0, "r": 3, "c": 1, "text": "gone" }));
        edit(&mut d, json!({ "type": "structure", "sheet": 0, "op": "insertRows", "at": 1, "count": 2 }));
        edit(&mut d, json!({ "type": "note", "sheet": 0, "r": 5, "c": 1, "text": "" }));
        let back = again(&d, opened.then_some(original.as_slice()));
        let notes = &back.extra()[0].notes;
        assert_eq!((notes.len(), notes[0].at.as_str(), notes[0].text.as_str()), (1, "A4", "Check <this> & that\nsoon"));
        assert_eq!(back.extra_view(0).unwrap()["comments"][0]["text"], "Check <this> & that\nsoon");
        d.undo().unwrap();
        assert_eq!(d.extra()[0].notes.len(), 2);
        d.undo().unwrap();
        assert_eq!(d.extra()[0].notes[0].at, "A2");
        d.redo().unwrap();
        assert_eq!(d.extra()[0].notes[0].at, "A4");
    }
}

#[test]
fn comments_from_excel_stay_when_others_change() {
    let mut d = open_bytes("lists.xlsx", LISTS).unwrap().doc;
    let had = d.extra()[0].notes.clone();
    edit(&mut d, json!({ "type": "note", "sheet": 0, "r": 9, "c": 3, "text": "New" }));
    let back = again(&d, Some(LISTS));
    assert_eq!(back.extra()[0].notes.len(), had.len() + 1);
    for note in had {
        assert!(back.extra()[0].notes.contains(&note), "{note:?}");
    }
    let talk = d.extra()[0].notes.iter().find(|n| n.talk).unwrap().at.clone();
    let (r, c) = crate::extras::cell(&talk).unwrap();
    assert!(fails(&mut d, json!({ "type": "note", "sheet": 0, "r": r, "c": c, "text": "x" })).contains("only be read"));
    assert_eq!(back.extra()[0].checks, d.extra()[0].checks);
}

#[test]
fn comments_follow_their_rows_when_sorted() {
    let mut d = doc(&[&["c"], &["a"], &["b"]]);
    edit(&mut d, json!({ "type": "note", "sheet": 0, "r": 1, "c": 1, "text": "on c" }));
    edit(&mut d, json!({ "type": "sort", "range": at(1, 1, 3, 1), "keys": [{ "column": 1, "ascending": true }], "header": false }));
    assert_eq!(d.extra()[0].notes[0].at, "A3");
    d.undo().unwrap();
    assert_eq!((d.extra()[0].notes[0].at.as_str(), text(&d, 0, 1, 1).as_str()), ("A1", "c"));
}

#[test]
fn a_list_refuses_what_is_not_on_it() {
    let mut d = doc(&[&["City"], &["Pune"]]);
    let rule = |strict: bool| json!({ "type": "check", "range": at(2, 1, 9, 1), "check": { "kind": "list", "a": "Pune\nKochi, Goa", "strict": strict } });
    edit(&mut d, rule(true));
    assert_eq!(d.choices(0, 5, 1).unwrap().len(), 3);
    let steps = d.revision;
    let no = d.try_input(0, 3, 1, "Delhi").unwrap().unwrap();
    assert!(no.hard && no.message.contains("Pune, Kochi, Goa"), "{no:?}");
    assert_eq!((text(&d, 0, 3, 1), d.revision), (String::new(), steps));
    assert!(d.try_input(0, 3, 1, "Goa").unwrap().is_none());
    assert!(d.try_input(0, 3, 1, "").unwrap().is_none());
    assert!(d.try_input(0, 30, 1, "Delhi").unwrap().is_none());
    edit(&mut d, rule(false));
    assert!(!d.try_input(0, 3, 1, "Delhi").unwrap().unwrap().hard);
    assert_eq!(d.extra()[0].checks.len(), 1);
    let back = again(&d, None);
    assert_eq!(back.extra()[0].checks, d.extra()[0].checks);
    // Taken off the middle.
    edit(&mut d, json!({ "type": "check", "range": at(4, 1, 5, 1), "check": null }));
    assert_eq!(d.extra()[0].checks[0].on, "A2:A3 A6:A9");
    assert!(d.choices(0, 4, 1).is_err());
    assert!(fails(&mut d, json!({ "type": "check", "range": at(4, 1, 5, 1), "check": { "kind": "list", "a": "x".repeat(300), "strict": true } })).contains("255"));
}

#[test]
fn rules_for_numbers_and_dates() {
    let mut d = doc(&[&["1"]]);
    let add = |d: &mut Doc, c: i32, check: Value| edit(d, json!({ "type": "check", "range": at(1, c, 9, c), "check": check }));
    add(&mut d, 2, json!({ "kind": "whole", "operator": "between", "a": "1", "b": "10", "strict": true }));
    add(&mut d, 3, json!({ "kind": "date", "operator": "greaterThan", "a": "1 Jan 2026", "strict": true, "message": "Too early" }));
    add(&mut d, 4, json!({ "kind": "textLength", "operator": "lessThanOrEqual", "a": "3", "strict": true }));
    add(&mut d, 5, json!({ "kind": "decimal", "operator": "greaterThan", "a": "=$A$1", "strict": true }));
    let mut ok = |c: i32, v: &str| d.try_input(0, 2, c, v).unwrap().is_none();
    assert!(ok(2, "5") && !ok(2, "5.5") && !ok(2, "11") && !ok(2, "abc") && ok(2, "=2+3") && !ok(2, "=20+3"));
    assert!(ok(3, "2026-02-01") && !ok(3, "2025-02-01"));
    assert!(ok(4, "abc") && !ok(4, "abcd"));
    assert!(ok(5, "1.5") && !ok(5, "0.5"));
    assert_eq!(d.check_at(0, 2, 3)["a"], "2026-01-01");
    assert_eq!(d.try_input(0, 2, 3, "2020-01-01").unwrap().unwrap().message, "Too early");
    let original = plain(&doc(&[&["1"]]));
    let mut o = open_bytes("a.xlsx", &original).unwrap().doc;
    o.set_extra(d.extra().to_vec());
    assert_eq!(again(&o, Some(&original)).extra()[0].checks, d.extra()[0].checks);
}

#[test]
fn a_list_from_cells_on_another_sheet() {
    let mut d = doc(&[&["x"]]);
    edit(&mut d, json!({ "type": "sheet", "op": "add", "sheet": 0, "name": "" }));
    for (r, v) in ["Tea", "Rice"].iter().enumerate() {
        d.set_input(1, r as i32 + 1, 1, v).unwrap();
    }
    edit(&mut d, json!({ "type": "check", "range": at(1, 1, 5, 1), "check": { "kind": "list", "a": "=Sheet2!A1:A2", "strict": true } }));
    edit(&mut d, json!({ "type": "sheet", "op": "rename", "sheet": 1, "name": "My choices" }));
    edit(&mut d, json!({ "type": "structure", "sheet": 1, "op": "insertRows", "at": 1, "count": 1 }));
    assert_eq!(d.extra()[0].checks[0].a, "'My choices'!$A$2:$A$3");
    let back = again(&d, None);
    assert_eq!(back.choices(0, 4, 1).unwrap()[1].0, "Rice");
}

#[test]
fn trend_lines_are_drawn_from_cells_and_saved() {
    for opened in [false, true] {
        let mut d = doc(&[&["1", "2", "3"], &["4", "x", "6"]]);
        let original = plain(&d);
        if opened {
            d = open_bytes("a.xlsx", &original).unwrap().doc;
        }
        edit(&mut d, json!({ "type": "sparks", "range": at(1, 4, 2, 4), "source": at(1, 1, 2, 3), "kind": "column", "color": "#257de0" }));
        edit(&mut d, json!({ "type": "structure", "sheet": 0, "op": "insertRows", "at": 1, "count": 1 }));
        let v = d.extra_view(0).unwrap()["sparks"].clone();
        assert_eq!((v[1]["r"].as_i64(), &v[1]["values"], v[1]["color"].as_str(), v[1]["kind"].as_str()), (Some(3), &json!([4.0, null, 6.0]), Some("#257DE0"), Some("column")));
        let back = again(&d, opened.then_some(original.as_slice()));
        assert_eq!(back.extra()[0].sparks, d.extra()[0].sparks);
        edit(&mut d, json!({ "type": "clearSparks", "range": at(2, 4, 2, 4) }));
        assert_eq!(d.extra()[0].sparks.len(), 1);
        assert!(fails(&mut d, json!({ "type": "sparks", "range": at(1, 4, 3, 4), "source": at(1, 1, 2, 3), "kind": "line", "color": "#257de0" })).contains("3 cells need 3"));
    }
}

#[test]
fn rows_group_fold_and_come_back() {
    for opened in [false, true] {
        let mut d = doc(&[&["h"], &["1"], &["2"], &["=SUM(A2:A3)"]]);
        let original = plain(&d);
        if opened {
            d = open_bytes("a.xlsx", &original).unwrap().doc;
        }
        edit(&mut d, json!({ "type": "group", "sheet": 0, "from": 2, "to": 3, "out": false }));
        edit(&mut d, json!({ "type": "fold", "sheet": 0, "rows": [[2, 3]], "hide": true }));
        edit(&mut d, json!({ "type": "group", "sheet": 0, "from": 6, "to": 7, "out": false }));
        let back = again(&d, opened.then_some(original.as_slice()));
        assert_eq!(back.extra()[0].levels, d.extra()[0].levels);
        assert_eq!(back.layout(0).unwrap()["heights"]["2"], 0.0);
        assert_eq!(text(&back, 0, 4, 1), "3");
        edit(&mut d, json!({ "type": "group", "sheet": 0, "from": 2, "to": 3, "out": true }));
        assert_ne!(d.layout(0).unwrap()["heights"]["2"], 0.0);
        d.undo().unwrap();
        assert_eq!((d.extra()[0].levels[&2], d.layout(0).unwrap()["heights"]["2"].as_f64()), (1, Some(0.0)));
    }
}

#[test]
fn subtotals_go_under_each_group_in_one_step() {
    let mut d = doc(SALES);
    d.set_input(0, 9, 1, "below").unwrap();
    let steps = d.revision;
    edit(&mut d, json!({ "type": "subtotals", "range": at(1, 1, 6, 4), "by": 1, "op": "sum", "columns": [4] }));
    let rows: Vec<String> = (1..=9).map(|r| format!("{} {}", text(&d, 0, r, 1), text(&d, 0, r, 4))).collect();
    assert_eq!(rows, ["City Sales", "Kochi 20", "Kochi 5", "Kochi total 25", "Pune 10", "Pune 30", "Pune 2", "Pune total 42", "Grand total 67"]);
    assert_eq!(text(&d, 0, 12, 1), "below");
    assert_eq!(d.content(0, 8, 4).unwrap(), "=SUBTOTAL(9,D5:D7)");
    let levels: Vec<u8> = (1..=9).map(|r| d.extra()[0].levels.get(&r).copied().unwrap_or(0)).collect();
    assert_eq!(levels, [0, 2, 2, 1, 2, 2, 2, 1, 0]);
    assert_eq!(again(&d, None).extra()[0].levels, d.extra()[0].levels);
    d.undo().unwrap();
    assert_eq!((text(&d, 0, 2, 1), text(&d, 0, 9, 1), d.extra()[0].levels.len()), ("Pune".into(), "below".into(), 0));
    assert!(d.revision > steps);
    d.redo().unwrap();
    assert_eq!(text(&d, 0, 9, 4), "67");
}

#[test]
fn names_are_made_changed_removed_and_saved() {
    let mut d = doc(SALES);
    let original = plain(&d);
    d = open_bytes("a.xlsx", &original).unwrap().doc;
    edit(&mut d, json!({ "type": "name", "old": null, "name": "Sales", "refers": "D2:D6" }));
    d.set_input(0, 1, 6, "=SUM(Sales)").unwrap();
    assert_eq!(text(&d, 0, 1, 6), "67");
    let back = again(&d, Some(&original));
    assert_eq!(text(&back, 0, 1, 6), "67");
    edit(&mut d, json!({ "type": "name", "old": ["Sales", null], "name": "Money", "refers": "Sheet1!$D$2:$D$3" }));
    assert_eq!((text(&d, 0, 1, 6), d.content(0, 1, 6).unwrap()), ("30".into(), "=SUM(Money)".into()));
    let saved = crate::preserve::save(&original, "a.xlsx", &d).unwrap();
    let mut second = open_bytes("a.xlsx", &saved).unwrap().doc;
    edit(&mut second, json!({ "type": "name", "old": ["Money", null], "name": "Money", "refers": "" }));
    assert_eq!(again(&second, Some(&saved)).names().len(), 0);
    edit(&mut d, json!({ "type": "name", "old": null, "name": "Qty", "refers": "D2:D3" }));
    assert_eq!(d.place(0, "qty").unwrap().r1, 3);
    d.set_input(0, 1, 7, "=SUM(Qty)").unwrap();
    assert_eq!(text(&d, 0, 1, 7), "30");
    // As the window sends it. Excel would shift a name without its $ signs.
    edit(&mut d, json!({ "type": "name", "old": null, "name": "Far", "refers": "Sheet1!D2:D6" }));
    assert_eq!(d.names().iter().find(|n| n["name"] == "Far").unwrap()["refers"], "Sheet1!$D$2:$D$6");
    let bytes = crate::preserve::save(&original, "a.xlsx", &d).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut book = String::new();
    std::io::Read::read_to_string(&mut zip.by_name("xl/workbook.xml").unwrap(), &mut book).unwrap();
    assert!(book.contains("Sheet1!$D$2:$D$6</definedName>"), "{book}");
    for bad in ["A1", "R", "two words", "1st", ""] {
        assert!(fails(&mut d, json!({ "type": "name", "old": null, "name": bad, "refers": "A1" })).contains("can't be a name"), "{bad}");
    }
    assert!(fails(&mut d, json!({ "type": "name", "old": null, "name": "money", "refers": "A1" })).contains("already"));
}

#[test]
fn links_are_saved_into_an_opened_file() {
    let original = plain(&doc(&[&["hi"]]));
    let mut d = open_bytes("a.xlsx", &original).unwrap().doc;
    d.set_input(0, 2, 1, "https://example.com/a?b=1&c=2").unwrap();
    edit(&mut d, json!({ "type": "link", "sheet": 0, "r": 3, "c": 1, "to": "example.org", "text": "Site" }));
    edit(&mut d, json!({ "type": "link", "sheet": 0, "r": 4, "c": 1, "to": "#A1", "text": "Top" }));
    let back = again(&d, Some(&original));
    let links: Vec<(i32, String)> = { let mut l = back.links(0).unwrap(); l.sort_by_key(|k| k.r); l.into_iter().map(|k| (k.r, k.to)).collect() };
    assert_eq!(links, [(2, "https://example.com/a?b=1&c=2".into()), (3, "https://example.org".into()), (4, "Sheet1!A1".into())]);
    let saved = crate::preserve::save(&original, "a.xlsx", &d).unwrap();
    let mut second = open_bytes("a.xlsx", &saved).unwrap().doc;
    edit(&mut second, json!({ "type": "unlink", "range": at(1, 1, 3, 1) }));
    assert_eq!(again(&second, Some(&saved)).links(0).unwrap().len(), 1);
    assert_eq!(text(&second, 0, 3, 1), "Site");
    assert!(web("mail@example.com").unwrap().starts_with("mailto:"));
    for bad in ["javascript:alert(1)", "file:///etc/passwd", "hello", "", "a b.com", "smb://x.y"] {
        assert!(web(bad).is_err(), "{bad}");
    }
}

#[test]
fn a_look_is_painted_and_nothing_else() {
    let mut d = doc(&[&["1", "2"], &["'007", "x"]]);
    d.set_style(at(1, 1, 1, 1), "font.b", "true").unwrap();
    edit(&mut d, json!({ "type": "paint", "from": at(1, 1, 1, 2), "to": at(2, 1, 2, 1) }));
    let bold = |d: &Doc, r, c| d.model.get_cell_style(0, r, c).unwrap().font.b;
    assert!(bold(&d, 2, 1) && !bold(&d, 2, 2));
    assert_eq!((d.content(0, 2, 1).unwrap().as_str(), d.kind(0, 2, 1).unwrap()), ("'007", "text"));
    d.undo().unwrap();
    assert!(!bold(&d, 2, 1));
}

#[test]
fn what_is_typed_is_completed_from_the_column() {
    let d = doc(&[&["Kochi", "1"], &["Kollam", "12"], &["Pune", "=\"Ko\""], &[""], &["kochi"]]);
    assert_eq!(d.completions(0, 4, 1, "ko").unwrap(), ["kochi", "Kollam"]);
    assert!(d.completions(0, 4, 2, "1").unwrap().is_empty());
    assert!(d.completions(0, 4, 1, "Pune").unwrap().is_empty());
}

#[test]
fn a_summary_table_groups_totals_and_refreshes() {
    let mut d = doc(SALES);
    let pivot = |rows: Value, cols: Value, values: Value| json!({ "type": "pivot", "sheet": null, "source": at(1, 1, 6, 4), "pivot": { "rows": rows, "cols": cols, "values": values } });
    let show = |d: &Doc, s: u32| -> Vec<String> {
        let (rows, cols) = d.used(s).unwrap();
        (1..=rows).map(|r| (1..=cols).map(|c| text(d, s, r, c)).collect::<Vec<_>>().join("|")).collect()
    };
    let steps = |d: &Doc| d.mark();
    let before = steps(&d);
    edit(&mut d, pivot(json!([{ "name": "City" }]), json!([{ "name": "Date", "period": "month" }]), json!([{ "op": "sum", "name": "Sales" }])));
    assert_eq!(show(&d, 1), ["City|Jan 2026|Feb 2026|Total", "Kochi|20|5|25", "Pune|10|32|42", "Grand total|30|37|67"]);
    assert_eq!(steps(&d), before + 1);
    assert!(!d.pivot_stale(1).unwrap());
    d.set_input(0, 2, 4, "11").unwrap();
    assert!(d.pivot_stale(1).unwrap());
    // Averages of averages would say 14.3.
    edit(&mut d, json!({ "type": "pivot", "sheet": 1, "source": null, "pivot": { "source": "Sheet1!$A$1:$D$6", "rows": [{ "name": "City" }, { "name": "Item" }], "values": [{ "op": "average", "name": "Sales" }, { "op": "count", "name": "" }, { "op": "distinct", "name": "Item" }] } }));
    assert_eq!(show(&d, 1), [
        "City|Item|Average Sales|Rows|Different Item", "Kochi|Rice|5.00|1|1", "|Tea|20.00|1|1", "Kochi total||12.50|2|2",
        "Pune|Rice|30.00|1|1", "|Tea|6.50|2|1", "Pune total||14.33|3|2", "Grand total||13.60|5|2",
    ]);
    edit(&mut d, json!({ "type": "structure", "sheet": 0, "op": "insertRows", "at": 1, "count": 1 }));
    edit(&mut d, json!({ "type": "sheet", "op": "rename", "sheet": 0, "name": "My data" }));
    assert!(!d.pivot_stale(1).unwrap());
    let back = again(&d, None);
    assert_eq!(back.extra()[1].pivot, d.extra()[1].pivot);
    assert_eq!(back.extra()[1].pivot.as_ref().unwrap().source, "'My data'!$A$2:$D$7");
    for _ in 0..4 {
        d.undo().unwrap();
    }
    assert_eq!(show(&d, 1)[1].trim_end_matches('|'), "Kochi|20|5|25");
    d.undo().unwrap();
    assert_eq!(d.sheets().len(), 1);
    edit(&mut d, json!({ "type": "pivot", "sheet": null, "source": at(1, 1, 6, 4), "pivot": { "values": [{ "op": "sum", "name": "Sales" }], "filters": [{ "name": "City", "values": ["Pune"] }] } }));
    assert_eq!(show(&d, 1), ["|Total Sales", "All rows|42"]);
}

#[test]
fn a_summary_saved_into_an_opened_file() {
    let original = plain(&doc(SALES));
    let mut d = open_bytes("a.xlsx", &original).unwrap().doc;
    edit(&mut d, json!({ "type": "pivot", "sheet": null, "source": at(1, 1, 6, 4), "pivot": { "rows": [{ "name": "City" }], "values": [{ "op": "sum", "name": "Sales" }] } }));
    let back = again(&d, Some(&original));
    assert_eq!(back.extra()[1].pivot, d.extra()[1].pivot);
    assert!(!back.pivot_stale(1).unwrap());
}

#[test]
fn charts_go_into_the_file_and_come_out() {
    for opened in [false, true] {
        let mut d = doc(&[&["City", "Sales", "Cost"], &["Pune", "10", "4"], &["Goa", "20", "9"]]);
        let original = plain(&d);
        if opened {
            d = open_bytes("a.xlsx", &original).unwrap().doc;
        }
        for (kind, r) in [("column", 5), ("pie", 20), ("line", 35), ("bar", 50)] {
            edit(&mut d, json!({ "type": "addFigure", "sheet": 0, "r": r, "c": 2, "kind": kind, "title": kind, "data": at(1, 1, 3, 3) }));
        }
        edit(&mut d, json!({ "type": "structure", "sheet": 0, "op": "insertRows", "at": 1, "count": 1 }));
        let back = again(&d, opened.then_some(original.as_slice()));
        let shown = back.extra_view(0).unwrap()["figures"].clone();
        assert_eq!(shown.as_array().unwrap().len(), 4);
        assert_eq!((shown[0]["chart"]["series"][1]["values"].clone(), shown[0]["chart"]["anchor"]["from"]["row"].as_i64()), (json!([4.0, 9.0]), Some(5)));
        assert_eq!((shown[1]["chart"]["kind"].as_str(), shown[1]["chart"]["series"].as_array().unwrap().len()), (Some("pieChart"), 1));
        assert_eq!(shown[1]["chart"]["series"][0]["categories"], json!(["Pune", "Goa"]));
        // One taken out of the file again.
        let saved = if opened { crate::preserve::save(&original, "a.xlsx", &d).unwrap() } else { plain(&d) };
        let mut second = open_bytes("a.xlsx", &saved).unwrap().doc;
        let id = second.extra()[0].figures[1].chart["id"].clone();
        edit(&mut second, json!({ "type": "removeFigure", "sheet": 0, "id": id }));
        let left = again(&second, Some(&saved));
        assert_eq!(left.extra()[0].figures.len(), 3);
    }
}

#[test]
fn untouched_extras_stay_byte_for_byte() {
    let mut d = open_bytes("lists.xlsx", LISTS).unwrap().doc;
    d.set_input(0, 30, 1, "x").unwrap();
    let bytes = crate::preserve::save(LISTS, "lists.xlsx", &d).unwrap();
    assert_eq!(read(&bytes).unwrap()[0].checks, read(LISTS).unwrap()[0].checks);
    let part = |b: &[u8], name: &str| {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(b)).unwrap();
        let mut out = Vec::new();
        std::io::Read::read_to_end(&mut zip.by_name(name).unwrap(), &mut out).unwrap();
        out
    };
    let names: Vec<String> = zip::ZipArchive::new(std::io::Cursor::new(LISTS)).unwrap().file_names().map(String::from).collect();
    for name in names.iter().filter(|n| n.contains("omment") || n.contains("vml")) {
        assert_eq!(part(&bytes, name), part(LISTS, name), "{name}");
    }
}

#[test]
fn a_summary_follows_rows_added_under_its_table() {
    let mut d = doc(SALES);
    edit(&mut d, json!({ "type": "pivot", "sheet": null, "source": at(1, 1, 6, 4), "pivot": { "rows": [{ "name": "City" }], "values": [{ "op": "sum", "name": "Sales" }] } }));
    let rows = d.used(1).unwrap().0;
    assert_eq!(text(&d, 1, rows, 2), "67");
    let city = (1..=4).find(|c| text(&d, 0, 1, *c) == "City").unwrap();
    d.set_input(0, 7, city, "Goa").unwrap();
    d.set_input(0, 7, 4, "100").unwrap();
    assert!(d.pivot_stale(1).unwrap());
    let pivot = serde_json::to_value(d.extra()[1].pivot.clone().unwrap()).unwrap();
    edit(&mut d, json!({ "type": "pivot", "sheet": 1, "source": null, "pivot": pivot }));
    assert_eq!(text(&d, 1, rows + 1, 2), "167");
    assert_eq!(d.extra()[1].pivot.as_ref().unwrap().source, "Sheet1!$A$1:$D$7");
    assert!(!d.pivot_stale(1).unwrap());
    // A total under the table is not one more row of it.
    d.set_input(0, 8, 4, "=SUM(D2:D7)").unwrap();
    assert!(!d.pivot_stale(1).unwrap());
}

#[test]
fn a_whole_column_is_painted_for_what_comes_later() {
    let mut d = doc(&[&["1", "2", "3"], &["4", "5", "6"]]);
    d.set_style(at(1, 1, 1, 1), "font.b", "true").unwrap();
    d.set_style(at(1, 1, 1, 1), "fill.color", "#FFEEAA").unwrap();
    d.set_style(at(1, 1, 1, 1), "alignment.horizontal", "center").unwrap();
    edit(&mut d, json!({ "type": "paint", "from": at(1, 1, 1, 1), "to": at(1, 3, crate::doc::MAX_ROW, 3) }));
    let bold = |d: &Doc, r, c| d.model.get_cell_style(0, r, c).unwrap().font.b;
    d.set_input(0, 900, 3, "x").unwrap();
    assert!(bold(&d, 2, 3) && bold(&d, 900, 3) && !bold(&d, 900, 2));
    let back = again(&d, None);
    assert_eq!(back.model.get_cell_style(0, 900, 3).unwrap(), back.model.get_cell_style(0, 1, 1).unwrap());
    d.undo().unwrap();
    d.undo().unwrap();
    assert!(!bold(&d, 1, 3) && !bold(&d, 2, 3) && !bold(&d, 901, 3), "one undo takes all of it back");
}

#[test]
fn groups_fold_under_a_filter() {
    let mut d = doc(SALES);
    let original = plain(&d);
    d = open_bytes("a.xlsx", &original).unwrap().doc;
    edit(&mut d, json!({ "type": "group", "sheet": 0, "from": 2, "to": 4, "out": false }));
    edit(&mut d, json!({ "type": "filter", "range": at(1, 1, 6, 4) }));
    let city = (1..=4).find(|c| text(&d, 0, 1, *c) == "City").unwrap();
    let first = text(&d, 0, 2, city);
    edit(&mut d, json!({ "type": "filterColumn", "sheet": 0, "col": city, "excluded": [first] }));
    let shut = |d: &Doc| {
        let heights = d.layout(0).unwrap()["heights"].clone();
        (1..=6).filter(|r| heights[r.to_string()] == 0.0).collect::<Vec<i32>>()
    };
    let filtered = shut(&d);
    assert!(!filtered.is_empty());
    edit(&mut d, json!({ "type": "fold", "sheet": 0, "rows": [[2, 4]], "hide": true }));
    assert!([2, 3, 4].iter().all(|r| shut(&d).contains(r)), "{:?}", shut(&d));
    // The file remembers the fold, but not which rows the filter hid.
    let back = again(&d, Some(&original));
    assert_eq!(shut(&back), [2, 3, 4]);
    edit(&mut d, json!({ "type": "fold", "sheet": 0, "rows": [[2, 4]], "hide": false }));
    assert_eq!(shut(&d), filtered, "opening a group leaves the filter alone");
    edit(&mut d, json!({ "type": "filterColumn", "sheet": 0, "col": city, "excluded": [] }));
    assert!(shut(&d).is_empty());
    assert!(shut(&again(&d, Some(&original))).is_empty());
}

#[test]
fn choices_have_colors_that_excel_shows_too() {
    let tint = |choice: &str, fill: &str| json!({ "choice": choice, "fill": fill, "ink": "#006100" });
    let fill = |d: &Doc, s: u32, r: i32, c: i32| {
        let cells = serde_json::to_value(d.cells(Range { sheet: s, ..at(r, c, r, c) }).unwrap()).unwrap();
        cells[0]["s"]["fill"]["color"].as_str().unwrap_or("").to_string()
    };
    let list = |a: &str, colors: Value| json!({ "kind": "list", "operator": null, "a": a, "strict": true, "colors": colors });
    for opened in [false, true] {
        let mut d = doc(&[&["Task", "Status", "Code"], &["a", "Done", "'001"], &["b", "To do", "1"]]);
        let original = plain(&d);
        if opened {
            d = open_bytes("a.xlsx", &original).unwrap().doc;
        }
        // One of the user's own, on more than the list.
        edit(&mut d, json!({ "type": "rule", "range": at(1, 1, 3, 3), "rule": { "type": "CellIs", "operator": "Equal", "formula": "\"Done\"", "formula2": null, "format": { "fill": { "color": "#111111" } }, "stop_if_true": false } }));
        let steps = d.mark();
        edit(&mut d, json!({ "type": "check", "range": at(2, 2, 100, 2), "check": list("To do\nDone\n5", json!([tint("Done", "#C6EFCE"), tint("5", "#FFEB9C")])) }));
        assert_eq!(d.mark(), steps + 1);
        assert_eq!((fill(&d, 0, 2, 2).as_str(), fill(&d, 0, 3, 2).as_str()), ("#C6EFCE", ""));
        // Below everything that was filled in when the list was made.
        d.set_input(0, 90, 2, "Done").unwrap();
        d.set_input(0, 91, 2, "5").unwrap();
        assert_eq!((fill(&d, 0, 90, 2).as_str(), fill(&d, 0, 91, 2).as_str()), ("#C6EFCE", "#FFEB9C"));
        edit(&mut d, json!({ "type": "structure", "sheet": 0, "op": "insertRows", "at": 1, "count": 1 }));
        edit(&mut d, json!({ "type": "sheet", "op": "duplicate", "sheet": 0, "name": "" }));
        let back = again(&d, opened.then_some(original.as_slice()));
        for s in [0, 1] {
            assert_eq!(fill(&back, s, 92, 2), "#FFEB9C", "sheet {s}");
            assert_eq!(back.check_at(s, 50, 2)["colors"], json!([tint("5", "#FFEB9C"), tint("Done", "#C6EFCE")]));
            assert_eq!(back.choice_list(s, 50, 2).unwrap()["items"][1], json!({ "text": "Done", "input": "Done", "fill": "#C6EFCE", "ink": "#006100" }));
        }
        // Part of it becomes another list: the rest keeps its colours, and so does the user's rule.
        edit(&mut d, json!({ "type": "check", "range": at(3, 2, 10, 2), "check": list("Done\nLate", json!([tint("Late", "#FFC7CE")])) }));
        assert_eq!((fill(&d, 0, 3, 2).as_str(), fill(&d, 0, 91, 2).as_str()), ("#111111", "#C6EFCE"));
        // Without colours in the request, they stay.
        edit(&mut d, json!({ "type": "check", "range": at(11, 2, 101, 2), "check": { "kind": "list", "operator": null, "a": "To do\nDone\n5", "strict": false } }));
        assert_eq!(fill(&d, 0, 91, 2), "#C6EFCE");
        edit(&mut d, json!({ "type": "check", "range": at(3, 2, 101, 2), "check": null }));
        assert_eq!((fill(&d, 0, 91, 2).as_str(), fill(&d, 0, 3, 2).as_str(), d.rules(0).unwrap().as_array().unwrap().len()), ("", "#111111", 1));
        d.undo().unwrap();
        assert_eq!(fill(&d, 0, 91, 2), "#C6EFCE");
    }
    // From cells: text that looks like a number is not that number.
    let mut d = doc(&[&["'001", "", "'001"], &["1", "", "1"]]);
    edit(&mut d, json!({ "type": "check", "range": at(1, 3, 9, 3), "check": list("=A1:A2", json!([tint("001", "#FFEB9C")])) }));
    assert_eq!((fill(&d, 0, 1, 3).as_str(), fill(&d, 0, 2, 3).as_str()), ("#FFEB9C", ""));
    assert_eq!(d.list_preview(0, "=A1:A2").unwrap(), ["001", "1"]);
}

/// Only when asked for: `cargo test --release colored_column -- --ignored --nocapture`.
#[test]
#[ignore]
fn how_long_typing_takes_in_a_colored_column() {
    let mut d = Doc::blank().unwrap();
    let rows: Vec<Vec<String>> = (1..=50_000).map(|r| vec![format!("Task {r}"), ["To do", "Done", "Late"][r % 3].into(), r.to_string()]).collect();
    d.add_table("Big", &rows).unwrap();
    let colors: Vec<Value> = ["To do", "Done", "Late", "A", "B", "C"].iter().map(|c| json!({ "choice": c, "fill": "#C6EFCE", "ink": "#006100" })).collect();
    let time = |d: &mut Doc, what: &str| {
        let began = std::time::Instant::now();
        d.set_input(1, 9, 2, "Done").unwrap();
        println!("  typed: {:?}", began.elapsed());
        d.cells(Range { sheet: 1, r0: 1, c0: 1, r1: 45, c1: 20 }).unwrap();
        println!("{what}: {:?}", began.elapsed());
    };
    time(&mut d, "without");
    let began = std::time::Instant::now();
    edit(&mut d, json!({ "type": "check", "range": { "sheet": 1, "r0": 1, "c0": 2, "r1": crate::doc::MAX_ROW, "c1": 2 }, "check": { "kind": "list", "operator": null, "a": "To do\nDone\nLate\nA\nB\nC", "strict": true, "colors": colors } }));
    println!("making it: {:?}", began.elapsed());
    time(&mut d, "with six colors on 50,000 rows");
}
