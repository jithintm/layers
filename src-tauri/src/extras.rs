//! Comments and dropdown lists made in Excel. The engine does not hold them, so they are read from
//! the original file and moved by the same changes, with the same rules, that saving applies to it.
use std::collections::HashMap;
use std::io::{Cursor, Read};

use quick_xml::events::Event;
use serde_json::{json, Value};
use xlsx_patch::refs::{adjust_formula, adjust_sqref_list, parse_a1_range, shift_formula, RowColShift};

use crate::doc::{Doc, Range, Res};
use crate::preserve::trace;
use crate::tools::parse_range;

const MAX_CHOICES: usize = 2_000;

#[derive(Clone, Debug)]
struct Comment {
    at: String,
    text: String,
}

#[derive(Clone, Debug)]
struct List {
    /// The cells it is on, as the file writes them.
    on: String,
    formula: String,
}

#[derive(Clone, Debug, Default)]
struct Sheet {
    name: String,
    comments: Vec<Comment>,
    lists: Vec<List>,
}

/// What was in the file as it was opened.
#[derive(Debug, Default)]
pub struct Extras {
    sheets: Vec<Sheet>,
}

/// One entry of a list: what it shows, and what to type to get it.
pub type Choice = (String, String);

#[derive(Default)]
struct Node {
    name: String,
    attrs: HashMap<String, String>,
    text: String,
    children: Vec<Node>,
}

impl Node {
    fn parse(xml: &str) -> Res<Node> {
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

    fn attr(&self, name: &str) -> &str {
        self.attrs.get(name).map_or("", String::as_str)
    }

    /// Every element called `name`, at any depth.
    fn all<'a>(&'a self, name: &str) -> Vec<&'a Node> {
        let mut out = Vec::new();
        for child in &self.children {
            if child.name == name {
                out.push(child);
            }
            out.extend(child.all(name));
        }
        out
    }

    fn first(&self, name: &str) -> Option<&Node> {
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

struct Package<'a>(zip::ZipArchive<Cursor<&'a [u8]>>);

impl Package<'_> {
    fn text(&mut self, path: &str) -> Option<String> {
        let mut out = String::new();
        self.0.by_name(path).ok()?.read_to_string(&mut out).ok()?;
        Some(out)
    }

    /// The parts `path` points to: id, kind and place.
    fn links(&mut self, path: &str) -> Vec<(String, String, String)> {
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

fn lists(xml: &str) -> Vec<List> {
    let mut out = Vec::new();
    for block in validation_blocks(xml) {
        let Ok(node) = Node::parse(block) else { continue };
        for v in node.all("dataValidation") {
            // Despite its name, `showDropDown` hides the arrow.
            if v.attr("type") != "list" || matches!(v.attr("showDropDown"), "1" | "true") {
                continue;
            }
            let Some(formula) = v.first("formula1") else { continue };
            // Newer files put the formula and the cells in elements of their own.
            let inner = formula.first("f").map_or(formula.text.as_str(), |f| f.text.as_str());
            let on = match v.first("sqref") {
                Some(s) => s.text.trim(),
                None => v.attr("sqref"),
            };
            out.push(List {
                on: on.to_string(),
                formula: inner.trim().to_string(),
            });
        }
    }
    out
}

fn plain_comments(xml: &str) -> Vec<Comment> {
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
                .unwrap_or("");
            let text = c.string();
            // Excel starts a note with its author's name; other apps leave it out.
            let body = text
                .strip_prefix(author)
                .and_then(|t| t.strip_prefix(':'))
                .unwrap_or(&text);
            Comment {
                at: c.attr("ref").to_string(),
                text: line(author, body),
            }
        })
        .collect()
}

fn line(author: &str, text: &str) -> String {
    let text = text.trim().replace("\r\n", "\n");
    // Threads name their author by an id in the plain copy.
    if author.is_empty() || author.starts_with("tc={") {
        text
    } else {
        format!("{author}: {text}")
    }
}

/// Conversations, one text per cell, replies on lines of their own.
fn threads(xml: &str, people: &HashMap<String, String>) -> Vec<Comment> {
    let Ok(node) = Node::parse(xml) else {
        return Vec::new();
    };
    let mut out: Vec<Comment> = Vec::new();
    for c in node.all("threadedComment") {
        let who = people.get(c.attr("personId")).map_or("", String::as_str);
        let said = line(who, c.first("text").map_or("", |t| t.text.as_str()));
        match out.iter_mut().find(|k| k.at == c.attr("ref")) {
            Some(k) => k.text = format!("{}\n{said}", k.text),
            None => out.push(Comment {
                at: c.attr("ref").to_string(),
                text: said,
            }),
        }
    }
    out
}

impl Extras {
    pub fn read(bytes: &[u8]) -> Res<Extras> {
        let mut zip = Package(zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| e.to_string())?);
        let main = zip
            .links("")
            .into_iter()
            .find(|l| l.1 == "officeDocument")
            .map_or("xl/workbook.xml".to_string(), |l| l.2);
        let book = Node::parse(&zip.text(&main).ok_or("no workbook")?)?;
        let links = zip.links(&main);
        let mut people = HashMap::new();
        for (_, _, path) in links.iter().filter(|l| l.1 == "person") {
            if let Some(Ok(node)) = zip.text(path).map(|x| Node::parse(&x)) {
                for p in node.all("person") {
                    people.insert(p.attr("id").to_string(), p.attr("displayName").to_string());
                }
            }
        }
        let mut sheets = Vec::new();
        for s in book.all("sheet") {
            let Some((_, kind, path)) = links.iter().find(|l| l.0 == s.attr("id")) else {
                continue;
            };
            if kind != "worksheet" {
                continue;
            }
            let mut comments = Vec::new();
            let mut talks = Vec::new();
            for (_, kind, part) in zip.links(path) {
                let Some(xml) = (match kind.as_str() {
                    "comments" | "threadedComment" => zip.text(&part),
                    _ => None,
                }) else {
                    continue;
                };
                if kind == "comments" {
                    comments.extend(plain_comments(&xml));
                } else {
                    talks.extend(threads(&xml, &people));
                }
            }
            comments.retain(|c| !talks.iter().any(|t| t.at == c.at));
            comments.extend(talks);
            sheets.push(Sheet {
                name: s.attr("name").to_string(),
                comments,
                lists: lists(&zip.text(path).unwrap_or_default()),
            });
        }
        Ok(Extras { sheets })
    }

    #[cfg(test)]
    pub fn break_first_list(&mut self) {
        self.sheets[0].lists[0].formula = "\"open 'x!A1".into();
    }

    pub fn is_empty(&self) -> bool {
        self.sheets.iter().all(|s| s.comments.is_empty() && s.lists.is_empty())
    }

    /// Where everything is now, and for each sheet of the workbook which one it was in the file.
    fn now(&self, doc: &Doc) -> Res<(Vec<Sheet>, Vec<Option<usize>>)> {
        let (origin, moves) = trace(self.sheets.len(), &doc.log())?;
        let mut sheets = self.sheets.clone();
        for (moved, op, at, count) in moves {
            let shift = RowColShift {
                rows: op.ends_with("Rows"),
                start: (at - 1).max(0) as u32,
                count: count.max(0) as u32,
                insert: op.starts_with("insert"),
            };
            let name = self.sheets[moved].name.clone();
            for (i, sheet) in sheets.iter_mut().enumerate() {
                let here = i == moved;
                sheet.lists.retain_mut(|list| {
                    adjust_formula(&list.formula, &shift, &name, here)
                        .map(|next| list.formula = next)
                        .is_ok()
                });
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
                sheet.lists.retain_mut(|l| place(&mut l.on));
                sheet.comments.retain_mut(|c| place(&mut c.at));
            }
        }
        Ok((sheets, origin))
    }

    /// The comments and the cells with a list on one sheet, for the grid.
    pub fn view(&self, doc: &Doc, sheet: u32) -> Res<(Value, Value)> {
        let (sheets, origin) = self.now(doc)?;
        let Some(Some(first)) = origin.get(sheet as usize) else {
            return Ok((json!([]), json!([])));
        };
        let here = &sheets[*first];
        let comments: Vec<Value> = here
            .comments
            .iter()
            .filter_map(|c| {
                let (r, col, ..) = parse_a1_range(&c.at)?;
                Some(json!({ "r": r + 1, "c": col + 1, "text": c.text }))
            })
            .collect();
        let mut on: Vec<[u32; 4]> = Vec::new();
        for list in &here.lists {
            let boxes = boxes(&list.on);
            // A list Trellis can't work out gets no arrow.
            let Some(b) = boxes.first() else { continue };
            if self.source(doc, &origin, *first, list, b[0], b[1]).is_some() {
                on.extend(boxes);
            }
        }
        Ok((json!(comments), json!(on)))
    }

    /// The entries of the list on one cell.
    pub fn choices(&self, doc: &Doc, sheet: u32, r: i32, c: i32) -> Res<Vec<Choice>> {
        let (sheets, origin) = self.now(doc)?;
        let none = "This cell has no list.";
        let first = origin.get(sheet as usize).copied().flatten().ok_or(none)?;
        let (row, col) = (r.max(1) as u32, c.max(1) as u32);
        let list = sheets[first]
            .lists
            .iter()
            .find(|l| {
                boxes(&l.on)
                    .iter()
                    .any(|b| (b[0]..=b[2]).contains(&row) && (b[1]..=b[3]).contains(&col))
            })
            .ok_or(none)?;
        match self.source(doc, &origin, first, list, row, col).ok_or(none)? {
            Source::Items(items) => Ok(items.into_iter().map(|t| (t.clone(), t)).collect()),
            Source::Cells(range) => {
                let range = doc.clamp_to_used(range)?;
                let mut out: Vec<Choice> = Vec::new();
                for r in range.r0..=range.r1 {
                    for c in range.c0..=range.c1 {
                        let text = doc.model.get_formatted_cell_value(range.sheet, r, c)?;
                        if text.is_empty() || out.len() >= MAX_CHOICES {
                            continue;
                        }
                        let input = match doc.kind(range.sheet, r, c)? {
                            "text" => doc.as_text(&text),
                            _ => Some(doc.content(range.sheet, r, c)?)
                                .filter(|t| !t.starts_with('='))
                                .unwrap_or(text.clone()),
                        };
                        out.push((text, input));
                    }
                }
                Ok(out)
            }
        }
    }

    fn source(&self, doc: &Doc, origin: &[Option<usize>], own: usize, list: &List, r: u32, c: u32) -> Option<Source> {
        let formula = list.formula.trim_start_matches('=').trim();
        if let Some(text) = formula.strip_prefix('"').and_then(|t| t.strip_suffix('"')) {
            let items = text.replace("\"\"", "\"");
            let items: Vec<String> = items
                .split(',')
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty())
                .collect();
            return Some(Source::Items(items));
        }
        // A name wins over a cell, as in Excel. Names are kept up to date by the engine.
        for (name, _, target) in doc.model.get_model().get_defined_name_list() {
            if name.eq_ignore_ascii_case(formula) {
                let (sheet, cells) = target.trim_start_matches('=').rsplit_once('!')?;
                let sheet = bare(sheet);
                let index = doc.sheets().iter().find(|s| s.name.eq_ignore_ascii_case(&sheet))?.index;
                return Some(Source::Cells(parse_range(index, &cells.replace('$', "")).ok()?));
            }
        }
        // Plain references move along with the cell, counted from the list's first cell.
        let top = boxes(&list.on);
        let (r0, c0) = (top.iter().map(|b| b[0]).min()?, top.iter().map(|b| b[1]).min()?);
        let moved = shift_formula(formula, r as i64 - r0 as i64, c as i64 - c0 as i64).ok()?;
        let (from, cells) = match moved.rsplit_once('!') {
            // The file's own names, which a later rename does not touch.
            Some((name, cells)) => {
                let name = bare(name);
                (self.sheets.iter().position(|s| s.name.eq_ignore_ascii_case(&name))?, cells)
            }
            None => (own, moved.as_str()),
        };
        let sheet = origin.iter().position(|o| *o == Some(from))? as u32;
        Some(Source::Cells(parse_range(sheet, &cells.replace('$', "")).ok()?))
    }
}

enum Source {
    Items(Vec<String>),
    Cells(Range),
}

fn bare(sheet: &str) -> String {
    sheet.trim().trim_matches('\'').replace("''", "'")
}

/// Top, left, bottom, right of each part, counted from 1.
fn boxes(on: &str) -> Vec<[u32; 4]> {
    on.split_whitespace()
        .filter_map(parse_a1_range)
        .map(|(r0, c0, r1, c1)| [r0 + 1, c0 + 1, r1 + 1, c1 + 1])
        .collect()
}
