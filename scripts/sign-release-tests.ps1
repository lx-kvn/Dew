#Requires -Version 7
# 測試 scripts/sign-release.psm1（任務單 212）。
# 以假的動作代替 gh、確認視窗和 Windows Hello，所以不連線、不顯示視窗。
# 不讀取 DEW_UPDATE_KEY。測試用的金鑰和檔案只放在暫存資料夾。
$ErrorActionPreference = 'Stop'
Import-Module (Join-Path $PSScriptRoot 'update-key.psm1') -Force
Import-Module (Join-Path $PSScriptRoot 'sign-release.psm1') -Force

$tempRoot = Join-Path ([System.IO.Path]::GetTempPath()) ('dew-sign-release-tests-' + [Guid]::NewGuid().ToString('N'))
$null = [System.IO.Directory]::CreateDirectory($tempRoot)
$script:failed = 0
$script:total = 0

$commit = '0123456789abcdef0123456789abcdef01234567'
$tagObject = 'fedcba9876543210fedcba9876543210fedcba98'
# 用來確認輸出不包含私鑰位置的假路徑。
$fakeKeyPath = 'Q:\secret-folder\dew-main-private.pem'

function Assert-True($Condition, [string]$Message) {
    if (-not $Condition) {
        throw $Message
    }
}

function Get-BytesSha256([byte[]]$Bytes) {
    return [System.Convert]::ToHexString([System.Security.Cryptography.SHA256]::HashData($Bytes)).ToLowerInvariant()
}

function ConvertTo-Utf8([string]$Text) {
    return , ([System.Text.UTF8Encoding]::new($false).GetBytes($Text))
}

function ConvertTo-Secure([string]$Text) {
    $secure = [System.Security.SecureString]::new()
    foreach ($c in $Text.ToCharArray()) {
        $secure.AppendChar($c)
    }
    $secure.MakeReadOnly()
    return $secure
}

function New-TestKey([string]$Use) {
    $password = 'P@ss-' + [Guid]::NewGuid().ToString('N')
    $path = Join-Path $tempRoot "$Use.pem"
    $info = New-UpdateKey -Path $path -Password (ConvertTo-Secure $password)
    return @{
        Password = $password
        Pem      = [System.IO.File]::ReadAllText($path)
        Id       = $info.Id
        Entry    = [pscustomobject]@{ Use = $Use; Id = $info.Id; Public = $info.Public }
    }
}

function New-Release([string]$Tag, [bool]$Draft) {
    return [ordered]@{ tagName = $Tag; isDraft = $Draft }
}

# 建立一份條件全部符合的假 GitHub。各個測試修改其中的項目。
function New-State([string]$Version = '0.4.0') {
    $zip = ConvertTo-Utf8 "zip $Version"
    $setup = ConvertTo-Utf8 "setup $Version"
    $sums = "$(Get-BytesSha256 $zip)  Dew-$Version.zip`n$(Get-BytesSha256 $setup)  Dew-$Version-setup.exe`n"
    $assets = [ordered]@{
        "Dew-$Version.zip"       = $zip
        "Dew-$Version-setup.exe" = $setup
        'SHA256SUMS.txt'         = ConvertTo-Utf8 $sums
    }
    $script:state = @{
        Version        = $Version
        Releases       = @((New-Release "v$Version" $true), (New-Release 'v0.3.0' $false), (New-Release 'v0.2.0' $false))
        Assets         = $assets
        Sums           = $sums
        Tested         = Get-BytesSha256 $setup
        Annotated      = $false
        Commit         = $commit
        Compare        = 'behind'
        AttestExit     = 0
        Answer         = $true
        Key            = $script:main
        PemError       = $false
        Uploaded       = 0
        UploadLimit    = 2
        CorruptUpload  = $false
        AfterConfirm   = $null
        FailCommand    = $null
        Calls          = [System.Collections.Generic.List[string]]::new()
        Question       = $null
        PasswordCalls  = 0
        UploadCalls    = 0
        Folders        = [System.Collections.Generic.List[string]]::new()
    }
}

function New-GhResult([int]$ExitCode, $Value) {
    $output = if ($null -eq $Value) { @() } else { @(ConvertTo-Json -InputObject $Value -Depth 5) }
    return [pscustomobject]@{ ExitCode = $ExitCode; Output = $output }
}

$gh = {
    param([string[]]$Arguments)
    $s = $script:state
    $s.Calls.Add($Arguments -join ' ')
    $command = "$($Arguments[0]) $($Arguments[1])"
    if ($s.FailCommand -and $command.StartsWith($s.FailCommand)) {
        return New-GhResult 1 $null
    }
    switch -Wildcard ($command) {
        'release list' { return New-GhResult 0 @($s.Releases) }
        'release view' {
            $draft = @($s.Releases | Where-Object { $_.tagName -ceq $Arguments[2] })[0].isDraft
            $assets = @($s.Assets.Keys | ForEach-Object { @{ name = $_ } })
            return New-GhResult 0 @{ isDraft = $draft; assets = $assets }
        }
        'release download' {
            $folder = $Arguments[[array]::IndexOf($Arguments, '-D') + 1]
            $s.Folders.Add($folder)
            foreach ($name in $s.Assets.Keys) {
                [System.IO.File]::WriteAllBytes((Join-Path $folder $name), $s.Assets[$name])
            }
            return New-GhResult 0 $null
        }
        'release upload' {
            $s.UploadCalls++
            Assert-True (-not ($Arguments -ccontains '--clobber')) '上傳使用了 --clobber。'
            foreach ($path in $Arguments[3], $Arguments[4]) {
                if ($s.Uploaded -ge $s.UploadLimit) {
                    return New-GhResult 1 $null
                }
                $bytes = [System.IO.File]::ReadAllBytes($path)
                if ($s.CorruptUpload) {
                    $bytes[0] = $bytes[0] -bxor 1
                }
                $s.Assets[[System.IO.Path]::GetFileName($path)] = $bytes
                $s.Uploaded++
            }
            return New-GhResult 0 $null
        }
        'attestation verify' { return New-GhResult $s.AttestExit $null }
        'api */git/ref/tags/*' {
            $target = if ($s.Annotated) { @{ type = 'tag'; sha = $tagObject } } else { @{ type = 'commit'; sha = $s.Commit } }
            return New-GhResult 0 @{ object = $target }
        }
        'api */git/tags/*' { return New-GhResult 0 @{ object = @{ type = 'commit'; sha = $s.Commit } } }
        'api */compare/*' { return New-GhResult 0 @{ status = $s.Compare } }
        default { throw "沒有預期的 gh 指令：$command" }
    }
}

$confirm = {
    param([string]$Text)
    $script:state.Question = $Text
    if ($script:state.AfterConfirm) {
        & $script:state.AfterConfirm
    }
    $script:state.Answer
}

$getPassword = {
    $script:state.PasswordCalls++
    ConvertTo-Secure $script:state.Key.Password
}

$getPem = {
    if ($script:state.PemError) {
        throw "Could not find file '$fakeKeyPath'."
    }
    $script:state.Key.Pem
}

# 執行整個流程，並確認所有的輸出不包含密碼和私鑰的位置、暫存資料夾已經刪除。
function Invoke-Flow([string]$Tested = $script:state.Tested, [scriptblock]$Password = $getPassword) {
    $all = @(Invoke-SignRelease -TestedSha256 $Tested -Gh $gh -Confirm $confirm -GetPassword $Password `
            -GetPem $getPem -Keys @($script:main.Entry, $script:backup.Entry) *>&1)
    Assert-True ($all.Count -eq 1) "傳回值之外還有其他輸出：$($all -join ' ')"
    $result = $all[0]
    $text = "$result $($result.Message)"
    foreach ($secret in $script:main.Password, $script:backup.Password, $fakeKeyPath, 'PRIVATE KEY', $tempRoot) {
        Assert-True (-not $text.Contains($secret)) '輸出包含密碼或私鑰的位置。'
    }
    foreach ($folder in $script:state.Folders) {
        Assert-True (-not (Test-Path -LiteralPath (Split-Path -Parent $folder))) '暫存資料夾沒有刪除。'
    }
    return $result
}

# 失敗而且沒有要求密碼、沒有上傳。
function Assert-Stopped([string]$Contains, [string]$Tested = $script:state.Tested) {
    $result = Invoke-Flow $Tested
    Assert-True ($result.ExitCode -eq 1) "結束代碼必須是 1（實際：$($result.ExitCode)，$($result.Message)）。"
    Assert-True ($result.Message.Contains($Contains)) "訊息不符（實際：$($result.Message)）。"
    Assert-True ($script:state.PasswordCalls -eq 0) '不應該要求密碼。'
    Assert-True ($script:state.UploadCalls -eq 0) '不應該上傳。'
    Assert-True ($null -eq $script:state.Question) '不應該顯示確認視窗。'
}

# 確認之後才失敗，而且沒有上傳。
function Assert-NotUploaded([string]$Contains) {
    $result = Invoke-Flow
    Assert-True ($result.ExitCode -eq 1) "結束代碼必須是 1（實際：$($result.ExitCode)，$($result.Message)）。"
    Assert-True ($result.Message.Contains($Contains)) "訊息不符（實際：$($result.Message)）。"
    Assert-True ($script:state.UploadCalls -eq 0) '不應該上傳。'
}

# 在自己的隱藏主控台執行指令碼。子行程先把字碼頁設成 950，重現中文環境的情況。
# 主控台是子行程自己的，所以不影響執行測試的終端機。
function Invoke-ScriptProcess([string]$Arguments) {
    $path = (Join-Path $PSScriptRoot 'sign-release.ps1').Replace("'", "''")
    $command = '[Console]::OutputEncoding = [System.Text.Encoding]::GetEncoding(950); ' +
    "& '$path' $Arguments; " + '$code = $LASTEXITCODE; ' +
    '[Console]::Error.Write("CODEPAGE=$([Console]::OutputEncoding.CodePage)"); exit $code'
    $info = [System.Diagnostics.ProcessStartInfo]::new((Get-Process -Id $PID).Path)
    foreach ($argument in '-NoProfile', '-NonInteractive', '-Command', $command) {
        $info.ArgumentList.Add($argument)
    }
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $null = $info.Environment.Remove('DEW_UPDATE_KEY')
    $process = [System.Diagnostics.Process]::Start($info)
    $bytes = [System.IO.MemoryStream]::new()
    try {
        $errorText = $process.StandardError.ReadToEndAsync()
        $copy = $process.StandardOutput.BaseStream.CopyToAsync($bytes)
        if (-not $process.WaitForExit(30000)) {
            $process.Kill($true)
            throw '子行程沒有在 30 秒內結束。'
        }
        $copy.Wait()
        return [pscustomobject]@{ ExitCode = $process.ExitCode; Output = $bytes.ToArray(); Error = $errorText.Result }
    }
    finally {
        $bytes.Dispose()
        $process.Dispose()
    }
}

function Test-Case([string]$Name, [scriptblock]$Body) {
    $script:total++
    try {
        New-State
        & $Body
        Write-Host "[通過] $Name"
    }
    catch {
        $script:failed++
        Write-Host "[失敗] $Name"
        Write-Host "  $($_.Exception.Message)"
    }
}

try {
    $script:main = New-TestKey 'main'
    $script:backup = New-TestKey 'backup'

    Test-Case '條件全部符合時完成簽署，簽章可以由公鑰驗證' {
        $result = Invoke-Flow $script:state.Tested.ToUpperInvariant()
        Assert-True ($result.ExitCode -eq 0) "沒有完成：$($result.Message)"
        Assert-True ($result.Version -ceq '0.4.0' -and $result.KeyId -ceq $script:main.Id) '版本或金鑰編號不符。'
        Assert-True ($result.Message -ceq '草稿已經簽署，還沒有公開發布。') '訊息不符。'
        Assert-True ($script:state.PasswordCalls -eq 1 -and $script:state.UploadCalls -eq 1) '呼叫次數不符。'
        $expected = "要簽署 Dew 0.4.0 嗎？`n`n目前公開的版本：0.3.0`ncommit：0123456789ab`n安裝檔 SHA-256：$($script:state.Tested.Substring(0, 16))"
        Assert-True ($script:state.Question -ceq $expected) "確認的內容不符：$($script:state.Question)"

        $manifest = $script:state.Assets['update.json']
        $line = [System.Text.Encoding]::ASCII.GetString($script:state.Assets['update.json.sig']).TrimEnd("`n").Split(' ')
        Assert-True ($line[0] -ceq $script:main.Id) '簽章檔的金鑰編號不符。'
        $public = [Convert]::FromBase64String($script:main.Entry.Public)
        $parameters = [System.Security.Cryptography.ECParameters]::new()
        $parameters.Curve = [System.Security.Cryptography.ECCurve]::CreateFromFriendlyName('nistP256')
        $point = [System.Security.Cryptography.ECPoint]::new()
        $point.X = [byte[]]$public[0..31]
        $point.Y = [byte[]]$public[32..63]
        $parameters.Q = $point
        $key = [System.Security.Cryptography.ECDsa]::Create($parameters)
        try {
            Assert-True ($key.VerifyData($manifest, [Convert]::FromBase64String($line[1]),
                    [System.Security.Cryptography.HashAlgorithmName]::SHA256)) '簽章驗證失敗。'
        }
        finally {
            $key.Dispose()
        }

        $verify = @($script:state.Calls | Where-Object { $_.StartsWith('attestation verify') })
        Assert-True ($verify.Count -eq 2) '產出證明必須檢查兩個檔案。'
        foreach ($call in $verify) {
            $tail = '--repo lx-kvn/Dew --signer-workflow lx-kvn/Dew/.github/workflows/release.yml ' +
            "--source-ref refs/tags/v0.4.0 --source-digest $commit --deny-self-hosted-runners"
            Assert-True ($call.EndsWith($tail)) "產出證明的參數不符：$call"
        }
        $list = @($script:state.Calls | Where-Object { $_.StartsWith('release list') })[0]
        Assert-True ($list.Contains('--limit 1000')) '沒有指定發布的數量上限。'
    }

    Test-Case '附註標籤再解析一次之後完成簽署' {
        $script:state.Annotated = $true
        $script:state.Compare = 'identical'
        $result = Invoke-Flow
        Assert-True ($result.ExitCode -eq 0) "沒有完成：$($result.Message)"
        Assert-True ($script:state.Calls -ccontains "api repos/lx-kvn/Dew/git/tags/$tagObject") '沒有解析附註標籤。'
    }

    Test-Case '版本以數字比較，0.10.0 大於 0.9.0' {
        New-State '0.10.0'
        $script:state.Releases = @((New-Release 'v0.10.0' $true), (New-Release 'v0.9.0' $false))
        $result = Invoke-Flow
        Assert-True ($result.ExitCode -eq 0) "沒有完成：$($result.Message)"
    }

    Test-Case 'TestedSha256 格式錯誤時不執行任何指令' {
        foreach ($value in '', 'abc', ('g' * 64), ('0' * 63), ('0' * 65), (('0' * 64) + "`n")) {
            New-State
            Assert-Stopped '64 個十六進位字元' $value
            Assert-True ($script:state.Calls.Count -eq 0) '不應該執行 gh。'
        }
    }

    Test-Case '沒有草稿時停止並列出標籤' {
        $script:state.Releases = @((New-Release 'v0.3.0' $false), (New-Release 'v0.2.0' $false))
        Assert-Stopped 'v0.3.0、v0.2.0'
        New-State
        $script:state.Releases = @()
        Assert-Stopped '沒有草稿'
    }

    Test-Case '有兩個草稿時停止並列出標籤' {
        $script:state.Releases = @((New-Release 'v0.4.0' $true), (New-Release 'v0.5.0' $true))
        Assert-Stopped 'v0.4.0、v0.5.0'
    }

    Test-Case '標籤格式錯誤時停止' {
        foreach ($tag in '0.4.0', 'V0.4.0', 'v0.4', 'v0.4.0-beta', 'v1234567.0.0') {
            New-State
            $script:state.Releases = @((New-Release $tag $true))
            Assert-Stopped '格式不正確'
        }
    }

    Test-Case '草稿的版本等於或小於公開的版本時停止' {
        foreach ($published in 'v0.4.0', 'v0.10.0', 'v1.0.0') {
            New-State
            $script:state.Releases = @((New-Release 'v0.4.0' $true), (New-Release 'v0.3.0' $false), (New-Release $published $false))
            Assert-Stopped '沒有比公開的版本'
        }
    }

    Test-Case '缺少檔案、多出檔案、已經有簽章檔時停止' {
        $script:state.Assets.Remove('SHA256SUMS.txt')
        Assert-Stopped '必須剛好是'
        New-State
        $script:state.Assets['extra.txt'] = [byte[]]@(1)
        Assert-Stopped '必須剛好是'
        foreach ($name in 'update.json', 'update.json.sig') {
            New-State
            $script:state.Assets[$name] = [byte[]]@(1)
            Assert-Stopped '已經有 update.json'
        }
    }

    Test-Case 'commit 不在 main 上時停止' {
        foreach ($status in 'ahead', 'diverged') {
            New-State
            $script:state.Compare = $status
            Assert-Stopped "不在 main 上，比較的結果是 $status"
        }
    }

    Test-Case 'commit 的格式不正確時，不放進後續的指令' {
        $script:state.Commit = 'main'
        Assert-Stopped '不符合預期'
        Assert-True (-not ($script:state.Calls | Where-Object { $_.Contains('/compare/') })) '不應該比較。'
    }

    Test-Case '雜湊清單不符、多一行、少一行時停止' {
        $script:state.Assets["Dew-0.4.0.zip"] = ConvertTo-Utf8 'changed'
        Assert-Stopped '和 SHA256SUMS.txt 不符'
        New-State
        $script:state.Assets['SHA256SUMS.txt'] = ConvertTo-Utf8 ($script:state.Sums + "$('0' * 64)  extra.txt`n")
        Assert-Stopped '格式不正確'
        New-State
        $script:state.Assets['SHA256SUMS.txt'] = ConvertTo-Utf8 ($script:state.Sums.Split("`n")[0] + "`n")
        Assert-Stopped '格式不正確'
        New-State
        $first = $script:state.Sums.Split("`n")[0] + "`n"
        $script:state.Assets['SHA256SUMS.txt'] = ConvertTo-Utf8 ($first + $first)
        Assert-Stopped '必須是壓縮檔和安裝檔'
    }

    Test-Case 'TestedSha256 和安裝檔不符時停止' {
        Assert-Stopped 'TestedSha256 不符' ('0' * 64)
    }

    Test-Case '產出證明驗證失敗時停止' {
        $script:state.AttestExit = 1
        Assert-Stopped 'gh attestation verify 失敗'
    }

    Test-Case '任何一個 gh 指令失敗時停止' {
        foreach ($command in 'release list', 'release view', 'api', 'release download') {
            New-State
            $script:state.FailCommand = $command
            Assert-Stopped '失敗，結束代碼是 1'
        }
    }

    Test-Case '確認時選擇「否」，結束代碼是 2' {
        $script:state.Answer = $false
        $result = Invoke-Flow
        Assert-True ($result.ExitCode -eq 2) '結束代碼必須是 2。'
        Assert-True ($script:state.PasswordCalls -eq 0 -and $script:state.UploadCalls -eq 0) '不應該要求密碼或上傳。'
    }

    Test-Case '取消 Windows Hello 時結束代碼是 2，沒有上傳' {
        $result = Invoke-Flow -Password { throw '已取消 Windows Hello 的確認。' }
        Assert-True ($result.ExitCode -eq 2) '結束代碼必須是 2。'
        Assert-True ($script:state.UploadCalls -eq 0) '不應該上傳。'
    }

    Test-Case '使用備用金鑰時失敗' {
        $script:state.Key = $script:backup
        Assert-NotUploaded 'Dew 沒有內嵌這把金鑰'
    }

    Test-Case '讀取私鑰失敗時不顯示位置' {
        $script:state.PemError = $true
        Assert-NotUploaded '無法讀取主要金鑰'
    }

    Test-Case '確認之後草稿改變時不上傳' {
        $script:state.AfterConfirm = { $script:state.Releases = @((New-Release 'v0.5.0' $true)) }
        Assert-NotUploaded '草稿在確認之後改變了'
        New-State
        $script:state.AfterConfirm = { $script:state.Releases += (New-Release 'v0.5.0' $true) }
        Assert-NotUploaded '超過一個'
        New-State
        $script:state.AfterConfirm = { $script:state.Assets['extra.txt'] = [byte[]]@(1) }
        Assert-NotUploaded '必須剛好是'
        New-State
        $script:state.AfterConfirm = { $script:state.Commit = 'a' * 40 }
        Assert-NotUploaded '在確認之後改變了'
        New-State
        $script:state.AfterConfirm = { $script:state.Compare = 'diverged' }
        Assert-NotUploaded '不在 main 上'
    }

    Test-Case '下載的安裝檔在簽署之前被替換時不上傳' {
        $script:state.AfterConfirm = {
            $path = Join-Path $script:state.Folders[0] 'Dew-0.4.0-setup.exe'
            [System.IO.File]::WriteAllBytes($path, (ConvertTo-Utf8 'replaced'))
        }
        Assert-NotUploaded '和 TestedSha256 不符'
    }

    Test-Case '上傳完全失敗或只完成一個檔案時說明草稿的狀態' {
        foreach ($limit in 0, 1) {
            New-State
            $script:state.UploadLimit = $limit
            $result = Invoke-Flow
            Assert-True ($result.ExitCode -eq 1) '結束代碼必須是 1。'
            Assert-True ($result.Message.Contains('請不要公開發布')) "訊息不符：$($result.Message)"
            Assert-True ($result.Message.Contains('update.json') -eq ($limit -eq 1)) '草稿的檔案清單不符。'
        }
    }

    Test-Case '上傳之後的內容不同時失敗' {
        $script:state.CorruptUpload = $true
        $result = Invoke-Flow
        Assert-True ($result.ExitCode -eq 1) '結束代碼必須是 1。'
        Assert-True ($result.Message.Contains('和預期的內容不同')) "訊息不符：$($result.Message)"
        Assert-True ($result.Message.Contains('請不要公開發布')) '沒有說明草稿的狀態。'
    }
    Test-Case '輸出重新導向時以 UTF-8 輸出中文，結束時還原字碼頁' {
        $cases = @{
            '-TestedSha256 abc'        = '64 個十六進位字元'
            '-TestedSha256 abc -Force' = '一個參數'
        }
        foreach ($arguments in $cases.Keys) {
            $run = Invoke-ScriptProcess $arguments
            Assert-True ($run.ExitCode -eq 1) "結束代碼必須是 1（實際：$($run.ExitCode)）。"
            try {
                $text = [System.Text.UTF8Encoding]::new($false, $true).GetString($run.Output)
            }
            catch {
                throw "$arguments 的輸出不是 UTF-8。"
            }
            Assert-True ($text.Contains($cases[$arguments])) "$arguments 的輸出不符：$text"
            Assert-True ($run.Output[0] -ne 0xEF) '輸出包含 BOM。'
            Assert-True ($run.Error.Contains('CODEPAGE=950')) "沒有還原字碼頁：$($run.Error)"
        }
    }
}
finally {
    if ([System.IO.Directory]::Exists($tempRoot)) {
        Remove-Item -LiteralPath $tempRoot -Recurse -Force
    }
}

if ($script:failed -ne 0) {
    Write-Host ("{0} 項中有 {1} 項失敗。" -f $script:total, $script:failed)
    exit 1
}
Write-Host ("全部 {0} 項通過。" -f $script:total)
exit 0
