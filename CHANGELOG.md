# Changelog

## 1.1.0

- **New: update from the menu.** Choose **Folder Color > Check for Updates...**. If there is a new version, one click downloads and installs it. In a terminal, use `folder-color update`.
- Colored folders keep their color, and the menu keeps its options.
- The program goes online only when you ask it to look for an update. Nothing runs in the background.

**This version has to be installed by hand once,** because older versions have no update entry: open `folder-color_setup.exe`. `folder-color_setup.msi` installs the same thing for tools that need an MSI package. Use the same kind that you used before.

## 1.0.2

- Changing the color of a folder again now shows at once. Before, Explorer could keep the old color for about a minute.

**To install or update:** open `folder-color_setup.exe`. `folder-color_setup.msi` installs the same thing for tools that need an MSI package. Use the same kind that you used before.

## 1.0.1

- **New: a normal setup program.** Download `folder-color_setup.exe`, open it, accept, and the menu is ready. There is no zip to unpack any more.
- `folder-color_setup.msi` installs the same thing for tools that need an MSI package. Use one of the two, not both.
- Uninstall from **Settings > Apps > Installed apps**. Colored folders keep their color.
- No administrator rights are needed.
- Changing a folder now waits a moment when another program is reading its `desktop.ini`, instead of failing.

**If you used the 1.0.0 zip:** just run the setup. It moves the menu to the installed programs, and you can delete the old files afterwards.

On Windows 11 the menu is under **Show more options** (`Shift+F10`). The setup is not code-signed, so SmartScreen may show a warning.

## 1.0.0

First release.

- Color any folder from the Explorer right-click menu or the command line, with nine presets or any color from the Windows color dialog.
- Every icon is created on your own computer, after you agree to it.
- `--portable` saves the color in a small `.folder-color.json`, and `sync` recreates it on another computer.
- Asks before it replaces a `desktop.ini` that came from the internet, which Windows ignores since June 2026.
- Existing `desktop.ini` settings are kept, and `reset` restores the default icon.
- Works on several folders at once, and with Thai, emoji and long names.
- Nothing runs in the background, and no administrator rights are needed.

**To install:** unpack the zip, keep both programs together, double-click `folder-color-gui.exe` and choose **Yes**. On Windows 11 the menu is under **Show more options** (`Shift+F10`).

The programs are not code-signed, so SmartScreen may show a warning.
