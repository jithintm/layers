//! Saves by changing only the edited parts of the original file, so charts, images, comments and
//! everything else Layers does not draw stay exactly as they were.
//!
//! The original is read again and given the same shape changes (rows, columns, sheets). What still
//! differs from the open workbook is what the user changed, and becomes a patch. The patched file
//! is then read back and must match the open workbook, or nothing is written.
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::panic::{catch_unwind, AssertUnwindSafe};

use ironcalc_base::expressions::parser::stringify::{
    to_excel_array_formula_string, to_excel_string,
};
use ironcalc_base::expressions::types::CellReferenceRC;
use ironcalc_base::types::{
    Cell, Color, FormulaValue, SheetState, SpillValue, Style, Theme, Worksheet,
};
use ironcalc_base::number_format::get_num_fmt;
use ironcalc_base::Model;
use serde_json::{json, Map, Value};
use xlsx_patch::package::PartStore;

use crate::doc::{Doc, Op, Res, MAX_COL};
use crate::files;

/// What one cell holds, as the file spells it.
#[derive(Clone, Debug, PartialEq)]
enum Content {
    Empty,
    Value(Value),
    Formula(String, Option<Value>),
    /// A formula that fills a range.
    Array(String, Option<Value>),
    /// A value that such a formula put here.
    Spill(Value),
}

fn number(n: f64) -> Value {
    json!({ "t": "n", "n": n })
}
fn text(s: &str) -> Value {
    json!({ "t": "s", "s": s })
}
fn boolean(b: bool) -> Value {
    json!({ "t": "b", "b": b })
}
fn error(e: impl ToString) -> Value {
    json!({ "t": "e", "e": e.to_string() })
}

fn content(model: &Model, sheet: usize, row: i32, column: i32, cell: &Cell) -> Content {
    let formula = |f: i32, array: bool| {
        let at = CellReferenceRC {
            sheet: model.workbook.worksheets[sheet].name.clone(),
            row,
            column,
        };
        let node = &model.parsed_formulas[sheet][f as usize].0;
        if array {
            to_excel_array_formula_string(node, &at)
        } else {
            to_excel_string(node, &at)
        }
    };
    let result = |v: &FormulaValue| match v {
        FormulaValue::Unevaluated => None,
        FormulaValue::Boolean(b) => Some(boolean(*b)),
        FormulaValue::Number(n) => Some(number(*n)),
        FormulaValue::Text(s) => Some(text(s)),
        FormulaValue::Error { ei, .. } => Some(error(ei)),
    };
    match cell {
        Cell::EmptyCell { .. } => Content::Empty,
        Cell::BooleanCell { v, .. } => Content::Value(boolean(*v)),
        Cell::NumberCell { v, .. } => Content::Value(number(*v)),
        Cell::ErrorCell { ei, .. } => Content::Value(error(ei)),
        Cell::SharedString { si, .. } => Content::Value(text(
            model
                .workbook
                .shared_strings
                .get(*si as usize)
                .map_or("", String::as_str),
        )),
        Cell::CellFormula { f, v, .. } => Content::Formula(formula(*f, false), result(v)),
        Cell::ArrayFormula { f, v, .. } => Content::Array(formula(*f, true), result(v)),
        Cell::SpillCell { v, .. } => Content::Spill(match v {
            SpillValue::Boolean(b) => boolean(*b),
            SpillValue::Number(n) => number(*n),
            SpillValue::Text(s) => text(s),
            SpillValue::Error(e) => error(e),
        }),
    }
}

/// A format with its theme colours worked out, ready to compare.
fn look(style: &Style, theme: &Theme) -> Value {
    let color = |c: &Color| json!(c.to_rgb(theme).to_uppercase());
    // Automatic text is black.
    let mut ink = style.font.color.to_rgb(theme).to_uppercase();
    if ink.is_empty() {
        ink = "#000000".into();
    }
    let side = |b: &Option<ironcalc_base::types::BorderItem>| match b {
        Some(b) => json!({ "style": border_name(&b.style), "color": color(&b.color) }),
        None => Value::Null,
    };
    let align = serde_json::to_value(&style.alignment).unwrap_or_default();
    json!({
        "numberFormat": style.num_fmt.to_lowercase(),
        "bold": style.font.b,
        "italic": style.font.i,
        "underline": style.font.u,
        "strike": style.font.strike,
        "fontSize": style.font.sz,
        "fontFamily": style.font.name,
        "fontColor": ink,
        "backgroundColor": color(&style.fill.color),
        "horizontalAlign": align["horizontal"].as_str().unwrap_or("general"),
        "verticalAlign": align["vertical"].as_str().unwrap_or("bottom"),
        "wrapText": align["wrap_text"].as_bool().unwrap_or(false),
        "borders": {
            "left": side(&style.border.left),
            "right": side(&style.border.right),
            "top": side(&style.border.top),
            "bottom": side(&style.border.bottom),
        },
    })
}

fn border_name(style: &ironcalc_base::types::BorderStyle) -> String {
    serde_json::to_value(style)
        .ok()
        .and_then(|v| v.as_str().map(String::from))
        .map(|s| match s.as_str() {
            "slantdashdot" => "slantDashDot".into(),
            "mediumdashed" => "mediumDashed".into(),
            "mediumdashdotdot" => "mediumDashDotDot".into(),
            "mediumdashdot" => "mediumDashDot".into(),
            _ => s,
        })
        .unwrap_or_default()
}

/// The parts of a format that changed, as a style patch without its place.
fn style_change(old: &Value, new: &Value) -> Res<Map<String, Value>> {
    let mut out = Map::new();
    for (key, value) in new.as_object().into_iter().flatten() {
        if old[key] == *value {
            continue;
        }
        let blank = value.as_str() == Some("");
        match key.as_str() {
            "borders" => {
                let mut sides = Map::new();
                for (side, line) in value.as_object().into_iter().flatten() {
                    if old[key][side] != *line {
                        let mut line = line.clone();
                        if line["color"] == "" {
                            line.as_object_mut().map(|l| l.remove("color"));
                        }
                        sides.insert(side.clone(), line);
                    }
                }
                out.insert(key.clone(), Value::Object(sides));
            }
            "backgroundColor" if blank => {
                out.insert(key.clone(), Value::Null);
            }
            _ => {
                out.insert(key.clone(), value.clone());
            }
        }
    }
    Ok(out)
}

/// Works out style differences, once for each pair of formats.
struct Looks<'a> {
    old: &'a Model<'a>,
    new: &'a Model<'a>,
    seen: HashMap<(i32, i32), Option<Map<String, Value>>>,
}

impl Looks<'_> {
    fn of(model: &Model, index: i32) -> Res<Value> {
        let styles = &model.workbook.styles;
        let missing = "a format is missing";
        let xf = styles.cell_xfs.get(index as usize).ok_or(missing)?;
        let font = styles.fonts.get(xf.font_id as usize).ok_or(missing)?;
        let fill = styles.fills.get(xf.fill_id as usize).ok_or(missing)?;
        let border = styles.borders.get(xf.border_id as usize).ok_or(missing)?;
        let style = Style {
            alignment: xf.alignment.clone(),
            num_fmt: get_num_fmt(xf.num_fmt_id, &styles.num_fmts),
            fill: fill.clone(),
            font: font.clone(),
            border: border.clone(),
            quote_prefix: xf.quote_prefix,
        };
        Ok(look(&style, &model.workbook.theme))
    }

    fn change(&mut self, old: i32, new: i32) -> Res<Option<Map<String, Value>>> {
        if let Some(known) = self.seen.get(&(old, new)) {
            return Ok(known.clone());
        }
        let change = style_change(&Self::of(self.old, old)?, &Self::of(self.new, new)?)?;
        let change = (!change.is_empty()).then_some(change);
        self.seen.insert((old, new), change.clone());
        Ok(change)
    }
}

type Cells = BTreeMap<(i32, i32), (Content, i32)>;

fn cells(model: &Model, sheet: usize) -> Cells {
    model.workbook.worksheets[sheet]
        .sheet_data
        .cells()
        .map(|(r, c, cell)| {
            let style = cell.get_style();
            ((r, c), (content(model, sheet, r, c, &cell), style))
        })
        .collect()
}

/// The format an empty cell shows: its row's, or else its column's.
fn default_style(ws: &Worksheet, r: i32, c: i32) -> i32 {
    ws.get_style(r, c)
}

fn placed(mut style: Map<String, Value>, r: i32, c: i32) -> Value {
    style.insert("r".into(), json!(r));
    style.insert("c".into(), json!(c));
    Value::Object(style)
}

/// Each column's width, hidden state and format, where they are set.
fn columns(ws: &Worksheet) -> BTreeMap<i32, (f64, bool, bool, i32)> {
    let mut out = BTreeMap::new();
    for col in &ws.cols {
        for c in col.min..=col.max.min(MAX_COL) {
            out.insert(
                c,
                (
                    col.width,
                    col.custom_width,
                    col.hidden,
                    col.style.unwrap_or(0),
                ),
            );
        }
    }
    out
}

fn merges(ws: &Worksheet) -> BTreeSet<String> {
    let cell = |r: i32, c: i32| crate::tools::cell_name(r, c);
    ws.merged_cells
        .iter()
        .map(|m| {
            format!(
                "{}:{}",
                cell(m.row, m.column),
                cell(m.last_row(), m.last_column())
            )
        })
        .collect()
}

fn sheet_patch(
    old: Option<usize>,
    before: &Model,
    sheet: usize,
    now: &Model,
    looks: &mut Looks,
) -> Res<Value> {
    let ws = &now.workbook.worksheets[sheet];
    let empty = Model::new_empty("x", "en", "UTC", "en")?.workbook.worksheets[0].clone();
    let was = old.map_or(&empty, |i| &before.workbook.worksheets[i]);
    let old_cells = old.map(|i| cells(before, i)).unwrap_or_default();
    let new_cells = cells(now, sheet);

    let mut changed = Vec::new();
    let mut styles = Vec::new();
    let places: BTreeSet<&(i32, i32)> = old_cells.keys().chain(new_cells.keys()).collect();
    for &&(r, c) in &places {
        let none = Content::Empty;
        let (a, b) = (old_cells.get(&(r, c)), new_cells.get(&(r, c)));
        let (x, y) = (a.map_or(&none, |k| &k.0), b.map_or(&none, |k| &k.0));
        if x != y {
            let mut cell = json!({ "r": r - 1, "c": c - 1 });
            let mut formula = |f: &str, v: &Option<Value>, plain: bool| {
                cell["f"] = json!(f);
                cell["plain"] = json!(plain);
                if let Some(v) = v {
                    cell["v"] = v.clone();
                }
            };
            match (x, y) {
                (Content::Formula(f, _), Content::Formula(g, Some(v)))
                | (Content::Array(f, _), Content::Array(g, Some(v)))
                    if f == g =>
                {
                    cell["cache"] = v.clone();
                }
                (_, Content::Formula(f, v)) => formula(f, v, true),
                (_, Content::Array(f, v)) => formula(f, v, false),
                (_, Content::Value(v)) => cell["v"] = v.clone(),
                // The formula that fills this range writes it again when the file is opened.
                (Content::Empty, Content::Spill(_)) => continue,
                (_, Content::Spill(v)) => cell["v"] = v.clone(),
                (Content::Empty, Content::Empty) => continue,
                (_, Content::Empty) => cell["clear"] = json!(true),
            }
            changed.push(cell);
        }
        let old_style = a.map_or_else(|| default_style(was, r, c), |k| k.1);
        let new_style = b.map_or_else(|| default_style(ws, r, c), |k| k.1);
        if let Some(change) = looks.change(old_style, new_style)? {
            styles.push(placed(change, r - 1, c - 1));
        }
    }

    let mut patch = json!({ "name": ws.name, "cells": changed, "styles": styles });

    let (old_cols, new_cols) = (columns(was), columns(ws));
    let (mut widths, mut hidden, mut col_styles) = (Vec::new(), Vec::new(), Vec::new());
    let all: BTreeSet<&i32> = old_cols.keys().chain(new_cols.keys()).collect();
    for &&c in &all {
        let standard = (0.0, false, false, 0);
        let a = old_cols.get(&c).unwrap_or(&standard);
        let b = new_cols.get(&c).unwrap_or(&standard);
        if b.1 && (a.0 != b.0 || !a.1) {
            widths.push(json!({ "c": c - 1, "chars": b.0 }));
        }
        if a.2 != b.2 {
            hidden.push(json!({ "c": c - 1, "hidden": b.2 }));
        }
        if let Some(change) = looks.change(a.3, b.3)? {
            col_styles.push(placed(change, 0, c - 1));
        }
    }
    patch["colWidths"] = json!(widths);
    patch["hiddenCols"] = json!(hidden);
    patch["colStyles"] = json!(col_styles);

    let row = |ws: &Worksheet| -> BTreeMap<i32, (f64, bool, bool, i32)> {
        ws.rows
            .iter()
            .map(|k| {
                let style = if k.custom_format { k.s } else { 0 };
                (k.r, (k.height, k.custom_height, k.hidden, style))
            })
            .collect()
    };
    let (old_rows, new_rows) = (row(was), row(ws));
    let (mut heights, mut hidden, mut row_styles) = (Vec::new(), Vec::new(), Vec::new());
    let all: BTreeSet<&i32> = old_rows.keys().chain(new_rows.keys()).collect();
    for &&r in &all {
        let standard = (0.0, false, false, 0);
        let a = old_rows.get(&r).unwrap_or(&standard);
        let b = new_rows.get(&r).unwrap_or(&standard);
        if b.1 && (a.0 != b.0 || !a.1) {
            heights.push(json!({ "r": r - 1, "pts": b.0 }));
        }
        if a.2 != b.2 {
            hidden.push(json!({ "r": r - 1, "hidden": b.2 }));
        }
        if let Some(change) = looks.change(a.3, b.3)? {
            row_styles.push(placed(change, r - 1, 0));
        }
    }
    patch["rowHeights"] = json!(heights);
    patch["hiddenRows"] = json!(hidden);
    patch["rowStyles"] = json!(row_styles);

    let (a, b) = (merges(was), merges(ws));
    let undone = a
        .difference(&b)
        .map(|m| json!({ "range": m, "merge": false }));
    let done = b
        .difference(&a)
        .map(|m| json!({ "range": m, "merge": true }));
    patch["merges"] = undone.chain(done).collect();
    if (was.frozen_rows, was.frozen_columns) != (ws.frozen_rows, ws.frozen_columns) {
        patch["freeze"] = json!({ "rows": ws.frozen_rows, "cols": ws.frozen_columns });
    }
    if was.conditional_formatting != ws.conditional_formatting {
        let (rules, ext) = ironcalc::export::conditional_formatting_xml(ws);
        patch["conditionalFormatting"] = json!({ "rules": rules, "ext": ext });
    }
    Ok(patch)
}

/// Repeats the shape changes on the original. Returns, for every sheet there is now, where it was
/// in the original (nothing for a new one), and the row and column changes with those sheets.
pub(crate) type Moves = Vec<(usize, String, i32, i32)>;
fn replay(base: &mut Doc, log: &[Op]) -> Res<(Vec<Option<usize>>, Moves)> {
    let count = base.sheets().len();
    for op in log {
        match op {
            Op::Cells {
                sheet,
                op,
                at,
                count,
            } => base.structure(*sheet, op, *at, *count)?,
            Op::Sheet { op, sheet, name } => base.sheet_op(op, *sheet, name)?,
        }
    }
    trace(count, log)
}

/// The same for a file with `count` sheets, without changing anything.
pub(crate) fn trace(count: usize, log: &[Op]) -> Res<(Vec<Option<usize>>, Moves)> {
    let mut origin: Vec<Option<usize>> = (0..count).map(Some).collect();
    let mut moves = Vec::new();
    for op in log {
        match op {
            Op::Cells {
                sheet,
                op,
                at,
                count,
            } => {
                if let Some(Some(first)) = origin.get(*sheet as usize) {
                    moves.push((*first, op.clone(), *at, *count));
                }
            }
            Op::Sheet { op, sheet, name } => {
                let at = *sheet as usize;
                let known = at < origin.len();
                match op.as_str() {
                    "add" => origin.push(None),
                    "duplicate" if known => origin.insert(at + 1, None),
                    "delete" if known => {
                        origin.remove(at);
                    }
                    "move" if known => {
                        let moved = origin.remove(at);
                        let to = name.parse::<usize>().map_err(|_| "Not a position.")?;
                        origin.insert(to.min(origin.len()), moved);
                    }
                    _ => {}
                }
            }
        }
    }
    Ok((origin, moves))
}

fn sheet_ops(
    names: &[String],
    origin: &[Option<usize>],
    old: &Model,
    now: &Model,
) -> Vec<Value> {
    let sheets = &now.workbook.worksheets;
    let mut ops = Vec::new();
    for (i, name) in names.iter().enumerate() {
        if !origin.contains(&Some(i)) {
            ops.push(json!({ "op": "delete", "name": name }));
        }
    }
    let renamed: Vec<(usize, &String, &String)> = origin
        .iter()
        .zip(sheets)
        .filter_map(|(o, ws)| o.map(|i| (i, &names[i], &ws.name)))
        .filter(|(_, from, to)| from != to)
        .collect();
    // By way of a spare name, in case two sheets swapped theirs.
    let swapped = renamed
        .iter()
        .any(|(_, _, to)| names.iter().any(|n| n.eq_ignore_ascii_case(to)));
    for (i, from, to) in &renamed {
        let spare = format!("layers~{i}");
        let first = if swapped { &spare } else { *to };
        ops.push(json!({ "op": "rename", "oldName": from, "newName": first }));
    }
    if swapped {
        for (i, _, to) in &renamed {
            ops.push(json!({ "op": "rename", "oldName": format!("layers~{i}"), "newName": to }));
        }
    }
    let theme = &now.workbook.theme;
    for (o, ws) in origin.iter().zip(sheets) {
        let color = ws.color.to_rgb(theme);
        let color = (!color.is_empty()).then_some(color);
        let hidden = ws.state != SheetState::Visible;
        let (was_color, was_hidden) = match o {
            Some(i) => {
                let old_ws = &old.workbook.worksheets[*i];
                let was = old_ws.color.to_rgb(&old.workbook.theme);
                (
                    (!was.is_empty()).then_some(was),
                    old_ws.state != SheetState::Visible,
                )
            }
            None => {
                ops.push(json!({ "op": "create", "name": ws.name, "tabColor": color }));
                (color.clone(), false)
            }
        };
        if was_color != color {
            ops.push(json!({ "op": "setTabColor", "name": ws.name, "color": color }));
        }
        if was_hidden != hidden {
            ops.push(json!({ "op": "setVisibility", "name": ws.name, "hidden": hidden }));
        }
    }
    let kept: Vec<usize> = origin.iter().flatten().copied().collect();
    let new_last = origin
        .iter()
        .skip_while(|o| o.is_some())
        .all(Option::is_none);
    if !new_last || kept.windows(2).any(|w| w[0] > w[1]) {
        let order: Vec<&String> = sheets.iter().map(|ws| &ws.name).collect();
        ops.push(json!({ "op": "reorder", "names": order }));
    }
    ops
}

/// Finds a difference a reader of the file would see.
fn difference(want: &Model, got: &Model) -> Res<Option<String>> {
    let (a, b) = (&want.workbook, &got.workbook);
    if a.worksheets.len() != b.worksheets.len() {
        return Ok(Some("number of sheets".into()));
    }
    let mut names: Vec<_> = want.get_defined_name_list();
    let mut other: Vec<_> = got.get_defined_name_list();
    names.sort();
    other.sort();
    if names != other {
        return Ok(Some(format!("defined names {names:?} {other:?}")));
    }
    let mut looks = Looks {
        old: want,
        new: got,
        seen: HashMap::new(),
    };
    for (i, (x, y)) in a.worksheets.iter().zip(&b.worksheets).enumerate() {
        let at = |what: &str| Ok(Some(format!("{what} on {}", x.name)));
        if x.name != y.name {
            return at("sheet order");
        }
        if x.state != y.state || x.color.to_rgb(&a.theme) != y.color.to_rgb(&b.theme) {
            return at("tab colour or visibility");
        }
        if (x.frozen_rows, x.frozen_columns) != (y.frozen_rows, y.frozen_columns)
            || merges(x) != merges(y)
        {
            return at("frozen or merged cells");
        }
        if x.links != y.links {
            return at("links");
        }
        let rules = |m: &Model, i: usize| -> Res<Vec<Value>> {
            let mut out = Vec::new();
            for rule in m.get_conditional_formatting_list(i as u32)? {
                let format = m.get_dxf_for_conditional_formatting(i as u32, rule.index)?;
                let mut value = json!([rule.range, rule.cf_rule, format]);
                if let Some(rule) = value[1].as_object_mut() {
                    rule.remove("dxf_id");
                }
                out.push(value);
            }
            Ok(out)
        };
        if rules(want, i)? != rules(got, i)? {
            return at("colour rules");
        }
        let (old, new) = (cells(want, i), cells(got, i));
        let places: BTreeSet<&(i32, i32)> = old.keys().chain(new.keys()).collect();
        for &&(r, c) in &places {
            let none = Content::Empty;
            let (p, q) = (old.get(&(r, c)), new.get(&(r, c)));
            let same = match (p.map_or(&none, |k| &k.0), q.map_or(&none, |k| &k.0)) {
                // Results follow from the formulas, and some change with the clock.
                (Content::Formula(f, _), Content::Formula(g, _))
                | (Content::Array(f, _), Content::Array(g, _)) => f == g,
                (Content::Spill(_), Content::Spill(_)) => true,
                (p, q) => p == q,
            };
            if !same {
                return at(&format!("cell {}", crate::tools::cell_name(r, c)));
            }
            let old_style = p.map_or_else(|| default_style(x, r, c), |k| k.1);
            let new_style = q.map_or_else(|| default_style(y, r, c), |k| k.1);
            if looks.change(old_style, new_style)?.is_some() {
                return at(&format!(
                    "format of cell {}",
                    crate::tools::cell_name(r, c)
                ));
            }
        }
        let (p, q) = (columns(x), columns(y));
        for c in p.keys().chain(q.keys()) {
            let (w, v) = (x.get_column_width(*c)?, y.get_column_width(*c)?);
            let style = |k: &BTreeMap<_, (f64, bool, bool, i32)>| k.get(c).map_or(0, |k| k.3);
            if (w - v).abs() > 0.01 || looks.change(style(&p), style(&q))?.is_some() {
                return at("column widths or formats");
            }
        }
        let rows: BTreeSet<i32> = x.rows.iter().chain(&y.rows).map(|k| k.r).collect();
        for r in rows {
            let style = |ws: &Worksheet| {
                let row = ws.rows.iter().find(|k| k.r == r);
                row.filter(|k| k.custom_format).map_or(0, |k| k.s)
            };
            // A height nobody set follows from the text in the row.
            let set = |ws: &Worksheet| ws.rows.iter().any(|k| k.r == r && k.custom_height);
            if ((set(x) || set(y)) && (x.row_height(r)? - y.row_height(r)?).abs() > 0.01)
                || x.is_row_hidden(r)? != y.is_row_hidden(r)?
                || looks.change(style(x), style(y))?.is_some()
            {
                return at("row heights or formats");
            }
        }
    }
    Ok(None)
}

/// The header cells of Excel tables. Excel repairs a file whose table headings and cells disagree.
fn table_headings(bytes: &[u8]) -> Res<HashSet<(String, i32, i32)>> {
    let fail = |e: xlsx_patch::PatchError| e.to_string();
    let mut store = PartStore::open(bytes).map_err(fail)?;
    let mut out = HashSet::new();
    if !store.names().iter().any(|n| n.starts_with("xl/tables/")) {
        return Ok(out);
    }
    let sheets = xlsx_patch::workbook_xml::sheet_part_paths(
        &store.read("xl/workbook.xml").map_err(fail)?,
        &store.read("xl/_rels/workbook.xml.rels").map_err(fail)?,
    )
    .map_err(fail)?;
    let attribute = |xml: &str, name: &str| -> Option<String> {
        let start = xml.find(&format!(" {name}=\""))? + name.len() + 3;
        Some(xml[start..].split('"').next()?.to_string())
    };
    for (sheet, part) in sheets {
        let Some((dir, file)) = part.rsplit_once('/') else {
            continue;
        };
        let rels = format!("{dir}/_rels/{file}.rels");
        if !store.exists(&rels) {
            continue;
        }
        let rels = String::from_utf8_lossy(&store.read(&rels).map_err(fail)?).into_owned();
        for target in rels.split("Target=\"").skip(1) {
            let target = target.split('"').next().unwrap_or_default();
            let Some((_, table)) = target.split_once("tables/") else {
                continue;
            };
            let xml = store.read(&format!("xl/tables/{table}")).map_err(fail)?;
            let xml = String::from_utf8_lossy(&xml).into_owned();
            let root = &xml[xml.find("<table").unwrap_or(0)..];
            let Some(area) = attribute(root, "ref") else {
                continue;
            };
            let area = crate::tools::parse_range(0, &area)?;
            for c in area.c0..=area.c1 {
                out.insert((sheet.clone(), area.r0, c));
            }
        }
    }
    Ok(out)
}

/// The original file with the workbook's changes in it, or why that cannot be done.
pub fn save(original: &[u8], name: &str, doc: &Doc) -> Res<Vec<u8>> {
    catch_unwind(AssertUnwindSafe(|| build(original, name, doc)))
        .unwrap_or_else(|_| Err("its structure could not be read".into()))
}

fn build(original: &[u8], name: &str, doc: &Doc) -> Res<Vec<u8>> {
    let mut base = files::import(name, original)?;
    let names: Vec<String> = base.sheets().into_iter().map(|s| s.name).collect();
    let first = base.model.get_model().workbook.clone();
    let (origin, moves) = replay(&mut base, &doc.log())?;
    let now = doc.model.get_model();
    let old = base.model.get_model();
    let same_sheets = old.workbook.worksheets.len() == now.workbook.worksheets.len()
        && old
            .workbook
            .worksheets
            .iter()
            .zip(&now.workbook.worksheets)
            .all(|(a, b)| a.name == b.name);
    if !same_sheets {
        return Err("the sheets changed in a way that could not be followed".into());
    }

    let mut looks = Looks {
        old,
        new: now,
        seen: HashMap::new(),
    };
    let mut sheets = Vec::new();
    for (i, from) in origin.iter().enumerate() {
        sheets.push(sheet_patch(from.map(|_| i), old, i, now, &mut looks)?);
    }
    let headings = table_headings(original)?;
    for patch in &sheets {
        for cell in patch["cells"].as_array().into_iter().flatten() {
            let place = |k: &str| cell[k].as_i64().unwrap_or(0) as i32 + 1;
            let sheet = patch["name"].as_str().unwrap_or_default().to_string();
            if headings.contains(&(sheet, place("r"), place("c"))) {
                return Err("the heading of an Excel table changed".into());
            }
        }
    }

    let first = Model::from_workbook(first, "en")?;
    let mut row_col = Vec::new();
    for (sheet, op, at, count) in moves {
        let Some(place) = origin.iter().position(|o| *o == Some(sheet)) else {
            continue;
        };
        let sheet = &now.workbook.worksheets[place].name;
        row_col.push(match op.as_str() {
            "insertRows" => json!({ "op": "insertRows", "sheet": sheet, "before": at - 1, "count": count }),
            "insertCols" => json!({ "op": "insertColumns", "sheet": sheet, "before": at - 1, "count": count }),
            "deleteRows" => json!({ "op": "deleteRows", "sheet": sheet, "start": at - 1, "count": count }),
            _ => json!({ "op": "deleteColumns", "sheet": sheet, "start": at - 1, "count": count }),
        });
    }
    let (had, has) = (&old.workbook.styles.dxfs, &now.workbook.styles.dxfs);
    if !has.starts_with(had) {
        return Err("the formats of its colour rules changed".into());
    }
    let dxfs: Vec<String> = has[had.len()..]
        .iter()
        .map(ironcalc::export::dxf_xml)
        .collect();
    let patch = json!({
        "version": 1,
        "dxfs": dxfs,
        "dxfBase": had.len(),
        "sheetOps": sheet_ops(&names, &origin, &first, now),
        "rowColOps": row_col,
        "sheets": sheets,
    });
    let bytes = xlsx_patch::apply_patch_json(original, &patch.to_string())
        .map_err(|e| e.to_string())?;

    let have = origin
        .iter()
        .zip(base.extra())
        .map(|(o, e)| if o.is_some() { e.clone() } else { Default::default() })
        .collect();
    let sheets = || old.workbook.worksheets.iter().zip(&now.workbook.worksheets).zip(&origin);
    let mut names = (old.get_defined_name_list(), now.get_defined_name_list());
    names.0.sort();
    names.1.sort();
    let changes = crate::extras_write::Changes {
        have,
        links: sheets().map(|((a, b), o)| if o.is_some() { a.links != b.links } else { !b.links.is_empty() }).collect(),
        folds: sheets()
            .zip(doc.extra())
            .map(|(((a, b), _), e)| crate::extras_write::folds(a, &e.levels) != crate::extras_write::folds(b, &e.levels))
            .collect(),
        names: names.0 != names.1,
        doc,
    };
    let bytes = changes.write(bytes)?;

    let back = files::import(name, &bytes)?;
    match difference(now, back.model.get_model())? {
        None => Ok(bytes),
        Some(what) => Err(format!("the {what} would not be saved correctly")),
    }
}
