//! Changes to what a sheet holds besides its cells, and the bigger tools built on them.
use ironcalc_base::cell::CellValue;
use ironcalc_base::cf_types::{CfRule, CfRuleInput, ValueOperator};
use ironcalc_base::types::{Color, Dxf, DxfFont, Fill, Link, Style};
use serde::Serialize;
use serde_json::{json, Value};
use xlsx_patch::charts::{self, Chart, ChartSpec, SeriesSpec};
use xlsx_patch::refs::format_sheet_qualifier;

use crate::doc::{shift_names, Doc, NewCheck, Op, Range, Res, SortKey, Tint, MAX_ROW};
use crate::extras::{cell, moved, outside, spell, Check, Extra, Figure, Note, Spark};

/// Why something typed was turned away.
#[derive(Debug, Serialize, PartialEq)]
pub struct Refused {
    pub message: String,
    /// It can't be kept even if the user insists.
    pub hard: bool,
}

/// What a link in a cell leads to.
#[derive(Debug, Serialize)]
pub struct LinkView {
    pub r: i32,
    pub c: i32,
    pub to: String,
    pub inside: bool,
    /// Made by a formula, so it can only be changed there.
    pub fixed: bool,
}

const DEEPEST: u8 = 7;

/// What an "equal to" colour rule compares with.
fn equal_to(rule: &CfRule) -> Option<String> {
    match rule {
        CfRule::CellIs { operator: ValueOperator::Equal, formula, .. } => Some(formula.trim_start_matches('=').to_string()),
        _ => None,
    }
}

fn equals(formula: String, format: Dxf) -> CfRuleInput {
    CfRuleInput::CellIs { operator: ValueOperator::Equal, formula, formula2: None, format, stop_if_true: false }
}

/// A look as the settings that can be put on a whole column. Borders are not among them.
fn parts_of(look: &Style) -> Vec<(&'static str, String)> {
    let color = |c: &Color| match c {
        Color::Rgb(hex) => hex.clone(),
        Color::Theme(slot, tint) => format!("[{slot}, {tint}]"),
        Color::None => String::new(),
    };
    let mut parts = vec![
        ("font.b", look.font.b.to_string()),
        ("font.i", look.font.i.to_string()),
        ("font.u", look.font.u.to_string()),
        ("font.strike", look.font.strike.to_string()),
        ("font.size", look.font.sz.to_string()),
        ("font.color", color(&look.font.color)),
        ("fill.color", color(&look.fill.color)),
        ("num_fmt", look.num_fmt.clone()),
        ("alignment", String::new()),
    ];
    if let Some(a) = &look.alignment {
        if let Ok(Value::String(side)) = serde_json::to_value(&a.horizontal) {
            parts.push(("alignment.horizontal", side));
        }
        if let Ok(Value::String(side)) = serde_json::to_value(&a.vertical) {
            parts.push(("alignment.vertical", side));
        }
        parts.push(("alignment.wrap_text", a.wrap_text.to_string()));
    }
    parts
}

/// `Sheet1!$A$1:$B$9`, as a file spells it.
pub fn absolute(sheet: &str, r: &Range) -> String {
    let at = |r: i32, c: i32| {
        let name = spell(r, c, r, c);
        let split = name.find(|k: char| k.is_ascii_digit()).unwrap_or(name.len());
        format!("${}${}", &name[..split], &name[split..])
    };
    let cells = if (r.r0, r.c0) == (r.r1, r.c1) { at(r.r0, r.c0) } else { format!("{}:{}", at(r.r0, r.c0), at(r.r1, r.c1)) };
    format!("{}!{cells}", format_sheet_qualifier(sheet))
}

impl Doc {
    fn change_extra(&mut self, sheet: u32, f: impl FnOnce(&mut Extra) -> Res<()>) -> Res<()> {
        let mut next = self.extra().to_vec();
        if next.len() != self.sheets().len() {
            self.set_extra(next);
            next = self.extra().to_vec();
        }
        f(next.get_mut(sheet as usize).ok_or("There is no such sheet.")?)?;
        self.keep_extra(next, false);
        Ok(())
    }

    fn sheet_name(&self, sheet: u32) -> Res<String> {
        self.sheets().into_iter().nth(sheet as usize).map(|s| s.name).ok_or("There is no such sheet.".into())
    }

    pub fn set_note(&mut self, sheet: u32, r: i32, c: i32, text: &str) -> Res<()> {
        let (at, text) = (spell(r, c, r, c), text.trim().to_string());
        if text.chars().count() > 30_000 {
            return Err("That comment is too long.".into());
        }
        self.change_extra(sheet, |x| {
            let place = x.notes.iter().position(|n| cell(&n.at) == Some((r, c)));
            match place {
                Some(i) if x.notes[i].talk => return Err("This conversation was made in Excel and can only be read here.".into()),
                Some(i) if text.is_empty() => {
                    x.notes.remove(i);
                }
                Some(i) => x.notes[i].text = text,
                None if text.is_empty() => {}
                None => x.notes.push(Note { at, text, author: String::new(), talk: false }),
            }
            Ok(())
        })
    }

    /// Puts a rule on cells, with the colours of its choices, or takes both away. All of it is one step.
    pub fn set_check(&mut self, range: Range, new: Option<NewCheck>) -> Res<()> {
        let colors = match &new {
            Some(n) => n.colors.clone(),
            None => Some(Vec::new()),
        };
        let check = new.map(|n| self.checked(range, n)).transpose()?;
        let mark = self.mark();
        let work = || {
            if let Some(colors) = colors {
                self.color_choices(range, check.as_ref(), &colors)?;
            }
            self.place_check(range, check)
        };
        let done = work();
        if done.is_err() {
            self.back_to(mark)?;
        } else {
            self.join(mark);
        }
        done
    }

    /// Colours are ordinary "equal to" colour rules, so Excel shows them too.
    /// Only the ones that belong to a list on these cells are replaced.
    fn color_choices(&mut self, range: Range, check: Option<&Check>, colors: &[Tint]) -> Res<()> {
        let sheet = range.sheet;
        let mut gone = Vec::new();
        for old in self.extra().get(sheet as usize).map(|x| x.checks.clone()).unwrap_or_default() {
            if old.kind() != "list" || outside(&old.on, &range) == old.on {
                continue;
            }
            let words = self.literals(sheet, &old)?;
            for k in self.model.get_conditional_formatting_list(sheet)? {
                let Some(word) = equal_to(&k.cf_rule) else { continue };
                let own = words.iter().any(|w| w.1 == word)
                    && crate::extras::boxes(&old.on)
                        .into_iter()
                        .fold(k.range.clone(), |left, b| {
                            let [r0, c0, r1, c1] = b.map(|n| n as i32);
                            outside(&left, &Range { sheet, r0, c0, r1, c1 })
                        })
                        .is_empty();
                let left = outside(&k.range, &range);
                if own && left != k.range && !gone.iter().any(|(i, _)| *i == k.index) {
                    gone.push((k.index, left));
                }
            }
        }
        let mut fresh = Vec::new();
        if let Some(check) = check {
            let words = self.literals(sheet, check)?;
            for tint in colors {
                let Some((_, word)) = words.iter().find(|w| w.0 == tint.choice.trim()) else { continue };
                if fresh.iter().any(|(w, _)| w == word) {
                    continue;
                }
                let format = Dxf {
                    fill: Some(Fill { color: Color::from_param(&tint.fill)? }),
                    font: Some(DxfFont { color: Color::from_param(&tint.ink)?, ..DxfFont::default() }),
                    ..Dxf::default()
                };
                fresh.push((word.clone(), format));
            }
        }
        if gone.is_empty() && fresh.is_empty() {
            return Ok(());
        }
        // From the end, so the numbers of the others stay right.
        gone.sort_by_key(|g| std::cmp::Reverse(g.0));
        let on = spell(range.r0, range.c0, range.r1, range.c1);
        self.action(|m, n| {
            for (index, left) in gone {
                let index = index as u32;
                if left.is_empty() {
                    m.delete_conditional_formatting(sheet, index)?;
                } else {
                    let rule = m.get_conditional_formatting_list(sheet)?.into_iter().find(|k| k.index == index as usize);
                    let Some(formula) = rule.as_ref().and_then(|k| equal_to(&k.cf_rule)) else { continue };
                    let format = m.get_dxf_for_conditional_formatting(sheet, index)?.unwrap_or_default();
                    m.update_conditional_formatting(sheet, index, &left, equals(formula, format))?;
                }
                *n += 1;
            }
            for (word, format) in fresh {
                m.add_conditional_formatting(sheet, &on, equals(word, format))?;
                *n += 1;
            }
            Ok(())
        })
    }

    /// The choices of a list, and each as a colour rule compares it.
    fn literals(&self, sheet: u32, check: &Check) -> Res<Vec<(String, String)>> {
        let first = crate::extras::boxes(&check.on).first().map_or((1, 1), |b| (b[0] as i32, b[1] as i32));
        let entries = self.entries(sheet, check, first.0, first.1)?.unwrap_or_default();
        Ok(entries
            .into_iter()
            .map(|(label, input)| {
                let quoted = |t: &str| format!("\"{}\"", t.replace('"', "\"\""));
                let word = if let Some(text) = input.strip_prefix('\'') {
                    quoted(text)
                } else if self.as_text(&input) == input {
                    quoted(&input)
                } else if let Ok(n) = input.replace(',', "").parse::<f64>() {
                    n.to_string()
                } else if let Some(n) = input.strip_suffix('%').and_then(|t| t.trim().parse::<f64>().ok()) {
                    (n / 100.0).to_string()
                } else if let Some((n, _)) = crate::tools::date(&input, true) {
                    n.to_string()
                } else if ["TRUE", "FALSE"].contains(&input.to_uppercase().as_str()) {
                    input.to_uppercase()
                } else {
                    quoted(&input)
                };
                (label, word)
            })
            .collect())
    }

    /// What a cell's list offers, with the colour of each choice, and whether anything else is refused.
    pub fn choice_list(&self, sheet: u32, r: i32, c: i32) -> Res<Value> {
        let items = self.choices(sheet, r, c)?;
        let check = self.extra().get(sheet as usize).and_then(|x| x.checks.iter().find(|k| k.kind() == "list" && k.covers(r, c)));
        let Some(check) = check else { return Err("This cell has no list.".into()) };
        let colors = self.colors_of(sheet, check, r, c)?;
        let items: Vec<Value> = items.into_iter().map(|(text, input)| {
            let color = colors.iter().find(|k| k.0 == text).map(|k| &k.1);
            json!({ "text": text, "input": input, "fill": color.map(|k| &k.0), "ink": color.map(|k| &k.1) })
        }).collect();
        let strict = check.flag("showErrorMessage") && check.attrs.get("errorStyle").is_none_or(|s| s == "stop");
        Ok(json!({ "items": items, "strict": strict }))
    }

    /// Each choice that has a colour at a cell: its fill and its text colour.
    fn colors_of(&self, sheet: u32, check: &Check, r: i32, c: i32) -> Res<Vec<(String, (String, String))>> {
        let words = self.literals(sheet, check)?;
        let mut out: Vec<(String, (String, String))> = Vec::new();
        for k in self.model.get_conditional_formatting_list(sheet)? {
            let here = Check { on: k.range.clone(), ..Check::default() }.covers(r, c);
            let Some(word) = equal_to(&k.cf_rule).filter(|_| here) else { continue };
            let Some(look) = self.model.get_dxf_for_conditional_formatting(sheet, k.index as u32)? else { continue };
            let hex = |c: Option<&Color>| match c {
                Some(Color::Rgb(hex)) => hex.clone(),
                _ => String::new(),
            };
            let fill = hex(look.fill.as_ref().map(|f| &f.color));
            if fill.is_empty() {
                continue;
            }
            for (label, _) in words.iter().filter(|w| w.1 == word) {
                if !out.iter().any(|o| o.0 == *label) {
                    out.push((label.clone(), (fill.clone(), hex(look.font.as_ref().map(|f| &f.color)))));
                }
            }
        }
        Ok(out)
    }

    /// What a list would offer before it is made: `text` is `=A2:A9`, or a name.
    pub fn list_preview(&self, sheet: u32, text: &str) -> Res<Vec<String>> {
        let new = NewCheck { kind: "list".into(), operator: None, a: text.into(), b: String::new(), strict: true, message: String::new(), colors: None };
        let check = self.checked(Range { sheet, r0: 1, c0: 1, r1: 1, c1: 1 }, new)?;
        Ok(self.entries(sheet, &check, 1, 1)?.unwrap_or_default().into_iter().map(|k| k.0).collect())
    }

    fn place_check(&mut self, range: Range, check: Option<Check>) -> Res<()> {
        self.change_extra(range.sheet, |x| {
            for old in &mut x.checks {
                let left = outside(&old.on, &range);
                if left == old.on {
                    continue;
                }
                // Its formulas are counted from its first cell, which may have gone.
                if !left.is_empty() {
                    if let Some([r, c]) = crate::extras::boxes(&left)
                        .into_iter()
                        .map(|b| [b[0], b[1]])
                        .reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1])])
                    {
                        let (a, b) = (moved(old, &old.a, r, c), moved(old, &old.b, r, c));
                        old.a = a.unwrap_or(std::mem::take(&mut old.a));
                        old.b = b.unwrap_or(std::mem::take(&mut old.b));
                    }
                }
                old.on = left;
            }
            x.checks.retain(|c| !c.on.is_empty());
            x.checks.extend(check);
            Ok(())
        })
    }

    fn checked(&self, range: Range, new: NewCheck) -> Res<Check> {
        let known = ["list", "whole", "decimal", "date", "textLength"];
        if !known.contains(&new.kind.as_str()) {
            return Err(format!("Unknown rule \"{}\".", new.kind));
        }
        let mut check = Check { on: spell(range.r0, range.c0, range.r1, range.c1), ..Check::default() };
        let mut set = |k: &str, v: &str| check.attrs.insert(k.into(), v.into());
        set("type", &new.kind);
        set("allowBlank", "1");
        set("showInputMessage", "1");
        set("showErrorMessage", "1");
        if !new.strict {
            set("errorStyle", "warning");
        }
        if !new.message.trim().is_empty() {
            let message: String = new.message.trim().chars().take(225).collect();
            set("error", &message);
        }
        if new.kind == "list" {
            let text = new.a.trim();
            if let Some(formula) = text.strip_prefix('=') {
                let source = self.cells_of(range.sheet, formula).ok_or("The list has to be a range such as A2:A9, or a name.")?;
                // Fixed, so every cell offers the same choices.
                check.a = if formula.contains(':') || formula.contains('!') {
                    let name = self.sheet_name(source.sheet)?;
                    let full = absolute(&name, &source);
                    if source.sheet == range.sheet { full.rsplit('!').next().unwrap_or("").to_string() } else { full }
                } else {
                    formula.trim().to_string()
                };
            } else {
                let items: Vec<&str> = text.split(['\n', ',']).map(str::trim).filter(|t| !t.is_empty()).collect();
                if items.is_empty() {
                    return Err("Type at least one choice.".into());
                }
                let joined = items.join(",");
                if joined.encode_utf16().count() > 255 {
                    return Err("Excel allows 255 letters for choices typed here. Put them in cells and pick those instead.".into());
                }
                check.a = format!("\"{}\"", joined.replace('"', "\"\""));
            }
            return Ok(check);
        }
        let operator = new.operator.unwrap_or("between".into());
        let bound = |text: &str| -> Res<String> {
            let text = text.trim();
            if let Some(formula) = text.strip_prefix('=') {
                return self.cells_of(range.sheet, formula).map(|_| formula.trim().to_string()).ok_or(format!("\"{text}\" is not a cell."));
            }
            let number = match new.kind.as_str() {
                "date" => crate::tools::date(text, true).map(|d| d.0),
                _ => text.replace(',', "").parse().ok(),
            };
            number.map(|n: f64| n.to_string()).ok_or(match text {
                "" => "Type a value for the rule.".into(),
                _ => format!("\"{text}\" is not a {}.", if new.kind == "date" { "date" } else { "number" }),
            })
        };
        check.a = bound(&new.a)?;
        if matches!(operator.as_str(), "between" | "notBetween") {
            check.b = bound(&new.b)?;
        }
        check.attrs.insert("operator".into(), operator);
        Ok(check)
    }

    /// The rule on a cell, for the panel that changes it.
    pub fn check_at(&self, sheet: u32, r: i32, c: i32) -> Value {
        let found = self.extra().get(sheet as usize).and_then(|x| x.checks.iter().find(|k| k.covers(r, c)));
        let Some(check) = found else { return Value::Null };
        let shown = |text: &str| match (check.kind(), text.parse::<f64>()) {
            ("list", _) => match text.strip_prefix('"').and_then(|t| t.strip_suffix('"')) {
                Some(items) => items.replace("\"\"", "\"").replace(',', "\n"),
                None => format!("={text}"),
            },
            ("date", Ok(n)) => chrono::NaiveDate::from_ymd_opt(1899, 12, 30)
                .and_then(|d| d.checked_add_signed(chrono::Duration::try_days(n as i64)?))
                .map_or(text.to_string(), |d| d.format("%Y-%m-%d").to_string()),
            (_, Ok(_)) => text.to_string(),
            _ if text.is_empty() => String::new(),
            _ => format!("={text}"),
        };
        json!({
            "kind": check.kind(),
            "operator": check.attrs.get("operator").map_or("between", String::as_str),
            "a": shown(&check.a),
            "b": shown(&check.b),
            "strict": check.attrs.get("errorStyle").is_none_or(|s| s == "stop"),
            "message": check.attrs.get("error").cloned().unwrap_or_default(),
            "on": check.on,
            "colors": self.colors_of(sheet, check, r, c).unwrap_or_default().into_iter()
                .map(|(choice, (fill, ink))| json!({ "choice": choice, "fill": fill, "ink": ink })).collect::<Vec<_>>(),
        })
    }

    /// Types into a cell, unless a rule there forbids it.
    pub fn try_input(&mut self, sheet: u32, r: i32, c: i32, value: &str) -> Res<Option<Refused>> {
        let rule = self.extra().get(sheet as usize).and_then(|x| {
            x.checks.iter().find(|k| k.flag("showErrorMessage") && k.covers(r, c)).cloned()
        });
        let revision = self.revision;
        let mark = self.mark();
        self.set_input(sheet, r, c, value)?;
        let Some(rule) = rule.filter(|_| self.revision != revision && !value.trim().is_empty()) else {
            return Ok(None);
        };
        if self.fits(sheet, r, c, &rule)? {
            return Ok(None);
        }
        self.back_to(mark)?;
        self.revision = revision;
        let own = rule.attrs.get("error").filter(|t| !t.trim().is_empty());
        let message = match own {
            Some(text) => text.trim().to_string(),
            None => self.explain(sheet, r, c, &rule)?,
        };
        Ok(Some(Refused { message, hard: rule.attrs.get("errorStyle").is_none_or(|s| s == "stop") }))
    }

    fn bound(&self, sheet: u32, r: i32, c: i32, rule: &Check, text: &str) -> Option<f64> {
        if let Ok(n) = text.trim().parse() {
            return Some(n);
        }
        let at = self.cells_of(sheet, &moved(rule, text, r as u32, c as u32)?)?;
        match self.model.get_model().get_cell_value_by_index(at.sheet, at.r0, at.c0).ok()? {
            CellValue::Number(n) => Some(n),
            _ => None,
        }
    }

    /// Rules Layers can't work out let everything through.
    fn fits(&self, sheet: u32, r: i32, c: i32, rule: &Check) -> Res<bool> {
        let value = self.model.get_model().get_cell_value_by_index(sheet, r, c)?;
        let text = self.model.get_formatted_cell_value(sheet, r, c)?;
        if rule.kind() == "list" {
            let Some(items) = self.entries(sheet, rule, r, c)? else { return Ok(true) };
            let content = self.content(sheet, r, c)?;
            // A list typed into the rule minds the case, one in cells does not, as in Excel.
            let exact = rule.a.starts_with('"');
            return Ok(items.iter().any(|(shown, input)| {
                *shown == text || *input == content || (!exact && shown.to_lowercase() == text.to_lowercase())
            }));
        }
        let number = match (rule.kind(), &value) {
            ("textLength", _) => text.chars().count() as f64,
            ("whole" | "decimal" | "date" | "time", CellValue::Number(n)) => *n,
            ("whole" | "decimal" | "date" | "time", _) => return Ok(false),
            _ => return Ok(true),
        };
        if rule.kind() == "whole" && number.fract() != 0.0 {
            return Ok(false);
        }
        let operator = rule.attrs.get("operator").map_or("between", String::as_str);
        let Some(a) = self.bound(sheet, r, c, rule, &rule.a) else { return Ok(true) };
        let b = self.bound(sheet, r, c, rule, &rule.b);
        Ok(match operator {
            "equal" => number == a,
            "notEqual" => number != a,
            "greaterThan" => number > a,
            "lessThan" => number < a,
            "greaterThanOrEqual" => number >= a,
            "lessThanOrEqual" => number <= a,
            "notBetween" => b.is_none_or(|b| number < a || number > b),
            _ => b.is_none_or(|b| number >= a && number <= b),
        })
    }

    fn explain(&self, sheet: u32, r: i32, c: i32, rule: &Check) -> Res<String> {
        if rule.kind() == "list" {
            let items = self.entries(sheet, rule, r, c)?.unwrap_or_default();
            let mut names: Vec<&str> = items.iter().take(6).map(|i| i.0.as_str()).collect();
            if items.len() > 6 {
                names.push("…");
            }
            return Ok(format!("Only a choice from the list fits here: {}.", names.join(", ")));
        }
        let view = self.check_at(sheet, r, c);
        let (a, b) = (view["a"].as_str().unwrap_or(""), view["b"].as_str().unwrap_or(""));
        let what = match rule.kind() {
            "whole" => "a whole number",
            "date" => "a date",
            "time" => "a time",
            "textLength" => "text with a length",
            _ => "a number",
        };
        let how = match view["operator"].as_str().unwrap_or("") {
            "equal" => format!("equal to {a}"),
            "notEqual" => format!("other than {a}"),
            "greaterThan" => format!("above {a}"),
            "lessThan" => format!("below {a}"),
            "greaterThanOrEqual" => format!("of {a} or more"),
            "lessThanOrEqual" => format!("of {a} or less"),
            "notBetween" => format!("not between {a} and {b}"),
            _ => format!("between {a} and {b}"),
        };
        Ok(format!("Only {what} {how} fits here."))
    }

    pub fn add_sparks(&mut self, range: Range, source: Range, kind: &str, color: &str) -> Res<()> {
        let kind = match kind {
            "line" => "",
            "column" => r#" type="column""#,
            "winLoss" => r#" type="stacked""#,
            _ => return Err(format!("Unknown trend line \"{kind}\".")),
        };
        let hex = color.trim_start_matches('#');
        if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err("That is not a colour.".into());
        }
        let source = self.clamp_to_used(source)?;
        let (high, wide) = (range.r1 - range.r0 + 1, range.c1 - range.c0 + 1);
        let (rows, cols) = (source.r1 - source.r0 + 1, source.c1 - source.c0 + 1);
        let name = self.sheet_name(source.sheet)?;
        let group = format!(
            r##"<x14:sparklineGroup{kind} displayEmptyCellsAs="gap"><x14:colorSeries rgb="FF{0}"/><x14:colorNegative rgb="FFD00000"/><x14:colorAxis rgb="FF000000"/><x14:colorMarkers rgb="FF{0}"/><x14:colorFirst rgb="FF{0}"/><x14:colorLast rgb="FF{0}"/><x14:colorHigh rgb="FF{0}"/><x14:colorLow rgb="FF{0}"/>"##,
            hex.to_uppercase()
        );
        let mut new = Vec::new();
        let count = high.max(wide);
        if high.min(wide) != 1 {
            return Err("Pick one row or one column of cells for the trend lines.".into());
        }
        for i in 0..count {
            let part = if count == 1 && (rows == 1 || cols == 1) {
                source
            } else if wide == 1 && rows == count {
                Range { r0: source.r0 + i, r1: source.r0 + i, ..source }
            } else if high == 1 && cols == count {
                Range { c0: source.c0 + i, c1: source.c0 + i, ..source }
            } else {
                return Err(format!("{count} cells need {count} rows or columns of numbers, one for each."));
            };
            let (r, c) = if wide == 1 { (range.r0 + i, range.c0) } else { (range.r0, range.c0 + i) };
            let cells = spell(part.r0, part.c0, part.r1, part.c1);
            new.push(Spark { at: spell(r, c, r, c), source: format!("{}!{cells}", format_sheet_qualifier(&name)), group: group.clone() });
        }
        self.change_extra(range.sheet, |x| {
            x.sparks.retain(|s| !new.iter().any(|n| n.at == s.at));
            x.sparks.extend(new);
            Ok(())
        })
    }

    pub fn clear_sparks(&mut self, range: Range) -> Res<()> {
        self.change_extra(range.sheet, |x| {
            x.sparks.retain(|s| cell(&s.at).is_none_or(|(r, c)| r < range.r0 || r > range.r1 || c < range.c0 || c > range.c1));
            Ok(())
        })
    }

    /// The numbers behind each small chart.
    pub(crate) fn spark_values(&self, sheet: u32) -> Res<Vec<Value>> {
        let mut out = Vec::new();
        for spark in self.extra().get(sheet as usize).map(|x| &x.sparks).into_iter().flatten() {
            let (Some((r, c)), Some(range)) = (cell(&spark.at), self.cells_of(sheet, &spark.source)) else { continue };
            let range = self.clamp_to_used(range)?;
            let mut values = Vec::new();
            'all: for r in range.r0..=range.r1 {
                for c in range.c0..=range.c1 {
                    if values.len() == 1000 {
                        break 'all;
                    }
                    values.push(match self.model.get_model().get_cell_value_by_index(range.sheet, r, c)? {
                        CellValue::Number(n) => json!(n),
                        _ => Value::Null,
                    });
                }
            }
            let open = &spark.group[..spark.group.find('>').unwrap_or(0)];
            let kind = match crate::extras::attribute(open, "type").as_deref() {
                Some("column") => "column",
                Some("stacked") => "winLoss",
                _ => "line",
            };
            let color = spark.group.find("colorSeries").and_then(|at| crate::extras::attribute(&spark.group[at..], "rgb"));
            let color = color.filter(|c| c.len() == 8).map(|c| format!("#{}", &c[2..]));
            out.push(json!({ "r": r, "c": c, "kind": kind, "color": color, "values": values, "source": spark.source }));
        }
        Ok(out)
    }

    pub fn group(&mut self, sheet: u32, from: i32, to: i32, out: bool) -> Res<()> {
        if to - from > 100_000 || to >= MAX_ROW {
            return Err("Pick the rows to group, not the whole sheet.".into());
        }
        let deep = self.extra().get(sheet as usize).is_some_and(|x| x.levels.range(from..=to).any(|(_, l)| *l == DEEPEST));
        if deep && !out {
            return Err("Groups can be 7 deep at most.".into());
        }
        let mark = self.mark();
        let hidden: Vec<(i32, i32)> = self.shut_rows(sheet, from, to)?;
        self.change_extra(sheet, |x| {
            for r in from..=to {
                let level = x.levels.get(&r).copied().unwrap_or(0);
                match if out { level.saturating_sub(1) } else { level + 1 } {
                    0 => x.levels.remove(&r),
                    l => x.levels.insert(r, l),
                };
            }
            Ok(())
        })?;
        // Rows left hidden outside a group could not be opened again.
        if out && self.mark() > mark && !hidden.is_empty() {
            self.fold(sheet, &hidden, false)?;
            self.join(mark);
        }
        Ok(())
    }

    fn shut_rows(&self, sheet: u32, from: i32, to: i32) -> Res<Vec<(i32, i32)>> {
        let ws = self.model.get_model().workbook.worksheet(sheet)?;
        Ok(ws.rows.iter().filter(|r| r.hidden && r.r >= from && r.r <= to).map(|r| (r.r, r.r)).collect())
    }

    pub fn fold(&mut self, sheet: u32, rows: &[(i32, i32)], hide: bool) -> Res<()> {
        self.action(|m, n| {
            for &(from, to) in rows {
                m.set_rows_hidden(sheet, from, to, hide)?;
                *n += 1;
            }
            Ok(())
        })
    }

    /// Sorts a table by one column and puts a total under each of its groups, all in one step.
    pub fn subtotals(&mut self, range: Range, by: i32, op: &str, columns: &[i32]) -> Res<()> {
        let mark = self.mark();
        let done = self.subtotal(range, by, op, columns);
        if done.is_err() {
            self.back_to(mark)?;
        } else {
            self.join(mark);
        }
        done
    }

    fn subtotal(&mut self, range: Range, by: i32, op: &str, columns: &[i32]) -> Res<()> {
        let (code, word) = match op {
            "sum" => (9, "total"),
            "average" => (1, "average"),
            "count" => (3, "count"),
            "max" => (4, "largest"),
            "min" => (5, "smallest"),
            _ => return Err(format!("Unknown calculation \"{op}\".")),
        };
        let range = self.clamp_to_used(range)?;
        let sheet = range.sheet;
        let columns: Vec<i32> = columns.iter().copied().filter(|c| *c != by && *c >= range.c0 && *c <= range.c1).collect();
        if range.r1 <= range.r0 || columns.is_empty() {
            return Err("Pick a table with headings and at least one column of numbers.".into());
        }
        if self.filter(sheet).is_some() {
            return Err("Turn the filter off first, so no hidden rows are left out.".into());
        }
        self.sort(range, &[SortKey { column: by, ascending: true }], true)?;
        let mut groups: Vec<(String, i32, i32)> = Vec::new();
        for r in range.r0 + 1..=range.r1 {
            let text = self.model.get_formatted_cell_value(sheet, r, by)?;
            match groups.last_mut() {
                Some(g) if g.0.to_lowercase() == text.to_lowercase() => g.2 = r,
                _ => groups.push((text, r, r)),
            }
        }
        if groups.len() > 2000 {
            return Err(format!("That column has {} different values, too many for subtotals.", groups.len()));
        }
        // The heading's format, so totals of money look like money.
        let totals = |r: i32, first: i32, last: i32| -> Vec<(i32, i32, String)> {
            columns.iter().map(|&c| (r, c, format!("=SUBTOTAL({code},{})", spell(first, c, last, c)))).collect()
        };
        let labels: Vec<String> = groups
            .iter()
            .map(|g| self.as_text(&format!("{} {word}", if g.0.is_empty() { "(Blank)" } else { &g.0 })))
            .collect();
        let mut ops = Vec::new();
        let before = self.revision;
        self.action(|m, n| {
            let mut insert = |m: &mut ironcalc_base::UserModel<'static>, n: &mut usize, at: i32, label: &str, first: i32, last: i32| -> Res<()> {
                *n += shift_names(m, sheet, "insertRows", &[(at, 1)])?;
                m.insert_rows(sheet, at, 1)?;
                *n += 1;
                ops.push(Op::Cells { sheet, op: "insertRows".into(), at, count: 1 });
                let mut cells = totals(at, first, last);
                cells.push((at, by, label.to_string()));
                let looks: Vec<_> = (range.c0..=range.c1).map(|c| m.get_cell_style(sheet, last, c)).collect::<Res<_>>()?;
                for (r, c, text) in cells {
                    m.set_user_input(sheet, r, c, &text)?;
                    *n += 1;
                }
                Self::select(m, sheet, at, range.c0, at, range.c1)?;
                let looks: Vec<_> = looks
                    .into_iter()
                    .map(|mut s| {
                        s.font.b = true;
                        s.quote_prefix = false;
                        s
                    })
                    .collect();
                m.on_paste_styles(&[looks])?;
                *n += 1;
                Ok(())
            };
            insert(m, n, range.r1 + 1, &format!("Grand {word}"), range.r0 + 1, range.r1)?;
            for ((_, first, last), label) in groups.iter().zip(&labels).rev() {
                insert(m, n, last + 1, label, *first, *last)?;
            }
            Ok(())
        })?;
        self.note_ops(before, ops);
        self.change_extra(sheet, |x| {
            for (i, (_, first, last)) in groups.iter().enumerate() {
                for r in *first..=*last {
                    x.levels.insert(r + i as i32, 2);
                }
                x.levels.insert(last + i as i32 + 1, 1);
            }
            Ok(())
        })
    }

    /// Every name, with what it stands for.
    pub fn names(&self) -> Vec<Value> {
        let sheets = self.sheets();
        self.model
            .get_defined_name_list()
            .into_iter()
            .map(|(name, scope, formula)| {
                let refers = formula.trim_start_matches('=').to_string();
                let first = scope.unwrap_or(0);
                let range = self.cells_of(first, &refers);
                json!({
                    "name": name, "scope": scope, "refers": refers, "range": range,
                    "sheet": scope.and_then(|s| sheets.get(s as usize)).map(|s| s.name.clone()),
                })
            })
            .collect()
    }

    pub fn set_name(&mut self, old: Option<(String, Option<u32>)>, name: &str, refers: &str) -> Res<()> {
        let (name, refers) = (name.trim(), refers.trim().trim_start_matches('='));
        let list = self.model.get_defined_name_list();
        if refers.is_empty() {
            let (name, scope) = old.ok_or("Pick the cells for the name.")?;
            return self.action(|m, n| {
                m.delete_defined_name(&name, scope)?;
                *n += 1;
                Ok(())
            });
        }
        let same = old.as_ref().is_some_and(|o| o.0.eq_ignore_ascii_case(name));
        if !same && list.iter().any(|k| k.0.eq_ignore_ascii_case(name)) {
            return Err(format!("There is already a name \"{name}\"."));
        }
        let bad = || format!("\"{name}\" can't be a name. Use letters, numbers and _, start with a letter, and avoid ones that look like a cell.");
        let fine = name.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_')
            && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '.'))
            && !["r", "c"].contains(&name.to_lowercase().as_str())
            && (crate::tools::parse_range(0, name).is_err() || name.chars().all(|c| c.is_ascii_alphabetic()));
        if !fine {
            return Err(bad());
        }
        let scope = old.as_ref().and_then(|o| o.1);
        // A name has to say which sheet it means.
        let here = scope.unwrap_or(0);
        // Without its $ signs, Excel would shift the cells with the formula that uses the name.
        // One that a file already has that way is left as it was.
        let was = old.as_ref().and_then(|o| list.iter().find(|k| k.0.eq_ignore_ascii_case(&o.0) && k.1 == o.1));
        let kept = was.is_some_and(|k| k.2.trim_start_matches('=') == refers);
        let named = list.iter().any(|k| k.0.eq_ignore_ascii_case(refers));
        let formula = match self.cells_of(here, refers) {
            Some(range) if !kept && !named && !refers.contains('$') => absolute(&self.sheet_name(range.sheet)?, &range),
            _ => refers.to_string(),
        };
        self.action(|m, n| {
            match &old {
                Some((was, scope)) => m.update_defined_name(was, *scope, name, *scope, &formula)?,
                None => m.new_defined_name(name, None, &formula)?,
            }
            *n += 1;
            Ok(())
        })
    }

    pub fn set_link(&mut self, sheet: u32, r: i32, c: i32, to: &str, text: Option<&str>) -> Res<()> {
        let to = to.trim();
        let link = if let Some(place) = to.strip_prefix('#') {
            let range = self.cells_of(sheet, place).ok_or(format!("There is no place called \"{place}\"."))?;
            let location = if self.model.get_defined_name_list().iter().any(|k| k.0.eq_ignore_ascii_case(place)) {
                place.to_string()
            } else {
                format!("{}!{}", format_sheet_qualifier(&self.sheet_name(range.sheet)?), spell(range.r0, range.c0, range.r1, range.c1))
            };
            Link::Internal { location, tooltip: None }
        } else {
            Link::External { target: web(to)?, tooltip: None }
        };
        let empty = self.kind(sheet, r, c)? == "empty";
        let label = text.map(str::trim).filter(|t| !t.is_empty()).map(|t| self.as_text(t)).or(empty.then(|| to.trim_start_matches('#').to_string()));
        self.action(|m, n| {
            // Typed first, so the text of an address does not make a link of its own.
            if let Some(label) = &label {
                m.set_user_input(sheet, r, c, label)?;
                *n += 1;
            }
            let was = m.get_cell_link(sheet, r, c)?;
            if was.as_ref() != Some(&link) {
                m.set_cell_link(sheet, r, c, link, None)?;
                *n += 1;
            }
            Ok(())
        })
    }

    pub fn unlink(&mut self, range: Range) -> Res<()> {
        let links: Vec<(i32, i32)> = self
            .links(range.sheet)?
            .into_iter()
            .filter(|l| !l.fixed && l.r >= range.r0 && l.r <= range.r1 && l.c >= range.c0 && l.c <= range.c1)
            .map(|l| (l.r, l.c))
            .collect();
        self.action(|m, n| {
            for (r, c) in links {
                m.delete_cell_link(range.sheet, r, c)?;
                *n += 1;
                let mut look = m.get_cell_style(range.sheet, r, c)?;
                look.font.u = false;
                look.font.color = Default::default();
                Self::select(m, range.sheet, r, c, r, c)?;
                m.on_paste_styles(&[vec![look]])?;
                *n += 1;
            }
            Ok(())
        })
    }

    pub fn links(&self, sheet: u32) -> Res<Vec<LinkView>> {
        Ok(self
            .model
            .get_links_list(sheet)?
            .into_iter()
            .map(|l| {
                let (to, inside) = match l.link {
                    Link::External { target, .. } => (target, false),
                    Link::Internal { location, .. } => (location, true),
                };
                LinkView { r: l.row, c: l.column, to, inside, fixed: l.dynamic }
            })
            .collect())
    }

    pub fn paint(&mut self, from: Range, to: Range) -> Res<()> {
        // A whole column keeps the look for what is typed further down later.
        let mut whole = Vec::new();
        if to.r0 == 1 && to.r1 == MAX_ROW && self.visible_spans(to).len() == 1 {
            let full = from.r0 == 1 && from.r1 == MAX_ROW;
            if full || from.r0 == from.r1 {
                let wide = from.c1 - from.c0 + 1;
                for c in to.c0..=to.c1.min(to.c0 + 255) {
                    let look = self.model.get_cell_style(from.sheet, if full { MAX_ROW } else { from.r0 }, from.c0 + (c - to.c0) % wide)?;
                    whole.push((Range { c0: c, c1: c, ..to }, parts_of(&look)));
                }
            }
        }
        let from = self.clamp_to_used(from)?;
        let to = if to.r1 == MAX_ROW || to.c1 == crate::doc::MAX_COL { self.clamp_to_used(to)? } else { to };
        let (high, wide) = (from.r1 - from.r0 + 1, from.c1 - from.c0 + 1);
        // One click takes a pattern as big as the one that was picked up.
        let one = to.r0 == to.r1 && to.c0 == to.c1;
        let to = if one { Range { r1: (to.r0 + high - 1).min(MAX_ROW), c1: (to.c0 + wide - 1).min(crate::doc::MAX_COL), ..to } } else { to };
        Self::check_size(&from)?;
        Self::check_size(&to)?;
        let spans = self.visible_spans(to);
        self.action(|m, n| {
            for (column, parts) in &whole {
                for (path, value) in parts {
                    m.update_range_style(&column.area(), path, value)?;
                    *n += 1;
                }
            }
            for span in spans {
                let mut looks = Vec::new();
                for r in span.r0..=span.r1 {
                    let mut row = Vec::new();
                    for c in span.c0..=span.c1 {
                        let mut look = m.get_cell_style(from.sheet, from.r0 + (r - to.r0) % high, from.c0 + (c - to.c0) % wide)?;
                        look.quote_prefix = m.get_cell_style(to.sheet, r, c)?.quote_prefix;
                        row.push(look);
                    }
                    looks.push(row);
                }
                Self::select(m, to.sheet, span.r0, span.c0, span.r1, span.c1)?;
                m.on_paste_styles(&looks)?;
                *n += 1;
            }
            Ok(())
        })
    }

    /// Texts already in the column that begin with what is typed, the nearest first.
    pub fn completions(&self, sheet: u32, r: i32, c: i32, typed: &str) -> Res<Vec<String>> {
        let want = typed.to_lowercase();
        let (rows, _) = self.used(sheet)?;
        let mut out: Vec<String> = Vec::new();
        if want.trim().is_empty() {
            return Ok(out);
        }
        // Up and down from the cell, a row at a time.
        for d in 1..=rows.max(r).min(20_000) {
            for row in [r - d, r + d] {
                if row < 1 || row > rows || self.kind(sheet, row, c)? != "text" {
                    continue;
                }
                let content = self.content(sheet, row, c)?;
                if content.starts_with(['=', '\'']) || content.contains('\n') || content.len() > 200 {
                    continue;
                }
                let folded = content.to_lowercase();
                if folded.starts_with(&want) && folded != want && !out.iter().any(|o| o.to_lowercase() == folded) {
                    out.push(content);
                    if out.len() == 6 {
                        return Ok(out);
                    }
                }
            }
        }
        Ok(out)
    }

    pub fn add_figure(&mut self, sheet: u32, r: i32, c: i32, kind: &str, title: &str, data: Range) -> Res<()> {
        let data = self.clamp_to_used(data)?;
        let name = self.sheet_name(data.sheet)?;
        if data.r1 <= data.r0 || data.c1 <= data.c0 {
            return Err("A chart needs names in the first column, numbers beside them, and headings on top.".into());
        }
        let last = if kind == "pie" { data.c0 + 1 } else { data.c1.min(data.c0 + 24) };
        let line = |r0: i32, c0: i32, r1: i32, c1: i32| absolute(&name, &Range { sheet: data.sheet, r0, c0, r1, c1 });
        let series = (data.c0 + 1..=last)
            .map(|c| SeriesSpec {
                name_ref: Some(line(data.r0, c, data.r0, c)),
                values: line(data.r0 + 1, c, data.r1, c),
                ..SeriesSpec::default()
            })
            .collect();
        let taken = self.extra().iter().flat_map(|x| &x.figures).count();
        let spec = ChartSpec {
            id: format!("layers-{}-{taken}", self.revision + 1),
            sheet: self.sheet_name(sheet)?,
            row: (r - 1).max(0) as u32,
            col: (c - 1).max(0) as u32,
            title: match title.trim() {
                "" if last == data.c0 + 1 => self.model.get_formatted_cell_value(data.sheet, data.r0, last)?,
                title => title.to_string(),
            },
            kind: if kind == "pie" { "column" } else { kind }.to_string(),
            categories: Some(line(data.r0 + 1, data.c0, data.r1, data.c0)),
            series,
            ..ChartSpec::default()
        };
        let names: Vec<String> = self.sheets().into_iter().map(|s| s.name).collect();
        let mut chart = charts::build(&spec, &|n| names.iter().find(|k| k.eq_ignore_ascii_case(n)).cloned())?;
        if kind == "pie" {
            chart.kind = "pieChart".into();
            for s in &mut chart.series {
                s.kind = "pie".into();
            }
        }
        let chart = serde_json::to_value(&chart).map_err(|e| e.to_string())?;
        self.change_extra(sheet, |x| {
            x.figures.push(Figure { kept: false, chart });
            Ok(())
        })
    }

    pub fn move_figure(&mut self, sheet: u32, id: &str, r: i32, c: i32) -> Res<()> {
        self.change_extra(sheet, |x| {
            let figure = x.figures.iter_mut().find(|f| f.chart["id"] == id).ok_or("That chart is gone.")?;
            if figure.kept {
                return Err("Charts made in Excel stay where Excel put them.".into());
            }
            figure.chart["anchor"]["from"] = json!({ "row": (r - 1).max(0), "col": (c - 1).max(0), "dx": 0.0, "dy": 0.0 });
            Ok(())
        })
    }

    pub fn remove_figure(&mut self, sheet: u32, id: &str) -> Res<()> {
        self.change_extra(sheet, |x| {
            x.figures.retain(|f| f.chart["id"] != id);
            Ok(())
        })
    }

    /// A chart with the numbers its cells hold now. Nothing when it can't be drawn.
    pub(crate) fn live_chart(&self, figure: &Figure) -> Option<Chart> {
        let mut one = [serde_json::from_value::<Chart>(figure.chart.clone()).ok()?];
        if one[0].unsupported.is_some() {
            return None;
        }
        let place = |r: &charts::Range| {
            let sheet = self.sheet_named(&r.sheet)?;
            Some((sheet, r.cells().map(|(r, c)| (r as i32 + 1, c as i32 + 1)).collect::<Vec<_>>()))
        };
        charts::fill_live(&mut one, &|r, text| {
            let (sheet, cells) = place(r)?;
            cells
                .into_iter()
                .map(|(r, c)| {
                    if text {
                        return self.model.get_formatted_cell_value(sheet, r, c).ok().map(Value::from);
                    }
                    Some(match self.model.get_model().get_cell_value_by_index(sheet, r, c).ok()? {
                        CellValue::Number(n) => json!(n),
                        _ => Value::Null,
                    })
                })
                .collect()
        });
        if !figure.kept {
            charts::link_formats(&mut one, &|r| {
                let (sheet, cells) = place(r)?;
                let (r, c) = *cells.first()?;
                self.model.get_cell_style(sheet, r, c).ok().map(|s| s.num_fmt)
            });
        }
        let [chart] = one;
        chart.unsupported.is_none().then_some(chart)
    }

    pub(crate) fn figure_views(&self, sheet: u32) -> Res<Vec<Value>> {
        let figures = self.extra().get(sheet as usize).map(|x| &x.figures);
        Ok(figures
            .into_iter()
            .flatten()
            .map(|f| match self.live_chart(f) {
                Some(chart) => json!({ "kept": f.kept, "chart": chart }),
                None => {
                    let mut chart = f.chart.clone();
                    chart["unsupported"] = json!("not drawn");
                    chart["series"] = json!([]);
                    json!({ "kept": f.kept, "chart": chart })
                }
            })
            .collect())
    }
}

/// Only addresses that open a page or write a mail.
pub fn web(to: &str) -> Res<String> {
    let bad = || format!("\"{to}\" is not a web address. Use one like https://example.com, or a mail address.");
    if to.is_empty() || to.contains(char::is_whitespace) {
        return Err(bad());
    }
    let mail = !to.contains(['/', ':']) && to.contains('@');
    let full = if mail {
        format!("mailto:{to}")
    } else if to.contains(':') {
        to.to_string()
    } else {
        format!("https://{to}")
    };
    let url = url::Url::parse(&full).map_err(|_| bad())?;
    let named = url.scheme() == "mailto" || url.host_str().is_some_and(|h| h.contains('.') || h == "localhost");
    if !matches!(url.scheme(), "http" | "https" | "mailto") || !named {
        return Err(bad());
    }
    Ok(full)
}

#[cfg(test)]
#[path = "adds_tests.rs"]
mod tests;
