//! AutoFilter. It only changes what is shown: nothing is written to the workbook or the file.
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use ironcalc_base::cell::CellValue;
use serde::Serialize;
use serde_json::{json, Value};

use crate::doc::{Doc, Range, Res, MAX_ROW};

const MAX_VALUES: usize = 2_000;

#[derive(Clone, Debug, Default)]
pub struct Filter {
    /// The header row; data rows follow it down to `r1`.
    pub r0: i32,
    pub c0: i32,
    pub r1: i32,
    pub c1: i32,
    /// Displayed values unchecked in each column.
    excluded: BTreeMap<i32, HashSet<String>>,
    /// Worked out when the filter or the row order changes, not while typing.
    pub hidden: BTreeSet<i32>,
    /// For each filtered column: the first values shown, how many are shown, and how many there are.
    labels: BTreeMap<i32, (Vec<String>, usize, usize)>,
}

pub type Filters = HashMap<u32, Filter>;

#[derive(Serialize)]
pub struct FilterValue {
    pub value: String,
    pub count: usize,
    pub shown: bool,
}

impl Filter {
    /// Keeps the filter on its rows and columns when rows or columns come and go.
    fn shift(&mut self, op: &str, at: i32, count: i32) -> bool {
        let moved = |i: i32| match op {
            "insertRows" | "insertCols" => {
                if i >= at {
                    i + count
                } else {
                    i
                }
            }
            _ => {
                if i >= at + count {
                    i - count
                } else {
                    i.min(at)
                }
            }
        };
        match op {
            "insertRows" | "deleteRows" => {
                if op == "deleteRows" && at <= self.r0 && self.r0 < at + count {
                    return false;
                }
                let end = if op == "deleteRows" && self.r1 >= at && self.r1 < at + count {
                    at - 1
                } else {
                    moved(self.r1)
                };
                self.r0 = moved(self.r0);
                self.r1 = end;
            }
            "insertCols" | "deleteCols" => {
                let columns: Vec<(i32, HashSet<String>)> = std::mem::take(&mut self.excluded)
                    .into_iter()
                    .filter(|(c, _)| op != "deleteCols" || *c < at || *c >= at + count)
                    .map(|(c, v)| (moved(c), v))
                    .collect();
                self.excluded = columns.into_iter().collect();
                let end = if op == "deleteCols" && self.c1 >= at && self.c1 < at + count {
                    at - 1
                } else {
                    moved(self.c1)
                };
                self.c0 = moved(self.c0);
                self.c1 = end;
            }
            _ => {}
        }
        self.r1 >= self.r0 && self.c1 >= self.c0
    }
}

impl Doc {
    pub(crate) fn sheet_id(&self, sheet: u32) -> u32 {
        self.model
            .get_worksheets_properties()
            .get(sheet as usize)
            .map_or(u32::MAX, |p| p.sheet_id)
    }

    pub fn filter(&self, sheet: u32) -> Option<&Filter> {
        self.filters.get(&self.sheet_id(sheet))
    }

    pub fn is_hidden(&self, sheet: u32, row: i32) -> bool {
        self.filter(sheet).is_some_and(|f| f.hidden.contains(&row))
    }

    pub fn has_hidden(&self, sheet: u32, from: i32, to: i32) -> bool {
        self.filter(sheet)
            .is_some_and(|f| from <= to && f.hidden.range(from..=to).next().is_some())
    }

    /// The parts of a range that are on screen, top to bottom.
    pub fn visible_spans(&self, range: Range) -> Vec<Range> {
        let mut spans = Vec::new();
        let mut from = range.r0;
        if let Some(f) = self.filter(range.sheet) {
            for &row in f.hidden.range(range.r0..=range.r1.max(range.r0)) {
                if row > from {
                    spans.push(Range {
                        r0: from,
                        r1: row - 1,
                        ..range
                    });
                }
                from = row + 1;
            }
        }
        if from <= range.r1 {
            spans.push(Range { r0: from, ..range });
        }
        spans
    }

    /// Turns the sheet's filter off, or on for the selected table.
    pub fn toggle_filter(&mut self, selection: Range) -> Res<()> {
        let id = self.sheet_id(selection.sheet);
        if self.filters.remove(&id).is_some() {
            self.view += 1;
            return Ok(());
        }
        let (rows, cols) = self.used(selection.sheet)?;
        let (r0, c0, r1, c1) = if selection.r0 == selection.r1 {
            self.region(selection.sheet, selection.r0, selection.c0)?
        } else {
            let r1 = selection.r1.min(rows);
            let c1 = if selection.c1 > cols {
                cols
            } else {
                selection.c1
            };
            (selection.r0, selection.c0, r1, c1)
        };
        if r1 <= r0 || r1 > MAX_ROW || c1 < c0 {
            return Err("Select a table with a header row and at least one row under it.".into());
        }
        let filter = Filter {
            r0,
            c0,
            r1,
            c1,
            ..Filter::default()
        };
        self.filters.insert(id, filter);
        self.view += 1;
        Ok(())
    }

    pub fn set_column_filter(&mut self, sheet: u32, col: i32, excluded: Vec<String>) -> Res<()> {
        let id = self.sheet_id(sheet);
        let filter = self
            .filters
            .get_mut(&id)
            .ok_or("There is no filter on this sheet.")?;
        if excluded.is_empty() {
            filter.excluded.remove(&col);
        } else {
            filter.excluded.insert(col, excluded.into_iter().collect());
        }
        self.refilter()?;
        self.view += 1;
        Ok(())
    }

    fn shown_text(&self, sheet: u32, r: i32, c: i32) -> Res<String> {
        self.model.get_formatted_cell_value(sheet, r, c)
    }

    /// Recomputes hidden rows, for instance after a sort or an undo.
    pub(crate) fn refilter(&mut self) -> Res<()> {
        let sheets = self.model.get_worksheets_properties();
        let mut filters = std::mem::take(&mut self.filters);
        filters.retain(|id, _| sheets.iter().any(|p| p.sheet_id == *id));
        for (id, filter) in &mut filters {
            let Some(sheet) = sheets.iter().position(|p| p.sheet_id == *id) else {
                continue;
            };
            filter.hidden.clear();
            filter.labels.clear();
            for (&c, values) in &filter.excluded {
                let mut seen = HashSet::new();
                let mut first = Vec::new();
                let mut shown = 0;
                for r in filter.r0 + 1..=filter.r1 {
                    let text = self.shown_text(sheet as u32, r, c)?;
                    if seen.contains(&text) {
                        continue;
                    }
                    if !values.contains(&text) {
                        shown += 1;
                        if first.len() < 2 {
                            first.push(text.clone());
                        }
                    }
                    seen.insert(text);
                }
                filter.labels.insert(c, (first, shown, seen.len()));
            }
            for r in filter.r0 + 1..=filter.r1 {
                for (&c, values) in &filter.excluded {
                    if values.contains(&self.shown_text(sheet as u32, r, c)?) {
                        filter.hidden.insert(r);
                        break;
                    }
                }
            }
        }
        self.filters = filters;
        Ok(())
    }

    pub(crate) fn shift_filter(&mut self, sheet: u32, op: &str, at: i32, count: i32) {
        let id = self.sheet_id(sheet);
        if let Some(filter) = self.filters.get_mut(&id) {
            if !filter.shift(op, at, count) {
                self.filters.remove(&id);
            }
        }
    }

    /// The choices for one column, among rows the other columns leave visible.
    pub fn filter_values(&self, sheet: u32, col: i32) -> Res<Vec<FilterValue>> {
        let filter = self
            .filter(sheet)
            .ok_or("There is no filter on this sheet.")?;
        let mut found: HashMap<String, (usize, Option<f64>)> = HashMap::new();
        'rows: for r in filter.r0 + 1..=filter.r1 {
            for (&c, values) in &filter.excluded {
                if c != col && values.contains(&self.shown_text(sheet, r, c)?) {
                    continue 'rows;
                }
            }
            let text = self.shown_text(sheet, r, col)?;
            if found.len() >= MAX_VALUES && !found.contains_key(&text) {
                continue;
            }
            let model = self.model.get_model();
            let number = match model.get_cell_value_by_index(sheet, r, col)? {
                CellValue::Number(n) => Some(n),
                _ => None,
            };
            found.entry(text).or_insert((0, number)).0 += 1;
        }
        let excluded = filter.excluded.get(&col);
        let mut out: Vec<(Option<f64>, FilterValue)> = found
            .into_iter()
            .map(|(value, (count, number))| {
                let shown = !excluded.is_some_and(|e| e.contains(&value));
                (
                    number,
                    FilterValue {
                        value,
                        count,
                        shown,
                    },
                )
            })
            .collect();
        // Numbers in numeric order, then text, then blanks.
        out.sort_by(|(a, x), (b, y)| {
            x.value
                .is_empty()
                .cmp(&y.value.is_empty())
                .then_with(|| b.is_some().cmp(&a.is_some()))
                .then_with(|| a.unwrap_or(0.0).total_cmp(&b.unwrap_or(0.0)))
                .then_with(|| x.value.to_lowercase().cmp(&y.value.to_lowercase()))
        });
        Ok(out.into_iter().map(|(_, v)| v).collect())
    }

    /// What the grid needs to draw the header buttons and the row count.
    pub(crate) fn filter_view(&self, sheet: u32) -> Value {
        match self.filter(sheet) {
            None => Value::Null,
            Some(f) => {
                let total = (f.r1 - f.r0).max(0) as usize;
                let chips: Vec<Value> = f
                    .labels
                    .iter()
                    .map(|(&col, (first, shown, of))| {
                        let title = self.shown_text(sheet, f.r0, col).unwrap_or_default();
                        json!({ "col": col, "title": title, "values": first, "shown": shown, "of": of })
                    })
                    .collect();
                json!({
                    "r0": f.r0, "c0": f.c0, "r1": f.r1, "c1": f.c1,
                    "active": f.excluded.keys().collect::<Vec<_>>(),
                    "excluded": f.excluded,
                    "chips": chips,
                    "total": total,
                    "shown": total.saturating_sub(f.hidden.len()),
                })
            }
        }
    }
}
