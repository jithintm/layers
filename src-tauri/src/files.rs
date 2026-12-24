use std::fs;
use std::io::{Cursor, Read};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;

use calamine::{Data, Reader};
use ironcalc_base::Model;

use crate::doc::{Doc, Res, MAX_COL, MAX_ROW};

pub const OPEN_EXTENSIONS: &[&str] = &[
    "xlsx", "xlsm", "xltx", "xls", "xlsb", "ods", "csv", "tsv", "txt",
];

pub struct Loaded {
    pub doc: Doc,
    pub warnings: Vec<String>,
    pub save_in_place: bool,
    /// The bytes themselves, for formats whose unknown parts can be carried along.
    pub original: Option<Vec<u8>>,
}

pub fn extension(name: &str) -> String {
    Path::new(name)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

fn stem(name: &str) -> String {
    Path::new(name)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Untitled".into())
}

pub fn open_bytes(name: &str, bytes: &[u8]) -> Res<Loaded> {
    catch_unwind(AssertUnwindSafe(|| open_inner(name, bytes)))
        .unwrap_or_else(|_| Err(format!("{name} could not be read. It may be damaged.")))
}

fn open_inner(name: &str, bytes: &[u8]) -> Res<Loaded> {
    let ext = extension(name);
    match ext.as_str() {
        "csv" | "tsv" | "txt" => open_delimited(name, bytes, &ext),
        "xlsx" | "xlsm" | "xltx" => {
            let mut warnings = scan_xlsx(bytes)?;
            let doc = import_scanned(name, bytes, &warnings)?;
            match uncalculated(bytes, &doc) {
                Ok(0) => {}
                Ok(n) => warnings.push(format!("{n} formulas Layers can't calculate")),
                Err(_) => warnings.push("formulas that couldn't be checked".into()),
            }
            let save_in_place = ext == "xlsx" && warnings.is_empty();
            Ok(Loaded {
                doc,
                warnings,
                save_in_place,
                original: Some(bytes.to_vec()),
            })
        }
        "xls" | "xlsb" | "ods" => open_legacy(name, bytes),
        _ => Err(format!("Layers can't open .{ext} files.")),
    }
}

/// Reads a workbook the way opening it does, without the checks for what is lost.
pub fn import(name: &str, bytes: &[u8]) -> Res<Doc> {
    import_scanned(name, bytes, &scan_xlsx(bytes)?)
}

fn import_scanned(name: &str, bytes: &[u8], warnings: &[String]) -> Res<Doc> {
    let workbook = ironcalc::import::load_from_xlsx_bytes(bytes, &stem(name), "en", "UTC")
        .map_err(|e| format!("Could not read {name}: {e}"))?;
    let mut model = Model::from_workbook(workbook, "en")?;
    // Filters are not shown, so rows one had hidden must not stay hidden.
    if warnings.iter().any(|w| w == "filters") {
        for sheet in &mut model.workbook.worksheets {
            for row in &mut sheet.rows {
                row.hidden = false;
            }
        }
    }
    let mut doc = Doc::new(model);
    // The sheet matters more: it opens even if these can't be read. They still stay in the file.
    doc.set_extra(crate::extras::read(bytes).unwrap_or_default());
    Ok(doc)
}

fn uncalculated(bytes: &[u8], doc: &Doc) -> Res<usize> {
    let mut book = calamine::open_workbook_auto_from_rs(Cursor::new(bytes.to_vec()))
        .map_err(|e| e.to_string())?;
    let mut broken = 0;
    for sheet in doc.sheets() {
        let Ok(formulas) = book.worksheet_formula(&sheet.name) else {
            continue;
        };
        let cached = book
            .worksheet_range(&sheet.name)
            .map_err(|e| e.to_string())?;
        let (r0, c0) = formulas.start().unwrap_or((0, 0));
        for (r, c, formula) in formulas.cells() {
            if formula.is_empty() {
                continue;
            }
            let (row, col) = (r0 + r as u32, c0 + c as u32);
            let now =
                doc.model
                    .get_formatted_cell_value(sheet.index, row as i32 + 1, col as i32 + 1)?;
            let failed = match cached.get_value((row, col)) {
                Some(Data::Error(_)) => false,
                None | Some(Data::Empty) => {
                    ["#NAME?", "#N/IMPL!", "#ERROR!"].contains(&now.as_str())
                }
                Some(Data::String(s)) if s.starts_with('#') => false,
                Some(_) => now.starts_with('#'),
            };
            broken += usize::from(failed);
        }
    }
    Ok(broken)
}

pub fn scan_xlsx(bytes: &[u8]) -> Res<Vec<String>> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let mut found: Vec<&str> = Vec::new();
    let mut add = |what: &'static str| {
        if !found.contains(&what) {
            found.push(what);
        }
    };
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let path = entry.name().trim_start_matches('/').to_string();
        if path.starts_with("xl/charts/") || path.starts_with("xl/chartsheets/") {
            add("charts");
        } else if path.starts_with("xl/media/") {
            add("images");
        } else if path.starts_with("xl/pivotTables/") {
            add("pivot tables");
        } else if path.ends_with("vbaProject.bin") {
            add("macros");
        } else if path.starts_with("xl/comments") || path.starts_with("xl/threadedComments/") {
            add("comments");
        } else if path.starts_with("xl/tables/") {
            add("table definitions");
        } else if path.starts_with("xl/externalLinks/") {
            add("links to other workbooks");
        } else if path.starts_with("xl/slicers/") {
            add("slicers");
        } else if path.starts_with("xl/drawings/drawing") && path.ends_with(".xml") {
            add("drawings or shapes");
        }
        let sheet = path.starts_with("xl/worksheets/") && path.ends_with(".xml");
        if sheet || path == "xl/sharedStrings.xml" {
            let mut xml = String::new();
            entry.read_to_string(&mut xml).map_err(|e| e.to_string())?;
            if sheet {
                for (tag, what) in [
                    ("dataValidation ", "data validation"),
                    ("autoFilter", "filters"),
                    ("sheetProtection", "sheet protection"),
                    ("sparklineGroup", "sparklines"),
                    ("rowBreaks", "page breaks"),
                    ("headerFooter", "headers and footers"),
                    ("outlineLevel=", "row or column grouping"),
                ] {
                    if xml.contains(&format!("<{tag}"))
                        || xml.contains(&format!(":{tag}"))
                        || (tag.ends_with('=') && xml.contains(tag))
                    {
                        add(what);
                    }
                }
            } else if xml.contains("<r>") || xml.contains("<x:r>") {
                add("mixed formatting within a cell");
            }
        }
    }
    Ok(found.into_iter().map(String::from).collect())
}

fn keeps_as_text(field: &str) -> bool {
    let digits = field.trim_start_matches(['+', '-']);
    let leading_zero =
        digits.len() > 1 && digits.starts_with('0') && digits.as_bytes()[1].is_ascii_digit();
    let long = digits.len() > 15 && digits.bytes().all(|b| b.is_ascii_digit());
    (leading_zero && digits.bytes().all(|b| b.is_ascii_digit())) || long
}

fn decode_text(bytes: &[u8]) -> String {
    let utf16 = |little: bool| {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|p| {
                if little {
                    u16::from_le_bytes([p[0], p[1]])
                } else {
                    u16::from_be_bytes([p[0], p[1]])
                }
            })
            .collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xFF, 0xFE, ..] => utf16(true),
        [0xFE, 0xFF, ..] => utf16(false),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => match std::str::from_utf8(bytes) {
            Ok(s) => s.to_string(),
            Err(_) => bytes.iter().map(|&b| b as char).collect(),
        },
    }
}

fn delimiter(text: &str, ext: &str) -> u8 {
    if ext == "tsv" {
        return b'\t';
    }
    let first = text.lines().next().unwrap_or("");
    [b',', b';', b'\t', b'|']
        .into_iter()
        .rev()
        .max_by_key(|&d| first.bytes().filter(|&b| b == d).count())
        .filter(|&d| first.bytes().any(|b| b == d))
        .unwrap_or(b',')
}

fn open_delimited(name: &str, bytes: &[u8], ext: &str) -> Res<Loaded> {
    let text = decode_text(bytes);
    let mut model = Model::new_empty("Untitled", "en", "UTC", "en")?;
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter(&text, ext))
        .has_headers(false)
        .flexible(true)
        .from_reader(text.as_bytes());
    for (r, record) in reader.records().enumerate() {
        let record = record.map_err(|e| format!("Could not read {name}: {e}"))?;
        let r = r as i32 + 1;
        if r > MAX_ROW || record.len() > MAX_COL as usize {
            return Err(format!("{name} is larger than a sheet can hold."));
        }
        for (c, field) in record.iter().enumerate() {
            if field.is_empty() {
                continue;
            }
            let value = if keeps_as_text(field) {
                format!("'{field}")
            } else {
                field.to_string()
            };
            model.set_user_input(0, r, c as i32 + 1, value)?;
        }
    }
    let save_in_place = ext != "txt";
    Ok(Loaded {
        doc: Doc::new(model),
        warnings: Vec::new(),
        save_in_place,
        original: None,
    })
}

fn open_legacy(name: &str, bytes: &[u8]) -> Res<Loaded> {
    let fail = |e: calamine::Error| format!("Could not read {name}: {e}");
    let mut book =
        calamine::open_workbook_auto_from_rs(Cursor::new(bytes.to_vec())).map_err(fail)?;
    let names = book.sheet_names();
    let mut model = Model::new_empty("Untitled", "en", "UTC", "en")?;
    for (i, sheet_name) in names.iter().enumerate() {
        if i == 0 {
            model.rename_sheet_by_index(0, sheet_name)?;
        } else {
            model.add_sheet(sheet_name)?;
        }
    }
    let use_formulas = extension(name) != "ods";
    let mut formulas = Vec::new();
    for (i, sheet_name) in names.iter().enumerate() {
        let sheet = i as u32;
        let values = book.worksheet_range(sheet_name).map_err(fail)?;
        let (r0, c0) = values.start().unwrap_or((0, 0));
        for (r, c, value) in values.cells() {
            let (row, col) = (r0 as i32 + r as i32 + 1, c0 as i32 + c as i32 + 1);
            match value {
                Data::Empty => {}
                Data::String(s) => model.set_user_input(sheet, row, col, format!("'{s}"))?,
                Data::Float(f) => model.set_user_input(sheet, row, col, f.to_string())?,
                Data::Int(n) => model.set_user_input(sheet, row, col, n.to_string())?,
                Data::Bool(b) => {
                    model.set_user_input(sheet, row, col, b.to_string().to_uppercase())?
                }
                Data::DateTime(d) => {
                    let serial = d.as_f64();
                    model.set_user_input(sheet, row, col, serial.to_string())?;
                    let mut style = model.get_style_for_cell(sheet, row, col)?;
                    style.num_fmt = if serial.fract() == 0.0 {
                        "yyyy-mm-dd".into()
                    } else if serial < 1.0 {
                        "hh:mm:ss".into()
                    } else {
                        "yyyy-mm-dd hh:mm:ss".into()
                    };
                    model.set_cell_style(sheet, row, col, &style)?;
                }
                Data::DateTimeIso(s) | Data::DurationIso(s) => {
                    model.set_user_input(sheet, row, col, format!("'{s}"))?
                }
                Data::Error(e) => model.set_user_input(sheet, row, col, e.to_string())?,
            }
        }
        if use_formulas {
            if let Ok(range) = book.worksheet_formula(sheet_name) {
                let (r0, c0) = range.start().unwrap_or((0, 0));
                for (r, c, formula) in range.cells() {
                    if !formula.is_empty() {
                        formulas.push((
                            sheet,
                            r0 as i32 + r as i32 + 1,
                            c0 as i32 + c as i32 + 1,
                            formula.clone(),
                        ));
                    }
                }
            }
        }
    }
    let mut cached = Vec::new();
    for (sheet, row, col, formula) in formulas {
        cached.push((
            sheet,
            row,
            col,
            model.get_localized_cell_content(sheet, row, col)?,
            model.get_formatted_cell_value(sheet, row, col)?,
        ));
        let formula = formula.strip_prefix('=').unwrap_or(&formula);
        model.set_user_input(sheet, row, col, format!("={formula}"))?;
    }
    model.evaluate();
    let mut frozen = 0;
    for (sheet, row, col, content, before) in cached {
        if model
            .get_formatted_cell_value(sheet, row, col)?
            .starts_with('#')
            && !before.starts_with('#')
        {
            model.set_user_input(sheet, row, col, content)?;
            frozen += 1;
        }
    }
    let mut warnings = vec![format!(
        "formatting from this .{} file (only values{} were imported)",
        extension(name),
        if use_formulas { " and formulas" } else { "" }
    )];
    if frozen > 0 {
        warnings.push(format!(
            "{frozen} formulas that could not be converted (their values were kept)"
        ));
    }
    Ok(Loaded {
        doc: Doc::new(model),
        warnings,
        save_in_place: false,
        original: None,
    })
}

pub fn to_bytes(doc: &Doc, name: &str, sheet: u32) -> Res<Vec<u8>> {
    match extension(name).as_str() {
        "xlsx" => {
            let out = ironcalc::export::save_xlsx_to_writer(
                doc.model.get_model(),
                Cursor::new(Vec::new()),
            )
            .map_err(|e| e.to_string())?;
            let sheets = doc.sheets().len();
            let changes = crate::extras_write::Changes {
                have: vec![Default::default(); sheets],
                links: vec![false; sheets],
                folds: vec![false; sheets],
                names: false,
                doc,
            };
            changes.write(out.into_inner())
        }
        ext @ ("csv" | "tsv") => {
            let mut writer = csv::WriterBuilder::new()
                .delimiter(if ext == "tsv" { b'\t' } else { b',' })
                .terminator(csv::Terminator::CRLF)
                .from_writer(Vec::new());
            let (rows, cols) = doc.used(sheet)?;
            for r in 1..=rows {
                let record = (1..=cols)
                    .map(|c| doc.model.get_formatted_cell_value(sheet, r, c))
                    .collect::<Res<Vec<_>>>()?;
                writer.write_record(&record).map_err(|e| e.to_string())?;
            }
            let body = writer.into_inner().map_err(|e| e.to_string())?;
            let mut out = if ext == "csv" && !body.is_ascii() {
                vec![0xEF, 0xBB, 0xBF]
            } else {
                Vec::new()
            };
            out.extend(body);
            Ok(out)
        }
        ext => Err(format!(
            "Layers can't save .{ext} files. Use .xlsx, .csv or .tsv."
        )),
    }
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> Res<()> {
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let dir = target.parent().ok_or("Invalid path")?;
    let file = target.file_name().ok_or("Invalid path")?.to_string_lossy();
    // Keeps the real extension: macOS types a file by it, and the rename carries that along.
    let temp = dir.join(format!(".layers-{}-{file}", std::process::id()));
    let result = (|| {
        use std::io::Write;
        let mut out = fs::File::create(&temp)?;
        out.write_all(bytes)?;
        out.sync_all()?;
        if let Ok(meta) = fs::metadata(&target) {
            fs::set_permissions(&temp, meta.permissions())?;
        }
        fs::rename(&temp, &target)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result.map_err(|e| format!("Could not save {}: {e}", path.display()))
}
