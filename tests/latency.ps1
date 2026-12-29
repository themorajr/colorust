#requires -Version 7
param([string] $Bin)
$ErrorActionPreference = 'Stop'
$cli = (Resolve-Path "$Bin/folder-color.exe").Path
Add-Type -ReferencedAssemblies System.Drawing.Common, System.Drawing.Primitives, System.Runtime, System.Runtime.InteropServices, System.Private.Windows.GdiPlus -TypeDefinition @'
using System; using System.Drawing; using System.Drawing.Imaging; using System.Runtime.InteropServices;
public static class L {
  [DllImport("shell32", CharSet = CharSet.Unicode)] static extern void SHChangeNotify(uint ev, uint flags, string a, IntPtr b);
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)] struct S { public uint size, mask; public IntPtr vid; public string tmpl; public uint c1; public string tip; public uint c2; public IntPtr clsid; public uint flags; public string icon; public uint c3; public int index; public string logo; public uint c4; }
  [DllImport("shell32", CharSet = CharSet.Unicode)] static extern int SHGetSetFolderCustomSettings(ref S s, string path, uint rw);
  public static void Notify(uint ev, string p, bool flush) { SHChangeNotify(ev, 5u | (flush ? 0x1000u : 0u), p, IntPtr.Zero); }
  public static int Custom(string p, string icon) { var s = new S { mask = 0x10, icon = icon, index = 0 }; s.size = (uint)Marshal.SizeOf<S>(); return SHGetSetFolderCustomSettings(ref s, p, 2); }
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
$ways = [ordered]@{
  'program'              = { param($f, $c) & $cli set $f --color $c | Out-Null }
  'ini, no notify'       = { param($f, $c) Write-Ini $f $c }
  'ini + 3 events flush' = { param($f, $c) Write-Ini $f $c; foreach ($e in 0x800, 0x2000, 0x1000) { [L]::Notify($e, $f, $true) } }
  'ini + UPDATEITEM'     = { param($f, $c) Write-Ini $f $c; [L]::Notify(0x2000, $f, $true) }
  'ini + ATTRIBUTES'     = { param($f, $c) Write-Ini $f $c; [L]::Notify(0x800, $f, $true) }
  'ini + UPDATEDIR parent' = { param($f, $c) Write-Ini $f $c; [L]::Notify(0x1000, (Split-Path $f), $true) }
  'ini + RENAMEFOLDER-less all+parent' = { param($f, $c) Write-Ini $f $c; foreach ($e in 0x800, 0x2000) { [L]::Notify($e, $f, $true) }; [L]::Notify(0x1000, (Split-Path $f), $true) }
  'SHGetSetFolderCustomSettings' = { param($f, $c) [void][L]::Custom($f, "$icons\folder_$c.ico") }
}
$n = 0
foreach ($pass in 'first color', 'change color') {
  Write-Host "== $pass"
  $i = 0
  foreach ($way in $ways.Keys) {
    $times = foreach ($k in 1..$(if ($pass -eq 'first color') { 1 } else { 4 })) {
      $f = $folders[$i]; $c = $colors[$n++ % 7]; $rgb = [Convert]::ToInt32($c, 16)
      $before = [L]::Count($bmp, $g, $rgb)
      $clock = [Diagnostics.Stopwatch]::StartNew()
      & $ways[$way] $f $c
      $ran = $clock.ElapsedMilliseconds
      while ([L]::Count($bmp, $g, $rgb) -lt $before + 1500 -and $clock.ElapsedMilliseconds -lt 12000) { }
      "$ran/$($clock.ElapsedMilliseconds)"
      Start-Sleep -Milliseconds 1500
    }
    '{0,-40} {1}' -f $way, ($times -join '  ') | Write-Host
    $i++
  }
}
$ms = [IO.MemoryStream]::new(); [void][L]::Count($bmp, $g, 0); $bmp.Save($ms, [Drawing.Imaging.ImageFormat]::Jpeg)
$t = [Convert]::ToBase64String($ms.ToArray())
for ($i = 0; $i -lt $t.Length; $i += 4000) { "SHOT end " + $t.Substring($i, [Math]::Min(4000, $t.Length - $i)) }
