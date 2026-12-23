//! The files offered by Quick Open: recent ones first, then spreadsheets found nearby.
use std::collections::HashSet;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::SystemTime;

use serde::Serialize;

const EXTENSIONS: [&str; 8] = ["xlsx", "xlsm", "xltx", "xls", "xlsb", "ods", "csv", "tsv"];
const MAX_FOUND: usize = 500;
/// Folder entries looked at per root, so a huge folder cannot stall the panel.
const MAX_VISITED: usize = 5_000;

#[derive(Serialize)]
pub struct Found {
    pub path: PathBuf,
    pub name: String,
    pub folder: String,
    pub recent: bool,
    /// Whether Trellis can open it; other files go to their usual app.
    pub sheet: bool,
}

fn is_spreadsheet(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

fn scan(dir: &Path, depth: u32, visited: &mut usize, out: &mut Vec<(SystemTime, PathBuf)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        *visited += 1;
        if *visited > MAX_VISITED {
            return;
        }
        let name = entry.file_name();
        let name = name.to_string_lossy();
        // Hidden files, Office lock files and dependency folders are never wanted.
        if name.starts_with('.') || name.starts_with("~$") || name == "node_modules" {
            continue;
        }
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() && depth > 0 {
            scan(&path, depth - 1, visited, out);
        } else if kind.is_file() && is_spreadsheet(&path) {
            let changed = entry.metadata().and_then(|m| m.modified());
            out.push((changed.unwrap_or(SystemTime::UNIX_EPOCH), path));
        }
    }
}

fn found(path: PathBuf, home: &Path, recent: bool) -> Found {
    let parent = path.parent().unwrap_or(Path::new("/"));
    let folder = match parent.strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".to_string(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => parent.display().to_string(),
    };
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    Found {
        name: name.into_owned(),
        folder,
        recent,
        sheet: is_spreadsheet(&path),
        path,
    }
}

/// Files the user would not look for by name: hidden, app support, build output.
fn is_noise(path: &Path, home: &Path) -> bool {
    let inside = path.strip_prefix(home).unwrap_or(path);
    // iCloud Drive and OneDrive live under Library.
    let cloud = inside.starts_with("Library/CloudStorage")
        || inside.starts_with("Library/Mobile Documents");
    (inside.starts_with("Library") && !cloud)
        || inside.components().any(|part| {
            let part = part.as_os_str().to_string_lossy();
            part.starts_with('.')
                || part.starts_with("~$")
                || part == "node_modules"
                || part == "target"
        })
}

/// Keeps paths matching every word, spreadsheets first, then names starting with the query.
fn rank(paths: impl Iterator<Item = PathBuf>, query: &str, home: &Path) -> Vec<Found> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let mut hits: Vec<Found> = paths
        .filter(|p| !is_noise(p, home))
        .filter(|p| {
            // Not the home prefix, which every file shares.
            let text = p
                .strip_prefix(home)
                .unwrap_or(p)
                .to_string_lossy()
                .to_lowercase();
            words.iter().all(|w| text.contains(w.as_str()))
        })
        .map(|p| found(p, home, false))
        .collect();
    let first = words.first().cloned().unwrap_or_default();
    hits.sort_by_cached_key(|f| {
        (
            !f.sheet,
            !f.name.to_lowercase().starts_with(&first),
            f.path.components().count(),
            f.name.to_lowercase(),
        )
    });
    hits.truncate(80);
    hits
}

/// Searches file names in the home folder and external drives using Spotlight's index.
pub fn search(query: &str, home: &Path) -> Vec<Found> {
    // Spotlight takes one piece of a name; the other words are matched against the path.
    let Some(longest) = query.split_whitespace().max_by_key(|w| w.len()) else {
        return Vec::new();
    };
    if longest.chars().count() < 2 {
        return Vec::new();
    }
    let child = Command::new("/usr/bin/mdfind")
        .arg("-onlyin")
        .arg(home)
        .args(["-onlyin", "/Volumes", "-name", longest])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut child) = child else {
        return Vec::new();
    };
    let Some(output) = child.stdout.take() else {
        return Vec::new();
    };
    let lines = BufReader::new(output)
        .lines()
        .map_while(Result::ok)
        .take(4_000);
    let hits = rank(
        lines.map(PathBuf::from).filter(|p| p.is_file()),
        query,
        home,
    );
    // A broad query is cut off above; do not leave the process running.
    let _ = child.kill();
    let _ = child.wait();
    hits
}

pub fn collect(recent: &[PathBuf], roots: &[PathBuf], home: &Path) -> Vec<Found> {
    let mut seen = HashSet::new();
    let mut out: Vec<Found> = recent
        .iter()
        .filter(|p| p.is_file() && seen.insert(p.to_path_buf()))
        .map(|p| found(p.clone(), home, true))
        .collect();
    let mut nearby = Vec::new();
    for root in roots {
        scan(root, 1, &mut 0, &mut nearby);
    }
    nearby.sort_by(|a, b| b.0.cmp(&a.0));
    out.extend(
        nearby
            .into_iter()
            .filter(|(_, p)| seen.insert(p.clone()))
            .map(|(_, p)| found(p, home, false)),
    );
    out.truncate(MAX_FOUND);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_ranks_spreadsheets_first_and_drops_noise() {
        let home = Path::new("/Users/x");
        let paths = [
            "/Users/x/a/report.pdf",
            "/Users/x/deep/er/old report.xlsx",
            "/Users/x/report.xlsx",
            "/Users/x/Library/Caches/report.xlsx",
            "/Users/x/Library/CloudStorage/OneDrive-Personal/report.csv",
            "/Users/x/code/node_modules/report.js",
            "/Users/x/.Trash/report.xlsx",
            "/Users/x/notes.txt",
        ];
        let hits = rank(paths.iter().map(PathBuf::from), "REPORT", home);
        let shown: Vec<String> = hits
            .iter()
            .map(|f| format!("{}/{}", f.folder, f.name))
            .collect();
        assert_eq!(
            shown,
            [
                "~/report.xlsx",
                "~/Library/CloudStorage/OneDrive-Personal/report.csv",
                "~/deep/er/old report.xlsx",
                "~/a/report.pdf"
            ]
        );
        assert!(!hits[3].sheet);
        assert_eq!(
            rank(paths.iter().map(PathBuf::from), "report deep", home)[0].name,
            "old report.xlsx"
        );
    }

    #[test]
    fn lists_recent_first_then_only_spreadsheets() {
        let home = std::env::temp_dir().join(format!("trellis-quick-{}", std::process::id()));
        let docs = home.join("Documents");
        fs::create_dir_all(docs.join("sub/deeper")).unwrap();
        fs::create_dir_all(docs.join(".hidden")).unwrap();
        for f in [
            "a.xlsx",
            "b.CSV",
            "c.pdf",
            "~$a.xlsx",
            "sub/d.ods",
            "sub/deeper/e.xlsx",
            ".hidden/f.xlsx",
        ] {
            fs::write(docs.join(f), "x").unwrap();
        }
        let recent = [docs.join("b.CSV"), docs.join("gone.xlsx")];
        let found = collect(&recent, &[docs.clone(), docs.clone()], &home);
        let mut names: Vec<&str> = found.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names[0], "b.CSV");
        assert!(found[0].recent);
        names.sort();
        assert_eq!(names, ["a.xlsx", "b.CSV", "d.ods"]);
        assert!(found.iter().any(|f| f.folder == "~/Documents/sub"));
        fs::remove_dir_all(home).unwrap();
    }
}
