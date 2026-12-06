// Copyright (c) Vitaly Golik (mjojo)

//! Where the explorer reads folders from: the real disk or a fake one for tests.

use hey_widgets::Date;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// One item of a folder.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// File or folder name.
    pub name: String,
    /// It is a folder.
    pub dir: bool,
    /// Size in bytes (0 for folders).
    pub size: u64,
    /// Day of the last change, if known.
    pub modified: Option<Date>,
}

impl Entry {
    /// A file of `size` bytes changed on `modified`.
    pub fn file(name: &str, size: u64, modified: Date) -> Self {
        Entry { name: name.into(), dir: false, size, modified: Some(modified) }
    }

    /// A folder.
    pub fn folder(name: &str) -> Self {
        Entry { name: name.into(), dir: true, size: 0, modified: None }
    }

    /// Hidden by convention: the name starts with a dot.
    pub fn hidden(&self) -> bool {
        self.name.starts_with('.')
    }
}

/// Lists folders.
pub trait Fs: Send + Sync {
    /// The items of `dir`, in no particular order.
    fn list(&self, dir: &Path) -> Result<Vec<Entry>, String>;
}

/// The computer's own disk.
pub struct RealFs;

impl Fs for RealFs {
    fn list(&self, dir: &Path) -> Result<Vec<Entry>, String> {
        let rd = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let mut out = Vec::new();
        for item in rd.flatten() {
            let Ok(meta) = item.metadata() else { continue };
            let modified = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| Date::from_days_since_epoch((d.as_secs() / 86_400) as i64));
            out.push(Entry {
                name: item.file_name().to_string_lossy().into_owned(),
                dir: meta.is_dir(),
                size: if meta.is_dir() { 0 } else { meta.len() },
                modified,
            });
        }
        Ok(out)
    }
}

/// Folders kept in memory.
#[derive(Default)]
pub struct FakeFs {
    dirs: HashMap<PathBuf, Vec<Entry>>,
}

impl FakeFs {
    /// Adds `dir` with `entries`; folders among them can be added later or stay empty.
    pub fn dir(mut self, dir: impl Into<PathBuf>, entries: Vec<Entry>) -> Self {
        self.dirs.insert(dir.into(), entries);
        self
    }
}

impl Fs for FakeFs {
    fn list(&self, dir: &Path) -> Result<Vec<Entry>, String> {
        match self.dirs.get(dir) {
            Some(e) => Ok(e.clone()),
            None => {
                let known = dir
                    .parent()
                    .and_then(|p| self.dirs.get(p))
                    .is_some_and(|e| e.iter().any(|e| e.dir && dir.file_name().is_some_and(|n| n == e.name.as_str())));
                if known {
                    Ok(Vec::new())
                } else {
                    Err(format!("{}: not found", dir.display()))
                }
            }
        }
    }
}
