//! Earlier versions of the user's files: a private copy of what was on disk, made before Layers
//! writes over it. Kept on this Mac only, and never too many.
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::doc::Res;
use crate::files::{extension, write_atomic};

/// For one file, and for all of them together.
const MOST: usize = 30;
const ROOM: u64 = 500 * 1024 * 1024;
/// Saving by itself keeps a version this often at most, or a busy hour would push out last week.
pub const APART: u64 = 10 * 60 * 1000;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Version {
    pub id: String,
    /// When it was replaced, in milliseconds since 1970.
    pub when: u64,
    pub size: u64,
}

pub struct Versions {
    dir: PathBuf,
}

impl Versions {
    pub fn at(dir: PathBuf) -> Versions {
        Versions { dir }
    }

    fn folder(&self, file: &Path) -> PathBuf {
        let name = Sha256::digest(file.to_string_lossy().as_bytes());
        self.dir.join(name.iter().take(16).map(|b| format!("{b:02x}")).collect::<String>())
    }

    /// Newest first.
    pub fn list(&self, file: &Path) -> Vec<Version> {
        let mut all: Vec<Version> = fs::read_dir(self.folder(file))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let id = e.file_name().to_string_lossy().into_owned();
                let when = Path::new(&id).file_stem()?.to_str()?.parse().ok()?;
                Some(Version { id, when, size: e.metadata().ok()?.len() })
            })
            .collect();
        all.sort_by_key(|v| std::cmp::Reverse(v.when));
        all
    }

    /// Keeps what is in `file` now. Nothing is kept twice.
    pub fn keep(&self, file: &Path) -> Res<()> {
        let bytes = fs::read(file).map_err(|e| e.to_string())?;
        let folder = self.folder(file);
        let all = self.list(file);
        if let Some(last) = all.first() {
            if last.size == bytes.len() as u64 && fs::read(folder.join(&last.id)).is_ok_and(|b| b == bytes) {
                return Ok(());
            }
        }
        crate::recovery::private_dir(&self.dir).map_err(|e| e.to_string())?;
        crate::recovery::private_dir(&folder).map_err(|e| e.to_string())?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        let when = all.first().map_or(now, |v| now.max(v.when + 1));
        write_atomic(&folder.join(format!("{when}.{}", extension(&file.to_string_lossy()))), &bytes)?;
        self.tidy(&folder, file);
        Ok(())
    }

    /// Lets the oldest go. The one just made always stays.
    fn tidy(&self, folder: &Path, file: &Path) {
        for old in self.list(file).iter().skip(MOST) {
            let _ = fs::remove_file(folder.join(&old.id));
        }
        let mut all: Vec<(u64, u64, PathBuf)> = fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .flat_map(|d| fs::read_dir(d.path()).into_iter().flatten().flatten())
            .filter_map(|e| {
                let path = e.path();
                Some((path.file_stem()?.to_str()?.parse().ok()?, e.metadata().ok()?.len(), path))
            })
            .collect();
        all.sort_by_key(|v| std::cmp::Reverse(v.0));
        let mut used = 0;
        for (i, (_, size, path)) in all.iter().enumerate() {
            used += size;
            if i > 0 && used > ROOM {
                let _ = fs::remove_file(path);
            }
        }
    }

    pub fn read(&self, file: &Path, id: &str) -> Res<(u64, Vec<u8>)> {
        let known = self.list(file).into_iter().find(|v| v.id == id).ok_or("That version is no longer kept.")?;
        Ok((known.when, fs::read(self.folder(file).join(known.id)).map_err(|e| e.to_string())?))
    }
}
