//! The Explorer context menu, registered per user.
//!
//! ```text
//! HKCU\Software\Classes
//!   FolderColor.Menu\shell\01.Red ... 12.Update       the submenu, stored once
//!   Directory\shell\FolderColor                       right-click on a folder
//!   Directory\Background\shell\FolderColor            right-click inside a folder
//!     ExtendedSubCommandsKey = FolderColor.Menu
//! ```
//!
//! The submenu is shared, so its commands must work from both places. `%1` is
//! only defined for a clicked item, while `%V` is the folder in both cases.

use crate::cache::Store;
use crate::color::PRESETS;
use crate::error::{Error, Result};
use crate::win;
use std::path::Path;

const SUBMENU: &str = "FolderColor.Menu";
const ON_FOLDER: &str = r"Directory\shell\FolderColor";
const ON_BACKGROUND: &str = r"Directory\Background\shell\FolderColor";
const ECF_SEPARATORBEFORE: u32 = 0x20;

/// The menu below a registry path relative to `HKCU`.
pub struct Menu {
    classes: String,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    pub include_background: bool,
    pub portable: bool,
}

impl Default for Menu {
    fn default() -> Self {
        Self::at(r"Software\Classes")
    }
}

impl Menu {
    pub fn at(classes: &str) -> Self {
        Self { classes: classes.into() }
    }

    /// Registers the menu, replacing an earlier registration.
    pub fn install(&self, store: &Store, gui_exe: &Path, options: Options) -> Result<()> {
        let exe = command_path(gui_exe)?;
        self.uninstall()?;
        let result = self.write(store, exe, options);
        if result.is_err() {
            // Do not leave half a menu behind.
            let _ = self.uninstall();
        }
        win::notify_menus_changed();
        result
    }

    /// Removes the keys that `install` creates, and nothing else.
    pub fn uninstall(&self) -> Result<()> {
        for key in [ON_FOLDER, ON_BACKGROUND, SUBMENU] {
            win::reg_delete_tree(&self.key(key))?;
        }
        win::notify_menus_changed();
        Ok(())
    }

    /// The options of the current registration, or `None` without a menu.
    pub fn installed_options(&self) -> Option<Options> {
        let first = self.key(&format!(r"{SUBMENU}\shell\01.{}\command", PRESETS[0].0));
        let command = win::reg_get_string(&first, "")?;
        Some(Options {
            include_background: win::reg_value_exists(&self.key(ON_BACKGROUND), "MUIVerb"),
            portable: command.contains(" --portable "),
        })
    }

    fn write(&self, store: &Store, exe: &str, options: Options) -> Result<()> {
        let portable = if options.portable { " --portable" } else { "" };
        let item = |index: usize, name: &str, label: &str, icon: &str, arguments: &str| {
            // Explorer sorts the submenu by key name.
            let key = self.key(&format!(r"{SUBMENU}\shell\{index:02}.{name}"));
            win::reg_set_string(&key, "MUIVerb", label)?;
            win::reg_set_string(&key, "Icon", icon)?;
            win::reg_set_string(&key, "MultiSelectModel", "Player")?;
            let command = format!(r#""{exe}" {arguments}"#);
            win::reg_set_string(&format!(r"{key}\command"), "", &command)?;
            Ok(key)
        };

        for (i, (name, color)) in PRESETS.into_iter().enumerate() {
            // Prepared now, so that the first click is as fast as later ones.
            store.folder_icon(color)?;
            let icon = store.swatch_icon(color)?.display().to_string();
            // Without '#', which some shells treat as a comment.
            let arguments = format!(r#"set --color {}{portable} "%V""#, color.slug());
            item(i + 1, name, name, &icon, &arguments)?;
        }
        let next = PRESETS.len() + 1;
        let icon = store.rainbow_icon()?.display().to_string();
        let pick = format!(r#"pick{portable} "%V""#);
        let custom = item(next, "Custom", "Custom Color...", &icon, &pick)?;
        win::reg_set_dword(&custom, "CommandFlags", ECF_SEPARATORBEFORE)?;
        // The stock Windows folder.
        let stock = r"%SystemRoot%\System32\imageres.dll,-3";
        item(next + 1, "Reset", "Reset Default", stock, r#"reset "%V""#)?;
        // Two arrows in a circle. This entry has nothing to do with the folder, so
        // hide it when several are selected instead of starting it for each one.
        let arrows = r"%SystemRoot%\System32\shell32.dll,-239";
        let update = item(next + 2, "Update", "Check for Updates...", arrows, "update")?;
        win::reg_set_dword(&update, "CommandFlags", ECF_SEPARATORBEFORE)?;
        win::reg_set_string(&update, "MultiSelectModel", "Single")?;

        // The entry points come last: the menu shows up only once it is complete.
        let icon = store.folder_icon(PRESETS[5].1)?.display().to_string();
        let mut places = vec![ON_FOLDER];
        if options.include_background {
            places.push(ON_BACKGROUND);
        }
        for place in places {
            let key = self.key(place);
            win::reg_set_string(&key, "MUIVerb", "Folder Color")?;
            win::reg_set_string(&key, "Icon", &icon)?;
            win::reg_set_string(&key, "MultiSelectModel", "Player")?;
            win::reg_set_string(&key, "ExtendedSubCommandsKey", SUBMENU)?;
        }
        Ok(())
    }

    fn key(&self, relative: &str) -> String {
        format!(r"{}\{relative}", self.classes)
    }
}

/// Checks that `exe` can be embedded, quoted, in a registry command.
fn command_path(exe: &Path) -> Result<&str> {
    let shown = exe.display();
    if !exe.is_absolute() || !exe.is_file() {
        return Err(Error::new(format!(
            "{shown} not found: keep folder-color.exe and folder-color-gui.exe together"
        )));
    }
    match exe.to_str() {
        // Explorer would expand '%' as a placeholder. Quotes cannot occur in a
        // Windows path, but the check costs nothing.
        Some(s) if !s.contains(['%', '"']) => Ok(s),
        _ => Err(Error::new(format!(
            "cannot register {shown}: move the program to a folder without special characters such as %"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_path_is_validated() {
        assert!(command_path(Path::new("folder-color-gui.exe")).is_err());
        assert!(command_path(Path::new(r"C:\missing\folder-color-gui.exe")).is_err());
        assert!(command_path(&std::env::current_exe().unwrap()).is_ok());

        let dir = std::env::temp_dir().join(format!("fc 100% {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("folder-color-gui.exe");
        std::fs::write(&exe, "").unwrap();
        let error = command_path(&exe).unwrap_err().to_string();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(error.contains("special characters"), "{error}");
    }
}
