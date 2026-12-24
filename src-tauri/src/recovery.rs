//! Private copies of unsaved work, and the tabs to open next time. The user's own files are never
//! written here.
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::doc::{Doc, Op, Res};
use crate::files::write_atomic;

/// Held for as long as the app runs, so a second one does not take over the first one's copies.
static LOCK: OnceLock<File> = OnceLock::new();

/// Everything about a tab besides its cells.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Head {
    pub name: String,
    pub path: Option<PathBuf>,
    pub remote: Option<(String, String)>,
    pub stamp: Option<(std::time::Duration, u64)>,
    pub warnings: Vec<String>,
    pub save_in_place: bool,
    pub log: Vec<Op>,
    pub charts: Value,
    /// The file as it was opened is kept next to this copy.
    pub original: bool,
    /// Came back after a crash, and the user has not said yet whether to keep it.
    #[serde(default)]
    pub rescued: bool,
    /// Nothing was unsaved; the copy only stands in for a file that is not on this Mac.
    #[serde(default)]
    pub clean: bool,
    /// What the sheets hold besides their cells. Copies from before 0.4 have none.
    #[serde(default)]
    pub extra: Option<Vec<crate::extras::Extra>>,
}

/// One tab to open next time.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub path: Option<PathBuf>,
    pub copy: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Last {
    pub tabs: Vec<Entry>,
    pub active: usize,
    /// Layers was restarted on purpose, so what comes back is not a rescue.
    #[serde(default)]
    pub restart: bool,
}

pub struct Store {
    dir: PathBuf,
    /// Told apart from copies an earlier run left.
    run: String,
}

/// Lets the next Layers take over while this one ends.
pub fn release() {
    if let Some(lock) = LOCK.get() {
        let _ = lock.unlock();
    }
}

impl Store {
    /// Nothing if another Layers is using this folder.
    pub fn open(dir: PathBuf) -> Option<Store> {
        private_dir(&dir).ok()?;
        let lock = File::create(dir.join("lock")).ok()?;
        lock.try_lock().ok()?;
        let _ = LOCK.set(lock);
        Some(Store::at(dir))
    }

    pub(crate) fn at(dir: PathBuf) -> Store {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        Store {
            dir,
            run: format!("{}-{now}", std::process::id()),
        }
    }

    pub fn file(&self, tab: u32) -> String {
        format!("{}-{tab}.copy", self.run)
    }

    fn base(&self, copy: &str) -> PathBuf {
        self.dir.join(copy).with_extension("base")
    }

    pub fn write(
        &self,
        tab: u32,
        head: &Head,
        model: &[u8],
        original: Option<&Vec<u8>>,
    ) -> Res<()> {
        let copy = self.file(tab);
        let base = self.base(&copy);
        match original {
            // The tab may have gone on to another file since.
            Some(bytes) if fs::metadata(&base).map_or(0, |m| m.len()) != bytes.len() as u64 => {
                write_atomic(&base, bytes)?;
            }
            Some(_) => {}
            None => {
                let _ = fs::remove_file(&base);
            }
        }
        let head = serde_json::to_vec(head).map_err(|e| e.to_string())?;
        let mut out = (head.len() as u64).to_le_bytes().to_vec();
        out.extend(head);
        out.extend(model);
        write_atomic(&self.dir.join(copy), &out)
    }

    pub fn read(&self, copy: &str) -> Res<(Head, Doc, Option<Vec<u8>>)> {
        let bytes = fs::read(self.dir.join(copy)).map_err(|e| e.to_string())?;
        let damaged = || "The recovery copy is damaged.".to_string();
        let (size, rest) = bytes.split_at_checked(8).ok_or_else(damaged)?;
        let size = u64::from_le_bytes(size.try_into().map_err(|_| damaged())?) as usize;
        let (head, model) = rest.split_at_checked(size).ok_or_else(damaged)?;
        let head: Head = serde_json::from_slice(head).map_err(|_| damaged())?;
        let doc = Doc::restore(model, head.log.clone())?;
        let original = head
            .original
            .then(|| fs::read(self.base(copy)))
            .transpose()
            .map_err(|e| e.to_string())?;
        Ok((head, doc, original))
    }

    pub fn remove(&self, copy: &str) {
        let _ = fs::remove_file(self.dir.join(copy));
        let _ = fs::remove_file(self.base(copy));
    }

    /// Copies an earlier run left behind, oldest first.
    pub fn orphans(&self) -> Vec<String> {
        let mut found: Vec<String> = fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".copy") && !n.starts_with(&self.run))
            .collect();
        found.sort();
        found
    }

    pub fn last(&self) -> Last {
        fs::read(self.dir.join("last.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn set_last(&self, last: &Last) -> Res<()> {
        let bytes = serde_json::to_vec(last).map_err(|e| e.to_string())?;
        write_atomic(&self.dir.join("last.json"), &bytes)
    }
}

/// Only this user can read the copies.
pub(crate) fn private_dir(dir: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::create_dir_all(dir)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
}
