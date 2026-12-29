# Manual test checklist

`cargo test`, `tests/explorer.ps1` and `tests/installer.ps1` cover most of this automatically. Run through the list on a real Windows 10 and Windows 11 desktop before a larger release.

In the commands below, `folder-color` stands for `%LOCALAPPDATA%\Programs\folder-color\folder-color.exe`.

## Install

- [ ] Open `folder-color_setup.exe` and cancel at the notice. There is no menu and no `%LOCALAPPDATA%\folder-color\icons`.
- [ ] Open it again, accept and install. Windows does not ask for an administrator. The menu is there, the icons exist, and no folder has changed.
- [ ] Uninstall it, then repeat both steps with `folder-color_setup.msi`.
- [ ] Run `folder-color install-menu --include-background` in a terminal. It asks before it installs.

## Menu

- [ ] Right-click a folder. **Folder Color** is there (Windows 11: under **Show more options**), with an icon on every entry and a separator above **Custom Color...**.
- [ ] Choose **Red**. The folder turns red within a moment, and no console window flashes.
- [ ] Choose **Blue** on the same folder. It turns blue without restarting Explorer.
- [ ] Open a folder, right-click the empty space and choose **Green**. The folder is green one level up.
- [ ] Choose **Reset Default**. The normal icon returns, and the folder has no `desktop.ini` left (`dir /a`).

## Update

- [ ] With an older version installed (1.1.0 or later), color a folder and choose **Check for Updates...**. It asks, shows a progress window and reports the new version. The folder keeps its color.
- [ ] Choose it again. It says that this is the latest version.
- [ ] Disconnect from the internet and choose it. A message explains the problem.

## Names

- [ ] Repeat with folders named `งานลูกค้า`, `my new folder`, `emoji 🎨` and `a & b (100%)`.

## Several folders

- [ ] Select 20 folders and choose **Purple**. All of them change.
- [ ] Select 5 folders and choose **Custom Color...**. One dialog opens, and all 5 get the color.
- [ ] Do it again and press **Cancel**. Nothing changes.
- [ ] Add a custom color in the dialog, close it and open it again. The color is still there.

## Downloads and Documents

- [ ] Make a copy of `%USERPROFILE%\Downloads\desktop.ini` first.
- [ ] Color **Downloads** and **Documents**. The translated names in Explorer stay the same.
- [ ] Compare `desktop.ini` with the copy: only `IconResource` differs.
- [ ] Reset both. The names stay, and `desktop.ini` still exists.

## Light and dark mode

- [ ] Color one folder `#111111` and one `#FFFFFF`. Both are easy to see in light and in dark mode, as small, medium and extra large icons.

## Portable

- [ ] Run `folder-color set <folder> --color "#E53935" --portable`. The folder has a hidden `.folder-color.json` and no `.ico` file.
- [ ] Copy the folder to another computer and run `folder-color sync <folder>` there. It turns red.
- [ ] Choose another color from the menu, then run `sync` again. The new color stays.

## Folders from the internet

- [ ] Zip a folder that has a `desktop.ini`, download the zip from the internet and unpack it with Explorer. Choosing a color asks first. **No** changes nothing; **Yes** shows the color.
- [ ] Color a folder on a NAS that you open by IP address. A message mentions Trusted Sites.

## Protection

- [ ] `folder-color set C:\ --color E53935` and `folder-color set C:\Windows --color E53935` are refused.
- [ ] Right-click the empty space of `C:\` and choose a color. A message box explains the refusal.

## Uninstall

- [ ] With a colored folder, uninstall **Folder Color** in **Settings > Apps > Installed apps**. The menu and the programs are gone, and the folder keeps its color.
- [ ] Install again for the next steps.
- [ ] Run `folder-color uninstall-menu`. The menu is gone, colored folders keep their color, and a warning mentions the kept icons.
- [ ] Other entries in the right-click menu are still there.
- [ ] Run `folder-color uninstall-menu --purge-cache`. `%LOCALAPPDATA%\folder-color\icons` is gone.
