use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_opener::OpenerExt;

use crate::doc::{Doc, Edit, Range, Res};
use crate::versions::Versions;
use crate::files::{self, Loaded};
use crate::onedrive::{Client, Endpoints, Item, Keychain, Target};
use crate::recovery::{Entry, Head, Last, Store};
use crate::tools::Matches;
use crate::{preserve, query, quick};

#[path = "agent.rs"]
pub mod agent;

struct Remote {
    id: String,
    etag: String,
}

struct Session {
    doc: Doc,
    name: String,
    path: Option<PathBuf>,
    remote: Option<Remote>,
    warnings: Vec<String>,
    save_in_place: bool,
    stamp: Option<Stamp>,
    /// The file as it was opened. Saving changes only the edited parts of it.
    original: Option<Arc<Vec<u8>>>,
    /// Why the last save could not do that.
    refused: Option<String>,
    /// Brought back after Layers stopped without saving, and not yet answered.
    recovered: bool,
    /// The charts next to the sheet. Layers keeps them; they are not in the file.
    charts: Value,
    /// The last revision looked at, and the last one copied, for recovery.
    copied: (u64, u64),
    /// The user has a cell open for typing.
    editing: bool,
    /// The last revision looked at for saving by itself, when that was, and one that could not be.
    quiet: (u64, Option<std::time::Instant>, u64),
    /// The file on disk was last written without the user asking.
    auto: bool,
    /// The revision an agent's last change produced, and how many of its changes are on top.
    agent: (u64, u32),
}

type Stamp = (SystemTime, u64);

fn stamp(path: &Path) -> Option<Stamp> {
    let meta = fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

impl Session {
    fn blank() -> Res<Session> {
        Ok(Session {
            doc: Doc::blank()?,
            name: "Untitled.xlsx".into(),
            path: None,
            remote: None,
            warnings: Vec::new(),
            save_in_place: true,
            stamp: None,
            original: None,
            refused: None,
            recovered: false,
            charts: Value::Null,
            copied: (0, 0),
            editing: false,
            quiet: (0, None, 0),
            auto: false,
            agent: (0, 0),
        })
    }

    fn from(
        loaded: Loaded,
        name: String,
        path: Option<PathBuf>,
        remote: Option<Remote>,
    ) -> Session {
        Session {
            stamp: path.as_deref().and_then(stamp),
            doc: loaded.doc,
            name,
            path,
            remote,
            warnings: loaded.warnings,
            save_in_place: loaded.save_in_place,
            original: loaded.original.map(Arc::new),
            refused: None,
            recovered: false,
            charts: Value::Null,
            copied: (0, 0),
            editing: false,
            quiet: (0, None, 0),
            auto: false,
            agent: (0, 0),
        }
    }

    /// The shape of a sheet, with what it holds besides its cells.
    fn layout(&self, sheet: u32) -> Res<Value> {
        let mut layout = self.doc.layout(sheet)?;
        if let (Some(to), Value::Object(extra)) = (layout.as_object_mut(), self.doc.extra_view(sheet)?) {
            to.extend(extra);
        }
        layout["links"] = json!(self.doc.links(sheet)?);
        Ok(layout)
    }

    fn untouched(&self) -> bool {
        self.path.is_none()
            && self.remote.is_none()
            && !self.doc.dirty()
            && self.doc.revision == 0
            && self.name == "Untitled.xlsx"
    }

    fn info(&self) -> Value {
        json!({
            "name": self.name,
            "path": self.path,
            "onedrive": self.remote.is_some(),
            "dirty": self.doc.dirty(),
            "revision": self.doc.revision,
            "view": self.doc.view,
            "canUndo": self.doc.can_undo(),
            "canRedo": self.doc.can_redo(),
            "sheets": self.doc.sheets(),
            "warnings": self.losses(),
            "notes": self.warnings.iter().filter(|w| w.contains("can't calculate")).collect::<Vec<_>>(),
            "saveInPlace": self.save_in_place || self.keeps(),
            "recovered": self.recovered,
        })
    }

    /// Whether saving is expected to keep everything in the original file.
    fn keeps(&self) -> bool {
        self.original.is_some() && self.refused.is_none()
    }

    /// What saving over the original would remove.
    fn losses(&self) -> &[String] {
        if self.keeps() {
            &[]
        } else {
            &self.warnings
        }
    }

    /// The bytes to save under `name`, and whether everything in the original is still there.
    fn render(&mut self, name: &str, sheet: u32) -> Res<(Vec<u8>, bool)> {
        if let Some(original) = &self.original {
            if files::extension(name) == files::extension(&self.name) {
                match preserve::save(original, &self.name, &self.doc) {
                    Ok(bytes) => {
                        self.refused = None;
                        return Ok((bytes, true));
                    }
                    Err(reason) => self.refused = Some(reason),
                }
            }
        }
        Ok((files::to_bytes(&self.doc, name, sheet)?, false))
    }

    /// Whether this may be saved over its file without asking. Never when anything could be lost.
    fn may_autosave(&self) -> bool {
        self.path.is_some()
            && self.remote.is_none()
            && self.doc.dirty()
            && !self.recovered
            && !self.editing
            && files::extension(&self.name) == "xlsx"
            && (self.keeps() || (self.original.is_none() && self.save_in_place))
    }

    fn saved(&mut self, name: String, revision: u64, kept: bool) {
        self.name = name;
        self.doc.saved_revision = revision;
        self.recovered = false;
        if !kept {
            self.warnings.clear();
            self.save_in_place = true;
            self.original = None;
            self.refused = None;
        }
    }

    /// A workbook opened from OneDrive has no file here to open again.
    fn only_remote(&self) -> bool {
        self.path.is_none() && self.remote.is_some()
    }

    fn head(&self) -> Head {
        Head {
            name: self.name.clone(),
            path: self.path.clone(),
            remote: self.remote.as_ref().map(|r| (r.id.clone(), r.etag.clone())),
            stamp: self
                .stamp
                .and_then(|(t, n)| Some((t.duration_since(SystemTime::UNIX_EPOCH).ok()?, n))),
            warnings: self.warnings.clone(),
            save_in_place: self.save_in_place,
            log: self.doc.log(),
            charts: self.charts.clone(),
            original: self.original.is_some(),
            rescued: self.recovered,
            clean: !self.doc.dirty(),
            extra: Some(self.doc.extra().to_vec()),
        }
    }

    fn recover(head: Head, doc: Doc, original: Option<Vec<u8>>) -> Session {
        let mut doc = doc;
        match (head.extra, &original) {
            (Some(extra), _) => doc.set_extra(extra),
            // A copy an older Layers made: read them from the file and follow what was done since.
            (None, Some(bytes)) => {
                let mut extra = crate::extras::read(bytes).unwrap_or_default();
                for op in &head.log {
                    crate::extras::follow(&mut extra, op);
                }
                doc.set_extra(extra);
            }
            _ => {}
        }
        Session {
            doc,
            name: head.name,
            path: head.path,
            remote: head.remote.map(|(id, etag)| Remote { id, etag }),
            warnings: head.warnings,
            save_in_place: head.save_in_place,
            stamp: head.stamp.map(|(t, n)| (SystemTime::UNIX_EPOCH + t, n)),
            original: original.map(Arc::new),
            refused: None,
            recovered: true,
            charts: head.charts,
            copied: (0, 0),
            editing: false,
            quiet: (0, None, 0),
            auto: false,
            agent: (0, 0),
        }
    }

    fn is_export(&self, name: &str) -> bool {
        files::extension(name) != "xlsx" && self.doc.sheets().len() > 1
    }
}

#[derive(Default)]
struct Tabs {
    sessions: HashMap<u32, Session>,
    order: Vec<u32>,
    active: u32,
    next: u32,
    /// Copies from an earlier run, and the tabs they were opened in.
    left: Vec<(String, u32)>,
    /// Where the versions that saving replaces are kept.
    versions: Option<Versions>,
}

impl Tabs {
    fn push(&mut self, session: Session) -> u32 {
        self.next += 1;
        self.sessions.insert(self.next, session);
        self.order.push(self.next);
        self.active = self.next;
        self.next
    }

    /// A reused blank tab gets a new id, so nothing still addressed to it reaches the new file.
    fn replace(&mut self, old: u32, session: Session) -> u32 {
        self.next += 1;
        self.sessions.remove(&old);
        self.sessions.insert(self.next, session);
        for id in self.order.iter_mut().filter(|id| **id == old) {
            *id = self.next;
        }
        self.active = self.next;
        self.next
    }

    /// Puts a document in the untouched blank tab if there is one, otherwise in a new tab.
    fn present(&mut self, preferred: Option<u32>, session: Session) -> u32 {
        let free = preferred
            .into_iter()
            .chain(self.order.clone())
            .find(|id| self.sessions.get(id).is_some_and(Session::untouched));
        match free {
            Some(id) => self.replace(id, session),
            None => self.push(session),
        }
    }

    fn open_file(&mut self, preferred: Option<u32>, path: &Path) -> Res<u32> {
        let path = fs::canonicalize(path)
            .map_err(|e| format!("Could not open {}: {e}", path.display()))?;
        let already = self
            .sessions
            .iter()
            .find(|(_, s)| s.path.as_deref() == Some(path.as_path()))
            .map(|(id, s)| (*id, s.doc.dirty() || s.stamp == stamp(&path)));
        if let Some((id, true)) = already {
            self.active = id;
            return Ok(id);
        }
        let size = fs::metadata(&path).map_err(|e| e.to_string())?.len();
        if size > 200 * 1024 * 1024 {
            return Err("That file is too large to open.".into());
        }
        let bytes =
            fs::read(&path).map_err(|e| format!("Could not open {}: {e}", path.display()))?;
        let name = file_name(&path);
        let loaded = files::open_bytes(&name, &bytes)?;
        let session = Session::from(loaded, name, Some(path), None);
        Ok(match already {
            // Unedited here but changed on disk: show what is on disk now.
            Some((id, _)) => self.replace(id, session),
            None => self.present(preferred, session),
        })
    }

    fn save_file(
        &mut self,
        tab: u32,
        path: Option<PathBuf>,
        sheet: u32,
        replace: bool,
    ) -> Res<Value> {
        let s = self.sessions.get(&tab).ok_or("That tab is closed.")?;
        let chosen = path.is_some();
        let Some(target) = path.or_else(|| s.path.clone()) else {
            return Ok(json!({ "status": "needsPath" }));
        };
        let real = fs::canonicalize(&target).unwrap_or_else(|_| target.clone());
        let name = file_name(&target);
        let taken = self
            .sessions
            .iter()
            .any(|(id, other)| *id != tab && other.path.as_ref() == Some(&real));
        if taken {
            return Err(format!(
                "{name} is open in another tab. Close that tab or choose another name."
            ));
        }
        let same = s.path.as_ref() == Some(&real);
        if !chosen && s.stamp.is_some() && stamp(&real).is_some_and(|now| Some(now) != s.stamp) {
            return Err(format!(
                "{name} changed on disk after you opened it. Use Save As to choose where your version goes."
            ));
        }
        let s = self.sessions.get_mut(&tab).ok_or("That tab is closed.")?;
        let revision = s.doc.revision;
        let over = same || !chosen;
        // A format Layers cannot write has to go somewhere else.
        if over && !s.keeps() && !s.save_in_place && !replace {
            return Ok(json!({ "status": "lossy", "info": s.info() }));
        }
        let (bytes, kept) = s.render(&name, sheet)?;
        if over && !kept && !s.save_in_place && !replace {
            return Ok(json!({ "status": "lossy", "reason": s.refused, "info": s.info() }));
        }
        let lost = if kept || files::extension(&name) != "xlsx" {
            Vec::new()
        } else {
            s.warnings.clone()
        };
        if let Some(versions) = self.versions.as_ref().filter(|_| target.exists()) {
            // Saving matters more than the version it replaces.
            if let Err(e) = versions.keep(&real) {
                eprintln!("Could not keep the earlier version: {e}");
            }
        }
        files::write_atomic(&target, &bytes)?;
        if s.is_export(&name) {
            return Ok(json!({ "status": "exported", "info": s.info() }));
        }
        let path = fs::canonicalize(&target).map_err(|e| e.to_string())?;
        s.stamp = stamp(&path);
        s.path = Some(path);
        s.remote = None;
        s.auto = false;
        s.saved(name, revision, kept);
        Ok(json!({ "status": "saved", "info": s.info(), "lost": lost }))
    }

    /// Opens the tabs of the last run, with unsaved work where there is a copy of it.
    fn restore(&mut self, store: &Store) {
        let last = store.last();
        let restarted = last.restart;
        let mut orphans = store.orphans();
        let given = (!self.order.is_empty()).then_some((self.order.clone(), self.active));
        self.order.clear();
        let mut active = 0;
        let entries = last.tabs.into_iter().enumerate();
        for (i, entry) in entries {
            let copy = entry.copy.filter(|c| orphans.contains(c));
            let id = match (copy, entry.path) {
                (Some(copy), path) => {
                    orphans.retain(|o| *o != copy);
                    self.recover(store, &copy, restarted)
                        .or_else(|| self.open_file(None, &path?).ok())
                }
                // A file already asked for keeps its tab.
                (None, Some(path)) if path.exists() => {
                    let open = self.sessions.values().any(|s| s.path.as_ref() == Some(&path));
                    (!open).then(|| self.open_file(None, &path).ok()).flatten()
                }
                _ => None,
            };
            if i == last.active {
                active = id.unwrap_or(0);
            }
        }
        for copy in orphans {
            self.recover(store, &copy, false);
        }
        match given {
            Some((order, front)) => {
                self.order.retain(|id| !order.contains(id));
                self.order.extend(order);
                self.active = front;
            }
            None if self.order.contains(&active) => self.active = active,
            None => {}
        }
    }

    fn recover(&mut self, store: &Store, copy: &str, restarted: bool) -> Option<u32> {
        match store.read(copy) {
            Ok((head, doc, original)) => {
                let rescued = !restarted || head.rescued;
                let clean = head.clean;
                let mut session = Session::recover(head, doc, original);
                session.recovered = rescued && !clean;
                if clean {
                    session.doc.saved_revision = session.doc.revision;
                }
                let id = self.push(session);
                // The next copy goes under this run's name; this one stays until it is there.
                self.left.push((copy.to_string(), id));
                Some(id)
            }
            Err(e) => {
                eprintln!("Could not recover {copy}: {e}");
                None
            }
        }
    }

    fn discard(&mut self, tab: u32) -> Res<u32> {
        let s = self.sessions.get(&tab).ok_or("That tab is closed.")?;
        let session = match &s.path {
            Some(path) => {
                let bytes = fs::read(path)
                    .map_err(|e| format!("Could not open {}: {e}", path.display()))?;
                let mut fresh = Session::from(
                    files::open_bytes(&s.name, &bytes)?,
                    s.name.clone(),
                    Some(path.clone()),
                    None,
                );
                fresh.charts = s.charts.clone();
                fresh
            }
            None => Session::blank()?,
        };
        Ok(self.replace(tab, session))
    }

    fn move_tab(&mut self, tab: u32, to: usize) {
        if let Some(from) = self.order.iter().position(|id| *id == tab) {
            self.order.remove(from);
            self.order.insert(to.min(self.order.len()), tab);
        }
    }

    fn last(&self, store: &Store, copies: bool) -> Last {
        let mut last = Last::default();
        for id in &self.order {
            let Some(s) = self.sessions.get(id) else {
                continue;
            };
            let copy = (copies && (s.doc.dirty() || s.only_remote())).then(|| store.file(*id));
            if s.path.is_none() && copy.is_none() {
                continue;
            }
            if *id == self.active {
                last.active = last.tabs.len();
            }
            let path = s.path.clone();
            last.tabs.push(Entry { path, copy });
        }
        last
    }

    fn close(&mut self, tab: u32) {
        if let Some(i) = self.order.iter().position(|id| *id == tab) {
            self.order.remove(i);
            self.sessions.remove(&tab);
            if self.active == tab {
                self.active = self
                    .order
                    .get(i)
                    .or(self.order.last())
                    .copied()
                    .unwrap_or(0);
            }
        }
    }

    fn list(&self) -> Value {
        let tabs: Vec<Value> = self
            .order
            .iter()
            .filter_map(|id| {
                let s = self.sessions.get(id)?;
                Some(json!({ "id": id, "name": s.name, "path": s.path, "dirty": s.doc.dirty(), "onedrive": s.remote.is_some() }))
            })
            .collect();
        json!({ "tabs": tabs, "active": self.active })
    }
}

#[derive(Default)]
pub struct App {
    tabs: Mutex<Tabs>,
    store: std::sync::OnceLock<Option<Store>>,
    /// Held while copies are written, so an older one never lands on a newer one.
    copying: Mutex<()>,
    restarting: std::sync::atomic::AtomicBool,
    autosave: std::sync::atomic::AtomicBool,
}

fn versions_of(app: &AppHandle) -> Option<Versions> {
    Some(Versions::at(app.path().app_data_dir().ok()?.join("Versions")))
}

/// How long nothing must change before a file saves itself.
const QUIET: std::time::Duration = std::time::Duration::from_secs(4);

/// Saves files the user has stopped changing. Returns the tabs that were saved.
/// The slow part works on a copy, so typing never waits for it.
fn save_quiet(tabs: &Mutex<Tabs>, versions: &Versions, quiet: std::time::Duration) -> Vec<u32> {
    let mut work = Vec::new();
    for (id, s) in &mut lock(tabs).sessions {
        let revision = s.doc.revision;
        if s.quiet.0 != revision {
            s.quiet = (revision, Some(std::time::Instant::now()), s.quiet.2);
        }
        let settled = s.quiet.1.is_some_and(|t| t.elapsed() >= quiet);
        // A file changed by something else is left for the user to decide about.
        let same = s.path.as_deref().and_then(stamp) == s.stamp && s.stamp.is_some();
        if settled && same && s.quiet.2 != revision && s.may_autosave() {
            work.push((*id, revision, s.head(), s.doc.model.to_bytes(), s.original.clone()));
        }
    }
    let mut done = Vec::new();
    for (id, revision, head, model, original) in work {
        let rendered = Doc::restore(&model, head.log.clone()).and_then(|doc| {
            let mut copy = Session::recover(head, doc, original.as_deref().cloned());
            let name = copy.name.clone();
            let whole = original.is_none();
            copy.render(&name, 0).and_then(|(bytes, kept)| if kept || whole { Ok((bytes, kept)) } else { Err("not everything would be kept".into()) })
        });
        let mut tabs = lock(tabs);
        let Some(s) = tabs.sessions.get_mut(&id) else { continue };
        let Some(path) = s.path.clone() else { continue };
        let (bytes, kept) = match rendered {
            Ok(done) => done,
            Err(_) => {
                // Saving by hand says why. Tried again after the next change.
                s.quiet.2 = revision;
                continue;
            }
        };
        // Saved, moved or changed while the copy was being made.
        if s.stamp != stamp(&path) || !s.may_autosave() {
            continue;
        }
        let recent = versions.list(&path).first().is_some_and(|v| {
            SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).is_ok_and(|now| (now.as_millis() as u64) < v.when + crate::versions::APART)
        });
        // Without the version it replaces, it does not write over a file nobody asked it to.
        if !(s.auto && recent) && versions.keep(&path).is_err() {
            s.quiet.2 = revision;
            continue;
        }
        if files::write_atomic(&path, &bytes).is_err() {
            s.quiet.2 = revision;
            continue;
        }
        s.stamp = stamp(&path);
        s.auto = true;
        let name = s.name.clone();
        s.saved(name, revision, kept);
        done.push(id);
    }
    done
}

#[tauri::command]
pub fn autosave(app: AppHandle) -> bool {
    settings(&app).autosave
}

#[tauri::command]
pub fn set_autosave(handle: AppHandle, app: State<App>, on: bool) -> Res<()> {
    let mut all = settings(&handle);
    all.autosave = on;
    store_settings(&handle, &all)?;
    app.autosave.store(on, std::sync::atomic::Ordering::SeqCst);
    Ok(())
}

#[tauri::command(async)]
pub fn versions(tab: u32, handle: AppHandle, app: State<App>) -> Res<Vec<crate::versions::Version>> {
    let path = with(&app, tab, |s| Ok(s.path.clone()))?;
    Ok(path.zip(versions_of(&handle)).map(|(p, v)| v.list(&p)).unwrap_or_default())
}

/// Opens an earlier version as a copy in a new tab. The file itself is not touched.
#[tauri::command(async)]
pub fn open_version(tab: u32, handle: AppHandle, app: State<App>, id: String) -> Res<()> {
    let path = with(&app, tab, |s| Ok(s.path.clone()))?.ok_or("This workbook has no file yet.")?;
    let (when, bytes) = versions_of(&handle).ok_or("Earlier versions can't be read.")?.read(&path, &id)?;
    present(&handle, None, version_session(&path, when, &bytes)?);
    Ok(())
}

fn version_session(path: &Path, when: u64, bytes: &[u8]) -> Res<Session> {
    let loaded = files::open_bytes(&file_name(path), bytes)?;
    let at = chrono::DateTime::from_timestamp_millis(when as i64).ok_or("That version is damaged.")?;
    let at = at.with_timezone(&chrono::Local).format("%-d %b %H.%M");
    let stem = path.file_stem().map_or("Workbook".into(), |s| s.to_string_lossy());
    Ok(Session::from(loaded, format!("{stem} ({at}).{}", files::extension(&file_name(path))), None, None))
}

/// Writes down every tab and all unsaved work, for the Layers that opens next.
fn keep_all(app: &App, store: &Store) -> Res<()> {
    let _copying = lock(&app.copying);
    let mut tabs = lock(&app.tabs);
    for id in &tabs.order {
        if let Some(s) = tabs.sessions.get(id).filter(|s| s.doc.dirty() || s.only_remote()) {
            let original = s.original.as_deref();
            store.write(*id, &s.head(), &s.doc.model.to_bytes(), original)?;
        }
    }
    let mut last = tabs.last(store, true);
    last.restart = true;
    store.set_last(&last)?;
    // Copies from an earlier run are replaced by the ones just written.
    for (copy, _) in std::mem::take(&mut tabs.left) {
        store.remove(&copy);
    }
    for (id, s) in &tabs.sessions {
        if !s.doc.dirty() && !s.only_remote() {
            store.remove(&store.file(*id));
        }
    }
    Ok(())
}

/// Ends Layers and opens it again, as the version now installed, with the same tabs and unsaved work.
#[tauri::command]
pub fn restart(handle: AppHandle, app: State<App>) -> Res<()> {
    let restarting = |on| {
        app.restarting
            .store(on, std::sync::atomic::Ordering::SeqCst)
    };
    restarting(true);
    let kept = match app.store.get() {
        Some(Some(store)) => keep_all(&app, store),
        _ if lock(&app.tabs).sessions.values().any(|s| s.doc.dirty()) => {
            Err("another copy of Layers is open".into())
        }
        _ => Ok(()),
    };
    if let Err(e) = kept {
        restarting(false);
        return Err(format!(
            "Not restarted: unsaved work could not be kept ({e}). Save it, then try again."
        ));
    }
    handle.exit(0);
    Ok(())
}

/// Copies unsaved work that has settled since the last look, and drops copies no longer needed.
fn copy_unsaved(app: &App, store: &Store, last: &mut Last) {
    let _copying = lock(&app.copying);
    if app.restarting.load(std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let mut work = Vec::new();
    let mut drop = Vec::new();
    let now = {
        let mut tabs = lock(&app.tabs);
        let left = std::mem::take(&mut tabs.left);
        for id in tabs.order.clone() {
            let Some(s) = tabs.sessions.get_mut(&id) else {
                continue;
            };
            let revision = s.doc.revision;
            if !s.doc.dirty() {
                if s.copied.1 != 0 {
                    drop.push(store.file(id));
                    s.copied = (0, 0);
                }
            } else if s.copied.1 != revision && s.copied.0 == revision {
                s.copied.1 = revision;
                work.push((id, s.head(), s.doc.model.to_bytes(), s.original.clone()));
            }
            s.copied.0 = revision;
        }
        // An old copy goes once its tab has a new one, is saved or is closed.
        for (copy, id) in left {
            let waiting = tabs
                .sessions
                .get(&id)
                .is_some_and(|s| s.doc.dirty() && s.copied.1 == 0);
            if waiting {
                tabs.left.push((copy, id));
            } else {
                drop.push(copy);
            }
        }
        tabs.last(store, true)
    };
    let mut failed = false;
    for (id, head, model, original) in work {
        if let Err(e) = store.write(id, &head, &model, original.as_deref()) {
            eprintln!("Could not keep a recovery copy: {e}");
            failed = true;
            if let Some(s) = lock(&app.tabs).sessions.get_mut(&id) {
                s.copied.1 = 0;
            }
        }
    }
    if now != *last && store.set_last(&now).is_ok() {
        *last = now;
    }
    if !failed {
        for copy in drop {
            store.remove(&copy);
        }
    }
}

/// Opens the last run's tabs and starts keeping copies. Does it once.
fn begin(handle: &AppHandle) {
    let app = handle.state::<App>();
    app.store.get_or_init(|| {
        let dir = handle.path().app_data_dir().ok()?.join("Recovery");
        let store = Store::open(dir)?;
        lock(&app.tabs).restore(&store);
        lock(&app.tabs).versions = versions_of(handle);
        let mut tabs = lock(&app.tabs);
        for s in tabs.sessions.values_mut() {
            if let (Some(path), true) = (&s.path, s.charts.is_null()) {
                s.charts = saved_charts(handle).remove(&path.to_string_lossy().into_owned()).unwrap_or_default();
            }
        }
        app.autosave.store(settings(handle).autosave, std::sync::atomic::Ordering::SeqCst);
        let handle = handle.clone();
        std::thread::spawn(move || {
            let mut last = Last::default();
            loop {
                std::thread::sleep(std::time::Duration::from_secs(2));
                let app = handle.state::<App>();
                if let Some(Some(store)) = app.store.get() {
                    copy_unsaved(&app, store, &mut last);
                }
                let on = |flag: &std::sync::atomic::AtomicBool| flag.load(std::sync::atomic::Ordering::SeqCst);
                if on(&app.autosave) && !on(&app.restarting) {
                    if let Some(versions) = versions_of(&handle) {
                        for tab in save_quiet(&app.tabs, &versions, QUIET) {
                            let _ = handle.emit_to("main", "saved", tab);
                        }
                    }
                }
            }
        });
        Some(store)
    });
}

/// On a normal quit everything was saved or given up on purpose, so no copies stay behind.
pub fn end(app: &AppHandle) {
    let app = app.state::<App>();
    if app.restarting.load(std::sync::atomic::Ordering::SeqCst) {
        crate::recovery::release();
        agent::release();
        return crate::update::reopen();
    }
    let Some(Some(store)) = app.store.get() else {
        return;
    };
    let tabs = lock(&app.tabs);
    let _ = store.set_last(&tabs.last(store, false));
    for id in 0..=tabs.next {
        store.remove(&store.file(id));
    }
    for (copy, _) in &tabs.left {
        store.remove(copy);
    }
}

fn charts_path(app: &AppHandle) -> Res<PathBuf> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    Ok(dir.join("charts.json"))
}

fn saved_charts(app: &AppHandle) -> serde_json::Map<String, Value> {
    charts_path(app)
        .ok()
        .and_then(|p| fs::read(p).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn store_charts(app: &AppHandle, path: &Path, charts: &Value) -> Res<()> {
    let mut all = saved_charts(app);
    let key = path.to_string_lossy().into_owned();
    if charts.as_array().is_none_or(Vec::is_empty) {
        if all.remove(&key).is_none() {
            return Ok(());
        }
    } else {
        all.insert(key, charts.clone());
    }
    let file = charts_path(app)?;
    fs::create_dir_all(file.parent().ok_or("Invalid path")?).map_err(|e| e.to_string())?;
    let bytes = serde_json::to_vec(&all).map_err(|e| e.to_string())?;
    files::write_atomic(&file, &bytes)
}

pub struct Cloud(Mutex<Client>);

impl Default for Cloud {
    fn default() -> Self {
        Cloud(Mutex::new(Client::new(
            Endpoints::default(),
            Box::new(Keychain),
        )))
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn with<T>(app: &App, tab: u32, f: impl FnOnce(&mut Session) -> Res<T>) -> Res<T> {
    f(lock(&app.tabs)
        .sessions
        .get_mut(&tab)
        .ok_or("That tab is closed.")?)
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Settings {
    client_id: String,
    recent: Vec<PathBuf>,
    /// Lets agents such as Claude Code in. Off unless the user turns it on.
    agents: bool,
    /// Which of `icon::NAMES` is shown; empty means the first.
    icon: String,
    /// "light" or "dark"; anything else follows the Mac.
    theme: String,
    /// Saves files by itself a moment after they change. Off unless the user turns it on.
    autosave: bool,
}

fn settings_path(app: &AppHandle) -> Res<PathBuf> {
    Ok(app
        .path()
        .app_config_dir()
        .map_err(|e| e.to_string())?
        .join("settings.json"))
}

fn settings(app: &AppHandle) -> Settings {
    settings_path(app)
        .ok()
        .and_then(|p| fs::read(p).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn store_settings(app: &AppHandle, value: &Settings) -> Res<()> {
    let path = settings_path(app)?;
    fs::create_dir_all(path.parent().ok_or("Invalid path")?).map_err(|e| e.to_string())?;
    let bytes = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
    files::write_atomic(&path, &bytes)
}

fn theme_name(app: &AppHandle) -> &'static str {
    match settings(app).theme.as_str() {
        "light" => "light",
        "dark" => "dark",
        _ => "system",
    }
}

/// Only this app changes: its window, menus and dialogs. The page asks macOS which one is on.
pub fn show_theme(app: &AppHandle) {
    app.set_theme(match theme_name(app) {
        "light" => Some(tauri::Theme::Light),
        "dark" => Some(tauri::Theme::Dark),
        _ => None,
    });
}

#[tauri::command]
pub fn theme(app: AppHandle) -> &'static str {
    theme_name(&app)
}

#[tauri::command]
pub fn set_theme(app: AppHandle, name: String) -> Res<()> {
    let mut s = settings(&app);
    s.theme = name;
    store_settings(&app, &s)?;
    show_theme(&app);
    Ok(())
}

fn icon_name(app: &AppHandle) -> &'static str {
    let picked = settings(app).icon;
    let names = crate::icon::NAMES;
    names.into_iter().find(|n| *n == picked).unwrap_or(names[0])
}

/// Puts the picked icon back, also after an update brought a fresh app file.
pub fn start_icon(app: &AppHandle) {
    crate::icon::show(icon_name(app), crate::update::bundle());
}

#[tauri::command]
pub fn app_icon(app: AppHandle) -> &'static str {
    icon_name(&app)
}

/// Not async, so it runs on the main thread, where the Dock icon has to be set.
#[tauri::command]
pub fn set_app_icon(app: AppHandle, name: String) -> Res<()> {
    if !crate::icon::NAMES.contains(&name.as_str()) {
        return Err("There is no such icon.".into());
    }
    let mut s = settings(&app);
    s.icon = name;
    store_settings(&app, &s)?;
    if crate::icon::show(icon_name(&app), crate::update::bundle()) {
        return Ok(());
    }
    Err("The icon changes while Layers is open, but not on its file. Is Layers in your Applications folder?".into())
}

fn remember(app: &AppHandle, path: &Path) {
    let mut s = settings(app);
    s.recent.retain(|p| p != path);
    s.recent.insert(0, path.to_path_buf());
    s.recent.truncate(10);
    let _ = store_settings(app, &s);
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn activate(app: &AppHandle, tab: u32) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.set_focus();
        let _ = app.emit_to("main", "activate", tab);
    }
}

fn present(app: &AppHandle, preferred: Option<u32>, session: Session) {
    let id = lock(&app.state::<App>().tabs).present(preferred, session);
    activate(app, id);
}

pub fn open_path(app: &AppHandle, preferred: Option<u32>, path: &Path) -> Res<()> {
    let id = lock(&app.state::<App>().tabs).open_file(preferred, path)?;
    if let Ok(path) = fs::canonicalize(path) {
        remember(app, &path);
        let charts = saved_charts(app).remove(&path.to_string_lossy().into_owned());
        if let Some(s) = lock(&app.state::<App>().tabs).sessions.get_mut(&id) {
            if s.charts.is_null() {
                s.charts = charts.unwrap_or_default();
            }
        }
    }
    activate(app, id);
    Ok(())
}

#[tauri::command(async)]
pub fn tabs(handle: AppHandle, app: State<App>) -> Res<Value> {
    begin(&handle);
    let mut tabs = lock(&app.tabs);
    if tabs.order.is_empty() {
        tabs.push(Session::blank()?);
    }
    Ok(tabs.list())
}

#[tauri::command]
pub fn new_tab(app: State<App>) -> Res<u32> {
    Ok(lock(&app.tabs).push(Session::blank()?))
}

#[tauri::command]
pub fn select_tab(app: State<App>, tab: u32) {
    lock(&app.tabs).active = tab;
}

#[tauri::command]
pub fn close_tab(app: State<App>, tab: u32) -> Value {
    let mut tabs = lock(&app.tabs);
    tabs.close(tab);
    tabs.list()
}

#[tauri::command]
pub fn move_tab(app: State<App>, tab: u32, to: usize) -> Value {
    let mut tabs = lock(&app.tabs);
    tabs.move_tab(tab, to);
    tabs.list()
}

/// The user keeps what was recovered. It stays unsaved until they save it.
#[tauri::command]
pub fn keep_recovered(app: State<App>, tab: u32) -> Res<Value> {
    with(&app, tab, |s| {
        s.recovered = false;
        Ok(s.info())
    })
}

/// Goes back to the file on disk, or to an empty workbook if there is none.
#[tauri::command(async)]
pub fn discard_recovered(handle: AppHandle, app: State<App>, tab: u32) -> Res<()> {
    let id = lock(&app.tabs).discard(tab)?;
    activate(&handle, id);
    Ok(())
}

#[tauri::command]
pub fn charts(app: State<App>, tab: u32) -> Res<Value> {
    with(&app, tab, |s| Ok(s.charts.clone()))
}

#[tauri::command]
pub fn set_charts(handle: AppHandle, app: State<App>, tab: u32, charts: Value) -> Res<()> {
    let path = with(&app, tab, |s| {
        s.charts = charts.clone();
        Ok(s.path.clone())
    })?;
    match path {
        Some(path) => store_charts(&handle, &path, &charts),
        None => Ok(()),
    }
}

#[tauri::command]
pub fn print(window: tauri::WebviewWindow) -> Res<()> {
    window.print().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_editing(app: State<App>, tab: u32, editing: bool) {
    if let Some(s) = lock(&app.tabs).sessions.get_mut(&tab) {
        s.editing = editing;
    }
}

#[tauri::command]
pub fn info(tab: u32, app: State<App>) -> Res<Value> {
    with(&app, tab, |s| Ok(s.info()))
}

#[tauri::command]
pub fn cells(tab: u32, app: State<App>, range: Range) -> Res<Value> {
    with(&app, tab, |s| Ok(json!(s.doc.cells(range)?)))
}

#[tauri::command]
pub fn layout(tab: u32, app: State<App>, sheet: u32) -> Res<Value> {
    with(&app, tab, |s| s.layout(sheet))
}

#[tauri::command]
pub fn choices(tab: u32, app: State<App>, sheet: u32, r: i32, c: i32) -> Res<Value> {
    with(&app, tab, |s| s.doc.choice_list(sheet, r, c))
}

#[tauri::command]
pub fn list_preview(tab: u32, app: State<App>, sheet: u32, text: String) -> Res<Vec<String>> {
    with(&app, tab, |s| s.doc.list_preview(sheet, &text))
}

/// Read here because a web page asking for the clipboard makes macOS show a prompt.
#[tauri::command]
pub fn clipboard_text() -> Res<String> {
    let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    match clipboard.get_text() {
        Err(arboard::Error::ContentNotAvailable) => Ok(String::new()),
        other => other.map_err(|e| e.to_string()),
    }
}

#[tauri::command]
pub fn content(tab: u32, app: State<App>, sheet: u32, r: i32, c: i32) -> Res<String> {
    with(&app, tab, |s| s.doc.content(sheet, r, c))
}

#[tauri::command]
pub fn stats(tab: u32, app: State<App>, range: Range) -> Res<Value> {
    with(&app, tab, |s| s.doc.stats(range))
}

#[tauri::command]
pub fn region(tab: u32, app: State<App>, sheet: u32, r: i32, c: i32) -> Res<(i32, i32, i32, i32)> {
    with(&app, tab, |s| s.doc.region(sheet, r, c))
}

#[tauri::command(async)]
pub fn chart_tables(tab: u32, app: State<App>) -> Res<Vec<query::Table>> {
    with(&app, tab, |s| query::tables(&s.doc))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Chart {
    tables: Vec<(Range, String)>,
    /// A column, or nothing to group by table.
    group_by: Option<String>,
    period: Option<String>,
    op: String,
    column: Option<String>,
}

/// One row per group for a chart. Rows hidden by a filter are left out.
#[tauri::command(async)]
pub fn chart_data(tab: u32, app: State<App>, chart: Chart) -> Res<Value> {
    with(&app, tab, |s| chart_rows(&s.doc, chart))
}

fn chart_rows(doc: &Doc, chart: Chart) -> Res<Value> {
    let group = chart.group_by.unwrap_or(query::TABLE_NAME.into());
    let label = match &chart.column {
        Some(name) => format!("{}({name})", chart.op),
        None => "count".into(),
    };
    let sources: Vec<query::Source> = chart
        .tables
        .into_iter()
        .map(|(range, name)| query::Source { range, name })
        .collect();
    let found = query::aggregate(
        doc,
        &sources,
        &query::Query {
            group_by: vec![group.clone()],
            measures: vec![query::Measure {
                op: chart.op,
                column: chart.column,
            }],
            conditions: Vec::new(),
            limit: 5_000,
            period: chart.period,
            visible_only: true,
        },
    )?;
    let rows: Vec<Value> = found["result"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|row| json!({ "label": row[&group], "value": row[&label] }))
        .collect();
    let hidden = sources
        .iter()
        .any(|s| doc.has_hidden(s.range.sheet, s.range.r0, s.range.r1));
    Ok(json!({
        "rows": rows,
        "groups": found["groups"],
        "matched": found["rowsMatched"],
        "skipped": found["nonNumericCellsSkipped"][&label].as_u64().unwrap_or(0),
        "hidden": hidden,
    }))
}

/// Puts a summary on a new sheet and returns the sheet's name.
#[tauri::command(async)]
pub fn add_summary(tab: u32, app: State<App>, rows: Vec<Vec<Value>>, figure: Option<(String, String)>) -> Res<String> {
    with(&app, tab, |s| summary_with(&mut s.doc, rows, figure))
}

/// A sheet of numbers, with a chart of them beside it if one is asked for. One step to undo.
fn summary_with(doc: &mut Doc, rows: Vec<Vec<Value>>, figure: Option<(String, String)>) -> Res<String> {
    let (mark, last) = (doc.mark(), rows.len() as i32);
    let name = summary_sheet(doc, rows)?;
    if let Some((kind, title)) = figure {
        let sheet = doc.sheets().len() as u32 - 1;
        if let Err(e) = doc.add_figure(sheet, 2, 4, &kind, &title, Range { sheet, r0: 1, c0: 1, r1: last, c1: 2 }) {
            doc.back_to(mark)?;
            return Err(e);
        }
        doc.join(mark);
    }
    Ok(name)
}

fn summary_sheet(doc: &mut Doc, rows: Vec<Vec<Value>>) -> Res<String> {
    let taken: Vec<String> = doc
        .sheets()
        .into_iter()
        .map(|k| k.name.to_lowercase())
        .collect();
    let name = std::iter::once("Summary".to_string())
        .chain((2..).map(|n| format!("Summary {n}")))
        .find(|n| !taken.contains(&n.to_lowercase()))
        .unwrap_or_default();
    let rows: Vec<Vec<String>> = rows
        .into_iter()
        .map(|row| {
            row.into_iter()
                .map(|value| match value {
                    // Kept as text, so "2026-01" does not turn into a date.
                    Value::String(text)
                        if text.starts_with(['=', '+', '-', '@', '\''])
                            || text.contains(|ch: char| ch.is_ascii_digit())
                            || matches!(text.to_lowercase().as_str(), "true" | "false") =>
                    {
                        format!("'{text}")
                    }
                    Value::String(text) => text,
                    Value::Number(n) => n.to_string(),
                    _ => String::new(),
                })
                .collect()
        })
        .collect();
    doc.add_table(&name, &rows)?;
    Ok(name)
}

fn png(data: &str) -> Res<Vec<u8>> {
    use base64::Engine;
    let body = data
        .strip_prefix("data:image/png;base64,")
        .ok_or("That is not a PNG image.")?;
    base64::engine::general_purpose::STANDARD
        .decode(body)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn copy_image(data: String) -> Res<()> {
    let bytes = png(&data)?;
    let image = tauri::image::Image::from_bytes(&bytes).map_err(|e| e.to_string())?;
    arboard::Clipboard::new()
        .and_then(|mut c| {
            c.set_image(arboard::ImageData {
                width: image.width() as usize,
                height: image.height() as usize,
                bytes: image.rgba().into(),
            })
        })
        .map_err(|e| format!("Clipboard: {e}"))
}

#[tauri::command]
pub fn copy_text(text: String) -> Res<()> {
    arboard::Clipboard::new()
        .and_then(|mut c| c.set_text(text))
        .map_err(|e| format!("Clipboard: {e}"))
}

#[tauri::command(async)]
pub fn save_image(path: PathBuf, data: String) -> Res<()> {
    files::write_atomic(&path, &png(&data)?)
}

#[tauri::command]
pub fn filter_values(
    tab: u32,
    app: State<App>,
    sheet: u32,
    col: i32,
) -> Res<Vec<crate::filter::FilterValue>> {
    with(&app, tab, |s| s.doc.filter_values(sheet, col))
}

#[tauri::command(async)]
pub fn find_all(tab: u32, app: State<App>, query: String, sheet: Option<u32>) -> Res<Matches> {
    with(&app, tab, |s| s.doc.find_all(&query, sheet))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Replacement {
    query: String,
    with: String,
    sheet: Option<u32>,
    cell: Option<(u32, i32, i32)>,
}

#[tauri::command(async)]
pub fn replace(tab: u32, app: State<App>, replacement: Replacement) -> Res<Value> {
    with(&app, tab, |s| {
        let k = replacement;
        let changed = s.doc.replace(&k.query, &k.with, k.sheet, k.cell)?;
        Ok(json!({ "changed": changed, "info": s.info() }))
    })
}

#[tauri::command]
pub fn edge(
    tab: u32,
    app: State<App>,
    sheet: u32,
    r: i32,
    c: i32,
    dr: i32,
    dc: i32,
) -> Res<(i32, i32)> {
    with(&app, tab, |s| s.doc.edge(sheet, r, c, dr, dc))
}

#[tauri::command]
pub fn place(tab: u32, app: State<App>, sheet: u32, text: String) -> Res<Range> {
    with(&app, tab, |s| s.doc.place(sheet, &text))
}

#[tauri::command]
pub fn auto_sum(tab: u32, app: State<App>, range: Range, op: String) -> Res<Vec<(u32, i32, i32, String)>> {
    with(&app, tab, |s| s.doc.auto_sum(range, &op))
}

#[tauri::command(async)]
pub fn column_summary(tab: u32, app: State<App>, sheet: u32, r: i32, c: i32) -> Res<Value> {
    with(&app, tab, |s| s.doc.column_summary(sheet, r, c))
}

#[tauri::command(async)]
pub fn convertible(tab: u32, app: State<App>, sheet: u32) -> Res<Vec<Value>> {
    with(&app, tab, |s| s.doc.convertible(sheet))
}

#[tauri::command(async)]
pub fn conversion(tab: u32, app: State<App>, range: Range, order: Option<String>) -> Res<Value> {
    with(&app, tab, |s| {
        Ok(s.doc.conversion(range, order.as_deref())?.view())
    })
}

#[tauri::command]
pub fn rules(tab: u32, app: State<App>, sheet: u32) -> Res<Value> {
    with(&app, tab, |s| s.doc.rules(sheet))
}

#[tauri::command]
pub fn copy(tab: u32, app: State<App>, range: Range, cut: bool) -> Res<()> {
    copy_text(with(&app, tab, |s| s.doc.copy(range, cut))?)
}

#[tauri::command(async)]
pub fn edit(tab: u32, app: State<App>, edit: Edit) -> Res<Value> {
    with(&app, tab, |s| {
        s.doc.apply(edit)?;
        Ok(s.info())
    })
}

/// Types into a cell, or says why a rule on it does not allow that.
#[tauri::command(async)]
pub fn try_input(tab: u32, app: State<App>, sheet: u32, r: i32, c: i32, value: String) -> Res<Value> {
    with(&app, tab, |s| {
        let refused = s.doc.try_input(sheet, r, c, &value)?;
        Ok(json!({ "refused": refused, "info": s.info() }))
    })
}

#[tauri::command]
pub fn check_at(tab: u32, app: State<App>, sheet: u32, r: i32, c: i32) -> Res<Value> {
    with(&app, tab, |s| Ok(s.doc.check_at(sheet, r, c)))
}

#[tauri::command(async)]
pub fn completions(tab: u32, app: State<App>, sheet: u32, r: i32, c: i32, typed: String) -> Res<Vec<String>> {
    with(&app, tab, |s| s.doc.completions(sheet, r, c, &typed))
}

#[tauri::command]
pub fn names(tab: u32, app: State<App>) -> Res<Vec<Value>> {
    with(&app, tab, |s| Ok(s.doc.names()))
}

#[tauri::command(async)]
pub fn pivot_source(tab: u32, app: State<App>, sheet: u32, r: i32, c: i32) -> Res<Value> {
    with(&app, tab, |s| Ok(json!(s.doc.pivot_source(sheet, r, c)?)))
}

#[tauri::command(async)]
pub fn pivot_values(tab: u32, app: State<App>, range: Range, name: String) -> Res<Value> {
    with(&app, tab, |s| s.doc.pivot_values(range, &name))
}

#[tauri::command(async)]
pub fn pivot_stale(tab: u32, app: State<App>, sheet: u32) -> Res<bool> {
    with(&app, tab, |s| s.doc.pivot_stale(sheet))
}

/// Opens a link from a cell in the browser or the mail app. Nothing else is ever opened.
#[tauri::command]
pub fn open_link(handle: AppHandle, to: String) -> Res<()> {
    use tauri_plugin_opener::OpenerExt;
    let to = crate::adds::web(&to)?;
    handle.opener().open_url(to, None::<&str>).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn open(tab: u32, app: AppHandle, path: PathBuf) -> Res<()> {
    open_path(&app, Some(tab), &path)
}

#[tauri::command(async)]
pub fn save(
    tab: u32,
    handle: AppHandle,
    app: State<App>,
    path: Option<PathBuf>,
    sheet: u32,
    replace: bool,
) -> Res<Value> {
    let result = lock(&app.tabs).save_file(tab, path, sheet, replace)?;
    if result["status"] == "saved" {
        if let Some(path) = result["info"]["path"].as_str() {
            remember(&handle, Path::new(path));
            let charts = with(&app, tab, |s| Ok(s.charts.clone()))?;
            store_charts(&handle, Path::new(path), &charts)?;
        }
    }
    Ok(result)
}

#[tauri::command]
pub fn recent(app: AppHandle) -> Vec<PathBuf> {
    settings(&app)
        .recent
        .into_iter()
        .filter(|p| p.exists())
        .collect()
}

#[tauri::command(async)]
pub fn quick_files(app: AppHandle, state: State<App>) -> Vec<quick::Found> {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return Vec::new();
    };
    let recent = settings(&app).recent;
    let open: Vec<PathBuf> = lock(&state.tabs)
        .sessions
        .values()
        .filter_map(|s| s.path.clone())
        .collect();
    let mut roots: Vec<PathBuf> = open
        .iter()
        .chain(&recent)
        .filter_map(|p| p.parent().map(Path::to_path_buf))
        .chain(["Downloads", "Desktop", "Documents"].map(|d| home.join(d)))
        .chain(onedrive_folder())
        .collect();
    roots.sort();
    roots.dedup();
    quick::collect(&recent, &roots, &home)
}

#[tauri::command(async)]
pub fn search_files(query: String) -> Vec<quick::Found> {
    match std::env::var_os("HOME") {
        Some(home) => quick::search(&query, Path::new(&home)),
        None => Vec::new(),
    }
}

#[tauri::command(async)]
pub fn open_external(app: AppHandle, path: PathBuf) -> Res<()> {
    if !path.is_file() {
        return Err(format!("{} is no longer there.", path.display()));
    }
    app.opener()
        .open_path(path.to_string_lossy(), None::<&str>)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn onedrive_folder() -> Option<PathBuf> {
    let base = PathBuf::from(std::env::var_os("HOME")?).join("Library/CloudStorage");
    fs::read_dir(base)
        .ok()?
        .flatten()
        .find(|e| e.file_name().to_string_lossy().starts_with("OneDrive"))
        .map(|e| e.path())
}

async fn cloud<T: Send + 'static>(
    app: AppHandle,
    f: impl FnOnce(&AppHandle, &mut Client, &str) -> Res<T> + Send + 'static,
) -> Res<T> {
    tauri::async_runtime::spawn_blocking(move || {
        let id = settings(&app).client_id;
        if id.is_empty() {
            return Err("Add your Microsoft app client ID first.".into());
        }
        let state = app.state::<Cloud>();
        let mut client = lock(&state.0);
        f(&app, &mut client, &id)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command(async)]
pub fn onedrive_status(app: AppHandle) -> Value {
    let id = settings(&app).client_id;
    let signed_in = !id.is_empty()
        && app
            .state::<Cloud>()
            .0
            .try_lock()
            .map(|c| c.signed_in())
            .unwrap_or(false);
    json!({ "clientId": id, "signedIn": signed_in, "folder": onedrive_folder() })
}

#[tauri::command(async)]
pub fn onedrive_set_client(app: AppHandle, client_id: String) -> Res<()> {
    let client_id = client_id.trim().to_string();
    let valid =
        client_id.len() == 36 && client_id.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
    if !client_id.is_empty() && !valid {
        return Err("A client ID looks like 00000000-0000-0000-0000-000000000000.".into());
    }
    let mut s = settings(&app);
    s.client_id = client_id;
    store_settings(&app, &s)
}

#[tauri::command]
pub async fn onedrive_sign_in(app: AppHandle) -> Res<()> {
    cloud(app, |app, client, id| {
        client.sign_in(id, |url| {
            app.opener()
                .open_url(url, None::<&str>)
                .map_err(|e| e.to_string())
        })
    })
    .await
}

#[tauri::command]
pub async fn onedrive_sign_out(app: AppHandle) -> Res<()> {
    cloud(app, |_, client, _| client.sign_out()).await
}

#[tauri::command]
pub async fn onedrive_list(app: AppHandle, folder: Option<String>) -> Res<Vec<Item>> {
    cloud(app, move |_, client, id| client.list(id, folder.as_deref())).await
}

#[tauri::command]
pub async fn onedrive_open(tab: u32, app: AppHandle, item: String) -> Res<()> {
    cloud(app, move |app, client, id| {
        let (meta, bytes) = client.download(id, &item)?;
        let loaded = files::open_bytes(&meta.name, &bytes)?;
        let remote = Remote {
            id: meta.id,
            etag: meta.etag,
        };
        present(
            app,
            Some(tab),
            Session::from(loaded, meta.name, None, Some(remote)),
        );
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn onedrive_save(
    tab: u32,
    app: AppHandle,
    folder: Option<String>,
    name: Option<String>,
    sheet: u32,
    replace: bool,
) -> Res<Value> {
    cloud(app, move |app, client, id| {
        let state = app.state::<App>();
        let (bytes, name, existing, revision, export, kept) = {
            let mut tabs = lock(&state.tabs);
            let s = tabs.sessions.get_mut(&tab).ok_or("No document")?;
            let existing = match (&name, &s.remote) {
                (None, Some(r)) => Some((r.id.clone(), r.etag.clone())),
                _ => None,
            };
            if existing.is_some() && !s.keeps() && !s.save_in_place && !replace {
                return Ok(json!({ "status": "lossy", "info": s.info() }));
            }
            let name = name.clone().unwrap_or_else(|| s.name.clone());
            let (bytes, kept) = s.render(&name, sheet)?;
            if existing.is_some() && !kept && !s.save_in_place && !replace {
                return Ok(json!({ "status": "lossy", "reason": s.refused, "info": s.info() }));
            }
            let export = s.is_export(&name);
            (bytes, name, existing, s.doc.revision, export, kept)
        };
        let target = match &existing {
            Some((id, etag)) => Target::Existing { id, etag },
            None => Target::New {
                folder: folder.as_deref(),
                name: &name,
            },
        };
        let item = client.upload(id, target, &bytes)?;
        let mut tabs = lock(&state.tabs);
        let s = tabs.sessions.get_mut(&tab).ok_or("No document")?;
        if export {
            return Ok(json!({ "status": "exported", "info": s.info() }));
        }
        s.remote = Some(Remote {
            id: item.id,
            etag: item.etag,
        });
        s.path = None;
        s.saved(item.name, revision, kept);
        Ok(json!({ "status": "saved", "info": s.info() }))
    })
    .await
}

#[cfg(test)]
#[path = "tabs_tests.rs"]
mod tabs_tests;
