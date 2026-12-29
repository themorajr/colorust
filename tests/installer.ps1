#requires -Version 7
<#
Installs, uses, reinstalls and removes both setup programs. It changes the current
user's context menu, so use it on CI or a test machine only.
#>
param([Parameter(Mandatory)] [string] $Setup)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false

$app = "$env:LOCALAPPDATA\Programs\folder-color"
$icons = "$env:LOCALAPPDATA\folder-color\icons"
$menu = 'HKCU:\Software\Classes\FolderColor.Menu\shell'
$places = 'HKCU:\Software\Classes\Directory\shell\FolderColor', 'HKCU:\Software\Classes\Directory\Background\shell\FolderColor'
$folder = Join-Path ([IO.Path]::GetTempPath()) 'setup ทดสอบ'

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

$exe = Join-Path (Resolve-Path $Setup) 'folder-color_setup.exe'
$msi = Join-Path (Resolve-Path $Setup) 'folder-color_setup.msi'
$kinds = [ordered]@{
    'setup.exe' = @{
        Install = { Invoke-Setup $exe '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART' }
        Remove  = {
            Invoke-Setup "$app\unins000.exe" '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART'
            # The uninstaller continues from a copy of itself.
            foreach ($i in 1..100) { if (Test-Path $app) { Start-Sleep -Milliseconds 100 } }
        }
    }
    'setup.msi' = @{
        Install = { Invoke-Setup 'msiexec.exe' '/i', "`"$msi`"", '/qn', '/norestart', '/l*v', "`"$Setup\install.log`"" }
        Remove  = { Invoke-Setup 'msiexec.exe' '/x', "`"$msi`"", '/qn', '/norestart' }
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
            & $kinds[$kind].Install
            Check ((Get-ChildItem $menu).Count -eq 11) "${round}: the menu has all entries"
            $command = (Get-Item "$menu\01.Red\command").GetValue('')
            Check ($command -like "`"$app\folder-color-gui.exe`" set *") "${round}: the menu starts the installed program"
            Check (-not ($places | Where-Object { -not (Test-Path $_) })) "${round}: on folders and inside folders"
            Check ((Get-ChildItem "$icons\folder_*.ico").Count -eq 9) "${round}: the icons are created"
        }
        Check (@(Get-Entries).Count -eq 1) 'Windows lists the program once'
        Check (@(Get-Entries)[0].PSPath -like '*HKEY_CURRENT_USER*') 'for the current user only'
        & "$app\folder-color.exe" set $folder --color e53935
        Check ($LASTEXITCODE -eq 0) 'the installed program works'

        & $kinds[$kind].Remove
        Check (-not (Test-Path $app)) 'uninstall removes the programs'
        Check (-not (Test-Path $menu) -and -not ($places | Where-Object { Test-Path $_ })) 'and the menu'
        Check (Test-Path "$icons\folder_e53935.ico") 'but keeps the icons of colored folders'
        Check (@(Get-Entries).Count -eq 0) 'and Windows no longer lists it'
    }
} catch {
    Get-Content "$Setup\install.log" -Tail 60 -ErrorAction Ignore
    throw
} finally {
    Remove-Item -Recurse -Force -LiteralPath $folder -ErrorAction Ignore
    Remove-Item -Force "$Setup\install.log" -ErrorAction Ignore
}
Write-Host "`nAll checks passed."
