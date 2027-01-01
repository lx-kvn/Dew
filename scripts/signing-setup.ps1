#Requires -Version 7
# 設定簽署更新用的密碼（任務單 211）。由使用者在自己的終端機執行一次。
# Claude Code 和 OpenCode 不執行這個指令碼。
param([switch]$Reset)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
Import-Module (Join-Path $PSScriptRoot 'update-key.psm1') -Force
Import-Module (Join-Path $PSScriptRoot 'password-lock.psm1') -Force

$credential = 'DewUpdateSigning'

# 執行 hello.ps1 的 status、create 或 delete，傳回等號後面的狀態。
function Invoke-HelloAction([string]$Do) {
    $shell = Join-Path ([Environment]::SystemDirectory) 'WindowsPowerShell\v1.0\powershell.exe'
    $hello = Join-Path $PSScriptRoot 'hello.ps1'
    $output = & $shell -NoProfile -ExecutionPolicy Bypass -File $hello -Do $Do -Name $credential 2>&1
    $pattern = '\A' + $Do.ToUpperInvariant() + '=([A-Za-z]{1,40})\z'
    foreach ($line in [string[]]@($output)) {
        if ($line -cmatch $pattern) {
            return $Matches[1]
        }
    }
    return 'UnknownError'
}

function Remove-HelloCredential {
    if ((Invoke-HelloAction 'delete') -cne 'Done') {
        throw '無法刪除 Windows Hello 的憑證。'
    }
}

try {
    # 任何訊息都不可以顯示主要金鑰的位置。
    if ([string]::IsNullOrWhiteSpace($env:DEW_UPDATE_KEY)) {
        throw '沒有設定環境變數 DEW_UPDATE_KEY。'
    }
    if (-not (Test-Path -LiteralPath $env:DEW_UPDATE_KEY -PathType Leaf -ErrorAction SilentlyContinue)) {
        throw '環境變數 DEW_UPDATE_KEY 指向的檔案不存在。'
    }
    try {
        $pem = Get-Content -LiteralPath $env:DEW_UPDATE_KEY -Raw
    }
    catch {
        throw '無法讀取主要金鑰的檔案。'
    }

    $local = [Environment]::GetFolderPath('LocalApplicationData')
    if ([string]::IsNullOrWhiteSpace($local)) {
        throw '無法取得目前使用者的本機資料夾。'
    }
    $path = Join-Path $local 'DewRelease\signing.json'

    $fileExists = Test-Path -LiteralPath $path
    $status = Invoke-HelloAction 'status'
    if ($status -cne 'Success' -and $status -cne 'NotFound') {
        throw "無法查詢 Windows Hello 的憑證，狀態是 $status。"
    }
    $credentialExists = $status -ceq 'Success'

    if ($fileExists -or $credentialExists) {
        if (-not $Reset) {
            throw '已經有保存的密碼或憑證。要重新設定時，請加上 -Reset 執行。'
        }
        Write-Host '即將刪除保存的密碼和 Windows Hello 的憑證。'
        if ((Read-Host -Prompt '輸入 y 繼續') -cne 'y') {
            throw '已取消，沒有刪除任何東西。'
        }
        if ($fileExists) {
            # 只刪除一般的檔案，不刪除資料夾和重新導向點。
            $attributes = [System.IO.File]::GetAttributes($path)
            if (($attributes -band ([System.IO.FileAttributes]::Directory -bor [System.IO.FileAttributes]::ReparsePoint)) -ne 0) {
                throw '保存密碼的位置不是一般的檔案，沒有刪除任何東西。'
            }
            [System.IO.File]::Delete($path)
        }
        if ($credentialExists) {
            Remove-HelloCredential
        }
    }

    $password = Read-Host -Prompt '輸入私鑰的密碼' -AsSecureString
    try {
        $keys = Read-UpdateKeys -Path (Join-Path (Split-Path -Parent $PSScriptRoot) 'crates\packager\update-keys.txt')
        $main = @($keys) | Where-Object { $_.Use -ceq 'main' }
        if ($null -eq $main) {
            throw 'crates/packager/update-keys.txt 沒有主要金鑰的公鑰。'
        }
        $null = Test-UpdateKey -Pem $pem -Password $password -Public $main.Public
        $pem = $null

        $status = Invoke-HelloAction 'create'
        if ($status -ceq 'UserCanceled') {
            throw '已取消 Windows Hello 的確認。'
        }
        if ($status -cne 'Success') {
            throw "無法建立 Windows Hello 的憑證，狀態是 $status。"
        }

        # 從這裡開始，失敗或中斷時刪除這次建立的憑證。
        $done = $false
        try {
            Protect-SigningPassword -Password $password -Path $path -Sign {
                param([byte[]]$challenge)
                Invoke-HelloSign -Name $credential -Challenge $challenge
            }
            $done = $true
        }
        finally {
            if (-not $done) {
                try {
                    Remove-HelloCredential
                }
                catch {
                    Write-Host '無法刪除這次建立的憑證。請加上 -Reset 重新執行。' -ForegroundColor Red
                }
            }
        }
    }
    finally {
        $password.Dispose()
        $pem = $null
    }

    '已設定完成。之後簽署更新時，以 Windows Hello 確認即可。'
    exit 0
}
catch {
    Write-Host $_.Exception.Message -ForegroundColor Red
    exit 1
}
