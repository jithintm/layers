use std::cmp::Ordering;
use std::collections::HashMap;

use ironcalc_base::cell::CellValue;
use ironcalc_base::expressions::types::Area;
use ironcalc_base::types::CellType;
use ironcalc_base::{BorderArea, Model, UserModel};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::filter::Filters;

pub const MAX_ROW: i32 = 1_048_576;
pub const MAX_COL: i32 = 16_384;
const MAX_EDIT_CELLS: i64 = 200_000;

pub type Res<T> = Result<T, String>;

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Range {
    pub sheet: u32,
    pub r0: i32,
    pub c0: i32,
    pub r1: i32,
    pub c1: i32,
}

impl Range {
    fn area(&self) -> Area {
        Area {
            sheet: self.sheet,
            row: self.r0,
            column: self.c0,
            width: self.c1 - self.c0 + 1,
            height: self.r1 - self.r0 + 1,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct SortKey {
    pub column: i32,
    pub ascending: bool,
}

#[derive(Debug, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Edit {
    Input {
        sheet: u32,
        r: i32,
        c: i32,
        value: String,
    },
    Clear {
        range: Range,
        what: String,
    },
    Style {
        range: Range,
        path: String,
        value: String,
    },
    Border {
        range: Range,
        kind: String,
    },
    Structure {
        sheet: u32,
        op: String,
        at: i32,
        count: i32,
    },
    Resize {
        sheet: u32,
        column: bool,
        from: i32,
        to: i32,
        size: f64,
    },
    Merge {
        range: Range,
        merge: bool,
    },
    Fill {
        source: Range,
        to_row: i32,
        to_col: i32,
    },
    Sheet {
        op: String,
        sheet: u32,
        name: String,
    },
    Sort {
        range: Range,
        keys: Vec<SortKey>,
        header: bool,
    },
    /// Turns the sheet's filter on for `range`, or off.
    Filter {
        range: Range,
    },
    FilterColumn {
        sheet: u32,
        col: i32,
        excluded: Vec<String>,
    },
    Paste {
        sheet: u32,
        r: i32,
        c: i32,
        text: String,
    },
    Undo,
    Redo,
}

#[derive(Serialize)]
pub struct CellView {
    pub r: i32,
    pub c: i32,
    pub t: String,
    pub k: &'static str,
    pub s: Value,
}

#[derive(Serialize)]
pub struct SheetInfo {
    pub index: u32,
    pub name: String,
    pub hidden: bool,
}

struct Copied {
    cut: bool,
    text: String,
    sheet: u32,
    range: (i32, i32, i32, i32),
    data: Value,
}

/// One undo step: how many engine steps it took, and the filters to put back with it.
struct Step {
    engine: usize,
    filters: Option<Filters>,
}

pub struct Doc {
    pub model: UserModel<'static>,
    undo: Vec<Step>,
    redo: Vec<Step>,
    pub(crate) filters: Filters,
    /// Counts changes to what is shown that do not change the workbook.
    pub view: u64,
    pub revision: u64,
    pub saved_revision: u64,
    copied: Option<Copied>,
}

impl Doc {
    pub fn new(model: Model<'static>) -> Doc {
        let mut model = UserModel::from_model(model);
        model.evaluate();
        Doc {
            model,
            undo: Vec::new(),
            redo: Vec::new(),
            filters: Filters::new(),
            view: 0,
            revision: 0,
            saved_revision: 0,
            copied: None,
        }
    }

    pub fn blank() -> Res<Doc> {
        Ok(Doc::new(Model::new_empty("Untitled", "en", "UTC", "en")?))
    }

    pub fn apply(&mut self, edit: Edit) -> Res<()> {
        match edit {
            Edit::Input { sheet, r, c, value } => self.set_input(sheet, r, c, &value),
            Edit::Clear { range, what } => self.clear(range, &what),
            Edit::Style { range, path, value } => self.set_style(range, &path, &value),
            Edit::Border { range, kind } => self.set_border(range, &kind),
            Edit::Structure {
                sheet,
                op,
                at,
                count,
            } => self.structure(sheet, &op, at, count),
            Edit::Resize {
                sheet,
                column,
                from,
                to,
                size,
            } => self.resize(sheet, column, from, to, size),
            Edit::Merge { range, merge } => self.merge(range, merge),
            Edit::Fill {
                source,
                to_row,
                to_col,
            } => self.fill(source, to_row, to_col),
            Edit::Sheet { op, sheet, name } => self.sheet_op(&op, sheet, &name),
            Edit::Sort {
                range,
                keys,
                header,
            } => self.sort(range, &keys, header),
            Edit::Filter { range } => self.toggle_filter(range),
            Edit::FilterColumn {
                sheet,
                col,
                excluded,
            } => self.set_column_filter(sheet, col, excluded),
            Edit::Paste { sheet, r, c, text } => {
                self.check_paste(sheet, r, &text)?;
                self.paste(sheet, r, c, &text)
            }
            Edit::Undo => self.undo(),
            Edit::Redo => self.redo(),
        }
    }

    pub fn dirty(&self) -> bool {
        self.revision != self.saved_revision
    }

    fn action<F>(&mut self, f: F) -> Res<()>
    where
        F: FnOnce(&mut UserModel<'static>, &mut usize) -> Res<()>,
    {
        let mut steps = 0;
        self.model.pause_evaluation();
        let result = f(&mut self.model, &mut steps);
        if result.is_err() {
            for _ in 0..steps {
                let _ = self.model.undo();
            }
        }
        self.model.resume_evaluation();
        self.model.evaluate();
        if result.is_ok() && steps > 0 {
            self.undo.push(Step {
                engine: steps,
                filters: None,
            });
            self.redo.clear();
            self.revision += 1;
        }
        result
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) -> Res<()> {
        let Some(mut step) = self.undo.pop() else {
            return Ok(());
        };
        self.model.pause_evaluation();
        for _ in 0..step.engine {
            self.model.undo()?;
        }
        self.model.resume_evaluation();
        self.model.evaluate();
        if let Some(filters) = step.filters.as_mut() {
            std::mem::swap(filters, &mut self.filters);
        }
        self.redo.push(step);
        self.refilter()?;
        self.revision += 1;
        Ok(())
    }

    pub fn redo(&mut self) -> Res<()> {
        let Some(mut step) = self.redo.pop() else {
            return Ok(());
        };
        self.model.pause_evaluation();
        for _ in 0..step.engine {
            self.model.redo()?;
        }
        self.model.resume_evaluation();
        self.model.evaluate();
        if let Some(filters) = step.filters.as_mut() {
            std::mem::swap(filters, &mut self.filters);
        }
        self.undo.push(step);
        self.refilter()?;
        self.revision += 1;
        Ok(())
    }

    pub fn sheets(&self) -> Vec<SheetInfo> {
        self.model
            .get_worksheets_properties()
            .into_iter()
            .enumerate()
            .map(|(i, p)| SheetInfo {
                index: i as u32,
                hidden: p.state != "visible",
                name: p.name,
            })
            .collect()
    }

    pub fn used(&self, sheet: u32) -> Res<(i32, i32)> {
        let d = self
            .model
            .get_model()
            .workbook
            .worksheet(sheet)?
            .dimension();
        Ok((d.max_row, d.max_column))
    }

    fn clamp_to_used(&self, mut range: Range) -> Res<Range> {
        let (rows, cols) = self.used(range.sheet)?;
        range.r1 = range.r1.min(rows.max(range.r0));
        range.c1 = range.c1.min(cols.max(range.c0));
        Ok(range)
    }

    fn check_size(range: &Range) -> Res<()> {
        let cells = (range.r1 - range.r0 + 1) as i64 * (range.c1 - range.c0 + 1) as i64;
        if cells > MAX_EDIT_CELLS {
            return Err(format!("That selection is too large ({cells} cells)."));
        }
        Ok(())
    }

    fn kind(&self, sheet: u32, r: i32, c: i32) -> Res<&'static str> {
        let model = self.model.get_model();
        if matches!(model.get_cell_value_by_index(sheet, r, c)?, CellValue::None) {
            return Ok("empty");
        }
        Ok(match model.get_cell_type(sheet, r, c)? {
            CellType::Number => "number",
            CellType::LogicalValue => "bool",
            CellType::ErrorValue => "error",
            _ => "text",
        })
    }

    pub fn cells(&self, range: Range) -> Res<Vec<CellView>> {
        let sheet = range.sheet;
        let mut out = Vec::new();
        for r in range.r0.max(1)..=range.r1.min(MAX_ROW) {
            if self.is_hidden(sheet, r) {
                continue;
            }
            for c in range.c0.max(1)..=range.c1.min(MAX_COL) {
                let style = self.model.get_extended_cell_style(sheet, r, c)?.style;
                let kind = self.kind(sheet, r, c)?;
                let plain = style == Default::default();
                if kind == "empty" && plain {
                    continue;
                }
                let mut s = serde_json::to_value(&style).map_err(|e| e.to_string())?;
                for (path, color) in [
                    ("/font/color", &style.font.color),
                    ("/fill/color", &style.fill.color),
                ] {
                    let resolved = self.model.resolve_color(color);
                    if let Some(slot) = s.pointer_mut(path) {
                        *slot = json!(resolved);
                    } else if !resolved.is_empty() {
                        let parent = &path[1..path.len() - 6];
                        s[parent]["color"] = json!(resolved);
                    }
                }
                let t = self.model.get_formatted_cell_value(sheet, r, c)?;
                out.push(CellView {
                    r,
                    c,
                    t,
                    k: kind,
                    s,
                });
            }
        }
        Ok(out)
    }

    pub fn layout(&self, sheet: u32) -> Res<Value> {
        let ws = self.model.get_model().workbook.worksheet(sheet)?;
        let (rows, cols) = self.used(sheet)?;
        let mut widths = HashMap::new();
        for col in &ws.cols {
            for c in col.min..=col.max.min(col.min + 2000) {
                widths.insert(c, self.model.get_column_width(sheet, c)?);
            }
        }
        let mut heights = HashMap::new();
        for row in &ws.rows {
            heights.insert(row.r, self.model.get_row_height(sheet, row.r)?);
        }
        for &row in self.filter(sheet).iter().flat_map(|f| &f.hidden) {
            heights.insert(row, 0.0);
        }
        Ok(json!({
            "rows": rows,
            "cols": cols,
            "defaultWidth": self.model.get_column_width(sheet, MAX_COL)?,
            "defaultHeight": self.model.get_row_height(sheet, MAX_ROW)?,
            "widths": widths,
            "heights": heights,
            "filter": self.filter_view(sheet),
            "frozenRows": self.model.get_frozen_rows_count(sheet)?,
            "frozenCols": self.model.get_frozen_columns_count(sheet)?,
            "merges": self.model.get_merged_cells(sheet)?.iter()
                .map(|m| [m.row, m.column, m.row + m.height - 1, m.column + m.width - 1])
                .collect::<Vec<_>>(),
        }))
    }

    pub fn content(&self, sheet: u32, r: i32, c: i32) -> Res<String> {
        self.model.get_cell_content(sheet, r, c)
    }

    pub fn set_input(&mut self, sheet: u32, r: i32, c: i32, value: &str) -> Res<()> {
        if self.content(sheet, r, c)? == value {
            return Ok(());
        }
        let multiline = value.contains('\n') && !value.starts_with('=');
        self.action(|m, n| {
            m.set_user_input(sheet, r, c, value)?;
            *n += 1;
            if multiline {
                let cell = Range {
                    sheet,
                    r0: r,
                    c0: c,
                    r1: r,
                    c1: c,
                };
                m.update_range_style(&cell.area(), "alignment.wrap_text", "true")?;
                *n += 1;
            }
            Ok(())
        })
    }

    pub fn clear(&mut self, range: Range, what: &str) -> Res<()> {
        let spans = self.visible_spans(range);
        self.action(|m, n| {
            for span in spans {
                let area = span.area();
                match what {
                    "contents" => m.range_clear_contents(&area)?,
                    "formats" => m.range_clear_formatting(&area)?,
                    _ => m.range_clear_all(&area)?,
                }
                *n += 1;
            }
            Ok(())
        })
    }

    pub fn set_style(&mut self, range: Range, path: &str, value: &str) -> Res<()> {
        let spans = self.visible_spans(range);
        self.action(|m, n| {
            for span in spans {
                m.update_range_style(&span.area(), path, value)?;
                *n += 1;
            }
            Ok(())
        })
    }

    pub fn set_border(&mut self, range: Range, kind: &str) -> Res<()> {
        let range = self.clamp_border(range)?;
        let border: BorderArea = serde_json::from_value(json!({
            "item": { "style": "thin", "color": "#808080" },
            "type": kind,
        }))
        .map_err(|e| e.to_string())?;
        let spans = self.visible_spans(range);
        self.action(|m, n| {
            for span in spans {
                m.set_area_with_border(&span.area(), &border)?;
                *n += 1;
            }
            Ok(())
        })
    }

    fn clamp_border(&self, range: Range) -> Res<Range> {
        let range = if range.r1 == MAX_ROW || range.c1 == MAX_COL {
            self.clamp_to_used(range)?
        } else {
            range
        };
        Self::check_size(&range)?;
        Ok(range)
    }

    pub fn structure(&mut self, sheet: u32, op: &str, at: i32, count: i32) -> Res<()> {
        // With a filter on, deleting rows removes only the ones on screen, bottom first.
        let mut deletions = vec![(at, count)];
        if op == "deleteRows" {
            let rows = Range {
                sheet,
                r0: at,
                c0: 1,
                r1: at + count - 1,
                c1: 1,
            };
            deletions = self
                .visible_spans(rows)
                .iter()
                .rev()
                .map(|s| (s.r0, s.r1 - s.r0 + 1))
                .collect();
        }
        let filters = self.filters.clone();
        let before = self.revision;
        self.action(|m, n| {
            match op {
                "insertRows" => m.insert_rows(sheet, at, count)?,
                "deleteRows" => {
                    for &(at, count) in &deletions {
                        m.delete_rows(sheet, at, count)?;
                        *n += 1;
                    }
                    return Ok(());
                }
                "insertCols" => m.insert_columns(sheet, at, count)?,
                "deleteCols" => m.delete_columns(sheet, at, count)?,
                "freezeRows" => m.set_frozen_rows_count(sheet, count)?,
                "freezeCols" => m.set_frozen_columns_count(sheet, count)?,
                _ => return Err(format!("Unknown operation {op}")),
            }
            *n += 1;
            Ok(())
        })?;
        if self.revision != before {
            if op == "deleteRows" {
                for &(at, count) in &deletions {
                    self.shift_filter(sheet, op, at, count);
                }
            } else {
                self.shift_filter(sheet, op, at, count);
            }
            if let Some(step) = self.undo.last_mut() {
                step.filters = Some(filters);
            }
            self.refilter()?;
        }
        Ok(())
    }

    pub fn resize(&mut self, sheet: u32, column: bool, from: i32, to: i32, size: f64) -> Res<()> {
        self.action(|m, n| {
            if column {
                m.set_columns_width(sheet, from, to, size)?;
            } else {
                m.set_rows_height(sheet, from, to, size)?;
            }
            *n += 1;
            Ok(())
        })
    }

    fn check_paste(&self, sheet: u32, r: i32, text: &str) -> Res<()> {
        let rows = text
            .replace("\r\n", "\n")
            .trim_end_matches('\n')
            .split('\n')
            .count() as i32;
        let copied = self.copied.as_ref().filter(|k| k.text == text);
        let height = copied.map_or(rows, |k| k.range.2 - k.range.0 + 1);
        let cut_hidden = copied
            .filter(|k| k.cut)
            .is_some_and(|k| self.has_hidden(k.sheet, k.range.0, k.range.2));
        if cut_hidden || self.has_hidden(sheet, r, r + height - 1) {
            return Err("Clear the filter before pasting over hidden rows.".into());
        }
        Ok(())
    }

    pub fn merge(&mut self, range: Range, merge: bool) -> Res<()> {
        if self.has_hidden(range.sheet, range.r0, range.r1) {
            return Err("Clear the filter before merging across hidden rows.".into());
        }
        self.action(|m, n| {
            if merge {
                m.merge_cells(&range.area())?;
            } else {
                m.unmerge_cells(&range.area())?;
            }
            *n += 1;
            Ok(())
        })
    }

    pub fn fill(&mut self, source: Range, to_row: i32, to_col: i32) -> Res<()> {
        if self.has_hidden(source.sheet, source.r0.min(to_row), source.r1.max(to_row)) {
            return Err("Clear the filter before filling across hidden rows.".into());
        }
        self.action(|m, n| {
            if to_row < source.r0 || to_row > source.r1 {
                m.auto_fill_rows(&source.area(), to_row)?;
                *n += 1;
            } else if to_col < source.c0 || to_col > source.c1 {
                m.auto_fill_columns(&source.area(), to_col)?;
                *n += 1;
            }
            Ok(())
        })
    }

    pub fn sheet_op(&mut self, op: &str, sheet: u32, name: &str) -> Res<()> {
        self.action(|m, n| {
            match op {
                "add" => m.new_sheet()?,
                "delete" => m.delete_sheet(sheet)?,
                "duplicate" => m.duplicate_sheet(sheet)?,
                "rename" => m.rename_sheet(sheet, name)?,
                _ => return Err(format!("Unknown operation {op}")),
            }
            *n += 1;
            Ok(())
        })
    }

    fn select(
        m: &mut UserModel<'static>,
        sheet: u32,
        r0: i32,
        c0: i32,
        r1: i32,
        c1: i32,
    ) -> Res<()> {
        m.set_selected_sheet(sheet)?;
        m.set_selected_cell(r0, c0)?;
        m.set_selected_range(r0, c0, r1, c1)
    }

    fn snapshot(&mut self, range: Range) -> Res<Value> {
        Self::select(
            &mut self.model,
            range.sheet,
            range.r0,
            range.c0,
            range.r1,
            range.c1,
        )?;
        let clipboard = self.model.copy_to_clipboard()?;
        let mut value = serde_json::to_value(&clipboard).map_err(|e| e.to_string())?;
        if let Some(rows) = value["data"].as_object_mut() {
            for (r, row) in rows.iter_mut() {
                let r: i32 = r.parse().map_err(|_| "bad row")?;
                for (c, cell) in row.as_object_mut().into_iter().flatten() {
                    let c: i32 = c.parse().map_err(|_| "bad column")?;
                    let text = cell["text"].as_str().unwrap_or("").to_string();
                    if text.starts_with('=') || text.is_empty() {
                        continue;
                    }
                    let model = self.model.get_model();
                    match model.get_cell_value_by_index(range.sheet, r, c)? {
                        CellValue::Number(n) => cell["text"] = json!(n.to_string()),
                        CellValue::String(s)
                            if model.get_cell_type(range.sheet, r, c)? == CellType::Text =>
                        {
                            cell["text"] = json!(format!("'{s}"));
                        }
                        _ => {}
                    }
                }
            }
        }
        Ok(value)
    }

    fn tsv(&self, range: Range) -> Res<String> {
        let mut writer = csv::WriterBuilder::new()
            .delimiter(b'\t')
            .from_writer(Vec::new());
        for r in range.r0..=range.r1 {
            let record = (range.c0..=range.c1)
                .map(|c| self.model.get_formatted_cell_value(range.sheet, r, c))
                .collect::<Res<Vec<_>>>()?;
            writer.write_record(&record).map_err(|e| e.to_string())?;
        }
        let bytes = writer.into_inner().map_err(|e| e.to_string())?;
        let mut text = String::from_utf8(bytes).map_err(|e| e.to_string())?;
        if text.ends_with('\n') {
            text.pop();
        }
        if text == "\"\"" {
            text.clear();
        }
        Ok(text)
    }

    pub fn copy(&mut self, range: Range, cut: bool) -> Res<String> {
        let range = self.clamp_to_used(range)?;
        Self::check_size(&range)?;
        if self.has_hidden(range.sheet, range.r0, range.r1) {
            if cut {
                return Err("Clear the filter before cutting across hidden rows.".into());
            }
            // Only what is on screen, pasted as values.
            let parts = self
                .visible_spans(range)
                .into_iter()
                .map(|span| self.tsv(span))
                .collect::<Res<Vec<_>>>()?;
            self.copied = None;
            return Ok(parts.join("\n"));
        }
        let value = self.snapshot(range)?;
        let text = self.tsv(range)?;
        self.copied = Some(Copied {
            cut,
            text: text.clone(),
            sheet: range.sheet,
            range: (range.r0, range.c0, range.r1, range.c1),
            data: value["data"].clone(),
        });
        Ok(text)
    }

    pub fn paste(&mut self, sheet: u32, r: i32, c: i32, text: &str) -> Res<()> {
        let internal = self
            .copied
            .as_ref()
            .filter(|k| {
                k.text == text.replace("\r\n", "\n")
                    && (k.sheet as usize) < self.model.get_worksheets_properties().len()
            })
            .map(|k| (k.sheet, k.range, k.data.clone(), k.cut));
        if let Some((source_sheet, source, data, cut)) = internal {
            if cut && source_sheet == sheet {
                let (r0, c0, r1, c1) = source;
                let overlaps = r <= r1 && r + (r1 - r0) >= r0 && c <= c1 && c + (c1 - c0) >= c0;
                if overlaps {
                    return Err("Can't move cells onto a range that overlaps them. Paste somewhere clear first.".into());
                }
            }
            let result = self.action(|m, n| {
                Self::select(m, sheet, r, c, r, c)?;
                m.paste_from_clipboard(
                    source_sheet,
                    source,
                    &serde_json::from_value(data).map_err(|e| e.to_string())?,
                    cut,
                )?;
                *n += 1;
                Ok(())
            });
            if cut && result.is_ok() {
                self.copied = None;
            }
            return result;
        }
        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        let body = normalized.strip_suffix('\n').unwrap_or(&normalized);
        if body.is_empty() {
            return Ok(());
        }
        let rows: Vec<Vec<&str>> = body.split('\n').map(|l| l.split('\t').collect()).collect();
        let cells: usize = rows.iter().map(Vec::len).sum();
        if cells as i64 > MAX_EDIT_CELLS {
            return Err("The pasted data is too large.".into());
        }
        self.action(|m, n| {
            for (i, row) in rows.iter().enumerate() {
                for (j, value) in row.iter().enumerate() {
                    m.set_user_input(sheet, r + i as i32, c + j as i32, value)?;
                    *n += 1;
                }
            }
            Ok(())
        })
    }

    fn sort_value(&self, sheet: u32, r: i32, c: i32) -> Res<(u8, f64, String)> {
        let model = self.model.get_model();
        Ok(match model.get_cell_value_by_index(sheet, r, c)? {
            CellValue::None => (4, 0.0, String::new()),
            CellValue::Number(n) => (0, n, String::new()),
            CellValue::Boolean(b) => (2, f64::from(u8::from(b)), String::new()),
            CellValue::String(s) => match model.get_cell_type(sheet, r, c)? {
                CellType::ErrorValue => (3, 0.0, String::new()),
                _ if s.is_empty() => (4, 0.0, s),
                _ => (1, 0.0, s.to_lowercase()),
            },
        })
    }

    pub fn region(&self, sheet: u32, r: i32, c: i32) -> Res<(i32, i32, i32, i32)> {
        let (rows, cols) = self.used(sheet)?;
        let filled = |r: i32, c: i32| -> Res<bool> { Ok(self.kind(sheet, r, c)? != "empty") };
        let (mut r0, mut c0, mut r1, mut c1) = (r, c, r, c);
        loop {
            let before = (r0, c0, r1, c1);
            let (left, right) = ((c0 - 1).max(1), (c1 + 1).min(cols.max(c1)));
            let (up, down) = ((r0 - 1).max(1), (r1 + 1).min(rows.max(r1)));
            let row_has = |row: i32| -> Res<bool> {
                for col in left..=right {
                    if filled(row, col)? {
                        return Ok(true);
                    }
                }
                Ok(false)
            };
            let col_has = |col: i32| -> Res<bool> {
                for row in up..=down {
                    if filled(row, col)? {
                        return Ok(true);
                    }
                }
                Ok(false)
            };
            if up < r0 && row_has(up)? {
                r0 = up;
            }
            if down > r1 && row_has(down)? {
                r1 = down;
            }
            if left < c0 && col_has(left)? {
                c0 = left;
            }
            if right > c1 && col_has(right)? {
                c1 = right;
            }
            if before == (r0, c0, r1, c1) {
                break;
            }
        }
        if r1 - r0 > 1 {
            for col in c0..=c1 {
                let text = self.content(sheet, r1, col)?.to_uppercase();
                if ["=SUM(", "=SUBTOTAL(", "=AVERAGE(", "=COUNT(", "=COUNTA("]
                    .iter()
                    .any(|f| text.starts_with(f) && text.contains(':'))
                {
                    r1 -= 1;
                    break;
                }
            }
        }
        Ok((r0, c0, r1, c1))
    }

    pub fn sort(&mut self, range: Range, keys: &[SortKey], header: bool) -> Res<()> {
        let mut range = self.clamp_to_used(range)?;
        if header {
            range.r0 += 1;
        }
        if range.r1 <= range.r0 || keys.is_empty() {
            return Ok(());
        }
        Self::check_size(&range)?;
        let merged = self.model.get_merged_cells(range.sheet)?.iter().any(|m| {
            m.row <= range.r1
                && m.row + m.height - 1 >= range.r0
                && m.column <= range.c1
                && m.column + m.width - 1 >= range.c0
        });
        if merged {
            return Err(
                "Can't sort a range that contains merged cells. Unmerge them first.".into(),
            );
        }
        let mut rows = Vec::new();
        for r in range.r0..=range.r1 {
            let values = keys
                .iter()
                .map(|k| self.sort_value(range.sheet, r, k.column))
                .collect::<Res<Vec<_>>>()?;
            rows.push((r, values));
        }
        rows.sort_by(|(_, a), (_, b)| {
            for (key, (x, y)) in keys.iter().zip(a.iter().zip(b)) {
                if x.0 == 4 || y.0 == 4 {
                    match (x.0 == 4, y.0 == 4) {
                        (true, false) => return Ordering::Greater,
                        (false, true) => return Ordering::Less,
                        _ => continue,
                    }
                }
                let order =
                    x.0.cmp(&y.0)
                        .then(x.1.total_cmp(&y.1))
                        .then_with(|| x.2.cmp(&y.2));
                if order != Ordering::Equal {
                    return if key.ascending {
                        order
                    } else {
                        order.reverse()
                    };
                }
            }
            Ordering::Equal
        });

        let mut moves = Vec::new();
        for (i, (source, _)) in rows.iter().enumerate() {
            let target = range.r0 + i as i32;
            if target != *source {
                let row = Range {
                    r0: *source,
                    r1: *source,
                    ..range
                };
                let snapshot = self.snapshot(row)?;
                moves.push((*source, target, snapshot["data"].clone()));
            }
        }
        let sheet = range.sheet;
        self.action(|m, n| {
            for (source, target, data) in moves {
                Self::select(m, range.sheet, target, range.c0, target, range.c0)?;
                m.paste_from_clipboard(
                    range.sheet,
                    (source, range.c0, source, range.c1),
                    &serde_json::from_value(data).map_err(|e| e.to_string())?,
                    false,
                )?;
                *n += 1;
            }
            Ok(())
        })?;
        if self.filter(sheet).is_some() {
            self.refilter()?;
        }
        Ok(())
    }

    pub fn stats(&self, range: Range) -> Res<Value> {
        let range = self.clamp_to_used(range)?;
        let (mut count, mut numbers, mut sum) = (0u64, 0u64, 0.0);
        let (mut min, mut max) = (f64::INFINITY, f64::NEG_INFINITY);
        for r in range.r0..=range.r1 {
            if self.is_hidden(range.sheet, r) {
                continue;
            }
            for c in range.c0..=range.c1 {
                match self
                    .model
                    .get_model()
                    .get_cell_value_by_index(range.sheet, r, c)?
                {
                    CellValue::None => {}
                    CellValue::Number(n) => {
                        count += 1;
                        numbers += 1;
                        sum += n;
                        min = min.min(n);
                        max = max.max(n);
                    }
                    _ => count += 1,
                }
            }
        }
        Ok(json!({ "count": count, "numbers": numbers, "sum": sum,
            "min": (numbers > 0).then_some(min), "max": (numbers > 0).then_some(max) }))
    }

    pub fn find(&self, sheet: u32, query: &str, after: (i32, i32)) -> Res<Option<(i32, i32)>> {
        let needle = query.to_lowercase();
        if needle.is_empty() {
            return Ok(None);
        }
        let (rows, cols) = self.used(sheet)?;
        let mut first = None;
        for r in 1..=rows {
            if self.is_hidden(sheet, r) {
                continue;
            }
            for c in 1..=cols {
                let text = self.model.get_formatted_cell_value(sheet, r, c)?;
                if !text.to_lowercase().contains(&needle) {
                    continue;
                }
                if (r, c) > after {
                    return Ok(Some((r, c)));
                }
                first.get_or_insert((r, c));
            }
        }
        Ok(first)
    }
}
