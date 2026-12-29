#requires -Version 7
<#
Builds folder-color_setup.exe (Inno Setup 6) and folder-color_setup.msi (WiX 3)
from target/release into target/installer. Both tools are preinstalled on the
GitHub Windows runners.
#>
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-Location $PSScriptRoot

$version = (cargo metadata --no-deps --format-version 1 | ConvertFrom-Json).packages[0].version
$out = '..\target\installer'
New-Item -ItemType Directory -Force $out | Out-Null

$iscc = Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe'
& $iscc /Q "/DVersion=$version" setup.iss

# WiX shows RTF. The notice is ASCII, so only these characters need escaping.
$rtf = (Get-Content notice.txt -Raw) -replace '([\\{}])', '\$1' -replace '\r?\n', "\par`r`n"
Set-Content "$out\notice.rtf" "{\rtf1\ansi\deff0{\fonttbl{\f0 Segoe UI;}}\fs18`r`n$rtf}" -Encoding ascii

$wix = Join-Path $env:WIX 'bin'
& "$wix\candle.exe" -nologo -arch x64 "-dVersion=$version" "-dNotice=$out\notice.rtf" -out "$out\setup.wixobj" setup.wxs
& "$wix\light.exe" -nologo -ext WixUIExtension -cultures:en-us -loc setup.wxl -spdb -out "$out\folder-color_setup.msi" "$out\setup.wixobj"

Remove-Item "$out\notice.rtf", "$out\setup.wixobj"
Get-ChildItem $out | Format-Table Name, Length
