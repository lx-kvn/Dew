#Requires -Version 7
# 產生 repo 根目錄的 THIRD-PARTY-LICENSES.txt（任務單 142）。
# 指定 -Check 時不寫入檔案，只比對現有的內容是否和產生的結果相同。
param(
    [switch]$Check
)

$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$target = Join-Path $root 'THIRD-PARTY-LICENSES.txt'

# 讀取文字檔，換行一律換成 LF，並去掉結尾的空白行。
function Read-LicenseText([string]$Path) {
    [System.IO.File]::ReadAllText($Path).Replace("`r`n", "`n").TrimEnd()
}

$encoding = [Console]::OutputEncoding
Push-Location -LiteralPath $root
try {
    # cargo 輸出的路徑可能含有中文。
    [Console]::OutputEncoding = [System.Text.Encoding]::UTF8

    $tree = cargo tree --locked -p stub -p builder -p packager -e 'normal,no-proc-macro' --prefix none --target x86_64-pc-windows-msvc
    if ($LASTEXITCODE -ne 0) {
        throw "cargo tree 失敗，結束代碼 $LASTEXITCODE。"
    }
    $json = cargo metadata --locked --format-version 1
    if ($LASTEXITCODE -ne 0) {
        throw "cargo metadata 失敗，結束代碼 $LASTEXITCODE。"
    }
    $sysroot = rustc --print sysroot
    if ($LASTEXITCODE -ne 0) {
        throw "rustc --print sysroot 失敗，結束代碼 $LASTEXITCODE。"
    }
}
finally {
    [Console]::OutputEncoding = $encoding
    Pop-Location
}

# 以「名稱 版本」查詢套件。workspace 自己的套件另外記下來，之後排除。
$metadata = $json | ConvertFrom-Json
$members = [System.Collections.Generic.HashSet[string]]::new([string[]]$metadata.workspace_members)
$packages = [System.Collections.Generic.Dictionary[string, object]]::new([System.StringComparer]::Ordinal)
foreach ($package in $metadata.packages) {
    $packages["$($package.name) $($package.version)"] = $package
}

# 排序採用序數比較，結果不受系統語系影響。
$names = [System.Collections.Generic.SortedSet[string]]::new([System.StringComparer]::Ordinal)
foreach ($line in $tree) {
    if ($line -eq '') {
        continue
    }
    if ($line -notmatch '^(\S+) v(\S+)') {
        throw "看不懂 cargo tree 的這一行：$line"
    }
    $key = "$($Matches[1]) $($Matches[2])"
    if (-not $packages.ContainsKey($key)) {
        throw "cargo metadata 裡沒有套件「$key」。"
    }
    if (-not $members.Contains($packages[$key].id)) {
        $null = $names.Add($key)
    }
}

# 條款全文完全相同的套件合併成一節。$texts 保留各節第一次出現的順序。
$texts = [System.Collections.Generic.List[string]]::new()
$groups = [System.Collections.Generic.Dictionary[string, System.Collections.Generic.List[string]]]::new([System.StringComparer]::Ordinal)
$xz = $null
foreach ($key in $names) {
    $package = $packages[$key]
    $dir = Split-Path -Parent $package.manifest_path
    $license = Get-ChildItem -LiteralPath $dir -File |
        Where-Object Name -ieq 'LICENSE-MIT' |
        Select-Object -First 1
    if ($null -eq $license) {
        throw "套件「$key」沒有 LICENSE-MIT。"
    }
    $text = Read-LicenseText $license.FullName
    if (-not $groups.ContainsKey($text)) {
        $groups[$text] = [System.Collections.Generic.List[string]]::new()
        $texts.Add($text)
    }
    $groups[$text].Add($key)

    if ($package.name -ceq 'liblzma-sys') {
        $xz = Read-LicenseText (Join-Path $dir 'xz' 'COPYING.0BSD')
    }
}

$sections = [System.Collections.Generic.List[object]]::new()
foreach ($text in $texts) {
    $sections.Add(@{ Title = $groups[$text] -join "`n"; Text = $text })
}
if ($null -ne $xz) {
    $sections.Add(@{ Title = 'XZ Utils (liblzma)'; Text = $xz })
}
# MIT.txt 是範本，著作權那一行要換成實際的著作權人。
$template = Read-LicenseText (Join-Path $sysroot 'share' 'doc' 'rust' 'licenses' 'MIT.txt')
$placeholder = 'Copyright (c) <year> <copyright holders>'
$count = [regex]::Matches($template, [regex]::Escape($placeholder)).Count
if ($count -ne 1) {
    throw "MIT.txt 裡的「$placeholder」出現 $count 次，應該剛好一次。"
}
$sections.Add(@{
        Title = 'Rust standard library'
        Text  = $template.Replace($placeholder, 'Copyright (c) The Rust Project Contributors')
    })

$builder = [System.Text.StringBuilder]::new()
$null = $builder.Append("THIRD-PARTY SOFTWARE NOTICES`n`n")
$null = $builder.Append("Dew, and the installers made with Dew, contain the software listed below.`n")
foreach ($section in $sections) {
    $null = $builder.Append("`n$('=' * 80)`n$($section.Title)`n$('-' * 80)`n`n$($section.Text)`n")
}
$content = $builder.ToString()

if ($Check) {
    if (-not (Test-Path -LiteralPath $target)) {
        throw 'THIRD-PARTY-LICENSES.txt 不存在。請執行 scripts/licenses.ps1。'
    }
    $current = [System.IO.File]::ReadAllText($target).Replace("`r`n", "`n")
    if (-not [string]::Equals($current, $content, [System.StringComparison]::Ordinal)) {
        throw 'THIRD-PARTY-LICENSES.txt 和目前的相依套件不一致。請執行 scripts/licenses.ps1。'
    }
}
else {
    # WriteAllText 預設寫出沒有 BOM 的 UTF-8。
    [System.IO.File]::WriteAllText($target, $content)
}
