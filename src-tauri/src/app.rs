use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_opener::OpenerExt;

use crate::doc::{Doc, Edit, Range, Res};
use crate::files::{self, Loaded};
use crate::onedrive::{Client, Endpoints, Item, Keychain, Target};
use crate::quick;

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
        }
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
            "warnings": self.warnings,
            "saveInPlace": self.save_in_place,
        })
    }

    fn saved(&mut self, name: String, revision: u64) {
        self.name = name;
        self.doc.saved_revision = revision;
        self.warnings.clear();
        self.save_in_place = true;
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
        if !s.save_in_place && (same || !chosen) && !replace {
            return Ok(json!({ "status": "lossy" }));
        }
        let s = self.sessions.get_mut(&tab).ok_or("That tab is closed.")?;
        let revision = s.doc.revision;
        let bytes = files::to_bytes(&s.doc, &name, sheet)?;
        files::write_atomic(&target, &bytes)?;
        if s.is_export(&name) {
            return Ok(json!({ "status": "exported", "info": s.info() }));
        }
        let path = fs::canonicalize(&target).map_err(|e| e.to_string())?;
        s.stamp = stamp(&path);
        s.path = Some(path);
        s.remote = None;
        s.saved(name, revision);
        Ok(json!({ "status": "saved", "info": s.info() }))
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
    }
    activate(app, id);
    Ok(())
}

#[tauri::command]
pub fn tabs(app: State<App>) -> Res<Value> {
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
pub fn info(tab: u32, app: State<App>) -> Res<Value> {
    with(&app, tab, |s| Ok(s.info()))
}

#[tauri::command]
pub fn cells(tab: u32, app: State<App>, range: Range) -> Res<Value> {
    with(&app, tab, |s| Ok(json!(s.doc.cells(range)?)))
}

#[tauri::command]
pub fn layout(tab: u32, app: State<App>, sheet: u32) -> Res<Value> {
    with(&app, tab, |s| s.doc.layout(sheet))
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

#[tauri::command]
pub fn filter_values(
    tab: u32,
    app: State<App>,
    sheet: u32,
    col: i32,
) -> Res<Vec<crate::filter::FilterValue>> {
    with(&app, tab, |s| s.doc.filter_values(sheet, col))
}

#[tauri::command]
pub fn find(
    tab: u32,
    app: State<App>,
    sheet: u32,
    query: String,
    after: (i32, i32),
) -> Res<Option<(i32, i32)>> {
    with(&app, tab, |s| s.doc.find(sheet, &query, after))
}

#[tauri::command]
pub fn copy(tab: u32, app: State<App>, range: Range, cut: bool) -> Res<()> {
    let text = with(&app, tab, |s| s.doc.copy(range, cut))?;
    arboard::Clipboard::new()
        .and_then(|mut c| c.set_text(text))
        .map_err(|e| format!("Clipboard: {e}"))
}

#[tauri::command(async)]
pub fn edit(tab: u32, app: State<App>, edit: Edit) -> Res<Value> {
    with(&app, tab, |s| {
        s.doc.apply(edit)?;
        Ok(s.info())
    })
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
        let (bytes, name, existing, revision, export) = {
            let tabs = lock(&state.tabs);
            let s = tabs.sessions.get(&tab).ok_or("No document")?;
            let existing = match (&name, &s.remote) {
                (None, Some(r)) => Some((r.id.clone(), r.etag.clone())),
                _ => None,
            };
            if existing.is_some() && !s.save_in_place && !replace {
                return Ok(json!({ "status": "lossy" }));
            }
            let name = name.clone().unwrap_or_else(|| s.name.clone());
            let bytes = files::to_bytes(&s.doc, &name, sheet)?;
            let export = s.is_export(&name);
            (bytes, name, existing, s.doc.revision, export)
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
        s.saved(item.name, revision);
        Ok(json!({ "status": "saved", "info": s.info() }))
    })
    .await
}

#[cfg(test)]
#[path = "tabs_tests.rs"]
mod tabs_tests;
