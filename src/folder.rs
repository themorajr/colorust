//! Applies a color to a folder and takes it off again.

use crate::cache::{self, Store};
use crate::color::Rgb;
use crate::error::{Context, Error, Result};
use crate::ini::DesktopIni;
use crate::win::{self, HIDDEN, READONLY, SYSTEM};
use crate::{guard, marker};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// The system ANSI code page.
const CP_ACP: u32 = 0;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    /// Also store the color in the folder, for `sync` on another computer.
    pub portable: bool,
    /// Allow drive roots and system folders.
    pub force: bool,
    /// Replace a `desktop.ini` that came from the internet with a new one.
    pub clean: bool,
}

/// What happened, for the caller to report.
#[derive(Debug)]
pub struct Outcome {
    pub folder: PathBuf,
    pub warning: Option<String>,
}

pub fn set_color(store: &Store, path: &Path, color: Rgb, options: Options) -> Result<Outcome> {
    let folder = guard::check_target(path, options.force)?;
    let ini_path = folder.join("desktop.ini");
    let downloaded = has_mark(&ini_path);
    if downloaded && !options.clean {
        return Err(Error::new(format!(
            "{} came from the internet, so Windows ignores it; nothing was changed \
             (--clean replaces it with a new file and drops its other settings)",
            ini_path.display()
        )));
    }

    let icon = store.folder_icon(color)?;
    // None of a downloaded file is reused: that would make Windows trust it.
    let old = if downloaded { None } else { read_ini(&ini_path)? };
    let mut ini = old.unwrap_or_default();
    ini.set_icon_resource(&format!("{},0", icon.display()), CP_ACP);
    write_ini(&ini_path, &ini, downloaded)?;

    // Explorer only reads desktop.ini in folders with this attribute.
    win::change_attributes(&folder, READONLY, 0)
        .context(|| format!("cannot set attributes of {}", folder.display()))?;

    // An existing marker must follow, or a later sync would undo this color.
    if options.portable || marker::exists(&folder) {
        marker::write(&folder, color)?;
    }
    win::notify_folder_changed(&folder);

    let warning = win::is_untrusted_network(&folder).then(|| {
        "Windows may not show the color, because the folder is on a network location that \
         it does not trust. If you trust the server, add it to Trusted Sites \
         (Internet Options > Security)."
            .to_owned()
    });
    Ok(Outcome { folder, warning })
}

pub fn reset(path: &Path, force: bool) -> Result<Outcome> {
    let folder = guard::check_target(path, force)?;
    let ini_path = folder.join("desktop.ini");
    if let Some(mut ini) = read_ini(&ini_path)? {
        let changed = ini.remove_icon_keys();
        if ini.is_vacant() {
            delete_ini(&ini_path)?;
            win::change_attributes(&folder, 0, READONLY)
                .context(|| format!("cannot set attributes of {}", folder.display()))?;
        } else if changed {
            write_ini(&ini_path, &ini, false)?;
        }
    }
    marker::remove(&folder)?;
    win::notify_folder_changed(&folder);
    Ok(Outcome { folder, warning: None })
}

/// The result of [`sync`].
#[derive(Debug, Default)]
pub struct Synced {
    pub done: Vec<(Rgb, PathBuf)>,
    pub warnings: Vec<String>,
    pub errors: Vec<String>,
}

/// Recreates, on this computer, the colors stored in `path` and the folders
/// below it. One folder that fails does not stop the others.
pub fn sync(store: &Store, path: &Path, options: Options) -> Result<Synced> {
    let mut result = Synced::default();
    let mut pending = vec![guard::check_target(path, options.force)?];
    while let Some(folder) = pending.pop() {
        if marker::exists(&folder) {
            let applied = marker::read(&folder)
                .and_then(|color| Ok((color, set_color(store, &folder, color, options)?)));
            match applied {
                Ok((color, outcome)) => {
                    result.done.push((color, outcome.folder));
                    result.warnings.extend(outcome.warning);
                }
                Err(e) => result.errors.push(e.to_string()),
            }
        }
        // Folders that cannot be read are skipped. So are links, which may lead
        // out of the tree or back to its start.
        let entries = fs::read_dir(&folder).into_iter().flatten().flatten();
        let mut children: Vec<_> = entries
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir() && !t.is_symlink()))
            .map(|e| e.path())
            .collect();
        children.sort_by(|a, b| b.cmp(a));
        pending.append(&mut children);
    }
    result.warnings.dedup();
    Ok(result)
}

/// The color this tool last gave to `folder`, if any.
pub fn current_color(folder: &Path) -> Option<Rgb> {
    let resource = read_ini(&folder.join("desktop.ini")).ok()??.icon_resource()?;
    let (file, _index) = resource.rsplit_once(',')?;
    cache::color_from_name(file.rsplit(['\\', '/']).next()?, "folder_")
}

/// If `folder` has a `desktop.ini` that came from the internet, the names of
/// the settings that replacing it would drop.
pub fn downloaded_settings(folder: &Path) -> Option<Vec<String>> {
    let path = folder.join("desktop.ini");
    has_mark(&path)
        .then(|| read_ini(&path).ok().flatten().map_or_else(Vec::new, |ini| ini.other_settings()))
}

fn read_ini(path: &Path) -> Result<Option<DesktopIni>> {
    match win::retry_while_busy(|| fs::read(path)) {
        Ok(bytes) => Ok(Some(DesktopIni::parse(&bytes))),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).context(|| format!("cannot read {}", path.display())),
    }
}

/// Writes through a temporary file, so an interrupted run never leaves a
/// half-written `desktop.ini`. With `fresh`, nothing of an old file survives, not
/// even its alternate streams.
fn write_ini(path: &Path, ini: &DesktopIni, fresh: bool) -> Result<()> {
    let failed = || format!("cannot write {}", path.display());
    let temp = cache::write_temp(path, &ini.to_bytes())?;
    let old = win::attributes(path).ok();
    let written = match old {
        Some(_) => win::change_attributes(path, 0, READONLY | HIDDEN | SYSTEM).and_then(|()| {
            win::retry_while_busy(|| {
                if fresh { fs::rename(&temp, path) } else { win::replace_file(path, &temp) }
            })
        }),
        None => fs::rename(&temp, path),
    };
    if let Err(e) = written {
        let _ = fs::remove_file(&temp);
        if let Some(old) = old {
            let _ = win::set_attributes(path, old);
        }
        return Err(e).context(failed);
    }
    let was_readonly = old.unwrap_or(0) & READONLY;
    win::change_attributes(path, HIDDEN | SYSTEM | was_readonly, 0).context(failed)
}

fn delete_ini(path: &Path) -> Result<()> {
    let failed = || format!("cannot delete {}", path.display());
    let old = win::attributes(path).context(failed)?;
    win::change_attributes(path, 0, READONLY | HIDDEN | SYSTEM).context(failed)?;
    win::retry_while_busy(|| fs::remove_file(path)).context(|| {
        let _ = win::set_attributes(path, old);
        failed()
    })
}

/// Whether `file` carries a Mark of the Web. Since the June 2026 update
/// (KB5103160) Explorer ignores a `desktop.ini` that does.
fn has_mark(file: &Path) -> bool {
    let mut stream = file.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    fs::read(stream).is_ok_and(|mark| {
        String::from_utf8_lossy(&mark)
            .lines()
            .filter_map(|line| line.trim().strip_prefix("ZoneId="))
            .any(|zone| zone.trim().parse::<u32>().is_ok_and(|z| z >= 3))
    })
}
