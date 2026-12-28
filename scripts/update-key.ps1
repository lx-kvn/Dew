#Requires -Version 7
# 產生更新簽章用的金鑰，以及確認每一份備份（任務單 172）。
# 這個指令碼不接受密碼參數，也不從環境變數讀取密碼。密碼一律在終端機輸入。
param(
    [Parameter(Position = 0)][string]$Action,
    [string]$Path,
    [string]$Public,
    [switch]$Clipboard
)

$ErrorActionPreference = 'Stop'
Import-Module (Join-Path $PSScriptRoot 'update-key.psm1') -Force

function ConvertTo-PlainChars([securestring]$Value) {
    $length = $Value.Length
    $ptr = [System.Runtime.InteropServices.Marshal]::SecureStringToCoTaskMemUnicode($Value)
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

function Clear-TextClipboard {
    if (-not ('DewUpdateKeyClipboard' -as [type])) {
        Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;

public static class DewUpdateKeyClipboard {
    [DllImport("user32.dll", SetLastError = true)]
    private static extern bool OpenClipboard(IntPtr hWndNewOwner);

    [DllImport("user32.dll", SetLastError = true)]
    private static extern bool EmptyClipboard();

    [DllImport("user32.dll", SetLastError = true)]
    private static extern bool CloseClipboard();

    public static void Clear() {
        if (!OpenClipboard(IntPtr.Zero)) {
            throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
        }
        try {
            if (!EmptyClipboard()) {
                throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
            }
        }
        finally {
            CloseClipboard();
        }
    }
}
'@
    }
    [DewUpdateKeyClipboard]::Clear()
}

try {
    if ($Action -cne 'new' -and $Action -cne 'check') {
        throw '請指定動作 new 或 check。'
    }

    if ($Action -ceq 'new') {
        if ([string]::IsNullOrWhiteSpace($Path) -or $Clipboard -or -not [string]::IsNullOrWhiteSpace($Public)) {
            throw 'new 需要使用 -Path 指定金鑰檔案。'
        }
        $first = Read-Host -Prompt '輸入金鑰的密碼（至少 12 個字元）' -AsSecureString
        $second = Read-Host -Prompt '再次輸入金鑰的密碼' -AsSecureString
        $a = ConvertTo-PlainChars $first
        $b = ConvertTo-PlainChars $second
        try {
            $same = $a.Length -eq $b.Length
            if ($same) {
                for ($i = 0; $i -lt $a.Length; $i++) {
                    if ($a[$i] -cne $b[$i]) {
                        $same = $false
                        break
                    }
                }
            }
        }
        finally {
            [System.Array]::Clear($a, 0, $a.Length)
            [System.Array]::Clear($b, 0, $b.Length)
        }
        if (-not $same) {
            throw '兩次輸入的密碼不同。'
        }
        $result = New-UpdateKey -Path $Path -Password $first
        $first.Dispose()
        $second.Dispose()
        "編號：$($result.Id)"
        "公鑰：$($result.Public)"
        '這個金鑰檔案還沒有備份。請依照備份規則保存，並用 check 確認每一份備份。'
        exit 0
    }

    if ([string]::IsNullOrWhiteSpace($Public)) {
        throw 'check 需要使用 -Public 指定公鑰。'
    }
    $hasPath = -not [string]::IsNullOrWhiteSpace($Path)
    if ($hasPath -eq $Clipboard.IsPresent) {
        throw 'check 的 -Path 和 -Clipboard 必須剛好指定一個。'
    }
    $null = Get-KeyId $Public

    if ($Clipboard.IsPresent) {
        try {
            $pem = Get-Clipboard -Raw -ErrorAction Stop
        }
        finally {
            Clear-TextClipboard
        }
        if ([string]::IsNullOrWhiteSpace($pem)) {
            throw '剪貼簿裡沒有 PEM 文字。'
        }
    }
    else {
        $full = [System.IO.Path]::GetFullPath(
            $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Path)
        )
        if (-not [System.IO.File]::Exists($full)) {
            throw '找不到金鑰檔案。'
        }
        $pem = [System.IO.File]::ReadAllText($full)
    }

    $password = Read-Host -Prompt '輸入這份備份的密碼' -AsSecureString
    try {
        $id = Test-UpdateKey -Pem $pem -Password $password -Public $Public
    }
    finally {
        $password.Dispose()
        $pem = $null
    }
    '這份備份可以使用。'
    "編號：$id"
    exit 0
}
catch {
    Write-Host $_.Exception.Message -ForegroundColor Red
    exit 1
}
