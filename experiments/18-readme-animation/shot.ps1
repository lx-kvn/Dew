param([string]$Exe, [string]$Config, [string]$OutDir)
# 開啟打包工具，只擷取它自己的視窗。--settings 不給值，所以不讀寫任何設定。
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System; using System.Runtime.InteropServices;
public class S {
  public struct R { public int l, t, r, b; }
  [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr v);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint f);
}
'@
[void][S]::SetProcessDpiAwarenessContext([IntPtr](-4))
$jobs = foreach ($l in 'zh-TW', 'en') { foreach ($m in 'light', 'dark') {
  [pscustomobject]@{ N = "packager-$l-$m"; P = Start-Process $Exe -ArgumentList @("--$m", '--lang', $l, '--open', "`"$Config`"", '--settings') -PassThru } } }
Start-Sleep 4
foreach ($j in $jobs) {
  $j.P.Refresh(); $h = $j.P.MainWindowHandle
  $r = New-Object S+R; [void][S]::GetWindowRect($h, [ref]$r)
  $b = [Drawing.Bitmap]::new($r.r - $r.l, $r.b - $r.t); $g = [Drawing.Graphics]::FromImage($b)
  $dc = $g.GetHdc(); [void][S]::PrintWindow($h, $dc, 2); $g.ReleaseHdc($dc)
  $b.Save((Join-Path $OutDir "$($j.N).png")); $g.Dispose(); $b.Dispose()
  Stop-Process -Id $j.P.Id -Confirm:$false
  "$($j.N) $($r.r - $r.l)x$($r.b - $r.t)"
}
