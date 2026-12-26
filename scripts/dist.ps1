#Requires -Version 7
# 編譯發行版，並整理成品資料夾（任務單 125、127）。
# 先編譯空殼 stub.exe，再透過環境變數 DEW_STUB 把它放進 Dew.exe 和命令列。
# 成品是 Dew.exe、bin\dew.exe、LICENSE 和 THIRD-PARTY-LICENSES.txt。只覆蓋這四個檔案，不刪除任何東西。
# 指定 -Zip 時另外把這四個檔案壓縮成一個檔案（任務單 143）。壓縮檔已經存在時不覆蓋。
param(
    [Parameter(Mandatory)][string]$Out,
    [string]$Zip
)

$ErrorActionPreference = 'Stop'

# 相對路徑以呼叫腳本時的位置計算，所以要在切換位置之前展開。
$outDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Out)
if ($Zip) {
    $zipPath = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Zip)
    # 在編譯之前檢查，不讓使用者等到最後才失敗。
    if (Test-Path -LiteralPath $zipPath) {
        throw "壓縮檔已經存在：$zipPath"
    }
}
$encoding = [Console]::OutputEncoding
$hadStub = Test-Path -LiteralPath Env:DEW_STUB
$previousStub = $env:DEW_STUB

Push-Location -LiteralPath (Split-Path -Parent $PSScriptRoot)
try {
    cargo build --release --locked -p stub
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build 失敗，結束代碼 $LASTEXITCODE。"
    }

    # 編譯輸出的路徑可能含有中文。
    [Console]::OutputEncoding = [System.Text.Encoding]::UTF8
    $metadata = cargo metadata --no-deps --format-version 1 --locked
    if ($LASTEXITCODE -ne 0) {
        throw "cargo metadata 失敗，結束代碼 $LASTEXITCODE。"
    }
    $release = Join-Path ($metadata | ConvertFrom-Json).target_directory 'release'
    [Console]::OutputEncoding = $encoding

    $env:DEW_STUB = Join-Path $release 'stub.exe'
    cargo build --release --locked -p builder -p packager
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build 失敗，結束代碼 $LASTEXITCODE。"
    }
}
finally {
    if ($hadStub) {
        $env:DEW_STUB = $previousStub
    }
    elseif (Test-Path -LiteralPath Env:DEW_STUB) {
        Remove-Item -LiteralPath Env:DEW_STUB
    }
    [Console]::OutputEncoding = $encoding
    Pop-Location
}

$binDir = Join-Path $outDir 'bin'
$null = [System.IO.Directory]::CreateDirectory($binDir)

$repo = Split-Path -Parent $PSScriptRoot
$files = @(
    @{ From = Join-Path $release 'Dew.exe'; To = Join-Path $outDir 'Dew.exe' }
    @{ From = Join-Path $release 'dew-builder.exe'; To = Join-Path $binDir 'dew.exe' }
    @{ From = Join-Path $repo 'LICENSE'; To = Join-Path $outDir 'LICENSE' }
    @{ From = Join-Path $repo 'THIRD-PARTY-LICENSES.txt'; To = Join-Path $outDir 'THIRD-PARTY-LICENSES.txt' }
)
foreach ($file in $files) {
    Copy-Item -LiteralPath $file.From -Destination $file.To
}
$files | ForEach-Object { $_.To }

if ($Zip) {
    $null = [System.IO.Directory]::CreateDirectory((Split-Path -Parent $zipPath))
    # Create 模式在檔案已經存在時會失敗，不會覆蓋。
    $archive = [System.IO.Compression.ZipFile]::Open($zipPath, [System.IO.Compression.ZipArchiveMode]::Create)
    try {
        foreach ($file in $files) {
            $name = [System.IO.Path]::GetRelativePath($outDir, $file.To).Replace('\', '/')
            $null = [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, $file.To, $name)
        }
    }
    finally {
        $archive.Dispose()
    }
    $zipPath
    "SHA-256: $((Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash)"
}
