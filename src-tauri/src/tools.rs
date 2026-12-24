//! Smaller tools over a sheet: moving by blocks, finding and replacing, sums, a column's summary,
//! turning text into dates and numbers, and colour rules.
use std::collections::HashMap;

use chrono::NaiveDate;
use ironcalc_base::cell::CellValue;
use ironcalc_base::cf_types::CfRuleInput;
use serde::Serialize;
use serde_json::{json, Value};

use crate::doc::{Doc, Range, Res, MAX_COL, MAX_ROW};
use crate::query::{self, column_index};

pub fn cell_name(r: i32, c: i32) -> String {
    let (mut c, mut name) = (c, String::new());
    while c > 0 {
        name.insert(0, (b'A' + ((c - 1) % 26) as u8) as char);
        c = (c - 1) / 26;
    }
    format!("{name}{r}")
}

/// `B4`, `B` or `4`, as an optional row and column.
fn corner(text: &str) -> Option<(Option<i32>, Option<i32>)> {
    let text = text.trim().replace('$', "");
    let split = text
        .find(|ch: char| !ch.is_ascii_alphabetic())
        .unwrap_or(text.len());
    let (letters, digits) = text.split_at(split);
    let col = match letters {
        "" => None,
        _ => Some(column_index(letters).filter(|c| *c <= MAX_COL)?),
    };
    let row = match digits {
        "" => None,
        _ => Some(digits.parse().ok().filter(|r| (1..=MAX_ROW).contains(r))?),
    };
    (row.is_some() || col.is_some()).then_some((row, col))
}

/// Reads `B4:D9`, `B4`, `B:D` or `4:9`.
pub fn parse_range(sheet: u32, text: &str) -> Res<Range> {
    let (a, b) = text.split_once(':').unwrap_or((text, text));
    let parsed = (|| {
        let ((r0, c0), (r1, c1)) = (corner(a)?, corner(b)?);
        if r0.is_some() != r1.is_some() || c0.is_some() != c1.is_some() {
            return None;
        }
        let (r0, r1) = (r0.unwrap_or(1), r1.unwrap_or(MAX_ROW));
        let (c0, c1) = (c0.unwrap_or(1), c1.unwrap_or(MAX_COL));
        Some(Range {
            sheet,
            r0: r0.min(r1),
            c0: c0.min(c1),
            r1: r0.max(r1),
            c1: c0.max(c1),
        })
    })();
    parsed.ok_or_else(|| format!("\"{text}\" is not a range. Use a form like B4:D9, B:D or 4:9."))
}

pub fn sheet_index(doc: &Doc, name: Option<&str>) -> Res<u32> {
    let sheets = doc.sheets();
    let Some(name) = name else {
        return sheets
            .iter()
            .find(|s| !s.hidden)
            .map(|s| s.index)
            .ok_or("There are no sheets.".into());
    };
    sheets
        .iter()
        .find(|s| s.name.eq_ignore_ascii_case(name))
        .map(|s| s.index)
        .ok_or_else(|| {
            let names: Vec<&str> = sheets.iter().map(|s| s.name.as_str()).collect();
            format!("No sheet \"{name}\". Sheets: {}", names.join(", "))
        })
}


#[derive(Serialize)]
pub struct Matches {
    /// Sheet, row and column, in reading order.
    pub cells: Vec<(u32, i32, i32)>,
    pub total: usize,
}

const MAX_MATCHES: usize = 20_000;

/// Replaces every `needle`, whatever its case. Returns nothing if it is not there.
fn swap(text: &str, needle: &str, with: &str) -> Option<String> {
    let folded: Vec<char> = needle.chars().flat_map(char::to_lowercase).collect();
    let chars: Vec<char> = text.chars().collect();
    let (mut out, mut i, mut found) = (String::new(), 0, false);
    while i < chars.len() {
        let mut taken = 0;
        let mut seen = Vec::new();
        while seen.len() < folded.len() && i + taken < chars.len() {
            seen.extend(chars[i + taken].to_lowercase());
            taken += 1;
        }
        if seen == folded {
            out.push_str(with);
            i += taken;
            found = true;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    found.then_some(out)
}

impl Doc {
    fn filled(&self, sheet: u32, r: i32, c: i32) -> Res<bool> {
        Ok(self.kind(sheet, r, c)? != "empty")
    }

    /// Where ⌘ and an arrow key go: the end of this block of data, or the start of the next one.
    pub fn edge(&self, sheet: u32, r: i32, c: i32, dr: i32, dc: i32) -> Res<(i32, i32)> {
        let (rows, cols) = self.used(sheet)?;
        let ws = self.model.get_model().workbook.worksheet(sheet)?;
        let shut: std::collections::HashSet<i32> =
            ws.rows.iter().filter(|k| k.hidden).map(|k| k.r).collect();
        let step = |(mut r, mut c): (i32, i32)| loop {
            r += dr;
            c += dc;
            if !(1..=MAX_ROW).contains(&r) || !(1..=MAX_COL).contains(&c) {
                return None;
            }
            if dr == 0 || !(self.is_hidden(sheet, r) || shut.contains(&r)) {
                return Some((r, c));
            }
        };
        let limit = match (dr, dc) {
            (1, _) => (MAX_ROW, c),
            (-1, _) => (1, c),
            (_, 1) => (r, MAX_COL),
            _ => (r, 1),
        };
        let outside = |(r, c): (i32, i32)| (dr > 0 && r > rows) || (dc > 0 && c > cols);
        let Some(mut at) = step((r, c)) else {
            return Ok((r, c));
        };
        if self.filled(sheet, r, c)? && self.filled(sheet, at.0, at.1)? {
            while let Some(next) = step(at) {
                if !self.filled(sheet, next.0, next.1)? {
                    break;
                }
                at = next;
            }
            return Ok(at);
        }
        loop {
            if outside(at) {
                return Ok(limit);
            }
            if self.filled(sheet, at.0, at.1)? {
                return Ok(at);
            }
            match step(at) {
                Some(next) => at = next,
                None => return Ok(at),
            }
        }
    }

    /// What the address box means: `B4:D9`, `Orders!B4`, a sheet's name or a defined name.
    pub fn place(&self, sheet: u32, text: &str) -> Res<Range> {
        let text = text.trim().trim_start_matches('=');
        let (on, cells) = match text.rsplit_once('!') {
            Some((name, cells)) => {
                let name = name.trim().trim_matches('\'').replace("''", "'");
                (sheet_index(self, Some(&name))?, cells)
            }
            None => (sheet, text),
        };
        // "Qty" and "Tax" are columns too, but nobody means those.
        let word = text.len() > 2 && text.chars().all(|c| c.is_ascii_alphabetic());
        if let Some(range) = parse_range(on, cells).ok().filter(|_| !word) {
            return Ok(range);
        }
        if let Some(s) = self
            .sheets()
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(text))
        {
            if s.hidden {
                return Err(format!("The sheet {} is hidden.", s.name));
            }
            return parse_range(s.index, "A1");
        }
        for (name, _, formula) in self.model.get_model().get_defined_name_list() {
            if name.eq_ignore_ascii_case(text) && formula.contains('!') {
                return self.place(sheet, &formula);
            }
        }
        Err(format!(
            "There is no cell, range or sheet called “{text}”."
        ))
    }

    /// Cells whose text, as shown or as typed, has `query` in it.
    pub fn find_all(&self, query: &str, only: Option<u32>) -> Res<Matches> {
        let needle = query.to_lowercase();
        let mut out = Matches {
            cells: Vec::new(),
            total: 0,
        };
        if needle.is_empty() {
            return Ok(out);
        }
        for info in self.sheets() {
            if info.hidden || only.is_some_and(|s| s != info.index) {
                continue;
            }
            let sheet = info.index;
            let ws = self.model.get_model().workbook.worksheet(sheet)?;
            let mut places: Vec<(i32, i32)> =
                ws.sheet_data.cells().map(|(r, c, _)| (r, c)).collect();
            places.sort_unstable();
            for (r, c) in places {
                if self.is_hidden(sheet, r) || !self.filled(sheet, r, c)? {
                    continue;
                }
                let shown = self.model.get_formatted_cell_value(sheet, r, c)?;
                if shown.to_lowercase().contains(&needle)
                    || self.content(sheet, r, c)?.to_lowercase().contains(&needle)
                {
                    out.total += 1;
                    if out.cells.len() < MAX_MATCHES {
                        out.cells.push((sheet, r, c));
                    }
                }
            }
        }
        Ok(out)
    }

    /// Replaces text in one cell or in every match, as one undo step. Formulas are left alone.
    /// Returns how many cells changed.
    pub fn replace(
        &mut self,
        query: &str,
        with: &str,
        sheet: Option<u32>,
        cell: Option<(u32, i32, i32)>,
    ) -> Res<usize> {
        let targets = match cell {
            Some(at) => vec![at],
            None => self.find_all(query, sheet)?.cells,
        };
        let mut cells = Vec::new();
        for (sheet, r, c) in targets {
            let content = self.content(sheet, r, c)?;
            if content.starts_with('=') {
                continue;
            }
            let (quote, body) = match content.strip_prefix('\'') {
                Some(body) => ("'", body),
                None => ("", content.as_str()),
            };
            if let Some(text) = swap(body, query, with) {
                cells.push((sheet, r, c, format!("{quote}{text}")));
            }
        }
        self.type_all(&cells)?;
        Ok(cells.len())
    }

    /// Types into many cells, on any sheets, as one undo step.
    pub fn type_all(&mut self, cells: &[(u32, i32, i32, String)]) -> Res<()> {
        self.action(|m, n| {
            for (sheet, r, c, value) in cells {
                m.set_user_input(*sheet, *r, *c, value)?;
                *n += 1;
            }
            Ok(())
        })
    }

    /// The sums AutoSum offers: one next to a single cell, or one under each selected column.
    /// `op` is sum, average, count, min or max.
    pub fn auto_sum(&self, range: Range, op: &str) -> Res<Vec<(u32, i32, i32, String)>> {
        let sheet = range.sheet;
        let number = |r: i32, c: i32| Ok::<bool, String>(self.kind(sheet, r, c)? == "number");
        let (name, code) = match op {
            "average" => ("AVERAGE", 101),
            "count" => ("COUNT", 102),
            "min" => ("MIN", 105),
            "max" => ("MAX", 104),
            _ => ("SUM", 109),
        };
        let sum = |r0: i32, c0: i32, r1: i32, c1: i32| {
            // Under a filter, only what is on screen counts.
            let name = if self.has_hidden(sheet, r0, r1) {
                format!("SUBTOTAL({code},")
            } else {
                format!("{name}(")
            };
            format!("={name}{}:{})", cell_name(r0, c0), cell_name(r1, c1))
        };
        if range.r0 == range.r1 && range.c0 == range.c1 {
            let (r, c) = (range.r0, range.c0);
            let run = |dr: i32, dc: i32| -> Res<Option<(i32, i32)>> {
                let (mut at, mut end) = ((r + dr, c + dc), None);
                while at.0 >= 1 && at.1 >= 1 && number(at.0, at.1)? {
                    // A sum already there is where the next block starts.
                    let text = self.content(sheet, at.0, at.1)?.to_uppercase();
                    let total = ["=SUM(", "=SUBTOTAL(", "=AVERAGE(", "=COUNT(", "=MIN(", "=MAX("].iter().any(|t| text.starts_with(t));
                    if total && end.is_some() {
                        break;
                    }
                    end = Some(at);
                    at = (at.0 + dr, at.1 + dc);
                }
                Ok(end)
            };
            let formula = match (run(-1, 0)?, run(0, -1)?) {
                (Some((top, _)), _) => sum(top, c, r - 1, c),
                (None, Some((_, left))) => sum(r, left, r, c - 1),
                _ => format!("={name}()"),
            };
            return Ok(vec![(sheet, r, c, formula)]);
        }
        let range = self.clamp_to_used(range)?;
        if range.r0 == range.r1 {
            let mut target = range.c1;
            if self.filled(sheet, range.r0, range.c1)? {
                target += 1;
            }
            let formula = sum(range.r0, range.c0, range.r0, target - 1);
            return self.vacant(vec![(sheet, range.r0, target, formula)]);
        }
        let mut bottom = range.r1;
        let mut blank = true;
        for c in range.c0..=range.c1 {
            blank &= !self.filled(sheet, range.r1, c)?;
        }
        if blank {
            bottom -= 1;
        }
        let mut out = Vec::new();
        for c in range.c0..=range.c1 {
            let mut any = false;
            for r in range.r0..=bottom {
                any |= number(r, c)?;
            }
            if any {
                out.push((sheet, bottom + 1, c, sum(range.r0, c, bottom, c)));
            }
        }
        if out.is_empty() {
            return Err("There are no numbers in the selection to add up.".into());
        }
        self.vacant(out)
    }

    fn vacant(&self, cells: Vec<(u32, i32, i32, String)>) -> Res<Vec<(u32, i32, i32, String)>> {
        for (sheet, r, c, _) in &cells {
            if self.filled(*sheet, *r, *c)? {
                return Err(format!(
                    "{} is not empty. Pick an empty cell and add the sum there.",
                    cell_name(*r, *c)
                ));
            }
        }
        Ok(cells)
    }

    /// The table a column belongs to at row `r`, or its used cells if it is not in one.
    fn column_range(&self, sheet: u32, r: i32, c: i32) -> Res<(Range, bool)> {
        let tables = query::tables(self)?;
        let near = tables
            .iter()
            .map(|t| t.range)
            .filter(|t| t.sheet == sheet && t.c0 <= c && c <= t.c1)
            .min_by_key(|t| {
                if (t.r0..=t.r1).contains(&r) {
                    0
                } else {
                    (t.r0 - r).abs().min((t.r1 - r).abs())
                }
            });
        if let Some(t) = near {
            return Ok((
                Range {
                    c0: c,
                    c1: c,
                    ..t
                },
                true,
            ));
        }
        let (rows, _) = self.used(sheet)?;
        Ok((
            Range {
                sheet,
                r0: 1,
                c0: c,
                r1: rows,
                c1: c,
            },
            false,
        ))
    }

    /// Totals, blanks, repeats and the most common values of a column.
    pub fn column_summary(&self, sheet: u32, r: i32, c: i32) -> Res<Value> {
        let (range, titled) = self.column_range(sheet, r, c)?;
        let show = |r: i32| self.model.get_formatted_cell_value(sheet, r, c);
        let first = if titled { range.r0 + 1 } else { range.r0 };
        let mut values: HashMap<String, (usize, String)> = HashMap::new();
        let (mut rows, mut blanks, mut hidden) = (0usize, 0usize, 0usize);
        let (mut sum, mut numbers) = (0.0, 0usize);
        let (mut low, mut high): (Option<(f64, i32)>, Option<(f64, i32)>) = (None, None);
        for r in first..=range.r1 {
            if self.is_hidden(sheet, r) {
                hidden += 1;
                continue;
            }
            rows += 1;
            let text = show(r)?;
            if text.trim().is_empty() {
                blanks += 1;
                continue;
            }
            values
                .entry(text.trim().to_lowercase())
                .or_insert((0, text.trim().to_string()))
                .0 += 1;
            if self.kind(sheet, r, c)? == "number" {
                if let Some(n) = query::raw(self, sheet, r, c)?.as_f64() {
                    numbers += 1;
                    sum += n;
                    if low.is_none_or(|(m, _)| n < m) {
                        low = Some((n, r));
                    }
                    if high.is_none_or(|(m, _)| n > m) {
                        high = Some((n, r));
                    }
                }
            }
        }
        let filled = rows - blanks;
        let kind = if titled {
            query::column_kind(self, range, c)?
        } else if numbers * 2 > filled {
            "number"
        } else {
            "text"
        };
        let distinct = values.len();
        let repeated = values.values().filter(|(n, _)| *n > 1).count();
        let mut top: Vec<(usize, String)> = values.into_values().collect();
        top.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        top.truncate(5);
        Ok(json!({
            "range": range,
            "name": if titled { show(range.r0)? } else { String::new() },
            "table": titled,
            "kind": kind,
            "rows": rows,
            "filled": filled,
            "blanks": blanks,
            "hidden": hidden,
            "numbers": numbers,
            "sum": sum,
            "average": (numbers > 0).then(|| sum / numbers as f64),
            "min": low.map(|(_, r)| show(r)).transpose()?,
            "max": high.map(|(_, r)| show(r)).transpose()?,
            "distinct": distinct,
            "repeated": repeated,
            "top": top.iter().map(|(n, v)| json!({ "value": v, "count": n })).collect::<Vec<_>>(),
        }))
    }

    /// Columns of text that read as dates or numbers.
    pub fn convertible(&self, sheet: u32) -> Res<Vec<Value>> {
        let mut out = Vec::new();
        for table in query::tables(self)? {
            if table.range.sheet != sheet {
                continue;
            }
            for c in table.range.c0..=table.range.c1 {
                let range = Range {
                    r0: table.range.r0 + 1,
                    c0: c,
                    c1: c,
                    ..table.range
                };
                // The first rows are enough to tell, and this runs after every edit.
                let sample = Range {
                    r1: range.r1.min(range.r0 + 299),
                    ..range
                };
                let plan = self.conversion(sample, None)?;
                if plan.found > 1 && plan.found * 5 >= plan.text * 4 {
                    out.push(json!({ "header": table.range.r0, "range": range, "kind": plan.kind }));
                }
            }
        }
        Ok(out)
    }

    /// What turning a column's text into dates or numbers would do.
    pub fn conversion(&self, range: Range, order: Option<&str>) -> Res<Conversion> {
        let range = self.clamp_to_used(range)?;
        let mut cells = Vec::new();
        for r in range.r0..=range.r1 {
            for c in range.c0..=range.c1 {
                if self.kind(range.sheet, r, c)? != "text"
                    || self.content(range.sheet, r, c)?.starts_with('=')
                {
                    continue;
                }
                if let CellValue::String(s) = self
                    .model
                    .get_model()
                    .get_cell_value_by_index(range.sheet, r, c)?
                {
                    if !s.trim().is_empty() {
                        cells.push((r, c, s));
                    }
                }
            }
        }
        Ok(Conversion::new(cells, order))
    }

    pub fn convert(&mut self, range: Range, order: Option<&str>) -> Res<()> {
        let plan = self.conversion(range, order)?;
        if plan.found == 0 {
            return Err("There is no text here that reads as a date or a number.".into());
        }
        let sheet = range.sheet;
        self.action(|m, n| {
            for (r, c, _, value) in &plan.cells {
                let Some((value, format)) = value else {
                    continue;
                };
                let area = Range {
                    sheet,
                    r0: *r,
                    c0: *c,
                    r1: *r,
                    c1: *c,
                }
                .area();
                m.update_range_style(&area, "num_fmt", format)?;
                *n += 1;
                m.set_user_input(sheet, *r, *c, &value.to_string())?;
                *n += 1;
                // Typing a number may pick a format of its own.
                m.update_range_style(&area, "num_fmt", format)?;
                *n += 1;
            }
            Ok(())
        })
    }

    pub fn add_rule(&mut self, range: Range, rule: CfRuleInput) -> Res<()> {
        let range = self.clamp_to_used(range)?;
        let area = format!(
            "{}:{}",
            cell_name(range.r0, range.c0),
            cell_name(range.r1, range.c1)
        );
        self.action(|m, n| {
            m.add_conditional_formatting(range.sheet, &area, rule)?;
            *n += 1;
            Ok(())
        })
    }

    pub fn rules(&self, sheet: u32) -> Res<Value> {
        let list = self.model.get_conditional_formatting_list(sheet)?;
        Ok(json!(list))
    }
}

type Converted = (i32, i32, String, Option<(f64, String)>);

/// Text cells and what each would become.
pub struct Conversion {
    pub kind: &'static str,
    /// `dmy`, `mdy` or `ymd`, for dates written with numbers only.
    pub order: Option<&'static str>,
    /// Nothing in the column tells the day from the month.
    pub ambiguous: bool,
    pub text: usize,
    pub found: usize,
    pub cells: Vec<Converted>,
}

impl Conversion {
    fn new(cells: Vec<(i32, i32, String)>, order: Option<&str>) -> Conversion {
        let read = |day_first: bool| -> Vec<Option<(f64, String)>> {
            cells
                .iter()
                .map(|(_, _, s)| date(s, day_first).map(|(n, f)| (n, f.to_string())))
                .collect()
        };
        let count = |v: &[Option<(f64, String)>]| v.iter().flatten().count();
        let (dmy, mdy) = (read(true), read(false));
        let numbers: Vec<Option<(f64, String)>> =
            cells.iter().map(|(_, _, s)| amount(s)).collect();
        let dates = count(&dmy).max(count(&mdy));
        let (kind, order, ambiguous, values) = if dates >= count(&numbers) && dates > 0 {
            // A day above 12 settles which number is the month.
            let differ = dmy.iter().zip(&mdy).any(|(a, b)| a != b);
            let day_first = match order {
                Some(o) => o != "mdy",
                None => count(&dmy) >= count(&mdy),
            };
            let unsure = differ && count(&dmy) == count(&mdy);
            let name = differ.then_some(if day_first { "dmy" } else { "mdy" });
            ("date", name, unsure, if day_first { dmy } else { mdy })
        } else {
            ("number", None, false, numbers)
        };
        Conversion {
            kind,
            order,
            ambiguous,
            text: cells.len(),
            found: count(&values),
            cells: cells
                .into_iter()
                .zip(values)
                .map(|((r, c, s), v)| (r, c, s, v))
                .collect(),
        }
    }

    /// The first few changes, and the first few cells that would stay as they are.
    pub fn view(&self) -> Value {
        let after = |v: &(f64, String)| {
            ironcalc_base::formatter::format::format_number(
                v.0,
                // The month by name, so a swapped day and month is easy to spot.
                &if self.kind == "date" {
                    v.1.replace("dd/mm/yyyy", "d mmm yyyy").replace("mm/dd/yyyy", "d mmm yyyy")
                } else {
                    v.1.clone()
                },
                ironcalc_base::locale::get_locale("en").unwrap_or_else(|_| {
                    ironcalc_base::locale::get_default_locale()
                }),
            )
            .text
        };
        let samples: Vec<Value> = self
            .cells
            .iter()
            .filter_map(|(_, _, s, v)| Some(json!([s, after(v.as_ref()?)])))
            .take(5)
            .collect();
        let left: Vec<&String> = self
            .cells
            .iter()
            .filter(|k| k.3.is_none())
            .map(|k| &k.2)
            .take(3)
            .collect();
        json!({ "kind": self.kind, "order": self.order, "ambiguous": self.ambiguous,
            "text": self.text, "found": self.found, "samples": samples, "left": left })
    }
}

const MONTHS: [&str; 12] = [
    "january", "february", "march", "april", "may", "june", "july", "august", "september",
    "october", "november", "december",
];

/// A date written as text, as a spreadsheet date with the format closest to how it was written.
pub(crate) fn date(text: &str, day_first: bool) -> Option<(f64, &'static str)> {
    let text = text.trim();
    let (body, time) = match text.find([':']) {
        Some(colon) => {
            let cut = text[..colon].rfind([' ', 'T'])?;
            (&text[..cut], Some(text[cut + 1..].trim_end_matches('Z')))
        }
        None => (text, None),
    };
    let parts: Vec<&str> = body
        .split(['-', '/', '.', ' ', ','])
        .filter(|p| !p.is_empty())
        .collect();
    let [a, b, c] = parts.as_slice() else {
        return None;
    };
    let month = |s: &str| {
        let s = s.to_lowercase();
        (s.len() >= 3)
            .then(|| {
                MONTHS
                    .iter()
                    .position(|m| m.starts_with(&s) || (s == "sept" && *m == "september"))
            })
            .flatten()
            .map(|i| i as u32 + 1)
    };
    let digits = |s: &str| -> Option<u32> {
        s.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| s.parse().ok())
            .flatten()
    };
    let day = |s: &str| {
        let s = s.to_lowercase();
        let s = ["st", "nd", "rd", "th"]
            .iter()
            .find_map(|e| s.strip_suffix(e).map(String::from))
            .unwrap_or(s);
        digits(&s).filter(|_| s.len() <= 2)
    };
    let year = |s: &str| match (s.len(), digits(s)?) {
        (4, y) => Some(y as i32),
        // The way Excel reads two digits.
        (2, y) => Some(if y < 30 { 2000 } else { 1900 } + y as i32),
        _ => None,
    };
    let (y, m, d, format) = if let Some(m) = month(b) {
        match a.len() {
            4 => (year(a)?, m, day(c)?, "yyyy-mm-dd"),
            _ => (year(c)?, m, day(a)?, "dd-mmm-yyyy"),
        }
    } else if let Some(m) = month(a) {
        (year(c)?, m, day(b)?, "mmm d, yyyy")
    } else if a.len() == 4 {
        (year(a)?, day(b)?, day(c)?, "yyyy-mm-dd")
    } else if day_first {
        (year(c)?, day(b)?, day(a)?, "dd/mm/yyyy")
    } else {
        (year(c)?, day(a)?, day(b)?, "mm/dd/yyyy")
    };
    let days = (NaiveDate::from_ymd_opt(y, m, d)? - NaiveDate::from_ymd_opt(1899, 12, 30)?)
        .num_days() as f64;
    // Before March 1900 the two calendars differ.
    if days < 61.0 {
        return None;
    }
    let Some(time) = time else {
        return Some((days, format));
    };
    let clock = time.to_lowercase();
    let (clock, shift) = match (clock.strip_suffix("pm"), clock.strip_suffix("am")) {
        (Some(t), _) => (t.trim().to_string(), Some(12)),
        (_, Some(t)) => (t.trim().to_string(), Some(0)),
        _ => (clock, None),
    };
    let mut units = clock.split(':').map(|p| p.parse::<f64>().ok());
    let mut hour = units.next()??;
    let minute = units.next()??;
    let second = units.next().unwrap_or(Some(0.0))?;
    if let Some(shift) = shift {
        hour = hour % 12.0 + f64::from(shift);
    }
    if units.next().is_some() || hour > 23.0 || minute > 59.0 || second >= 60.0 {
        return None;
    }
    let part = (hour * 3600.0 + minute * 60.0 + second) / 86400.0;
    Some((days + part, "yyyy-mm-dd hh:mm:ss"))
}

/// A number written as text: `1,23,456.50`, `₹ 500`, `(1,200)`, `12%`.
fn amount(text: &str) -> Option<(f64, String)> {
    let text = text.trim().replace(['\u{a0}', '\u{202f}'], " ");
    let digits = text.trim_start_matches(['+', '-']);
    // Account numbers and codes: 007, or more digits than a number can hold.
    let count = text.chars().filter(char::is_ascii_digit).count();
    let coded = digits.len() > 1
        && digits.starts_with('0')
        && digits.as_bytes()[1].is_ascii_digit();
    if count == 0 || count > 15 || coded {
        return None;
    }
    let (body, negative) = match text.strip_prefix('(').and_then(|t| t.strip_suffix(')')) {
        Some(inner) => (inner.trim().to_string(), true),
        None => (text, false),
    };
    let (body, percent) = match body.strip_suffix('%') {
        Some(b) => (b.trim().to_string(), true),
        None => (body, false),
    };
    let (body, minus) = match body.strip_prefix('-').or(body.strip_suffix('-')) {
        Some(b) => (b.trim().to_string(), true),
        None => (body.trim_start_matches('+').to_string(), false),
    };
    let mut body = body.as_str();
    for sign in ["₹", "$", "€", "£", "¥", "Rs.", "Rs", "INR", "USD", "EUR", "GBP"] {
        body = body.strip_prefix(sign).unwrap_or(body);
        body = body.strip_suffix(sign).unwrap_or(body);
    }
    let body = body.trim();
    let (whole, part) = body.split_once('.').unwrap_or((body, ""));
    let groups: Vec<&str> = whole.split(',').collect();
    let grouped = groups.len() > 1;
    let tidy = groups
        .iter()
        .all(|g| g.bytes().all(|b| b.is_ascii_digit()))
        && part.bytes().all(|b| b.is_ascii_digit())
        && (!grouped
            || (groups.last().is_some_and(|g| g.len() == 3)
                && !groups[0].is_empty()
                && groups[0].len() <= 3
                && groups[1..].iter().all(|g| g.len() == 2 || g.len() == 3)));
    if !tidy {
        return None;
    }
    let mut n: f64 = format!("{}.{part}0", groups.concat()).parse().ok()?;
    if percent {
        n /= 100.0;
    }
    if negative != minus {
        n = -n;
    }
    let zeros = "0".repeat(part.len().min(6));
    let format = match (percent, grouped, part.is_empty()) {
        (true, _, true) => "0%".into(),
        (true, _, false) => format!("0.{zeros}%"),
        (_, true, true) => "#,##0".into(),
        (_, true, false) => format!("#,##0.{zeros}"),
        (_, false, true) => "general".into(),
        _ => format!("0.{zeros}"),
    };
    Some((n, format))
}

#[cfg(test)]
#[path = "tools_tests.rs"]
mod tests;
