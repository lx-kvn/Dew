#Requires -Version 7
# 測試 scripts/password-lock.psm1 和 scripts/hello.ps1（任務單 211）。
# 以假的簽章代替 Windows Hello，所以不顯示視窗。不讀取任何私鑰。
$ErrorActionPreference = 'Stop'
Import-Module (Join-Path $PSScriptRoot 'password-lock.psm1') -Force

$tempRoot = Join-Path ([System.IO.Path]::GetTempPath()) ('dew-password-lock-tests-' + [Guid]::NewGuid().ToString('N'))
$null = [System.IO.Directory]::CreateDirectory($tempRoot)
$script:failed = 0
$script:total = 0

$unreadable = '無法讀取保存的密碼。請重新設定簽署的密碼。'
$script:signKey = [System.Security.Cryptography.RandomNumberGenerator]::GetBytes(32)
$script:signCalls = 0
$sign = {
    param([byte[]]$challenge)
    $script:signCalls++
    , [System.Security.Cryptography.HMACSHA512]::HashData($script:signKey, $challenge)
}
$passwordText = '密碼 P@ss"w0rd''$`\%&! 🔑 ' + [Guid]::NewGuid().ToString('N')

function ConvertTo-Secure([string]$Text) {
    $secure = [System.Security.SecureString]::new()
    foreach ($c in $Text.ToCharArray()) {
        $secure.AppendChar($c)
    }
    $secure.MakeReadOnly()
    return $secure
}

function ConvertFrom-Secure([securestring]$Secure) {
    return [System.Net.NetworkCredential]::new('', $Secure).Password
}

function Assert-True($Condition, [string]$Message) {
    if (-not $Condition) {
        throw $Message
    }
}

# 確認動作失敗、例外的文字相符，而且不包含密碼。
function Assert-Fails([scriptblock]$Action, [string]$Message) {
    try {
        $null = & $Action
    }
    catch {
        Assert-True (-not $_.ToString().Contains($passwordText)) '例外的文字包含密碼。'
        Assert-True (-not $_.Exception.ToString().Contains($passwordText)) '例外的內容包含密碼。'
        if ($Message) {
            Assert-True ($_.Exception.Message -ceq $Message) "例外的文字不符（實際：$($_.Exception.Message)）。"
        }
        return
    }
    throw '預期會失敗，但是成功了。'
}

function New-Box {
    $path = Join-Path $tempRoot ([Guid]::NewGuid().ToString('N') + '.json')
    Protect-SigningPassword -Password (ConvertTo-Secure $passwordText) -Path $path -Sign $sign
    return $path
}

function Read-Box([string]$Path) {
    return [System.IO.File]::ReadAllText($Path) | ConvertFrom-Json -AsHashtable
}

function Write-Text([string]$Path, [string]$Text) {
    [System.IO.File]::WriteAllText($Path, $Text, [System.Text.UTF8Encoding]::new($false))
}

# 修改保存的檔案之後，確認解密失敗。
function Assert-BoxRejected([scriptblock]$Change) {
    $path = New-Box
    $box = Read-Box $path
    & $Change $box
    Write-Text $path ($box | ConvertTo-Json -Compress)
    Assert-Fails { Unprotect-SigningPassword -Path $path -Sign $sign } $unreadable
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
    Test-Case '加密之後可以解密，內容和原本的密碼相同' {
        $script:signCalls = 0
        $path = Join-Path $tempRoot 'new-folder/signing.json'
        Protect-SigningPassword -Password (ConvertTo-Secure $passwordText) -Path $path -Sign $sign
        Assert-True ($script:signCalls -eq 2) '加密時必須簽章兩次。'
        $result = Unprotect-SigningPassword -Path $path -Sign $sign
        Assert-True ($script:signCalls -eq 3) '解密時必須簽章一次。'
        Assert-True ($result -is [securestring] -and $result.IsReadOnly()) '傳回值必須是唯讀的 securestring。'
        Assert-True ((ConvertFrom-Secure $result) -ceq $passwordText) '解密的內容不同。'

        $text = [System.IO.File]::ReadAllText($path)
        Assert-True (-not $text.Contains($passwordText)) '檔案包含密碼。'
        $box = Read-Box $path
        Assert-True ((($box.Keys | Sort-Object) -join ',') -ceq 'challenge,cipher,format,name,nonce,tag') '檔案的欄位不符。'
        Assert-True ($box.format -eq 1 -and $box.name -ceq 'DewUpdateSigning') '格式版本或名稱不符。'
    }

    Test-Case '兩次簽章不同時失敗，而且沒有留下檔案' {
        $path = Join-Path $tempRoot 'unstable.json'
        Assert-Fails {
            Protect-SigningPassword -Password (ConvertTo-Secure $passwordText) -Path $path -Sign {
                , [System.Security.Cryptography.RandomNumberGenerator]::GetBytes(64)
            }
        } '兩次簽章的結果不同，無法以 Windows Hello 保護密碼。'
        Assert-True (-not (Test-Path -LiteralPath $path)) '留下了檔案。'
    }

    Test-Case '簽章失敗或沒有傳回資料時，沒有留下檔案' {
        $path = Join-Path $tempRoot 'canceled.json'
        Assert-Fails {
            Protect-SigningPassword -Password (ConvertTo-Secure $passwordText) -Path $path -Sign { throw '已取消 Windows Hello 的確認。' }
        } '已取消 Windows Hello 的確認。'
        Assert-Fails {
            Protect-SigningPassword -Password (ConvertTo-Secure $passwordText) -Path $path -Sign { }
        } 'Windows Hello 無法完成確認，狀態是 UnknownError。'
        Assert-True (-not (Test-Path -LiteralPath $path)) '留下了檔案。'
    }

    Test-Case '簽章和加密時不同，解密失敗' {
        $path = New-Box
        Assert-Fails {
            Unprotect-SigningPassword -Path $path -Sign { , [System.Security.Cryptography.RandomNumberGenerator]::GetBytes(64) }
        } $unreadable
    }

    foreach ($field in 'name', 'challenge', 'nonce', 'cipher', 'tag') {
        Test-Case "修改 $field 之後解密失敗" {
            Assert-BoxRejected {
                param($box)
                if ($field -ceq 'name') {
                    $box.name = 'DewUpdateSigninh'
                }
                else {
                    $bytes = [Convert]::FromBase64String($box[$field])
                    $bytes[0] = $bytes[0] -bxor 1
                    $box[$field] = [Convert]::ToBase64String($bytes)
                }
            }
        }
    }

    Test-Case '缺少欄位、多出欄位、型別或長度錯誤時失敗' {
        foreach ($field in 'format', 'name', 'challenge', 'nonce', 'cipher', 'tag') {
            Assert-BoxRejected { param($box) $box.Remove($field) }
        }
        Assert-BoxRejected { param($box) $box['extra'] = 'x' }
        Assert-BoxRejected { param($box) $box.format = 2 }
        Assert-BoxRejected { param($box) $box.format = '1' }
        Assert-BoxRejected { param($box) $box.tag = 5 }
        foreach ($field in 'challenge', 'nonce', 'tag') {
            Assert-BoxRejected { param($box) $box[$field] = [Convert]::ToBase64String([byte[]]::new(8)) }
        }
        Assert-BoxRejected { param($box) $box.cipher = '' }
        Assert-BoxRejected { param($box) $box.cipher = [Convert]::ToBase64String([byte[]]::new(3073)) }
        Assert-BoxRejected { param($box) $box.cipher = '不是 Base64' }
    }

    Test-Case '欄位重複、不是 JSON、超過 16 KB 時失敗，而且不要求簽章' {
        $path = New-Box
        $valid = [System.IO.File]::ReadAllText($path)
        $cases = @(
            $valid.Replace('"format":1', '"format":1,"format":1'),
            'not json',
            '[]',
            '',
            ($valid + (' ' * 16KB))
        )
        $script:signCalls = 0
        foreach ($case in $cases) {
            Write-Text $path $case
            Assert-Fails { Unprotect-SigningPassword -Path $path -Sign $sign } $unreadable
        }
        Assert-True ($script:signCalls -eq 0) '格式不正確時不應該要求簽章。'
    }

    Test-Case '檔案已經存在時失敗，原本的內容不變' {
        $path = Join-Path $tempRoot 'exists.json'
        Write-Text $path 'existing'
        Assert-Fails {
            Protect-SigningPassword -Password (ConvertTo-Secure $passwordText) -Path $path -Sign $sign
        } '保存密碼的檔案已經存在，不會覆蓋。'
        Assert-True ([System.IO.File]::ReadAllText($path) -ceq 'existing') '原本的內容改變了。'
    }

    Test-Case '檔案不存在時顯示設定的方式' {
        Assert-Fails {
            Unprotect-SigningPassword -Path (Join-Path $tempRoot 'missing.json') -Sign $sign
        } '還沒有設定簽署的密碼。請在自己的終端機執行 scripts/signing-setup.ps1。'
    }

    Test-Case 'hello.ps1 的狀態轉換成指定的文字' {
        $module = Get-Module password-lock
        $cases = @{
            'NotFound'             = '找不到 Windows Hello 的憑證。請重新設定簽署的密碼。'
            'UserCanceled'         = '已取消 Windows Hello 的確認。'
            'SecurityDeviceLocked' = 'Windows Hello 無法完成確認，狀態是 SecurityDeviceLocked。'
        }
        foreach ($status in $cases.Keys) {
            Assert-Fails { & $module { param($s) ConvertFrom-HelloSignOutput -Lines "SIGN=$s" -ExitCode 1 } $status } $cases[$status]
        }
        Assert-Fails {
            & $module { ConvertFrom-HelloSignOutput -Lines 'SIGN=Success' -ExitCode 0 }
        } 'Windows Hello 無法完成確認，狀態是 UnknownError。'
        $bytes = & $module { ConvertFrom-HelloSignOutput -Lines 'SIGN=Success', 'DATA=AQID' -ExitCode 0 }
        Assert-True ($bytes -is [byte[]] -and ($bytes -join ',') -ceq '1,2,3') '傳回的位元組不符。'
    }

    Test-Case 'hello.ps1 拒絕不合法的 Name' {
        $shell = Join-Path ([Environment]::SystemDirectory) 'WindowsPowerShell\v1.0\powershell.exe'
        $hello = Join-Path $PSScriptRoot 'hello.ps1'
        $head = [System.IO.File]::ReadAllBytes($hello)[0..2]
        Assert-True (($head -join ',') -ceq '239,187,191') 'hello.ps1 沒有 UTF-8 BOM。'
        # 只使用 status。即使檢查失效，這個動作也不會顯示視窗或改動憑證。
        foreach ($name in 'a b', 'a"b', "a'b", ('a' * 41)) {
            $output = @(& $shell -NoProfile -ExecutionPolicy Bypass -File $hello -Do status -Name $name 2>&1)
            Assert-True ($LASTEXITCODE -eq 1) '結束代碼必須是 1。'
            Assert-True (($output -join "`n") -ceq 'STATUS=InvalidName') "輸出不符（實際：$($output -join ' ')）。"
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
