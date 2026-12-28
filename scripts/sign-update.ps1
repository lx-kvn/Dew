#Requires -Version 7
# 以私鑰簽署更新用的 update.json 和 update.json.sig（任務單 172）。
# 這個指令碼不接受密碼參數，也不上傳任何檔案。
param(
    [string]$Version,
    [string]$Setup,
    [string]$Key,
    [string]$Out
)

$ErrorActionPreference = 'Stop'
Import-Module (Join-Path $PSScriptRoot 'update-key.psm1') -Force

try {
    if ([string]::IsNullOrWhiteSpace($Version) -or
        [string]::IsNullOrWhiteSpace($Setup) -or
        [string]::IsNullOrWhiteSpace($Key) -or
        [string]::IsNullOrWhiteSpace($Out)) {
        throw '請指定 -Version、-Setup、-Key 和 -Out。'
    }

    $repo = Split-Path -Parent $PSScriptRoot
    $keysPath = Join-Path $repo 'crates\packager\update-keys.txt'
    $keys = Read-UpdateKeys -Path $keysPath
    if (@($keys).Count -eq 0) {
        throw 'crates/packager/update-keys.txt 沒有任何公鑰，無法簽署。'
    }

    $keyPath = [System.IO.Path]::GetFullPath(
        $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Key)
    )
    if (-not [System.IO.File]::Exists($keyPath)) {
        throw '找不到私鑰檔案。'
    }
    $pem = [System.IO.File]::ReadAllText($keyPath)

    $password = Read-Host -Prompt '輸入私鑰的密碼' -AsSecureString
    try {
        $result = Write-UpdateSignature -Out $Out -Version $Version -Setup $Setup -Pem $pem -Password $password -Keys $keys
    }
    finally {
        $password.Dispose()
        $pem = $null
    }

    "update.json：$($result.Manifest)"
    "update.json.sig：$($result.Signature)"
    "金鑰編號：$($result.Id)"
    exit 0
}
catch {
    Write-Host $_.Exception.Message -ForegroundColor Red
    exit 1
}
