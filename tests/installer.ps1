#requires -Version 7
<#
Installs, uses, updates and removes both setup programs. It changes the current
user's context menu, so use it on CI or a test machine only.

-TestBuild has the programs built with FOLDER_COLOR_TEST_RELEASES set to
http://127.0.0.1:8377. This script serves updates there, which needs Python.
-AsStandardUser runs the test in a temporary account without administrator rights.
Creating that account does need them.
#>
param(
    [Parameter(Mandatory)] [string] $Setup,
    [Parameter(Mandatory)] [string] $TestBuild,
    [switch] $AsStandardUser,
    [switch] $Prepared # used by the script itself
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
$oldVersion = '1.0.2'

if (-not $Prepared) {
    $name = 'folder-color-test'
    $share = Join-Path $env:PUBLIC $name
    $server = $null
    try {
        $new, $old, $build, $web = 'new', 'old', 'build', 'web' | ForEach-Object {
            (New-Item -ItemType Directory -Force "$share\$_").FullName
        }
        Copy-Item "$Setup/folder-color_*" $new
        Copy-Item "$TestBuild/folder-color.exe", "$TestBuild/folder-color-gui.exe" $build
        Copy-Item $PSCommandPath $share
        foreach ($file in 'folder-color_setup.exe', 'folder-color_setup.msi') {
            Invoke-WebRequest "https://github.com/themorajr/colorust/releases/download/v$oldVersion/$file" -OutFile "$old\$file"
        }
        # The layout of GitHub Releases, with this version as 99.0.0.
        New-Item -ItemType Directory "$web\latest\download", "$web\download\v99.0.0" | Out-Null
        Copy-Item "$new\folder-color_setup.*" "$web\download\v99.0.0"
        icacls $web /grant '*S-1-5-32-545:(OI)(CI)M' /Q | Out-Null # Users may change the files
        $server = Start-Process python '-m', 'http.server', '8377', '--bind', '127.0.0.1', '--directory', $web `
            -RedirectStandardOutput "$env:TEMP\server.txt" -RedirectStandardError "$env:TEMP\server-log.txt" -PassThru

        $arguments = '-NoProfile', '-File', "$share\installer.ps1", '-Setup', $new, '-TestBuild', $build, '-Prepared'
        $options = @{}
        if ($AsStandardUser) {
            $password = ConvertTo-SecureString "Aa1!$(New-Guid)" -AsPlainText -Force
            New-LocalUser $name -Password $password | Add-LocalGroupMember -Group Users
            $options = @{ Credential = [pscredential]::new($name, $password); LoadUserProfile = $true }
        }
        $process = Start-Process (Get-Process -Id $PID).Path $arguments @options -WorkingDirectory $share `
            -RedirectStandardOutput "$env:TEMP\setup-test.txt" -RedirectStandardError "$env:TEMP\setup-test-errors.txt" -PassThru
        $null = $process.Handle # keeps the exit code available
        $finished = $process.WaitForExit(480000)
        Get-Content "$env:TEMP\setup-test.txt", "$env:TEMP\setup-test-errors.txt"
        if (-not $finished) { throw 'The setup test did not finish' }
        if ($process.ExitCode -ne 0) {
            Get-Content "$env:TEMP\server-log.txt" -Tail 20
            throw "The setup test failed ($($process.ExitCode))"
        }
    } finally {
        if ($server) { $server | Stop-Process -ErrorAction Ignore }
        if ($AsStandardUser) { Remove-LocalUser $name -ErrorAction Ignore }
        Remove-Item -Recurse -Force $share -ErrorAction Ignore
    }
    return
}

# A process started for another user inherits the wrong paths, so set them.
$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User
$env:USERPROFILE = (Get-ItemProperty "HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\$sid").ProfileImagePath
$env:APPDATA = "$env:USERPROFILE\AppData\Roaming"
$env:LOCALAPPDATA = $local = "$env:USERPROFILE\AppData\Local"
$env:TEMP = $env:TMP = "$local\Temp"
$log = "$env:TEMP\folder-color-install.log"
$admin = [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole('Administrators')
Write-Host "Running as $([Environment]::UserName), administrator: $admin"

$app = "$local\Programs\folder-color"
$icons = "$local\folder-color\icons"
$menu = 'HKCU:\Software\Classes\FolderColor.Menu\shell'
$places = 'HKCU:\Software\Classes\Directory\shell\FolderColor', 'HKCU:\Software\Classes\Directory\Background\shell\FolderColor'
$folder = Join-Path ([IO.Path]::GetTempPath()) 'setup ทดสอบ'
$old = Join-Path (Split-Path $Setup) 'old'
$web = Join-Path (Split-Path $Setup) 'web'
$programs = 'folder-color.exe', 'folder-color-gui.exe'

Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Text;

public static class Dialog {
    delegate bool EnumProc(IntPtr hwnd, IntPtr l);
    [DllImport("user32")] static extern bool EnumWindows(EnumProc proc, IntPtr l);
    [DllImport("user32")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out int pid);
    [DllImport("user32")] static extern bool PostMessage(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string cls, string title);
    [DllImport("user32", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr hwnd, StringBuilder text, int max);

    /// Presses a button in the message box of a process that has this text.
    public static bool Press(int process, string text, int button) {
        bool found = false;
        EnumWindows((hwnd, _) => {
            GetWindowThreadProcessId(hwnd, out var pid);
            if (pid != process) return true;
            for (var c = FindWindowEx(hwnd, IntPtr.Zero, "Static", null); c != IntPtr.Zero; c = FindWindowEx(hwnd, c, "Static", null)) {
                var part = new StringBuilder(1024);
                GetWindowText(c, part, 1024);
                if (part.ToString().Contains(text)) { found = true; PostMessage(hwnd, 0x111, (IntPtr)button, IntPtr.Zero); break; }
            }
            return true;
        }, IntPtr.Zero);
        return found;
    }
}
'@

function Check([bool] $ok, [string] $what) {
    if (-not $ok) { throw "FAILED: $what" }
    Write-Host "ok  $what"
}

function Invoke-Setup([string] $file, [string[]] $arguments) {
    $process = Start-Process $file $arguments -PassThru
    if (-not $process.WaitForExit(120000)) { $process.Kill(); throw "FAILED: $file $arguments did not finish" }
    Check ($process.ExitCode -eq 0) "$(Split-Path $file -Leaf) $arguments exits with 0 ($($process.ExitCode))"
}

function Get-Entries {
    @('HKCU', 'HKLM' | ForEach-Object {
            Get-ItemProperty "${_}:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*" -ErrorAction Ignore
        } | Where-Object DisplayName -eq 'Folder Color')
}

function Press-Button([Diagnostics.Process] $process, [string] $text, [int] $button) {
    $deadline = (Get-Date).AddSeconds(60)
    while (-not [Dialog]::Press($process.Id, $text, $button)) {
        if ((Get-Date) -gt $deadline -or $process.HasExited) { throw "FAILED: no message with '$text'" }
        Start-Sleep -Milliseconds 100
    }
    Write-Host "ok  a message says '$text'"
}

function Get-Hashes([string] $directory) {
    ($programs | ForEach-Object { (Get-FileHash "$directory\$_").Hash }) -join ' '
}

# Everything that gives the test folders their color.
function Get-Colors {
    $files = @(Get-ChildItem -Force -File $icons) + @(Get-ChildItem -Force -File -Recurse -LiteralPath $folder)
    ($files | Sort-Object FullName | ForEach-Object {
        "$($_.FullName) $([Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([IO.File]::ReadAllBytes($_.FullName))))"
    }) -join "`n"
}

# What the test server offers as the latest version.
function Set-Latest([string] $version, [switch] $Damaged) {
    $lines = Get-Content "$Setup\folder-color_update.txt"
    $lines[0] = "folder-color $version"
    if ($Damaged) { $lines = $lines -replace '^[0-9a-f]{8}', '00000000' }
    Set-Content "$web\latest\download\folder-color_update.txt" $lines -Encoding ascii
}

$version = (Get-Content "$Setup\folder-color_update.txt" -TotalCount 1) -replace '^folder-color '
$kinds = [ordered]@{
    'setup.exe' = @{
        PerUser = { param($entry) $entry.PSPath -like '*HKEY_CURRENT_USER*' }
        Install = { param($from) Invoke-Setup "$from\folder-color_setup.exe" '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART' }
        Remove  = {
            Invoke-Setup "$app\unins000.exe" '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART'
            # The uninstaller continues from a copy of itself.
            foreach ($i in 1..100) { if (Test-Path $app) { Start-Sleep -Milliseconds 100 } }
        }
    }
    'setup.msi' = @{
        # Windows Installer keeps its list in HKLM and records there who may use the product.
        PerUser = {
            param($entry)
            $installer = New-Object -ComObject WindowsInstaller.Installer
            $query = $entry.PSChildName, 'AssignmentType'
            $installer.GetType().InvokeMember('ProductInfo', 'GetProperty', $null, $installer, $query) -eq '0'
        }
        Install = { param($from) Invoke-Setup 'msiexec.exe' '/i', "`"$from\folder-color_setup.msi`"", '/qn', '/norestart', '/l*v', "`"$log`"" }
        Remove  = { Invoke-Setup 'msiexec.exe' '/x', "`"$Setup\folder-color_setup.msi`"", '/qn', '/norestart' }
    }
}

New-Item -ItemType Directory -Force $folder | Out-Null
try {
    foreach ($kind in $kinds.Keys) {
        Write-Host "`n== $kind"
        Check (-not (Test-Path $app) -and -not (Test-Path $menu)) 'starts clean'
        Remove-Item -Recurse -Force $icons -ErrorAction Ignore
        # The second round is a repair or reinstall over the first one.
        foreach ($round in 'install', 'install again') {
            & $kinds[$kind].Install $Setup
            Check ((Get-ChildItem $menu).Count -eq 12) "${round}: the menu has all entries"
            $command = (Get-Item "$menu\01.Red\command").GetValue('')
            Check ($command -like "`"$app\folder-color-gui.exe`" set *") "${round}: the menu starts the installed program"
            Check (-not ($places | Where-Object { -not (Test-Path $_) })) "${round}: on folders and inside folders"
            Check ((Get-ChildItem "$icons\folder_*.ico").Count -eq 9) "${round}: the icons are created"
        }
        Check (@(Get-Entries).Count -eq 1) 'Windows lists the program once'
        Check (& $kinds[$kind].PerUser @(Get-Entries)[0]) 'for the current user only'
        & "$app\folder-color.exe" set $folder --color e53935
        Check ($LASTEXITCODE -eq 0) 'the installed program works'

        & $kinds[$kind].Remove
        Check (-not (Test-Path $app)) 'uninstall removes the programs'
        Check (-not (Test-Path $menu) -and -not ($places | Where-Object { Test-Path $_ })) 'and the menu'
        Check (Test-Path "$icons\folder_e53935.ico") 'but keeps the icons of colored folders'
        Check (@(Get-Entries).Count -eq 0) 'and Windows no longer lists it'

        Write-Host "`n== $kind, update"
        & $kinds[$kind].Install $old
        Check ((& "$app\folder-color.exe" --version) -eq "folder-color $oldVersion") "version $oldVersion is installed"
        $second = (New-Item -ItemType Directory -Force "$folder\second").FullName
        & "$app\folder-color.exe" set $folder --color e53935
        & "$app\folder-color.exe" set $second --color 123456 --portable
        $colors = Get-Colors
        Check (([regex]::Matches($colors, 'desktop\.ini')).Count -eq 2) 'two folders have a color'
        & $kinds[$kind].Install $Setup
        Check ((& "$app\folder-color.exe" --version) -eq "folder-color $version") "version $version is installed over it"
        Check ((Get-Colors) -eq $colors) 'the colors are untouched'
        Check (@(Get-Entries).Count -eq 1) 'Windows still lists the program once'

        # From here on the installed programs look for updates on the test server.
        $released = Get-Hashes $app
        $testBuildHashes = Get-Hashes $TestBuild
        function Use-TestBuild { $programs | ForEach-Object { Copy-Item "$TestBuild\$_" $app -Force } }
        Use-TestBuild
        Set-Latest $version
        $answer = & "$app\folder-color.exe" update
        Check ($LASTEXITCODE -eq 0 -and $answer -like '*is the latest version*') "update: $answer"
        Set-Latest '99.0.0'
        $answer = '' | & "$app\folder-color.exe" update 2>&1
        Check ($LASTEXITCODE -eq 1 -and "$answer" -like '*consent*') 'update asks before it installs'
        Set-Latest '99.0.0' -Damaged
        $answer = & "$app\folder-color.exe" update --yes 2>&1
        Check ($LASTEXITCODE -eq 1 -and "$answer" -like '*damaged*') 'a damaged download is refused'
        Check ((Get-Hashes $app) -eq $testBuildHashes) 'and changes nothing'

        Set-Latest '99.0.0'
        foreach ($way in 'terminal', 'menu') {
            # Back to the old setup: Windows Installer only repairs a version that it already has.
            & $kinds[$kind].Remove
            & $kinds[$kind].Install $old
            Use-TestBuild
            & "$app\folder-color.exe" install-menu --portable --yes | Out-Null
            if ($way -eq 'terminal') {
                & "$app\folder-color.exe" update --yes
                Check ($LASTEXITCODE -eq 0) 'update succeeds in a terminal'
            } else {
                $process = Start-Process "$app\folder-color-gui.exe" update -PassThru
                $null = $process.Handle
                Press-Button $process 'is available' 6
                Press-Button $process 'was updated' 2
                Check ($process.WaitForExit(10000) -and $process.ExitCode -eq 0) 'update succeeds from the menu'
            }
            Check ((Get-Hashes $app) -eq $released) "${way}: both programs are the downloaded ones"
            Check ((Get-Colors) -eq $colors) "${way}: the colors are untouched"
            Check (@(Get-Entries).Count -eq 1) "${way}: Windows lists the program once"
            $command = (Get-Item "$menu\01.Red\command").GetValue('')
            Check ($command -like '* --portable *' -and -not (Test-Path $places[1])) "${way}: the menu keeps its options"
        }
        & $kinds[$kind].Remove
        Check (-not (Test-Path $app) -and @(Get-Entries).Count -eq 0) 'uninstall works after updates'
        Check (-not (Test-Path "$local\folder-color\update")) 'and leaves no downloads'
        Check ((Get-Colors) -eq $colors) 'and the colors are still there'
        Remove-Item -Recurse -Force -LiteralPath $folder
        New-Item -ItemType Directory $folder | Out-Null
    }
} catch {
    Get-Content $log, "$local\folder-color\update\setup.log" -Tail 60 -ErrorAction Ignore
    throw
} finally {
    Remove-Item -Recurse -Force -LiteralPath $folder -ErrorAction Ignore
    Remove-Item -Force $log -ErrorAction Ignore
}
Write-Host "`nAll checks passed."
