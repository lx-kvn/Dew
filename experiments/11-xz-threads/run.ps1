# 實驗 11：限制核心數的多核心壓縮。沿用實驗 10 的程式（exp10-xz-settings.exe）。
# 用法（在這個資料夾）：.\run.ps1 [-Only haze|big]
# 先在 ../10-xz-settings 跑過 cargo build --release。
# 輸出寫到 ../../../實驗/11-輸出/（壓縮檔用完就刪），結果一行一筆。
param([string]$Only = "")
$ErrorActionPreference = "Stop"
$exe = (Resolve-Path "..\..\..\編譯產物\cargo-target-exp\release\exp10-xz-settings.exe").Path
$out = (Resolve-Path "..\..\..\實驗\11-輸出").Path
$data = @{
    haze = (Resolve-Path "..\..\..\實驗\測試資料\haze-0.2.0").Path
    big  = (Resolve-Path "..\..\..\實驗\測試資料\big-deps").Path
}
# 名稱、等級、extreme、執行緒、區塊 MB（0 = 預設，字典的 3 倍）
$configs = @(
    @("9-2t", 9, 0, 2, 0),
    @("9-4t", 9, 0, 4, 0),
    @("9-2t-b64", 9, 0, 2, 64),
    @("9-4t-b64", 9, 0, 4, 64),
    @("9-4t-b96", 9, 0, 4, 96),
    @("8-4t", 8, 0, 4, 0),
    @("7-4t", 7, 0, 4, 0),
    @("6-4t", 6, 0, 4, 0)
)
$log = Join-Path $out "results.txt"
foreach ($d in "haze", "big") {
    if ($Only -and $Only -ne $d) { continue }
    foreach ($c in $configs) {
        $f = Join-Path $out "$d-$($c[0]).xz"
        $line = & $exe c $data[$d] $f $c[1] $c[2] $c[3] $c[4]
        $d0 = & $exe d $f 0
        $d2 = & $exe d $f 2
        $d4 = & $exe d $f 4
        $row = "data=$d cfg=$($c[0]) | $line | $d0 | $d2 | $d4"
        $row
        Add-Content -Path $log -Value $row -Encoding utf8
        Remove-Item $f
    }
}
