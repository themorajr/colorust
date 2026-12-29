//! Installs the menu below a scratch registry key and reads it back with
//! `reg.exe`, independently of the code under test.

use folder_color::cache::Store;
use folder_color::menu::{Menu, Options};
use std::path::Path;
use std::process::Command;

fn query(key: &str) -> Option<String> {
    let output =
        Command::new("reg").args(["query", &format!(r"HKCU\{key}"), "/s"]).output().unwrap();
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

#[test]
fn install_and_uninstall() {
    let root = format!(r"Software\FolderColorTest-{}", std::process::id());
    let classes = format!(r"{root}\Classes");
    let dir = std::env::temp_dir().join(format!("folder color menu {}", std::process::id()));
    let store = Store::at(dir.join("store"));
    let menu = Menu::at(&classes);
    let exe = env!("CARGO_BIN_EXE_folder-color-gui");

    // A verb of another program must survive.
    let other = format!(r"HKCU\{classes}\Directory\shell\OtherTool");
    assert!(Command::new("reg").args(["add", &other, "/f"]).output().unwrap().status.success());

    menu.install(&store, Path::new(exe), Options { include_background: true, portable: true })
        .unwrap();
    let submenu = query(&format!(r"{classes}\FolderColor.Menu")).unwrap();
    assert!(
        submenu.contains(&format!(r#""{exe}" set --color e53935 --portable "%V""#)),
        "{submenu}"
    );
    assert!(submenu.contains(&format!(r#""{exe}" pick --portable "%V""#)));
    assert!(submenu.contains(&format!(r#""{exe}" reset "%V""#)));
    assert!(submenu.contains(&format!("\"{exe}\" update\r\n")), "{submenu}");
    assert_eq!(submenu.matches("0x20").count(), 2);
    assert_eq!(submenu.matches("MUIVerb").count(), 12);
    assert_eq!(submenu.matches("Icon").count(), 12);
    assert_eq!(submenu.matches("Player").count(), 11);
    for place in [r"Directory\shell", r"Directory\Background\shell"] {
        let entry = query(&format!(r"{classes}\{place}\FolderColor")).unwrap();
        assert!(entry.contains("ExtendedSubCommandsKey") && entry.contains("FolderColor.Menu"));
        assert!(entry.contains("Player"));
    }

    let installed = Options { include_background: true, portable: true };
    assert_eq!(menu.installed_options(), Some(installed));

    // Installing again without the option removes the background entry.
    menu.install(&store, Path::new(exe), Options::default()).unwrap();
    assert!(query(&format!(r"{classes}\Directory\Background\shell\FolderColor")).is_none());
    assert!(!query(&format!(r"{classes}\FolderColor.Menu")).unwrap().contains("--portable"));
    assert_eq!(menu.installed_options(), Some(Options::default()));

    menu.uninstall().unwrap();
    menu.uninstall().unwrap();
    assert_eq!(menu.installed_options(), None);
    let left = query(&classes).unwrap();
    assert!(!left.contains("FolderColor.Menu") && !left.contains(r"shell\FolderColor"), "{left}");
    assert!(left.contains("OtherTool"));

    Command::new("reg").args(["delete", &format!(r"HKCU\{root}"), "/f"]).output().unwrap();
    let _ = std::fs::remove_dir_all(dir);
}
