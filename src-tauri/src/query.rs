//! Finds the tables in a workbook, and groups and totals their rows, for charts and agents.
use std::collections::{BTreeMap, HashSet};

use chrono::NaiveDate;
use ironcalc_base::cell::CellValue;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::doc::{Doc, Range, Res};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Measure {
    pub op: String,
    pub column: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Condition {
    pub column: String,
    pub op: String,
    #[serde(default)]
    pub value: Value,
}

/// One table: its header row and the rows under it.
pub struct Source {
    pub range: Range,
    pub name: String,
}

/// Groups by which table a row came from, instead of by a column.
pub const TABLE_NAME: &str = "\u{1}table";

pub struct Query {
    pub group_by: Vec<String>,
    pub measures: Vec<Measure>,
    pub conditions: Vec<Condition>,
    pub limit: usize,
    /// Group dates by `day`, `month` or `year`.
    pub period: Option<String>,
    pub visible_only: bool,
}

#[derive(Default, Clone)]
struct Total {
    rows: u64,
    filled: u64,
    numbers: u64,
    skipped: u64,
    sum: f64,
    min: Option<(f64, String)>,
    max: Option<(f64, String)>,
    distinct: HashSet<String>,
}

pub fn column_index(letters: &str) -> Option<i32> {
    if letters.is_empty() || letters.len() > 3 {
        return None;
    }
    letters.chars().try_fold(0, |n, ch| {
        ch.is_ascii_alphabetic()
            .then(|| n * 26 + (ch.to_ascii_uppercase() as i32 - 'A' as i32 + 1))
    })
}

fn number(n: f64) -> Value {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        json!(n as i64)
    } else {
        json!(n)
    }
}

/// What a cell holds, before formatting.
pub fn raw(doc: &Doc, sheet: u32, r: i32, c: i32) -> Res<Value> {
    Ok(
        match doc.model.get_model().get_cell_value_by_index(sheet, r, c)? {
            CellValue::None => Value::Null,
            CellValue::Number(n) => number(n),
            CellValue::Boolean(b) => json!(b),
            CellValue::String(s) => json!(s),
        },
    )
}

fn shown(doc: &Doc, sheet: u32, r: i32, c: i32) -> Res<String> {
    doc.model.get_formatted_cell_value(sheet, r, c)
}

/// A column by its header text, or failing that by its letter.
fn column(doc: &Doc, range: Range, name: &str) -> Res<i32> {
    let mut found = Vec::new();
    let mut headers = Vec::new();
    for c in range.c0..=range.c1 {
        let header = shown(doc, range.sheet, range.r0, c)?;
        if header.trim().eq_ignore_ascii_case(name.trim()) {
            found.push(c);
        }
        headers.push(header);
    }
    match found.as_slice() {
        [one] => return Ok(*one),
        [] => {}
        _ => {
            return Err(format!(
                "Several columns are called \"{name}\". Use the column letter."
            ))
        }
    }
    column_index(name)
        .filter(|c| (range.c0..=range.c1).contains(c))
        .ok_or_else(|| {
            format!(
                "No column \"{name}\" in row {}. Headers there: {}",
                range.r0,
                headers.join(", ")
            )
        })
}

/// The number to compare a numeric cell with. ISO dates become spreadsheet dates.
fn comparable(value: &Value) -> Option<f64> {
    if let Some(n) = value.as_f64() {
        return Some(n);
    }
    let text = value.as_str()?.trim();
    if let Ok(date) = NaiveDate::parse_from_str(text, "%Y-%m-%d") {
        return Some((date - NaiveDate::from_ymd_opt(1899, 12, 30)?).num_days() as f64);
    }
    text.parse().ok()
}

fn matches(doc: &Doc, sheet: u32, r: i32, c: i32, op: &str, want: &Value) -> Res<bool> {
    let cell = raw(doc, sheet, r, c)?;
    let text = shown(doc, sheet, r, c)?.to_lowercase();
    match op {
        "empty" => return Ok(text.is_empty()),
        "not_empty" => return Ok(!text.is_empty()),
        _ => {}
    }
    let wanted = match want {
        Value::String(s) => s.trim().to_lowercase(),
        Value::Null => return Err(format!("The condition \"{op}\" needs a value.")),
        other => other.to_string().to_lowercase(),
    };
    if op == "contains" {
        return Ok(text.contains(&wanted));
    }
    let order = match (cell.as_f64(), comparable(want)) {
        (Some(a), Some(b)) => a.partial_cmp(&b),
        _ => None,
    };
    let equal = order.is_some_and(|o| o.is_eq()) || text.trim() == wanted;
    Ok(match op {
        "=" => equal,
        "!=" => !equal,
        ">" => order.is_some_and(|o| o.is_gt()),
        ">=" => order.is_some_and(|o| o.is_ge()),
        "<" => order.is_some_and(|o| o.is_lt()),
        "<=" => order.is_some_and(|o| o.is_le()),
        _ => return Err(format!("Unknown condition \"{op}\".")),
    })
}

/// The columns a query uses, as they lie in one table.
struct Plan<'a> {
    range: Range,
    name: &'a str,
    groups: Vec<Option<i32>>,
    conditions: Vec<(i32, &'a Condition)>,
    measures: Vec<Option<i32>>,
}

fn plan<'a>(doc: &Doc, source: &'a Source, query: &'a Query) -> Res<Plan<'a>> {
    let range = source.range;
    let groups = query
        .group_by
        .iter()
        .map(|g| (g != TABLE_NAME).then(|| column(doc, range, g)).transpose())
        .collect::<Res<_>>()?;
    let conditions = query
        .conditions
        .iter()
        .map(|k| Ok((column(doc, range, &k.column)?, k)))
        .collect::<Res<_>>()?;
    let measures = query
        .measures
        .iter()
        .map(|m| match &m.column {
            Some(name) => column(doc, range, name).map(Some),
            None if m.op == "count" => Ok(None),
            None => Err(format!("\"{}\" needs a column.", m.op)),
        })
        .collect::<Res<_>>()?;
    Ok(Plan {
        range,
        name: &source.name,
        groups,
        conditions,
        measures,
    })
}

/// The day, month or year of a date cell. Anything else keeps the text it shows.
fn group_key(doc: &Doc, sheet: u32, r: i32, c: i32, period: Option<&str>) -> Res<String> {
    let text = shown(doc, sheet, r, c)?;
    let format = match period {
        Some("day") => "%Y-%m-%d",
        Some("month") => "%Y-%m",
        Some("year") => "%Y",
        _ => return Ok(text),
    };
    let date = raw(doc, sheet, r, c)?.as_f64().and_then(|n| {
        NaiveDate::from_ymd_opt(1899, 12, 30)?
            .checked_add_signed(chrono::Duration::try_days(n.floor() as i64)?)
    });
    Ok(date.map_or(text, |d| d.format(format).to_string()))
}

/// Ranges start with their header row and are already cut to the used area.
pub fn aggregate(doc: &Doc, sources: &[Source], query: &Query) -> Res<Value> {
    let mut measures = Vec::new();
    for m in &query.measures {
        let known = ["count", "count_distinct", "sum", "average", "min", "max"];
        if !known.contains(&m.op.as_str()) {
            return Err(format!("Unknown calculation \"{}\".", m.op));
        }
        let label = match &m.column {
            Some(name) => format!("{}({name})", m.op),
            None => "count".into(),
        };
        measures.push((m.op.as_str(), label));
    }
    let plans = sources
        .iter()
        .map(|s| plan(doc, s, query))
        .collect::<Res<Vec<_>>>()?;

    let mut totals: BTreeMap<Vec<String>, Vec<Total>> = BTreeMap::new();
    let mut matched = 0u64;
    for plan in &plans {
        let (range, sheet) = (plan.range, plan.range.sheet);
        'rows: for r in range.r0 + 1..=range.r1 {
            if query.visible_only && doc.is_hidden(sheet, r) {
                continue;
            }
            let mut blank = true;
            for c in range.c0..=range.c1 {
                if !raw(doc, sheet, r, c)?.is_null() {
                    blank = false;
                    break;
                }
            }
            if blank {
                continue;
            }
            for (c, k) in &plan.conditions {
                if !matches(doc, sheet, r, *c, &k.op, &k.value)? {
                    continue 'rows;
                }
            }
            matched += 1;
            let key = plan
                .groups
                .iter()
                .map(|c| match c {
                    Some(c) => group_key(doc, sheet, r, *c, query.period.as_deref()),
                    None => Ok(plan.name.to_string()),
                })
                .collect::<Res<Vec<_>>>()?;
            let row = totals
                .entry(key)
                .or_insert_with(|| vec![Total::default(); measures.len()]);
            for ((total, col), (op, _)) in row.iter_mut().zip(&plan.measures).zip(&measures) {
                total.rows += 1;
                let Some(c) = *col else { continue };
                let value = raw(doc, sheet, r, c)?;
                if value.is_null() || value == json!("") {
                    continue;
                }
                total.filled += 1;
                if *op == "count_distinct" {
                    total.distinct.insert(shown(doc, sheet, r, c)?);
                }
                match value.as_f64() {
                    Some(n) => {
                        total.numbers += 1;
                        total.sum += n;
                        if total.min.as_ref().is_none_or(|(m, _)| n < *m) {
                            total.min = Some((n, shown(doc, sheet, r, c)?));
                        }
                        if total.max.as_ref().is_none_or(|(m, _)| n > *m) {
                            total.max = Some((n, shown(doc, sheet, r, c)?));
                        }
                    }
                    None => total.skipped += 1,
                }
            }
        }
    }

    let mut skipped = Map::new();
    let count = totals.len();
    let mut rows = Vec::new();
    for (key, row) in totals {
        let mut out = Map::new();
        for (name, value) in query.group_by.iter().zip(key) {
            out.insert(name.clone(), json!(value));
        }
        for ((total, (op, label)), measure) in row.iter().zip(&measures).zip(&query.measures) {
            let value = match *op {
                "count" if measure.column.is_some() => json!(total.filled),
                "count" => json!(total.rows),
                "count_distinct" => json!(total.distinct.len()),
                "sum" => number(total.sum),
                "average" if total.numbers > 0 => json!(total.sum / total.numbers as f64),
                "min" | "max" => match if *op == "min" { &total.min } else { &total.max } {
                    Some((n, text)) => {
                        if *text != number(*n).to_string() {
                            out.insert(format!("{label} as shown"), json!(text));
                        }
                        number(*n)
                    }
                    None => Value::Null,
                },
                _ => Value::Null,
            };
            out.insert(label.clone(), value);
            if total.skipped > 0 && !op.starts_with("count") {
                let seen = skipped.get(label).and_then(Value::as_u64).unwrap_or(0);
                skipped.insert(label.clone(), json!(seen + total.skipped));
            }
        }
        if rows.len() < query.limit {
            rows.push(Value::Object(out));
        }
    }
    let mut result = json!({ "rowsMatched": matched, "groups": count, "result": rows });
    if count > query.limit {
        result["truncated"] = json!(format!("Only the first {} groups are listed.", query.limit));
    }
    if !skipped.is_empty() {
        result["nonNumericCellsSkipped"] = Value::Object(skipped);
    }
    Ok(result)
}

#[derive(Serialize)]
pub struct Column {
    name: String,
    kind: &'static str,
}

#[derive(Serialize)]
pub struct Table {
    pub range: Range,
    pub name: String,
    pub rows: i32,
    pub columns: Vec<Column>,
}

fn is_date_format(format: &str) -> bool {
    let (mut quoted, mut bracket) = (false, false);
    !format.eq_ignore_ascii_case("general")
        && format.chars().any(|ch| {
            match ch {
                '"' => quoted = !quoted,
                '[' => bracket = true,
                ']' => bracket = false,
                _ => {}
            }
            !quoted && !bracket && matches!(ch.to_ascii_lowercase(), 'y' | 'd')
        })
}

/// What most of a column holds: numbers, dates or text.
pub fn column_kind(doc: &Doc, range: Range, c: i32) -> Res<&'static str> {
    let (mut numbers, mut dates, mut others) = (0, 0, 0);
    for r in range.r0 + 1..=range.r1.min(range.r0 + 200) {
        match doc.kind(range.sheet, r, c)? {
            "empty" => {}
            "number" => {
                let style = doc.model.get_extended_cell_style(range.sheet, r, c)?.style;
                if is_date_format(&style.num_fmt) {
                    dates += 1;
                } else {
                    numbers += 1;
                }
            }
            _ => others += 1,
        }
    }
    Ok(if dates > numbers.max(others) {
        "date"
    } else if numbers > others {
        "number"
    } else {
        "text"
    })
}

/// Turns a block of filled cells into a table, if it has a header row with rows under it.
fn as_table(doc: &Doc, mut range: Range) -> Res<Option<(Range, Vec<Column>)>> {
    let sheet = range.sheet;
    let width = range.c1 - range.c0 + 1;
    let mut header = None;
    // Titles may sit right on top of the header row.
    for r in range.r0..=range.r1.min(range.r0 + 10) {
        let kinds = (range.c0..=range.c1)
            .map(|c| doc.kind(sheet, r, c))
            .collect::<Res<Vec<_>>>()?;
        let filled = kinds.iter().filter(|k| **k != "empty").count() as i32;
        if filled >= 2 && filled * 2 >= width && kinds.iter().all(|k| *k == "text" || *k == "empty")
        {
            header = Some(r);
            break;
        }
    }
    let Some(header) = header else {
        return Ok(None);
    };
    range.r0 = header;
    // A total at the bottom would count everything twice.
    while range.r1 > range.r0 {
        let mut total = false;
        for c in range.c0..=range.c1 {
            let text = shown(doc, sheet, range.r1, c)?.trim().to_lowercase();
            total |= text == "grand total" || text == "sum" || text.starts_with("total");
        }
        if !total {
            break;
        }
        range.r1 -= 1;
    }
    if range.r1 == range.r0 {
        return Ok(None);
    }
    let names = (range.c0..=range.c1)
        .map(|c| Ok(shown(doc, sheet, header, c)?.trim().to_string()))
        .collect::<Res<Vec<_>>>()?;
    let mut columns = Vec::new();
    for (c, name) in (range.c0..).zip(&names) {
        // A repeated heading does not say which column is meant.
        let same = names.iter().filter(|n| n.eq_ignore_ascii_case(name));
        if !name.is_empty() && same.count() == 1 {
            columns.push(Column {
                name: name.clone(),
                kind: column_kind(doc, range, c)?,
            });
        }
    }
    Ok(Some((range, columns)))
}

/// The nearest text above a table, which is usually its title.
fn title(doc: &Doc, range: Range) -> Res<Option<String>> {
    for r in (range.r0 - 3).max(1)..range.r0 {
        let r = range.r0 - 1 - (r - (range.r0 - 3).max(1));
        let mut filled = Vec::new();
        for c in range.c0..=range.c1 {
            let text = shown(doc, range.sheet, r, c)?;
            if !text.trim().is_empty() {
                filled.push(text.trim().to_string());
            }
        }
        if let [one] = filled.as_slice() {
            return Ok(Some(one.chars().take(60).collect()));
        }
        if !filled.is_empty() {
            break;
        }
    }
    Ok(None)
}

/// Every table in the visible sheets, top to bottom.
pub fn tables(doc: &Doc) -> Res<Vec<Table>> {
    let mut out: Vec<Table> = Vec::new();
    for info in doc.sheets().into_iter().filter(|s| !s.hidden) {
        let sheet = info.index;
        let (rows, cols) = doc.used(sheet)?;
        let mut seen: Vec<(i32, i32, i32, i32)> = Vec::new();
        for r in 1..=rows {
            // Blocks that ended above can no longer be met.
            seen.retain(|b| b.2 >= r);
            let mut c = 1;
            while c <= cols {
                if let Some(b) = seen.iter().find(|b| r >= b.0 && c >= b.1 && c <= b.3) {
                    c = b.3 + 1;
                    continue;
                }
                if doc.kind(sheet, r, c)? == "empty" {
                    c += 1;
                    continue;
                }
                let (r0, c0, r1, c1) = doc.region(sheet, r, c)?;
                // One row more, because a region leaves out its total row.
                seen.push((r0, c0, r1 + 1, c1));
                let block = Range {
                    sheet,
                    r0,
                    c0,
                    r1,
                    c1,
                };
                if let Some((range, columns)) = as_table(doc, block)? {
                    out.push(Table {
                        name: title(doc, range)?.unwrap_or_else(|| info.name.clone()),
                        rows: range.r1 - range.r0,
                        range,
                        columns,
                    });
                }
                c = c1 + 1;
            }
        }
    }
    // Two tables under one name could not be told apart in a chart.
    let names: Vec<String> = out.iter().map(|t| t.name.clone()).collect();
    for (i, table) in out.iter_mut().enumerate() {
        let same = names[..i].iter().filter(|n| **n == table.name).count();
        if same > 0 {
            table.name = format!("{} ({})", table.name, same + 1);
        }
    }
    Ok(out)
}

#[cfg(test)]
#[path = "query_tests.rs"]
mod tests;
