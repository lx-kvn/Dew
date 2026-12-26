#Requires -Version 7
# 編譯發行版，並整理成品資料夾（任務單 125、127）。
# 先編譯空殼 stub.exe，再透過環境變數 DEW_STUB 把它放進 Dew.exe 和命令列。
# 成品是 Dew.exe、bin\dew.exe、LICENSE 和 THIRD-PARTY-LICENSES.txt。只覆蓋這四個檔案，不刪除任何東西。
# 編譯器會把原始碼的路徑寫進執行檔。編譯時以 --remap-path-prefix 替換 Cargo 資料夾、編譯輸出資料夾和
# repo 根目錄的路徑，複製之前再檢查三個執行檔。檢查失敗時不複製任何檔案（任務單 147）。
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
$hadFlags = Test-Path -LiteralPath Env:CARGO_ENCODED_RUSTFLAGS
$previousFlags = $env:CARGO_ENCODED_RUSTFLAGS
$repo = Split-Path -Parent $PSScriptRoot

Push-Location -LiteralPath $repo
try {
    # 編譯輸出的路徑可能含有中文。
    [Console]::OutputEncoding = [System.Text.Encoding]::UTF8
    $metadata = cargo metadata --no-deps --format-version 1 --locked
    if ($LASTEXITCODE -ne 0) {
        throw "cargo metadata 失敗，結束代碼 $LASTEXITCODE。"
    }
    $targetDir = ($metadata | ConvertFrom-Json).target_directory
    $release = Join-Path $targetDir 'release'
    [Console]::OutputEncoding = $encoding

    $userDir = [Environment]::GetFolderPath('UserProfile')
    $cargoHome = if ($env:CARGO_HOME) {
        $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($env:CARGO_HOME)
    }
    else {
        Join-Path $userDir '.cargo'
    }
    $cargoHome = [System.IO.Path]::TrimEndingDirectorySeparator($cargoHome)

    # Cargo 在設定了 CARGO_ENCODED_RUSTFLAGS 時不讀取 RUSTFLAGS，這裡採用相同的順序。
    $flags = @(
        if ($hadFlags) {
            if ($previousFlags) { $previousFlags.Split([char]0x1F) }
        }
        elseif ($env:RUSTFLAGS) {
            $env:RUSTFLAGS.Split(' ', [System.StringSplitOptions]::RemoveEmptyEntries)
        }
        # 多個替換規則同時符合時，rustc 採用最後一個。
        "--remap-path-prefix=$cargoHome=cargo"
        "--remap-path-prefix=$targetDir=target"
        "--remap-path-prefix=$repo=dew"
    )
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]0x1F

    cargo build --release --locked -p stub
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build 失敗，結束代碼 $LASTEXITCODE。"
    }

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
    if ($hadFlags) {
        $env:CARGO_ENCODED_RUSTFLAGS = $previousFlags
    }
    elseif (Test-Path -LiteralPath Env:CARGO_ENCODED_RUSTFLAGS) {
        Remove-Item -LiteralPath Env:CARGO_ENCODED_RUSTFLAGS
    }
    [Console]::OutputEncoding = $encoding
    Pop-Location
}

# 在複製之前檢查執行檔是否仍然含有本機路徑。
# Latin1 把每個位元組對應到一個字元，因此可以用字串搜尋比對位元組，不需要在 PowerShell 中逐一比較。
$latin1 = [System.Text.Encoding]::Latin1
$needles = foreach ($path in $userDir, $cargoHome, $targetDir, $repo) {
    foreach ($text in $path.Replace('/', '\'), $path.Replace('\', '/')) {
        foreach ($textEncoding in [System.Text.Encoding]::UTF8, [System.Text.Encoding]::Unicode) {
            $latin1.GetString($textEncoding.GetBytes($text))
        }
    }
}
$leaked = foreach ($name in 'stub.exe', 'Dew.exe', 'dew-builder.exe') {
    $content = $latin1.GetString([System.IO.File]::ReadAllBytes((Join-Path $release $name)))
    foreach ($needle in $needles) {
        if ($content.Contains($needle, [System.StringComparison]::OrdinalIgnoreCase)) {
            $name
            break
        }
    }
}
if ($leaked) {
    throw "下列執行檔含有本機路徑：$($leaked -join '、')"
}

$binDir = Join-Path $outDir 'bin'
$null = [System.IO.Directory]::CreateDirectory($binDir)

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
