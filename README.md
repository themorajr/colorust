# folder-color

Change the color of Windows Explorer folders from the right-click menu or the command line.

![Folders in several colors on a light and a dark background](docs/images/preview.png)

- Two small native programs written in Rust. No installer, no administrator rights.
- Nothing stays running: each command does its work and exits.
- Color icons are created on your own computer. None are downloaded.
- Your existing `desktop.ini` settings, such as translated folder names, are kept.
- Works with spaces, Thai and other Unicode names, emoji and long paths.

Requires Windows 10 or 11 (x86_64).

## Install

1. Download the zip from [Releases](https://github.com/themorajr/colorust/releases) and unpack it to a folder that you will keep, for example `%LOCALAPPDATA%\Programs\folder-color`. Keep both `.exe` files together.
2. Double-click `folder-color-gui.exe` and choose **Yes**. It creates the color icons on your computer and adds the menu. No folder is changed yet.
3. Right-click a folder and choose **Folder Color**.

> **Windows 11:** the menu is under **Show more options** (or press `Shift+F10`). Windows 11 only puts packaged extensions in the short menu.

The programs are not code-signed, so SmartScreen may warn about the download. Each release has a SHA-256 file to check it against.

If you move the programs later, install again. In a terminal, `folder-color install-menu` does the same and has more options.

![The Folder Color menu in Windows Explorer](docs/images/menu.png)

## Commands

| Command | What it does |
| --- | --- |
| `set <path> --color <#RRGGBB> [--portable] [--clean]` | Color a folder |
| `pick <path> [--portable] [--clean]` | Choose from the Windows color dialog |
| `reset <path>` | Go back to the default icon |
| `sync <path> [--clean]` | Recreate portable colors on this computer, for the folder and everything below it |
| `install-menu [--include-background] [--portable] [--yes]` | Add the right-click menu, optionally also for the empty space inside a folder. Asks first unless you add `--yes` |
| `uninstall-menu [--purge-cache]` | Remove the menu, optionally with the generated icons |
| `list-presets` | Show the colors of the menu |
| `list-cache` | Show the generated icons |

`set`, `pick`, `reset` and `sync` refuse drive roots and Windows system folders unless you add `--force`. In PowerShell, quote the color (`"#E53935"`) or leave out the `#`.

Exit codes: `0` success, `1` failure, `2` wrong usage.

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

```powershell
.\folder-color.exe uninstall-menu
```

Then delete the two programs. The generated icons stay in `%LOCALAPPDATA%\folder-color`, because colored folders still use them. To remove everything, reset those folders first and then delete that directory too.

## Build

```powershell
cargo test
cargo build --release
```

`tests/explorer.ps1` drives the release build through the real Windows shell. It changes the context menu of the current user, so run it on a test machine. See also the [design notes](docs/DESIGN.md) and the [manual test checklist](docs/MANUAL_TESTS.md).

## License

[MIT](LICENSE)
