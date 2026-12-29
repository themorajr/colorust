//! Updates from GitHub Releases. Nothing here runs unless the user asks for it.
//!
//! Every release has a small text file, `folder-color_update.txt`:
//!
//! ```text
//! folder-color 1.1.0
//! <sha256>  folder-color_setup.exe
//! <sha256>  folder-color_setup.msi
//! ```
//!
//! If it names a newer version, the setup program of that version is downloaded,
//! checked and run over the installed one. Icons and the `desktop.ini` files of
//! colored folders are not part of the setup, so they stay as they are.

use crate::cache::Store;
use crate::error::{Context, Error, Result};
use crate::menu::{self, Menu};
use crate::{http, win};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Fixed when the program is built, so that nothing on the computer can point it
/// elsewhere. Only `tests/installer.ps1` uses a build with another address.
const RELEASES: &str = match option_env!("FOLDER_COLOR_TEST_RELEASES") {
    Some(url) => url,
    None => "https://github.com/themorajr/colorust/releases",
};
const MANIFEST: &str = "folder-color_update.txt";
const MANIFEST_LIMIT: usize = 64 * 1024;
const SETUP_LIMIT: usize = 64 * 1024 * 1024;

/// The uninstall entry of `setup.iss`: its AppId and `_is1`.
const INNO_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{8B1C8A52-3C0E-4E0B-9E57-5B0E7A3C6F41}_is1";
/// The key path of the component in `setup.wxs`.
const MSI_KEY: &str = r"Software\folder-color";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version([u32; 3]);

impl Version {
    pub fn current() -> Self {
        Self::parse(env!("CARGO_PKG_VERSION")).expect("Cargo.toml has a plain x.y.z version")
    }

    fn parse(s: &str) -> Option<Self> {
        let mut parts = s.split('.').map(|part| {
            let plain = !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
            plain.then(|| part.parse().ok()).flatten()
        });
        let version = Self([parts.next()??, parts.next()??, parts.next()??]);
        parts.next().is_none().then_some(version)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [major, minor, patch] = self.0;
        write!(f, "{major}.{minor}.{patch}")
    }
}

/// Which setup program installed this copy. The other one would add a second
/// entry to the list of installed apps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Exe,
    Msi,
}

impl Kind {
    fn installed() -> Option<Self> {
        if win::reg_value_exists(INNO_KEY, "DisplayName") {
            Some(Self::Exe)
        } else if win::reg_value_exists(MSI_KEY, "Installed") {
            Some(Self::Msi)
        } else {
            None
        }
    }

    fn file_name(self) -> &'static str {
        match self {
            Self::Exe => "folder-color_setup.exe",
            Self::Msi => "folder-color_setup.msi",
        }
    }
}

/// A newer version that is ready to download.
pub struct Update {
    pub version: Version,
    kind: Kind,
    sha256: [u8; 32],
    /// The running program, inside the installation.
    program: PathBuf,
    dir: PathBuf,
    _lock: win::MutexGuard,
}

/// Looks for a newer version. `None` means that this one is the latest.
pub fn find(store: &Store) -> Result<Option<Update>> {
    let program = std::env::current_exe().context(|| "cannot locate this program".into())?;
    let kind = Kind::installed().filter(|_| is_installed_copy(&program)).ok_or_else(|| {
        Error::new(format!(
            "This copy was not installed with the setup program, so it cannot update itself. \
             Get the latest setup from {RELEASES}"
        ))
    })?;
    let lock = win::try_lock_mutex(r"Local\folder-color-updating")?
        .ok_or_else(|| Error::new("Another update is already in progress."))?;

    let manifest = http::get(&format!("{RELEASES}/latest/download/{MANIFEST}"), MANIFEST_LIMIT, {
        |_, _| true
    })
    .context(|| "cannot check for updates".into())?
    .unwrap_or_default();
    let (version, sha256) = parse_manifest(&String::from_utf8_lossy(&manifest), kind.file_name())
        .ok_or_else(|| {
        Error::new("cannot check for updates: the update information is damaged")
    })?;
    Ok((version > Version::current()).then(|| Update {
        version,
        kind,
        sha256,
        program,
        dir: dir(store),
        _lock: lock,
    }))
}

impl Update {
    /// Downloads and checks the setup program. `None` means that `progress`
    /// cancelled it.
    pub fn download(&self, progress: impl FnMut(u64, u64) -> bool) -> Result<Option<PathBuf>> {
        let name = self.kind.file_name();
        let url = format!("{RELEASES}/download/v{}/{name}", self.version);
        let Some(bytes) = http::get(&url, SETUP_LIMIT, progress)? else { return Ok(None) };
        self.verify(&bytes)?;

        // Also removes the program that the previous update left here.
        let _ = fs::remove_dir_all(&self.dir);
        let setup = self.dir.join(name);
        fs::create_dir_all(&self.dir)
            .and_then(|()| fs::write(&setup, &bytes))
            .context(|| format!("cannot write {}", setup.display()))?;
        Ok(Some(setup))
    }

    /// The only gate between a download and running it. HTTPS vouches for the
    /// manifest and the manifest for the setup program. A signature made with a
    /// key of our own would be checked here too.
    fn verify(&self, setup: &[u8]) -> Result<()> {
        if win::sha256(setup)? == self.sha256 {
            Ok(())
        } else {
            Err(Error::new(
                "The downloaded update is damaged, so it was not installed. Try again later.",
            ))
        }
    }

    /// Runs the downloaded setup program and waits for it.
    pub fn install(&self, setup: &Path) -> Result<()> {
        let menu = Menu::default().installed_options();
        self.step_aside()?;
        let log = self.dir.join("setup.log");
        let mut command = match self.kind {
            Kind::Exe => {
                let mut command = Command::new(setup);
                command.args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]);
                command.arg(format!("/LOG={}", log.display()));
                command
            }
            Kind::Msi => {
                let mut command = Command::new(win::system_dir()?.join("msiexec.exe"));
                command.arg("/i").arg(setup).args(["/passive", "/norestart", "/l"]).arg(&log);
                command
            }
        };
        let status = command.status().context(|| "cannot start the setup".into())?;
        // Windows Installer reports a pending restart as 1641 or 3010.
        if !matches!(status.code(), Some(0))
            && !(self.kind == Kind::Msi && matches!(status.code(), Some(1641 | 3010)))
        {
            return Err(Error::new(format!(
                "The setup did not finish ({status}). Details are in {}",
                log.display()
            )));
        }
        let _ = fs::remove_file(setup);
        self.restore_menu(menu)
    }

    /// Windows does not let anyone replace a running program, but it can be moved.
    /// This process continues from the update directory, and a copy takes its
    /// place, so the installation is complete even if the setup fails.
    fn step_aside(&self) -> Result<()> {
        let aside = self.dir.join("previous.exe");
        let moved = fs::rename(&self.program, &aside).and_then(|()| {
            fs::copy(&aside, &self.program).map(|_| ()).inspect_err(|_| {
                let _ = fs::remove_file(&self.program);
                let _ = fs::rename(&aside, &self.program);
            })
        });
        moved.context(|| format!("cannot replace {}", self.program.display()))
    }

    /// The setup installs the menu with its own options. Go back to those that the
    /// user had, or to no menu at all.
    fn restore_menu(&self, before: Option<menu::Options>) -> Result<()> {
        if before == Menu::default().installed_options() {
            return Ok(());
        }
        let mut command = Command::new(self.program.with_file_name("folder-color-gui.exe"));
        match before {
            Some(options) => {
                command.args(["install-menu", "--yes"]);
                if options.include_background {
                    command.arg("--include-background");
                }
                if options.portable {
                    command.arg("--portable");
                }
            }
            None => {
                command.arg("uninstall-menu");
            }
        }
        let status = command.status().context(|| "cannot restore the menu".into())?;
        if status.success() { Ok(()) } else { Err(Error::new("cannot restore the menu options")) }
    }
}

/// Removes what earlier updates left behind.
pub fn clean_up(store: &Store) {
    let _ = fs::remove_dir_all(dir(store));
}

fn dir(store: &Store) -> PathBuf {
    store.root().join("update")
}

/// Whether `program` is in the directory that both setup programs use.
fn is_installed_copy(program: &Path) -> bool {
    let Ok(local) = win::local_app_data() else { return false };
    let installed = local.join(r"Programs\folder-color").canonicalize();
    let own = program.parent().and_then(|dir| dir.canonicalize().ok());
    installed.is_ok_and(|dir| Some(dir) == own)
}

/// Returns the version and the hash of `file`.
fn parse_manifest(text: &str, file: &str) -> Option<(Version, [u8; 32])> {
    let mut lines = text.lines();
    let version = Version::parse(lines.next()?.strip_prefix("folder-color ")?.trim_end())?;
    let hash = lines.find_map(|line| {
        let (hash, name) = line.split_once("  ")?;
        (name.trim_end() == file).then_some(hash)
    })?;
    if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut bytes = [0; 32];
    for (i, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hash[2 * i..2 * i + 2], 16).ok()?;
    }
    Some((version, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number() {
        let v = |s| Version::parse(s).unwrap();
        assert!(v("1.10.0") > v("1.9.9"));
        assert!(v("2.0.0") > v("1.99.99"));
        assert_eq!(v("1.2.3").to_string(), "1.2.3");
        assert_eq!(Version::current().to_string(), env!("CARGO_PKG_VERSION"));
        for bad in ["", "1.2", "1.2.3.4", "1.2.x", "v1.2.3", "1.+2.3", "1..3", "1.2.99999999999"] {
            assert_eq!(Version::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn manifest_is_parsed_strictly() {
        let hash = "0123456789abcdefABCDEF".repeat(3)[..64].to_owned();
        let text =
            format!("folder-color 1.2.3\r\n{}  other.exe\r\n{hash}  a.exe\r\n", "0".repeat(64));
        let (version, sha256) = parse_manifest(&text, "a.exe").unwrap();
        assert_eq!(version, Version([1, 2, 3]));
        assert_eq!(sha256[..3], [0x01, 0x23, 0x45]);

        assert!(parse_manifest(&text, "b.exe").is_none());
        for bad in [
            String::new(),
            "<!DOCTYPE html>".into(),
            format!("folder-color 1.2\n{hash}  a.exe\n"),
            "folder-color 1.2.3\n0123  a.exe\n".into(),
            format!("folder-color 1.2.3\n{}  a.exe\n", "é".repeat(32)),
        ] {
            assert!(parse_manifest(&bad, "a.exe").is_none(), "{bad}");
        }
    }

    /// Follows GitHub's redirects to the storage server, as a real update does.
    #[test]
    #[ignore = "needs the internet"]
    fn downloads_a_published_release() {
        let url =
            "https://github.com/themorajr/colorust/releases/download/v1.0.2/folder-color_setup.exe";
        let mut last = (0, 0);
        let bytes = http::get(url, SETUP_LIMIT, |done, total| {
            last = (done, total);
            true
        });
        let bytes = bytes.unwrap().unwrap();
        assert_eq!(last, (2_357_830, 2_357_830));
        let hash: String =
            win::sha256(&bytes).unwrap().iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hash, "6725e2388f3cf42990c0b1e0fbf438ce0c3bec7e260ae29030d2303644de9bd7");

        assert!(http::get(url, 1000, |_, _| true).is_err(), "too large");
        assert_eq!(http::get(url, SETUP_LIMIT, |_, _| false), Ok(None), "cancelled");
        let missing = http::get(&format!("{url}.missing"), SETUP_LIMIT, |_, _| true);
        assert!(missing.unwrap_err().to_string().contains("404"));
    }
}
