# 在虛擬機裡確認 Windows 如何把檔案移到資源回收筒。由主機的腳本載入，不可以在實體電腦執行。
if ((Get-CimInstance Win32_ComputerSystem).Manufacturer -notlike 'VMware*') { throw '不在虛擬機裡' }
$P = 'C:\Users\Public\bin'; [void](New-Item -ItemType Directory -Force $P)
Add-Type @"
using System; using System.Runtime.InteropServices;
[ComImport, Guid("43826d1e-e718-42ee-bc55-a1e261c37bfe"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
public interface IShellItem { void a(); void b(); [PreserveSig] int GetDisplayName(uint k, [MarshalAs(UnmanagedType.LPWStr)] out string s); void c(); void d(); }
[ComImport, Guid("947aab5f-0a5c-4c13-b4d6-4bf7836fc9f8"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
public interface IFileOperation {
 [PreserveSig] int Advise(IFileOperationProgressSink s, out uint c); void Unadvise(uint c); void SetOperationFlags(uint f);
 void e1(); void e2(); void e3(); void e4(); void e5(); void e6(); void e7(); void e8(); void e9(); void e10(); void e11(); void e12();
 [PreserveSig] int DeleteItem(IShellItem i, IntPtr s); void e13(); void e14();
 [PreserveSig] int PerformOperations(); [PreserveSig] int GetAnyOperationsAborted(out bool b); }
[ComImport, Guid("04b0f1a7-9490-44bc-96e1-4296a31252e2"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
public interface IFileOperationProgressSink {
 [PreserveSig] int StartOperations(); [PreserveSig] int FinishOperations(int hr);
 [PreserveSig] int PreRenameItem(uint f, IntPtr i, IntPtr n); [PreserveSig] int PostRenameItem(uint f, IntPtr i, IntPtr n, int hr, IntPtr c);
 [PreserveSig] int PreMoveItem(uint f, IntPtr i, IntPtr d, IntPtr n); [PreserveSig] int PostMoveItem(uint f, IntPtr i, IntPtr d, IntPtr n, int hr, IntPtr c);
 [PreserveSig] int PreCopyItem(uint f, IntPtr i, IntPtr d, IntPtr n); [PreserveSig] int PostCopyItem(uint f, IntPtr i, IntPtr d, IntPtr n, int hr, IntPtr c);
 [PreserveSig] int PreDeleteItem(uint f, IntPtr i); [PreserveSig] int PostDeleteItem(uint f, IntPtr i, int hr, IntPtr created);
 [PreserveSig] int PreNewItem(uint f, IntPtr d, IntPtr n); [PreserveSig] int PostNewItem(uint f, IntPtr d, IntPtr n, IntPtr t, uint a, int hr, IntPtr i);
 [PreserveSig] int UpdateProgress(uint t, uint s); [PreserveSig] int ResetTimer(); [PreserveSig] int PauseTimer(); [PreserveSig] int ResumeTimer(); }
public class Sink : IFileOperationProgressSink { public bool Guard; public string Log = "";
 public int StartOperations(){return 0;} public int FinishOperations(int hr){ Log += " 結束=" + hr.ToString("X8"); return 0;}
 public int PreRenameItem(uint f, IntPtr i, IntPtr n){return 0;} public int PostRenameItem(uint f, IntPtr i, IntPtr n, int hr, IntPtr c){return 0;}
 public int PreMoveItem(uint f, IntPtr i, IntPtr d, IntPtr n){return 0;} public int PostMoveItem(uint f, IntPtr i, IntPtr d, IntPtr n, int hr, IntPtr c){return 0;}
 public int PreCopyItem(uint f, IntPtr i, IntPtr d, IntPtr n){return 0;} public int PostCopyItem(uint f, IntPtr i, IntPtr d, IntPtr n, int hr, IntPtr c){return 0;}
 // 0x80 是 TSF_DELETE_RECYCLE_IF_POSSIBLE。沒有這個旗標時表示會永久刪除。
 public int PreDeleteItem(uint f, IntPtr i){ Log += " 之前=" + f.ToString("X"); return Guard && (f & 0x80) == 0 ? unchecked((int)0x80004004) : 0; }
 public int PostDeleteItem(uint f, IntPtr i, int hr, IntPtr c){ Log += " 之後=" + f.ToString("X") + "/" + hr.ToString("X8") + "/" + (c == IntPtr.Zero ? "沒有新項目" : "有新項目"); return 0; }
 public int PreNewItem(uint f, IntPtr d, IntPtr n){return 0;} public int PostNewItem(uint f, IntPtr d, IntPtr n, IntPtr t, uint a, int hr, IntPtr i){return 0;}
 public int UpdateProgress(uint t, uint s){return 0;} public int ResetTimer(){return 0;} public int PauseTimer(){return 0;} public int ResumeTimer(){return 0;} }
public static class R {
 [DllImport("shell32.dll", CharSet=CharSet.Unicode)] static extern int SHCreateItemFromParsingName(string p, IntPtr b, [In] ref Guid g, out IShellItem i);
 public static string Go(string path, uint flags, bool guard) { var g = typeof(IShellItem).GUID; IShellItem i; int r = SHCreateItemFromParsingName(path, IntPtr.Zero, ref g, out i);
  if (r != 0) return "建立項目=" + r.ToString("X8");
  var o = (IFileOperation)Activator.CreateInstance(Type.GetTypeFromCLSID(new Guid("3ad05575-8857-4850-9277-11b85bdb8e09"))); var s = new Sink { Guard = guard }; uint c; o.Advise(s, out c);
  o.SetOperationFlags(flags); int d = o.DeleteItem(i, IntPtr.Zero); int p = o.PerformOperations(); bool a; o.GetAnyOperationsAborted(out a);
  return "加入=" + d.ToString("X8") + " 執行=" + p.ToString("X8") + " 中止=" + a + s.Log; } }
"@
$SILENT = 0x4 -bor 0x10 -bor 0x400 -bor 0x200   # 不顯示進度、不詢問、不顯示錯誤、不詢問建立資料夾
$UNDO = 0x40; $RECYCLE = 0x80000; $EARLY = 0x100000
function Sid { [Security.Principal.WindowsIdentity]::GetCurrent().User.Value }
# 每個帳號的資源回收筒中，原始路徑包含 $name 的檔案。要以系統管理員執行才看得到全部。
function Bins($name) { Get-ChildItem C:\`$Recycle.Bin -Directory -Force -EA 0 | % { $s = $_.Name; Get-ChildItem $_.FullName -Filter '$I*' -Force -EA 0 | ? { [Text.Encoding]::Unicode.GetString([IO.File]::ReadAllBytes($_.FullName)) -like "*$name*" } | % { $s } } }
function Try-Bin($tag, $file, $flags = ($SILENT -bor $RECYCLE), $guard = $true) {
  $r = [R]::Go($file, $flags, $guard); Start-Sleep -Milliseconds 300
  "[$tag] 檔案還在=$([IO.File]::Exists($file)) 在自己的回收筒=$([bool]((New-Object -ComObject Shell.Application).NameSpace(10).Items() | ? { $_.Name -like ([IO.Path]::GetFileNameWithoutExtension($file) + '*') })) $r" }
function New-File($path, $kb = 1) { [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($path)); [IO.File]::WriteAllBytes($path, (New-Object byte[] ($kb * 1024))); $path }
