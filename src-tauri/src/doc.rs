use std::cmp::Ordering;
use std::collections::HashMap;

use ironcalc_base::cell::CellValue;
use ironcalc_base::cf_types::CfRuleInput;
use ironcalc_base::expressions::types::Area;
use ironcalc_base::types::{CellType, Color, Style};
use ironcalc_base::{BorderArea, Model, UserModel};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use std::sync::Arc;

use crate::extras::{self, Extra, Pivot};
use crate::filter::Filters;

pub const MAX_ROW: i32 = 1_048_576;
pub const MAX_COL: i32 = 16_384;
const MAX_EDIT_CELLS: i64 = 200_000;

pub type Res<T> = Result<T, String>;

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct Range {
    pub sheet: u32,
    pub r0: i32,
    pub c0: i32,
    pub r1: i32,
    pub c1: i32,
}

impl Range {
    pub(crate) fn area(&self) -> Area {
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
    /// Pastes `values`, `formats`, or both with rows and columns `swapped`.
    PasteSpecial {
        range: Range,
        text: String,
        what: String,
    },
    /// Types into many cells: sheet, row, column, what is typed.
    Inputs {
        cells: Vec<(u32, i32, i32, String)>,
    },
    Replace {
        query: String,
        with: String,
        /// One sheet, or the whole workbook.
        sheet: Option<u32>,
        /// One cell, or every match.
        cell: Option<(u32, i32, i32)>,
    },
    /// Turns text into dates or numbers.
    Convert {
        range: Range,
        order: Option<String>,
    },
    /// Colours cells by a rule.
    Rule {
        range: Range,
        rule: Box<CfRuleInput>,
    },
    DeleteRule {
        sheet: u32,
        index: u32,
    },
    /// Writes a comment on a cell, or takes it away when there is no text.
    Note {
        sheet: u32,
        r: i32,
        c: i32,
        text: String,
    },
    /// Says what may be typed into cells, or lifts that.
    Check {
        range: Range,
        check: Option<NewCheck>,
    },
    /// Small charts in `range`, one for each row or column of `source`.
    Sparks {
        range: Range,
        source: Range,
        kind: String,
        color: String,
    },
    ClearSparks {
        range: Range,
    },
    /// Groups rows, or takes them out of their group.
    Group {
        sheet: u32,
        from: i32,
        to: i32,
        out: bool,
    },
    /// Hides or shows rows of a group.
    Fold {
        sheet: u32,
        rows: Vec<(i32, i32)>,
        hide: bool,
    },
    Subtotals {
        range: Range,
        by: i32,
        op: String,
        columns: Vec<i32>,
    },
    /// Names a range, changes a name, or removes it when it stands for nothing.
    Name {
        old: Option<(String, Option<u32>)>,
        name: String,
        refers: String,
    },
    Link {
        sheet: u32,
        r: i32,
        c: i32,
        to: String,
        text: Option<String>,
    },
    Unlink {
        range: Range,
    },
    /// Copies the look of one range onto another.
    Paint {
        from: Range,
        to: Range,
    },
    /// Makes a summary table on a sheet of its own, or changes the one on `sheet`.
    Pivot {
        sheet: Option<u32>,
        source: Option<Range>,
        pivot: Box<Pivot>,
    },
    AddFigure {
        sheet: u32,
        r: i32,
        c: i32,
        kind: String,
        title: String,
        data: Range,
    },
    MoveFigure {
        sheet: u32,
        id: String,
        r: i32,
        c: i32,
    },
    RemoveFigure {
        sheet: u32,
        id: String,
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
    pub color: String,
    pub name: String,
    pub hidden: bool,
}

struct Copied {
    cut: bool,
    text: String,
    sheet: u32,
    range: (i32, i32, i32, i32),
    data: Value,
    /// Results without formulas, as they would be typed.
    values: Vec<Vec<String>>,
}

/// A change to the shape of the workbook, kept so it can be repeated on the file as it was opened.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum Op {
    /// `insertRows`, `deleteRows`, `insertCols` or `deleteCols`.
    Cells {
        sheet: u32,
        op: String,
        at: i32,
        count: i32,
    },
    Sheet {
        op: String,
        sheet: u32,
        name: String,
    },
}

/// What `Edit::Check` asks for, in the words of the file.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewCheck {
    pub kind: String,
    pub operator: Option<String>,
    pub a: String,
    #[serde(default)]
    pub b: String,
    /// Refuse what does not fit, instead of asking.
    pub strict: bool,
    #[serde(default)]
    pub message: String,
    /// The colours of a list's choices. Without it, colours stay as they are.
    #[serde(default)]
    pub colors: Option<Vec<Tint>>,
}

/// What a cell looks like while it holds one of its list's choices.
#[derive(Clone, Debug, Deserialize)]
pub struct Tint {
    pub choice: String,
    pub fill: String,
    pub ink: String,
}

/// One undo step: how many engine steps it took, and the filters to put back with it.
struct Step {
    engine: usize,
    filters: Option<Filters>,
    extra: Option<Arc<Vec<Extra>>>,
    ops: Vec<Op>,
}

pub struct Doc {
    pub model: UserModel<'static>,
    undo: Vec<Step>,
    redo: Vec<Step>,
    pub(crate) filters: Filters,
    /// What each sheet holds besides its cells.
    extra: Arc<Vec<Extra>>,
    /// Counts changes to what is shown that do not change the workbook.
    pub view: u64,
    pub revision: u64,
    pub saved_revision: u64,
    copied: Option<Copied>,
    /// Shape changes made before a recovery, which undo no longer reaches.
    pub(crate) earlier: Vec<Op>,
}

impl Doc {
    pub fn new(model: Model<'static>) -> Doc {
        let mut model = UserModel::from_model(model);
        model.evaluate();
        let mut doc = Doc {
            model,
            undo: Vec::new(),
            redo: Vec::new(),
            filters: Filters::new(),
            extra: Arc::default(),
            view: 0,
            revision: 0,
            saved_revision: 0,
            copied: None,
            earlier: Vec::new(),
        };
        doc.set_extra(Vec::new());
        doc
    }

    /// Brings back a workbook from a recovery copy.
    pub fn restore(bytes: &[u8], earlier: Vec<Op>) -> Res<Doc> {
        let mut model = UserModel::from_bytes(bytes, "en")?;
        model.evaluate();
        let mut doc = Doc {
            model,
            undo: Vec::new(),
            redo: Vec::new(),
            filters: Filters::new(),
            extra: Arc::default(),
            view: 0,
            revision: 1,
            saved_revision: 0,
            copied: None,
            earlier,
        };
        doc.set_extra(Vec::new());
        Ok(doc)
    }

    /// Every shape change since the file was opened, oldest first.
    pub fn log(&self) -> Vec<Op> {
        let steps = self.undo.iter().flat_map(|s| &s.ops);
        self.earlier.iter().chain(steps).cloned().collect()
    }

    /// Notes what the last undo step did to the shape of the workbook.
    fn note(&mut self, before: u64, ops: Vec<Op>) {
        if self.revision != before {
            let mut next = self.extra().to_vec();
            for op in &ops {
                extras::follow(&mut next, op);
            }
            for (extra, info) in next.iter_mut().zip(self.sheets()) {
                extra.name = info.name;
            }
            if let Some(step) = self.undo.last_mut() {
                step.ops = ops;
            }
            self.keep_extra(next, true);
        }
    }

    pub fn extra(&self) -> &[Extra] {
        &self.extra
    }

    /// Takes what a file holds besides its cells. Not a step of its own.
    pub fn set_extra(&mut self, mut extra: Vec<Extra>) {
        let sheets = self.sheets();
        extra.resize(sheets.len(), Extra::default());
        for (extra, info) in extra.iter_mut().zip(sheets) {
            extra.name = info.name;
        }
        self.extra = Arc::new(extra);
    }

    /// Changes the extras, as a part of the last undo step when `joined`.
    pub(crate) fn keep_extra(&mut self, next: Vec<Extra>, joined: bool) {
        if *self.extra == next {
            return;
        }
        let old = std::mem::replace(&mut self.extra, Arc::new(next));
        match self.undo.last_mut() {
            Some(step) if joined => {
                step.extra.get_or_insert(old);
            }
            _ => {
                self.undo.push(Step { engine: 0, filters: None, extra: Some(old), ops: Vec::new() });
                self.redo.clear();
                self.revision += 1;
            }
        }
    }

    /// How many undo steps there are, to join later ones into one.
    pub(crate) fn mark(&self) -> usize {
        self.undo.len()
    }

    /// Makes one undo step of all since `mark`.
    pub(crate) fn join(&mut self, mark: usize) {
        while self.undo.len() > mark + 1 {
            let (Some(last), Some(into)) = (self.undo.pop(), self.undo.last_mut()) else { return };
            into.engine += last.engine;
            into.filters = into.filters.take().or(last.filters);
            into.extra = into.extra.take().or(last.extra);
            into.ops.extend(last.ops);
        }
    }

    /// Takes back what a failed change did so far.
    pub(crate) fn back_to(&mut self, mark: usize) -> Res<()> {
        while self.undo.len() > mark {
            self.undo()?;
        }
        self.redo.clear();
        Ok(())
    }

    pub(crate) fn note_ops(&mut self, before: u64, ops: Vec<Op>) {
        self.note(before, ops);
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
            Edit::PasteSpecial { range, text, what } => self.paste_special(range, &text, &what),
            Edit::Inputs { cells } => self.type_all(&cells),
            Edit::Replace {
                query,
                with,
                sheet,
                cell,
            } => self.replace(&query, &with, sheet, cell).map(|_| ()),
            Edit::Convert { range, order } => self.convert(range, order.as_deref()),
            Edit::Rule { range, rule } => self.add_rule(range, *rule),
            Edit::DeleteRule { sheet, index } => self.action(|m, n| {
                m.delete_conditional_formatting(sheet, index)?;
                *n += 1;
                Ok(())
            }),
            Edit::Note { sheet, r, c, text } => self.set_note(sheet, r, c, &text),
            Edit::Check { range, check } => self.set_check(range, check),
            Edit::Sparks { range, source, kind, color } => self.add_sparks(range, source, &kind, &color),
            Edit::ClearSparks { range } => self.clear_sparks(range),
            Edit::Group { sheet, from, to, out } => self.group(sheet, from, to, out),
            Edit::Fold { sheet, rows, hide } => self.fold(sheet, &rows, hide),
            Edit::Subtotals { range, by, op, columns } => self.subtotals(range, by, &op, &columns),
            Edit::Name { old, name, refers } => self.set_name(old, &name, &refers),
            Edit::Link { sheet, r, c, to, text } => self.set_link(sheet, r, c, &to, text.as_deref()),
            Edit::Unlink { range } => self.unlink(range),
            Edit::Paint { from, to } => self.paint(from, to),
            Edit::Pivot { sheet, source, pivot } => self.set_pivot(sheet, source, *pivot),
            Edit::AddFigure { sheet, r, c, kind, title, data } => self.add_figure(sheet, r, c, &kind, &title, data),
            Edit::MoveFigure { sheet, id, r, c } => self.move_figure(sheet, &id, r, c),
            Edit::RemoveFigure { sheet, id } => self.remove_figure(sheet, &id),
            Edit::Undo => self.undo(),
            Edit::Redo => self.redo(),
        }
    }

    pub fn dirty(&self) -> bool {
        self.revision != self.saved_revision
    }

    pub(crate) fn action<F>(&mut self, f: F) -> Res<()>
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
                extra: None,
                ops: Vec::new(),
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
        if let Some(extra) = step.extra.as_mut() {
            std::mem::swap(extra, &mut self.extra);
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
        if let Some(extra) = step.extra.as_mut() {
            std::mem::swap(extra, &mut self.extra);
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
                color: self.model.resolve_color(&p.color),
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

    pub(crate) fn clamp_to_used(&self, mut range: Range) -> Res<Range> {
        let (rows, cols) = self.used(range.sheet)?;
        range.r1 = range.r1.min(rows.max(range.r0));
        range.c1 = range.c1.min(cols.max(range.c0));
        Ok(range)
    }

    pub(crate) fn check_size(range: &Range) -> Res<()> {
        let cells = (range.r1 - range.r0 + 1) as i64 * (range.c1 - range.c0 + 1) as i64;
        if cells > MAX_EDIT_CELLS {
            return Err(format!("That selection is too large ({cells} cells)."));
        }
        Ok(())
    }

    pub(crate) fn kind(&self, sheet: u32, r: i32, c: i32) -> Res<&'static str> {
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
                let extended = self.model.get_extended_cell_style(sheet, r, c)?;
                let style = extended.style;
                let kind = self.kind(sheet, r, c)?;
                let plain = style == Default::default() && extended.data_bar.is_none();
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
                for (side, item) in [
                    ("left", &style.border.left),
                    ("right", &style.border.right),
                    ("top", &style.border.top),
                    ("bottom", &style.border.bottom),
                ] {
                    if let Some(item) = item {
                        s["border"][side]["color"] = json!(self.model.resolve_color(&item.color));
                    }
                }
                if let Some(bar) = extended.data_bar {
                    s["bar"] = json!({
                        "color": self.model.resolve_color(if bar.value < bar.axis_position {
                            &bar.negative_color
                        } else {
                            &bar.positive_color
                        }),
                        "value": bar.value,
                        "axis": bar.axis_position,
                    });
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

    /// Types into many cells as one undo step.
    pub fn set_inputs(&mut self, sheet: u32, cells: &[(i32, i32, String)]) -> Res<()> {
        self.action(|m, n| {
            for (r, c, value) in cells {
                m.set_user_input(sheet, *r, *c, value)?;
                *n += 1;
                if value.contains('\n') && !value.starts_with('=') {
                    let cell = Range {
                        sheet,
                        r0: *r,
                        c0: *c,
                        r1: *r,
                        c1: *c,
                    };
                    m.update_range_style(&cell.area(), "alignment.wrap_text", "true")?;
                    *n += 1;
                }
            }
            Ok(())
        })
    }

    /// Sets several style properties as one undo step.
    pub fn set_styles(&mut self, range: Range, styles: &[(&str, String)]) -> Res<()> {
        self.action(|m, n| {
            for (path, value) in styles {
                m.update_range_style(&range.area(), path, value)?;
                *n += 1;
            }
            Ok(())
        })
    }

    /// Adds a sheet holding a small table with a bold header, as one undo step.
    pub fn add_table(&mut self, name: &str, rows: &[Vec<String>]) -> Res<()> {
        let sheet = self.sheets().len() as u32;
        let before = self.revision;
        self.action(|m, n| {
            m.new_sheet()?;
            *n += 1;
            m.rename_sheet(sheet, name)?;
            *n += 1;
            for (r, row) in (1..).zip(rows) {
                for (c, value) in (1..).zip(row) {
                    m.set_user_input(sheet, r, c, value)?;
                    *n += 1;
                }
            }
            let header = Range {
                sheet,
                r0: 1,
                c0: 1,
                r1: 1,
                c1: rows.first().map_or(1, |r| r.len() as i32),
            };
            m.update_range_style(&header.area(), "font.b", "true")?;
            *n += 1;
            m.set_columns_width(sheet, 1, header.c1, 180.0)?;
            *n += 1;
            Ok(())
        })?;
        self.note(before, added(sheet, name));
        Ok(())
    }

    /// Adds a named sheet after the last one as one undo step.
    pub fn add_sheet(&mut self, name: &str) -> Res<()> {
        let index = self.sheets().len() as u32;
        let before = self.revision;
        self.action(|m, n| {
            m.new_sheet()?;
            *n += 1;
            m.rename_sheet(index, name)?;
            *n += 1;
            Ok(())
        })?;
        self.note(before, added(index, name));
        Ok(())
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
            if op.starts_with("insert") || op.starts_with("delete") {
                *n += shift_names(m, sheet, op, &deletions)?;
            }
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
            if op.starts_with("insert") || op.starts_with("delete") {
                let ops = deletions
                    .iter()
                    .map(|&(at, count)| Op::Cells {
                        sheet,
                        op: op.into(),
                        at,
                        count,
                    })
                    .collect();
                self.note(before, ops);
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

    /// `name` is the new name, the colour (empty for none) or the position to move to.
    pub fn sheet_op(&mut self, op: &str, sheet: u32, name: &str) -> Res<()> {
        let before = self.revision;
        self.action(|m, n| {
            match op {
                "move" => m.move_sheet(sheet, name.parse().map_err(|_| "Not a position.")?)?,
                "color" => m.set_sheet_color(sheet, &Color::from_param(name)?)?,
                "hide" => m.hide_sheet(sheet)?,
                "show" => m.unhide_sheet(sheet)?,
                "add" => m.new_sheet()?,
                "delete" => m.delete_sheet(sheet)?,
                "duplicate" => m.duplicate_sheet(sheet)?,
                "rename" => m.rename_sheet(sheet, name)?,
                _ => return Err(format!("Unknown operation {op}")),
            }
            *n += 1;
            Ok(())
        })?;
        if !matches!(op, "color" | "hide" | "show") {
            let (op, name) = (op.into(), name.into());
            self.note(before, vec![Op::Sheet { op, sheet, name }]);
        }
        Ok(())
    }

    pub(crate) fn select(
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
        let values = (range.r0..=range.r1)
            .map(|r| {
                (range.c0..=range.c1)
                    .map(|c| self.result(range.sheet, r, c))
                    .collect()
            })
            .collect::<Res<Vec<Vec<String>>>>()?;
        self.copied = Some(Copied {
            values,
            cut,
            text: text.clone(),
            sheet: range.sheet,
            range: (range.r0, range.c0, range.r1, range.c1),
            data: value["data"].clone(),
        });
        Ok(text)
    }

    /// Text the way it has to be typed to stay text: `001` needs an apostrophe, `Kochi` does not.
    pub(crate) fn as_text(&self, text: &str) -> String {
        if text.is_empty() || self.model.get_model().is_typed_as_text(text) {
            text.to_string()
        } else {
            format!("'{text}")
        }
    }

    /// What a cell holds, with a formula replaced by its result.
    fn result(&self, sheet: u32, r: i32, c: i32) -> Res<String> {
        let model = self.model.get_model();
        Ok(match model.get_cell_value_by_index(sheet, r, c)? {
            CellValue::None => String::new(),
            CellValue::Number(n) => n.to_string(),
            CellValue::Boolean(b) => b.to_string().to_uppercase(),
            CellValue::String(s) if model.get_cell_type(sheet, r, c)? == CellType::Text => {
                self.as_text(&s)
            }
            CellValue::String(s) => s,
        })
    }

    pub fn paste_special(&mut self, to: Range, text: &str, what: &str) -> Res<()> {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let copied = self.copied.as_ref().filter(|k| k.text == text);
        if copied.is_some_and(|k| k.cut) {
            return Err("These cells were cut. Copy them instead, then try again.".into());
        }
        let mut styles: Vec<Vec<Style>> = Vec::new();
        if let (Some(k), true) = (copied, what != "values") {
            for r in k.range.0..=k.range.2 {
                let row = &k.data[r.to_string()];
                let row = (k.range.1..=k.range.3).map(|c| {
                    let style = &row[c.to_string()]["style"];
                    serde_json::from_value(style.clone()).unwrap_or_default()
                });
                styles.push(row.collect());
            }
        }
        if what == "formats" && styles.is_empty() {
            return Err("Only cells copied in Layers, without hidden rows, bring their formatting.".into());
        }
        if text.is_empty() && copied.is_none() {
            return Err("There is nothing to paste.".into());
        }
        let mut values: Vec<Vec<String>> = match copied {
            Some(k) => k.values.clone(),
            None => text
                .strip_suffix('\n')
                .unwrap_or(&text)
                .split('\n')
                .map(|l| l.split('\t').map(String::from).collect())
                .collect(),
        };
        if what == "swapped" {
            values = swapped(values);
            styles = swapped(styles);
        }
        let high = values.len() as i32;
        let wide = values.iter().map(Vec::len).max().unwrap_or(0) as i32;
        // A bigger selection is filled when the copy fits into it a whole number of times.
        let area = if to.r1 == MAX_ROW || to.c1 == MAX_COL {
            self.clamp_to_used(to)?
        } else {
            to
        };
        let (h, w) = (area.r1 - area.r0 + 1, area.c1 - area.c0 + 1);
        let fits = h >= high && w >= wide && h % high == 0 && w % wide.max(1) == 0;
        let (h, w) = if fits { (h, w) } else { (high, wide) };
        let area = Range {
            r1: to.r0 + h - 1,
            c1: to.c0 + w - 1,
            ..to
        };
        if area.r1 > MAX_ROW || area.c1 > MAX_COL {
            return Err("There is not enough room here.".into());
        }
        Self::check_size(&area)?;
        if self.has_hidden(area.sheet, area.r0, area.r1) {
            return Err("Clear the filter before pasting over hidden rows.".into());
        }
        let (rows, cols) = (high as usize, wide as usize);
        self.action(|m, n| {
            if what != "formats" {
                for r in area.r0..=area.r1 {
                    for c in area.c0..=area.c1 {
                        let row = &values[(r - area.r0) as usize % rows];
                        let value = row.get((c - area.c0) as usize % cols);
                        m.set_user_input(area.sheet, r, c, value.map_or("", String::as_str))?;
                        *n += 1;
                    }
                }
            }
            if !styles.is_empty() {
                Self::select(m, area.sheet, area.r0, area.c0, area.r1, area.c1)?;
                // The mark that keeps `001` a text belongs to what a cell holds, not to its look.
                let mut looks = Vec::new();
                for r in area.r0..=area.r1 {
                    let mut row = Vec::new();
                    for c in area.c0..=area.c1 {
                        let look = &styles[(r - area.r0) as usize % rows];
                        let mut look = look[(c - area.c0) as usize % cols].clone();
                        look.quote_prefix = m.get_cell_style(area.sheet, r, c)?.quote_prefix;
                        row.push(look);
                    }
                    looks.push(row);
                }
                m.on_paste_styles(&looks)?;
                *n += 1;
            }
            Ok(())
        })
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
            if self.is_total(sheet, r1, c0, c1)? {
                r1 -= 1;
            }
        }
        Ok((r0, c0, r1, c1))
    }

    /// Whether a row adds up the ones above it.
    pub(crate) fn is_total(&self, sheet: u32, r: i32, c0: i32, c1: i32) -> Res<bool> {
        for col in c0..=c1 {
            let text = self.content(sheet, r, col)?.to_uppercase();
            if ["=SUM(", "=SUBTOTAL(", "=AVERAGE(", "=COUNT(", "=COUNTA("]
                .iter()
                .any(|f| text.starts_with(f) && text.contains(':'))
            {
                return Ok(true);
            }
        }
        Ok(false)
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
        let went: HashMap<i32, i32> = moves.iter().map(|(from, to, _)| (*from, *to)).collect();
        let before = self.revision;
        self.action(|m, n| {
            let rules = m.get_conditional_formatting_list(sheet)?.len();
            for (source, target, data) in moves {
                Self::select(m, range.sheet, target, range.c0, target, range.c0)?;
                m.paste_from_clipboard(
                    range.sheet,
                    (source, range.c0, source, range.c1),
                    &serde_json::from_value(data).map_err(|e| e.to_string())?,
                    false,
                )?;
                *n += 1;
                // Colour rules stay where they are; the pasted row brings copies of them.
                while m.get_conditional_formatting_list(sheet)?.len() > rules {
                    m.delete_conditional_formatting(sheet, rules as u32)?;
                    *n += 1;
                }
            }
            Ok(())
        })?;
        if self.revision != before {
            // Comments go with their rows. Conversations can't be moved in the file.
            let mut next = self.extra().to_vec();
            for note in next[sheet as usize].notes.iter_mut().filter(|n| !n.talk) {
                if let Some((r, c)) = extras::cell(&note.at).filter(|k| (range.c0..=range.c1).contains(&k.1)) {
                    if let Some(to) = went.get(&r) {
                        note.at = extras::spell(*to, c, *to, c);
                    }
                }
            }
            self.keep_extra(next, true);
        }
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
}

/// Moves the ranges behind defined names along with rows or columns that come or go, which the
/// engine leaves out. Returns the number of engine steps.
pub(crate) fn shift_names(
    m: &mut UserModel<'static>,
    sheet: u32,
    op: &str,
    changes: &[(i32, i32)],
) -> Res<usize> {
    let name = m.get_model().workbook.worksheet(sheet)?.get_name();
    let mut steps = 0;
    for (label, scope, formula) in m.get_defined_name_list() {
        let mut moved = formula.clone();
        for &(at, count) in changes {
            let shift = xlsx_patch::refs::RowColShift {
                rows: op.ends_with("Rows"),
                start: (at - 1) as u32,
                count: count as u32,
                insert: op.starts_with("insert"),
            };
            moved = xlsx_patch::refs::adjust_formula(&moved, &shift, &name, false)
                .map_err(|e| e.to_string())?;
        }
        if moved != formula {
            m.update_defined_name(&label, scope, &label, scope, &moved)?;
            steps += 1;
        }
    }
    Ok(steps)
}

pub(crate) fn added(sheet: u32, name: &str) -> Vec<Op> {
    let op = |op: &str, name: &str| Op::Sheet {
        op: op.into(),
        sheet,
        name: name.into(),
    };
    vec![op("add", ""), op("rename", name)]
}

fn swapped<T: Clone + Default>(rows: Vec<Vec<T>>) -> Vec<Vec<T>> {
    let wide = rows.iter().map(Vec::len).max().unwrap_or(0);
    (0..wide)
        .map(|c| {
            rows.iter()
                .map(|row| row.get(c).cloned().unwrap_or_default())
                .collect()
        })
        .collect()
}
