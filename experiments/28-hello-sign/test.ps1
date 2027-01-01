#Requires -Version 7
# 以 Windows Hello 的簽章作為鑰匙，加密一段隨機產生的測試文字，再解密。不使用真正的金鑰和密碼。
# 用法：pwsh -File test.ps1 lock（建立憑證並加密）／ unlock（解密）／ info ／ delete（刪除憑證和測試檔案）
param([ValidateSet('info', 'lock', 'unlock', 'delete')][string]$Do = 'info', [string]$Box = (Join-Path $PSScriptRoot 'results/box.json'))
$ErrorActionPreference = 'Stop'
function Invoke-Hello { powershell.exe -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot 'hello.ps1') @args }
function Get-LockKey([byte[]]$Challenge) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $out = Invoke-Hello -Do sign -Challenge ([Convert]::ToBase64String($Challenge))
    # 除了簽章本身，其他輸出都要顯示。Windows PowerShell 的錯誤訊息也在這些輸出中。
    $out | Where-Object { $_ -notlike 'DATA=*' } | ForEach-Object { Write-Host $_ }
    Write-Host "等待 $([int]$clock.Elapsed.TotalSeconds) 秒"
    $line = $out | Where-Object { $_ -like 'DATA=*' }
    if (-not $line) { throw '沒有取得簽章。' }
    # 逗號避免位元組陣列被拆開。
    , [Security.Cryptography.SHA256]::HashData([Convert]::FromBase64String($line.Substring(5)))
}
switch ($Do) {
    'info' { Invoke-Hello -Do info }
    'lock' {
        if (Test-Path $Box) { throw '測試檔案已經存在。請先執行 delete。' }
        Invoke-Hello -Do create
        $challenge = [Security.Cryptography.RandomNumberGenerator]::GetBytes(32)
        $first = Get-LockKey $challenge; $second = Get-LockKey $challenge
        "兩次簽章相同：$([Convert]::ToHexString($first) -eq [Convert]::ToHexString($second))"
        $plain = [Security.Cryptography.RandomNumberGenerator]::GetBytes(24); $nonce = [Security.Cryptography.RandomNumberGenerator]::GetBytes(12)
        $cipher = [byte[]]::new(24); $tag = [byte[]]::new(16)
        $aes = [Security.Cryptography.AesGcm]::new($first, 16); $aes.Encrypt($nonce, $plain, $cipher, $tag)
        @{ challenge = [Convert]::ToBase64String($challenge); nonce = [Convert]::ToBase64String($nonce); cipher = [Convert]::ToBase64String($cipher); tag = [Convert]::ToBase64String($tag)
            check = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($plain)) } | ConvertTo-Json | Set-Content $Box
        '已加密測試文字。'
    }
    'unlock' {
        $b = Get-Content $Box -Raw | ConvertFrom-Json; $plain = [byte[]]::new(24)
        $aes = [Security.Cryptography.AesGcm]::new((Get-LockKey ([Convert]::FromBase64String($b.challenge))), 16)
        $aes.Decrypt([Convert]::FromBase64String($b.nonce), [Convert]::FromBase64String($b.cipher), [Convert]::FromBase64String($b.tag), $plain)
        "解密正確：$([Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($plain)) -eq $b.check)"
    }
    'delete' { Invoke-Hello -Do delete; if (Test-Path $Box) { Remove-Item $Box }; '已刪除測試檔案。' }
}
