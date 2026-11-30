# Saves a picture of the game's window (even behind others) and can press keys in it.
#   scripts\shot.ps1 -Out shot.png            just the picture
#   scripts\shot.ps1 -Out shot.png -Enter 3   press Enter (= A) 3 times first
param([string]$Out = "$env:TEMP\victory-shot.png", [int]$Enter = 0)
if (-not ('VicWin' -as [type])) {
Add-Type @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class VicWin {
    public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumWindowsProc lpEnumFunc, IntPtr lParam);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint lpdwProcessId);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr GetPropW(IntPtr hWnd, string lpString);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowTextW(IntPtr hWnd, StringBuilder lpString, int nMaxCount);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint f);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte sc, uint f, UIntPtr e);
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr c);
    public struct RECT { public int L, T, R, B; }

    public static bool FocusWindow(IntPtr h) {
        if (h == IntPtr.Zero) return false;
        if (GetForegroundWindow() == h) return true;
        ShowWindow(h, 9);
        keybd_event(0x12, 0, 0, UIntPtr.Zero);
        SetForegroundWindow(h);
        keybd_event(0x12, 0, 2, UIntPtr.Zero);
        return GetForegroundWindow() == h;
    }

    public static IntPtr FindGameWindow(uint pid) {
        IntPtr bestHooked = IntPtr.Zero;
        IntPtr bestSized = IntPtr.Zero;
        long bestArea = 0;
        EnumWindows((h, _) => {
            uint p;
            GetWindowThreadProcessId(h, out p);
            if (p != pid || !IsWindowVisible(h)) return true;
            RECT r;
            if (!GetWindowRect(h, out r)) return true;
            long w = (long)r.R - r.L;
            long ht = (long)r.B - r.T;
            if (w <= 100 || ht <= 100) return true;
            if (GetPropW(h, "victory.wndproc") != IntPtr.Zero) {
                bestHooked = h;
                return false;
            }
            if (w * ht > bestArea) {
                bestArea = w * ht;
                bestSized = h;
            }
            return true;
        }, IntPtr.Zero);
        return bestHooked != IntPtr.Zero ? bestHooked : bestSized;
    }

    public static string GetTitle(IntPtr h) {
        if (h == IntPtr.Zero) return "";
        var sb = new StringBuilder(512);
        GetWindowTextW(h, sb, sb.Capacity);
        return sb.ToString();
    }
}
"@
}
Add-Type -AssemblyName System.Drawing
$p = Get-Process victory, victory_sm -ErrorAction SilentlyContinue | Select-Object -First 1
if (-not $p) { Write-Host 'The game is not running.'; return }
# The game's window is in the screen's own pixels (DPI-aware): ask its size in them too, or
# on a 125 % screen the picture is cut to 80 % of it (-4: per-monitor aware v2, this thread only).
[VicWin]::SetThreadDpiAwarenessContext([IntPtr](-4)) | Out-Null
$h = [VicWin]::FindGameWindow([uint32]$p.Id)
if ($h -eq [IntPtr]::Zero) { $h = $p.MainWindowHandle }
if ($h -eq [IntPtr]::Zero) { Write-Host 'No visible game window yet.'; return }
for ($i = 0; $i -lt $Enter; $i++) {
    [VicWin]::SetForegroundWindow($h) | Out-Null
    [VicWin]::keybd_event(0x0D, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 200
    [VicWin]::keybd_event(0x0D, 0, 2, [UIntPtr]::Zero); Start-Sleep 3
}
$r = New-Object VicWin+RECT
[VicWin]::GetWindowRect($h, [ref]$r) | Out-Null
$w = $r.R - $r.L; $ht = $r.B - $r.T
if ($w -le 0 -or $ht -le 0) { Write-Host "Game window has empty rect (${w}x${ht})."; return }
$bmp = New-Object System.Drawing.Bitmap $w, $ht
$g = [System.Drawing.Graphics]::FromImage($bmp); $dc = $g.GetHdc()
[VicWin]::PrintWindow($h, $dc, 2) | Out-Null
$g.ReleaseHdc($dc); $bmp.Save($Out)
"$Out  $([VicWin]::GetTitle($h))"
