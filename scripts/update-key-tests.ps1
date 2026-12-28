#Requires -Version 7
# 測試 scripts/update-key.psm1 和 scripts 下的簽署指令碼（任務單 172）。
# 不使用 Pester，也不安裝任何模組。測試用的金鑰和檔案只放在暫存資料夾。
$ErrorActionPreference = 'Stop'
Import-Module (Join-Path $PSScriptRoot 'update-key.psm1') -Force

$repo = Split-Path -Parent $PSScriptRoot
$tempRoot = Join-Path ([System.IO.Path]::GetTempPath()) ('dew-update-key-tests-' + [Guid]::NewGuid().ToString('N'))
$null = [System.IO.Directory]::CreateDirectory($tempRoot)
$script:failed = 0
$script:total = 0
$script:main = $null
$script:backup = $null
$script:keys = $null
$script:setup = $null
$script:signedMainOut = $null

function New-RandomText([int]$Length) {
    $alphabet = 'ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789'
    $bytes = [System.Security.Cryptography.RandomNumberGenerator]::GetBytes($Length)
    $chars = [char[]]::new($Length)
    for ($i = 0; $i -lt $Length; $i++) {
        $chars[$i] = $alphabet[$bytes[$i] % $alphabet.Length]
    }
    return [string]::new($chars)
}

function New-Password([int]$Length = 24) {
    return New-RandomText $Length
}

function ConvertTo-Secure([string]$Text) {
    $secure = [System.Security.SecureString]::new()
    foreach ($c in $Text.ToCharArray()) {
        $secure.AppendChar($c)
    }
    $secure.MakeReadOnly()
    return $secure
}

function Assert-True($Condition, [string]$Message) {
    if (-not $Condition) {
        throw $Message
    }
}

function Assert-Equal($Expected, $Actual, [string]$Message) {
    if (-not [object]::Equals($Expected, $Actual)) {
        throw "$Message（預期：$Expected，實際：$Actual）"
    }
}

function Assert-StringEqual([string]$Expected, [string]$Actual, [string]$Message) {
    if (-not [string]::Equals($Expected, $Actual, [System.StringComparison]::Ordinal)) {
        throw "$Message（預期：$Expected，實際：$Actual）"
    }
}

function Assert-Throws([scriptblock]$Action, [string]$MessageContains = '') {
    $thrown = $false
    $errorRecord = $null
    try {
        & $Action
    }
    catch {
        $thrown = $true
        $errorRecord = $_
    }
    if (-not $thrown) {
        throw '預期會失敗，但是成功了。'
    }
    if ($MessageContains -and
        $errorRecord.Exception.Message.IndexOf($MessageContains, [System.StringComparison]::Ordinal) -lt 0) {
        throw "例外的文字不符（實際：$($errorRecord.Exception.Message)）。"
    }
    return $errorRecord
}

function Assert-NoSecret($ErrorRecord, [string[]]$Secrets) {
    $texts = @($ErrorRecord.Exception.Message, $ErrorRecord.ToString())
    foreach ($secret in $Secrets) {
        if ([string]::IsNullOrEmpty($secret)) {
            continue
        }
        foreach ($text in $texts) {
            if ($text.IndexOf($secret, [System.StringComparison]::Ordinal) -ge 0) {
                throw '例外的文字包含了不應該出現的內容。'
            }
        }
    }
}

function New-TestPublicKey([string]$PublicText) {
    $bytes = [Convert]::FromBase64String($PublicText)
    $x = [byte[]]::new(32)
    $y = [byte[]]::new(32)
    [System.Array]::Copy($bytes, 0, $x, 0, 32)
    [System.Array]::Copy($bytes, 32, $y, 0, 32)
    $point = [System.Security.Cryptography.ECPoint]::new()
    $point.X = $x
    $point.Y = $y
    $parameters = [System.Security.Cryptography.ECParameters]::new()
    $parameters.Curve = [System.Security.Cryptography.ECCurve]::CreateFromFriendlyName('nistP256')
    $parameters.Q = $point
    $key = [System.Security.Cryptography.ECDsa]::Create()
    try {
        $key.ImportParameters($parameters)
    }
    catch {
        $key.Dispose()
        throw
    }
    return $key
}

function Write-TestText([string]$Path, [string]$Text) {
    [System.IO.File]::WriteAllText($Path, $Text, [System.Text.UTF8Encoding]::new($false))
}

function Test-Case([string]$Name, [scriptblock]$Body) {
    $script:total++
    try {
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
    Test-Case '產生金鑰、讀回並簽署成功' {
        $mainPassword = New-Password 24
        $mainSecure = ConvertTo-Secure $mainPassword
        $mainPath = Join-Path $tempRoot 'main.pem'
        $mainResult = New-UpdateKey -Path $mainPath -Password $mainSecure

        Assert-True ($mainResult.Id -cmatch '^[0-9a-f]{16}$') '編號必須是 16 個小寫十六進位字元。'
        $publicBytes = [Convert]::FromBase64String($mainResult.Public)
        Assert-Equal 64 $publicBytes.Length '公鑰必須是 64 個位元組。'

        $mainPem = [System.IO.File]::ReadAllText($mainPath)
        $firstLine = $mainPem.Replace("`r`n", "`n").Split("`n")[0]
        Assert-StringEqual '-----BEGIN ENCRYPTED PRIVATE KEY-----' $firstLine 'PEM 的第一行不符。'

        $verifiedId = Test-UpdateKey -Pem $mainPem -Password $mainSecure -Public $mainResult.Public
        Assert-StringEqual $mainResult.Id $verifiedId 'Test-UpdateKey 傳回的編號不相同。'

        $opened = Open-UpdateKey -Pem $mainPem -Password $mainSecure
        try {
            $data = [System.Security.Cryptography.RandomNumberGenerator]::GetBytes(32)
            $sha = [System.Security.Cryptography.HashAlgorithmName]::SHA256
            $signature = $opened.SignData($data, $sha)
            Assert-Equal 64 $signature.Length '簽章必須是 64 個位元組。'
            $verifyKey = New-TestPublicKey $mainResult.Public
            try {
                Assert-True ($verifyKey.VerifyData($data, $signature, $sha)) '讀回金鑰的簽章驗證失敗。'
            }
            finally {
                $verifyKey.Dispose()
            }
        }
        finally {
            $opened.Dispose()
        }

        $backupPassword = New-Password 24
        $backupSecure = ConvertTo-Secure $backupPassword
        $backupPath = Join-Path $tempRoot 'backup.pem'
        $backupResult = New-UpdateKey -Path $backupPath -Password $backupSecure
        $backupPem = [System.IO.File]::ReadAllText($backupPath)

        $script:main = @{
            Path     = $mainPath
            Password = $mainPassword
            Secure   = $mainSecure
            Id       = $mainResult.Id
            Public   = $mainResult.Public
            Pem      = $mainPem
        }
        $script:backup = @{
            Path     = $backupPath
            Password = $backupPassword
            Secure   = $backupSecure
            Id       = $backupResult.Id
            Public   = $backupResult.Public
            Pem      = $backupPem
        }
    }

    Test-Case '金鑰檔案已經存在時失敗，原本的內容不變' {
        $path = Join-Path $tempRoot 'exists.pem'
        $original = [System.Text.UTF8Encoding]::new($false).GetBytes("existing`n")
        [System.IO.File]::WriteAllBytes($path, $original)
        $password = New-Password 24
        Assert-Throws {
            New-UpdateKey -Path $path -Password (ConvertTo-Secure $password)
        } | Out-Null
        $after = [System.IO.File]::ReadAllBytes($path)
        Assert-StringEqual ([Convert]::ToBase64String($original)) ([Convert]::ToBase64String($after)) '原本的內容改變了。'
    }

    Test-Case '位置在 repo 裡面時失敗，大小寫不同和包含 .. 的路徑都一樣' {
        $name1 = 'update-key-test-' + [Guid]::NewGuid().ToString('N') + '.pem'
        $name2 = 'update-key-test-' + [Guid]::NewGuid().ToString('N') + '.pem'
        $path1 = [System.IO.Path]::Combine($repo.ToUpperInvariant(), $name1)
        $path2 = [System.IO.Path]::Combine($repo, 'scripts', '..', $name2)
        $password = New-Password 24
        Assert-Throws {
            New-UpdateKey -Path $path1 -Password (ConvertTo-Secure $password)
        } | Out-Null
        Assert-Throws {
            New-UpdateKey -Path $path2 -Password (ConvertTo-Secure $password)
        } | Out-Null
        Assert-True (-not [System.IO.File]::Exists($path1)) '大小寫不同的路徑建立了檔案。'
        Assert-True (-not [System.IO.File]::Exists($path2)) '包含 .. 的路徑建立了檔案。'
    }

    Test-Case '密碼只有 11 個字元時失敗，而且沒有建立檔案' {
        $path = Join-Path $tempRoot 'short-password.pem'
        $password = New-RandomText 11
        Assert-Throws {
            New-UpdateKey -Path $path -Password (ConvertTo-Secure $password)
        } | Out-Null
        Assert-True (-not [System.IO.File]::Exists($path)) '建立了檔案。'
    }

    Test-Case '密碼錯誤時 Test-UpdateKey 失敗，例外不含密碼和 PEM 內容' {
        Assert-True ($null -ne $script:main) '前一個測試沒有產生主要金鑰。'
        $wrongPassword = New-Password 24
        while ($wrongPassword -ceq $script:main.Password) {
            $wrongPassword = New-Password 24
        }
        $errorRecord = Assert-Throws {
            Test-UpdateKey -Pem $script:main.Pem -Password (ConvertTo-Secure $wrongPassword) -Public $script:main.Public
        }
        Assert-StringEqual '無法解鎖金鑰。請確認密碼和檔案。' $errorRecord.Exception.Message '密碼錯誤的例外文字不符。'
        $secondLine = $script:main.Pem.Replace("`r`n", "`n").Split("`n")[1]
        Assert-NoSecret $errorRecord @($wrongPassword, $script:main.Password, $secondLine)
    }

    Test-Case 'PEM 被截斷時 Test-UpdateKey 失敗，例外不含密碼和 PEM 內容' {
        Assert-True ($null -ne $script:main) '前一個測試沒有產生主要金鑰。'
        $normalized = $script:main.Pem.Replace("`r`n", "`n")
        $truncated = $normalized.Substring(0, [Math]::Min($normalized.Length, 120))
        $errorRecord = Assert-Throws {
            Test-UpdateKey -Pem $truncated -Password $script:main.Secure -Public $script:main.Public
        }
        $secondLine = $normalized.Split("`n")[1]
        Assert-NoSecret $errorRecord @($script:main.Password, $secondLine)
    }

    Test-Case '沒有加密的 PEM 時 Test-UpdateKey 失敗，例外不含密碼和 PEM 內容' {
        $key = [System.Security.Cryptography.ECDsa]::Create(
            [System.Security.Cryptography.ECCurve+NamedCurves]::nistP256
        )
        try {
            $plainPem = $key.ExportPkcs8PrivateKeyPem()
            $plainPublic = Get-PublicKeyText $key
        }
        finally {
            $key.Dispose()
        }
        $normalized = $plainPem.Replace("`r`n", "`n")
        $password = New-Password 24
        $errorRecord = Assert-Throws {
            Test-UpdateKey -Pem $plainPem -Password (ConvertTo-Secure $password) -Public $plainPublic
        }
        $secondLine = $normalized.Split("`n")[1]
        Assert-NoSecret $errorRecord @($password, $secondLine)
    }

    Test-Case 'P-384 的加密 PEM 時 Test-UpdateKey 失敗，例外不含密碼和 PEM 內容' {
        Assert-True ($null -ne $script:main) '前面的測試沒有產生主要金鑰。'
        $key = [System.Security.Cryptography.ECDsa]::Create(
            [System.Security.Cryptography.ECCurve+NamedCurves]::nistP384
        )
        try {
            $password = New-Password 24
            $pbe = [System.Security.Cryptography.PbeParameters]::new(
                'Aes256Cbc',
                [System.Security.Cryptography.HashAlgorithmName]::SHA256,
                600000
            )
            $chars = $password.ToCharArray()
            try {
                $p384Pem = $key.ExportEncryptedPkcs8PrivateKeyPem($chars, $pbe)
            }
            finally {
                [System.Array]::Clear($chars, 0, $chars.Length)
            }
        }
        finally {
            $key.Dispose()
        }
        $normalized = $p384Pem.Replace("`r`n", "`n")
        $errorRecord = Assert-Throws {
            Test-UpdateKey -Pem $p384Pem -Password (ConvertTo-Secure $password) -Public $script:main.Public
        }
        $secondLine = $normalized.Split("`n")[1]
        Assert-NoSecret $errorRecord @($password, $secondLine)
    }

    Test-Case '另一把金鑰的公鑰時 Test-UpdateKey 失敗，例外不含密碼和 PEM 內容' {
        Assert-True ($null -ne $script:main -and $null -ne $script:backup) '前面的測試沒有產生兩把金鑰。'
        $errorRecord = Assert-Throws {
            Test-UpdateKey -Pem $script:main.Pem -Password $script:main.Secure -Public $script:backup.Public
        }
        $secondLine = $script:main.Pem.Replace("`r`n", "`n").Split("`n")[1]
        Assert-NoSecret $errorRecord @($script:main.Password, $secondLine)
    }

    Test-Case 'Read-UpdateKeys 讀取正常的兩行' {
        Assert-True ($null -ne $script:main -and $null -ne $script:backup) '前面的測試沒有產生兩把金鑰。'
        $path = Join-Path $tempRoot 'keys-normal.txt'
        $text = "# 註解`n`nmain $($script:main.Id) $($script:main.Public)`n" +
            "backup $($script:backup.Id) $($script:backup.Public)`n"
        Write-TestText $path $text
        $result = Read-UpdateKeys -Path $path
        Assert-Equal 2 @($result).Count '讀取的行數不符。'
        Assert-StringEqual 'main' $result[0].Use '第一行的用途不符。'
        Assert-StringEqual $script:main.Id $result[0].Id '第一行的編號不符。'
        Assert-StringEqual $script:main.Public $result[0].Public '第一行的公鑰不符。'
        Assert-StringEqual 'backup' $result[1].Use '第二行的用途不符。'
        Assert-StringEqual $script:backup.Id $result[1].Id '第二行的編號不符。'
        Assert-StringEqual $script:backup.Public $result[1].Public '第二行的公鑰不符。'
    }

    Test-Case 'Read-UpdateKeys 只有注釋時傳回空清單' {
        $path = Join-Path $tempRoot 'keys-comments.txt'
        Write-TestText $path "# 只有注釋`n`n# 另一行`n"
        $result = Read-UpdateKeys -Path $path
        Assert-Equal 0 @($result).Count '只有注釋時應該沒有資料。'
    }

    Test-Case 'Read-UpdateKeys 在編號不正確時失敗' {
        Assert-True ($null -ne $script:main) '前面的測試沒有產生主要金鑰。'
        $first = if ($script:main.Id[0] -ceq '0') { '1' } else { '0' }
        $wrongId = $first + $script:main.Id.Substring(1)
        $path = Join-Path $tempRoot 'keys-wrong-id.txt'
        Write-TestText $path "main $wrongId $($script:main.Public)`n"
        Assert-Throws { Read-UpdateKeys -Path $path } | Out-Null
    }

    Test-Case 'Read-UpdateKeys 在用途重複時失敗' {
        Assert-True ($null -ne $script:main -and $null -ne $script:backup) '前面的測試沒有產生兩把金鑰。'
        $path = Join-Path $tempRoot 'keys-duplicate-use.txt'
        $text = "main $($script:main.Id) $($script:main.Public)`n" +
            "main $($script:backup.Id) $($script:backup.Public)`n"
        Write-TestText $path $text
        Assert-Throws { Read-UpdateKeys -Path $path } | Out-Null
    }

    Test-Case 'Read-UpdateKeys 在公鑰重複時失敗' {
        Assert-True ($null -ne $script:main) '前面的測試沒有產生主要金鑰。'
        $path = Join-Path $tempRoot 'keys-duplicate-public.txt'
        $text = "main $($script:main.Id) $($script:main.Public)`n" +
            "backup $($script:main.Id) $($script:main.Public)`n"
        Write-TestText $path $text
        Assert-Throws { Read-UpdateKeys -Path $path } | Out-Null
    }

    Test-Case 'Read-UpdateKeys 在不認得的用途時失敗' {
        Assert-True ($null -ne $script:main) '前面的測試沒有產生主要金鑰。'
        $path = Join-Path $tempRoot 'keys-unknown-use.txt'
        Write-TestText $path "other $($script:main.Id) $($script:main.Public)`n"
        Assert-Throws { Read-UpdateKeys -Path $path } | Out-Null
    }

    Test-Case 'Read-UpdateKeys 在多一個欄位時失敗' {
        Assert-True ($null -ne $script:main) '前面的測試沒有產生主要金鑰。'
        $path = Join-Path $tempRoot 'keys-extra-field.txt'
        Write-TestText $path "main $($script:main.Id) $($script:main.Public) extra`n"
        Assert-Throws { Read-UpdateKeys -Path $path } | Out-Null
    }

    Test-Case 'Read-UpdateKeys 在不正確的 Base64 時失敗' {
        Assert-True ($null -ne $script:main) '前面的測試沒有產生主要金鑰。'
        $path = Join-Path $tempRoot 'keys-bad-base64.txt'
        Write-TestText $path "main $($script:main.Id) not-base64!!`n"
        Assert-Throws { Read-UpdateKeys -Path $path } | Out-Null
    }

    Test-Case 'New-UpdateManifest 產生的位元組和預期完全相同' {
        $manifestDir = Join-Path $tempRoot 'manifest'
        $null = [System.IO.Directory]::CreateDirectory($manifestDir)
        $setup = Join-Path $manifestDir 'Dew-0.3.0-setup.exe'
        [System.IO.File]::WriteAllBytes($setup, [System.Text.Encoding]::UTF8.GetBytes('test setup data'))
        $script:setup = $setup

        $actual = New-UpdateManifest -Version '0.3.0' -Setup $setup
        $size = [System.IO.FileInfo]::new($setup).Length
        $hash = (Get-FileHash -LiteralPath $setup -Algorithm SHA256).Hash.ToLowerInvariant()
        $expectedText = '{"format":1,"product":"io.github.lx-kvn.dew","version":"0.3.0",' +
            '"file":"Dew-0.3.0-setup.exe","size":' + $size + ',"sha256":"' + $hash + '"}' + "`n"
        $expected = [System.Text.UTF8Encoding]::new($false).GetBytes($expectedText)
        Assert-StringEqual ([Convert]::ToBase64String($expected)) ([Convert]::ToBase64String($actual)) 'update.json 的位元組不符。'
    }

    Test-Case 'New-UpdateManifest 拒絕不合格的版本、檔名和空檔案' {
        Assert-True ($null -ne $script:setup) '前面的測試沒有建立安裝檔。'
        $badDir = Join-Path $tempRoot 'manifest-bad'
        $null = [System.IO.Directory]::CreateDirectory($badDir)
        $wrongName = Join-Path $badDir 'Dew-0.4.0-setup.exe'
        [System.IO.File]::WriteAllBytes($wrongName, [System.Text.Encoding]::UTF8.GetBytes('data'))
        $emptyName = Join-Path $badDir 'Dew-0.3.1-setup.exe'
        [System.IO.File]::WriteAllBytes($emptyName, [byte[]]::new(0))

        Assert-Throws { New-UpdateManifest -Version '0.3' -Setup $script:setup } | Out-Null
        Assert-Throws { New-UpdateManifest -Version 'v0.3.0' -Setup $script:setup } | Out-Null
        Assert-Throws { New-UpdateManifest -Version '0.3.0/../x' -Setup $script:setup } | Out-Null
        Assert-Throws { New-UpdateManifest -Version '0.3.0' -Setup $wrongName } | Out-Null
        Assert-Throws { New-UpdateManifest -Version '0.3.1' -Setup $emptyName } | Out-Null
    }

    Test-Case 'Write-UpdateSignature 以主要金鑰簽署成功' {
        Assert-True ($null -ne $script:main -and $null -ne $script:backup) '前面的測試沒有產生兩把金鑰。'
        Assert-True ($null -ne $script:setup) '前面的測試沒有建立安裝檔。'
        $keysPath = Join-Path $tempRoot 'update-keys.txt'
        $text = "main $($script:main.Id) $($script:main.Public)`n" +
            "backup $($script:backup.Id) $($script:backup.Public)`n"
        Write-TestText $keysPath $text
        $script:keys = Read-UpdateKeys -Path $keysPath

        $out = Join-Path $tempRoot 'out-main'
        $result = Write-UpdateSignature -Out $out -Version '0.3.0' -Setup $script:setup `
            -Pem $script:main.Pem -Password $script:main.Secure -Keys $script:keys
        Assert-StringEqual $script:main.Id $result.Id '傳回的金鑰編號不符。'

        $manifestPath = Join-Path $out 'update.json'
        $signaturePath = Join-Path $out 'update.json.sig'
        Assert-True ([System.IO.File]::Exists($manifestPath)) '沒有建立 update.json。'
        Assert-True ([System.IO.File]::Exists($signaturePath)) '沒有建立 update.json.sig。'

        $expected = New-UpdateManifest -Version '0.3.0' -Setup $script:setup
        $disk = [System.IO.File]::ReadAllBytes($manifestPath)
        Assert-StringEqual ([Convert]::ToBase64String($expected)) ([Convert]::ToBase64String($disk)) 'update.json 的內容不符。'

        $signatureText = [System.IO.File]::ReadAllText($signaturePath, [System.Text.Encoding]::ASCII)
        Assert-True ($signatureText -cmatch '\A[0-9a-f]{16} [A-Za-z0-9+/]+={0,2}\n\z') '簽章檔的格式不符。'
        $parts = $signatureText.TrimEnd("`n").Split(' ')
        Assert-StringEqual $script:main.Id $parts[0] '簽章檔的金鑰編號不符。'
        $signature = [Convert]::FromBase64String($parts[1])
        Assert-Equal 64 $signature.Length '簽章的長度不符。'

        $sha = [System.Security.Cryptography.HashAlgorithmName]::SHA256
        $verifyKey = New-TestPublicKey $script:main.Public
        try {
            Assert-True ($verifyKey.VerifyData($disk, $signature, $sha)) '公鑰驗證簽章失敗。'
        }
        finally {
            $verifyKey.Dispose()
        }
        $script:signedMainOut = $out
    }

    Test-Case 'Write-UpdateSignature 以備用金鑰簽署成功' {
        Assert-True ($null -ne $script:backup) '前面的測試沒有產生備用金鑰。'
        Assert-True ($null -ne $script:keys) '前面的測試沒有建立公鑰清單。'
        Assert-True ($null -ne $script:setup) '前面的測試沒有建立安裝檔。'
        $out = Join-Path $tempRoot 'out-backup'
        $result = Write-UpdateSignature -Out $out -Version '0.3.0' -Setup $script:setup `
            -Pem $script:backup.Pem -Password $script:backup.Secure -Keys $script:keys
        Assert-StringEqual $script:backup.Id $result.Id '傳回的金鑰編號不符。'
        $signatureText = [System.IO.File]::ReadAllText(
            (Join-Path $out 'update.json.sig'),
            [System.Text.Encoding]::ASCII
        )
        $parts = $signatureText.TrimEnd("`n").Split(' ')
        Assert-StringEqual $script:backup.Id $parts[0] '簽章檔的金鑰編號不符。'
    }

    Test-Case 'Write-UpdateSignature 在金鑰不在清單時失敗，而且沒有寫入檔案' {
        Assert-True ($null -ne $script:main -and $null -ne $script:keys) '前面的測試沒有產生主要金鑰或公鑰清單。'
        Assert-True ($null -ne $script:setup) '前面的測試沒有建立安裝檔。'
        $backupOnly = @($script:keys | Where-Object { $_.Use -ceq 'backup' })
        $out = Join-Path $tempRoot 'out-unlisted'
        $errorRecord = Assert-Throws {
            Write-UpdateSignature -Out $out -Version '0.3.0' -Setup $script:setup `
                -Pem $script:main.Pem -Password $script:main.Secure -Keys $backupOnly
        }
        Assert-True ($errorRecord.Exception.Message.IndexOf('沒有內嵌', [System.StringComparison]::Ordinal) -ge 0) '例外的文字沒有說明 Dew 沒有內嵌這把金鑰。'
        Assert-True (-not [System.IO.File]::Exists((Join-Path $out 'update.json'))) '寫入了 update.json。'
        Assert-True (-not [System.IO.File]::Exists((Join-Path $out 'update.json.sig'))) '寫入了 update.json.sig。'
    }

    Test-Case 'Write-UpdateSignature 在輸出檔案已經存在時失敗，而且內容不變' {
        Assert-True ($null -ne $script:main -and $null -ne $script:keys) '前面的測試沒有產生主要金鑰或公鑰清單。'
        Assert-True ($null -ne $script:setup) '前面的測試沒有建立安裝檔。'

        $out1 = Join-Path $tempRoot 'out-exists-manifest'
        $null = [System.IO.Directory]::CreateDirectory($out1)
        $sentinel1 = [System.Text.UTF8Encoding]::new($false).GetBytes("keep manifest`n")
        $existingManifest = Join-Path $out1 'update.json'
        [System.IO.File]::WriteAllBytes($existingManifest, $sentinel1)
        Assert-Throws {
            Write-UpdateSignature -Out $out1 -Version '0.3.0' -Setup $script:setup `
                -Pem $script:main.Pem -Password $script:main.Secure -Keys $script:keys
        } | Out-Null
        $after1 = [System.IO.File]::ReadAllBytes($existingManifest)
        Assert-StringEqual ([Convert]::ToBase64String($sentinel1)) ([Convert]::ToBase64String($after1)) '原有的 update.json 改變了。'
        Assert-True (-not [System.IO.File]::Exists((Join-Path $out1 'update.json.sig'))) '建立了 update.json.sig。'

        $out2 = Join-Path $tempRoot 'out-exists-signature'
        $null = [System.IO.Directory]::CreateDirectory($out2)
        $sentinel2 = [System.Text.Encoding]::ASCII.GetBytes("keep signature`n")
        $existingSignature = Join-Path $out2 'update.json.sig'
        [System.IO.File]::WriteAllBytes($existingSignature, $sentinel2)
        Assert-Throws {
            Write-UpdateSignature -Out $out2 -Version '0.3.0' -Setup $script:setup `
                -Pem $script:main.Pem -Password $script:main.Secure -Keys $script:keys
        } | Out-Null
        $after2 = [System.IO.File]::ReadAllBytes($existingSignature)
        Assert-StringEqual ([Convert]::ToBase64String($sentinel2)) ([Convert]::ToBase64String($after2)) '原有的 update.json.sig 改變了。'
        Assert-True (-not [System.IO.File]::Exists((Join-Path $out2 'update.json'))) '建立了 update.json。'
    }

    Test-Case '簽署之後改變 update.json 的一個位元，以公鑰驗證會失敗' {
        Assert-True ($null -ne $script:signedMainOut) '前面的簽署測試沒有成功。'
        Assert-True ($null -ne $script:main) '前面的測試沒有產生主要金鑰。'
        $manifestPath = Join-Path $script:signedMainOut 'update.json'
        $signaturePath = Join-Path $script:signedMainOut 'update.json.sig'
        $bytes = [System.IO.File]::ReadAllBytes($manifestPath)
        $signatureText = [System.IO.File]::ReadAllText($signaturePath, [System.Text.Encoding]::ASCII)
        $parts = $signatureText.TrimEnd("`n").Split(' ')
        $signature = [Convert]::FromBase64String($parts[1])
        $mutated = [byte[]]$bytes.Clone()
        $mutated[0] = $mutated[0] -bxor 1

        $verifyKey = New-TestPublicKey $script:main.Public
        try {
            $sha = [System.Security.Cryptography.HashAlgorithmName]::SHA256
            Assert-True (-not $verifyKey.VerifyData($mutated, $signature, $sha)) '改了一個位元仍然驗證成功。'
        }
        finally {
            $verifyKey.Dispose()
        }
    }

    Test-Case 'update-key.ps1 和 sign-update.ps1 沒有名稱包含 Password 的參數' {
        foreach ($name in 'update-key.ps1', 'sign-update.ps1') {
            $command = Get-Command -Name (Join-Path $PSScriptRoot $name) -ErrorAction Stop
            $bad = @($command.Parameters.Keys | Where-Object { $_ -match 'Password' })
            Assert-Equal 0 $bad.Count "$name 有密碼參數。"
        }
    }

    Test-Case 'repo 中的 crates/packager/update-keys.txt 可以由 Read-UpdateKeys 讀取' {
        $path = Join-Path $repo 'crates\packager\update-keys.txt'
        $result = Read-UpdateKeys -Path $path
        Assert-True ($null -ne $result) 'Read-UpdateKeys 沒有傳回結果。'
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
