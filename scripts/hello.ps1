# 操作 Windows Hello 的憑證（任務單 211）。
# 由 Windows PowerShell 5.1 執行，因為 PowerShell 7 不能直接使用 WinRT。
# 每個動作只輸出固定格式的行。例外的文字可能包含傳入的資料，所以不輸出。
param([ValidateSet('status', 'create', 'sign', 'delete')][string]$Do, [string]$Name, [string]$Challenge)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

if (-not $Do) { exit 1 }
$prefix = $Do.ToUpperInvariant()
# 不分大小寫的比對會接受少數 ASCII 以外的字元，所以使用 -cnotmatch。
if ($Name -cnotmatch '\A[A-Za-z0-9]{1,40}\z') { "$prefix=InvalidName"; exit 1 }

try {
    Add-Type -AssemblyName System.Runtime.WindowsRuntime
    [void][Windows.Security.Credentials.KeyCredentialManager, Windows.Security.Credentials, ContentType = WindowsRuntime]
    $asTask = [System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 }
    function Wait-Op($op, [type]$type) {
        $method = $asTask | Where-Object { $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' } | Select-Object -First 1
        $method.MakeGenericMethod($type).Invoke($null, @($op)).GetAwaiter().GetResult()
    }
    $manager = [Windows.Security.Credentials.KeyCredentialManager]
    $retrieval = [Windows.Security.Credentials.KeyCredentialRetrievalResult]

    switch ($Do) {
        'status' {
            "STATUS=$((Wait-Op ($manager::OpenAsync($Name)) $retrieval).Status)"
        }
        'create' {
            $option = [Windows.Security.Credentials.KeyCredentialCreationOption]::FailIfExists
            $status = (Wait-Op ($manager::RequestCreateAsync($Name, $option)) $retrieval).Status
            "CREATE=$status"
            if ($status -ne 'Success') { exit 1 }
        }
        'sign' {
            # CryptographicBuffer 傳回的物件在 PowerShell 5.1 中不能再傳給 WinRT，所以改用 .NET 的轉換方法。
            $buffers = [System.Runtime.InteropServices.WindowsRuntime.WindowsRuntimeBufferExtensions]
            $data = $buffers::AsBuffer([Convert]::FromBase64String($Challenge))
            $open = Wait-Op ($manager::OpenAsync($Name)) $retrieval
            if ($open.Status -ne 'Success') { "SIGN=$($open.Status)"; exit 1 }
            $signed = Wait-Op ($open.Credential.RequestSignAsync($data)) ([Windows.Security.Credentials.KeyCredentialOperationResult])
            if ($signed.Status -ne 'Success') { "SIGN=$($signed.Status)"; exit 1 }
            $toArray = $buffers.GetMethods() | Where-Object { $_.Name -eq 'ToArray' -and $_.GetParameters().Count -eq 1 }
            $text = [Convert]::ToBase64String($toArray.Invoke($null, [object[]]@($signed.Result.PSObject.BaseObject)))
            'SIGN=Success'
            "DATA=$text"
        }
        'delete' {
            $method = $asTask | Where-Object { $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncAction' } | Select-Object -First 1
            [void]$method.Invoke($null, @($manager::DeleteAsync($Name))).GetAwaiter().GetResult()
            'DELETE=Done'
        }
    }
    exit 0
}
catch {
    "$prefix=Error"
    exit 1
}
