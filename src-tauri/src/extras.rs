//! What a workbook holds besides its cells: comments, rules for what may be typed, row groups,
//! trend lines, summary tables and charts in the sheet. The engine does not hold them, so they
//! live next to it, one `Extra` for each sheet, and follow the same changes, with the same rules,
//! that saving applies to the file.
use std::collections::{BTreeMap, HashMap};
use std::io::{Cursor, Read};

use quick_xml::events::Event;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use xlsx_patch::charts;
use xlsx_patch::refs::{adjust_formula, adjust_sqref_list, format_cell_ref, parse_a1_range, rename_sheet_in_formula, shift_formula, RowColShift};

use crate::doc::{Doc, Op, Range, Res, MAX_COL, MAX_ROW};
use crate::tools::parse_range;

const MAX_CHOICES: usize = 2_000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub at: String,
    pub text: String,
    pub author: String,
    /// A conversation made in Excel. Reading only.
    pub talk: bool,
}

/// A rule for what may be typed, as the file spells it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Check {
    /// The cells it is on.
    pub on: String,
    pub attrs: BTreeMap<String, String>,
    pub a: String,
    pub b: String,
}

/// A small chart inside a cell.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spark {
    pub at: String,
    pub source: String,
    /// The look it shares with the ones made with it: attributes and colours, as the file writes them.
    pub group: String,
}

/// A chart in the sheet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Figure {
    /// It was in the file, so it only needs to be kept.
    pub kept: bool,
    pub chart: Value,
}

/// The question behind a summary table: which table, and what goes where.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pivot {
    /// The table with its headings, as `Sheet!$A$1:$D$9`.
    pub source: String,
    pub rows: Vec<Field>,
    pub cols: Vec<Field>,
    pub values: Vec<Measure>,
    pub filters: Vec<Pick>,
    /// Leave out the totals.
    pub plain: bool,
    /// The cells it fills.
    pub area: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Field {
    pub name: String,
    /// Dates by `day`, `month`, `quarter` or `year`.
    pub period: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Measure {
    pub op: String,
    pub name: String,
}

/// Only rows where the column has one of these values.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pick {
    pub name: String,
    pub values: Vec<String>,
}

/// Everything on one sheet that is not in its cells.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Extra {
    pub name: String,
    pub notes: Vec<Note>,
    pub checks: Vec<Check>,
    /// How deep each grouped row is.
    pub levels: BTreeMap<i32, u8>,
    pub sparks: Vec<Spark>,
    pub figures: Vec<Figure>,
    pub pivot: Option<Pivot>,
}

/// One entry of a list: what it shows, and what to type to get it.
pub type Choice = (String, String);

#[derive(Default)]
pub struct Node {
    pub name: String,
    pub attrs: HashMap<String, String>,
    pub text: String,
    pub children: Vec<Node>,
}

impl Node {
    pub fn parse(xml: &str) -> Res<Node> {
        let mut reader = quick_xml::Reader::from_str(xml);
        let mut open = vec![Node::default()];
        let start = |e: &quick_xml::events::BytesStart| -> Node {
            let local = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
            Node {
                name: local(e.local_name().as_ref()),
                attrs: e
                    .attributes()
                    .flatten()
                    .filter_map(|a| {
                        Some((local(a.key.local_name().as_ref()), a.unescape_value().ok()?.into_owned()))
                    })
                    .collect(),
                ..Node::default()
            }
        };
        loop {
            match reader.read_event().map_err(|e| e.to_string())? {
                Event::Start(e) => open.push(start(&e)),
                Event::Empty(e) => {
                    let node = start(&e);
                    open.last_mut().ok_or("bad XML")?.children.push(node);
                }
                Event::End(_) => {
                    let node = open.pop().ok_or("bad XML")?;
                    open.last_mut().ok_or("bad XML")?.children.push(node);
                }
                Event::Text(t) => {
                    let text = t.unescape().map_err(|e| e.to_string())?;
                    open.last_mut().ok_or("bad XML")?.text.push_str(&text);
                }
                Event::CData(t) => {
                    let text = String::from_utf8_lossy(&t).into_owned();
                    open.last_mut().ok_or("bad XML")?.text.push_str(&text);
                }
                Event::Eof => break,
                _ => {}
            }
        }
        open.into_iter().next().ok_or("bad XML".into())
    }

    pub fn attr(&self, name: &str) -> &str {
        self.attrs.get(name).map_or("", String::as_str)
    }

    /// Every element called `name`, at any depth.
    pub fn all<'a>(&'a self, name: &str) -> Vec<&'a Node> {
        let mut out = Vec::new();
        for child in &self.children {
            if child.name == name {
                out.push(child);
            }
            out.extend(child.all(name));
        }
        out
    }

    pub fn first(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|n| n.name == name)
    }

    /// The text of a rich or plain string, without phonetic hints.
    fn string(&self) -> String {
        if self.name == "rPh" {
            return String::new();
        }
        let own = if self.name == "t" { self.text.as_str() } else { "" };
        own.to_string() + &self.children.iter().map(Node::string).collect::<String>()
    }
}

/// `target` as a path in the package, seen from the folder `from`.
fn resolve(from: &str, target: &str) -> String {
    if let Some(path) = target.strip_prefix('/') {
        return path.to_string();
    }
    let mut parts: Vec<&str> = from.split('/').filter(|p| !p.is_empty()).collect();
    for part in target.split('/') {
        match part {
            ".." => {
                parts.pop();
            }
            "." | "" => {}
            _ => parts.push(part),
        }
    }
    parts.join("/")
}

pub struct Package<'a>(pub zip::ZipArchive<Cursor<&'a [u8]>>);

impl Package<'_> {
    pub fn text(&mut self, path: &str) -> Option<String> {
        let mut out = String::new();
        self.0.by_name(path).ok()?.read_to_string(&mut out).ok()?;
        Some(out)
    }

    /// The parts `path` points to: id, kind and place.
    pub fn links(&mut self, path: &str) -> Vec<(String, String, String)> {
        let (folder, file) = path.rsplit_once('/').unwrap_or(("", path));
        let rels = format!("{folder}/_rels/{file}.rels");
        let rels = rels.trim_start_matches('/');
        let Some(node) = self.text(rels).and_then(|x| Node::parse(&x).ok()) else {
            return Vec::new();
        };
        node.all("Relationship")
            .into_iter()
            .map(|r| {
                let kind = r.attr("Type").rsplit('/').next().unwrap_or("").to_string();
                (r.attr("Id").to_string(), kind, resolve(folder, r.attr("Target")))
            })
            .collect()
    }
}

/// The `dataValidations` blocks of a sheet, without reading its cells as XML.
fn validation_blocks(xml: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(found) = xml[from..].find("dataValidations") {
        let at = from + found;
        from = at + 1;
        let Some(open) = xml[..at].rfind('<') else { continue };
        if xml[open..at].contains(['/', '>', ' ']) {
            continue;
        }
        let close = format!("</{}", &xml[open + 1..at + "dataValidations".len()]);
        let Some(end) = xml[at..].find(&close) else { continue };
        let end = at + end + close.len();
        let Some(tail) = xml[end..].find('>') else { continue };
        out.push(&xml[open..=end + tail]);
        from = end;
    }
    out
}


pub const LAYERS_NS: &str = "urn:layers:summary-tables";

fn checks(xml: &str) -> Vec<Check> {
    let mut out = Vec::new();
    for block in validation_blocks(xml) {
        let Ok(node) = Node::parse(block) else { continue };
        for v in node.all("dataValidation") {
            // Newer files put the formula and the cells in elements of their own.
            let formula = |name: &str| {
                v.first(name).map_or(String::new(), |k| {
                    k.first("f").map_or(k.text.as_str(), |f| f.text.as_str()).trim().to_string()
                })
            };
            let on = match v.first("sqref") {
                Some(s) => s.text.trim(),
                None => v.attr("sqref"),
            };
            out.push(Check {
                on: on.to_string(),
                a: formula("formula1"),
                b: formula("formula2"),
                attrs: v
                    .attrs
                    .iter()
                    .filter(|(k, _)| !matches!(k.as_str(), "sqref" | "uid"))
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect(),
            });
        }
    }
    out
}

fn plain_notes(xml: &str) -> Vec<Note> {
    let Ok(node) = Node::parse(xml) else {
        return Vec::new();
    };
    let authors: Vec<&str> = node.all("author").iter().map(|a| a.text.trim()).collect();
    node.all("comment")
        .into_iter()
        .map(|c| {
            let author = c
                .attr("authorId")
                .parse::<usize>()
                .ok()
                .and_then(|i| authors.get(i).copied())
                // Threads name their author by an id in the plain copy.
                .filter(|a| !a.starts_with("tc={") && *a != "Layers")
                .unwrap_or("");
            let text = c.string().replace("\r\n", "\n");
            // Excel starts a note with its author's name; other apps leave it out.
            let body = text
                .strip_prefix(author)
                .and_then(|t| t.strip_prefix(':'))
                .unwrap_or(&text);
            Note {
                at: c.attr("ref").to_string(),
                text: body.trim().to_string(),
                author: author.to_string(),
                talk: false,
            }
        })
        .collect()
}

/// Conversations, one text per cell, replies on lines of their own.
fn threads(xml: &str, people: &HashMap<String, String>) -> Vec<Note> {
    let Ok(node) = Node::parse(xml) else {
        return Vec::new();
    };
    let mut out: Vec<Note> = Vec::new();
    for c in node.all("threadedComment") {
        let who = people.get(c.attr("personId")).map_or("", String::as_str);
        let text = c.first("text").map_or("", |t| t.text.as_str()).trim().replace("\r\n", "\n");
        let said = if who.is_empty() { text } else { format!("{who}: {text}") };
        match out.iter_mut().find(|k| k.at == c.attr("ref")) {
            Some(k) => k.text = format!("{}\n{said}", k.text),
            None => out.push(Note {
                at: c.attr("ref").to_string(),
                text: said,
                author: String::new(),
                talk: true,
            }),
        }
    }
    out
}

/// The depth of each grouped row, read off the row tags without reading the cells as XML.
fn levels(xml: &str) -> BTreeMap<i32, u8> {
    let mut out = BTreeMap::new();
    if !xml.contains("outlineLevel=") {
        return out;
    }
    let mut last = 0;
    for (_, tag) in row_tags(xml) {
        let value = |name: &str| attribute(tag, name).and_then(|v| v.parse::<i32>().ok());
        last = value("r").unwrap_or(last + 1);
        if let Some(level) = value("outlineLevel").filter(|l| (1..=7).contains(l)) {
            out.insert(last, level as u8);
        }
    }
    out
}

/// Every `<row …>` tag and where it starts.
pub fn row_tags(xml: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut from = 0;
    std::iter::from_fn(move || loop {
        let at = from + xml[from..].find("row")?;
        from = at + 3;
        let open = xml[..at].rfind('<')?;
        let prefix = &xml[open + 1..at];
        let named = prefix.is_empty() || (prefix.ends_with(':') && !prefix.contains([' ', '/', '>']));
        if !named || !xml[at + 3..].starts_with([' ', '>', '/', '\n', '\r', '\t']) {
            continue;
        }
        let end = at + xml[at..].find('>')?;
        from = end;
        return Some((open, &xml[open..=end]));
    })
}

pub fn attribute(tag: &str, name: &str) -> Option<String> {
    let mut from = 0;
    while let Some(found) = tag[from..].find(name) {
        let at = from + found;
        from = at + name.len();
        if !tag[..at].ends_with([' ', '\n', '\t', '\r']) {
            continue;
        }
        let rest = tag[from..].trim_start().strip_prefix('=')?.trim_start();
        let quote = rest.chars().next()?;
        return Some(rest[1..].split(quote).next()?.to_string());
    }
    None
}

fn sparks(xml: &str) -> Vec<Spark> {
    let mut out = Vec::new();
    let mut from = 0;
    // Each group as its own piece: its attributes, its colours, then its cells.
    while let Some(found) = xml[from..].find("sparklineGroup ").or_else(|| xml[from..].find("sparklineGroup>")) {
        let at = from + found;
        from = at + 14;
        let Some(open) = xml[..at].rfind('<') else { continue };
        let prefix = xml[open + 1..at].to_string();
        if prefix.contains(['/', ' ', '>']) {
            continue;
        }
        let close = format!("</{prefix}sparklineGroup>");
        let Some(end) = xml[at..].find(&close).map(|e| at + e) else { continue };
        let body = &xml[open..end];
        let list = format!("<{prefix}sparklines");
        let Some(cells) = body.find(&list) else { continue };
        let group = body[..cells].replace(&format!("<{prefix}"), "<x14:").replace(&format!("</{prefix}"), "</x14:");
        let group = without(&group, "xr2:uid");
        if let Ok(node) = Node::parse(&format!("<g>{}</g>", &body[cells..])) {
            for k in node.all("sparkline") {
                let text = |n: &str| k.first(n).map_or(String::new(), |f| f.text.trim().to_string());
                out.push(Spark { at: text("sqref"), source: text("f"), group: group.clone() });
            }
        }
        from = end;
    }
    out
}

fn without(tag: &str, name: &str) -> String {
    let Some(at) = tag.find(&format!(" {name}=\"")) else { return tag.to_string() };
    let rest = &tag[at + name.len() + 3..];
    match rest.find('"') {
        Some(end) => format!("{}{}", &tag[..at], &rest[end + 1..]),
        None => tag.to_string(),
    }
}

/// What the file holds besides its cells, for every sheet the engine opens.
pub fn read(bytes: &[u8]) -> Res<Vec<Extra>> {
    let mut zip = Package(zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| e.to_string())?);
    let main = zip
        .links("")
        .into_iter()
        .find(|l| l.1 == "officeDocument")
        .map_or("xl/workbook.xml".to_string(), |l| l.2);
    let book = Node::parse(&zip.text(&main).ok_or("no workbook")?)?;
    let links = zip.links(&main);
    let mut people = HashMap::new();
    let mut pivots: HashMap<String, Pivot> = HashMap::new();
    for (_, kind, path) in &links {
        match kind.as_str() {
            "person" => {
                if let Some(Ok(node)) = zip.text(path).map(|x| Node::parse(&x)) {
                    for p in node.all("person") {
                        people.insert(p.attr("id").to_string(), p.attr("displayName").to_string());
                    }
                }
            }
            "customXml" => {
                if let Some(xml) = zip.text(path).filter(|x| x.contains(LAYERS_NS)) {
                    let text = Node::parse(&xml)?.children.first().map(|n| n.text.clone()).unwrap_or_default();
                    pivots = serde_json::from_str(&text).unwrap_or_default();
                }
            }
            _ => {}
        }
    }
    let mut sheets = Vec::new();
    let mut drawn = false;
    for s in book.all("sheet") {
        let name = s.attr("name").to_string();
        let mut extra = Extra { pivot: pivots.remove(&name), name, ..Extra::default() };
        if let Some((_, _, path)) = links.iter().find(|l| l.0 == s.attr("id") && l.1 == "worksheet") {
            let mut talks = Vec::new();
            for (_, kind, part) in zip.links(path) {
                match kind.as_str() {
                    "comments" => extra.notes.extend(zip.text(&part).map(|x| plain_notes(&x)).unwrap_or_default()),
                    "threadedComment" => talks.extend(zip.text(&part).map(|x| threads(&x, &people)).unwrap_or_default()),
                    "drawing" => drawn = true,
                    _ => {}
                }
            }
            extra.notes.retain(|c| !talks.iter().any(|t| t.at == c.at));
            extra.notes.extend(talks);
            let xml = zip.text(path).unwrap_or_default();
            extra.checks = checks(&xml);
            extra.levels = levels(&xml);
            extra.sparks = sparks(&xml);
        }
        sheets.push(extra);
    }
    if drawn {
        for chart in charts::read(bytes).unwrap_or_default() {
            if let Some(sheet) = sheets.iter_mut().find(|s| s.name == chart.sheet) {
                sheet.figures.push(Figure { kept: true, chart: serde_json::to_value(&chart).map_err(|e| e.to_string())? });
            }
        }
    }
    Ok(sheets)
}

fn with_charts(sheets: &mut [Extra], f: impl Fn(&mut [charts::Chart]) -> Result<(), xlsx_patch::PatchError>) {
    for figure in sheets.iter_mut().flat_map(|s| &mut s.figures) {
        if let Ok(chart) = serde_json::from_value::<charts::Chart>(figure.chart.clone()) {
            let mut one = [chart];
            if f(&mut one).is_ok() {
                figure.chart = serde_json::to_value(&one[0]).unwrap_or_default();
            }
        }
    }
}

/// Every formula in the extras of one sheet.
fn formulas(sheet: &mut Extra, mut f: impl FnMut(&str) -> Option<String>) {
    sheet.checks.retain_mut(|c| {
        for text in [&mut c.a, &mut c.b] {
            if !text.is_empty() {
                match f(text) {
                    Some(next) => *text = next,
                    None => return false,
                }
            }
        }
        true
    });
    sheet.sparks.retain_mut(|s| f(&s.source).map(|next| s.source = next).is_some());
    if let Some(p) = &mut sheet.pivot {
        if let Some(next) = f(&p.source) {
            p.source = next;
        }
    }
}

/// Moves everything the way one change to the shape of the workbook moves the cells.
pub fn follow(sheets: &mut Vec<Extra>, op: &Op) {
    match op {
        Op::Cells { sheet, op, at, count } => {
            let moved = *sheet as usize;
            let shift = RowColShift {
                rows: op.ends_with("Rows"),
                start: (at - 1).max(0) as u32,
                count: (*count).max(0) as u32,
                insert: op.starts_with("insert"),
            };
            let Some(name) = sheets.get(moved).map(|s| s.name.clone()) else { return };
            for (i, sheet) in sheets.iter_mut().enumerate() {
                let here = i == moved;
                formulas(sheet, |f| adjust_formula(f, &shift, &name, here).ok());
                if !here {
                    continue;
                }
                let place = |at: &mut String| match adjust_sqref_list(at, &shift) {
                    Ok(Some(next)) => {
                        *at = next;
                        true
                    }
                    _ => false,
                };
                sheet.checks.retain_mut(|c| place(&mut c.on));
                sheet.notes.retain_mut(|c| place(&mut c.at));
                sheet.sparks.retain_mut(|c| place(&mut c.at));
                if let Some(p) = &mut sheet.pivot {
                    if !place(&mut p.area) {
                        sheet.pivot = None;
                    }
                }
                if shift.rows {
                    sheet.levels = std::mem::take(&mut sheet.levels)
                        .into_iter()
                        .filter_map(|(r, l)| Some((shift.adjust_index(r as u32 - 1)? as i32 + 1, l)))
                        .collect();
                }
            }
            with_charts(sheets, |c| charts::shift(c, &name, &shift));
        }
        Op::Sheet { op, sheet, name } => {
            let at = *sheet as usize;
            match op.as_str() {
                "add" => sheets.push(Extra::default()),
                "duplicate" if at < sheets.len() => {
                    let mut copy = sheets[at].clone();
                    copy.figures.clear();
                    copy.pivot = None;
                    copy.name = String::new();
                    for note in &mut copy.notes {
                        note.talk = false;
                    }
                    sheets.insert(at + 1, copy);
                }
                "delete" if at < sheets.len() => {
                    sheets.remove(at);
                }
                "move" if at < sheets.len() => {
                    let moved = sheets.remove(at);
                    let to = name.parse::<usize>().unwrap_or(at);
                    sheets.insert(to.min(sheets.len()), moved);
                }
                "rename" if at < sheets.len() => {
                    let old = std::mem::replace(&mut sheets[at].name, name.clone());
                    if !old.is_empty() {
                        for sheet in sheets.iter_mut() {
                            formulas(sheet, |f| rename_sheet_in_formula(f, &old, name).ok());
                        }
                        with_charts(sheets, |c| charts::rename_sheet(c, &old, name));
                    }
                }
                _ => {}
            }
        }
    }
}

pub fn cell(at: &str) -> Option<(i32, i32)> {
    let (r, c, ..) = parse_a1_range(at)?;
    Some((r as i32 + 1, c as i32 + 1))
}

pub fn spell(r0: i32, c0: i32, r1: i32, c1: i32) -> String {
    let at = |r: i32, c: i32| format_cell_ref(r as u32 - 1, c as u32 - 1);
    if (r0, c0) == (r1, c1) {
        at(r0, c0)
    } else {
        format!("{}:{}", at(r0, c0), at(r1, c1))
    }
}

/// The cells of `on` that are not in `range`.
pub fn outside(on: &str, range: &Range) -> String {
    let mut out = Vec::new();
    for [r0, c0, r1, c1] in boxes(on).into_iter().map(|b| b.map(|n| n as i32)) {
        let (a, b) = (r0.max(range.r0), r1.min(range.r1));
        let (l, r) = (c0.max(range.c0), c1.min(range.c1));
        if a > b || l > r {
            out.push(spell(r0, c0, r1, c1));
            continue;
        }
        if r0 < a {
            out.push(spell(r0, c0, a - 1, c1));
        }
        if b < r1 {
            out.push(spell(b + 1, c0, r1, c1));
        }
        if c0 < l {
            out.push(spell(a, c0, b, l - 1));
        }
        if r < c1 {
            out.push(spell(a, r + 1, b, c1));
        }
    }
    out.join(" ")
}

impl Check {
    pub fn kind(&self) -> &str {
        self.attrs.get("type").map_or("none", String::as_str)
    }
    pub fn flag(&self, name: &str) -> bool {
        matches!(self.attrs.get(name).map(String::as_str), Some("1" | "true"))
    }
    /// Despite its name, `showDropDown` hides the arrow.
    fn arrow(&self) -> bool {
        self.kind() == "list" && !self.flag("showDropDown")
    }
    pub fn covers(&self, r: i32, c: i32) -> bool {
        boxes(&self.on)
            .iter()
            .any(|b| (b[0] as i32..=b[2] as i32).contains(&r) && (b[1] as i32..=b[3] as i32).contains(&c))
    }
}

impl Doc {
    /// The comments, lists, groups and trend lines on one sheet, for the grid.
    pub fn extra_view(&self, sheet: u32) -> Res<Value> {
        let Some(here) = self.extra().get(sheet as usize) else {
            return Ok(json!({ "comments": [], "lists": [], "checked": [], "levels": {}, "sparks": [], "figures": [], "pivot": null }));
        };
        let comments: Vec<Value> = here
            .notes
            .iter()
            .filter_map(|n| {
                let (r, c) = cell(&n.at)?;
                let text = if n.author.is_empty() { n.text.clone() } else { format!("{}: {}", n.author, n.text) };
                Some(json!({ "r": r, "c": c, "text": text, "body": n.text, "talk": n.talk }))
            })
            .collect();
        let mut on: Vec<[u32; 4]> = Vec::new();
        for check in here.checks.iter().filter(|c| c.arrow()) {
            let boxes = boxes(&check.on);
            // A list Layers can't work out gets no arrow.
            let Some(b) = boxes.first() else { continue };
            if self.source(sheet, check, b[0], b[1]).is_some() {
                on.extend(boxes);
            }
        }
        Ok(json!({
            "comments": comments,
            "lists": on,
            "checked": here.checks.iter().flat_map(|c| boxes(&c.on)).collect::<Vec<_>>(),
            "levels": here.levels,
            "sparks": self.spark_values(sheet)?,
            "figures": self.figure_views(sheet)?,
            "pivot": here.pivot,
        }))
    }

    /// The entries of the list on one cell.
    pub fn choices(&self, sheet: u32, r: i32, c: i32) -> Res<Vec<Choice>> {
        let none = "This cell has no list.";
        let here = self.extra().get(sheet as usize).ok_or(none)?;
        let check = here.checks.iter().find(|k| k.kind() == "list" && k.covers(r, c)).ok_or(none)?;
        self.entries(sheet, check, r, c)?.ok_or(none.into())
    }

    /// Nothing when Layers can't work the list out.
    pub(crate) fn entries(&self, sheet: u32, check: &Check, r: i32, c: i32) -> Res<Option<Vec<Choice>>> {
        Ok(Some(match self.source(sheet, check, r.max(1) as u32, c.max(1) as u32) {
            None => return Ok(None),
            Some(Source::Items(items)) => items.into_iter().map(|t| (t.clone(), t)).collect(),
            Some(Source::Cells(range)) => {
                let range = self.clamp_to_used(range)?;
                let mut out: Vec<Choice> = Vec::new();
                for r in range.r0..=range.r1 {
                    for c in range.c0..=range.c1 {
                        let text = self.model.get_formatted_cell_value(range.sheet, r, c)?;
                        if text.is_empty() || out.len() >= MAX_CHOICES {
                            continue;
                        }
                        let input = match self.kind(range.sheet, r, c)? {
                            "text" => self.as_text(&text),
                            _ => Some(self.content(range.sheet, r, c)?)
                                .filter(|t| !t.starts_with('='))
                                .unwrap_or(text.clone()),
                        };
                        out.push((text, input));
                    }
                }
                out
            }
        }))
    }

    /// The cells a formula names, seen from `sheet`. Nothing when it is not a plain reference.
    pub(crate) fn cells_of(&self, sheet: u32, formula: &str) -> Option<Range> {
        let formula = formula.trim().trim_start_matches('=').trim();
        // A name wins over a cell, as in Excel. Names are kept up to date by the engine.
        for (name, _, target) in self.model.get_model().get_defined_name_list() {
            if name.eq_ignore_ascii_case(formula) {
                let (on, cells) = target.trim_start_matches('=').rsplit_once('!')?;
                return parse_range(self.sheet_named(&bare(on))?, &cells.replace('$', "")).ok();
            }
        }
        let (on, cells) = match formula.rsplit_once('!') {
            Some((name, cells)) => (self.sheet_named(&bare(name))?, cells),
            None => (sheet, formula),
        };
        let range = parse_range(on, &cells.replace('$', "")).ok()?;
        (range.r1 <= MAX_ROW && range.c1 <= MAX_COL).then_some(range)
    }

    pub(crate) fn sheet_named(&self, name: &str) -> Option<u32> {
        self.sheets().iter().find(|s| s.name.eq_ignore_ascii_case(name)).map(|s| s.index)
    }

    fn source(&self, sheet: u32, check: &Check, r: u32, c: u32) -> Option<Source> {
        let formula = check.a.trim_start_matches('=').trim();
        if let Some(text) = formula.strip_prefix('"').and_then(|t| t.strip_suffix('"')) {
            let items = text.replace("\"\"", "\"");
            let items = items.split(',').map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
            return Some(Source::Items(items.collect()));
        }
        // Plain references move along with the cell, counted from the list's first cell.
        self.cells_of(sheet, &moved(check, formula, r, c)?).map(Source::Cells)
    }
}

/// A rule's formula as it reads from one of its cells.
pub fn moved(check: &Check, formula: &str, r: u32, c: u32) -> Option<String> {
    let top = boxes(&check.on);
    let (r0, c0) = (top.iter().map(|b| b[0]).min()?, top.iter().map(|b| b[1]).min()?);
    shift_formula(formula, r as i64 - r0 as i64, c as i64 - c0 as i64).ok()
}

enum Source {
    Items(Vec<String>),
    Cells(Range),
}

pub fn bare(sheet: &str) -> String {
    sheet.trim().trim_matches('\'').replace("''", "'")
}

/// Top, left, bottom, right of each part, counted from 1.
pub fn boxes(on: &str) -> Vec<[u32; 4]> {
    on.split_whitespace()
        .filter_map(parse_a1_range)
        .map(|(r0, c0, r1, c1)| [r0 + 1, c0 + 1, r1 + 1, c1 + 1])
        .collect()
}
