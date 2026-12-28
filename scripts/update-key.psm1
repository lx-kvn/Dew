#Requires -Version 7
# 更新簽章用的金鑰、公鑰清單、update.json 和簽章（任務單 172）。

$script:RepoRoot = [System.IO.Path]::TrimEndingDirectorySeparator(
    [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
)

function Resolve-FullPath([string]$Path) {
    if ([string]::IsNullOrWhiteSpace($Path)) {
        throw [System.ArgumentException]::new('路徑不可以是空的。')
    }
    $resolved = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Path)
    return [System.IO.Path]::GetFullPath($resolved)
}

function Test-PathInsideRepo([string]$FullPath) {
    $root = $script:RepoRoot
    if ([string]::Equals($FullPath, $root, [System.StringComparison]::OrdinalIgnoreCase)) {
        return $true
    }
    $prefix = $root + [System.IO.Path]::DirectorySeparatorChar
    return $FullPath.StartsWith($prefix, [System.StringComparison]::OrdinalIgnoreCase)
}

function ConvertTo-PasswordChars([securestring]$Password) {
    if ($null -eq $Password) {
        throw [System.ArgumentNullException]::new('Password')
    }
    $length = $Password.Length
    $ptr = [System.Runtime.InteropServices.Marshal]::SecureStringToCoTaskMemUnicode($Password)
    try {
        $chars = [char[]]::new($length)
        if ($length -gt 0) {
            [System.Runtime.InteropServices.Marshal]::Copy($ptr, $chars, 0, $length)
        }
        return ,$chars
    }
    finally {
        [System.Runtime.InteropServices.Marshal]::ZeroFreeCoTaskMemUnicode($ptr)
    }
}

function ConvertFrom-PublicKeyText([string]$PublicText) {
    if ([string]::IsNullOrWhiteSpace($PublicText)) {
        throw [System.InvalidOperationException]::new('公鑰不可以是空的。')
    }
    try {
        $bytes = [System.Convert]::FromBase64String($PublicText)
    }
    catch {
        throw [System.FormatException]::new('公鑰不是有效的 Base64。')
    }
    if ($bytes.Length -ne 64) {
        throw [System.InvalidOperationException]::new('公鑰必須是 64 個位元組。')
    }
    return ,$bytes
}

function New-PublicKeyObject([string]$PublicText) {
    $bytes = ConvertFrom-PublicKeyText $PublicText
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
        throw [System.InvalidOperationException]::new('公鑰的格式不正確。')
    }
    return $key
}

function Get-FileSha256([string]$FullPath) {
    $stream = [System.IO.File]::Open(
        $FullPath,
        [System.IO.FileMode]::Open,
        [System.IO.FileAccess]::Read,
        [System.IO.FileShare]::Read
    )
    try {
        $hash = [System.Security.Cryptography.SHA256]::HashData($stream)
    }
    finally {
        $stream.Dispose()
    }
    return [System.Convert]::ToHexString($hash).ToLowerInvariant()
}

function Write-NewFile([string]$FullPath, [byte[]]$Bytes) {
    $stream = [System.IO.File]::Open(
        $FullPath,
        [System.IO.FileMode]::CreateNew,
        [System.IO.FileAccess]::Write,
        [System.IO.FileShare]::None
    )
    try {
        $stream.Write($Bytes, 0, $Bytes.Length)
        # 檔案可能位於隨身碟，要確實寫入磁碟之後才重新讀取。
        $stream.Flush($true)
    }
    finally {
        $stream.Dispose()
    }
}

function Get-PublicKeyText {
    param([System.Security.Cryptography.ECDsa]$Key)
    if ($null -eq $Key) {
        throw [System.ArgumentNullException]::new('Key')
    }
    $q = $Key.ExportParameters($false).Q
    if ($null -eq $q.X -or $null -eq $q.Y) {
        throw [System.InvalidOperationException]::new('金鑰沒有公鑰的座標。')
    }
    $size = [int]($Key.KeySize / 8)
    if ($q.X.Length -gt $size -or $q.Y.Length -gt $size) {
        throw [System.InvalidOperationException]::new('公鑰的長度不正確。')
    }
    $bytes = [byte[]]::new($size * 2)
    [System.Array]::Copy($q.X, 0, $bytes, $size - $q.X.Length, $q.X.Length)
    [System.Array]::Copy($q.Y, 0, $bytes, $size * 2 - $q.Y.Length, $q.Y.Length)
    return [System.Convert]::ToBase64String($bytes)
}

function Get-KeyId {
    param([string]$PublicText)
    $bytes = ConvertFrom-PublicKeyText $PublicText
    $hash = [System.Security.Cryptography.SHA256]::HashData($bytes)
    return [System.Convert]::ToHexString($hash, 0, 8).ToLowerInvariant()
}

function New-UpdateKey {
    param([string]$Path, [securestring]$Password)
    $full = Resolve-FullPath $Path
    if (Test-PathInsideRepo $full) {
        throw [System.InvalidOperationException]::new('不可以把金鑰放在 repo 裡面。')
    }
    $parent = [System.IO.Path]::GetDirectoryName($full)
    if ([string]::IsNullOrEmpty($parent) -or -not [System.IO.Directory]::Exists($parent)) {
        throw [System.InvalidOperationException]::new('上層資料夾不存在。')
    }
    if ($null -eq $Password -or $Password.Length -lt 12) {
        throw [System.ArgumentException]::new('密碼至少要 12 個字元。')
    }
    if ([System.IO.File]::Exists($full)) {
        throw [System.IO.IOException]::new('檔案已經存在，不會覆蓋。')
    }

    $curve = [System.Security.Cryptography.ECCurve+NamedCurves]::nistP256
    $sha = [System.Security.Cryptography.HashAlgorithmName]::SHA256
    $pbe = [System.Security.Cryptography.PbeParameters]::new('Aes256Cbc', $sha, 600000)

    $key = [System.Security.Cryptography.ECDsa]::Create($curve)
    try {
        $public = Get-PublicKeyText $key
        $id = Get-KeyId $public
        $chars = ConvertTo-PasswordChars $Password
        try {
            $pem = $key.ExportEncryptedPkcs8PrivateKeyPem($chars, $pbe)
        }
        finally {
            [System.Array]::Clear($chars, 0, $chars.Length)
        }
    }
    finally {
        $key.Dispose()
    }

    Write-NewFile $full ([System.Text.UTF8Encoding]::new($false).GetBytes($pem))

    try {
        $readBack = [System.IO.File]::ReadAllText($full)
        $verifiedId = Test-UpdateKey -Pem $readBack -Password $Password -Public $public
        if ($verifiedId -cne $id) {
            throw [System.InvalidOperationException]::new('金鑰編號不一致。')
        }
    }
    catch {
        throw [System.InvalidOperationException]::new('寫入後的金鑰確認失敗。請不要使用這個檔案。')
    }

    return [pscustomobject]@{ Id = $id; Public = $public }
}

function Open-UpdateKey {
    param([string]$Pem, [securestring]$Password)
    if ([string]::IsNullOrEmpty($Pem)) {
        throw [System.InvalidOperationException]::new('PEM 的格式不正確，只接受加密的私鑰（ENCRYPTED PRIVATE KEY）。')
    }
    $match = [regex]::Match($Pem, '-----BEGIN ([A-Z0-9 ]+)-----')
    if (-not $match.Success -or $match.Groups[1].Value -cne 'ENCRYPTED PRIVATE KEY') {
        throw [System.InvalidOperationException]::new('PEM 的格式不正確，只接受加密的私鑰（ENCRYPTED PRIVATE KEY）。')
    }

    $chars = ConvertTo-PasswordChars $Password
    $key = [System.Security.Cryptography.ECDsa]::Create()
    $ok = $false
    try {
        try {
            $key.ImportFromEncryptedPem($Pem, $chars)
        }
        catch {
            throw [System.InvalidOperationException]::new('無法解鎖金鑰。請確認密碼和檔案。')
        }
        $parameters = $key.ExportParameters($false)
        if (-not $parameters.Curve.IsNamed -or $parameters.Curve.Oid.Value -cne '1.2.840.10045.3.1.7') {
            throw [System.InvalidOperationException]::new('金鑰的曲線不是 P-256，只接受 P-256。')
        }
        $ok = $true
        return $key
    }
    finally {
        [System.Array]::Clear($chars, 0, $chars.Length)
        if (-not $ok) {
            $key.Dispose()
        }
    }
}

function Test-UpdateKey {
    param([string]$Pem, [securestring]$Password, [string]$Public)
    $key = Open-UpdateKey -Pem $Pem -Password $Password
    try {
        $id = Get-KeyId $Public
        $publicKey = New-PublicKeyObject $Public
        try {
            $data = [System.Security.Cryptography.RandomNumberGenerator]::GetBytes(32)
            $sha = [System.Security.Cryptography.HashAlgorithmName]::SHA256
            $signature = $key.SignData($data, $sha)
            if ($signature.Length -ne 64) {
                throw [System.InvalidOperationException]::new('簽章的長度不正確。')
            }
            if (-not $publicKey.VerifyData($data, $signature, $sha)) {
                throw [System.InvalidOperationException]::new('簽章驗證失敗。金鑰和公鑰不符。')
            }
        }
        finally {
            $publicKey.Dispose()
        }
        return $id
    }
    finally {
        $key.Dispose()
    }
}

function Read-UpdateKeys {
    param([string]$Path)
    $full = Resolve-FullPath $Path
    if (-not [System.IO.File]::Exists($full)) {
        throw [System.IO.FileNotFoundException]::new('找不到公鑰清單。', $full)
    }
    $lines = [System.IO.File]::ReadAllLines($full)
    $results = [System.Collections.Generic.List[object]]::new()
    $seenUse = [System.Collections.Generic.HashSet[string]]::new([System.StringComparer]::Ordinal)
    $seenPublic = [System.Collections.Generic.HashSet[string]]::new([System.StringComparer]::Ordinal)

    for ($i = 0; $i -lt $lines.Length; $i++) {
        $line = $lines[$i]
        if ([string]::IsNullOrWhiteSpace($line)) {
            continue
        }
        if ($line.StartsWith('#', [System.StringComparison]::Ordinal)) {
            continue
        }
        $lineNumber = $i + 1
        $fields = $line.Split(' ')
        if ($fields.Length -ne 3 -or $fields[0] -eq '' -or $fields[1] -eq '' -or $fields[2] -eq '') {
            throw [System.InvalidOperationException]::new("第 $lineNumber 行的格式不正確。")
        }
        $use = $fields[0]
        $id = $fields[1]
        $public = $fields[2]
        if ($use -cne 'main' -and $use -cne 'backup') {
            throw [System.InvalidOperationException]::new("第 $lineNumber 行的用途無法辨識。")
        }
        if ($id -cnotmatch '^[0-9a-f]{16}$') {
            throw [System.InvalidOperationException]::new("第 $lineNumber 行的編號格式不正確。")
        }
        if ($public -cnotmatch '^[A-Za-z0-9+/]+={0,2}$') {
            throw [System.InvalidOperationException]::new("第 $lineNumber 行的公鑰不是有效的 Base64。")
        }
        try {
            $actualId = Get-KeyId $public
        }
        catch {
            throw [System.InvalidOperationException]::new("第 $lineNumber 行的公鑰不正確。")
        }
        if ($actualId -cne $id) {
            throw [System.InvalidOperationException]::new("第 $lineNumber 行的編號和公鑰不一致。")
        }
        if (-not $seenUse.Add($use)) {
            throw [System.InvalidOperationException]::new("用途 $use 重複。")
        }
        if (-not $seenPublic.Add($public)) {
            throw [System.InvalidOperationException]::new('公鑰重複。')
        }
        $null = $results.Add([pscustomobject]@{ Use = $use; Id = $id; Public = $public })
    }

    return ,([object[]]$results.ToArray())
}

function New-UpdateManifest {
    param([string]$Version, [string]$Setup)
    $versionPattern = '\A[0-9]{1,6}\.[0-9]{1,6}\.[0-9]{1,6}(-[A-Za-z0-9.]{1,20})?\z'
    if ([string]::IsNullOrEmpty($Version) -or
        -not [regex]::IsMatch($Version, $versionPattern, [System.Text.RegularExpressions.RegexOptions]::CultureInvariant)) {
        throw [System.ArgumentException]::new('版本號的格式不正確。')
    }

    $setupFull = Resolve-FullPath $Setup
    $expectedName = "Dew-$Version-setup.exe"
    $actualName = [System.IO.Path]::GetFileName($setupFull)
    if ($actualName -cne $expectedName) {
        throw [System.ArgumentException]::new('安裝檔的檔名和版本不符。')
    }
    if (-not [System.IO.File]::Exists($setupFull)) {
        throw [System.IO.FileNotFoundException]::new('找不到安裝檔。', $setupFull)
    }
    $attributes = [System.IO.File]::GetAttributes($setupFull)
    if (($attributes -band [System.IO.FileAttributes]::Directory) -ne 0 -or
        ($attributes -band [System.IO.FileAttributes]::ReparsePoint) -ne 0) {
        throw [System.ArgumentException]::new('安裝檔必須是一般的檔案。')
    }
    $info = [System.IO.FileInfo]::new($setupFull)
    $size = $info.Length
    $maxSize = 64 * 1024 * 1024
    if ($size -lt 1 -or $size -gt $maxSize) {
        throw [System.ArgumentException]::new('安裝檔的大小必須在 1 個位元組到 64 MB 之間。')
    }

    $hash = Get-FileSha256 $setupFull
    $sizeText = $size.ToString([System.Globalization.CultureInfo]::InvariantCulture)
    $json = '{"format":1,"product":"io.github.lx-kvn.dew","version":"' + $Version +
        '","file":"' + $expectedName + '","size":' + $sizeText +
        ',"sha256":"' + $hash + '"}' + "`n"
    return ,([System.Text.UTF8Encoding]::new($false).GetBytes($json))
}

function Write-UpdateSignature {
    param(
        [string]$Out,
        [string]$Version,
        [string]$Setup,
        [string]$Pem,
        [securestring]$Password,
        [object[]]$Keys
    )
    $outFull = Resolve-FullPath $Out
    if ([System.IO.File]::Exists($outFull)) {
        throw [System.InvalidOperationException]::new('輸出的位置不是資料夾。')
    }
    if (-not [System.IO.Directory]::Exists($outFull)) {
        $null = [System.IO.Directory]::CreateDirectory($outFull)
    }
    $manifestPath = [System.IO.Path]::Combine($outFull, 'update.json')
    $signaturePath = [System.IO.Path]::Combine($outFull, 'update.json.sig')
    if ([System.IO.File]::Exists($manifestPath) -or [System.IO.File]::Exists($signaturePath)) {
        throw [System.InvalidOperationException]::new('輸出資料夾已經有 update.json 或 update.json.sig，不會覆蓋。')
    }

    $key = Open-UpdateKey -Pem $Pem -Password $Password
    try {
        $public = Get-PublicKeyText $key
        $id = Get-KeyId $public
        $matched = $null
        foreach ($item in @($Keys)) {
            if ($null -ne $item -and $item.Id -ceq $id) {
                $matched = $item
                break
            }
        }
        if ($null -eq $matched) {
            throw [System.InvalidOperationException]::new("Dew 沒有內嵌這把金鑰，編號是 $id。")
        }

        $manifestBytes = New-UpdateManifest -Version $Version -Setup $Setup
        $sha = [System.Security.Cryptography.HashAlgorithmName]::SHA256
        $signature = $key.SignData($manifestBytes, $sha)
        if ($signature.Length -ne 64) {
            throw [System.InvalidOperationException]::new('簽章的長度不正確。')
        }

        $verifyKey = New-PublicKeyObject $matched.Public
        try {
            if (-not $verifyKey.VerifyData($manifestBytes, $signature, $sha)) {
                throw [System.InvalidOperationException]::new('簽章的驗證失敗。')
            }
        }
        finally {
            $verifyKey.Dispose()
        }

        if ([System.IO.File]::Exists($manifestPath) -or [System.IO.File]::Exists($signaturePath)) {
            throw [System.InvalidOperationException]::new('輸出資料夾已經有 update.json 或 update.json.sig，不會覆蓋。')
        }
        $signatureText = "$id $([System.Convert]::ToBase64String($signature))`n"
        Write-NewFile $manifestPath $manifestBytes
        Write-NewFile $signaturePath ([System.Text.Encoding]::ASCII.GetBytes($signatureText))

        $diskBytes = [System.IO.File]::ReadAllBytes($manifestPath)
        $diskSignatureText = [System.IO.File]::ReadAllText($signaturePath, [System.Text.Encoding]::ASCII)
        if ($diskSignatureText -cnotmatch '\A([0-9a-f]{16}) ([A-Za-z0-9+/]+={0,2})\n\z') {
            throw [System.InvalidOperationException]::new('簽章檔的格式不正確。')
        }
        $diskId = $Matches[1]
        $diskSignatureTextBody = $Matches[2]
        try {
            $diskSignature = [System.Convert]::FromBase64String($diskSignatureTextBody)
        }
        catch {
            throw [System.InvalidOperationException]::new('簽章檔的格式不正確。')
        }
        if ($diskSignature.Length -ne 64) {
            throw [System.InvalidOperationException]::new('簽章的長度不正確。')
        }

        $diskKey = $null
        foreach ($item in @($Keys)) {
            if ($null -ne $item -and $item.Id -ceq $diskId) {
                $diskKey = $item
                break
            }
        }
        if ($null -eq $diskKey) {
            throw [System.InvalidOperationException]::new("Dew 沒有內嵌這把金鑰，編號是 $diskId。")
        }
        $verifyKey = New-PublicKeyObject $diskKey.Public
        try {
            if (-not $verifyKey.VerifyData($diskBytes, $diskSignature, $sha)) {
                throw [System.InvalidOperationException]::new('從磁碟重新讀取的簽章驗證失敗。')
            }
        }
        finally {
            $verifyKey.Dispose()
        }

        $setupFull = Resolve-FullPath $Setup
        if (-not [System.IO.File]::Exists($setupFull)) {
            throw [System.InvalidOperationException]::new('找不到安裝檔。')
        }
        $actualSize = [System.IO.FileInfo]::new($setupFull).Length
        $actualHash = Get-FileSha256 $setupFull
        $manifestObject = [System.Text.Encoding]::UTF8.GetString($diskBytes) | ConvertFrom-Json
        if ([long]$manifestObject.size -ne $actualSize -or [string]$manifestObject.sha256 -cne $actualHash) {
            throw [System.InvalidOperationException]::new('安裝檔和 update.json 的內容不符。')
        }

        return [pscustomobject]@{ Id = $id; Manifest = $manifestPath; Signature = $signaturePath }
    }
    finally {
        $key.Dispose()
    }
}

Export-ModuleMember -Function Get-PublicKeyText, Get-KeyId, New-UpdateKey, Open-UpdateKey, Test-UpdateKey,
    Read-UpdateKeys, New-UpdateManifest, Write-UpdateSignature
