//! Thin safe wrappers over the Win32 calls used by the rest of the crate.
//! Apart from the color dialog in `picker` and WinHTTP in `http`, all `unsafe`
//! code lives here.
//!
//! Every string goes through [`wide`], which owns a NUL-terminated buffer that
//! outlives the call it is passed to.

use crate::error::{Context, Error, Result};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_LOCK_VIOLATION, ERROR_MORE_DATA,
    ERROR_SHARING_VIOLATION, FILETIME, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0, WAIT_TIMEOUT,
    WIN32_ERROR,
};
use windows::Win32::Globalization::{MULTI_BYTE_TO_WIDE_CHAR_FLAGS, MultiByteToWideChar};
use windows::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAGS_AND_ATTRIBUTES, GetFileAttributesW, INVALID_FILE_ATTRIBUTES,
    REPLACEFILE_IGNORE_MERGE_ERRORS, ReplaceFileW, SetFileAttributesW,
};
use windows::Win32::System::Com::Urlmon::{
    CoInternetCreateSecurityManager, IInternetSecurityManager,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize,
};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_DWORD, REG_SZ, REG_VALUE_TYPE, RRF_RT_ANY, RRF_RT_REG_SZ,
    RegDeleteTreeW, RegGetValueW, RegSetKeyValueW,
};
use windows::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcess, GetProcessTimes, INFINITE, ReleaseMutex, WaitForSingleObject,
};
use windows::Win32::UI::Shell::{
    CLSID_ProgressDialog, FCS_FORCEWRITE, FCSM_ICONFILE, FOLDERID_LocalAppData, FOLDERID_System,
    IProgressDialog, KF_FLAG_DEFAULT, PROGDLG_AUTOTIME, PROGDLG_NOMINIMIZE, SHCNE_ASSOCCHANGED,
    SHCNE_ATTRIBUTES, SHCNE_ID, SHCNE_UPDATEDIR, SHCNE_UPDATEITEM, SHCNF_FLUSH, SHCNF_IDLIST,
    SHCNF_PATHW, SHChangeNotify, SHFOLDERCUSTOMSETTINGS, SHGetKnownFolderPath,
    SHGetSetFolderCustomSettings,
};
use windows::Win32::UI::WindowsAndMessaging::{
    IDYES, MB_DEFBUTTON2, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONQUESTION, MB_ICONWARNING, MB_OK,
    MB_SETFOREGROUND, MB_YESNO, MESSAGEBOX_RESULT, MESSAGEBOX_STYLE, MessageBoxW,
};
use windows::core::{GUID, PCWSTR, PWSTR};

pub const READONLY: u32 = 0x1;
pub const HIDDEN: u32 = 0x2;
pub const SYSTEM: u32 = 0x4;
/// Only valid when it is the only attribute.
const NORMAL: u32 = 0x80;

pub fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

// ---- Paths ----

/// The folder behind `%LOCALAPPDATA%`. The variable itself may be missing or
/// changed in the environment that a setup program passes on.
pub fn local_app_data() -> Result<PathBuf> {
    known_folder(&FOLDERID_LocalAppData)
}

/// Usually `C:\Windows\System32`.
pub fn system_dir() -> Result<PathBuf> {
    known_folder(&FOLDERID_System)
}

fn known_folder(id: &GUID) -> Result<PathBuf> {
    // SAFETY: no token means the current user. On success the result is a
    // NUL-terminated string that is copied and then freed exactly once.
    unsafe {
        let path = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None)
            .context(|| "cannot find a standard Windows folder".into())?;
        let owned = OsString::from_wide(path.as_wide());
        CoTaskMemFree(Some(path.as_ptr().cast()));
        Ok(owned.into())
    }
}

/// Drops a `\\?\` or `\\?\UNC\` prefix, which Explorer does not understand.
pub fn strip_verbatim(path: &Path) -> PathBuf {
    let mut components = path.components();
    let Some(Component::Prefix(prefix)) = components.next() else {
        return path.to_owned();
    };
    let mut plain = match prefix.kind() {
        Prefix::VerbatimDisk(letter) => OsString::from(format!("{}:", letter as char)),
        Prefix::VerbatimUNC(server, share) => {
            let mut s = OsString::from(r"\\");
            s.push(server);
            s.push(r"\");
            s.push(share);
            s
        }
        _ => return path.to_owned(),
    };
    plain.push(components.as_path());
    PathBuf::from(plain)
}

/// Adds a `\\?\` prefix to long absolute paths so Win32 accepts them. `std::fs`
/// does the same internally, but raw calls need it spelled out.
fn wide_path(path: &Path) -> Vec<u16> {
    // CreateDirectoryW has the lowest limit: MAX_PATH minus an 8.3 name.
    const LIMIT: usize = 248;
    if path.as_os_str().encode_wide().count() < LIMIT {
        return wide(path);
    }
    let mut components = path.components();
    let Some(Component::Prefix(prefix)) = components.next() else {
        return wide(path);
    };
    let mut long = OsString::from(r"\\?\");
    match prefix.kind() {
        Prefix::Disk(_) => long.push(path),
        Prefix::UNC(server, share) => {
            long.push(r"UNC\");
            long.push(server);
            long.push(r"\");
            long.push(share);
            long.push(components.as_path());
        }
        _ => return wide(path),
    }
    wide(long)
}

/// Whether `folder` is on a network location that Windows puts in the internet
/// or restricted zone. Explorer ignores `desktop.ini` there.
pub fn is_untrusted_network(folder: &Path) -> bool {
    // Resolving also turns a mapped drive letter into its server path.
    let Ok(resolved) = folder.canonicalize() else { return false };
    let resolved = strip_verbatim(&resolved);
    let is_unc = matches!(
        resolved.components().next(),
        Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::UNC(..))
    );
    is_unc && url_zone(&resolved).is_none_or(|zone| zone >= 3)
}

fn url_zone(path: &Path) -> Option<u32> {
    let path = wide(path);
    let mut zone = 0;
    // SAFETY: plain COM use. `path` is NUL-terminated, the outputs are valid, the
    // interface is released before CoUninitialize, and that is only called to
    // balance a successful CoInitializeEx.
    unsafe {
        let initialized = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let mut manager = None;
        let found = CoInternetCreateSecurityManager(None, &mut manager, 0).is_ok()
            && manager.is_some_and(|m: IInternetSecurityManager| {
                m.MapUrlToZone(PCWSTR(path.as_ptr()), &mut zone, 0).is_ok()
            });
        if initialized {
            CoUninitialize();
        }
        found.then_some(zone)
    }
}

// ---- Files ----

pub fn attributes(path: &Path) -> io::Result<u32> {
    let path = wide_path(path);
    // SAFETY: `path` is NUL-terminated and alive for the call.
    match unsafe { GetFileAttributesW(PCWSTR(path.as_ptr())) } {
        INVALID_FILE_ATTRIBUTES => Err(io::Error::last_os_error()),
        attributes => Ok(attributes),
    }
}

/// Sets and clears the given attribute bits and keeps all the others.
pub fn change_attributes(path: &Path, set: u32, clear: u32) -> io::Result<()> {
    let old = attributes(path)?;
    let mut new = (old & !clear) | set;
    if new & !NORMAL != 0 {
        new &= !NORMAL;
    }
    if new == old { Ok(()) } else { set_attributes(path, new) }
}

pub fn set_attributes(path: &Path, attributes: u32) -> io::Result<()> {
    let path = wide_path(path);
    let attributes = FILE_FLAGS_AND_ATTRIBUTES(if attributes == 0 { NORMAL } else { attributes });
    // SAFETY: `path` is NUL-terminated and alive for the call.
    unsafe { SetFileAttributesW(PCWSTR(path.as_ptr()), attributes) }.map_err(io::Error::from)
}

/// Repeats `action` for up to a second while another program has the file open.
/// Explorer, search and virus scanners all read a new `desktop.ini` for a moment.
pub fn retry_while_busy<T>(mut action: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    // Replacing an open file reports "access denied" instead of a sharing error.
    const BUSY: [WIN32_ERROR; 3] =
        [ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION, ERROR_ACCESS_DENIED];
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        match action() {
            Err(e)
                if BUSY.iter().any(|busy| e.raw_os_error() == Some(busy.0 as i32))
                    && Instant::now() < deadline =>
            {
                thread::sleep(Duration::from_millis(20));
            }
            result => return result,
        }
    }
}

/// Swaps `new` into the place of the existing file `target`. `ReplaceFileW`
/// keeps the target's ACL and alternate streams, including a download mark.
pub fn replace_file(target: &Path, new: &Path) -> io::Result<()> {
    let (target_w, new_w) = (wide_path(target), wide_path(new));
    // SAFETY: both paths are NUL-terminated and alive for the call; the backup
    // name and the reserved pointers are optional.
    let replaced = unsafe {
        ReplaceFileW(
            PCWSTR(target_w.as_ptr()),
            PCWSTR(new_w.as_ptr()),
            PCWSTR::null(),
            REPLACEFILE_IGNORE_MERGE_ERRORS,
            None,
            None,
        )
    };
    // Some network and FAT file systems do not support ReplaceFileW.
    if replaced.is_err() { fs::rename(new, target) } else { Ok(()) }
}

// ---- Text ----

/// Decodes `bytes` with a Windows code page (0 is the system ANSI code page).
pub fn decode_code_page(bytes: &[u8], code_page: u32) -> Vec<u16> {
    if bytes.is_empty() {
        return Vec::new();
    }
    let flags = MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0);
    // SAFETY: the binding passes the slice lengths. The first call only measures.
    let len = unsafe { MultiByteToWideChar(code_page, flags, bytes, None) };
    let mut out = vec![0u16; usize::try_from(len).unwrap_or(0)];
    // SAFETY: as above; `out` has the length that was just reported.
    let written = unsafe { MultiByteToWideChar(code_page, flags, bytes, Some(&mut out)) };
    if written <= 0 {
        // Unknown code page: keep one character per byte.
        return bytes.iter().map(|&b| u16::from(b)).collect();
    }
    out.truncate(written as usize);
    out
}

pub fn sha256(bytes: &[u8]) -> Result<[u8; 32]> {
    let mut hash = [0; 32];
    // SAFETY: the pseudo handle is always valid, the binding passes the slice
    // lengths, and a SHA-256 hash has 32 bytes.
    let status = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, bytes, &mut hash) };
    status.ok().context(|| "cannot compute a checksum".into())?;
    Ok(hash)
}

// ---- Shell ----

/// Tells open Explorer windows that the folder's icon changed.
pub fn notify_folder_changed(folder: &Path) {
    forget_folder_icons();
    let path = wide(folder);
    let notify = |event: SHCNE_ID, path: &[u16]| {
        // SAFETY: SHCNF_PATHW takes a NUL-terminated wide path. SHCNF_FLUSH
        // makes the call return after delivery, so the buffer outlives its use.
        unsafe {
            SHChangeNotify(event, SHCNF_PATHW | SHCNF_FLUSH, Some(path.as_ptr().cast()), None);
        }
    };
    notify(SHCNE_ATTRIBUTES, &path);
    notify(SHCNE_UPDATEITEM, &path);
    notify(SHCNE_UPDATEDIR, &path);
}

/// Explorer remembers the icon in a `desktop.ini` for up to a minute, so a second
/// change would keep showing the old color. `SHGetSetFolderCustomSettings` makes it
/// forget what it read, for every folder. It is called on a scratch folder, so that
/// it never edits a user's `desktop.ini`. Without it the color only appears later,
/// so errors are ignored.
fn forget_folder_icons() {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let unique = NEXT.fetch_add(1, Ordering::Relaxed);
    let scratch =
        std::env::temp_dir().join(format!("folder-color-{}-{unique}.tmp", std::process::id()));
    if fs::create_dir(&scratch).is_err() {
        return;
    }
    let mut icon = wide("shell32.dll");
    let mut settings = SHFOLDERCUSTOMSETTINGS {
        dwSize: size_of::<SHFOLDERCUSTOMSETTINGS>() as u32,
        dwMask: FCSM_ICONFILE,
        pszIconFile: PWSTR(icon.as_mut_ptr()),
        ..Default::default()
    };
    let path = wide(&scratch);
    // SAFETY: `settings` has its real size, and it, the icon path and the folder
    // path are NUL-terminated and alive for the call. Unused members are null.
    let _ = unsafe {
        SHGetSetFolderCustomSettings(&mut settings, PCWSTR(path.as_ptr()), FCS_FORCEWRITE)
    };
    let _ = fs::remove_dir_all(&scratch);
}

/// Tells Explorer to reload its context menu verbs.
pub fn notify_menus_changed() {
    // SAFETY: SHCNE_ASSOCCHANGED takes no items.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}

pub fn show_error(text: &str) {
    message_box(text, MB_OK | MB_ICONERROR);
}

pub fn show_notice(text: &str) {
    message_box(text, MB_OK | MB_ICONINFORMATION);
}

/// Asks a yes/no question. "No" is the default button.
pub fn confirm(text: &str) -> bool {
    message_box(text, MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) == IDYES
}

/// Asks a harmless yes/no question. "Yes" is the default button.
pub fn ask(text: &str) -> bool {
    message_box(text, MB_YESNO | MB_ICONQUESTION) == IDYES
}

fn message_box(text: &str, style: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    // An interior NUL would cut the text short, which is harmless.
    let (text, title) = (wide(text), wide("Folder Color"));
    // SAFETY: both strings are NUL-terminated and alive for the call.
    unsafe {
        MessageBoxW(None, PCWSTR(text.as_ptr()), PCWSTR(title.as_ptr()), style | MB_SETFOREGROUND)
    }
}

/// The progress window that Windows also uses for its own long tasks. It is only
/// a convenience, so errors are ignored.
pub struct Progress {
    dialog: Option<IProgressDialog>,
    initialized: bool,
}

impl Progress {
    pub fn open(text: &str) -> Self {
        let (title, text) = (wide("Folder Color"), wide(text));
        // SAFETY: plain COM use on this thread; the strings are NUL-terminated and
        // copied by the calls. Drop releases the interface before CoUninitialize.
        unsafe {
            let initialized = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
            let dialog: Option<IProgressDialog> =
                CoCreateInstance(&CLSID_ProgressDialog, None, CLSCTX_INPROC_SERVER).ok();
            if let Some(dialog) = &dialog {
                let _ = dialog.SetTitle(PCWSTR(title.as_ptr()));
                let _ = dialog.SetLine(1, PCWSTR(text.as_ptr()), false, None);
                let flags = PROGDLG_AUTOTIME | PROGDLG_NOMINIMIZE;
                let _ = dialog.StartProgressDialog(None, None, flags, None);
            }
            Self { dialog, initialized }
        }
    }

    /// Returns false once the user has pressed Cancel.
    pub fn update(&self, done: u64, total: u64) -> bool {
        let Some(dialog) = &self.dialog else { return true };
        // SAFETY: the interface is valid until drop.
        unsafe {
            let _ = dialog.SetProgress64(done, total);
            !dialog.HasUserCancelled().as_bool()
        }
    }
}

impl Drop for Progress {
    fn drop(&mut self) {
        // SAFETY: the interface is released before CoUninitialize, which balances
        // the successful CoInitializeEx on this thread (the type is not Send).
        unsafe {
            if let Some(dialog) = self.dialog.take() {
                let _ = dialog.StopProgressDialog();
            }
            if self.initialized {
                CoUninitialize();
            }
        }
    }
}

// ---- Registry (HKCU only) ----

/// Reads a string value. An empty `name` is the key's default value.
pub fn reg_get_string(key: &str, name: &str) -> Option<String> {
    let (key_w, name_w) = (wide(key), wide(name));
    let mut buffer = vec![0u16; 1024];
    loop {
        let mut size = (buffer.len() * 2) as u32;
        // SAFETY: strings are NUL-terminated, and `size` is the size of `buffer` in
        // bytes. The result is NUL-terminated too.
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                PCWSTR(key_w.as_ptr()),
                PCWSTR(name_w.as_ptr()),
                RRF_RT_REG_SZ,
                None,
                Some(buffer.as_mut_ptr().cast()),
                Some(&mut size),
            )
        };
        if status == ERROR_MORE_DATA {
            buffer.resize(size as usize / 2 + 1, 0);
            continue;
        }
        check(status).ok()?;
        let end = buffer.iter().position(|&u| u == 0)?;
        return Some(String::from_utf16_lossy(&buffer[..end]));
    }
}

pub fn reg_value_exists(key: &str, name: &str) -> bool {
    let (key_w, name_w) = (wide(key), wide(name));
    // SAFETY: strings are NUL-terminated; without outputs the call only checks.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key_w.as_ptr()),
            PCWSTR(name_w.as_ptr()),
            RRF_RT_ANY,
            None,
            None,
            None,
        )
    };
    status.0 == 0
}

pub fn reg_set_string(key: &str, name: &str, value: &str) -> Result<()> {
    let bytes: Vec<u8> = wide(value).iter().flat_map(|u| u.to_le_bytes()).collect();
    reg_set(key, name, REG_SZ, &bytes)
}

pub fn reg_set_dword(key: &str, name: &str, value: u32) -> Result<()> {
    reg_set(key, name, REG_DWORD, &value.to_le_bytes())
}

/// Creates `key` if needed. An empty `name` is the key's default value.
fn reg_set(key: &str, name: &str, kind: REG_VALUE_TYPE, data: &[u8]) -> Result<()> {
    let (key_w, name_w) = (wide(key), wide(name));
    // SAFETY: strings are NUL-terminated; `data` is valid for `data.len()` bytes.
    let status = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key_w.as_ptr()),
            PCWSTR(name_w.as_ptr()),
            kind.0,
            Some(data.as_ptr().cast()),
            data.len() as u32,
        )
    };
    check(status).context(|| format!(r"cannot write registry key HKCU\{key}"))
}

/// Deletes `key` with everything below it. A missing key is not an error.
pub fn reg_delete_tree(key: &str) -> Result<()> {
    if key.is_empty() {
        // RegDeleteTreeW would clear all of HKCU.
        return Err(Error::new("refusing to delete an empty registry path"));
    }
    let key_w = wide(key);
    // SAFETY: `key_w` is NUL-terminated and, as checked above, not empty.
    let status = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(key_w.as_ptr())) };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    check(status).context(|| format!(r"cannot delete registry key HKCU\{key}"))
}

fn check(status: WIN32_ERROR) -> io::Result<()> {
    if status.0 == 0 { Ok(()) } else { Err(io::Error::from_raw_os_error(status.0 as i32)) }
}

// ---- Processes ----

/// A held named mutex, released on drop.
pub struct MutexGuard(HANDLE);

/// Waits until this process holds the mutex `name` in the user's session.
pub fn lock_mutex(name: &str) -> Result<MutexGuard> {
    lock_mutex_within(name, INFINITE)?.ok_or_else(|| Error::new("cannot lock mutex"))
}

/// Like `lock_mutex`, but returns `None` if another process holds the mutex.
pub fn try_lock_mutex(name: &str) -> Result<Option<MutexGuard>> {
    lock_mutex_within(name, 0)
}

fn lock_mutex_within(name: &str, milliseconds: u32) -> Result<Option<MutexGuard>> {
    let name = wide(name);
    // SAFETY: `name` is NUL-terminated and alive for the call.
    let handle = unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr())) }
        .context(|| "cannot create mutex".into())?;
    // SAFETY: `handle` is a valid mutex handle owned by this function.
    let status = unsafe { WaitForSingleObject(handle, milliseconds) };
    if status == WAIT_OBJECT_0 || status == WAIT_ABANDONED {
        return Ok(Some(MutexGuard(handle)));
    }
    let error = io::Error::last_os_error();
    // SAFETY: closes the handle opened above, once.
    let _ = unsafe { CloseHandle(handle) };
    if status == WAIT_TIMEOUT {
        Ok(None)
    } else {
        Err(Error::new(format!("cannot lock mutex: {error}")))
    }
}

impl Drop for MutexGuard {
    fn drop(&mut self) {
        // SAFETY: the handle is valid and the mutex is held by this thread:
        // HANDLE is not Send, so the guard cannot move to another one.
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

/// When this process was created, in 100 ns ticks since 1601.
pub fn process_start_time() -> Result<u64> {
    let mut times = [FILETIME::default(); 4];
    let [created, exited, kernel, user] = &mut times;
    // SAFETY: the pseudo handle is always valid and all four outputs are
    // distinct, writable FILETIMEs.
    unsafe { GetProcessTimes(GetCurrentProcess(), created, exited, kernel, user) }
        .context(|| "cannot read process times".into())?;
    Ok(u64::from(created.dwHighDateTime) << 32 | u64::from(created.dwLowDateTime))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_extended_length_prefixes() {
        for (input, expected) in [
            (r"\\?\C:\งาน 1\x", r"C:\งาน 1\x"),
            (r"\\?\UNC\nas\share\x", r"\\nas\share\x"),
            (r"C:\plain", r"C:\plain"),
            (r"\\nas\share\x", r"\\nas\share\x"),
        ] {
            assert_eq!(strip_verbatim(Path::new(input)), Path::new(expected));
        }
    }

    #[test]
    fn prefixes_only_long_paths() {
        let text = |path: &str| {
            let w = wide_path(Path::new(path));
            String::from_utf16(&w[..w.len() - 1]).unwrap()
        };
        let long = "ก".repeat(250);
        assert_eq!(text(r"C:\short"), r"C:\short");
        assert_eq!(text(&format!(r"C:\{long}")), format!(r"\\?\C:\{long}"));
        assert_eq!(text(&format!(r"\\nas\share\{long}")), format!(r"\\?\UNC\nas\share\{long}"));
        assert_eq!(text(&format!(r"\\?\C:\{long}")), format!(r"\\?\C:\{long}"));
    }

    #[test]
    fn refuses_to_delete_the_registry_root() {
        assert!(reg_delete_tree("").is_err());
    }
}
