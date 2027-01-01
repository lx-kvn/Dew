#Requires -Version 7
# 以 Windows Hello 的簽章保護主要金鑰的密碼（任務單 211、ADR-0021 第 9 節）。

$ErrorActionPreference = 'Stop'

$script:CredentialName = 'DewUpdateSigning'
$script:Format = 1
$script:KeyInfo = 'dew-signing-password-v1'
$script:MaxFileBytes = 16KB
$script:MaxPasswordLength = 1024
$script:MaxCipherBytes = 3 * $script:MaxPasswordLength
$script:MinSignatureBytes = 32

$script:NotConfigured = '還沒有設定簽署的密碼。請在自己的終端機執行 scripts/signing-setup.ps1。'
$script:Unreadable = '無法讀取保存的密碼。請重新設定簽署的密碼。'

function Resolve-LockPath([string]$Path) {
    if ([string]::IsNullOrWhiteSpace($Path)) {
        throw [System.ArgumentException]::new('路徑不可以是空的。')
    }
    return [System.IO.Path]::GetFullPath($ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Path))
}

function Get-HelloStatusMessage([string]$Status) {
    switch -CaseSensitive ($Status) {
        'NotFound' { return '找不到 Windows Hello 的憑證。請重新設定簽署的密碼。' }
        'UserCanceled' { return '已取消 Windows Hello 的確認。' }
        default { return "Windows Hello 無法完成確認，狀態是 $Status。" }
    }
}

# 解讀 hello.ps1 的 sign 動作的輸出。其他的行一律忽略，也不放進例外的文字。
function ConvertFrom-HelloSignOutput([string[]]$Lines, [int]$ExitCode) {
    $status = 'UnknownError'
    $data = $null
    foreach ($line in $Lines) {
        if ($line -cmatch '\ASIGN=([A-Za-z]{1,40})\z') {
            $status = $Matches[1]
        }
        elseif ($line -cmatch '\ADATA=([A-Za-z0-9+/]+={0,2})\z') {
            $data = $Matches[1]
        }
    }
    if ($status -cne 'Success') {
        throw [System.InvalidOperationException]::new((Get-HelloStatusMessage $status))
    }
    $bytes = $null
    if ($ExitCode -eq 0 -and $data) {
        try { $bytes = [System.Convert]::FromBase64String($data) }
        catch { $bytes = $null }
    }
    if ($null -eq $bytes) {
        throw [System.InvalidOperationException]::new((Get-HelloStatusMessage 'UnknownError'))
    }
    return ,$bytes
}

function Invoke-HelloSign {
    param(
        [Parameter(Mandatory)][string]$Name,
        [Parameter(Mandatory)][byte[]]$Challenge
    )
    if ($Name -cnotmatch '\A[A-Za-z0-9]{1,40}\z') {
        throw [System.ArgumentException]::new('憑證的名稱不正確。')
    }
    # 以完整的路徑執行，避免執行到 PATH 中的其他程式。
    $shell = Join-Path ([Environment]::SystemDirectory) 'WindowsPowerShell\v1.0\powershell.exe'
    $hello = Join-Path $PSScriptRoot 'hello.ps1'
    $PSNativeCommandUseErrorActionPreference = $false
    $output = $null
    try {
        $output = & $shell -NoProfile -ExecutionPolicy Bypass -File $hello -Do sign -Name $Name `
            -Challenge ([System.Convert]::ToBase64String($Challenge)) 2>&1
        $signature = ConvertFrom-HelloSignOutput -Lines ([string[]]@($output)) -ExitCode $LASTEXITCODE
        return ,$signature
    }
    finally {
        $output = $null
    }
}

# 呼叫 Sign，並確認傳回值是長度足夠的位元組。
function Invoke-Signer([scriptblock]$Sign, [byte[]]$Challenge) {
    $result = & $Sign ([byte[]]$Challenge.Clone())
    $bytes = $result -as [byte[]]
    if ($null -eq $bytes -or $bytes.Length -lt $script:MinSignatureBytes) {
        throw [System.InvalidOperationException]::new((Get-HelloStatusMessage 'UnknownError'))
    }
    return ,$bytes
}

function Get-LockKey([byte[]]$Signature, [byte[]]$Challenge) {
    $key = [System.Security.Cryptography.HKDF]::DeriveKey(
        [System.Security.Cryptography.HashAlgorithmName]::SHA256,
        $Signature,
        32,
        $Challenge,
        [System.Text.Encoding]::ASCII.GetBytes($script:KeyInfo))
    return ,$key
}

function Get-AssociatedData([string]$Name) {
    return ,([System.Text.Encoding]::UTF8.GetBytes("format=$($script:Format)`nname=$Name"))
}

function ConvertTo-PasswordBytes([securestring]$Password) {
    $chars = [char[]]::new($Password.Length)
    $pointer = [System.Runtime.InteropServices.Marshal]::SecureStringToCoTaskMemUnicode($Password)
    try {
        [System.Runtime.InteropServices.Marshal]::Copy($pointer, $chars, 0, $chars.Length)
        # 遇到不成對的代理字元時擲出例外，避免保存的密碼和輸入的密碼不同。
        $bytes = [System.Text.UTF8Encoding]::new($false, $true).GetBytes($chars)
        return ,$bytes
    }
    catch {
        throw [System.ArgumentException]::new('密碼包含無法保存的字元。')
    }
    finally {
        [System.Array]::Clear($chars, 0, $chars.Length)
        [System.Runtime.InteropServices.Marshal]::ZeroFreeCoTaskMemUnicode($pointer)
    }
}

function ConvertTo-ReadOnlyPassword([byte[]]$Bytes) {
    $chars = [System.Text.UTF8Encoding]::new($false, $true).GetChars($Bytes)
    try {
        $secure = [System.Security.SecureString]::new()
        foreach ($c in $chars) {
            $secure.AppendChar($c)
        }
        $secure.MakeReadOnly()
        return $secure
    }
    finally {
        [System.Array]::Clear($chars, 0, $chars.Length)
    }
}

# 讀取並檢查檔案的格式。任何一項不符合都擲出例外，這時不會呼叫 Sign。
function Read-LockFile([string]$FullPath) {
    try {
        $attributes = [System.IO.File]::GetAttributes($FullPath)
        if (($attributes -band ([System.IO.FileAttributes]::Directory -bor [System.IO.FileAttributes]::ReparsePoint)) -ne 0) {
            throw 'invalid'
        }
        $stream = [System.IO.File]::Open($FullPath, [System.IO.FileMode]::Open, [System.IO.FileAccess]::Read, [System.IO.FileShare]::Read)
        try {
            if ($stream.Length -gt $script:MaxFileBytes) {
                throw 'invalid'
            }
            $content = [byte[]]::new([int]$stream.Length)
            $stream.ReadExactly($content, 0, $content.Length)
        }
        finally {
            $stream.Dispose()
        }

        $text = [System.Text.UTF8Encoding]::new($false, $true).GetString($content)
        $document = [System.Text.Json.JsonDocument]::Parse($text)
        try {
            $values = [System.Collections.Generic.Dictionary[string, object]]::new([System.StringComparer]::Ordinal)
            foreach ($property in $document.RootElement.EnumerateObject()) {
                $kind = [string]$property.Value.ValueKind
                if ($property.Name -ceq 'format') {
                    if ($kind -cne 'Number' -or $property.Value.GetRawText() -cne [string]$script:Format) {
                        throw 'invalid'
                    }
                    $values.Add($property.Name, $script:Format)
                }
                elseif ($property.Name -cin 'name', 'challenge', 'nonce', 'cipher', 'tag') {
                    if ($kind -cne 'String') {
                        throw 'invalid'
                    }
                    # 欄位重複時，Add 會擲出例外。
                    $values.Add($property.Name, $property.Value.GetString())
                }
                else {
                    throw 'invalid'
                }
            }
        }
        finally {
            $document.Dispose()
        }

        if ($values.Count -ne 6 -or $values['name'] -cne $script:CredentialName) {
            throw 'invalid'
        }
        $result = @{ name = $values['name'] }
        $limits = @{
            challenge = 32, 32
            nonce     = 12, 12
            cipher    = 1, $script:MaxCipherBytes
            tag       = 16, 16
        }
        foreach ($field in $limits.Keys) {
            $bytes = [System.Convert]::FromBase64String($values[$field])
            if ($bytes.Length -lt $limits[$field][0] -or $bytes.Length -gt $limits[$field][1]) {
                throw 'invalid'
            }
            $result[$field] = $bytes
        }
        return $result
    }
    catch {
        throw [System.InvalidOperationException]::new($script:Unreadable)
    }
}

# 傳回解密後的位元組。呼叫端使用之後要清除。
function Unlock-Bytes($Data, [byte[]]$Signature) {
    $key = $null
    $aes = $null
    $plain = [byte[]]::new($Data.cipher.Length)
    $ok = $false
    try {
        $key = Get-LockKey $Signature $Data.challenge
        $aes = [System.Security.Cryptography.AesGcm]::new($key, 16)
        $aes.Decrypt($Data.nonce, $Data.cipher, $Data.tag, $plain, (Get-AssociatedData $Data.name))
        $ok = $true
        return ,$plain
    }
    catch {
        throw [System.InvalidOperationException]::new($script:Unreadable)
    }
    finally {
        if ($aes) { $aes.Dispose() }
        if ($key) { [System.Array]::Clear($key, 0, $key.Length) }
        if (-not $ok) { [System.Array]::Clear($plain, 0, $plain.Length) }
    }
}

function Protect-SigningPassword {
    param(
        [Parameter(Mandatory)][securestring]$Password,
        [Parameter(Mandatory)][string]$Path,
        [Parameter(Mandatory)][scriptblock]$Sign
    )
    $full = Resolve-LockPath $Path
    if (Test-Path -LiteralPath $full) {
        throw [System.IO.IOException]::new('保存密碼的檔案已經存在，不會覆蓋。')
    }
    if ($Password.Length -lt 1 -or $Password.Length -gt $script:MaxPasswordLength) {
        throw [System.ArgumentException]::new("密碼的長度必須在 1 到 $($script:MaxPasswordLength) 個字元之間。")
    }

    $plain = $null
    $first = $null
    $second = $null
    $key = $null
    $check = $null
    $created = $false
    $done = $false
    try {
        $plain = ConvertTo-PasswordBytes $Password
        $challenge = [System.Security.Cryptography.RandomNumberGenerator]::GetBytes(32)
        $first = Invoke-Signer $Sign $challenge
        $second = Invoke-Signer $Sign $challenge
        if (-not [System.Security.Cryptography.CryptographicOperations]::FixedTimeEquals($first, $second)) {
            throw [System.InvalidOperationException]::new('兩次簽章的結果不同，無法以 Windows Hello 保護密碼。')
        }

        $nonce = [System.Security.Cryptography.RandomNumberGenerator]::GetBytes(12)
        $cipher = [byte[]]::new($plain.Length)
        $tag = [byte[]]::new(16)
        $key = Get-LockKey $first $challenge
        $aes = [System.Security.Cryptography.AesGcm]::new($key, 16)
        try {
            $aes.Encrypt($nonce, $plain, $cipher, $tag, (Get-AssociatedData $script:CredentialName))
        }
        finally {
            $aes.Dispose()
        }
        $json = [ordered]@{
            format    = $script:Format
            name      = $script:CredentialName
            challenge = [System.Convert]::ToBase64String($challenge)
            nonce     = [System.Convert]::ToBase64String($nonce)
            cipher    = [System.Convert]::ToBase64String($cipher)
            tag       = [System.Convert]::ToBase64String($tag)
        } | ConvertTo-Json -Compress
        $bytes = [System.Text.UTF8Encoding]::new($false).GetBytes($json)

        try {
            $null = [System.IO.Directory]::CreateDirectory([System.IO.Path]::GetDirectoryName($full))
            $stream = [System.IO.File]::Open($full, [System.IO.FileMode]::CreateNew, [System.IO.FileAccess]::Write, [System.IO.FileShare]::None)
            # 開啟成功代表檔案由這次執行建立，之後失敗時才可以刪除。
            $created = $true
            try {
                $stream.Write($bytes, 0, $bytes.Length)
                $stream.Flush($true)
            }
            finally {
                $stream.Dispose()
            }
        }
        catch {
            throw [System.IO.IOException]::new('無法寫入保存密碼的檔案。')
        }

        $check = Unlock-Bytes (Read-LockFile $full) $first
        if (-not [System.Security.Cryptography.CryptographicOperations]::FixedTimeEquals($plain, $check)) {
            throw [System.InvalidOperationException]::new('寫入後的確認失敗。')
        }
        $done = $true
    }
    finally {
        foreach ($secret in $plain, $first, $second, $key, $check) {
            if ($null -ne $secret) { [System.Array]::Clear($secret, 0, $secret.Length) }
        }
        if ($created -and -not $done) {
            [System.IO.File]::Delete($full)
        }
    }
}

function Unprotect-SigningPassword {
    param(
        [Parameter(Mandatory)][string]$Path,
        [Parameter(Mandatory)][scriptblock]$Sign
    )
    $full = Resolve-LockPath $Path
    if (-not (Test-Path -LiteralPath $full)) {
        throw [System.IO.FileNotFoundException]::new($script:NotConfigured)
    }
    $data = Read-LockFile $full

    $signature = $null
    $plain = $null
    try {
        $signature = Invoke-Signer $Sign $data.challenge
        $plain = Unlock-Bytes $data $signature
        try {
            return ConvertTo-ReadOnlyPassword $plain
        }
        catch {
            throw [System.InvalidOperationException]::new($script:Unreadable)
        }
    }
    finally {
        foreach ($secret in $signature, $plain) {
            if ($null -ne $secret) { [System.Array]::Clear($secret, 0, $secret.Length) }
        }
    }
}

Export-ModuleMember -Function Protect-SigningPassword, Unprotect-SigningPassword, Invoke-HelloSign
