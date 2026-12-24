//! Puts the extras a user changed into an Excel file. What did not change is not touched, so it
//! stays as Excel wrote it.
use std::collections::{BTreeMap, BTreeSet, HashMap};

use ironcalc_base::types::{Link, Worksheet};
use ironcalc_base::Model;
use xlsx_patch::chart_write;
use xlsx_patch::charts::{self, escape, relationships, rels_path, tree};
use xlsx_patch::package::PartStore;
use xlsx_patch::sheet_xml::WORKSHEET_CHILD_ORDER;

use crate::doc::{Doc, Res};
use crate::extras::{attribute, cell, row_tags, spell, Extra, Note, Pivot, LAYERS_NS};

const DECL: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const X14: &str = "http://schemas.microsoft.com/office/spreadsheetml/2009/9/main";
const XM: &str = "http://schemas.microsoft.com/office/excel/2006/main";
const SPARKS: &str = "{05C60535-1F16-4fd2-B633-F4F36F0B64E0}";
const CHECKS: &str = "{CCE6A557-97BC-4b89-ADB6-D9C93CAAB3DF}";

fn fail(e: impl ToString) -> String {
    e.to_string()
}

/// A sheet's own elements, in order: name, start, end.
struct Parts {
    prefix: String,
    list: Vec<(String, usize, usize)>,
    /// Just before the closing tag.
    end: usize,
}

fn parts(xml: &str) -> Res<Parts> {
    use quick_xml::events::Event;
    let mut reader = quick_xml::Reader::from_str(xml);
    let (mut depth, mut prefix, mut list, mut from) = (0, String::new(), Vec::new(), 0);
    loop {
        let at = reader.buffer_position() as usize;
        let event = reader.read_event().map_err(fail)?;
        let local = |name: &[u8]| String::from_utf8_lossy(name).rsplit(':').next().unwrap_or("").to_string();
        match event {
            Event::Start(e) => {
                if depth == 0 {
                    let name = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                    prefix = name.rsplit_once(':').map(|(p, _)| format!("{p}:")).unwrap_or_default();
                } else if depth == 1 {
                    from = at;
                }
                depth += 1;
            }
            Event::Empty(e) if depth == 1 => {
                list.push((local(e.name().as_ref()), at, reader.buffer_position() as usize));
            }
            Event::End(e) => {
                depth -= 1;
                if depth == 1 {
                    list.push((local(e.name().as_ref()), from, reader.buffer_position() as usize));
                } else if depth == 0 {
                    return Ok(Parts { prefix, list, end: at });
                }
            }
            Event::Eof => return Err("the sheet has no end".into()),
            _ => {}
        }
    }
}

/// Swaps whole elements of a sheet for others, each at the place Excel expects it.
fn rebuild(xml: &str, edits: &[(&str, String)]) -> Res<String> {
    let parts = parts(xml)?;
    let order = |name: &str| WORKSHEET_CHILD_ORDER.iter().position(|n| *n == name.as_bytes()).unwrap_or(usize::MAX);
    let mut inserts: Vec<(usize, usize, &String)> = Vec::new();
    for (name, new) in edits {
        let place = order(name);
        let at = parts.list.iter().find(|(n, ..)| order(n) >= place).map_or(parts.end, |p| p.1);
        inserts.push((at, place, new));
    }
    inserts.sort_by_key(|i| (i.0, i.1));
    let mut out = String::with_capacity(xml.len() + edits.iter().map(|e| e.1.len()).sum::<usize>());
    let mut from = 0;
    let mut waiting = inserts.into_iter().peekable();
    let cuts = parts.list.iter().filter(|(n, ..)| edits.iter().any(|(e, _)| e == n));
    for (_, start, end) in cuts {
        while let Some((at, _, new)) = waiting.next_if(|i| i.0 <= *start) {
            out.push_str(&xml[from..at]);
            out.push_str(new);
            from = at;
        }
        out.push_str(&xml[from..*start]);
        from = *end;
    }
    for (at, _, new) in waiting {
        out.push_str(&xml[from..at]);
        out.push_str(new);
        from = at;
    }
    out.push_str(&xml[from..]);
    Ok(out)
}

/// The text of the first own element called `name`.
fn own(xml: &str, name: &str) -> Res<Option<String>> {
    Ok(parts(xml)?.list.iter().find(|p| p.0 == name).map(|p| xml[p.1..p.2].to_string()))
}

/// The extension list with one extension taken out, and another put in its place.
fn extensions(old: Option<&str>, uri: &str, new: Option<String>, prefix: &str) -> String {
    let mut kept = String::new();
    if let Some(old) = old {
        let (open, close) = (format!("<{prefix}ext "), format!("</{prefix}ext>"));
        let mut from = 0;
        while let Some(at) = old[from..].find(&open).map(|k| k + from) {
            let Some(end) = old[at..].find(&close).map(|k| at + k + close.len()) else { break };
            let one = &old[at..end];
            let tag = &one[..one.find('>').unwrap_or(0)];
            if !attribute(tag, "uri").is_some_and(|u| u.eq_ignore_ascii_case(uri)) {
                kept.push_str(one);
            }
            from = end;
        }
    }
    kept.push_str(&new.unwrap_or_default());
    if kept.is_empty() {
        return String::new();
    }
    let open = old.and_then(|o| Some(o[..=o.find('>')?].to_string())).filter(|o| !o.ends_with("/>"));
    format!("{}{kept}</{prefix}extLst>", open.unwrap_or(format!("<{prefix}extLst>")))
}

fn checks_xml(extra: &Extra, p: &str) -> String {
    if extra.checks.is_empty() {
        return String::new();
    }
    let mut out = format!(r#"<{p}dataValidations count="{}">"#, extra.checks.len());
    for check in &extra.checks {
        out.push_str(&format!("<{p}dataValidation"));
        for (name, value) in &check.attrs {
            out.push_str(&format!(r#" {name}="{}""#, escape(value)));
        }
        out.push_str(&format!(r#" sqref="{}">"#, escape(&check.on)));
        for (name, text) in [("formula1", &check.a), ("formula2", &check.b)] {
            if !text.is_empty() {
                out.push_str(&format!("<{p}{name}>{}</{p}{name}>", escape(text)));
            }
        }
        out.push_str(&format!("</{p}dataValidation>"));
    }
    out + &format!("</{p}dataValidations>")
}

fn sparks_xml(extra: &Extra, p: &str) -> Option<String> {
    if extra.sparks.is_empty() {
        return None;
    }
    let mut out = format!(
        r#"<{p}ext xmlns:x14="{X14}" uri="{SPARKS}"><x14:sparklineGroups xmlns:xm="{XM}">"#
    );
    let mut group: Option<&str> = None;
    for spark in &extra.sparks {
        if group != Some(&spark.group) {
            if group.is_some() {
                out.push_str("</x14:sparklines></x14:sparklineGroup>");
            }
            out.push_str(&spark.group);
            out.push_str("<x14:sparklines>");
            group = Some(&spark.group);
        }
        out.push_str(&format!(
            "<x14:sparkline><xm:f>{}</xm:f><xm:sqref>{}</xm:sqref></x14:sparkline>",
            escape(&spark.source),
            escape(&spark.at)
        ));
    }
    Some(out + &format!("</x14:sparklines></x14:sparklineGroup></x14:sparklineGroups></{p}ext>"))
}

/// Sets how deep each row is grouped, adding rows the file leaves out.
fn rows_xml(data: &str, p: &str, levels: &BTreeMap<i32, u8>, folded: &BTreeSet<i32>) -> String {
    let data = if data.ends_with("/>") {
        format!("<{p}sheetData></{p}sheetData>")
    } else {
        data.to_string()
    };
    let mut wanted: BTreeSet<i32> = levels.keys().chain(folded).copied().collect();
    let mark = |r: i32| {
        let level = levels.get(&r).map_or(String::new(), |l| format!(r#" outlineLevel="{l}""#));
        let shut = if folded.contains(&r) { r#" collapsed="1""# } else { "" };
        format!("{level}{shut}")
    };
    let (mut out, mut from, mut last) = (String::with_capacity(data.len() + 1024), 0, 0);
    for (at, tag) in row_tags(&data) {
        let r = attribute(tag, "r").and_then(|v| v.parse().ok()).unwrap_or(last + 1);
        last = r;
        out.push_str(&data[from..at]);
        while let Some(&missing) = wanted.first().filter(|m| **m < r) {
            out.push_str(&format!(r#"<{p}row r="{missing}"{}/>"#, mark(missing)));
            wanted.pop_first();
        }
        wanted.remove(&r);
        let mut plain = tag.to_string();
        for name in ["outlineLevel", "collapsed"] {
            if let Some(value) = attribute(&plain, name) {
                plain = plain.replace(&format!(r#" {name}="{value}""#), "");
            }
        }
        let shut = if plain.ends_with("/>") { "/>" } else { ">" };
        out.push_str(plain[..plain.len() - shut.len()].trim_end());
        out.push_str(&mark(r));
        out.push_str(shut);
        from = at + tag.len();
    }
    let end = data.rfind("</").unwrap_or(data.len());
    out.push_str(&data[from..end]);
    for missing in wanted {
        out.push_str(&format!(r#"<{p}row r="{missing}"{}/>"#, mark(missing)));
    }
    out + &data[end..]
}

fn row_defaults(old: Option<String>, p: &str, deepest: u8) -> String {
    let mut tag = old.unwrap_or_else(|| format!(r#"<{p}sheetFormatPr defaultRowHeight="15"/>"#));
    if let Some(value) = attribute(&tag, "outlineLevelRow") {
        tag = tag.replace(&format!(r#" outlineLevelRow="{value}""#), "");
    }
    if deepest == 0 {
        return tag;
    }
    let at = tag.find("/>").or(tag.find('>')).unwrap_or(tag.len());
    format!(r#"{} outlineLevelRow="{deepest}"{}"#, tag[..at].trim_end(), &tag[at..])
}

/// Where Excel looks for the mark that a group is folded: the row under it.
pub fn folds(ws: &Worksheet, levels: &BTreeMap<i32, u8>) -> BTreeSet<i32> {
    let hidden: BTreeSet<i32> = ws.rows.iter().filter(|r| r.hidden).map(|r| r.r).collect();
    levels
        .iter()
        .filter(|(r, l)| hidden.contains(r) && levels.get(&(*r + 1)).copied().unwrap_or(0) < **l)
        .map(|(r, _)| r + 1)
        .collect()
}

fn read(store: &mut PartStore, path: &str) -> Res<String> {
    let bytes = store.read(path).map_err(fail)?;
    let text = String::from_utf8(bytes).map_err(|_| format!("{path} could not be read"))?;
    Ok(text.trim_start_matches('\u{feff}').to_string())
}

fn default_type(store: &mut PartStore, extension: &str, kind: &str) -> Res<()> {
    let xml = read(store, "[Content_Types].xml")?;
    if xml.to_lowercase().contains(&format!(r#"extension="{extension}""#)) {
        return Ok(());
    }
    let open = xml.find("<Types").and_then(|a| Some(a + xml[a..].find('>')? + 1)).ok_or("the content types could not be read")?;
    let entry = format!(r#"<Default Extension="{extension}" ContentType="{kind}"/>"#);
    store.write("[Content_Types].xml", format!("{}{entry}{}", &xml[..open], &xml[open..]).into_bytes());
    Ok(())
}

/// The sheet's comments: ones that stayed keep their looks, and the others go in or out.
fn write_notes(store: &mut PartStore, path: &str, want: &[Note], have: &[Note]) -> Res<()> {
    let same = |n: &Note| have.iter().any(|h| h == n);
    let links = relationships(store, path).map_err(fail)?;
    let part = links.iter().find(|l| l.1 == "comments").map(|l| l.2.clone());
    let vml = links.iter().find(|l| l.1 == "vmlDrawing").map(|l| l.2.clone());
    let fresh: Vec<&Note> = want.iter().filter(|n| !same(n)).collect();
    let stay = |at: &str| want.iter().any(|n| n.at == at && same(n));

    let mut authors: Vec<String> = Vec::new();
    let mut list = String::new();
    if let Some(part) = &part {
        let xml = read(store, part)?;
        let root = tree(xml.as_bytes()).map_err(fail)?;
        authors = root.all("author").iter().map(|a| a.text.clone()).collect();
        for c in root.all("comment") {
            if c.attrs.get("ref").is_some_and(|at| stay(at)) {
                list.push_str(&xml[c.start..c.end]);
            }
        }
        // A prefix the kept ones use has to stay known.
        if xml.contains("<x:comments") {
            return Err("the comments are written in a way Layers can't add to".into());
        }
    }
    for note in &fresh {
        let author = if note.author.is_empty() { "Layers" } else { &note.author };
        let id = authors.iter().position(|a| a == author).unwrap_or_else(|| {
            authors.push(author.to_string());
            authors.len() - 1
        });
        let text = if note.author.is_empty() { note.text.clone() } else { format!("{}:\n{}", note.author, note.text) };
        list.push_str(&format!(
            r#"<comment ref="{}" authorId="{id}"><text><r><t xml:space="preserve">{}</t></r></text></comment>"#,
            note.at,
            escape(&text)
        ));
    }
    let names: String = authors.iter().map(|a| format!("<author>{}</author>", escape(a))).collect();
    let head = match &part {
        Some(part) => {
            let xml = read(store, part)?;
            let at = xml.find("<comments").ok_or("the comments could not be read")?;
            let end = at + xml[at..].find('>').ok_or("the comments could not be read")? + 1;
            xml[..end].to_string()
        }
        None => format!(r#"{DECL}<comments xmlns="{MAIN}">"#),
    };
    let body = format!("{head}<authors>{names}</authors><commentList>{list}</commentList></comments>");
    let part = match part {
        Some(part) => part,
        None => {
            let part = chart_write::first_free(store, |n| format!("xl/comments{n}.xml"));
            let kind = "application/vnd.openxmlformats-officedocument.spreadsheetml.comments+xml";
            chart_write::content_type(store, &part, kind).map_err(fail)?;
            chart_write::relate(store, path, &format!("{REL}/comments"), &part).map_err(fail)?;
            part
        }
    };
    store.write(&part, body.into_bytes());

    // Excel draws each comment as a small shape.
    let mut shapes = String::new();
    let mut head = concat!(
        r#"<xml xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" xmlns:x="urn:schemas-microsoft-com:office:excel">"#,
        r#"<o:shapelayout v:ext="edit"><o:idmap v:ext="edit" data="1"/></o:shapelayout>"#,
        r#"<v:shapetype id="_x0000_t202" coordsize="21600,21600" o:spt="202" path="m,l,21600r21600,l21600,xe"><v:stroke joinstyle="miter"/><v:path gradientshapeok="t" o:connecttype="rect"/></v:shapetype>"#
    )
    .to_string();
    let mut next = 1025;
    if let Some(vml) = &vml {
        let xml = read(store, vml)?;
        let first = xml.find("<v:shape ").or(xml.rfind("</xml>")).ok_or("the comment boxes could not be read")?;
        head = xml[..first].to_string();
        let mut from = first;
        while let Some(at) = xml[from..].find("<v:shape ").map(|k| k + from) {
            let end = xml[at..].find("</v:shape>").map(|k| at + k + 10).ok_or("the comment boxes could not be read")?;
            let shape = &xml[at..end];
            let number = |name: &str| {
                let open = format!("<x:{name}>");
                let from = shape.find(&open)? + open.len();
                shape[from..].split('<').next()?.trim().parse::<i32>().ok()
            };
            let on = number("Row").zip(number("Column")).map(|(r, c)| spell(r + 1, c + 1, r + 1, c + 1));
            // Anything between the shapes stays, and so do shapes that are not comments.
            shapes.push_str(&xml[from..at]);
            if !shape.contains(r#"ObjectType="Note""#) || on.is_some_and(|at| stay(&at)) {
                shapes.push_str(shape);
            }
            from = end;
        }
        shapes.push_str(&xml[from..xml.rfind("</xml>").unwrap_or(xml.len()).max(from)]);
        for piece in xml.split("_x0000_s").skip(1) {
            let digits: String = piece.chars().take_while(char::is_ascii_digit).collect();
            next = next.max(digits.parse::<u32>().unwrap_or(0) + 1);
        }
    }
    if !head.contains("_x0000_t202") {
        head.push_str(r#"<v:shapetype xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" id="_x0000_t202" coordsize="21600,21600" o:spt="202" path="m,l,21600r21600,l21600,xe"><v:stroke joinstyle="miter"/><v:path gradientshapeok="t" o:connecttype="rect"/></v:shapetype>"#);
    }
    for note in &fresh {
        let Some((r, c)) = cell(&note.at) else { continue };
        let high = (note.text.lines().map(|l| 1 + l.chars().count() as i32 / 24).sum::<i32>() + 2).clamp(4, 20);
        shapes.push_str(&format!(
            concat!(
                r##"<v:shape xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" xmlns:x="urn:schemas-microsoft-com:office:excel" id="_x0000_s{id}" type="#_x0000_t202" style="position:absolute;margin-left:60pt;margin-top:2pt;width:140pt;height:{height}pt;z-index:1;visibility:hidden" fillcolor="#ffffe1" o:insetmode="auto">"##,
                r##"<v:fill color2="#ffffe1"/><v:shadow on="t" color="black" obscured="t"/><v:path o:connecttype="none"/><v:textbox style="mso-direction-alt:auto"><div style="text-align:left"></div></v:textbox>"##,
                r#"<x:ClientData ObjectType="Note"><x:MoveWithCells/><x:SizeWithCells/><x:Anchor>{l}, 15, {t}, 2, {rr}, 15, {b}, 4</x:Anchor><x:AutoFill>False</x:AutoFill><x:Row>{row}</x:Row><x:Column>{col}</x:Column></x:ClientData></v:shape>"#
            ),
            id = next,
            height = high * 14,
            l = c,
            t = (r - 2).max(0),
            rr = c + 2,
            b = (r - 2).max(0) + high,
            row = r - 1,
            col = c - 1,
        ));
        next += 1;
    }
    let body = format!("{head}{shapes}</xml>");
    match vml {
        Some(vml) => store.write(&vml, body.into_bytes()),
        None => {
            let vml = chart_write::first_free(store, |n| format!("xl/drawings/vmlDrawing{n}.vml"));
            store.write(&vml, body.into_bytes());
            default_type(store, "vml", "application/vnd.openxmlformats-officedocument.vmlDrawing")?;
            let id = chart_write::relate(store, path, &format!("{REL}/vmlDrawing"), &vml).map_err(fail)?;
            let xml = read(store, path)?;
            let p = parts(&xml)?.prefix;
            let tag = format!(r#"<{p}legacyDrawing xmlns:r="{REL}" r:id="{id}"/>"#);
            store.write(path, rebuild(&xml, &[("legacyDrawing", tag)])?.into_bytes());
        }
    }
    Ok(())
}

fn write_links(store: &mut PartStore, path: &str, ws: &Worksheet) -> Res<()> {
    let rels = rels_path(path);
    let xml = if store.exists(&rels) { read(store, &rels)? } else { String::new() };
    // Take the old ones out, then number on from what is left.
    let mut kept = String::new();
    for piece in xml.split("<Relationship ").skip(1) {
        let one = &piece[..piece.find("/>").unwrap_or(piece.len())];
        if !attribute(&format!(" {one}"), "Type").is_some_and(|t| t.ends_with("/hyperlink")) {
            kept.push_str(&format!("<Relationship {}/>", one.trim_end()));
        }
    }
    let mut next = 1 + xml
        .split("Id=\"rId")
        .skip(1)
        .filter_map(|k| k.split('"').next()?.parse::<u32>().ok())
        .max()
        .unwrap_or(0);
    let mut links: Vec<_> = ws.links.iter().collect();
    links.sort_by_key(|l| *l.0);
    let xml = read(store, path)?;
    let p = parts(&xml)?.prefix;
    let mut out = String::new();
    for ((r, c), link) in links {
        let at = spell(*r, *c, *r, *c);
        let tip = |t: &Option<String>| t.as_ref().map_or(String::new(), |t| format!(r#" tooltip="{}""#, escape(t)));
        match link {
            Link::External { target, tooltip } => {
                let (to, place) = target.split_once('#').map_or((target.as_str(), None), |(a, b)| (a, Some(b)));
                kept.push_str(&format!(
                    r#"<Relationship Id="rId{next}" Type="{REL}/hyperlink" Target="{}" TargetMode="External"/>"#,
                    escape(to)
                ));
                let place = place.map_or(String::new(), |b| format!(r#" location="{}""#, escape(b)));
                out.push_str(&format!(r#"<{p}hyperlink ref="{at}" r:id="rId{next}"{place}{}/>"#, tip(tooltip)));
                next += 1;
            }
            Link::Internal { location, tooltip } => {
                out.push_str(&format!(r#"<{p}hyperlink ref="{at}" location="{}"{}/>"#, escape(location), tip(tooltip)));
            }
        }
    }
    let block = if out.is_empty() { out } else { format!(r#"<{p}hyperlinks xmlns:r="{REL}">{out}</{p}hyperlinks>"#) };
    store.write(path, rebuild(&xml, &[("hyperlinks", block)])?.into_bytes());
    if !kept.is_empty() || store.exists(&rels) {
        let space = "http://schemas.openxmlformats.org/package/2006/relationships";
        store.write(&rels, format!(r#"{DECL}<Relationships xmlns="{space}">{kept}</Relationships>"#).into_bytes());
    }
    Ok(())
}

/// Takes a chart's frame out of the sheet's drawing.
fn remove_chart(store: &mut PartStore, path: &str, part: &str) -> Res<()> {
    for (_, kind, drawing) in relationships(store, path).map_err(fail)? {
        if kind != "drawing" {
            continue;
        }
        let ids: Vec<String> = relationships(store, &drawing)
            .map_err(fail)?
            .into_iter()
            .filter(|l| l.2 == part)
            .map(|l| l.0)
            .collect();
        let xml = read(store, &drawing)?;
        let root = tree(xml.as_bytes()).map_err(fail)?;
        let frames = root.children.iter().flat_map(|n| &n.children).filter(|n| n.name.ends_with("Anchor"));
        for frame in frames {
            if frame.first("chart").and_then(|c| c.attrs.get("id")).is_some_and(|id| ids.contains(id)) {
                store.write(&drawing, format!("{}{}", &xml[..frame.start], &xml[frame.end..]).into_bytes());
                return Ok(());
            }
        }
    }
    Err("a chart that was removed could not be found".into())
}

fn write_pivots(store: &mut PartStore, main: &str, pivots: &HashMap<&str, &Pivot>) -> Res<()> {
    let body = serde_json::to_string(pivots).map_err(fail)?;
    let body = format!(r#"{DECL}<layers xmlns="{LAYERS_NS}">{}</layers>"#, escape(&body));
    for (_, kind, part) in relationships(store, main).map_err(fail)? {
        if kind == "customXml" && read(store, &part)?.contains(LAYERS_NS) {
            store.write(&part, body.into_bytes());
            return Ok(());
        }
    }
    let part = chart_write::first_free(store, |n| format!("customXml/item{n}.xml"));
    store.write(&part, body.into_bytes());
    default_type(store, "xml", "application/xml")?;
    chart_write::relate(store, main, &format!("{REL}/customXml"), &part).map_err(fail)?;
    Ok(())
}

/// Sets the workbook's names to the ones the engine holds.
fn write_names(store: &mut PartStore, main: &str, now: &Model) -> Res<()> {
    let xml = read(store, main)?;
    let root = tree(xml.as_bytes()).map_err(fail)?;
    let mut known: BTreeMap<(String, Option<u32>), String> = now
        .get_defined_name_list()
        .into_iter()
        .map(|(name, scope, formula)| ((name, scope), formula.trim_start_matches('=').to_string()))
        .collect();
    let block = root.first("definedNames");
    let p = root.children.first().map_or(String::new(), |r| {
        r.qualified.rsplit_once(':').map(|(p, _)| format!("{p}:")).unwrap_or_default()
    });
    let mut list = String::new();
    for node in block.map(|b| &b.children).into_iter().flatten() {
        let name = node.attrs.get("name").cloned().unwrap_or_default();
        let scope = node.attrs.get("localSheetId").and_then(|s| s.parse().ok());
        // Names the engine keeps to itself, such as print areas, are not in its list.
        match known.remove(&(name.clone(), scope)) {
            Some(formula) if formula == node.text => list.push_str(&xml[node.start..node.end]),
            Some(formula) => {
                list.push_str(&xml[node.start..node.open_end]);
                list.push_str(&format!("{}</{p}definedName>", escape(&formula)));
            }
            None if name.starts_with("_xlnm.") => list.push_str(&xml[node.start..node.end]),
            None => {}
        }
    }
    for ((name, scope), formula) in known {
        let scope = scope.map_or(String::new(), |s| format!(r#" localSheetId="{s}""#));
        list.push_str(&format!(r#"<{p}definedName name="{}"{scope}>{}</{p}definedName>"#, escape(&name), escape(&formula)));
    }
    let new = if list.is_empty() { String::new() } else { format!("<{p}definedNames>{list}</{p}definedNames>") };
    let (start, end) = match block {
        Some(b) => (b.start, b.end),
        None => {
            // After the sheets and what may follow them, before the calculation settings.
            let after = ["externalReferences", "functionGroups", "sheets"]
                .iter()
                .find_map(|n| root.first(n))
                .ok_or("the workbook has no sheets")?;
            (after.end, after.end)
        }
    };
    store.write(main, format!("{}{new}{}", &xml[..start], &xml[end..]).into_bytes());
    Ok(())
}

/// What changed on each sheet, and which of the workbook's names and links did.
pub struct Changes<'a> {
    /// The extras as the file has them now, by sheet.
    pub have: Vec<Extra>,
    pub links: Vec<bool>,
    pub folds: Vec<bool>,
    pub names: bool,
    pub doc: &'a Doc,
}

impl Changes<'_> {
    fn any(&self) -> bool {
        let same = |(a, b): (&Extra, &Extra)| Extra { name: String::new(), ..a.clone() } == Extra { name: String::new(), ..b.clone() };
        self.names
            || self.links.contains(&true)
            || self.folds.contains(&true)
            || !self.have.iter().zip(self.doc.extra()).all(same)
    }

    /// The file with the changes in it, checked by reading it again.
    pub fn write(&self, bytes: Vec<u8>) -> Res<Vec<u8>> {
        if !self.any() {
            return Ok(bytes);
        }
        let mut store = PartStore::open(&bytes).map_err(fail)?;
        let store = &mut store;
        let now = self.doc.model.get_model();
        let paths = charts::sheets(store).map_err(fail)?;
        let main = relationships(store, "")
            .map_err(fail)?
            .into_iter()
            .find(|l| l.1 == "officeDocument")
            .map(|l| l.2)
            .ok_or("no workbook")?;
        if self.names {
            write_names(store, &main, now)?;
        }
        for (i, (want, have)) in self.doc.extra().iter().zip(&self.have).enumerate() {
            let ws = &now.workbook.worksheets[i];
            let path = paths.iter().find(|p| p.0 == ws.name).map(|p| p.1.clone());
            let Some(path) = path else { continue };
            if self.links[i] {
                write_links(store, &path, ws)?;
            }
            let mut edits: Vec<(&str, String)> = Vec::new();
            let xml = read(store, &path)?;
            let p = parts(&xml)?.prefix;
            let mut ext = own(&xml, "extLst")?;
            let was = ext.clone();
            if want.checks != have.checks {
                edits.push(("dataValidations", checks_xml(want, &p)));
                ext = Some(extensions(ext.as_deref(), CHECKS, None, &p));
            }
            if want.sparks != have.sparks {
                ext = Some(extensions(ext.as_deref(), SPARKS, sparks_xml(want, &p), &p));
            }
            if ext != was {
                edits.push(("extLst", ext.unwrap_or_default()));
            }
            if want.levels != have.levels || self.folds[i] {
                let data = own(&xml, "sheetData")?.unwrap_or(format!("<{p}sheetData/>"));
                edits.push(("sheetData", rows_xml(&data, &p, &want.levels, &folds(ws, &want.levels))));
                let deepest = want.levels.values().max().copied().unwrap_or(0);
                edits.push(("sheetFormatPr", row_defaults(own(&xml, "sheetFormatPr")?, &p, deepest)));
            }
            if !edits.is_empty() {
                store.write(&path, rebuild(&xml, &edits)?.into_bytes());
            }
            if want.notes != have.notes {
                write_notes(store, &path, &want.notes, &have.notes)?;
            }
            for gone in have.figures.iter().filter(|h| !want.figures.iter().any(|w| w.chart["id"] == h.chart["id"])) {
                remove_chart(store, &path, gone.chart["part"].as_str().unwrap_or_default())?;
            }
            for new in want.figures.iter().filter(|w| !have.figures.iter().any(|h| h.chart["id"] == w.chart["id"])) {
                let Some(chart) = self.doc.live_chart(new) else { continue };
                chart_write::add(store, &chart).map_err(fail)?;
            }
        }
        let pivots = |list: &[Extra]| list.iter().map(|e| e.pivot.clone()).collect::<Vec<_>>();
        if pivots(self.doc.extra()) != pivots(&self.have) {
            let sheets = &now.workbook.worksheets;
            let all = self.doc.extra().iter().zip(sheets).filter_map(|(e, ws)| Some((ws.name.as_str(), e.pivot.as_ref()?)));
            write_pivots(store, &main, &all.collect())?;
        }
        let out = std::mem::replace(store, PartStore::open(&bytes).map_err(fail)?).finish().map_err(fail)?;
        self.verify(&out)?;
        Ok(out)
    }

    fn verify(&self, bytes: &[u8]) -> Res<()> {
        let got = crate::extras::read(bytes)?;
        let sorted = |notes: &[Note]| {
            let mut all: Vec<_> = notes.iter().map(|n| (n.at.clone(), n.text.trim().to_string())).collect();
            all.sort();
            all
        };
        for ((want, have), got) in self.doc.extra().iter().zip(&self.have).zip(&got) {
            let wrong = |what: &str| Err(format!("the {what} on {} would not be saved correctly", want.name));
            if want.checks != have.checks && want.checks != got.checks {
                return wrong("rules for typing");
            }
            if want.sparks != have.sparks && want.sparks != got.sparks {
                return wrong("trend lines");
            }
            if want.levels != have.levels && want.levels != got.levels {
                return wrong("row groups");
            }
            if want.notes != have.notes && sorted(&want.notes) != sorted(&got.notes) {
                return wrong("comments");
            }
            if want.pivot != got.pivot {
                return wrong("summary table");
            }
            let known = |f: &&crate::extras::Figure| have.figures.iter().any(|h| h.chart["id"] == f.chart["id"]);
            let written = want.figures.iter().filter(|f| known(f) || self.doc.live_chart(f).is_some()).count();
            if want.figures != have.figures && written != got.figures.len() {
                return wrong("charts");
            }
        }
        Ok(())
    }
}
