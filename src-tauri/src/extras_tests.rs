use serde_json::{json, Value};

use crate::doc::{Doc, Edit, Range};
use crate::extras::Extra;
use crate::files::open_bytes;
use crate::preserve::save;

const LISTS: &[u8] = include_bytes!("fixtures/lists.xlsx");

fn at(sheet: u32, r0: i32, c0: i32, r1: i32, c1: i32) -> Range {
    Range { sheet, r0, c0, r1, c1 }
}
fn edit(d: &mut Doc, v: Value) {
    d.apply(serde_json::from_value::<Edit>(v).unwrap()).unwrap();
}
fn import(name: &str, bytes: &[u8]) -> Result<Doc, String> {
    open_bytes(name, bytes).map(|l| l.doc)
}
/// The comments and the cells with a list.
fn view(d: &Doc, sheet: u32) -> (Value, Value) {
    let v = d.extra_view(sheet).unwrap();
    let comments = v["comments"].as_array().unwrap().iter().map(|k| json!({ "r": k["r"], "c": k["c"], "text": k["text"] }));
    (comments.collect(), v["lists"].clone())
}
fn items(d: &Doc, r: i32, c: i32) -> Vec<String> {
    let sheet = d.sheets().iter().find(|s| s.name.starts_with("Orders")).unwrap().index;
    d.choices(sheet, r, c).unwrap().into_iter().map(|k| k.0).collect()
}

#[test]
fn lists_and_comments_are_read() {
    let d = import("lists.xlsx", LISTS).unwrap();
    let cities = ["Kochi", "Pune", "Delhi"];
    assert_eq!(items(&d, 2, 1), cities);
    assert_eq!(items(&d, 8, 2), cities);
    assert_eq!(items(&d, 2, 3), ["S", "M", "L"]);
    assert_eq!(items(&d, 2, 5), ["5%", "12%", "18%"]);
    // What is typed keeps the text a text.
    assert_eq!(d.choices(0, 2, 4).unwrap()[0], ("001".into(), "'001".into()));
    assert!(d.choices(0, 1, 1).is_err());
    let (comments, on) = view(&d, 0);
    assert_eq!(comments, json!([
        { "r": 3, "c": 1, "text": "Asha: Check this city" },
        { "r": 5, "c": 2, "text": "Asha: Is this right?\nRavi: Yes & done" },
    ]));
    // Not the one with its arrow turned off, nor the one that can't be worked out.
    let columns: Vec<u64> = on.as_array().unwrap().iter().map(|b| b[1].as_u64().unwrap()).collect();
    assert_eq!(columns, [1, 2, 3, 4, 5]);
}

#[test]
fn they_move_as_the_saved_file_does() {
    let mut d = import("lists.xlsx", LISTS).unwrap();
    let before = view(&d, 0);
    let steps = [
        json!({ "type": "structure", "sheet": 0, "op": "insertRows", "at": 3, "count": 2 }),
        json!({ "type": "structure", "sheet": 0, "op": "deleteRows", "at": 9, "count": 1 }),
        json!({ "type": "structure", "sheet": 0, "op": "insertCols", "at": 2, "count": 1 }),
        json!({ "type": "structure", "sheet": 1, "op": "insertRows", "at": 2, "count": 1 }),
        json!({ "type": "input", "sheet": 1, "r": 2, "c": 1, "value": "Goa" }),
        json!({ "type": "sheet", "op": "rename", "sheet": 1, "name": "Choices" }),
        json!({ "type": "sheet", "op": "move", "sheet": 1, "name": "0" }),
        json!({ "type": "sheet", "op": "duplicate", "sheet": 1, "name": "" }),
        json!({ "type": "sheet", "op": "rename", "sheet": 1, "name": "Orders 2027" }),
    ];
    let count = steps.len();
    for step in steps {
        edit(&mut d, step);
    }
    let shown = view(&d, 1);
    assert_eq!(shown.0[0]["r"], 5);
    assert_eq!(items(&d, 5, 1), ["Kochi", "Goa", "Pune", "Delhi"]);
    assert_eq!(items(&d, 5, 3), ["Kochi", "Goa", "Pune", "Delhi"]);
    assert_eq!(items(&d, 5, 6), ["5%", "12%", "18%"]);
    assert_eq!(view(&d, 2), shown, "a copied sheet has them too");

    let bytes = save(LISTS, "lists.xlsx", &d).unwrap();
    let back = import("lists.xlsx", &bytes).unwrap();
    assert_eq!(view(&back, 1).1, shown.1);
    // The plain copy of a conversation moves too, whatever the conversation part says.
    assert_eq!(view(&back, 1).0, shown.0);
    for c in [1, 3, 4, 5, 6] {
        assert_eq!(items(&back, 5, c), items(&d, 5, c), "column {c}");
    }
    for _ in 0..count {
        d.undo().unwrap();
    }
    assert_eq!(view(&d, 0), before);
}

fn sample() -> Doc {
    let mut d = Doc::blank().unwrap();
    for (r, c, v) in [(1, 1, "City"), (1, 2, "Sum"), (2, 1, "'001"), (2, 2, "=1/3"), (3, 1, "Pune"), (3, 2, "=2*3")] {
        d.set_input(0, r, c, v).unwrap();
    }
    d.set_style(at(0, 1, 1, 1, 2), "font.b", "true").unwrap();
    d
}

#[test]
fn values_paste_without_formulas_or_looks() {
    let mut d = sample();
    let text = d.copy(at(0, 1, 1, 3, 2), false).unwrap();
    d.paste_special(at(0, 5, 4, 5, 4), &text, "values").unwrap();
    assert_eq!(d.content(0, 6, 5).unwrap(), "0.333333333333333");
    assert_eq!(d.content(0, 7, 5).unwrap(), "6");
    assert_eq!(d.kind(0, 6, 4).unwrap(), "text");
    let bold = |d: &Doc, r, c| d.cells(at(0, r, c, r, c)).unwrap().first().is_some_and(|k| k.s["font"]["b"] == true);
    assert!(!bold(&d, 5, 4));
    d.undo().unwrap();
    assert_eq!(d.content(0, 7, 5).unwrap(), "");

    d.paste_special(at(0, 5, 4, 5, 4), &text, "swapped").unwrap();
    assert_eq!(d.content(0, 6, 6).unwrap(), "6");
    assert_eq!(d.content(0, 5, 6).unwrap(), "Pune");
    assert!(bold(&d, 5, 4) && bold(&d, 6, 4) && !bold(&d, 5, 5));
    d.undo().unwrap();
    for (r, c) in [(5, 4), (6, 4), (5, 6), (6, 6)] {
        assert_eq!(d.content(0, r, c).unwrap(), "", "{r},{c}");
        assert!(!bold(&d, r, c));
    }

    // One cell's look over a selection, or a whole column as far as there is anything.
    let one = d.copy(at(0, 1, 1, 1, 1), false).unwrap();
    d.paste_special(at(0, 2, 1, 3, 2), &one, "formats").unwrap();
    assert!(bold(&d, 3, 2));
    assert_eq!(d.content(0, 3, 2).unwrap(), "=2*3");
    d.paste_special(at(0, 1, 2, 1_048_576, 2), &one, "formats").unwrap();
    assert!(!bold(&d, 500, 2));
}

#[test]
fn special_paste_explains_itself() {
    let mut d = sample();
    assert!(d.paste_special(at(0, 5, 1, 5, 1), "from elsewhere", "formats").unwrap_err().contains("copied in Layers"));
    d.paste_special(at(0, 5, 1, 5, 1), "a\tb\r\n1\t2\r\n", "swapped").unwrap();
    assert_eq!(d.content(0, 5, 2).unwrap(), "1");
    assert_eq!(d.content(0, 6, 1).unwrap(), "b");
    let cut = d.copy(at(0, 1, 1, 1, 1), true).unwrap();
    assert!(d.paste_special(at(0, 9, 1, 9, 1), &cut, "values").unwrap_err().contains("cut"));
}

#[test]
fn a_filtered_column_says_what_it_shows() {
    let mut d = import("lists.xlsx", LISTS).unwrap();
    d.toggle_filter(at(0, 1, 1, 1, 1)).unwrap();
    d.set_column_filter(0, 1, vec!["Pune".into(), "Delhi".into()]).unwrap();
    let chips = |d: &Doc| d.layout(0).unwrap()["filter"]["chips"].clone();
    assert_eq!(chips(&d), json!([{ "col": 1, "title": "City", "values": ["Kochi"], "shown": 1, "of": 3 }]));
    edit(&mut d, json!({ "type": "structure", "sheet": 0, "op": "insertCols", "at": 1, "count": 1 }));
    assert_eq!(chips(&d)[0]["col"], 2);
    d.set_column_filter(0, 2, vec![]).unwrap();
    assert_eq!(chips(&d), json!([]));
}

#[test]
fn moved_cells_keep_exactly_what_they_hold() {
    let mut d = Doc::blank().unwrap();
    let typed = ["'001", "0.12345678901234567", "=A3+1", "TRUE", "#N/A", "two\nlines"];
    for (i, v) in typed.iter().enumerate() {
        d.set_input(0, 3, i as i32 + 2, v).unwrap();
    }
    d.set_input(0, 3, 1, "4").unwrap();
    let row = |d: &Doc, r: i32| -> Vec<_> {
        (2..=7)
            .map(|c| {
                let value = d.model.get_model().get_cell_value_by_index(0, r, c).unwrap();
                (d.content(0, r, c).unwrap(), d.kind(0, r, c).unwrap(), value)
            })
            .collect()
    };
    let before = row(&d, 3);
    assert_eq!(before[0].1, "text");
    for (op, at, r) in [("insertRows", 1, 4), ("deleteRows", 1, 3)] {
        d.structure(0, op, at, 1).unwrap();
        let mut now = row(&d, r);
        now[2].0 = now[2].0.replace(&format!("A{r}"), "A3");
        assert_eq!(now, before, "{op}");
    }
    for r in [4, 3] {
        d.undo().unwrap();
        let now = row(&d, r);
        assert_eq!((&now[0], &now[1]), (&before[0], &before[1]));
    }
    d.set_input(0, 9, 9, "'007").unwrap();
    d.undo().unwrap();
    assert_eq!(d.content(0, 9, 9).unwrap(), "");
    d.redo().unwrap();
    assert_eq!(d.content(0, 9, 9).unwrap(), "'007");
    edit(&mut d, json!({ "type": "clear", "range": at(0, 9, 9, 9, 9), "what": "contents" }));
    assert_eq!(d.content(0, 9, 9).unwrap(), "");
    d.structure(0, "insertCols", 1, 1).unwrap();
    assert_eq!(d.content(0, 3, 3).unwrap(), "'001");
    assert_eq!(d.kind(0, 3, 3).unwrap(), "text");
}

#[test]
fn text_codes_fill_as_text() {
    for typed in ["'001", "'1-2"] {
        let mut d = Doc::blank().unwrap();
        d.set_input(0, 1, 1, typed).unwrap();
        d.fill(at(0, 1, 1, 1, 1), 3, 1).unwrap();
        d.fill(at(0, 1, 1, 1, 1), 1, 3).unwrap();
        for (r, c) in [(3, 1), (1, 3)] {
            assert_eq!((d.content(0, r, c).unwrap().as_str(), d.kind(0, r, c).unwrap()), (typed, "text"));
        }
    }
    let mut d = import("lists.xlsx", LISTS).unwrap();
    d.fill(at(1, 1, 2, 1, 2), 5, 2).unwrap();
    assert_eq!(d.kind(1, 5, 2).unwrap(), "text");
    // A copied text does too, and numbers still count on.
    d.set_input(1, 1, 6, "1").unwrap();
    d.set_input(1, 2, 6, "2").unwrap();
    d.fill(at(1, 1, 6, 2, 6), 4, 6).unwrap();
    assert_eq!(d.content(1, 4, 6).unwrap(), "4");
}

#[test]
fn pasted_formatting_leaves_what_a_cell_holds() {
    let mut d = Doc::blank().unwrap();
    for (c, v) in [(1, "'001"), (2, "5"), (3, "Kochi"), (4, "'007")] {
        d.set_input(0, 1, c, v).unwrap();
    }
    let code = d.copy(at(0, 1, 1, 1, 1), false).unwrap();
    d.paste_special(at(0, 1, 2, 1, 2), &code, "formats").unwrap();
    assert_eq!((d.content(0, 1, 2).unwrap().as_str(), d.kind(0, 1, 2).unwrap()), ("5", "number"));
    let plain = d.copy(at(0, 1, 3, 1, 3), false).unwrap();
    d.paste_special(at(0, 1, 4, 1, 4), &plain, "formats").unwrap();
    assert_eq!((d.content(0, 1, 4).unwrap().as_str(), d.kind(0, 1, 4).unwrap()), ("'007", "text"));
    let row = d.copy(at(0, 1, 1, 1, 2), false).unwrap();
    d.paste_special(at(0, 3, 1, 3, 1), &row, "swapped").unwrap();
    assert_eq!((d.content(0, 3, 1).unwrap().as_str(), d.content(0, 4, 1).unwrap().as_str()), ("'001", "5"));
}

#[test]
fn a_list_that_cannot_be_moved_does_not_take_the_others_with_it() {
    let mut d = import("lists.xlsx", LISTS).unwrap();
    let mut extra: Vec<Extra> = d.extra().to_vec();
    extra[0].checks[0].a = "\"open 'x!A1".into();
    d.set_extra(extra);
    d.structure(0, "insertRows", 1, 1).unwrap();
    assert!(view(&d, 0).1.as_array().unwrap().len() >= 4);
}

#[test]
fn positions_hold_across_a_save_in_between() {
    let mut d = import("lists.xlsx", LISTS).unwrap();
    d.structure(0, "insertRows", 2, 1).unwrap();
    let _ = save(LISTS, "lists.xlsx", &d).unwrap();
    d.structure(0, "insertRows", 2, 3).unwrap();
    let shown = view(&d, 0);
    assert_eq!(shown.0[0]["r"], 7);
    let bytes = save(LISTS, "lists.xlsx", &d).unwrap();
    let back = import("lists.xlsx", &bytes).unwrap();
    assert_eq!(view(&back, 0), shown);
}
