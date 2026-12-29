#requires -Version 7
param([string] $Bin)
$ErrorActionPreference = 'Stop'
$cli = (Resolve-Path "$Bin/folder-color.exe").Path
Add-Type -ReferencedAssemblies System.Drawing.Common, System.Drawing.Primitives, System.Runtime, System.Runtime.InteropServices, System.Private.Windows.GdiPlus -TypeDefinition @'
using System; using System.Drawing; using System.Drawing.Imaging; using System.Runtime.InteropServices;
public static class L {
  [DllImport("shell32", CharSet = CharSet.Unicode)] static extern void SHChangeNotify(uint ev, uint flags, string a, IntPtr b);
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)] struct S { public uint size, mask; public IntPtr vid; public string tmpl; public uint c1; public string ver; public string tip; public uint c2; public IntPtr clsid; public uint flags; public string icon; public uint c3; public int index; public string logo; public uint c4; }
  [DllImport("shell32", CharSet = CharSet.Unicode)] static extern int SHGetSetFolderCustomSettings(ref S s, string path, uint rw);
  public static void Notify(uint ev, string p, bool flush) { SHChangeNotify(ev, 5u | (flush ? 0x1000u : 0u), p, IntPtr.Zero); }
  public static int Custom(string p, string icon) { var s = new S { mask = 0x10, icon = icon, index = 0 }; s.size = (uint)Marshal.SizeOf<S>(); return SHGetSetFolderCustomSettings(ref s, p, 2); }
  [DllImport("shell32", CharSet = CharSet.Unicode)] static extern int Shell_GetCachedImageIndexW(string p, int i, uint f);
  [DllImport("shell32", CharSet = CharSet.Unicode)] static extern void SHUpdateImageW(string p, int i, uint f, int image);
  [DllImport("shell32", CharSet = CharSet.Unicode)] static extern void SHChangeNotify(uint ev, uint flags, string a, string b);
  public static void Rename(string p) { SHChangeNotify(0x20000, 0x1005, p, p); }
  public static void Assoc() { SHChangeNotify(0x8000000, 0x1000, null, IntPtr.Zero); }
  public static int Bare(string p, uint mask, uint rw) { var s = new S { mask = mask }; s.size = (uint)Marshal.SizeOf<S>(); return SHGetSetFolderCustomSettings(ref s, p, rw); }
  public static int UpdateImage(string icon) { int n = Shell_GetCachedImageIndexW(icon, 0, 0); SHUpdateImageW(icon, 0, 0, n); return n; }
  [DllImport("user32")] public static extern bool SetProcessDPIAware();
  public static int Count(Bitmap b, Graphics g, int rgb) {
    g.CopyFromScreen(0, 0, 0, 0, b.Size);
    var d = b.LockBits(new Rectangle(0, 0, b.Width, b.Height), ImageLockMode.ReadOnly, PixelFormat.Format32bppRgb);
    int n = 0, r = rgb >> 16, gr = rgb >> 8 & 255, bl = rgb & 255; var row = new byte[d.Stride];
    for (int y = 0; y < b.Height; y++) { Marshal.Copy(d.Scan0 + y * d.Stride, row, 0, d.Stride);
      for (int x = 0; x < b.Width * 4; x += 4) if (Math.Abs(row[x] - bl) < 28 && Math.Abs(row[x+1] - gr) < 28 && Math.Abs(row[x+2] - r) < 28) n++; }
    b.UnlockBits(d); return n;
  }
}
'@
[void][L]::SetProcessDPIAware()
Add-Type -AssemblyName System.Windows.Forms
$area = [Windows.Forms.SystemInformation]::VirtualScreen
$bmp = [Drawing.Bitmap]::new($area.Width, $area.Height); $g = [Drawing.Graphics]::FromImage($bmp)
$icons = "$env:LOCALAPPDATA\folder-color\icons"
$root = 'C:\latency'; New-Item -ItemType Directory $root | Out-Null
$colors = 'e53935','fb8c00','43a047','00897b','1e88e5','8e24aa','d81b60'
# Fill the icon cache.
$warm = (New-Item -ItemType Directory "$root-warm").FullName
foreach ($c in $colors) { & $cli set $warm --color $c | Out-Null }
$folders = 1..9 | ForEach-Object { (New-Item -ItemType Directory "$root\f$_").FullName }
Start-Process explorer.exe $root; Start-Sleep 8
(New-Object -ComObject Shell.Application).Windows() | ForEach-Object { $_.Document.CurrentViewMode = 1; $_.Document.IconSize = 96 }
Start-Sleep 3

function Write-Ini($folder, $c) {
  $f = "$folder\desktop.ini"
  if (Test-Path -LiteralPath $f) { [IO.File]::SetAttributes($f, 'Normal') }
  [IO.File]::WriteAllText($f, "[.ShellClassInfo]`r`nIconResource=$icons\folder_$c.ico,0`r`n", [Text.Encoding]::Unicode)
  [IO.File]::SetAttributes($f, 'Hidden, System'); [IO.File]::SetAttributes($folder, 'Directory, ReadOnly')
}
function Get-Pixel([int] $i) {
  $script:one ??= [Drawing.Bitmap]::new(1, 1); $script:og ??= [Drawing.Graphics]::FromImage($script:one)
  $script:og.CopyFromScreen(356 + 122 * ($i % 5), 272 + 117 * [Math]::Floor($i / 5), 0, 0, $script:one.Size)
  $p = $script:one.GetPixel(0, 0); $best = '?'; $min = 60
  foreach ($c in $colors + 'ffd968') { $v = [Convert]::ToInt32($c, 16)
    $d = [Math]::Abs($p.R - ($v -shr 16)) + [Math]::Abs($p.G - ($v -shr 8 -band 255)) + [Math]::Abs($p.B - ($v -band 255))
    if ($d -lt $min) { $min = $d; $best = $c } }
  $best
}
function Old($f) { if ((Test-Path "$f\desktop.ini") -and (Get-Content "$f\desktop.ini" -Raw) -match 'IconResource=(.*),0') { $Matches[1] } }
function Api($f, $c) { $script:hr = '{0:x}' -f [L]::Custom($f, "$icons\folder_$c.ico") }
function Hr($x) { $script:hr = '{0:x}' -f $x }
$dummy = (New-Item -ItemType Directory "$root-dummy").FullName
$keep = "[.ShellClassInfo]`r`nInfoTip=ทดสอบ`r`nLocalizedResourceName=ชื่อ`r`n[ViewState]`r`nMode=`r`n"
function Seed($f, $enc) { $x = "$f\desktop.ini"; if (-not (Test-Path $x)) { [IO.File]::WriteAllText($x, $keep, $enc) } }
$ways = [ordered]@{
  'mask 0 write, notify' = { param($f, $c) & $cli set $f --color $c | Out-Null; Hr ([L]::Bare($f, 0, 2)); [L]::Notify(0x2000, $f, $true) }
  'read, notify' = { param($f, $c) & $cli set $f --color $c | Out-Null; Hr ([L]::Bare($f, 0, 1)); [L]::Notify(0x2000, $f, $true) }
  'other folder, notify' = { param($f, $c) & $cli set $f --color $c | Out-Null; Api $dummy $c; [L]::Notify(0x2000, $f, $true) }
  'API before program' = { param($f, $c) Api $f $c; & $cli set $f --color $c | Out-Null }
  'infotip mask only' = { param($f, $c) & $cli set $f --color $c | Out-Null; Hr ([L]::Bare($f, 4, 2)); [L]::Notify(0x2000, $f, $true) }
  'UTF-8 BOM, API after' = { param($f, $c) Seed $f ([Text.UTF8Encoding]::new($true)); & $cli set $f --color $c | Out-Null; $script:was = [Convert]::ToHexString([IO.File]::ReadAllBytes("$f\desktop.ini")); Api $f $c }
  'UTF-16, API after' = { param($f, $c) Seed $f ([Text.Encoding]::Unicode); & $cli set $f --color $c | Out-Null; $script:was = [Convert]::ToHexString([IO.File]::ReadAllBytes("$f\desktop.ini")); Api $f $c }
  'reset with other keys, then set' = { param($f, $c) Seed $f ([Text.Encoding]::Unicode); if ($k -gt 1) { & $cli reset $f | Out-Null; $q = [Diagnostics.Stopwatch]::StartNew(); while ($q.ElapsedMilliseconds -lt 1500) { $script:shown = Get-Pixel $i } ; Write-Host "after reset shows $shown" }; & $cli set $f --color $c | Out-Null }
}
$n = 0; $i = 0
foreach ($way in $ways.Keys) {
  $f = $folders[$i]
  $times = foreach ($k in 1..4) {
    $c = $colors[$n++ % 7]; $clock = [Diagnostics.Stopwatch]::StartNew(); $seen = Get-Pixel $i; $log = $seen.Substring(0, 2)
    & $ways[$way] $f $c
    $log += " ran=$($clock.ElapsedMilliseconds)"
    $limit = if ($way -match 'each second') { 90000 } else { 4000 }; $next = 1000
    while ($clock.ElapsedMilliseconds -lt $limit) { if ($limit -gt 9999 -and $clock.ElapsedMilliseconds -gt $next) { $next += 1000; [L]::Notify(0x2000, $f, $true) }; $p = Get-Pixel $i; if ($p -ne $seen) { $seen = $p; $log += " $($p.Substring(0, 2))@$($clock.ElapsedMilliseconds)" }; if ($p -eq $c) { break } }
    "[$log want $($c.Substring(0, 2))]"
    Start-Sleep $(if ($way -match '25 s') { 25 } else { 2 })
  }
  '{0,-32} {1}' -f $way, ($times -join ' ') | Write-Host
  "hr=$hr attrs=$((Get-Item -Force $f).Attributes) / $((Get-Item -Force "$f\desktop.ini").Attributes)"
  if ($way -match 'API after') { "bytes same: $($was -eq [Convert]::ToHexString([IO.File]::ReadAllBytes("$f\desktop.ini")))" }
  Get-Content "$f\desktop.ini" | ForEach-Object { "   | $_" }
  $i++
}
$ms = [IO.MemoryStream]::new(); [void][L]::Count($bmp, $g, 0); $bmp.Save($ms, [Drawing.Imaging.ImageFormat]::Jpeg)
$t = [Convert]::ToBase64String($ms.ToArray())
for ($i = 0; $i -lt $t.Length; $i += 4000) { "SHOT end " + $t.Substring($i, [Math]::Min(4000, $t.Length - $i)) }
