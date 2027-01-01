#Requires -Version 7
# 簽署新版本的草稿並上傳到草稿（任務單 212、ADR-0021 第 9 節）。不會公開發布。
# Claude Code、OpenCode 和使用者都以相同的指令執行。
# 這個指令碼只接受 -TestedSha256。它是虛擬機測試過的安裝檔的 SHA-256。
param([string]$TestedSha256)

$ErrorActionPreference = 'Stop'

# 輸出被其他程式擷取時，PowerShell 以系統的字碼頁輸出，中文會變成亂碼，所以改用 UTF-8。
# 這段要在任何輸出之前執行，結束時還原。沒有重新導向時不改動終端機的設定。
$previousEncoding = $null
try {
    if ([Console]::IsOutputRedirected) {
        $current = [Console]::OutputEncoding
        [Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
        $previousEncoding = $current
    }
}
catch {
    # 無法設定時仍然繼續執行，只有文字的顯示受影響。
    $previousEncoding = $null
}

# 只連線到 github.com。這個設定在結束時還原。
$previousHost = $env:GH_HOST
$code = 1
try {
    if ($args.Count -ne 0) {
        throw '這個指令碼只接受 -TestedSha256 一個參數。'
    }
    $env:GH_HOST = 'github.com'

    Import-Module (Join-Path $PSScriptRoot 'update-key.psm1') -Force
    Import-Module (Join-Path $PSScriptRoot 'password-lock.psm1') -Force
    Import-Module (Join-Path $PSScriptRoot 'sign-release.psm1') -Force

    $keys = Read-UpdateKeys -Path (Join-Path (Split-Path -Parent $PSScriptRoot) 'crates\packager\update-keys.txt')

    # gh 的錯誤訊息直接顯示，不和標準輸出混在一起。
    $gh = {
        param([string[]]$Arguments)
        $PSNativeCommandUseErrorActionPreference = $false
        $output = & gh @Arguments
        [pscustomobject]@{ ExitCode = $LASTEXITCODE; Output = [string[]]@($output) }
    }

    # Windows Hello 的視窗不能加入自訂的文字，所以版本在這個視窗顯示。
    $confirm = {
        param([string]$Text)
        Add-Type -Namespace DewRelease -Name Native -MemberDefinition @'
[DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
public static extern int MessageBoxW(System.IntPtr window, string text, string caption, uint type);
'@
        # MB_YESNO、MB_DEFBUTTON2（預設是「否」）、MB_SETFOREGROUND 和 MB_TOPMOST。
        $flags = 0x4 -bor 0x100 -bor 0x10000 -bor 0x40000
        $answer = [DewRelease.Native]::MessageBoxW([IntPtr]::Zero, $Text, '簽署 Dew 更新', $flags)
        if ($answer -eq 0) {
            throw '無法顯示確認視窗。'
        }
        # 6 是「是」。
        $answer -eq 6
    }

    $getPassword = {
        $local = [Environment]::GetFolderPath('LocalApplicationData')
        if ([string]::IsNullOrWhiteSpace($local)) {
            throw '無法取得目前使用者的本機資料夾。'
        }
        Unprotect-SigningPassword -Path (Join-Path $local 'DewRelease\signing.json') -Sign {
            param([byte[]]$challenge)
            Invoke-HelloSign -Name 'DewUpdateSigning' -Challenge $challenge
        }
    }

    # 失敗時的例外由模組換成固定的文字。
    $getPem = { Get-Content -LiteralPath $env:DEW_UPDATE_KEY -Raw }

    $result = Invoke-SignRelease -TestedSha256 $TestedSha256 -Gh $gh -Confirm $confirm `
        -GetPassword $getPassword -GetPem $getPem -Keys $keys

    $code = $result.ExitCode
    if ($code -eq 0) {
        Write-Host "版本：$($result.Version)"
        Write-Host "金鑰編號：$($result.KeyId)"
        Write-Host $result.Message
    }
    else {
        Write-Host $result.Message -ForegroundColor Red
    }
}
catch {
    Write-Host $_.Exception.Message -ForegroundColor Red
    $code = 1
}
finally {
    $env:GH_HOST = $previousHost
    if ($null -ne $previousEncoding) {
        try {
            [Console]::OutputEncoding = $previousEncoding
        }
        catch {
            # 還原失敗不影響簽署的結果。
        }
    }
}
exit $code
