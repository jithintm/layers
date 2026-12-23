//! Newer versions: one that was put on this Mac while Trellis ran, or one published on GitHub.
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, State};
use tauri_plugin_updater::{Error, UpdaterExt};

use crate::doc::Res;

/// Tells one copy of the program from another: device, file, changed at, size.
type Stamp = (u64, u64, i64, u64);

fn stamp() -> Option<Stamp> {
    let file = fs::metadata(std::env::current_exe().ok()?).ok()?;
    Some((file.dev(), file.ino(), file.mtime(), file.len()))
}

/// The program as it was at launch, and as it was at the last look.
pub struct Installed(Option<Stamp>, Mutex<Option<Stamp>>);

impl Default for Installed {
    fn default() -> Self {
        let now = stamp();
        Installed(now, Mutex::new(now))
    }
}

/// Whether another version now sits where this one was started from.
/// It has to look the same twice, so one that is still being copied does not count.
fn replaced(first: Option<Stamp>, before: Option<Stamp>, now: Option<Stamp>) -> bool {
    first.is_some() && now.is_some() && now != first && now == before
}

#[tauri::command]
pub fn update_installed(installed: State<Installed>) -> bool {
    let now = stamp();
    let mut last = installed.1.lock().unwrap_or_else(|e| e.into_inner());
    let before = std::mem::replace(&mut *last, now);
    replaced(installed.0, before, now)
}

#[derive(Serialize)]
pub struct Found {
    current: String,
    /// Nothing when this is the newest.
    newer: Option<String>,
}

fn said(e: Error) -> String {
    match e {
        Error::ReleaseNotFound => "No update was found on GitHub.".into(),
        Error::Reqwest(_) | Error::Network(_) => "Could not reach GitHub.".into(),
        e => format!("The update could not be installed ({e})."),
    }
}

async fn newest(app: &AppHandle, seconds: u64) -> Res<Option<tauri_plugin_updater::Update>> {
    let updater = app
        .updater_builder()
        .timeout(Duration::from_secs(seconds))
        .build()
        .map_err(said)?;
    updater.check().await.map_err(said)
}

/// Asks GitHub for the newest release. Nothing about the user or their files is sent.
#[tauri::command]
pub async fn check_update(app: AppHandle) -> Res<Found> {
    let newer = newest(&app, 20).await?.map(|u| u.version);
    Ok(Found {
        current: app.package_info().version.to_string(),
        newer,
    })
}

/// Downloads the newest release and puts it in place of this one, which keeps running until it is
/// restarted. Only a file signed with the release key is accepted.
#[tauri::command]
pub async fn install_update(app: AppHandle) -> Res<()> {
    let update = newest(&app, 600).await?.ok_or("This is the newest version.")?;
    update
        .download_and_install(|_, _| {}, || {})
        .await
        .map_err(said)
}

pub fn bundle() -> Option<PathBuf> {
    let program = std::env::current_exe().ok()?;
    let app = program.ancestors().nth(3)?;
    (app.extension()? == "app").then(|| app.to_path_buf())
}

/// Opens the version now in place. This one must be about to end.
pub fn reopen() {
    let opened = match bundle() {
        Some(app) => std::process::Command::new("/usr/bin/open").arg("-n").arg(app).status().map(|_| ()),
        None => std::env::current_exe().and_then(|p| std::process::Command::new(p).spawn()).map(|_| ()),
    };
    if let Err(e) = opened {
        eprintln!("Could not reopen Trellis: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::replaced;

    #[test]
    fn a_new_version_counts_once_it_has_settled() {
        let (old, half, new) = (Some((1, 1, 5, 90)), Some((1, 2, 6, 40)), Some((1, 2, 6, 95)));
        assert!(!replaced(old, old, old));
        assert!(!replaced(old, old, None), "being swapped");
        assert!(!replaced(old, None, half));
        assert!(!replaced(old, half, new), "still being copied");
        assert!(replaced(old, new, new));
        assert!(!replaced(None, new, new));
    }
}
