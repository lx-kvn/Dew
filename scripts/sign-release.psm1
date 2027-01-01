#Requires -Version 7
# 檢查新版本的草稿，簽署後上傳到草稿（任務單 212、ADR-0021 第 9 節）。
# 連線、確認視窗、密碼和私鑰都由呼叫端傳入的動作提供，所以測試可以換成假的動作。

$ErrorActionPreference = 'Stop'

# 不使用 -Force。加上 -Force 會移除呼叫端已經匯入的同一個模組。
Import-Module (Join-Path $PSScriptRoot 'update-key.psm1')

$script:Repo = 'lx-kvn/Dew'
$script:TagPattern = '\Av([0-9]{1,6})\.([0-9]{1,6})\.([0-9]{1,6})\z'
$script:Sha256Pattern = '\A[0-9A-Fa-f]{64}\z'
$script:CommitPattern = '\A[0-9a-f]{40}\z'
$script:MaxSumsBytes = 4KB
# 這段文字和 password-lock.psm1 的相同。使用者取消 Windows Hello 時，結束代碼是 2。
$script:HelloCanceled = '已取消 Windows Hello 的確認。'
$script:KeyUnreadable = '無法讀取主要金鑰。請確認環境變數 DEW_UPDATE_KEY 指向主要金鑰的檔案。'
$script:BadResponse = 'GitHub 傳回的資料不符合預期，已經停止。'

function Get-ExpectedAssetNames([string]$Version) {
    return ,([string[]]@("Dew-$Version.zip", "Dew-$Version-setup.exe", 'SHA256SUMS.txt'))
}

# 確認物件有指定的屬性，而且型別相符，然後傳回屬性的值。
function Get-Field($Object, [string]$Name, [type]$Type) {
    if ($Object -isnot [System.Management.Automation.PSCustomObject]) {
        throw $script:BadResponse
    }
    $property = $Object.PSObject.Properties[$Name]
    if ($null -eq $property -or $null -eq $property.Value -or $property.Value -isnot $Type) {
        throw $script:BadResponse
    }
    return , $property.Value
}

function ConvertTo-ReleaseVersion([string]$Tag) {
    if ($Tag -cnotmatch $script:TagPattern) {
        return $null
    }
    return [version]::new([int]$Matches[1], [int]$Matches[2], [int]$Matches[3])
}

# 檢查第 2 項和第 3 項。
function Select-ReleaseDraft {
    param([object[]]$Releases)

    $drafts = [System.Collections.Generic.List[string]]::new()
    $published = [System.Collections.Generic.List[string]]::new()
    foreach ($release in $Releases) {
        $tag = Get-Field $release 'tagName' ([string])
        if (Get-Field $release 'isDraft' ([bool])) {
            $drafts.Add($tag)
        }
        else {
            $published.Add($tag)
        }
    }
    if ($drafts.Count -eq 0) {
        $list = if ($published.Count) { $published -join '、' } else { '無' }
        throw "GitHub 上沒有草稿。目前公開的標籤是 $list。"
    }
    if ($drafts.Count -gt 1) {
        throw "GitHub 上的草稿超過一個。草稿的標籤是 $($drafts -join '、')。"
    }

    $tag = $drafts[0]
    $version = ConvertTo-ReleaseVersion $tag
    if ($null -eq $version) {
        throw "草稿的標籤 $tag 格式不正確。"
    }
    $latest = $null
    foreach ($item in $published) {
        $other = ConvertTo-ReleaseVersion $item
        if ($null -eq $other) {
            throw "公開的標籤 $item 格式不正確，無法比較版本。"
        }
        if ($null -eq $latest -or $other -gt $latest) {
            $latest = $other
        }
    }
    if ($null -ne $latest -and $version -le $latest) {
        throw "草稿的版本 $version 沒有比公開的版本 $latest 新。"
    }

    return [pscustomobject]@{
        Tag       = $tag
        Version   = $tag.Substring(1)
        Published = if ($null -eq $latest) { $null } else { $latest.ToString() }
    }
}

# 檢查第 4 項。
function Test-DraftAssets {
    param([string[]]$Names, [string]$Version)

    if ($Names -ccontains 'update.json' -or $Names -ccontains 'update.json.sig') {
        throw '草稿已經有 update.json 或 update.json.sig。工具不會覆蓋或刪除草稿中的檔案。'
    }
    $expected = [System.Collections.Generic.HashSet[string]]::new(
        (Get-ExpectedAssetNames $Version), [System.StringComparer]::Ordinal)
    if (@($Names).Count -ne $expected.Count -or -not $expected.SetEquals([string[]]@($Names))) {
        throw "草稿的檔案必須剛好是 $((Get-ExpectedAssetNames $Version) -join '、')。目前是 $(@($Names) -join '、')。"
    }
}

function Get-Sha256Text([string]$Path) {
    return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}

# 確認資料夾中剛好是指定名稱的檔案。
function Test-FolderNames([string]$Folder, [string[]]$Names) {
    $actual = [string[]]@(Get-ChildItem -LiteralPath $Folder -Force | ForEach-Object Name)
    $expected = [System.Collections.Generic.HashSet[string]]::new($Names, [System.StringComparer]::Ordinal)
    if ($actual.Count -ne $expected.Count -or -not $expected.SetEquals($actual)) {
        throw "下載的檔案和草稿應該有的檔案不同。下載到的是 $($actual -join '、')。"
    }
}

# 檢查第 7 項和第 8 項。
function Test-DraftFiles {
    param([string]$Folder, [string]$Version, [string]$TestedSha256)

    if ($TestedSha256 -notmatch $script:Sha256Pattern) {
        throw 'TestedSha256 必須是 64 個十六進位字元。'
    }
    $names = Get-ExpectedAssetNames $Version
    $zip = $names[0]
    $setup = $names[1]
    $sums = $names[2]
    $sumsPath = Join-Path $Folder $sums
    if ([System.IO.FileInfo]::new($sumsPath).Length -gt $script:MaxSumsBytes) {
        throw 'SHA256SUMS.txt 的大小不正確。'
    }
    $text = [System.IO.File]::ReadAllText($sumsPath)
    $match = [regex]::Match($text, '\A(?:([0-9a-f]{64})  ([^\r\n]+)\n){2}\z')
    if (-not $match.Success) {
        throw 'SHA256SUMS.txt 的格式不正確，必須剛好記錄兩個檔案。'
    }
    $recorded = [System.Collections.Generic.Dictionary[string, string]]::new([System.StringComparer]::Ordinal)
    for ($i = 0; $i -lt 2; $i++) {
        $name = $match.Groups[2].Captures[$i].Value
        if (($name -cne $zip -and $name -cne $setup) -or $recorded.ContainsKey($name)) {
            throw 'SHA256SUMS.txt 記錄的檔案必須是壓縮檔和安裝檔。'
        }
        $recorded.Add($name, $match.Groups[1].Captures[$i].Value)
    }
    foreach ($name in $zip, $setup) {
        if ((Get-Sha256Text (Join-Path $Folder $name)) -cne $recorded[$name]) {
            throw "$name 的 SHA-256 和 SHA256SUMS.txt 不符。"
        }
    }
    if ($recorded[$setup] -ne $TestedSha256) {
        throw '安裝檔的 SHA-256 和測試過的 TestedSha256 不符。'
    }
}

# 執行一個 gh 指令，結束代碼不是 0 時停止。傳回標準輸出的行。
function Invoke-Gh([scriptblock]$Gh, [string[]]$Arguments) {
    $result = & $Gh $Arguments
    if ($null -eq $result -or $result -is [array] -or $result.ExitCode -ne 0) {
        $code = if ($null -ne $result -and $result -isnot [array]) { $result.ExitCode } else { '不明' }
        throw "gh $($Arguments[0]) $($Arguments[1]) 失敗，結束代碼是 $code。"
    }
    return , ([string[]]@($result.Output))
}

function Invoke-GhJson([scriptblock]$Gh, [string[]]$Arguments) {
    $lines = Invoke-Gh $Gh $Arguments
    try {
        $value = ($lines -join "`n") | ConvertFrom-Json -NoEnumerate
    }
    catch {
        throw $script:BadResponse
    }
    return , $value
}

function Get-DraftSelection([scriptblock]$Gh) {
    $releases = Invoke-GhJson $Gh @('release', 'list', '--repo', $script:Repo, '--limit', '1000', '--json', 'tagName,isDraft')
    if ($releases -isnot [array]) {
        throw $script:BadResponse
    }
    return Select-ReleaseDraft -Releases $releases
}

# 傳回指定標籤的草稿目前有哪些檔案。發布已經不是草稿時停止。
function Get-DraftAssetNames([scriptblock]$Gh, [string]$Tag) {
    $release = Invoke-GhJson $Gh @('release', 'view', $Tag, '--repo', $script:Repo, '--json', 'assets,isDraft')
    if (-not (Get-Field $release 'isDraft' ([bool]))) {
        throw "標籤 $Tag 的發布已經不是草稿。"
    }
    $assets = Get-Field $release 'assets' ([array])
    return , ([string[]]@($assets | ForEach-Object { Get-Field $_ 'name' ([string]) }))
}

# 檢查第 5 項，傳回標籤指向的 commit。
function Get-DraftCommit([scriptblock]$Gh, [string]$Tag) {
    $reference = Invoke-GhJson $Gh @('api', "repos/$($script:Repo)/git/ref/tags/$Tag")
    $target = Get-Field $reference 'object' ([System.Management.Automation.PSCustomObject])
    $type = Get-Field $target 'type' ([string])
    $sha = Get-Field $target 'sha' ([string])
    if ($type -ceq 'tag') {
        if ($sha -cnotmatch $script:CommitPattern) {
            throw $script:BadResponse
        }
        $annotated = Invoke-GhJson $Gh @('api', "repos/$($script:Repo)/git/tags/$sha")
        $target = Get-Field $annotated 'object' ([System.Management.Automation.PSCustomObject])
        $type = Get-Field $target 'type' ([string])
        $sha = Get-Field $target 'sha' ([string])
    }
    if ($type -cne 'commit' -or $sha -cnotmatch $script:CommitPattern) {
        throw $script:BadResponse
    }

    $comparison = Invoke-GhJson $Gh @('api', "repos/$($script:Repo)/compare/main...$sha")
    $status = Get-Field $comparison 'status' ([string])
    if ($status -cne 'behind' -and $status -cne 'identical') {
        throw "標籤 $Tag 指向的 commit 不在 main 上，比較的結果是 $status。"
    }
    return $sha
}

# 執行整個流程。傳回 ExitCode（0 是完成、1 是失敗、2 是取消）、Message、Version 和 KeyId。
# Gh 接受 gh 的引數陣列，傳回含有 ExitCode 和 Output 的物件。
# Confirm 接受確認視窗的內容，使用者同意時傳回 $true。
function Invoke-SignRelease {
    param(
        [string]$TestedSha256,
        [scriptblock]$Gh,
        [scriptblock]$Confirm,
        [scriptblock]$GetPassword,
        [scriptblock]$GetPem,
        [object[]]$Keys
    )

    function New-Result([int]$ExitCode, [string]$Message, [string]$Version, [string]$KeyId) {
        return [pscustomobject]@{ ExitCode = $ExitCode; Message = $Message; Version = $Version; KeyId = $KeyId }
    }

    $root = $null
    $password = $null
    $pem = $null
    $uploadStarted = $false
    $tag = $null
    try {
        if ($TestedSha256 -notmatch $script:Sha256Pattern) {
            throw '請以 -TestedSha256 指定測試過的安裝檔的 SHA-256，必須是 64 個十六進位字元。'
        }
        $mainKeys = [object[]]@($Keys | Where-Object { $null -ne $_ -and $_.Use -ceq 'main' })
        if ($mainKeys.Count -ne 1) {
            throw 'crates/packager/update-keys.txt 必須剛好有一把主要金鑰的公鑰。'
        }

        $draft = Get-DraftSelection $Gh
        $tag = $draft.Tag
        $version = $draft.Version
        Test-DraftAssets -Names (Get-DraftAssetNames $Gh $tag) -Version $version
        $commit = Get-DraftCommit $Gh $tag

        $folder = Join-Path ([System.IO.Path]::GetTempPath()) ('dew-sign-release-' + [Guid]::NewGuid().ToString('N'))
        $null = New-Item -ItemType Directory -Path $folder
        # 建立成功之後才記錄，結束時只刪除這次建立的資料夾。
        $root = $folder
        $download = Join-Path $root 'draft'
        $null = New-Item -ItemType Directory -Path $download
        $null = Invoke-Gh $Gh @('release', 'download', $tag, '--repo', $script:Repo, '-D', $download)
        $names = Get-ExpectedAssetNames $version
        Test-FolderNames $download $names
        Test-DraftFiles -Folder $download -Version $version -TestedSha256 $TestedSha256
        $originalHashes = @{}
        foreach ($name in $names) {
            $originalHashes[$name] = Get-Sha256Text (Join-Path $download $name)
        }

        foreach ($name in $names[0], $names[1]) {
            $null = Invoke-Gh $Gh @(
                'attestation', 'verify', (Join-Path $download $name),
                '--repo', $script:Repo,
                '--signer-workflow', "$($script:Repo)/.github/workflows/release.yml",
                '--source-ref', "refs/tags/$tag",
                '--source-digest', $commit,
                '--deny-self-hosted-runners')
        }

        $published = if ($draft.Published) { $draft.Published } else { '無' }
        $question = @(
            "要簽署 Dew $version 嗎？"
            ''
            "目前公開的版本：$published"
            "commit：$($commit.Substring(0, 12))"
            "安裝檔 SHA-256：$($TestedSha256.Substring(0, 16).ToLowerInvariant())"
        ) -join "`n"
        $answer = & $Confirm $question
        if ($answer -isnot [bool] -or -not $answer) {
            return New-Result 2 '已取消，沒有簽署任何東西。' $version $null
        }

        $password = & $GetPassword
        if ($password -isnot [securestring]) {
            throw '沒有取得簽署的密碼。'
        }
        # 原本的例外會包含私鑰的位置，所以換成固定的文字。
        try {
            $pem = [string](& $GetPem)
        }
        catch {
            throw $script:KeyUnreadable
        }
        if ([string]::IsNullOrEmpty($pem)) {
            throw $script:KeyUnreadable
        }

        $signed = Join-Path $root 'signed'
        $signature = Write-UpdateSignature -Out $signed -Version $version -Setup (Join-Path $download $names[1]) `
            -Pem $pem -Password $password -Keys $mainKeys
        $pem = $null

        # 下載的安裝檔在雜湊確認之後可能被替換，所以再確認簽署的內容。
        $manifestBytes = [System.IO.File]::ReadAllBytes($signature.Manifest)
        $manifest = [System.Text.Encoding]::UTF8.GetString($manifestBytes) | ConvertFrom-Json
        if ([string]$manifest.sha256 -ne $TestedSha256) {
            throw 'update.json 記錄的 SHA-256 和 TestedSha256 不符，沒有上傳。'
        }
        $signedHashes = @{
            'update.json'     = [System.Convert]::ToHexString(
                [System.Security.Cryptography.SHA256]::HashData($manifestBytes)).ToLowerInvariant()
            'update.json.sig' = Get-Sha256Text $signature.Signature
        }

        $again = Get-DraftSelection $Gh
        if ($again.Tag -cne $tag) {
            throw '草稿在確認之後改變了，沒有上傳。'
        }
        Test-DraftAssets -Names (Get-DraftAssetNames $Gh $tag) -Version $version
        if ((Get-DraftCommit $Gh $tag) -cne $commit) {
            throw "標籤 $tag 指向的 commit 在確認之後改變了，沒有上傳。"
        }

        $uploadStarted = $true
        $null = Invoke-Gh $Gh @('release', 'upload', $tag, $signature.Manifest, $signature.Signature, '--repo', $script:Repo)

        $verify = Join-Path $root 'uploaded'
        $null = New-Item -ItemType Directory -Path $verify
        $null = Get-DraftAssetNames $Gh $tag
        $null = Invoke-Gh $Gh @('release', 'download', $tag, '--repo', $script:Repo, '-D', $verify)
        Test-FolderNames $verify ([string[]]($names + @('update.json', 'update.json.sig')))
        foreach ($table in $originalHashes, $signedHashes) {
            foreach ($name in $table.Keys) {
                if ((Get-Sha256Text (Join-Path $verify $name)) -cne $table[$name]) {
                    throw "上傳之後重新下載的 $name 和預期的內容不同。"
                }
            }
        }

        return New-Result 0 '草稿已經簽署，還沒有公開發布。' $version $signature.Id
    }
    catch {
        $message = $_.Exception.Message
        if ($message -ceq $script:HelloCanceled) {
            return New-Result 2 $message $null $null
        }
        if ($uploadStarted) {
            # 只查詢草稿的狀態，不刪除草稿中的任何檔案。
            $state = try {
                "草稿目前的檔案是 $((Get-DraftAssetNames $Gh $tag) -join '、')。"
            }
            catch {
                '無法查詢草稿目前的檔案。'
            }
            $message = "$message`n$state`n簽章檔可能已經有一部分或全部上傳到草稿。請不要公開發布，先檢查草稿。工具不會刪除草稿中的檔案。"
        }
        return New-Result 1 $message $null $null
    }
    finally {
        $pem = $null
        if ($password -is [securestring]) {
            $password.Dispose()
        }
        if ($root) {
            Remove-Item -LiteralPath $root -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
}

Export-ModuleMember -Function Select-ReleaseDraft, Test-DraftAssets, Test-DraftFiles, Invoke-SignRelease
