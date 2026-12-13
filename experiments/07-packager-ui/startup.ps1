# 從外面量「啟動 → 視窗出現」：每 2 ms 看一次程式有沒有可見的主視窗。
# 三個雛形都用同一種量法，數字才能比。用法：pwsh startup.ps1 <exe> <次數> [參數…]
param([string]$Exe, [int]$Times, [Parameter(ValueFromRemainingArguments)] [string[]]$Rest)

$out = foreach ($i in 1..$Times) {
    $sw = [Diagnostics.Stopwatch]::StartNew()
    $p = if ($Rest) { Start-Process $Exe -ArgumentList $Rest -PassThru } else { Start-Process $Exe -PassThru }
    while ($true) {
        $p.Refresh()
        if ($p.MainWindowHandle -ne [IntPtr]::Zero) { break }
        if ($sw.ElapsedMilliseconds -gt 10000) { break }
        Start-Sleep -Milliseconds 2
    }
    $ms = $sw.ElapsedMilliseconds
    Stop-Process -Id $p.Id -Force
    Start-Sleep -Milliseconds 300
    $ms
}
$out -join ', '
