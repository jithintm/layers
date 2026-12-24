//! Summary tables: groups the rows of a table by some columns, down and across, and totals others.
//! Every total is worked out from the rows themselves, since averages and distinct counts of
//! groups can't be added up.
use std::collections::{BTreeMap, HashSet};

use chrono::{Datelike, NaiveDate};
use ironcalc_base::cell::CellValue;
use ironcalc_base::types::HorizontalAlignment;
use serde::Serialize;
use serde_json::{json, Value};

use crate::adds::absolute;
use crate::doc::{Doc, Range, Res};
use crate::extras::{spell, Field, Pivot};
use crate::tools::parse_range;

const MAX_CELLS: usize = 100_000;
const MAX_ACROSS: usize = 250;

/// One group, as it sorts and as it reads.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    class: u8,
    number: f64,
    folded: String,
}

impl Eq for Key {}
impl PartialOrd for Key {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Key {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.class
            .cmp(&other.class)
            .then(self.number.total_cmp(&other.number))
            .then_with(|| self.folded.cmp(&other.folded))
    }
}

#[derive(Clone, Default)]
struct Total {
    rows: u64,
    numbers: u64,
    sum: f64,
    min: Option<f64>,
    max: Option<f64>,
    seen: HashSet<String>,
}

impl Total {
    fn value(&self, op: &str) -> Option<f64> {
        match op {
            "count" => Some(self.rows as f64),
            "distinct" => Some(self.seen.len() as f64),
            "sum" => (self.numbers > 0).then_some(self.sum),
            "average" => (self.numbers > 0).then(|| self.sum / self.numbers as f64),
            "min" => self.min,
            _ => self.max,
        }
    }
}

/// What one cell of the finished table holds.
#[derive(Clone, Default, PartialEq)]
struct Out {
    text: String,
    bold: bool,
    format: Option<String>,
    /// A heading over numbers.
    right: bool,
}

#[derive(Serialize)]
pub struct Source {
    pub range: Range,
    pub name: String,
    pub rows: i32,
    pub columns: Vec<Heading>,
}

#[derive(Serialize)]
pub struct Heading {
    pub name: String,
    pub kind: &'static str,
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

pub fn verb(op: &str) -> Option<&'static str> {
    Some(match op {
        "sum" => "Total",
        "count" => "Count",
        "average" => "Average",
        "min" => "Smallest",
        "max" => "Largest",
        "distinct" => "Different",
        _ => return None,
    })
}

impl Doc {
    fn heading(&self, range: Range, name: &str) -> Res<i32> {
        let mut found = None;
        for c in range.c0..=range.c1 {
            let text = self.model.get_formatted_cell_value(range.sheet, range.r0, c)?;
            if text.trim() == name || (found.is_none() && text.trim().eq_ignore_ascii_case(name)) {
                found = Some(c);
                if text.trim() == name {
                    break;
                }
            }
        }
        found.ok_or(format!("The table no longer has a column \"{name}\"."))
    }

    /// How a row's cell groups: its place in the order, and its label.
    fn key(&self, range: Range, r: i32, c: i32, period: Option<&str>) -> Res<(Key, String)> {
        let text = self.model.get_formatted_cell_value(range.sheet, r, c)?.trim().to_string();
        let key = |class: u8, number: f64, label: &str| (Key { class, number, folded: label.to_lowercase() }, label.to_string());
        if text.is_empty() {
            return Ok(key(3, 0.0, "(Blank)"));
        }
        let CellValue::Number(n) = self.model.get_model().get_cell_value_by_index(range.sheet, r, c)? else {
            return Ok(key(1, 0.0, &text));
        };
        let day = || NaiveDate::from_ymd_opt(1899, 12, 30)?.checked_add_signed(chrono::Duration::try_days(n.floor() as i64)?);
        let Some((period, day)) = period.and_then(|p| Some((p, day()?))) else {
            return Ok(key(0, n, &text));
        };
        let (y, m) = (day.year(), day.month());
        Ok(match period {
            "year" => key(0, y as f64, &y.to_string()),
            "quarter" => key(0, (y * 4 + (m as i32 - 1) / 3) as f64, &format!("Q{} {y}", (m - 1) / 3 + 1)),
            "month" => key(0, (y * 12 + m as i32) as f64, &format!("{} {y}", MONTHS[m as usize - 1])),
            _ => key(0, n.floor(), &day.format("%Y-%m-%d").to_string()),
        })
    }

    /// The table a summary reads, with the rows added under it since.
    fn table_of(&self, sheet: u32, pivot: &Pivot) -> Res<Range> {
        let range = self.cells_of(sheet, &pivot.source).ok_or("The table this summary reads is gone.")?;
        let mut range = self.clamp_to_used(range)?;
        let last = self.used(range.sheet)?.0;
        while range.r1 < last {
            let next = range.r1 + 1;
            let mut filled = false;
            for c in range.c0..=range.c1 {
                filled |= self.kind(range.sheet, next, c)? != "empty";
            }
            if !filled || self.is_total(range.sheet, next, range.c0, range.c1)? {
                break;
            }
            range.r1 = next;
        }
        Ok(range)
    }

    fn pivot_table(&self, sheet: u32, pivot: &Pivot) -> Res<Vec<Vec<Out>>> {
        let range = self.table_of(sheet, pivot)?;
        if pivot.values.is_empty() {
            return Err("Choose what to add up or count.".into());
        }
        let place = |f: &Field| -> Res<(i32, Option<String>)> { Ok((self.heading(range, &f.name)?, f.period.clone())) };
        let rows = pivot.rows.iter().map(place).collect::<Res<Vec<_>>>()?;
        let cols = pivot.cols.iter().map(place).collect::<Res<Vec<_>>>()?;
        let mut measures = Vec::new();
        for m in &pivot.values {
            verb(&m.op).ok_or(format!("Unknown calculation \"{}\".", m.op))?;
            measures.push(if m.name.is_empty() { None } else { Some(self.heading(range, &m.name)?) });
        }
        let picks = pivot
            .filters
            .iter()
            .map(|f| Ok((self.heading(range, &f.name)?, f.values.iter().map(|v| v.to_lowercase()).collect::<HashSet<_>>())))
            .collect::<Res<Vec<_>>>()?;

        // Totals by row group (shorter ones are subtotals) and by column group (none is all of them).
        let mut totals: BTreeMap<(Vec<Key>, Option<Vec<Key>>), Vec<Total>> = BTreeMap::new();
        let mut down: BTreeMap<Vec<Key>, Vec<String>> = BTreeMap::new();
        let mut across: BTreeMap<Vec<Key>, Vec<String>> = BTreeMap::new();
        'rows: for r in range.r0 + 1..=range.r1 {
            let mut blank = true;
            for c in range.c0..=range.c1 {
                blank &= self.kind(range.sheet, r, c)? == "empty";
            }
            if blank {
                continue;
            }
            for (c, allowed) in &picks {
                if !allowed.contains(&self.key(range, r, *c, None)?.1.to_lowercase()) {
                    continue 'rows;
                }
            }
            let group = |fields: &[(i32, Option<String>)]| -> Res<(Vec<Key>, Vec<String>)> {
                let all = fields.iter().map(|(c, p)| self.key(range, r, *c, p.as_deref())).collect::<Res<Vec<_>>>()?;
                Ok(all.into_iter().unzip())
            };
            let ((row, row_names), (col, col_names)) = (group(&rows)?, group(&cols)?);
            down.entry(row.clone()).or_insert(row_names);
            if !cols.is_empty() {
                across.entry(col.clone()).or_insert(col_names);
            }
            if across.len() > MAX_ACROSS {
                return Err(format!("More than {MAX_ACROSS} columns would be needed. Put that field in rows instead."));
            }
            if down.len() * (across.len() + 1) * measures.len() > MAX_CELLS {
                return Err("This summary would be too large. Choose a field with fewer different values, or group dates by month.".into());
            }
            let mut facts = Vec::new();
            for m in &measures {
                facts.push(match m {
                    None => (None, None),
                    Some(c) => {
                        let number = match self.model.get_model().get_cell_value_by_index(range.sheet, r, *c)? {
                            CellValue::Number(n) => Some(n),
                            _ => None,
                        };
                        let text = self.model.get_formatted_cell_value(range.sheet, r, *c)?;
                        (number, Some(text.trim().to_lowercase()).filter(|t| !t.is_empty()))
                    }
                });
            }
            for deep in 0..=row.len() {
                for side in [None, Some(col.clone())] {
                    if side.is_some() && cols.is_empty() {
                        continue;
                    }
                    let slot = totals
                        .entry((row[..deep].to_vec(), side))
                        .or_insert_with(|| vec![Total::default(); measures.len()]);
                    for ((total, (number, text)), m) in slot.iter_mut().zip(&facts).zip(&measures) {
                        // A count of a column leaves out its empty cells.
                        if m.is_none() || text.is_some() {
                            total.rows += 1;
                        }
                        if let Some(text) = text {
                            total.seen.insert(text.clone());
                        }
                        if let Some(n) = number {
                            total.numbers += 1;
                            total.sum += n;
                            total.min = Some(total.min.map_or(*n, |m| m.min(*n)));
                            total.max = Some(total.max.map_or(*n, |m| m.max(*n)));
                        }
                    }
                }
            }
        }
        if down.is_empty() {
            return Err("No rows match.".into());
        }

        let formats: Vec<Option<String>> = pivot
            .values
            .iter()
            .zip(&measures)
            .map(|(m, c)| {
                if matches!(m.op.as_str(), "count" | "distinct") {
                    return Some("#,##0".to_string());
                }
                let c = (*c)?;
                let first = (range.r0 + 1..=range.r1).find(|r| self.kind(range.sheet, *r, c).is_ok_and(|k| k == "number"))?;
                let whole = (first..=range.r1).all(|r| {
                    !matches!(self.model.get_model().get_cell_value_by_index(range.sheet, r, c), Ok(CellValue::Number(n)) if n.fract() != 0.0)
                });
                let format = self.model.get_cell_style(range.sheet, first, c).ok()?.num_fmt;
                Some(match format.to_lowercase().as_str() {
                    "general" if m.op == "average" || !whole => "#,##0.00".into(),
                    "general" => "#,##0".into(),
                    _ => format,
                })
            })
            .collect();
        let names: Vec<String> = pivot
            .values
            .iter()
            .map(|m| match (m.op.as_str(), m.name.as_str()) {
                ("count", "") => "Rows".to_string(),
                (op, name) => format!("{} {name}", verb(op).unwrap_or("Total")),
            })
            .collect();
        let head = |text: &str| Out { text: self.as_text(text), bold: true, format: None, right: false };
        let over = |text: &str| Out { right: true, ..head(text) };
        // The total comes last, unless there is only the total.
        let sides: Vec<Option<&Vec<Key>>> = across.keys().map(Some).chain((across.is_empty() || !pivot.plain).then_some(None)).collect();
        let lead = rows.len().max(1);
        let mut table: Vec<Vec<Out>> = Vec::new();
        let titles = || -> Vec<Out> {
            if rows.is_empty() {
                return vec![Out::default()];
            }
            pivot.rows.iter().map(|f| head(&f.name)).collect()
        };
        if across.is_empty() {
            let mut line = titles();
            line.extend(names.iter().map(|n| over(n)));
            table.push(line);
        } else {
            let mut line = if names.len() > 1 { vec![Out::default(); lead] } else { titles() };
            for side in &sides {
                let label = side.map_or("Total".to_string(), |k| across[k].join(", "));
                line.push(over(&label));
                line.extend(vec![Out::default(); names.len() - 1]);
            }
            table.push(line);
            if names.len() > 1 {
                let mut line = titles();
                for _ in &sides {
                    line.extend(names.iter().map(|n| over(n)));
                }
                table.push(line);
            }
        }
        let numbers = |row: &[Key], bold: bool| -> Vec<Out> {
            let mut out = Vec::new();
            for side in &sides {
                let found = totals.get(&(row.to_vec(), side.cloned()));
                for (i, m) in pivot.values.iter().enumerate() {
                    let value = found.and_then(|t| t[i].value(&m.op));
                    out.push(Out { text: value.map_or(String::new(), |v| tidy(v).to_string()), bold, format: formats[i].clone(), right: false });
                }
            }
            out
        };
        let all: Vec<(&Vec<Key>, &Vec<String>)> = down.iter().collect();
        for (i, (key, labels)) in all.iter().enumerate() {
            let before = i.checked_sub(1).map(|b| all[b].0);
            let mut line: Vec<Out> = (0..lead)
                .map(|d| match labels.get(d) {
                    // A label is written once for its whole group.
                    Some(_) if before.is_some_and(|b| b[..=d] == key[..=d]) => Out::default(),
                    Some(label) => {
                        let number = key[d].class == 0 && pivot.rows[d].period.is_none() && label.parse::<f64>().is_ok();
                        Out { text: if number { label.clone() } else { self.as_text(label) }, bold: false, format: None, right: false }
                    }
                    None => Out { text: "All rows".into(), bold: false, format: None, right: false },
                })
                .collect();
            line.extend(numbers(key, false));
            table.push(line);
            if pivot.plain {
                continue;
            }
            // A total under every outer group that ends here.
            for deep in (1..rows.len()).rev() {
                let ends = all.get(i + 1).is_none_or(|n| n.0[..deep] != key[..deep]);
                if ends {
                    let mut line = vec![Out::default(); lead];
                    line[deep - 1] = head(&format!("{} total", labels[deep - 1]));
                    line.extend(numbers(&key[..deep], true));
                    table.push(line);
                }
            }
        }
        if !pivot.plain && !rows.is_empty() {
            let mut line = vec![Out::default(); lead];
            line[0] = head("Grand total");
            line.extend(numbers(&[], true));
            table.push(line);
        }
        Ok(table)
    }

    pub fn set_pivot(&mut self, sheet: Option<u32>, source: Option<Range>, mut pivot: Pivot) -> Res<()> {
        if let Some(range) = source {
            let name = self.sheets().into_iter().nth(range.sheet as usize).ok_or("There is no such sheet.")?.name;
            pivot.source = absolute(&name, &range);
        }
        let known = sheet.and_then(|s| self.extra().get(s as usize)?.pivot.clone().map(|p| (s, p)));
        if sheet.is_some() && known.is_none() {
            return Err("There is no summary table on this sheet.".into());
        }
        let range = self.table_of(sheet.unwrap_or(0), &pivot)?;
        let name = self.sheets().into_iter().nth(range.sheet as usize).ok_or("There is no such sheet.")?.name;
        pivot.source = absolute(&name, &range);
        // Worked out first, so a mistake changes nothing.
        let table = self.pivot_table(sheet.unwrap_or(0), &pivot)?;
        let mark = self.mark();
        let done = self.place_pivot(known, pivot, &table);
        if done.is_err() {
            self.back_to(mark)?;
        } else {
            self.join(mark);
        }
        done
    }

    fn place_pivot(&mut self, known: Option<(u32, Pivot)>, mut pivot: Pivot, table: &[Vec<Out>]) -> Res<()> {
        let fresh = known.is_none();
        let (sheet, old) = match &known {
            Some((sheet, old)) => (*sheet, parse_range(*sheet, &old.area).ok()),
            None => {
                let taken: HashSet<String> = self.sheets().iter().map(|s| s.name.to_lowercase()).collect();
                let name = std::iter::once("Summary".to_string())
                    .chain((2..).map(|n| format!("Summary {n}")))
                    .find(|n| !taken.contains(&n.to_lowercase()))
                    .unwrap_or_default();
                self.add_sheet(&name)?;
                (self.sheets().len() as u32 - 1, None)
            }
        };
        let (r0, c0) = old.map_or((1, 1), |o| (o.r0, o.c0));
        let wide = table.iter().map(Vec::len).max().unwrap_or(1) as i32;
        let area = Range { sheet, r0, c0, r1: r0 + table.len() as i32 - 1, c1: c0 + wide - 1 };
        // Something typed beside the old table must not be covered by a bigger one.
        for r in area.r0..=area.r1 {
            for c in area.c0..=area.c1 {
                let inside = old.is_some_and(|o| r >= o.r0 && r <= o.r1 && c >= o.c0 && c <= o.c1);
                if !inside && self.kind(sheet, r, c)? != "empty" {
                    return Err(format!("The summary needs more room, but {} is not empty.", spell(r, c, r, c)));
                }
            }
        }
        self.action(|m, n| {
            if let Some(old) = old {
                m.range_clear_all(&old.area())?;
                *n += 1;
            }
            let mut looks = Vec::new();
            for (r, line) in (r0..).zip(table) {
                let mut row = Vec::new();
                for c in 0..wide {
                    let out = line.get(c as usize).cloned().unwrap_or_default();
                    if !out.text.is_empty() {
                        m.set_user_input(sheet, r, c0 + c, &out.text)?;
                        *n += 1;
                    }
                    let mut look = m.get_cell_style(sheet, r, c0 + c)?;
                    look.font.b = out.bold;
                    if out.right {
                        let alignment = look.alignment.get_or_insert_with(Default::default);
                        alignment.horizontal = HorizontalAlignment::Right;
                    }
                    if let Some(format) = out.format {
                        look.num_fmt = format;
                    }
                    row.push(look);
                }
                looks.push(row);
            }
            Self::select(m, sheet, area.r0, area.c0, area.r1, area.c1)?;
            m.on_paste_styles(&looks)?;
            *n += 1;
            if fresh {
                m.set_columns_width(sheet, 1, wide.max(1), 130.0)?;
                *n += 1;
            }
            Ok(())
        })?;
        pivot.area = spell(area.r0, area.c0, area.r1, area.c1);
        let mut next = self.extra().to_vec();
        next[sheet as usize].pivot = Some(pivot);
        self.keep_extra(next, true);
        Ok(())
    }

    /// Whether the table changed since the summary on this sheet was made.
    pub fn pivot_stale(&self, sheet: u32) -> Res<bool> {
        let Some(pivot) = self.extra().get(sheet as usize).and_then(|x| x.pivot.as_ref()) else { return Ok(false) };
        let area = parse_range(sheet, &pivot.area)?;
        let table = match self.pivot_table(sheet, pivot) {
            Ok(table) => table,
            // Opening the panel says what is wrong.
            Err(_) => return Ok(true),
        };
        if table.len() as i32 != area.r1 - area.r0 + 1 {
            return Ok(true);
        }
        for (r, line) in (area.r0..=area.r1).zip(&table) {
            for (c, out) in (area.c0..).zip(line) {
                let now = self.content(sheet, r, c)?;
                let same = match (now.parse::<f64>(), out.text.parse::<f64>()) {
                    (Ok(a), Ok(b)) => (a - b).abs() <= 1e-9 * a.abs().max(1.0),
                    _ => now.trim_start_matches('\'') == out.text.trim_start_matches('\''),
                };
                if !same {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// The table a summary would read from a cell, or the one the summary on this sheet reads.
    pub fn pivot_source(&self, sheet: u32, r: i32, c: i32) -> Res<Source> {
        let known = self.extra().get(sheet as usize).and_then(|x| x.pivot.as_ref());
        let (range, name) = match known {
            Some(p) => (self.table_of(sheet, p)?, None),
            None => {
                let tables = crate::query::tables(self)?;
                let on = |t: &&crate::query::Table| t.range.sheet == sheet;
                let here = tables
                    .iter()
                    .filter(on)
                    .find(|t| r >= t.range.r0 && r <= t.range.r1 + 1 && c >= t.range.c0 && c <= t.range.c1)
                    .or(tables.iter().find(on));
                let table = here.ok_or("Put the cursor in a table that has a row of headings, then try again.")?;
                (table.range, Some(table.name.clone()))
            }
        };
        let mut columns: Vec<Heading> = Vec::new();
        for c in range.c0..=range.c1 {
            let text = self.model.get_formatted_cell_value(range.sheet, range.r0, c)?.trim().to_string();
            if !text.is_empty() && !columns.iter().any(|k| k.name.eq_ignore_ascii_case(&text)) {
                columns.push(Heading { name: text, kind: crate::query::column_kind(self, range, c)? });
            }
        }
        let title = self.sheets().into_iter().nth(range.sheet as usize).map(|s| s.name).unwrap_or_default();
        Ok(Source { range, name: name.unwrap_or(title), rows: range.r1 - range.r0, columns })
    }

    /// The different values of one column, for choosing among them.
    pub fn pivot_values(&self, range: Range, name: &str) -> Res<Value> {
        let c = self.heading(range, name)?;
        let mut all: BTreeMap<Key, String> = BTreeMap::new();
        for r in range.r0 + 1..=range.r1 {
            let (key, label) = self.key(range, r, c, None)?;
            all.entry(key).or_insert(label);
            if all.len() > 1000 {
                return Err("That column has too many different values to choose from.".into());
            }
        }
        Ok(json!(all.into_values().collect::<Vec<_>>()))
    }
}

/// Without the noise of adding fractions: 0.30000000000000004 is 0.3.
fn tidy(n: f64) -> f64 {
    format!("{n:.14e}").parse().unwrap_or(n)
}
