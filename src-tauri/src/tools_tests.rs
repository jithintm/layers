use crate::doc::{Doc, Edit, Range};
use crate::tools::{amount, date, Conversion};

fn doc(rows: &[&[&str]]) -> Doc {
    let mut d = Doc::blank().unwrap();
    let cells: Vec<(i32, i32, String)> = (1..)
        .zip(rows)
        .flat_map(|(r, row)| (1..).zip(*row).map(move |(c, v)| (r, c, v.to_string())))
        .filter(|k| !k.2.is_empty())
        .collect();
    d.set_inputs(0, &cells).unwrap();
    d
}
fn at(sheet: u32, r0: i32, c0: i32, r1: i32, c1: i32) -> Range {
    Range { sheet, r0, c0, r1, c1 }
}
fn text(d: &Doc, r: i32, c: i32) -> String {
    d.model.get_formatted_cell_value(0, r, c).unwrap()
}

#[test]
fn jumps_stop_at_the_edges_of_blocks() {
    let mut d = doc(&[&["a", "b", "", "c"], &["1", "", "", "2"], &["3"], &[], &["4"], &["5"]]);
    assert_eq!(d.edge(0, 1, 1, 1, 0).unwrap(), (3, 1));
    assert_eq!(d.edge(0, 3, 1, 1, 0).unwrap(), (5, 1));
    assert_eq!(d.edge(0, 6, 1, 1, 0).unwrap(), (1_048_576, 1));
    assert_eq!(d.edge(0, 1_048_576, 1, -1, 0).unwrap(), (6, 1));
    assert_eq!(d.edge(0, 1, 1, 0, 1).unwrap(), (1, 2));
    assert_eq!(d.edge(0, 1, 2, 0, 1).unwrap(), (1, 4));
    assert_eq!(d.edge(0, 1, 4, 0, 1).unwrap(), (1, 16_384));
    assert_eq!(d.edge(0, 1, 1, -1, 0).unwrap(), (1, 1));
    // Rows a filter hides are not stopped on.
    d.toggle_filter(at(0, 1, 1, 3, 1)).unwrap();
    d.set_column_filter(0, 1, vec!["3".into()]).unwrap();
    assert_eq!(d.edge(0, 1, 1, 1, 0).unwrap(), (2, 1));
}

#[test]
fn the_address_box_takes_ranges_sheets_and_names() {
    let mut d = doc(&[&["a"]]);
    d.add_sheet("My 'own' sheet").unwrap();
    let got = |d: &Doc, t: &str| d.place(0, t).map(|k| (k.sheet, k.r0, k.c0, k.r1, k.c1));
    assert_eq!(got(&d, " b4:d9 "), Ok((0, 4, 2, 9, 4)));
    assert_eq!(got(&d, "$D$9:B4"), Ok((0, 4, 2, 9, 4)));
    assert_eq!(got(&d, "C:C"), Ok((0, 1, 3, 1_048_576, 3)));
    assert_eq!(got(&d, "'My ''own'' sheet'!B2"), Ok((1, 2, 2, 2, 2)));
    assert_eq!(got(&d, "my 'own' sheet"), Ok((1, 1, 1, 1, 1)));
    assert!(got(&d, "XYZ99999999").is_err());
    assert!(got(&d, "nowhere").unwrap_err().contains("nowhere"));
}

#[test]
fn finds_and_replaces_across_sheets_in_one_step() {
    let mut d = doc(&[&["Pen", "PENCIL", "1200"], &["=\"pen\"", "'007 pen"]]);
    d.set_style(at(0, 1, 3, 1, 3), "num_fmt", "#,##0").unwrap();
    d.add_sheet("Two").unwrap();
    d.set_input(1, 5, 5, "open").unwrap();
    assert_eq!(d.find_all("pen", None).unwrap().cells, [(0, 1, 1), (0, 1, 2), (0, 2, 1), (0, 2, 2), (1, 5, 5)]);
    assert_eq!(d.find_all("pen", Some(0)).unwrap().total, 4);
    assert_eq!(d.find_all("1,2", None).unwrap().total, 1);
    assert_eq!(d.replace("pen", "Cup", None, None).unwrap(), 4);
    assert_eq!((text(&d, 1, 2).as_str(), text(&d, 2, 2).as_str()), ("CupCIL", "007 Cup"));
    assert_eq!(text(&d, 2, 1), "pen", "formulas stay");
    d.undo().unwrap();
    assert_eq!(d.find_all("pen", None).unwrap().total, 5);
    assert_eq!(d.replace("pen", "x", None, Some((0, 1, 1))).unwrap(), 1);
    assert_eq!(text(&d, 1, 1), "x");
    // Letters whose lower case is longer must not upset the count.
    let mut d = doc(&[&["İstanbul to İzmir"]]);
    assert_eq!(d.replace("to", "–", None, None).unwrap(), 1);
    assert_eq!(text(&d, 1, 1), "İstanbul – İzmir");
}

#[test]
fn auto_sum_guesses_the_range() {
    let mut d = doc(&[&["Item", "Qty", "Price"], &["a", "1", "10"], &["b", "2", "20"], &["c", "3", "30"]]);
    let one = |d: &Doc, r, c| d.auto_sum(at(0, r, c, r, c), "sum").unwrap()[0].3.clone();
    assert_eq!(one(&d, 5, 2), "=SUM(B2:B4)");
    assert_eq!(one(&d, 2, 4), "=SUM(B2:C2)");
    assert_eq!(one(&d, 9, 9), "=SUM()");
    let many = d.auto_sum(at(0, 1, 1, 4, 3), "sum").unwrap();
    assert_eq!(many, [(0, 5, 2, "=SUM(B1:B4)".into()), (0, 5, 3, "=SUM(C1:C4)".into())]);
    assert_eq!(d.auto_sum(at(0, 2, 2, 2, 3), "sum").unwrap()[0], (0, 2, 4, "=SUM(B2:C2)".into()));
    d.apply(Edit::Inputs { cells: many }).unwrap();
    assert_eq!(text(&d, 5, 3), "60");
    assert!(d.auto_sum(at(0, 2, 2, 4, 3), "sum").unwrap_err().contains("not empty"));
    d.undo().unwrap();
    assert_eq!(text(&d, 5, 3), "");
}

#[test]
fn a_column_is_summed_up() {
    let d = doc(&[&["Shop", "Sales"], &["Pune", "10"], &["pune", "30"], &["Delhi", ""], &["Goa", "20"]]);
    let v = d.column_summary(0, 3, 2).unwrap();
    assert_eq!((v["name"].as_str(), v["sum"].as_f64(), v["average"].as_f64()), (Some("Sales"), Some(60.0), Some(20.0)));
    assert_eq!((v["blanks"].as_u64(), v["min"].as_str(), v["max"].as_str()), (Some(1), Some("10"), Some("30")));
    let v = d.column_summary(0, 1, 1).unwrap();
    assert_eq!((v["kind"].as_str(), v["distinct"].as_u64(), v["repeated"].as_u64()), (Some("text"), Some(3), Some(1)));
    assert_eq!(v["top"][0]["count"], 2);
}

#[test]
fn reads_dates_and_amounts_and_nothing_else() {
    let day = |t: &str| date(t, true).map(|d| d.0);
    assert_eq!(day("05-Jan-2025"), Some(45662.0));
    for same in ["5/1/2025", "2025-01-05", "Jan 5, 2025", "5 January 2025", "05.01.25", "5th Jan 2025"] {
        assert_eq!(day(same), Some(45662.0), "{same}");
    }
    assert_eq!(date("1/5/2025", false).unwrap().0, 45662.0);
    assert_eq!(day("2025-01-05T12:00:00Z"), Some(45662.5));
    assert_eq!(day("5/1/2025 6:00 pm"), Some(45662.75));
    for not in ["31/2/2025", "1.2.3", "10-20-30-40", "Mayor 5 2025", "12:30", "abc", "1/2"] {
        assert_eq!(day(not), None, "{not}");
    }
    let n = |t: &str| amount(t).map(|k| k.0);
    assert_eq!(n("1,23,456.50"), Some(123456.5));
    assert_eq!(n("₹ 1,200"), Some(1200.0));
    assert_eq!(n("(1,200)"), Some(-1200.0));
    assert_eq!(n("12.5%"), Some(0.125));
    assert_eq!(n("-$5"), Some(-5.0));
    for not in ["007", "1,2", "12a", "", "1234567890123456", "1-2", "A1"] {
        assert_eq!(n(not), None, "{not}");
    }
}

#[test]
fn text_becomes_dates_in_one_step() {
    let mut d = doc(&[&["Date", "Amount"], &["'13/01/2025", "'1,200.50"], &["'02/03/2025", "'300"], &["'soon", "'x"]]);
    let plan = d.conversion(at(0, 2, 1, 4, 1), None).unwrap();
    assert_eq!((plan.kind, plan.order, plan.ambiguous, plan.found, plan.text), ("date", Some("dmy"), false, 2, 3));
    assert_eq!(plan.view()["samples"][0][1], "13 Jan 2025");
    d.convert(at(0, 2, 2, 4, 2), None).unwrap();
    assert_eq!(d.kind(0, 2, 2).unwrap(), "number");
    assert_eq!(text(&d, 2, 2), "1,200.50");
    d.undo().unwrap();
    assert_eq!(d.kind(0, 2, 2).unwrap(), "text");
    d.convert(at(0, 3, 1, 3, 1), Some("dmy")).unwrap();
    assert_eq!(text(&d, 3, 1), "02/03/2025");
    assert_eq!(crate::query::raw(&d, 0, 3, 1).unwrap(), 45718);

    let unsure = Conversion::new(vec![(1, 1, "1/2/2025".into()), (2, 1, "3/4/2025".into())], None);
    assert!(unsure.ambiguous);
}

#[test]
fn every_function_the_help_describes_exists() {
    let list: std::collections::BTreeMap<String, Vec<String>> =
        serde_json::from_str(include_str!("../../src/functions.json")).unwrap();
    let mut d = doc(&[&["1", "2"]]);
    let mut unknown = Vec::new();
    for name in list.keys() {
        d.set_input(0, 5, 5, &format!("={name}(A1)")).unwrap();
        if text(&d, 5, 5) == "#NAME?" {
            unknown.push(name);
        }
    }
    assert!(unknown.is_empty(), "{unknown:?}");
}
