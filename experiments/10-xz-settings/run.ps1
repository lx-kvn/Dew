# 實驗 10 的全部組合：每種壓縮設定壓一次，再用單核心和 8 核心各解一次。
# 用法（在這個資料夾）：.\run.ps1 [-Only haze|big]
# 輸出寫到 ../../../實驗/10-輸出/（壓縮檔用完就刪），結果一行一筆。
param([string]$Only = "")
$ErrorActionPreference = "Stop"
$exe = (Resolve-Path "..\..\..\編譯產物\cargo-target-exp\release\exp10-xz-settings.exe").Path
$out = (Resolve-Path "..\..\..\實驗\10-輸出").Path
$data = @{
    haze = (Resolve-Path "..\..\..\實驗\測試資料\haze-0.2.0").Path
    big  = (Resolve-Path "..\..\..\實驗\測試資料\big-deps").Path
}
# 名稱、等級、extreme、執行緒、區塊 MB（0 = 預設）
$configs = @(
    @("9e-1t", 9, 1, 0, 0),
    @("9-1t", 9, 0, 0, 0),
    @("6-1t", 6, 0, 0, 0),
    @("9e-8t", 9, 1, 8, 0),
    @("9e-8t-b64", 9, 1, 8, 64),
    @("9e-8t-b32", 9, 1, 8, 32),
    @("9-8t-b32", 9, 0, 8, 32),
    @("6-8t", 6, 0, 8, 0)
)
$log = Join-Path $out "results.txt"
foreach ($d in "haze", "big") {
    if ($Only -and $Only -ne $d) { continue }
    foreach ($c in $configs) {
        $f = Join-Path $out "$d-$($c[0]).xz"
        $line = & $exe c $data[$d] $f $c[1] $c[2] $c[3] $c[4]
        $d0 = & $exe d $f 0
        $d8 = & $exe d $f 8
        $row = "data=$d cfg=$($c[0]) | $line | $d0 | $d8"
        $row
        Add-Content -Path $log -Value $row -Encoding utf8
        Remove-Item $f
    }
}
