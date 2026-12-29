# folder-color

Change the color of Windows Explorer folders from the right-click menu or the command line.

![Folders in several colors on a light and a dark background](docs/images/preview.png)

- Two small native programs written in Rust. No administrator rights needed.
- Nothing stays running: each command does its work and exits.
- Color icons are created on your own computer. None are downloaded.
- Updates itself from GitHub, only when you ask it to.
- Your existing `desktop.ini` settings, such as translated folder names, are kept.
- Works with spaces, Thai and other Unicode names, emoji and long paths.

Requires Windows 10 or 11 (x86_64).

## Install

1. Download [`folder-color_setup.exe`](https://github.com/themorajr/colorust/releases/latest/download/folder-color_setup.exe) and open it.
2. Read what it changes and choose **I accept**. It installs the programs, creates the color icons on your computer and adds the menu. No folder is changed yet.
3. Right-click a folder and choose **Folder Color**.

> **Windows 11:** the menu is under **Show more options** (or press `Shift+F10`). Windows 11 only puts packaged extensions in the short menu.

The setup is not code-signed, so SmartScreen may warn about the download.

[`folder-color_setup.msi`](https://github.com/themorajr/colorust/releases/latest/download/folder-color_setup.msi) installs the same thing, for tools that need an MSI package. Use one of the two, not both. Both install to `%LOCALAPPDATA%\Programs\folder-color`, for your user account only.

![The Folder Color menu in Windows Explorer](docs/images/menu.png)

## Commands

Run these in a terminal with `%LOCALAPPDATA%\Programs\folder-color\folder-color.exe`.

| Command | What it does |
| --- | --- |
| `set <path> --color <#RRGGBB> [--portable] [--clean]` | Color a folder |
| `pick <path> [--portable] [--clean]` | Choose from the Windows color dialog |
| `reset <path>` | Go back to the default icon |
| `sync <path> [--clean]` | Recreate portable colors on this computer, for the folder and everything below it |
| `install-menu [--include-background] [--portable] [--yes]` | Add the right-click menu, optionally also for the empty space inside a folder. Asks first unless you add `--yes` |
| `uninstall-menu [--purge-cache]` | Remove the menu, optionally with the generated icons |
| `update [--yes]` | Look for a new version and install it. Asks first unless you add `--yes` |
| `list-presets` | Show the colors of the menu |
| `list-cache` | Show the generated icons |

`set`, `pick`, `reset` and `sync` refuse drive roots and Windows system folders unless you add `--force`. In PowerShell, quote the color (`"#E53935"`) or leave out the `#`.

Exit codes: `0` success, `1` failure, `2` wrong usage.

## Update

Right-click a folder and choose **Folder Color > Check for Updates...**, or run `folder-color update`. If there is a new version, it asks, downloads the setup program from [GitHub Releases](https://github.com/themorajr/colorust/releases), checks its SHA-256 hash and installs it. Colored folders keep their color.

Version 1.0.2 and older have no update entry. Install the [latest setup](https://github.com/themorajr/colorust/releases/latest/download/folder-color_setup.exe) over them once.

## Take colors to another computer

The icons are stored on your computer, so a copied folder has no color elsewhere. To take the color along:

1. Color the folder with `--portable`. This also saves the color in a small hidden file, `.folder-color.json`, inside the folder. To make the menu do this every time, install it with `install-menu --portable`.
2. On the other computer, run `folder-color sync <path>`. It creates fresh icons and settings there, for the folder and everything below it.

## Folders from the internet

Since the June 2026 update, Windows [ignores `desktop.ini` files from sources it does not trust](https://support.microsoft.com/topic/f105e47a-3bfb-4e64-b757-767cfcdce07a), such as downloaded files and some network locations.

- **Colors that you set are not affected**, because folder-color creates `desktop.ini` and the icon on your computer.
- **A folder with a downloaded `desktop.ini`** needs your permission first. The menu asks whether to replace the file with a new one and lists the settings that this removes. On the command line, add `--clean`.
- **A network location that Windows does not trust** may not show the color at all. folder-color tells you when that is the case. If you trust the server, add it to Trusted Sites in Windows.

## Good to know

- `reset` removes the icon setting. If a folder had another custom icon before you colored it, that icon does not come back.
- Explorer hides the menu when more than 100 folders are selected.
- With several folders selected, **Custom Color...** and other questions appear once, and the answer applies to all of them.

## Uninstall

Open **Settings > Apps > Installed apps** and uninstall **Folder Color**. This removes the programs and the menu.

The generated icons stay in `%LOCALAPPDATA%\folder-color`, because colored folders still use them. To remove everything, reset those folders before you uninstall, and delete that directory afterwards.

## Build

```powershell
cargo test
cargo build --release
./installer/build.ps1   # needs Inno Setup 6 and WiX Toolset 3
```

`tests/explorer.ps1` drives the release build through the real Windows shell, and `tests/installer.ps1` installs, updates and removes both setup programs. They change the context menu of the current user, so run them on a test machine. See also the [design notes](docs/DESIGN.md) and the [manual test checklist](docs/MANUAL_TESTS.md).

## License

[MIT](LICENSE)
