//! End-to-end checks of the color engine on a real file system.

use folder_color::cache::Store;
use folder_color::color::Rgb;
use folder_color::folder::{Options, current_color, downloaded_settings, reset, set_color, sync};
use folder_color::ini::DesktopIni;
use std::fs;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::Barrier;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::Duration;

const READONLY: u32 = 0x1;
const HIDDEN: u32 = 0x2;
const SYSTEM: u32 = 0x4;
const RED: Rgb = Rgb::new(0xE5, 0x39, 0x35);
const BLUE: Rgb = Rgb::new(0x1E, 0x88, 0xE5);
const CACHED: Options = Options { portable: false, force: false, clean: false };
const PORTABLE: Options = Options { portable: true, force: false, clean: false };

/// A temporary directory with an icon store, removed on drop.
struct Sandbox(PathBuf);

impl Sandbox {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("folder-color-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn store(&self) -> Store {
        Store::at(self.0.join("store"))
    }

    fn folder(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir_all(&path).unwrap();
        path
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn attributes(path: &Path) -> u32 {
    fs::metadata(path).unwrap().file_attributes()
}

fn utf16le(s: &str) -> Vec<u8> {
    [0xFF, 0xFE].into_iter().chain(s.encode_utf16().flat_map(u16::to_le_bytes)).collect()
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(folder)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn set_then_reset_leaves_no_trace() {
    let sandbox = Sandbox::new();
    let store = sandbox.store();
    for name in ["plain", "with spaces", "โฟลเดอร์ งาน", "🎨 emoji", "a & b (100%) 'q'"]
    {
        let folder = sandbox.folder(name);
        let before = attributes(&folder);

        set_color(&store, &folder, RED, CACHED).unwrap();
        let ini = folder.join("desktop.ini");
        assert_eq!(attributes(&ini) & (HIDDEN | SYSTEM), HIDDEN | SYSTEM);
        assert_eq!(attributes(&folder), before | READONLY);
        assert_eq!(names(&folder), ["desktop.ini"]);
        let icon = store.icons_dir().join("folder_e53935.ico");
        let resource = DesktopIni::parse(&fs::read(&ini).unwrap()).icon_resource().unwrap();
        assert_eq!(resource, format!("{},0", icon.display()));
        assert!(icon.is_file());
        assert_eq!(current_color(&folder), Some(RED));

        reset(&folder, false).unwrap();
        assert_eq!(attributes(&folder), before);
        assert!(names(&folder).is_empty());
        assert_eq!(current_color(&folder), None);
    }
}

#[test]
fn existing_customization_survives() {
    let sandbox = Sandbox::new();
    let folder = sandbox.folder("Downloads");
    let ini = folder.join("desktop.ini");
    let original = utf16le(
        "\r\n[.ShellClassInfo]\r\nLocalizedResourceName=@%SystemRoot%\\system32\\shell32.dll,-21798\r\n\
         InfoTip=ไฟล์ที่ดาวน์โหลด\r\n",
    );
    fs::write(&ini, &original).unwrap();
    // Read-only, as some tools leave it.
    let mut permissions = fs::metadata(&ini).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&ini, permissions).unwrap();

    set_color(&sandbox.store(), &folder, RED, CACHED).unwrap();
    set_color(&sandbox.store(), &folder, BLUE, CACHED).unwrap();
    assert_eq!(current_color(&folder), Some(BLUE));
    assert_eq!(attributes(&ini) & (HIDDEN | SYSTEM | READONLY), HIDDEN | SYSTEM | READONLY);

    reset(&folder, false).unwrap();
    assert_eq!(fs::read(&ini).unwrap(), original);
    assert_eq!(attributes(&ini) & (HIDDEN | SYSTEM), HIDDEN | SYSTEM);
    assert_eq!(attributes(&folder) & READONLY, READONLY, "the file still needs it");
}

#[test]
fn portable_colors_are_recreated_on_another_computer() {
    let (here, there) = (Sandbox::new(), Sandbox::new());
    let tree = here.folder("โปรเจกต์");
    let (red, blue) = (here.folder("โปรเจกต์/แดง"), here.folder("โปรเจกต์/a/b"));
    set_color(&here.store(), &red, RED, PORTABLE).unwrap();
    set_color(&here.store(), &blue, RED, PORTABLE).unwrap();
    // A folder that is already portable stays so, whatever sets the new color.
    set_color(&here.store(), &blue, BLUE, CACHED).unwrap();
    let marker = red.join(".folder-color.json");
    assert_eq!(attributes(&marker) & HIDDEN, HIDDEN);
    assert_eq!(names(&red), [".folder-color.json", "desktop.ini"], "no icon travels");

    // Copy only the marker files, as a tool that skips system files would.
    let copy = there.0.join("copy");
    for (from, to) in [(&red, copy.join("แดง")), (&blue, copy.join("a/b"))] {
        fs::create_dir_all(&to).unwrap();
        fs::copy(from.join(".folder-color.json"), to.join(".folder-color.json")).unwrap();
    }
    fs::create_dir_all(copy.join("broken")).unwrap();
    fs::write(copy.join("broken/.folder-color.json"), "{\"color\": \"C:\\\\x.dll\"}").unwrap();

    let synced = sync(&there.store(), &copy, CACHED).unwrap();
    assert_eq!(synced.done.len(), 2);
    assert_eq!(synced.errors.len(), 1, "{:?}", synced.errors);
    assert_eq!(current_color(&copy.join("แดง")), Some(RED));
    assert_eq!(current_color(&copy.join("a/b")), Some(BLUE));
    assert_eq!(current_color(&copy.join("broken")), None);
    let ini = DesktopIni::parse(&fs::read(copy.join("a/b/desktop.ini")).unwrap());
    let icon = there.store().icons_dir().join("folder_1e88e5.ico");
    assert_eq!(ini.icon_resource().unwrap(), format!("{},0", icon.display()));

    reset(&red, false).unwrap();
    assert!(names(&red).is_empty());
    assert_eq!(sync(&here.store(), &tree, CACHED).unwrap().done.len(), 1);
}

#[test]
fn reset_without_customization_changes_nothing() {
    let sandbox = Sandbox::new();
    let folder = sandbox.folder("untouched");
    fs::write(folder.join("file.txt"), "x").unwrap();
    let before = attributes(&folder);
    reset(&folder, false).unwrap();
    assert_eq!(attributes(&folder), before);
    assert_eq!(names(&folder), ["file.txt"]);
}

#[test]
fn long_paths_work() {
    let sandbox = Sandbox::new();
    let mut folder = sandbox.0.clone();
    for _ in 0..6 {
        folder.push("โฟลเดอร์ที่มีชื่อยาวมากเพื่อทดสอบขีดจำกัดของวินโดวส์");
    }
    fs::create_dir_all(&folder).unwrap();
    assert!(folder.as_os_str().len() > 260);
    set_color(&sandbox.store(), &folder, RED, PORTABLE).unwrap();
    assert_eq!(current_color(&folder), Some(RED));
    reset(&folder, false).unwrap();
    assert!(names(&folder).is_empty());
}

#[test]
fn many_folders_at_once_share_one_icon() {
    let sandbox = Sandbox::new();
    let store = sandbox.store();
    let folders: Vec<_> = (0..24).map(|i| sandbox.folder(&format!("งาน {i}"))).collect();
    let barrier = Barrier::new(folders.len());
    thread::scope(|scope| {
        for folder in &folders {
            scope.spawn(|| {
                barrier.wait();
                set_color(&store, folder, RED, CACHED).unwrap();
            });
        }
    });
    for folder in &folders {
        assert_eq!(current_color(folder), Some(RED));
    }
    assert_eq!(names(&store.icons_dir()), ["folder_e53935.ico"], "no temporary files left");
}

#[test]
fn downloaded_settings_are_only_replaced_on_request() {
    let sandbox = Sandbox::new();
    let store = sandbox.store();
    let folder = sandbox.folder("downloaded");
    let ini = folder.join("desktop.ini");
    let mark = PathBuf::from(format!("{}:Zone.Identifier", ini.display()));
    let original = "[.ShellClassInfo]\r\nLocalizedResourceName=Bank\r\nIconFile=x.ico\r\n";
    fs::write(&ini, original).unwrap();
    assert_eq!(downloaded_settings(&folder), None);
    fs::write(&mark, "[ZoneTransfer]\r\nZoneId=3\r\n").unwrap();
    assert_eq!(downloaded_settings(&folder).unwrap(), ["LocalizedResourceName"]);

    let error = set_color(&store, &folder, RED, CACHED).unwrap_err().to_string();
    assert!(error.contains("--clean"), "{error}");
    assert_eq!(fs::read_to_string(&ini).unwrap(), original);

    set_color(&store, &folder, RED, Options { clean: true, ..CACHED }).unwrap();
    let icon = store.icons_dir().join("folder_e53935.ico");
    let expected = format!("[.ShellClassInfo]\r\nIconResource={},0\r\n", icon.display());
    assert_eq!(fs::read(&ini).unwrap(), utf16le(&expected));
    assert!(fs::read(&mark).is_err());
    assert_eq!(downloaded_settings(&folder), None);
}

#[test]
fn untrusted_network_locations_get_a_warning() {
    let sandbox = Sandbox::new();
    let folder = sandbox.folder("nas");
    // The same folder through the administrative share. An address with dots is
    // in the internet zone unless it was made trusted.
    let local = folder.display().to_string();
    let share = format!(r"\\127.0.0.1\{}$\{}", &local[..1], &local[3..]);
    if !Path::new(&share).is_dir() {
        assert!(std::env::var_os("CI").is_none(), "CI should have access to {share}");
        eprintln!("skipped: no access to {share}");
        return;
    }
    let warning = set_color(&sandbox.store(), Path::new(&share), RED, CACHED).unwrap().warning;
    assert!(warning.unwrap().contains("Trusted Sites"));
    assert_eq!(set_color(&sandbox.store(), &folder, RED, CACHED).unwrap().warning, None);
}

#[test]
fn purge_deletes_only_generated_icons() {
    let sandbox = Sandbox::new();
    let store = sandbox.store();
    store.folder_icon(RED).unwrap();
    store.swatch_icon(RED).unwrap();
    store.rainbow_icon().unwrap();
    assert_eq!(store.list().unwrap().len(), 1);
    let mine = store.icons_dir().join("my own.ico");
    fs::write(&mine, "x").unwrap();

    assert_eq!(store.purge_icons().unwrap(), 3);
    assert_eq!(names(&store.icons_dir()), ["my own.ico"]);
    fs::remove_file(mine).unwrap();
    assert_eq!(store.purge_icons().unwrap(), 0);
    assert!(!store.icons_dir().exists());
}

#[test]
fn waits_for_a_program_that_reads_desktop_ini() {
    const SHARE_READ: u32 = 1; // but not writing or deleting
    let sandbox = Sandbox::new();
    let store = sandbox.store();
    let folder = sandbox.folder("busy");
    let ini = folder.join("desktop.ini");
    set_color(&store, &folder, RED, CACHED).unwrap();

    let while_open = |action: &dyn Fn()| {
        let file = fs::OpenOptions::new().read(true).share_mode(SHARE_READ).open(&ini).unwrap();
        thread::scope(|scope| {
            scope.spawn(move || {
                thread::sleep(Duration::from_millis(200));
                drop(file);
            });
            action();
        });
    };
    while_open(&|| drop(set_color(&store, &folder, BLUE, CACHED).unwrap()));
    assert_eq!(current_color(&folder), Some(BLUE));
    while_open(&|| drop(reset(&folder, false).unwrap()));
    assert_eq!(names(&folder), [""; 0]);
}
