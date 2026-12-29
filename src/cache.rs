//! Files under `%LOCALAPPDATA%\folder-color`.

use crate::color::Rgb;
use crate::error::{Context, Error, Result};
use crate::icon;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// The per-user data directory.
#[derive(Debug, Clone)]
pub struct Store {
    root: PathBuf,
}

/// An icon that belongs to this tool.
#[derive(Debug, PartialEq, Eq)]
pub struct CachedIcon {
    pub path: PathBuf,
    pub color: Rgb,
    pub bytes: u64,
}

impl Store {
    pub fn from_env() -> Result<Self> {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .map(|p| Self::at(p.join("folder-color")))
            .ok_or_else(|| Error::new("%LOCALAPPDATA% is not set to an absolute path"))
    }

    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn icons_dir(&self) -> PathBuf {
        self.root.join("icons")
    }

    pub fn folder_icon(&self, color: Rgb) -> Result<PathBuf> {
        self.ensure(&format!("folder_{}.ico", color.slug()), || icon::folder_ico(color))
    }

    pub fn swatch_icon(&self, color: Rgb) -> Result<PathBuf> {
        self.ensure(&format!("swatch_{}.ico", color.slug()), || icon::swatch_ico(color))
    }

    pub fn rainbow_icon(&self) -> Result<PathBuf> {
        self.ensure("swatch_custom.ico", icon::rainbow_ico)
    }

    fn ensure(&self, name: &str, render: impl FnOnce() -> Result<Vec<u8>>) -> Result<PathBuf> {
        let dir = self.icons_dir();
        fs::create_dir_all(&dir).context(|| format!("cannot create {}", dir.display()))?;
        let path = dir.join(name);
        write_once(&path, render)?;
        Ok(path)
    }

    /// Folder icons in the cache, sorted by file name.
    pub fn list(&self) -> Result<Vec<CachedIcon>> {
        let mut icons = Vec::new();
        for (path, name) in self.files()? {
            if let Some(color) = color_from_name(&name, "folder_") {
                let bytes = fs::metadata(&path).map_or(0, |m| m.len());
                icons.push(CachedIcon { path, color, bytes });
            }
        }
        icons.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(icons)
    }

    /// Deletes the icons this tool generated and returns how many there were.
    /// Anything else in the directory stays.
    pub fn purge_icons(&self) -> Result<usize> {
        let mut count = 0;
        for (path, name) in self.files()? {
            let ours = color_from_name(&name, "folder_").is_some()
                || color_from_name(&name, "swatch_").is_some()
                || name == "swatch_custom.ico"
                || (name.starts_with('.') && name.ends_with(".tmp"));
            if ours {
                fs::remove_file(&path).context(|| format!("cannot delete {}", path.display()))?;
                count += 1;
            }
        }
        // Fails, as it should, when something else is still inside.
        let _ = fs::remove_dir(self.icons_dir());
        Ok(count)
    }

    fn files(&self) -> Result<Vec<(PathBuf, String)>> {
        let dir = self.icons_dir();
        if !dir.exists() {
            return Ok(Vec::new());
        }
        let entries = fs::read_dir(&dir).context(|| format!("cannot read {}", dir.display()))?;
        Ok(entries
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .filter_map(|e| Some((e.path(), e.file_name().into_string().ok()?)))
            .collect())
    }
}

/// Parses `<prefix>rrggbb.ico`.
pub fn color_from_name(name: &str, prefix: &str) -> Option<Rgb> {
    let slug = name.strip_prefix(prefix)?.strip_suffix(".ico")?;
    slug.parse().ok().filter(|c: &Rgb| c.slug() == slug)
}

/// Creates `path` unless it already exists. Several processes may race here
/// when many folders are selected: each writes its own temporary file, and
/// whoever renames first wins. The content for a given name is always the same.
pub fn write_once(path: &Path, content: impl FnOnce() -> Result<Vec<u8>>) -> Result<()> {
    let is_ready = || fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() > 0);
    if is_ready() {
        return Ok(());
    }
    let temp = write_temp(path, &content()?)?;
    if let Err(e) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);
        // Another process finished first and Explorer may already hold the file.
        if !is_ready() {
            return Err(Error::new(format!("cannot create {}: {e}", path.display())));
        }
    }
    Ok(())
}

/// Writes `bytes` to a new, uniquely named file next to `target`.
pub fn write_temp(target: &Path, bytes: &[u8]) -> Result<PathBuf> {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
    let temp = target.with_file_name(format!(".{name}.{}-{unique}.tmp", std::process::id()));
    let written = File::create(&temp).and_then(|mut f| {
        f.write_all(bytes)?;
        f.sync_all()
    });
    written.map(|()| temp.clone()).map_err(|e| {
        let _ = fs::remove_file(&temp);
        Error::new(format!("cannot write to {}: {e}", target.with_file_name("").display()))
    })
}
