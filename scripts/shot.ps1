# Saves a picture of the game's window (even behind others) and can press keys in it.
#   scripts\shot.ps1 -Out shot.png            just the picture
#   scripts\shot.ps1 -Out shot.png -Enter 3   press Enter (= A) 3 times first
param([string]$Out = "$env:TEMP\victory-shot.png", [int]$Enter = 0)
if (-not ('VicWin' -as [type])) {
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class VicWin {
 [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h,int c);
 [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
 [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint f);
 [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
 [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte sc, uint f, UIntPtr e);
 [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr c);
 public struct RECT { public int L,T,R,B; }
}
"@
}
Add-Type -AssemblyName System.Drawing
$p = Get-Process victory -ErrorAction SilentlyContinue | Select-Object -First 1
if (-not $p) { Write-Host 'The game is not running.'; return }
$h = $p.MainWindowHandle
for ($i = 0; $i -lt $Enter; $i++) {
    [VicWin]::SetForegroundWindow($h) | Out-Null
    [VicWin]::keybd_event(0x0D, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 200
    [VicWin]::keybd_event(0x0D, 0, 2, [UIntPtr]::Zero); Start-Sleep 3
}
# The game's window is in the screen's own pixels (VICTORY_DPI_AWARE=1): ask its size in them too, or
# on a 125 % screen the picture is cut to 80 % of it (-4: per-monitor aware v2, this thread only).
[VicWin]::SetThreadDpiAwarenessContext([IntPtr](-4)) | Out-Null
$r = New-Object VicWin+RECT
[VicWin]::GetWindowRect($h, [ref]$r) | Out-Null
$bmp = New-Object System.Drawing.Bitmap ($r.R - $r.L), ($r.B - $r.T)
$g = [System.Drawing.Graphics]::FromImage($bmp); $dc = $g.GetHdc()
[VicWin]::PrintWindow($h, $dc, 2) | Out-Null
$g.ReleaseHdc($dc); $bmp.Save($Out)
"$Out  $($p.MainWindowTitle)"
