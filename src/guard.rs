//! Decides which folders may be changed.

use crate::win;
use crate::{Error, Result};
use std::path::{Path, PathBuf};

const PROTECTED: [&str; 4] = ["SystemRoot", "ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"];

/// Returns the absolute form of `path`, without a `\\?\` prefix, if it is a
/// folder that may be changed. `force` allows drive roots and system folders.
pub fn check_target(path: &Path, force: bool) -> Result<PathBuf> {
    let path = win::strip_verbatim(&absolute(path)?);
    if !path.exists() {
        return Err(Error::new(format!("folder not found: {}", path.display())));
    }
    if !path.is_dir() {
        return Err(Error::new(format!("not a folder: {}", path.display())));
    }
    if !force {
        // Check the resolved path too, so that a junction or a mapped drive
        // cannot hide a protected folder. Some virtual drives cannot resolve.
        let resolved =
            path.canonicalize().map_or_else(|_| path.clone(), |p| win::strip_verbatim(&p));
        for candidate in [&path, &resolved] {
            if let Some(reason) = protected_reason(candidate) {
                return Err(Error::new(format!(
                    "refusing to change {}: {reason} (the command line accepts --force)",
                    path.display()
                )));
            }
        }
    }
    Ok(path)
}

fn absolute(path: &Path) -> Result<PathBuf> {
    // Explorer passes a drive root as "C:\", and the C runtime's quoting rules
    // turn the closing \" into a literal quote. Undo that.
    let fixed =
        path.to_str().and_then(|s| s.strip_suffix('"')).map(|s| PathBuf::from(format!("{s}\\")));
    let path = fixed.as_deref().unwrap_or(path);
    if path.as_os_str().is_empty() {
        return Err(Error::new("the folder path is empty"));
    }
    std::path::absolute(path)
        .map_err(|e| Error::new(format!("invalid path {}: {e}", path.display())))
}

fn protected_reason(path: &Path) -> Option<&'static str> {
    if path.parent().is_none() {
        return Some("it is the root of a drive");
    }
    PROTECTED
        .iter()
        .filter_map(std::env::var_os)
        .filter(|root| !root.is_empty())
        .any(|root| is_inside(path, Path::new(&root)))
        .then_some("it is a Windows system folder")
}

/// Compares whole components without case, so `C:\Windows.old` is not inside
/// `C:\Windows`.
fn is_inside(path: &Path, root: &Path) -> bool {
    let lower = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
    lower(path).starts_with(lower(root))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_drive_roots_and_system_folders() {
        let windows = std::env::var("SystemRoot").unwrap();
        for path in [
            r"C:\",
            r"\\?\C:\",
            "C:\"",
            &windows,
            &windows.to_uppercase(),
            &format!(r"{windows}\System32"),
            &format!(r"{windows}\System32\..\System32"),
        ] {
            let error = check_target(Path::new(path), false).unwrap_err().to_string();
            assert!(error.contains("refusing"), "{path}: {error}");
        }
        assert!(check_target(Path::new(&windows), true).is_ok());
    }

    #[test]
    fn rejects_missing_paths_and_files() {
        let file = std::env::current_exe().unwrap();
        for (path, reason) in
            [(file.as_path(), "not a folder"), (Path::new(r"C:\no such folder"), "not found")]
        {
            // Not even --force makes these valid.
            let error = check_target(path, true).unwrap_err().to_string();
            assert!(error.contains(reason), "{error}");
        }
        assert!(check_target(Path::new(""), true).is_err());
    }

    #[test]
    fn compares_whole_components() {
        assert!(is_inside(Path::new(r"C:\WINDOWS\Temp"), Path::new(r"C:\Windows")));
        assert!(!is_inside(Path::new(r"C:\Windows.old"), Path::new(r"C:\Windows")));
    }
}
