"""在虛擬機確認 Visual C++ 可轉散發套件和 .NET 桌面執行階段的判斷、安裝和結束代碼。

用法：python -X utf8 vm_runtimes.py <安裝程式的資料夾> <虛擬機工具 vmlib.py 的資料夾> [busy]
busy 先移除原本的 Visual C++，再測試第一次安裝和同時安裝兩個元件。
資料夾要有 vc-x64.exe、vc-x86.exe、vc-x64-old.exe、desktop-x64.exe。規則見 docs/vm-testing.md。
"""
import os, sys
FILES, TOOLS = map(os.path.abspath, sys.argv[1:3])
BUSY = "busy" in sys.argv[3:]
os.environ["VM_LOCK_OWNER"] = "dew-m9"
sys.path.insert(0, TOOLS)
from vmlib import GUEST, boot, machine, ps, say

NAMES = ["vc-x64.exe", "vc-x86.exe", "vc-x64-old.exe", "desktop-x64.exe"]
BASE = r'''
$P='C:\Users\Public'
# 執行一次，傳回結束代碼和秒數。超過時間時結束它，傳回 timeout。
function Run($exe,$arg='/install /quiet /norestart',$sec=180){ $t=[Diagnostics.Stopwatch]::StartNew()
 $i=New-Object Diagnostics.ProcessStartInfo "$P\$exe",$arg; $i.UseShellExecute=$false
 try { $x=[Diagnostics.Process]::Start($i) } catch { return "start-failed $($_.Exception.InnerException.NativeErrorCode)" }
 $c=if($x.WaitForExit($sec*1000)){ $x.ExitCode } else { & taskkill /f /t /pid $x.Id | Out-Null; 'timeout' }
 "$c ($([math]::Round($t.Elapsed.TotalSeconds,1)) s)" }
function State { foreach($v in 'Registry64','Registry32'){ $b=[Microsoft.Win32.RegistryKey]::OpenBaseKey('LocalMachine',$v)
  foreach($a in 'x64','x86'){ $k=$b.OpenSubKey("SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\$a")
   if($k){ "  $v vc ${a}: Installed=$($k.GetValue('Installed')) Version=$($k.GetValue('Version'))" }
   $d=$b.OpenSubKey("SOFTWARE\dotnet\Setup\InstalledVersions\$a")
   if($d){ $f=$d.OpenSubKey('sharedfx\Microsoft.WindowsDesktop.App'); "  $v dotnet ${a}: InstallLocation=$($d.GetValue('InstallLocation')) desktop=$(if($f){$f.GetValueNames() -join ','})" } } }
 "  dll x64=$(Test-Path C:\Windows\System32\vcruntime140.dll) x86=$(Test-Path C:\Windows\SysWOW64\vcruntime140.dll)"
 "  folder=$((Get-ChildItem 'C:\Program Files\dotnet\shared\Microsoft.WindowsDesktop.App' -EA 0).Name -join ',')" }
function Sig($f){ $s=Get-AuthenticodeSignature "$P\$f"; "$($s.Status) | $($s.SignerCertificate.Subject) | $($s.SignerCertificate.Issuer)" }
'''
STEPS = [
 ("一開始的狀態", False, "State"),
 ("簽章，虛擬機沒有網路", False, r'''foreach($f in 'vc-x64.exe','vc-x86.exe','vc-x64-old.exe','desktop-x64.exe'){ "${f}: $(Sig $f)" }
$b=[IO.File]::ReadAllBytes("$P\vc-x86.exe"); $b[200000]=$b[200000] -bxor 1; [IO.File]::WriteAllBytes("$P\bad.exe",$b); "改過一個位元組: $(Sig 'bad.exe')"'''),
 ("一般權限執行，權限確認視窗沒有人回應", True, r'''"elevated=$(([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole('Administrators'))"
$j=Start-Job { Start-Sleep 12; (Get-Process consent -EA 0 | Measure-Object).Count }; "結束代碼: $(Run 'vc-x86.exe' '/install /quiet /norestart' 20)"; "consent 數量: $(Receive-Job $j -Wait)"; State'''),
 ("保持開啟時能不能替換，並安裝 VC x64", False, r'''Get-Process consent -EA 0 | Stop-Process -Force -EA 0
$h=[IO.File]::Open("$P\vc-x64.exe",'Open','Read','Read')
foreach($t in @(@('改名',{[IO.File]::Move("$P\vc-x64.exe","$P\moved.exe")}),@('刪除',{[IO.File]::Delete("$P\vc-x64.exe")}),@('寫入',{[IO.File]::Open("$P\vc-x64.exe",'Open','Write','ReadWrite').Close()}))){ try { & $t[1]; "$($t[0]): 成功" } catch { "$($t[0]): 被拒絕" } }
"結束代碼: $(Run 'vc-x64.exe')"; $h.Close(); State'''),
 ("再安裝一次相同的版本", False, r'''"結束代碼: $(Run 'vc-x64.exe')"'''),
 ("已經有新版時安裝舊版", False, r'''"舊版的版本: $((Get-Item "$P\vc-x64-old.exe").VersionInfo.FileVersion)"; "結束代碼: $(Run 'vc-x64-old.exe')"; State'''),
 ("安裝 VC x86", False, r'''"結束代碼: $(Run 'vc-x86.exe')"; State'''),
 ("安裝 .NET 桌面執行階段", False, r'''"結束代碼: $(Run 'desktop-x64.exe')"; "再一次: $(Run 'desktop-x64.exe')"; State'''),
 ("移除 .NET 桌面執行階段", False, r'''"結束代碼: $(Run 'desktop-x64.exe' '/uninstall /quiet /norestart')"; State'''),
 ("損壞的安裝程式", False, r'''"結束代碼: $(Run 'bad.exe' '/install /quiet /norestart' 60)"'''),
 ("移除 VC x64", False, r'''"結束代碼: $(Run 'vc-x64.exe' '/uninstall /quiet /norestart')"; State'''),
]
BUSY_STEPS = [
 ("移除原本的 VC", False, r'''"x64 先更新: $(Run 'vc-x64.exe')"; "x86 先更新: $(Run 'vc-x86.exe')"
"移除 x64: $(Run 'vc-x64.exe' '/uninstall /quiet /norestart')"; "移除 x86: $(Run 'vc-x86.exe' '/uninstall /quiet /norestart')"; State'''),
 ("沒有 VC 時第一次安裝 x64", False, r'''"結束代碼: $(Run 'vc-x64.exe')"; State'''),
 ("安裝 .NET 的同時安裝 VC x86", False, r'''$t=[Diagnostics.Stopwatch]::StartNew()
$d=Start-Process "$P\desktop-x64.exe" '/install /quiet /norestart' -PassThru; $null=$d.Handle
for($i=0;$i -lt 300;$i++){ if(Test-Path 'C:\Program Files\dotnet\shared'){break}; Start-Sleep -Milliseconds 100 }
"VC 在 $([math]::Round($t.Elapsed.TotalSeconds,1)) 秒開始，.NET 已經結束: $($d.HasExited)"
"VC 結束代碼: $(Run 'vc-x86.exe' "/install /quiet /norestart /log $P\x86.log" 120)，在 $([math]::Round($t.Elapsed.TotalSeconds,1)) 秒結束"
$d.WaitForExit(120000) | Out-Null; ".NET 結束代碼: $($d.ExitCode)，使用 $([math]::Round(($d.ExitTime-$d.StartTime).TotalSeconds,1)) 秒"
Get-ChildItem "$P\x86*.log" | Select-String -Pattern '1618|another install|MSIExecute' | Select-Object -First 8 | % { "  $($_.Filename): $($_.Line)" }; State'''),
]
out = []
with machine("實驗 26：安裝元件") as vm:
    boot(vm)
    for n in NAMES:
        vm.copy_in(os.path.join(FILES, n), rf"{GUEST}\{n}")
    say("檔案已傳送")
    for title, interactive, body in (BUSY_STEPS if BUSY else STEPS):
        text = ps(vm, BASE + body, interactive=interactive).strip()
        say(title + "\n" + text)
        out.append(f"## {title}\n\n```\n{text}\n```\n")
        with open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "results", "vm-busy.md" if BUSY else "vm.md"), "w", encoding="utf-8", newline="\n") as f:
            f.write("\n".join(out))
