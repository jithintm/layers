use crate::doc::{Doc, Range, SortKey};
use crate::files::{open_bytes, scan_xlsx, to_bytes, write_atomic};

fn range(r0: i32, c0: i32, r1: i32, c1: i32) -> Range {
    Range {
        sheet: 0,
        r0,
        c0,
        r1,
        c1,
    }
}

fn doc(rows: &[&[&str]]) -> Doc {
    let mut d = Doc::blank().unwrap();
    for (r, row) in rows.iter().enumerate() {
        for (c, v) in row.iter().enumerate() {
            d.set_input(0, r as i32 + 1, c as i32 + 1, v).unwrap();
        }
    }
    d
}

fn column(d: &Doc, c: i32, rows: i32) -> Vec<String> {
    (1..=rows)
        .map(|r| d.model.get_formatted_cell_value(0, r, c).unwrap())
        .collect()
}

fn asc(column: i32) -> Vec<SortKey> {
    vec![SortKey {
        column,
        ascending: true,
    }]
}

#[test]
fn sort_moves_rows_formulas_and_styles_in_one_undo_step() {
    let mut d = doc(&[
        &["name", "qty", "price", "total"],
        &["b", "3", "1.5", "=B2*C2"],
        &["a", "10", "2", "=B3*C3"],
        &["c", "1", "9", "=B4*C4"],
    ]);
    d.set_style(range(3, 1, 3, 1), "font.b", "true").unwrap();
    d.sort(range(1, 1, 4, 4), &asc(1), true).unwrap();
    assert_eq!(column(&d, 1, 4), ["name", "a", "b", "c"]);
    assert_eq!(column(&d, 4, 4), ["total", "20", "4.5", "9"]);
    assert_eq!(d.content(0, 2, 4).unwrap(), "=B2*C2");
    assert!(d.model.get_cell_style(0, 2, 1).unwrap().font.b);
    assert!(!d.model.get_cell_style(0, 3, 1).unwrap().font.b);
    d.undo().unwrap();
    assert_eq!(column(&d, 1, 4), ["name", "b", "a", "c"]);
    assert_eq!(d.content(0, 2, 4).unwrap(), "=B2*C2");
    assert!(d.model.get_cell_style(0, 3, 1).unwrap().font.b);
    d.redo().unwrap();
    assert_eq!(column(&d, 1, 4), ["name", "a", "b", "c"]);
}

#[test]
fn sort_uses_excel_type_order_and_keeps_blanks_last() {
    let mut d = doc(&[
        &["b"],
        &[""],
        &["TRUE"],
        &["5"],
        &["=1/0"],
        &["'007"],
        &["2"],
    ]);
    d.sort(range(1, 1, 7, 1), &asc(1), false).unwrap();
    assert_eq!(
        column(&d, 1, 7),
        ["2", "5", "007", "b", "TRUE", "#DIV/0!", ""]
    );
    d.sort(
        range(1, 1, 7, 1),
        &[SortKey {
            column: 1,
            ascending: false,
        }],
        false,
    )
    .unwrap();
    assert_eq!(
        column(&d, 1, 7),
        ["#DIV/0!", "TRUE", "b", "007", "5", "2", ""]
    );
}

#[test]
fn copy_paste_adjusts_references_and_keeps_text() {
    let mut d = doc(&[&["1", "=A1+1", "'007"], &["5"]]);
    let text = d.copy(range(1, 2, 1, 3), false).unwrap();
    d.paste(0, 2, 2, &text).unwrap();
    assert_eq!(d.content(0, 2, 2).unwrap(), "=A2+1");
    assert_eq!(column(&d, 3, 2), ["007", "007"]);
    d.undo().unwrap();
    assert_eq!(d.content(0, 2, 2).unwrap(), "");
    d.paste(0, 4, 1, "x\ty\r\nz\t3\r\n").unwrap();
    assert_eq!(column(&d, 2, 5)[3..], ["y", "3"]);
    d.undo().unwrap();
    assert_eq!(column(&d, 2, 5)[3..], ["", ""]);
}

#[test]
fn borders_fill_and_structure_work() {
    let mut d = doc(&[&["1"], &["2"]]);
    d.set_border(range(1, 1, 2, 2), "All").unwrap();
    d.fill(range(1, 1, 2, 1), 5, 1).unwrap();
    assert_eq!(column(&d, 1, 5), ["1", "2", "3", "4", "5"]);
    d.structure(0, "insertRows", 1, 1).unwrap();
    assert_eq!(column(&d, 1, 2), ["", "1"]);
    d.undo().unwrap();
    assert_eq!(column(&d, 1, 2), ["1", "2"]);
}

#[test]
fn xlsx_and_csv_round_trip() {
    let mut d = doc(&[&["n", "=SUM(B2:B3)"], &["é,\"q\"", "2"], &["'007", "3"]]);
    d.set_style(range(1, 1, 1, 1), "font.b", "true").unwrap();
    let x = open_bytes("a.xlsx", &to_bytes(&d, "a.xlsx", 0).unwrap()).unwrap();
    assert!(x.save_in_place, "{:?}", x.warnings);
    assert_eq!(x.doc.content(0, 1, 2).unwrap(), "=SUM(B2:B3)");
    assert_eq!(column(&x.doc, 1, 3), ["n", "é,\"q\"", "007"]);
    let csv = to_bytes(&d, "a.csv", 0).unwrap();
    let c = open_bytes("a.csv", &csv).unwrap().doc;
    assert_eq!(column(&c, 1, 3), ["n", "é,\"q\"", "007"]);
    assert_eq!(column(&c, 2, 3), ["5", "2", "3"]);
    assert_eq!(
        column(&open_bytes("s.csv", b"a;b\n1;2\n").unwrap().doc, 2, 2),
        ["b", "2"]
    );
}

#[test]
fn atomic_write_replaces_and_damaged_files_error() {
    let dir = std::env::temp_dir().join(format!("trellis-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("f.csv");
    write_atomic(&path, b"one").unwrap();
    write_atomic(&path, b"two").unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"two");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(open_bytes("bad.xlsx", b"nonsense").is_err());
    assert!(scan_xlsx(b"nonsense").is_err());
}

#[test]
fn fixtures_from_other_writers() {
    let Ok(dir) = std::env::var("TRELLIS_FIXTURES") else {
        return;
    };
    let read = |n: &str| std::fs::read(format!("{dir}/{n}")).unwrap();
    let rich = open_bytes("in.xlsx", &read("in.xlsx")).unwrap();
    assert!(!rich.save_in_place);
    for expected in ["charts", "comments", "data validation", "filters"] {
        assert!(
            rich.warnings.iter().any(|w| w == expected),
            "{expected}: {:?}",
            rich.warnings
        );
    }
    for name in ["old.xls", "doc.ods"] {
        let loaded = open_bytes(name, &read(name)).unwrap();
        assert!(!loaded.save_in_place);
        assert_eq!(column(&loaded.doc, 1, 2), ["name", "007"]);
        assert_eq!(column(&loaded.doc, 2, 2), ["qty", "4"]);
    }
}

#[test]
fn cut_moves_cells_and_copy_keeps_leading_blanks() {
    let mut d = doc(&[&["", "2", "=B1*3"], &["=C1+1"]]);
    assert_eq!(d.copy(range(1, 1, 1, 3), true).unwrap(), "\t2\t6");
    assert!(d.paste(0, 1, 2, "\t2\t6").is_err());
    d.paste(0, 4, 1, "\t2\t6").unwrap();
    assert_eq!(column(&d, 3, 4), ["", "", "", "6"]);
    assert_eq!(d.content(0, 4, 3).unwrap(), "=B4*3");
    assert_eq!(d.content(0, 2, 1).unwrap(), "=C4+1");
    d.undo().unwrap();
    assert_eq!(d.content(0, 1, 3).unwrap(), "=B1*3");
    assert_eq!(d.content(0, 2, 1).unwrap(), "=C1+1");
    assert_eq!(column(&d, 2, 4), ["2", "", "", ""]);
}

#[test]
fn multiline_text_wraps_survives_xlsx_and_undoes_in_one_step() {
    let mut d = doc(&[]);
    d.set_input(0, 1, 1, "one\ntwo").unwrap();
    let wraps = |d: &Doc| {
        d.model
            .get_cell_style(0, 1, 1)
            .unwrap()
            .alignment
            .is_some_and(|a| a.wrap_text)
    };
    assert!(wraps(&d));
    let back = open_bytes("m.xlsx", &to_bytes(&d, "m.xlsx", 0).unwrap())
        .unwrap()
        .doc;
    assert_eq!(back.content(0, 1, 1).unwrap(), "one\ntwo");
    assert!(wraps(&back));
    d.undo().unwrap();
    assert_eq!(d.content(0, 1, 1).unwrap(), "");
    assert!(!wraps(&d));
}

#[test]
fn region_stops_at_blank_rows_and_leaves_totals_out() {
    let d = doc(&[
        &["name", "n"],
        &["b", "2"],
        &["a", "1"],
        &["Sum", "=SUM(B2:B3)"],
        &[],
        &["other", "9"],
    ]);
    assert_eq!(d.region(0, 2, 2).unwrap(), (1, 1, 3, 2));
    assert_eq!(d.region(0, 6, 1).unwrap(), (6, 1, 6, 2));
}

fn with_cached_value(xlsx: &[u8], value: &str) -> Vec<u8> {
    use std::io::{Cursor, Read, Write};
    let mut source = zip::ZipArchive::new(Cursor::new(xlsx)).unwrap();
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..source.len() {
        let mut entry = source.by_index(i).unwrap();
        let name = entry.name().to_string();
        let mut data = Vec::new();
        entry.read_to_end(&mut data).unwrap();
        if name == "xl/worksheets/sheet1.xml" {
            let xml = String::from_utf8(data).unwrap();
            let start = xml.find("<c r=\"A1\"").unwrap();
            let end = start + xml[start..].find("</c>").unwrap() + 4;
            let cell = format!("<c r=\"A1\"><f>FOOBAR(1)</f><v>{value}</v></c>");
            data = format!("{}{cell}{}", &xml[..start], &xml[end..]).into_bytes();
        }
        out.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        out.write_all(&data).unwrap();
    }
    out.finish().unwrap().into_inner()
}

#[test]
fn unknown_functions_block_saving_in_place() {
    let d = doc(&[&["=FOOBAR(1)"]]);
    let from_excel = with_cached_value(&to_bytes(&d, "u.xlsx", 0).unwrap(), "5");
    let loaded = open_bytes("u.xlsx", &from_excel).unwrap();
    assert!(!loaded.save_in_place);
    assert_eq!(loaded.warnings, ["1 formulas Trellis can't calculate"]);
}

#[test]
fn undo_never_reverts_more_than_the_last_edit() {
    let cell = range(5, 5, 5, 5);
    let edits: Vec<(&str, Box<dyn Fn(&mut Doc)>)> = vec![
        (
            "unmerge nothing",
            Box::new(move |d| {
                let _ = d.merge(cell, false);
            }),
        ),
        (
            "clear empty",
            Box::new(move |d| {
                let _ = d.clear(cell, "contents");
            }),
        ),
        (
            "clear formats",
            Box::new(move |d| {
                let _ = d.clear(cell, "formats");
            }),
        ),
        (
            "same style",
            Box::new(move |d| {
                let _ = d.set_style(cell, "font.b", "false");
            }),
        ),
        (
            "no border",
            Box::new(move |d| {
                let _ = d.set_border(cell, "None");
            }),
        ),
        (
            "freeze none",
            Box::new(|d| {
                let _ = d.structure(0, "freezeRows", 0, 0);
            }),
        ),
        (
            "delete empty row",
            Box::new(|d| {
                let _ = d.structure(0, "deleteRows", 40, 1);
            }),
        ),
        (
            "delete empty col",
            Box::new(|d| {
                let _ = d.structure(0, "deleteCols", 40, 1);
            }),
        ),
        (
            "resize same",
            Box::new(|d| {
                let w = d.model.get_column_width(0, 9).unwrap();
                let _ = d.resize(0, true, 9, 9, w);
            }),
        ),
        (
            "fill none",
            Box::new(move |d| {
                let _ = d.fill(cell, 5, 5);
            }),
        ),
        (
            "rename same",
            Box::new(|d| {
                let _ = d.sheet_op("rename", 0, "Sheet1");
            }),
        ),
        (
            "sort sorted",
            Box::new(|d| {
                let _ = d.sort(range(1, 1, 2, 1), &asc(1), false);
            }),
        ),
        (
            "paste empty",
            Box::new(|d| {
                let _ = d.paste(0, 9, 9, "");
            }),
        ),
    ];
    for (name, edit) in edits {
        let mut d = doc(&[&["1"]]);
        d.set_input(0, 2, 1, "keep").unwrap();
        d.set_input(0, 3, 1, "last").unwrap();
        edit(&mut d);
        d.undo().unwrap();
        assert_eq!(d.content(0, 2, 1).unwrap(), "keep", "{name}");
    }
}

#[test]
fn saved_file_for_external_check() {
    let Ok(dir) = std::env::var("TRELLIS_FIXTURES") else {
        return;
    };
    let mut d = doc(&[
        &["name", "qty", "double"],
        &["b", "2", "=B2*2"],
        &["a", "1", "=B3*2"],
    ]);
    d.set_style(range(1, 1, 1, 3), "font.b", "true").unwrap();
    d.sort(range(1, 1, 3, 3), &asc(1), true).unwrap();
    d.set_input(0, 5, 1, "one\ntwo").unwrap();
    let path = std::path::Path::new(&dir).join("saved.xlsx");
    write_atomic(&path, &to_bytes(&d, "saved.xlsx", 0).unwrap()).unwrap();
}

#[test]
fn opens_files_that_leave_out_optional_style_sections() {
    use std::io::{Cursor, Read, Write};
    let d = doc(&[&["kept"]]);
    let full = to_bytes(&d, "s.xlsx", 0).unwrap();
    for section in ["cellStyles", "cellStyleXfs", "borders", "fills"] {
        let mut source = zip::ZipArchive::new(Cursor::new(&full)).unwrap();
        let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for i in 0..source.len() {
            let mut entry = source.by_index(i).unwrap();
            let name = entry.name().to_string();
            let mut data = Vec::new();
            entry.read_to_end(&mut data).unwrap();
            if name == "xl/styles.xml" {
                let xml = String::from_utf8(data).unwrap();
                let start = xml.find(&format!("<{section} ")).unwrap();
                let close = format!("</{section}>");
                let end = start + xml[start..].find(&close).unwrap() + close.len();
                data = format!("{}{}", &xml[..start], &xml[end..]).into_bytes();
            }
            out.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            out.write_all(&data).unwrap();
        }
        let loaded = open_bytes("s.xlsx", &out.finish().unwrap().into_inner())
            .unwrap_or_else(|e| panic!("without {section}: {e}"));
        assert_eq!(loaded.doc.content(0, 1, 1).unwrap(), "kept", "{section}");
    }
}

fn table() -> Doc {
    doc(&[
        &["name", "city", "qty"],
        &["a", "Kochi", "1"],
        &["b", "Pune", "2"],
        &["c", "Kochi", "3"],
        &["d", "", "4"],
        &["total", "", "=SUM(C2:C5)"],
    ])
}

fn filtered() -> Doc {
    let mut d = table();
    d.toggle_filter(range(1, 1, 1, 1)).unwrap();
    d.set_column_filter(0, 2, vec!["Pune".into(), "".into()])
        .unwrap();
    d
}

fn col_text(d: &Doc, c: i32) -> Vec<String> {
    (1..=6).map(|r| d.content(0, r, c).unwrap()).collect()
}

fn hidden(d: &Doc) -> Vec<i32> {
    (1..=8).filter(|&r| d.is_hidden(0, r)).collect()
}

#[test]
fn filtering_hides_rows_without_changing_the_workbook() {
    let d = filtered();
    assert_eq!(hidden(&d), [3, 5]);
    assert_eq!(d.revision, table().revision);
    assert_eq!(d.filter(0).unwrap().r1, 5, "totals row stays outside");
    assert_eq!(d.cells(range(1, 1, 6, 1)).unwrap().len(), 4);
    let saved = to_bytes(&d, "f.xlsx", 0).unwrap();
    let again = open_bytes("f.xlsx", &saved).unwrap().doc;
    assert_eq!(col_text(&again, 1), ["name", "a", "b", "c", "d", "total"]);
}

#[test]
fn two_columns_narrow_further_and_offer_the_remaining_values() {
    let mut d = filtered();
    d.set_column_filter(0, 3, vec!["1".into()]).unwrap();
    assert_eq!(hidden(&d), [2, 3, 5]);
    let values = d.filter_values(0, 2).unwrap();
    let names: Vec<_> = values.iter().map(|v| (v.value.as_str(), v.shown)).collect();
    assert_eq!(names, [("Kochi", true), ("Pune", false), ("", false)]);
    d.set_column_filter(0, 2, vec![]).unwrap();
    d.set_column_filter(0, 3, vec![]).unwrap();
    assert!(hidden(&d).is_empty());
}

#[test]
fn edits_leave_hidden_rows_alone() {
    let mut d = filtered();
    d.clear(range(2, 1, 5, 1), "contents").unwrap();
    assert_eq!(col_text(&d, 1), ["name", "", "b", "", "d", "total"]);
    d.undo().unwrap();
    d.set_style(range(2, 1, 5, 1), "font.b", "true").unwrap();
    d.undo().unwrap();
    assert_eq!(d.stats(range(2, 3, 5, 3)).unwrap()["sum"], 4.0);
    assert_eq!(d.copy(range(2, 1, 5, 1), false).unwrap(), "a\nc");
    assert!(d.copy(range(2, 1, 5, 1), true).is_err());
    assert!(d.merge(range(2, 1, 4, 1), true).is_err());
    assert!(d.fill(range(2, 1, 2, 1), 4, 1).is_err());
    let paste = crate::doc::Edit::Paste {
        sheet: 0,
        r: 2,
        c: 1,
        text: "x\ny\nz".into(),
    };
    assert!(d.apply(paste).is_err());
    assert_eq!(col_text(&d, 1), ["name", "a", "b", "c", "d", "total"]);
}

#[test]
fn deleting_filtered_rows_removes_only_visible_ones_and_undoes() {
    let mut d = filtered();
    d.structure(0, "deleteRows", 2, 4).unwrap();
    assert_eq!(col_text(&d, 1)[..4], ["name", "b", "d", "total"]);
    assert_eq!(hidden(&d), [2, 3]);
    d.undo().unwrap();
    assert_eq!(col_text(&d, 1), ["name", "a", "b", "c", "d", "total"]);
    assert_eq!(hidden(&d), [3, 5]);
    d.redo().unwrap();
    assert_eq!(hidden(&d), [2, 3]);
}

#[test]
fn inserting_above_moves_the_filter_and_sorting_keeps_it_right() {
    let mut d = filtered();
    d.structure(0, "insertRows", 1, 2).unwrap();
    assert_eq!(hidden(&d), [5, 7]);
    d.undo().unwrap();
    assert_eq!(hidden(&d), [3, 5]);
    d.sort(
        range(1, 1, 5, 3),
        &[SortKey {
            column: 3,
            ascending: false,
        }],
        true,
    )
    .unwrap();
    assert_eq!(col_text(&d, 1)[..5], ["name", "d", "c", "b", "a"]);
    assert_eq!(hidden(&d), [2, 4]);
}
