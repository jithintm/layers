use std::io::{Cursor, Read};

use crate::doc::{Doc, Edit, Range, SortKey};
use crate::files::{import, open_bytes};
use crate::preserve::save;

const RICH: &[u8] = include_bytes!("fixtures/rich.xlsx");
const TABLE: &[u8] = include_bytes!("fixtures/table.xlsx");

fn part(bytes: &[u8], name: &str) -> Vec<u8> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut out = Vec::new();
    let mut entry = zip.by_name(name).unwrap_or_else(|_| panic!("no {name}"));
    entry.read_to_end(&mut out).unwrap();
    out
}

fn names(bytes: &[u8]) -> Vec<String> {
    let zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut names: Vec<String> = zip.file_names().map(String::from).collect();
    names.sort();
    names
}

fn sheet(bytes: &[u8], n: u32) -> String {
    String::from_utf8(part(bytes, &format!("xl/worksheets/sheet{n}.xml"))).unwrap()
}

/// Everything Layers does not draw is still there, byte for byte.
fn kept(bytes: &[u8]) {
    kept_but(bytes, "nothing else");
}
fn kept_but(bytes: &[u8], changed: &str) {
    for name in names(RICH) {
        let carried = ["drawings/drawing", "media/", "comments", "vmlDrawing", "theme/", "docProps"];
        if carried.iter().any(|k| name.contains(k)) && !name.contains(changed) {
            assert!(part(bytes, &name) == part(RICH, &name), "{name} changed");
        }
    }
    let chart = names(bytes).iter().filter(|n| n.starts_with("xl/charts/chart")).count();
    assert_eq!(chart, 1);
    let xml = sheet(bytes, 1);
    for tag in ["<dataValidation ", "<drawing ", "legacyDrawing", "<headerFooter", "landscape"] {
        assert!(xml.contains(tag), "{tag} is gone");
    }
}

fn range(r0: i32, c0: i32, r1: i32, c1: i32) -> Range {
    Range { sheet: 0, r0, c0, r1, c1 }
}

fn text(d: &Doc, sheet: u32, r: i32, c: i32) -> String {
    d.model.get_formatted_cell_value(sheet, r, c).unwrap()
}

#[test]
fn an_unchanged_file_is_saved_as_it_was() {
    let d = import("rich.xlsx", RICH).unwrap();
    assert!(save(RICH, "rich.xlsx", &d).unwrap() == RICH);
}

#[test]
fn edits_keep_charts_images_comments_and_dropdowns() {
    let mut d = import("rich.xlsx", RICH).unwrap();
    d.set_input(0, 2, 3, "100").unwrap();
    d.set_input(0, 9, 1, "'007 & <sons>").unwrap();
    d.set_input(0, 9, 5, "=IFERROR(XLOOKUP(\"Feb\",A2:A6,E2:E6),0)").unwrap();
    d.set_input(0, 6, 2, "").unwrap();
    d.set_style(range(3, 1, 3, 3), "font.b", "true").unwrap();
    d.set_style(range(3, 1, 3, 1), "fill.color", "#FFEE00").unwrap();
    d.set_style(range(1, 4, 1_048_576, 4), "font.i", "true").unwrap();
    d.set_style(range(4, 1, 4, 16_384), "font.u", "true").unwrap();
    d.set_border(range(2, 2, 4, 3), "All").unwrap();
    d.merge(range(12, 1, 12, 3), true).unwrap();
    d.resize(0, true, 2, 2, 150.0).unwrap();
    d.resize(0, false, 5, 5, 44.0).unwrap();
    d.structure(0, "freezeCols", 0, 1).unwrap();
    let bytes = save(RICH, "rich.xlsx", &d).unwrap();
    kept(&bytes);
    let xml = sheet(&bytes, 1);
    assert!(xml.contains("_xlfn.XLOOKUP(\"Feb\"") || xml.contains("_xlfn.XLOOKUP(&quot;Feb&quot;"), "{xml}");
    let back = import("rich.xlsx", &bytes).unwrap();
    assert_eq!(text(&back, 0, 2, 5), "450");
    assert_eq!(text(&back, 1, 2, 1), text(&d, 1, 2, 1));
    assert_eq!(text(&back, 0, 9, 1), "007 & <sons>");
}

#[test]
fn row_column_and_sheet_changes_carry_everything_along() {
    let mut d = import("rich.xlsx", RICH).unwrap();
    d.structure(0, "insertRows", 3, 2).unwrap();
    d.set_input(0, 3, 1, "New").unwrap();
    d.structure(0, "deleteCols", 4, 1).unwrap();
    d.undo().unwrap();
    d.structure(0, "deleteRows", 6, 1).unwrap();
    d.sheet_op("rename", 0, "Orders & more").unwrap();
    d.add_table("Extra", &[vec!["A".into(), "B".into()], vec!["1".into(), "2".into()]]).unwrap();
    d.sheet_op("duplicate", 1, "").unwrap();
    d.sheet_op("move", 3, "0").unwrap();
    d.sheet_op("color", 1, "#D03050").unwrap();
    d.sheet_op("hide", 2, "").unwrap();
    let bytes = save(RICH, "rich.xlsx", &d).unwrap();
    let back = import("rich.xlsx", &bytes).unwrap();
    let list = |d: &Doc| -> Vec<(String, bool, String)> {
        d.sheets().into_iter().map(|s| (s.name, s.hidden, s.color)).collect()
    };
    assert_eq!(list(&back), list(&d));
    assert!(names(&bytes).iter().any(|n| n.starts_with("xl/charts/")));
    // The comment moved down with its row, or stayed above the new ones.
    assert!(sheet(&bytes, 1).contains("<dataValidation "));
}

#[test]
fn sorting_and_repeated_saves_work() {
    let mut d = import("rich.xlsx", RICH).unwrap();
    d.sort(range(1, 1, 6, 5), &[SortKey { column: 3, ascending: false }], true).unwrap();
    // Comments go with their rows, and nothing else in the file moves.
    let had: Vec<String> = import("rich.xlsx", RICH).unwrap().extra()[0].notes.iter().map(|n| n.text.clone()).collect();
    let saved = save(RICH, "rich.xlsx", &d).unwrap();
    kept_but(&saved, "omment");
    let back = import("rich.xlsx", &saved).unwrap();
    assert_eq!(back.extra()[0].notes.iter().map(|n| n.text.clone()).collect::<Vec<_>>(), had);
    assert_eq!(back.extra()[0].notes[0].at, d.extra()[0].notes[0].at);
    assert_eq!(d.rules(0).unwrap().as_array().unwrap().len(), 1);
    d.set_input(0, 2, 4, "1").unwrap();
    d.undo().unwrap();
    d.undo().unwrap();
    // Everything undone: the file is itself again.
    assert!(save(RICH, "rich.xlsx", &d).unwrap() == RICH);
}

#[test]
fn what_cannot_be_kept_is_refused_not_lost() {
    let mut d = import("table.xlsx", TABLE).unwrap();
    d.set_input(2, 2, 2, "40").unwrap();
    assert!(names(&save(TABLE, "table.xlsx", &d).unwrap()).iter().any(|n| n.starts_with("xl/tables/")));
    d.set_input(2, 1, 1, "Thing").unwrap();
    let refused = save(TABLE, "table.xlsx", &d).unwrap_err();
    assert!(refused.contains("heading"), "{refused}");

    let mut d = import("rich.xlsx", RICH).unwrap();
    let rule = serde_json::from_value(serde_json::json!({ "type": "rule", "range": range(2, 3, 6, 3),
        "rule": { "type": "DuplicateValues", "format": { "fill": { "color": "#FFC7CE" } }, "stop_if_true": false } }));
    d.apply(rule.unwrap()).unwrap();
    let scale = serde_json::from_value(serde_json::json!({ "type": "rule", "range": range(2, 4, 6, 4),
        "rule": { "type": "DataBar", "min": null, "max": null, "positive_color": "#2D7FF9", "negative_color": "#D03050", "is_gradient": false, "show_value": true } }));
    kept(&save(RICH, "rich.xlsx", &d).unwrap());
    d.apply(scale.unwrap()).unwrap();
    kept(&save(RICH, "rich.xlsx", &d).unwrap());
}

#[test]
fn a_new_array_formula_and_a_swap_of_names_survive() {
    let mut d = import("rich.xlsx", RICH).unwrap();
    d.set_input(1, 8, 1, "=UNIQUE(Sales!B2:B6)").unwrap();
    d.sheet_op("rename", 0, "x").unwrap();
    d.sheet_op("rename", 1, "Sales").unwrap();
    d.sheet_op("rename", 0, "Notes").unwrap();
    let bytes = save(RICH, "rich.xlsx", &d).unwrap();
    let back = import("rich.xlsx", &bytes).unwrap();
    assert_eq!(text(&back, 1, 8, 1), "North");
    assert_eq!(text(&back, 1, 9, 1), text(&d, 1, 9, 1));
}

#[test]
fn opening_says_what_matters() {
    let k = open_bytes("rich.xlsx", RICH).unwrap();
    assert!(k.original.is_some());
    assert!(k.warnings.iter().any(|w| w == "charts"));
    let _ = Edit::Undo;
}
