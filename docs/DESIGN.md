# Design notes

## Two programs

Whether Windows opens a console is a fixed property of an `.exe`. A single console program would flash a black window on every menu click. A single windowed program that attaches to the parent console breaks pipes, redirection and waiting in shells. So there are two thin programs over one library: `folder-color` for terminals and `folder-color-gui` for Explorer.

## `desktop.ini`: direct editing instead of `SHGetSetFolderCustomSettings`

| | `SHGetSetFolderCustomSettings` | Direct editing (chosen) |
| --- | --- | --- |
| Other keys and sections | Up to the shell | Every other line is written back unchanged |
| Encoding | Not documented | UTF-16 LE with BOM, or the original ANSI bytes |
| Removing keys on reset | No documented way to remove all three | Exact |
| Failure halfway | Unknown | Temporary file, then replace |
| Long-term support | "May be altered or unavailable in subsequent versions" | Plain file format |

After the edit, `SHChangeNotify` refreshes open windows. That alone is not enough for a second change: Explorer remembers what it read from a `desktop.ini` for up to a minute, even if the file is deleted. `SHGetSetFolderCustomSettings` makes it forget that for all folders, so the program calls it on an empty scratch folder first. The user's file is still only edited directly.

- New files are UTF-16 LE with BOM. Existing UTF-16 BE and UTF-8 files are converted to it, because the profile API that reads `desktop.ini` does not support them.
- ANSI files stay ANSI, byte for byte. They are converted only if the icon path needs characters outside ASCII.
- `ReplaceFileW` keeps the permissions and alternate streams of the file.

## Trust

Since June 2026 (KB5103160) Explorer ignores a `desktop.ini` that carries a Mark of the Web or is on an untrusted network location.

- **Everything is created locally.** No icon ships with the program. Installing asks for consent, then generates the icons in `%LOCALAPPDATA%\folder-color\icons`. `desktop.ini` only points to them.
- **Two thin setup programs.** `folder-color_setup.exe` (Inno Setup) and `folder-color_setup.msi` (WiX) copy the programs for the current user and then run `folder-color-gui install-menu --yes`, after the user accepted the notice in `installer/notice.txt`. All menu and icon logic stays in the program itself.
- **Portable colors travel as data.** `.folder-color.json` holds a version and a color, nothing else. `sync` validates the color and creates the icon and `desktop.ini` on the new computer. An icon or path that arrives with a folder is never used.
- **A marked `desktop.ini` is replaced, not unblocked.** Unblocking would also vouch for entries that this tool did not write. After consent (a question in the GUI, `--clean` on the command line) a new file takes its place, with none of the old content. Every other `desktop.ini` keeps its settings.
- **Network trust belongs to Windows.** The program asks Windows for the security zone of the location and only reports the problem.

## Context menu

```text
HKCU\Software\Classes
  FolderColor.Menu\shell\01.Red ... 12.Update    the submenu, stored once
  Directory\shell\FolderColor                    ExtendedSubCommandsKey = FolderColor.Menu
  Directory\Background\shell\FolderColor         ExtendedSubCommandsKey = FolderColor.Menu
```

Both places share one set of commands, so the commands use `"%V"`. `%1` is not defined for a click on the background of a folder; `%V` is the folder in both cases.

The menu only stores command lines for `folder-color-gui.exe`. A packaged `IExplorerCommand` extension for the short Windows 11 menu could call the same program or library later.

## Updates

An update starts only from the menu entry or `folder-color update`. There is no timer and no check at startup.

- **GitHub Releases is the server.** The last step of a release uploads `folder-color_update.txt` with the version and the SHA-256 hashes of the setup programs. `releases/latest/download/` always leads to the newest one, without the rate limit of the GitHub API.
- **The setup program does the work.** The update runs the same kind of setup, `.exe` or `.msi`, that installed the program, without its questions. Icons, `desktop.ini` and `.folder-color.json` are not part of the setup, so an update cannot remove a color.
- **The running program steps aside.** Windows does not replace a running `.exe` but lets it move. The program moves itself to `%LOCALAPPDATA%\folder-color\update` and leaves a copy in its place, so the installation stays complete if the setup fails. The next update or uninstall deletes the moved file.
- **Trust.** The address is fixed at build time and only HTTPS is used. The hash catches damaged files, but it comes from the same place as the setup, so an update is as trustworthy as the GitHub account, like a manual download. A signature with a key kept outside GitHub would go further; `Update::verify` is the place for it.

## Many folders at once

With `MultiSelectModel = Player` Explorer starts one process per selected folder.

- **Icons:** every process writes its own temporary file and renames it. The content for a color is always the same, so it does not matter who wins.
- **Questions:** a named mutex lets one process ask. The others take over its answer if they were created within three seconds of it and before the user answered.

## Icons

Each size is drawn directly from a distance-field description, with edges snapped to whole pixels, instead of being scaled down from 256 px. Shades come from moving the HSL lightness of the requested color. The outline is lighter for very dark colors and darker for the others, so `#111111` stays visible in dark mode and `#FFFFFF` in light mode.

If the design changes in a later version, the icon file names must change too: Explorer caches icons by path.

## Dependencies

`windows` for the Win32 calls and `ico` for the file format (it brings in `png`). The `image` crate is not needed, because nothing is resized. The command line is small enough to parse by hand.

## Unsafe code

All `unsafe` blocks are in `src/win.rs`, except for the color dialog in `src/picker.rs` and WinHTTP in `src/http.rs`. Each one has a `SAFETY` comment. The rules they rely on:

- strings are NUL-terminated buffers owned by the calling function;
- output buffers are sized by a first measuring call;
- `SHCNF_FLUSH` makes `SHChangeNotify` finish before its buffer is freed;
- the mutex handle is closed exactly once, on the thread that locked it.
