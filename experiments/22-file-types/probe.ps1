# 在虛擬機裡確認 Windows 如何處理檔案關聯。由主機的腳本載入，不可以在實體電腦執行。
if ((Get-CimInstance Win32_ComputerSystem).Manufacturer -notlike 'VMware*') { throw '不在虛擬機裡' }
$P = 'C:\Users\Public\assoc'; [void](New-Item -ItemType Directory -Force $P)
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System; using System.Text; using System.Collections.Generic; using System.Runtime.InteropServices;
[ComImport, Guid("973810ae-9599-4b88-9e4d-6ee98c9552da"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
public interface IEnumAssocHandlers { [PreserveSig] int Next(int n, out IAssocHandler h, out int got); }
[ComImport, Guid("F04061AC-1659-4a3f-A954-775AA57FC083"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
public interface IAssocHandler {
 [PreserveSig] int GetName([MarshalAs(UnmanagedType.LPWStr)] out string s);
 [PreserveSig] int GetUIName([MarshalAs(UnmanagedType.LPWStr)] out string s); }
public static class A {
 [DllImport("shell32.dll", CharSet=CharSet.Unicode)] static extern int SHAssocEnumHandlers(string ext, int filter, out IEnumAssocHandlers e);
 [DllImport("shlwapi.dll", CharSet=CharSet.Unicode)] static extern int AssocQueryStringW(int f, int s, string a, string x, StringBuilder o, ref int n);
 [DllImport("shell32.dll")] public static extern void SHChangeNotify(int e, int f, IntPtr a, IntPtr b);
 public static string List(string ext, int filter) { IEnumAssocHandlers e; int r = SHAssocEnumHandlers(ext, filter, out e); if (r != 0) return "0x" + r.ToString("X8");
  var l = new List<string>(); IAssocHandler h; int g; while (e.Next(1, out h, out g) == 0 && g == 1) { string u; h.GetUIName(out u); l.Add(u); } return string.Join(",", l); }
 public static string Query(string ext, int what) { var b = new StringBuilder(1024); int n = 1024; int r = AssocQueryStringW(0, what, ext, null, b, ref n); return r == 0 ? b.ToString() : "0x" + r.ToString("X8"); } }
"@
function Notify { [A]::SHChangeNotify(0x08000000, 0x1000, [IntPtr]::Zero, [IntPtr]::Zero); Start-Sleep -Milliseconds 800 }
# 測試 App 啟動時把收到的參數寫進檔案，然後結束。
function Build-App($name) {
  $exe = "$P\$name.exe"; if (Test-Path $exe) { return }
  Add-Type -OutputAssembly $exe -OutputType WindowsApplication -TypeDefinition @"
using System.IO; using System.Reflection;
[assembly: AssemblyTitle("$name")] [assembly: AssemblyDescription("$name")] [assembly: AssemblyProduct("$name")]
class X { static void Main(string[] a) { File.WriteAllText(@"$P\$name.txt", a.Length + "|" + string.Join("|", a)); } }
"@ }
function Set-Value($key, $name, $data) { $k = [Microsoft.Win32.Registry]::$($key.Split('\')[0]).CreateSubKey($key.Substring($key.IndexOf('\') + 1)); $k.SetValue($name, $data); $k.Close() }
function Add-ProgId($root, $id, $app) { $c = "$root\Software\Classes\$id"
  Set-Value $c '' "$app 文件"; Set-Value "$c\DefaultIcon" '' "`"$P\$app.exe`",0"; Set-Value "$c\shell\open\command" '' "`"$P\$app.exe`" `"%1`"" }
function Add-OpenWith($root, $ext, $id) { Set-Value "$root\Software\Classes\$ext\OpenWithProgids" $id '' }
function Set-Default($root, $ext, $id) { Set-Value "$root\Software\Classes\$ext" '' $id }
function Choice($ext) { Test-Path "HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\$ext\UserChoice" }
function Shot($name) { $s = [Windows.Forms.Screen]::PrimaryScreen.Bounds; $b = New-Object Drawing.Bitmap $s.Width, $s.Height
  $g = [Drawing.Graphics]::FromImage($b); $g.CopyFromScreen(0, 0, 0, 0, $b.Size); $b.Save("$P\$name.png") }
# 由檔案總管開啟，和使用者按兩下相同。傳回啟動的 App，或是否出現選擇 App 的視窗。
function Open-File($ext, $shot) {
  Remove-Item $P\App?.txt -EA 0; $f = "$P\測試 檔案$ext"; Set-Content $f 'x'
  Start-Process explorer.exe "`"$f`""; $r = 'nothing'
  for ($i = 0; $i -lt 30; $i++) { Start-Sleep -Milliseconds 200
    $t = Get-ChildItem $P\App?.txt -EA 0; if ($t) { Start-Sleep -Milliseconds 200; $r = "$($t.BaseName -join '+') args=$((Get-Content $t -Encoding UTF8) -join '+')"; break }
    if (Get-Process OpenWith -EA 0) { $r = 'dialog' } }
  if ($shot) { Shot $shot }; Get-Process OpenWith -EA 0 | Stop-Process -Force; $r }
function Report($tag, $ext, $shot) { "[$tag] 清單=$([A]::List($ext, 0)) 建議=$([A]::List($ext, 1)) 執行檔=$([A]::Query($ext, 2)) UserChoice=$(Choice $ext) 開啟=$(Open-File $ext $shot)" }
Build-App App1; Build-App App2
