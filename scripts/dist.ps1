#Requires -Version 7
# 編譯發行版，並整理成品資料夾（任務單 125、127）。
# 先編譯空殼 stub.exe，再透過環境變數 DEW_STUB 把它放進 Dew.exe 和命令列。
# 成品是 Dew.exe、bin\dew.exe、LICENSE 和 THIRD-PARTY-LICENSES.txt。只覆蓋這四個檔案，不刪除任何東西。
# 編譯器會把原始碼的路徑寫進執行檔。編譯時以 --remap-path-prefix 替換 Cargo 資料夾、編譯輸出資料夾和
# repo 根目錄的路徑，複製之前再檢查三個執行檔。檢查失敗時不複製任何檔案（任務單 147）。
# 複製之前也確認 Dew.exe 內嵌的公鑰正確，正式版本不含測試公鑰（任務單 179）。
# 指定 -Zip 時另外把這四個檔案壓縮成一個檔案（任務單 143）。壓縮檔已經存在時不覆蓋。
param(
    [Parameter(Mandatory)][string]$Out,
    [string]$Zip,
    [switch]$UpdateTest,
    [switch]$RequireUpdateKeys
)

$ErrorActionPreference = 'Stop'

if ($UpdateTest -and $RequireUpdateKeys) {
    throw '-UpdateTest 和 -RequireUpdateKeys 不能同時使用。'
}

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

$testKeysPath = $env:DEW_UPDATE_TEST_KEYS
$testPort = $env:DEW_UPDATE_TEST_PORT
if (-not $UpdateTest) {
    if (-not [string]::IsNullOrEmpty($testKeysPath) -or -not [string]::IsNullOrEmpty($testPort)) {
        throw '已設定更新測試的環境變數。產生測試版本時使用 -UpdateTest。'
    }
}
else {
    $missing = @()
    if ([string]::IsNullOrEmpty($testKeysPath)) {
        $missing += 'DEW_UPDATE_TEST_KEYS'
    }
    if ([string]::IsNullOrEmpty($testPort)) {
        $missing += 'DEW_UPDATE_TEST_PORT'
    }
    if ($missing.Count -gt 0) {
        throw "使用 -UpdateTest 時缺少環境變數：$($missing -join '、')。"
    }
    if (-not [System.IO.Path]::IsPathFullyQualified($testKeysPath)) {
        throw 'DEW_UPDATE_TEST_KEYS 必須是完整路徑。'
    }
    if (-not [System.IO.File]::Exists($testKeysPath)) {
        throw '找不到 DEW_UPDATE_TEST_KEYS 指定的檔案。'
    }
}

Import-Module (Join-Path $PSScriptRoot 'update-key.psm1') -Force
$releaseKeys = Read-UpdateKeys -Path (Join-Path $repo 'crates\packager\update-keys.txt')
if ($RequireUpdateKeys) {
    $hasMain = @($releaseKeys | Where-Object { $_.Use -ceq 'main' }).Count -eq 1
    $hasBackup = @($releaseKeys | Where-Object { $_.Use -ceq 'backup' }).Count -eq 1
    if (-not $hasMain -or -not $hasBackup -or @($releaseKeys).Count -ne 2) {
        throw '使用 -RequireUpdateKeys 時，正式的更新公鑰清單必須剛好有 main 和 backup 各一把。'
    }
}
elseif (-not $UpdateTest -and @($releaseKeys).Count -lt 2) {
    Write-Warning '正式的更新公鑰尚未齊全，這個成品不能安裝更新。'
}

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

# 公鑰和編號都是 ASCII，所以可以用相同的位元組字串搜尋方式比對。
$dewContent = $latin1.GetString([System.IO.File]::ReadAllBytes((Join-Path $release 'Dew.exe')))
if ($UpdateTest) {
    $testKeys = Read-UpdateKeys -Path $testKeysPath
    foreach ($key in @($testKeys)) {
        if (-not $dewContent.Contains($key.Public, [System.StringComparison]::Ordinal)) {
            throw "Dew.exe 沒有內嵌測試公鑰 $($key.Id)。"
        }
    }
}
else {
    foreach ($key in @($releaseKeys)) {
        if (-not $dewContent.Contains($key.Public, [System.StringComparison]::Ordinal)) {
            throw "Dew.exe 沒有內嵌正式公鑰 $($key.Id)。"
        }
    }
    try {
        $testDataKeys = Read-UpdateKeys -Path (Join-Path $repo 'crates\packager\testdata\update\keys.txt')
    }
    catch {
        throw "讀不到測試公鑰清單，無法確認成品不含測試公鑰。$($_.Exception.Message)"
    }
    if (@($testDataKeys).Count -eq 0) {
        throw '測試公鑰清單沒有任何公鑰，無法確認成品不含測試公鑰。'
    }
    foreach ($key in @($testDataKeys)) {
        foreach ($value in $key.Public, $key.Id) {
            if ($dewContent.Contains($value, [System.StringComparison]::Ordinal)) {
                throw "Dew.exe 含有測試公鑰或編號 $($key.Id)。"
            }
        }
    }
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

if ($UpdateTest) {
    Write-Warning '這是更新的測試版本，不可以發布。'
}
