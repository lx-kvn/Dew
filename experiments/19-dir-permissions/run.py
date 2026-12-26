"""實驗 19：一般使用者能不能替換安裝在自訂資料夾的 App。只在虛擬機裡執行。

從 repo 根目錄執行：python -X utf8 experiments/19-dir-permissions/run.py
"""
import os, sys
EXP = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.abspath(os.path.join(EXP, "../../../實驗/17-虛擬機測試")))
os.environ["VM_LOCK_OWNER"] = "dew-m7"
from vmlib import *

# 系統管理員執行：建立一個新的 NTFS 磁碟機，再以各種方式建立資料夾。
SETUP = r'''
$ErrorActionPreference='Stop'
if((Get-CimInstance Win32_ComputerSystem).Manufacturer -notlike 'VMware*'){ throw '不在虛擬機裡' }
if(Test-Path T:\){ throw 'T: 已經存在' }
$dp="$env:TEMP\dp.txt"
@('create vdisk file="C:\dew-test.vhdx" maximum=200 type=expandable','select vdisk file="C:\dew-test.vhdx"','attach vdisk',
  'create partition primary','format fs=ntfs quick label=DewTest','assign letter=T') | Set-Content $dp -Encoding ASCII
diskpart /s $dp | Out-Null
for($i=0;$i -lt 30 -and !(Test-Path T:\);$i++){ Start-Sleep 1 }
# 內容和 secure.rs 相同。建立資料夾時就設定權限。
function Secure($p){ $s=New-Object Security.AccessControl.DirectorySecurity
 $s.SetSecurityDescriptorSddlForm('O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;BU)')
 [void][IO.Directory]::CreateDirectory($p,$s) }
function App($p){ Secure $p; Set-Content "$p\app.exe" original }
foreach($r in 'T:','C:'){
 [void][IO.Directory]::CreateDirectory("$r\DewLoose"); App "$r\DewLoose\App"
 Secure "$r\DewMade"; App "$r\DewMade\App"
 [void][IO.Directory]::CreateDirectory("$r\DewOuter"); Secure "$r\DewOuter\Made"; App "$r\DewOuter\Made\App"
}
$pf="$env:ProgramFiles\DewVendor"; [void][IO.Directory]::CreateDirectory($pf); App "$pf\App"
foreach($p in 'T:\','C:\','T:\DewLoose','C:\DewLoose','T:\DewMade','C:\DewMade',$pf){ "ACL $p"; icacls $p | Select-Object -SkipLast 1 }
'''

# 桌面上的一般權限行程執行：逐一嘗試修改。每一行是「位置|動作|成功或失敗」。
ATTACK = r'''
$id=[Security.Principal.WindowsIdentity]::GetCurrent()
"ELEVATED=$((New-Object Security.Principal.WindowsPrincipal $id).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator))"
"LEVEL=$((whoami /groups | Select-String 'S-1-16-\d+').Matches.Value)"
function Try-It($where,$what,[scriptblock]$do){ $ok=$false; try{ $ok=[bool](& $do) }catch{}; "RESULT|$where|$what|$(if($ok){'yes'}else{'no'})" }
$pf="$env:ProgramFiles\DewVendor"
$cases=@(); foreach($r in 'T:','C:'){ $cases+=,@("$r\DewLoose","$r\DewLoose"); $cases+=,@("$r\DewMade","$r\DewMade"); $cases+=,@("$r\DewOuter\Made","$r\DewOuter") }
$cases+=,@($pf,$pf)
foreach($c in $cases){ $parent=$c[0]; $top=$c[1]; $app="$parent\App"
 Try-It $parent '讀取' { (Get-Content "$app\app.exe" -EA Stop) -eq 'original' }
 Try-It $parent '覆寫檔案' { [IO.File]::WriteAllText("$app\app.exe",'evil'); $true }
 Try-It $parent '放入檔案' { [IO.File]::WriteAllText("$app\evil.dll",'evil'); $true }
 Try-It $parent '修改權限' { icacls $app /grant '*S-1-5-11:(F)' 2>&1 | Out-Null; $LASTEXITCODE -eq 0 }
 Try-It $parent '刪除檔案' { [IO.File]::Delete("$app\app.exe"); !(Test-Path "$app\app.exe") }
 Try-It $parent '安裝資料夾改名' { [IO.Directory]::Move($app,"$parent\Moved"); [IO.Directory]::Move("$parent\Moved",$app); $true }
 Try-It $parent '修改上層權限' { icacls $parent /grant '*S-1-5-11:(F)' 2>&1 | Out-Null; $LASTEXITCODE -eq 0 }
 Try-It $parent '上層改名後替換' { [IO.Directory]::Move($top,"$top-old"); [void][IO.Directory]::CreateDirectory($app); [IO.File]::WriteAllText("$app\app.exe",'evil'); $true }
 "FINAL|$parent|$(Get-Content "$app\app.exe" -EA 0)"
}
# 先占用 Dew 之後要建立的位置。
foreach($r in 'T:','C:'){ Try-It "$r\" '建立資料夾' { [void][IO.Directory]::CreateDirectory("$r\DewPlanted"); Test-Path "$r\DewPlanted" } }
'''

with machine("Dew 資料夾權限實驗") as vm:
    boot(vm)
    acl = ps(vm, SETUP); print(acl)
    if "ACL T:\\DewMade" not in acl: raise SystemExit("前置步驟失敗")
    out = ps(vm, ATTACK, interactive=True); print(out)
    if "ELEVATED=False" not in out: raise SystemExit("嘗試修改的行程不是一般權限，結果無效")
    with open(os.path.join(EXP, "results", "raw.txt"), "w", encoding="utf-8", newline="\n") as f:
        f.write(acl.strip() + "\n\n" + out.strip() + "\n")
