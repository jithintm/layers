use super::*;

fn doc(rows: &[(i32, &[&str])]) -> Doc {
    let mut doc = Doc::blank().unwrap();
    let cells: Vec<(i32, i32, String)> = rows
        .iter()
        .flat_map(|(r, row)| {
            (1..)
                .zip(*row)
                .filter(|(_, v)| !v.is_empty())
                .map(|(c, v)| (*r, c, v.to_string()))
        })
        .collect();
    doc.set_inputs(0, &cells).unwrap();
    doc
}

/// Laid out like a broker's report: a title, a blank row, a table and a total, twice.
fn report() -> Doc {
    doc(&[
        (1, &["Equity"]),
        (3, &["Fund", "Kind", "Gain", "Sold"]),
        (4, &["A", "Small", "100", "2026-01-05"]),
        (5, &["B", "Large", "50", "2026-01-20"]),
        (6, &["C", "Small", "-10", "2026-02-01"]),
        (7, &["Total", "", "140", ""]),
        (9, &["Debt"]),
        (10, &["Kind", "Fund", "gain", "Sold"]),
        (11, &["Large", "D", "5", "2026-02-03"]),
        (12, &["Small", "E", "7", "2027-02-03"]),
    ])
}

fn query(group: &str, op: &str, column: Option<&str>) -> Query {
    Query {
        group_by: vec![group.into()],
        measures: vec![Measure {
            op: op.into(),
            column: column.map(String::from),
        }],
        conditions: Vec::new(),
        limit: 100,
        period: None,
        visible_only: true,
    }
}

fn sources(doc: &Doc) -> Vec<Source> {
    tables(doc)
        .unwrap()
        .into_iter()
        .map(|t| Source {
            range: t.range,
            name: t.name,
        })
        .collect()
}

#[test]
fn finds_tables_with_their_titles_and_without_totals() {
    let found = tables(&report()).unwrap();
    let brief: Vec<_> = found
        .iter()
        .map(|t| (t.name.as_str(), t.range.r0, t.range.r1, t.rows))
        .collect();
    assert_eq!(brief, [("Equity", 3, 6, 3), ("Debt", 10, 12, 2)]);
    let kinds: Vec<_> = found[0].columns.iter().map(|c| c.kind).collect();
    assert_eq!(kinds, ["text", "text", "number", "date"]);
}

#[test]
fn adds_up_several_tables_by_header_name() {
    let doc = report();
    let out = aggregate(&doc, &sources(&doc), &query("Kind", "sum", Some("Gain"))).unwrap();
    assert_eq!(out["rowsMatched"], 5);
    assert_eq!(
        out["result"][0],
        json!({ "Kind": "Large", "sum(Gain)": 55 })
    );
    assert_eq!(
        out["result"][1],
        json!({ "Kind": "Small", "sum(Gain)": 97 })
    );
}

#[test]
fn compares_tables_and_groups_dates() {
    let doc = report();
    let all = sources(&doc);
    let out = aggregate(&doc, &all, &query(TABLE_NAME, "count", None)).unwrap();
    assert_eq!(out["result"][0], json!({ TABLE_NAME: "Debt", "count": 2 }));
    let mut by_month = query("Sold", "count", None);
    by_month.period = Some("month".into());
    let out = aggregate(&doc, &all, &by_month).unwrap();
    let months: Vec<_> = out["result"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| (r["Sold"].as_str().unwrap(), r["count"].as_u64().unwrap()))
        .collect();
    assert_eq!(months, [("2026-01", 2), ("2026-02", 2), ("2027-02", 1)]);
}

#[test]
fn a_column_missing_from_one_table_is_an_error() {
    let doc = doc(&[
        (1, &["Item", "Cost"]),
        (2, &["x", "1"]),
        (4, &["Item", "Price"]),
        (5, &["x", "1"]),
    ]);
    assert!(aggregate(&doc, &sources(&doc), &query("Item", "sum", Some("Cost"))).is_err());
}

#[test]
fn a_summary_sheet_is_one_undo_step() {
    let mut doc = report();
    let rows = vec![
        vec!["'Month".into(), "'Sum".into()],
        vec!["'2026-01".into(), "150".into()],
    ];
    doc.add_table("Summary", &rows).unwrap();
    assert_eq!(shown(&doc, 1, 2, 1).unwrap(), "2026-01");
    assert_eq!(raw(&doc, 1, 2, 2).unwrap(), 150);
    doc.undo().unwrap();
    assert_eq!(doc.sheets().len(), 1);
}
