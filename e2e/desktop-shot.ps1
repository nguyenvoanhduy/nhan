# Chụp ảnh CHỈ cửa sổ app desktop Nhắn (PrintWindow — không chụp màn hình, không lộ cửa sổ khác).
# Dùng: powershell -File e2e\desktop-shot.ps1 [tên]   (build trước: cd crates/app; dx build --platform desktop)
param([string]$Name = "desktop")
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices;
public class NhanWin {
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc f, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint flags);
  public struct RECT { public int L, T, R, B; }
  public static IntPtr Biggest(uint pid) { IntPtr best = IntPtr.Zero; long area = 0;
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p);
      if (p == pid && IsWindowVisible(h)) { RECT r; GetWindowRect(h, out r); long a = (long)(r.R - r.L) * (r.B - r.T); if (a > area) { area = a; best = h; } }
      return true; }, IntPtr.Zero); return best; }
}
"@
$root = Split-Path $PSScriptRoot -Parent
$dir = Join-Path $root "target\dx\nhan\debug\windows\app"
$p = Start-Process (Join-Path $dir "nhan.exe") -WorkingDirectory $dir -PassThru
try {
  $h = [IntPtr]::Zero
  for ($i = 0; $i -lt 40; $i++) {
    Start-Sleep -Milliseconds 500
    $h = [NhanWin]::Biggest([uint32]$p.Id)
    if ($h -ne [IntPtr]::Zero) { $r = New-Object NhanWin+RECT; [NhanWin]::GetWindowRect($h, [ref]$r) | Out-Null; if (($r.R - $r.L) -gt 300) { break } }
  }
  Start-Sleep -Seconds 5
  $r = New-Object NhanWin+RECT; [NhanWin]::GetWindowRect($h, [ref]$r) | Out-Null
  $bmp = New-Object System.Drawing.Bitmap ($r.R - $r.L), ($r.B - $r.T)
  $g = [System.Drawing.Graphics]::FromImage($bmp); $hdc = $g.GetHdc()
  [NhanWin]::PrintWindow($h, $hdc, 2) | Out-Null
  $g.ReleaseHdc($hdc)
  New-Item -ItemType Directory -Force (Join-Path $PSScriptRoot "screenshots") | Out-Null
  $out = Join-Path $PSScriptRoot "screenshots\$Name.png"
  $bmp.Save($out); $g.Dispose(); $bmp.Dispose()
  "Đã lưu $out"
} finally { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue }
