#requires -Version 7
<#
Drives the release build through the real Windows shell: the command line, the
registered context menu, the color dialog and an open Explorer window.

It installs and removes the context menu of the current user. With -Screenshots
it also restarts Explorer, moves the mouse and switches the theme. Use it on CI or
a test machine only.
#>
param(
    [Parameter(Mandatory)] [string] $Bin,
    [string] $Screenshots
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false

$cli = Join-Path (Resolve-Path $Bin) 'folder-color.exe'
$gui = Join-Path (Resolve-Path $Bin) 'folder-color-gui.exe'
$root = Join-Path ([IO.Path]::GetPathRoot($env:SystemRoot)) 'folder color ทดสอบ'

Add-Type @'
using System;
using System.Collections.Generic;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text;

[ComImport, Guid("000214E6-0000-0000-C000-000000000046"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IShellFolder {
    void ParseDisplayName(IntPtr hwnd, IntPtr bc, [MarshalAs(UnmanagedType.LPWStr)] string name, IntPtr eaten, out IntPtr pidl, IntPtr attributes);
    void EnumObjects(IntPtr hwnd, int flags, out IntPtr list);
    void BindToObject(IntPtr pidl, IntPtr bc, ref Guid iid, out IShellFolder folder);
    void BindToStorage(IntPtr pidl, IntPtr bc, ref Guid iid, out IntPtr obj);
    [PreserveSig] int CompareIDs(IntPtr l, IntPtr a, IntPtr b);
    void CreateViewObject(IntPtr hwnd, ref Guid iid, out IntPtr obj);
    void GetAttributesOf(int count, IntPtr[] pidls, ref uint attributes);
    void GetUIObjectOf(IntPtr hwnd, int count, [MarshalAs(UnmanagedType.LPArray)] IntPtr[] pidls, ref Guid iid, IntPtr reserved, [MarshalAs(UnmanagedType.Interface)] out object obj);
}

[ComImport, Guid("000214f4-0000-0000-c000-000000000046"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IContextMenu2 {
    [PreserveSig] int QueryContextMenu(IntPtr menu, uint index, uint first, uint last, uint flags);
    [PreserveSig] int InvokeCommand(ref InvokeInfo info);
    [PreserveSig] int GetCommandString(IntPtr id, uint type, IntPtr reserved, IntPtr name, uint max);
    [PreserveSig] int HandleMenuMsg(uint msg, IntPtr w, IntPtr l);
}

[StructLayout(LayoutKind.Sequential)]
struct InvokeInfo {
    public int Size; public int Mask; public IntPtr Hwnd; public IntPtr Verb;
    public IntPtr Parameters; public IntPtr Directory; public int Show; public int HotKey; public IntPtr Icon;
}

[StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
struct ShFileInfo {
    public IntPtr Icon; public int Index; public uint Attributes;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 260)] public string DisplayName;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 80)] public string TypeName;
}

[StructLayout(LayoutKind.Sequential)]
struct MenuItemInfo {
    public int Size; public uint Mask; public uint Type; public uint State; public uint Id;
    public IntPtr SubMenu; public IntPtr Checked; public IntPtr Unchecked; public IntPtr Data;
    public IntPtr Text; public uint Length; public IntPtr Bitmap;
}

public static class Shell {
    [DllImport("shell32", CharSet = CharSet.Unicode, PreserveSig = false)]
    static extern void SHParseDisplayName(string name, IntPtr bc, out IntPtr pidl, uint attributes, out uint result);
    [DllImport("shell32", PreserveSig = false)]
    static extern void SHBindToObject(IntPtr parent, IntPtr pidl, IntPtr bc, ref Guid iid, out IShellFolder folder);
    [DllImport("shell32")] static extern IntPtr ILFindLastID(IntPtr pidl);
    [DllImport("shell32", CharSet = CharSet.Unicode)]
    static extern IntPtr SHGetFileInfo(string path, uint attributes, ref ShFileInfo info, int size, uint flags);
    [DllImport("user32")] static extern IntPtr CreatePopupMenu();
    [DllImport("user32")] static extern int GetMenuItemCount(IntPtr menu);
    [DllImport("user32", CharSet = CharSet.Unicode)] static extern bool GetMenuItemInfo(IntPtr menu, uint item, bool byPosition, ref MenuItemInfo info);
    [DllImport("user32")] public static extern bool DestroyIcon(IntPtr icon);
    [DllImport("user32", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr hwnd, StringBuilder text, int max);
    [DllImport("user32", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr hwnd, StringBuilder text, int max);
    [DllImport("user32")] static extern bool SetCursorPos(int x, int y);
    [DllImport("user32")] static extern void mouse_event(uint flags, int x, int y, uint data, IntPtr extra);
    [DllImport("user32")] static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32")] static extern bool PostMessage(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    delegate bool EnumProc(IntPtr hwnd, IntPtr l);
    [DllImport("user32")] static extern bool EnumWindows(EnumProc proc, IntPtr l);
    [DllImport("user32")] public static extern bool SetProcessDPIAware();

    static Guid folderId = new Guid("000214E6-0000-0000-C000-000000000046");
    static Guid menuId = new Guid("000214e4-0000-0000-c000-000000000046");

    static IShellFolder Bind(string path) {
        SHParseDisplayName(path, IntPtr.Zero, out var pidl, 0, out _);
        SHBindToObject(IntPtr.Zero, pidl, IntPtr.Zero, ref folderId, out var folder);
        return folder;
    }

    static IContextMenu2 Menu(string parent, string[] paths) {
        var folder = Bind(parent);
        var items = paths.Select(p => {
            SHParseDisplayName(p, IntPtr.Zero, out var pidl, 0, out _);
            return ILFindLastID(pidl);
        }).ToArray();
        folder.GetUIObjectOf(IntPtr.Zero, items.Length, items, ref menuId, IntPtr.Zero, out var menu);
        return (IContextMenu2)menu;
    }

    static List<(string Text, MenuItemInfo Info)> Items(IntPtr menu) {
        var items = new List<(string, MenuItemInfo)>();
        for (uint i = 0; i < GetMenuItemCount(menu); i++) {
            var buffer = Marshal.AllocHGlobal(1024);
            Marshal.WriteInt16(buffer, 0);
            // MIIM_STRING | MIIM_SUBMENU | MIIM_ID | MIIM_FTYPE | MIIM_BITMAP
            var info = new MenuItemInfo { Size = Marshal.SizeOf<MenuItemInfo>(), Mask = 0x40 | 0x4 | 0x2 | 0x100 | 0x80, Text = buffer, Length = 512 };
            GetMenuItemInfo(menu, i, true, ref info);
            items.Add(((info.Type & 0x800) != 0 ? "-" : Marshal.PtrToStringUni(buffer), info));
        }
        return items;
    }

    [DllImport("user32", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string cls, string title);
    [DllImport("user32")] static extern IntPtr SendMessage(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int L, T, R, B; }
    [DllImport("user32")] static extern bool GetMenuItemRect(IntPtr hwnd, IntPtr menu, uint item, out Rect rect);

    public static void Hover(int x, int y) => SetCursorPos(x, y);

    /// Clicks with the left (2) or right (8) button.
    public static void Click(int x, int y, uint button) {
        SetCursorPos(x, y);
        mouse_event(button, 0, 0, 0, IntPtr.Zero);
        mouse_event(button * 2, 0, 0, 0, IntPtr.Zero);
    }

    /// Items of every open popup menu on the desktop, as "text|x|y".
    public static string[] OpenMenus() {
        var found = new List<string>();
        for (var w = FindWindowEx(IntPtr.Zero, IntPtr.Zero, "#32768", null); w != IntPtr.Zero; w = FindWindowEx(IntPtr.Zero, w, "#32768", null)) {
            if (!IsWindowVisible(w)) continue;
            var menu = SendMessage(w, 0x1E1, IntPtr.Zero, IntPtr.Zero); // MN_GETHMENU
            var items = Items(menu);
            for (int i = 0; i < items.Count; i++) {
                GetMenuItemRect(IntPtr.Zero, menu, (uint)i, out var r);
                found.Add($"{items[i].Text}|{(r.L + r.R) / 2}|{(r.T + r.B) / 2}");
            }
        }
        return found.ToArray();
    }

    static (IContextMenu2, List<(string Text, MenuItemInfo Info)>) Open(string parent, string[] paths) {
        var menu = Menu(parent, paths);
        var popup = CreatePopupMenu();
        menu.QueryContextMenu(popup, 0, 1, 0x7fff, 0);
        var items = Items(popup);
        int index = items.FindIndex(i => i.Text == "Folder Color");
        if (index < 0) return (menu, null);
        var sub = items[index].Info.SubMenu;
        menu.HandleMenuMsg(0x117, sub, (IntPtr)index); // WM_INITMENUPOPUP
        return (menu, Items(sub));
    }

    /// The labels below "Folder Color"; "+" marks an item with an icon.
    public static string[] Submenu(string parent, string[] paths) {
        var (_, items) = Open(parent, paths);
        return items?.Select(i => i.Text + (i.Info.Bitmap != IntPtr.Zero ? "+" : "")).ToArray() ?? new string[0];
    }

    public static void Invoke(string parent, string[] paths, string label) {
        var (menu, items) = Open(parent, paths);
        var id = items.First(i => i.Text == label).Info.Id;
        var info = new InvokeInfo { Size = Marshal.SizeOf<InvokeInfo>(), Verb = (IntPtr)(id - 1), Show = 1 };
        Marshal.ThrowExceptionForHR(menu.InvokeCommand(ref info));
    }

    /// The icon that the shell shows for a folder. Free it with DestroyIcon.
    public static IntPtr FolderIcon(string path) {
        var info = new ShFileInfo();
        SHGetFileInfo(path, 0, ref info, Marshal.SizeOf<ShFileInfo>(), 0x100); // SHGFI_ICON
        return info.Icon;
    }

    /// Visible windows of the given processes, as "class|title|text|handle".
    public static string[] Windows(int[] pids) {
        var found = new List<string>();
        EnumWindows((hwnd, _) => {
            GetWindowThreadProcessId(hwnd, out var pid);
            if (IsWindowVisible(hwnd) && pids.Contains((int)pid)) {
                var title = new StringBuilder(256); GetWindowText(hwnd, title, 256);
                var name = new StringBuilder(256); GetClassName(hwnd, name, 256);
                var text = new StringBuilder(1024);
                for (var c = FindWindowEx(hwnd, IntPtr.Zero, "Static", null); c != IntPtr.Zero; c = FindWindowEx(hwnd, c, "Static", null)) {
                    var part = new StringBuilder(1024); GetWindowText(c, part, 1024); text.Append(part);
                }
                found.Add($"{name}|{title}|{text}|{hwnd}");
            }
            return true;
        }, IntPtr.Zero);
        return found.ToArray();
    }

    /// How many 32-bit pixels are close to a color.
    public static int CountPixels(IntPtr data, int length, int rgb) {
        var pixels = new int[length];
        Marshal.Copy(data, pixels, 0, length);
        return pixels.Count(p => Near(p, rgb, 16) && Near(p, rgb, 8) && Near(p, rgb, 0));
    }

    static bool Near(int a, int b, int shift) => Math.Abs((a >> shift & 255) - (b >> shift & 255)) < 28;

    /// Presses OK (1), Cancel (2), Yes (6) or No (7) in a dialog.
    public static void Press(long hwnd, int button) => PostMessage((IntPtr)hwnd, 0x111, (IntPtr)button, IntPtr.Zero);
}
'@
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
[void][Shell]::SetProcessDPIAware()

function Check([bool] $ok, [string] $what) {
    if (-not $ok) { throw "FAILED: $what" }
    Write-Host "ok  $what"
}

function Wait-For([scriptblock] $condition, [string] $what, [int] $seconds = 20) {
    $deadline = (Get-Date).AddSeconds($seconds)
    while (-not (& $condition)) {
        if ((Get-Date) -gt $deadline) {
            $open = [Shell]::Windows([int[]]@(Get-Process folder-color-gui -ErrorAction Ignore | ForEach-Object Id))
            throw "FAILED: timed out waiting for: $what`
Open windows: $($open -join '; ')"
        }
        Start-Sleep -Milliseconds 100
    }
    Write-Host "ok  $what"
}

# Reads without getting in the way of the program, which may be writing right now.
function Read-Ini([string] $folder) {
    foreach ($try in 1..50) {
        try {
            $file = [IO.File]::Open((Join-Path $folder 'desktop.ini'), 'Open', 'Read', 'ReadWrite, Delete')
            try { return [IO.StreamReader]::new($file, $true).ReadToEnd() } finally { $file.Dispose() }
        } catch [IO.FileNotFoundException] {
            return ''
        } catch [IO.IOException], [UnauthorizedAccessException] {
            Start-Sleep -Milliseconds 20
        }
    }
    throw "FAILED: cannot read desktop.ini in $folder"
}

# The color in the middle of the icon that the shell shows for a folder.
function Get-IconColor([string] $folder) {
    $handle = [Shell]::FolderIcon($folder)
    $bitmap = [Drawing.Icon]::FromHandle($handle).ToBitmap()
    $color = $bitmap.GetPixel($bitmap.Width / 2, $bitmap.Height * 0.6)
    [void][Shell]::DestroyIcon($handle)
    '{0:x2}{1:x2}{2:x2}' -f $color.R, $color.G, $color.B
}

function Test-Near([string] $a, [string] $b) {
    foreach ($i in 0, 2, 4) {
        $d = [Convert]::ToInt32($a.Substring($i, 2), 16) - [Convert]::ToInt32($b.Substring($i, 2), 16)
        if ([Math]::Abs($d) -gt 24) { return $false }
    }
    $true
}

function Save-Screen([string] $name) {
    if (-not $Screenshots) { return }
    New-Item -ItemType Directory -Force $Screenshots | Out-Null
    $area = [Windows.Forms.SystemInformation]::VirtualScreen
    $bitmap = [Drawing.Bitmap]::new($area.Width, $area.Height)
    $graphics = [Drawing.Graphics]::FromImage($bitmap)
    $graphics.CopyFromScreen($area.Location, [Drawing.Point]::Empty, $area.Size)
    $bitmap.Save((Join-Path (Resolve-Path $Screenshots) "$name.png"))
    $graphics.Dispose(); $bitmap.Dispose()
}

# How much of the screen has a color.
function Get-PixelCount([string] $color) {
    $area = [Windows.Forms.SystemInformation]::VirtualScreen
    $bitmap = [Drawing.Bitmap]::new($area.Width, $area.Height)
    $graphics = [Drawing.Graphics]::FromImage($bitmap)
    $graphics.CopyFromScreen($area.Location, [Drawing.Point]::Empty, $area.Size)
    $all = [Drawing.Rectangle]::new(0, 0, $area.Width, $area.Height)
    $data = $bitmap.LockBits($all, 'ReadOnly', 'Format32bppRgb')
    [Shell]::CountPixels($data.Scan0, $area.Width * $area.Height, [Convert]::ToInt32($color, 16))
    $bitmap.UnlockBits($data)
    $graphics.Dispose(); $bitmap.Dispose()
}

function New-Folders([string[]] $names) {
    $names | ForEach-Object { (New-Item -ItemType Directory -Force (Join-Path $root $_)).FullName }
}

# The center of an item in any open menu.
function Find-MenuItem([string] $label) {
    foreach ($item in [Shell]::OpenMenus()) {
        $text, $x, $y = $item -split '\|'
        if ($text -eq $label) { return [int]$x, [int]$y }
    }
}

function Open-Window([string] $folder) {
    Start-Process explorer.exe "`"$folder`""
    $shell = New-Object -ComObject Shell.Application
    $find = { $shell.Windows() | Where-Object { $_.Document.Folder.Self.Path -eq $folder } | Select-Object -First 1 }
    Wait-For { & $find } "a window opens on $folder"
    Start-Sleep 3
    & $find
}

$classicMenu = 'HKCU:\Software\Classes\CLSID\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}'
if (Test-Path -LiteralPath $root) { throw "$root already exists" }
New-Item -ItemType Directory $root | Out-Null
$explorer = $null
try {
    Write-Host "`n== Command line"
    $a, $b, $c = New-Folders 'red', 'โฟลเดอร์ งาน', 'emoji 🎨'
    & $cli set $a --color '#E53935'
    Check ($LASTEXITCODE -eq 0) 'set succeeds'
    Check (Test-Near (Get-IconColor $a) 'e53935') 'the shell shows red'
    & $cli set $b --color 1e88e5
    Check (Test-Near (Get-IconColor $b) '1e88e5') 'the shell shows blue on a Thai name'
    & $cli set $c --color 43a047 --portable
    $copy = (New-Folders 'copy 🎨/inside')
    Copy-Item -LiteralPath (Join-Path $c '.folder-color.json') $copy -Force
    & $cli sync (Join-Path $root 'copy 🎨')
    Check ($LASTEXITCODE -eq 0) 'sync succeeds'
    Check (Test-Near (Get-IconColor $copy) '43a047') 'the shell shows the synced color'
    & $cli set $env:SystemRoot --color e53935 2>$null
    Check ($LASTEXITCODE -eq 1) 'a system folder is refused with exit code 1'
    & $cli set $a 2>$null
    Check ($LASTEXITCODE -eq 2) 'bad usage gives exit code 2'
    Check ((& $cli list-presets).Count -eq 9) 'list-presets can be piped'
    & $cli reset $a
    Check (-not (Test-Path -LiteralPath (Join-Path $a 'desktop.ini'))) 'reset removes desktop.ini'

    Write-Host "`n== Context menu"
    '' | & $cli install-menu --include-background 2>$null
    Check ($LASTEXITCODE -eq 1 -and -not [Shell]::Submenu($root, @($a))) 'install-menu needs consent'
    & $cli install-menu --include-background --yes
    Check ($LASTEXITCODE -eq 0) 'install-menu succeeds'
    $expected = 'Red+ Orange+ Yellow+ Green+ Teal+ Blue+ Purple+ Pink+ Slate+ - Custom Color...+ Reset Default+ - Check for Updates...+'
    $labels = [Shell]::Submenu($root, @($a)) -join ' '
    Check ($labels -eq $expected) "menu on a folder: $labels"

    $many = New-Folders (1..20 | ForEach-Object { "งาน $_" })
    [Shell]::Invoke($root, $many, 'Purple')
    Wait-For { -not ($many | Where-Object { (Read-Ini $_) -notmatch 'folder_8e24aa\.ico' }) } 'Purple on 20 selected folders'
    [Shell]::Invoke($root, $many, 'Reset Default')
    Wait-For { -not ($many | Where-Object { Read-Ini $_ }) } 'Reset Default on 20 selected folders'

    Write-Host "`n== Color dialog"
    function Get-Gui { @(Get-Process folder-color-gui -ErrorAction Ignore) }
    function Get-Dialogs { @([Shell]::Windows([int[]]@(Get-Gui | ForEach-Object Id))) }
    function Press-Button([int] $button) {
        [Shell]::Press([long](@(Get-Dialogs)[0] -split '\|')[-1], $button)
    }
    $few = $many[0..4]
    [Shell]::Invoke($root, $few, 'Custom Color...')
    Wait-For { @(Get-Gui).Count -eq 5 -and @(Get-Dialogs).Count -ge 1 } 'the dialog opens'
    Start-Sleep 1
    Save-Screen 'dialog'
    $dialogs = @(Get-Dialogs)
    Check ($dialogs.Count -eq 1) "five folders share one dialog: $dialogs"
    Press-Button 1
    Wait-For { -not (Get-Gui) } 'all five processes finish'
    Check (-not ($few | Where-Object { (Read-Ini $_) -notmatch 'folder_1e88e5\.ico' })) 'all five folders get the color'

    $process = Start-Process $gui -ArgumentList 'set', '--color', 'e53935', 'C:\' -PassThru
    Wait-For { @(Get-Dialogs).Count -eq 1 } 'an error is shown in a message box'
    Save-Screen 'error'
    Press-Button 2
    Check ($process.WaitForExit(5000) -and $process.ExitCode -eq 1) 'and the exit code is 1'

    # The update itself is part of installer.ps1. This copy is not installed.
    [Shell]::Invoke($root, $few, 'Check for Updates...')
    Wait-For { @(Get-Gui).Count -eq 5 -and @(Get-Dialogs).Count -ge 1 } 'the update entry starts the program'
    Start-Sleep 1
    Check (@(Get-Dialogs).Count -eq 1) 'once for five selected folders'
    Check (@(Get-Dialogs)[0] -like '*was not installed with the setup program*') 'which explains why it cannot update'
    Save-Screen 'update'
    Press-Button 2
    Wait-For { -not (Get-Gui) } 'and closes'

    Start-Process $gui
    Wait-For { @(Get-Dialogs).Count -eq 1 } 'a double-click offers to install'
    Save-Screen 'install'
    Press-Button 7
    Wait-For { -not (Get-Gui) } 'and No closes it'

    Write-Host "`n== Downloaded folder"
    $ini = Join-Path $a 'desktop.ini'
    foreach ($answer in 7, 6) { # No, then Yes
        & $cli reset $a | Out-Null
        [IO.File]::WriteAllText($ini, "[.ShellClassInfo]`r`nInfoTip=x`r`n")
        Set-Content -LiteralPath $ini -Stream Zone.Identifier "[ZoneTransfer]`r`nZoneId=3"
        [Shell]::Invoke($root, @($a), 'Red')
        Wait-For { @(Get-Dialogs).Count -eq 1 } 'the user is asked first'
        Save-Screen 'clean'
        Press-Button $answer
        Wait-For { -not (Get-Gui) } 'the program finishes'
        $marked = [bool](Get-Item -LiteralPath $ini -Force -Stream Zone.Identifier -ErrorAction Ignore)
        $colored = (Read-Ini $a) -match 'folder_e53935\.ico'
        if ($answer -eq 7) { Check ($marked -and -not $colored) 'No changes nothing' }
        else { Check (-not $marked -and $colored) 'Yes replaces the file and sets the color' }
    }

    if ($Screenshots) {
        Write-Host "`n== Explorer window"
        # Windows 11 shows the classic menu at once with this key.
        New-Item -Force "$classicMenu\InprocServer32" -Value '' | Out-Null
        Get-Process explorer | Stop-Process -Force
        Wait-For { Get-Process explorer -ErrorAction Ignore } 'Explorer restarts'
        Start-Sleep 3

        & $cli reset $a | Out-Null
        $window = Open-Window $a
        [Shell]::Click($window.Left + $window.Width * 0.6, $window.Top + $window.Height * 0.7, 8)
        Wait-For { Find-MenuItem 'Folder Color' } 'the menu opens inside a folder'
        $x, $y = Find-MenuItem 'Folder Color'
        [Shell]::Hover($x, $y)
        Wait-For { Find-MenuItem 'Teal' } 'and so does the submenu'
        Start-Sleep 1
        Save-Screen 'menu-inside-folder'
        $x, $y = Find-MenuItem 'Teal'
        [Shell]::Click($x, $y, 2)
        Wait-For { (Read-Ini $a) -match 'folder_00897b\.ico' } 'Teal applies to the open folder'
        $window.Quit()

        Remove-Item -Recurse -Force -LiteralPath (Get-ChildItem -LiteralPath $root -Directory).FullName
        $colors = [ordered]@{
            'แดง red' = 'e53935'; 'Orange' = 'fb8c00'; 'Yellow' = 'fdd835'; 'เขียว' = '43a047'; 'Blue' = '1e88e5'
            'Slate' = '607d8b'; 'Black' = '111111'; 'White' = 'ffffff'
        }
        $folders = New-Folders (@($colors.Keys) + 'Default')
        $theme = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize'
        foreach ($mode in 'light', 'dark') {
            Set-ItemProperty $theme AppsUseLightTheme ([int]($mode -eq 'light')) -Type DWord
            $folders | ForEach-Object { & $cli reset $_ | Out-Null }
            $window = Open-Window $root
            $window.Document.CurrentViewMode = 1
            $window.Document.IconSize = 96
            Start-Sleep 2
            Save-Screen "$mode-1-before"
            foreach ($name in $colors.Keys) { & $cli set (Join-Path $root $name) --color $colors[$name] | Out-Null }
            Start-Sleep 2
            Save-Screen "$mode-2-set"
            # Explorer must not keep showing the color from a moment ago.
            foreach ($color in '00897b', 'd81b60', '8e24aa') {
                $before = Get-PixelCount $color
                & $cli set (Join-Path $root 'Blue') --color $color | Out-Null
                Wait-For { (Get-PixelCount $color) -gt $before + 1500 } "${mode}: Explorer shows the new color $color" 5
            }
            $before = Get-PixelCount 'fb8c00'
            & $cli reset (Join-Path $root 'Orange') | Out-Null
            Wait-For { (Get-PixelCount 'fb8c00') -lt $before - 1500 } "${mode}: Explorer shows the reset" 5
            Start-Sleep 2
            Save-Screen "$mode-3-blue-to-purple-and-orange-reset"
            $window.Quit()
        }
        Set-ItemProperty $theme AppsUseLightTheme 1 -Type DWord
        $a = $folders[0]
    }

    Write-Host "`n== Uninstall"
    & $cli uninstall-menu
    Check ([Shell]::Submenu($root, @($a)).Count -eq 0) 'the menu is gone'
    Check (Test-Path "$env:LOCALAPPDATA\folder-color\icons\folder_1e88e5.ico") 'the icons stay'
    & $cli uninstall-menu --purge-cache
    Check (-not (Test-Path "$env:LOCALAPPDATA\folder-color\icons")) '--purge-cache removes the icons'
} catch {
    Save-Screen 'failure'
    throw
} finally {
    Get-Process folder-color-gui -ErrorAction Ignore | Stop-Process
    & $cli uninstall-menu 2>$null | Out-Null
    if ($Screenshots) { Remove-Item -Recurse -Force $classicMenu -ErrorAction Ignore }
    Remove-Item -Recurse -Force -LiteralPath $root -ErrorAction Ignore
}
Write-Host "`nAll checks passed."
