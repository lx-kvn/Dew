# 只拍指定程式自己的視窗（PrintWindow），不會拍到桌面上的其他東西。
# 用法：pwsh shot.ps1 <程序 id> <輸出.png>
param([int]$ProcId, [string]$Out)

Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class W {
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint f);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr h, int a, out RECT r, int s);
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    public struct RECT { public int L, T, R, B; }
}
"@

# 不宣告的話系統會把座標縮放過，跟 DWM 給的實際像素對不上
[void][W]::SetProcessDPIAware()
$p = Get-Process -Id $ProcId
$h = $p.MainWindowHandle
if ($h -eq [IntPtr]::Zero) { throw "找不到視窗" }
$r = New-Object W+RECT
[void][W]::GetWindowRect($h, [ref]$r)
$bmp = New-Object System.Drawing.Bitmap ($r.R - $r.L), ($r.B - $r.T)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$dc = $g.GetHdc()
[void][W]::PrintWindow($h, $dc, 2)   # PW_RENDERFULLCONTENT：用 GPU 畫的視窗也拍得到
$g.ReleaseHdc($dc)
# 去掉系統加在視窗外圍、看不見的邊框
$f = New-Object W+RECT
[void][W]::DwmGetWindowAttribute($h, 9, [ref]$f, 16)  # DWMWA_EXTENDED_FRAME_BOUNDS
$crop = New-Object System.Drawing.Rectangle ($f.L - $r.L), ($f.T - $r.T), ($f.R - $f.L), ($f.B - $f.T)
$bmp.Clone($crop, $bmp.PixelFormat).Save($Out, [System.Drawing.Imaging.ImageFormat]::Png)
