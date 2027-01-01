# 由 Windows PowerShell 5.1 執行，因為 PowerShell 7 不能直接使用 WinRT。
# 只處理實驗用的憑證，名稱固定是 DewExp28，不接受其他名稱。
param([ValidateSet('info', 'create', 'sign', 'delete')][string]$Do, [string]$Challenge)
$ErrorActionPreference = 'Stop'; $name = 'DewExp28'
Add-Type -AssemblyName System.Runtime.WindowsRuntime
[void][Windows.Security.Credentials.KeyCredentialManager, Windows.Security.Credentials, ContentType = WindowsRuntime]
$asTask = [System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 }
function Wait-Op($op, [type]$type) {
    $m = $asTask | Where-Object { $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' } | Select-Object -First 1
    $m.MakeGenericMethod($type).Invoke($null, @($op)).GetAwaiter().GetResult()
}
$manager = [Windows.Security.Credentials.KeyCredentialManager]; $result = [Windows.Security.Credentials.KeyCredentialRetrievalResult]
switch ($Do) {
    'info' {
        Add-Type 'using System.Text; using System.Runtime.InteropServices; public static class Pkg { [DllImport("kernel32.dll",CharSet=CharSet.Unicode)] public static extern int GetCurrentPackageFullName(ref int n, StringBuilder b); }'
        $n = 500; $b = New-Object Text.StringBuilder 500
        "PACKAGED=$([Pkg]::GetCurrentPackageFullName([ref]$n, $b) -eq 0)"
        "EXISTS=$((Wait-Op ($manager::OpenAsync($name)) $result).Status)"
    }
    'create' { "CREATE=$((Wait-Op ($manager::RequestCreateAsync($name, [Windows.Security.Credentials.KeyCredentialCreationOption]::FailIfExists)) $result).Status)" }
    'sign' {
        # CryptographicBuffer 傳回的物件在 PowerShell 5.1 中不能再傳給 WinRT，所以改用 .NET 的轉換方法。
        $buffers = [System.Runtime.InteropServices.WindowsRuntime.WindowsRuntimeBufferExtensions]
        $data = $buffers::AsBuffer([Convert]::FromBase64String($Challenge))
        $open = Wait-Op ($manager::OpenAsync($name)) $result
        if ($open.Status -ne 'Success') { "SIGN=Open$($open.Status)"; exit 1 }
        $signed = Wait-Op ($open.Credential.RequestSignAsync($data)) ([Windows.Security.Credentials.KeyCredentialOperationResult])
        "SIGN=$($signed.Status)"
        if ($signed.Status -eq 'Success') {
            $read = $buffers.GetMethods() | Where-Object { $_.Name -eq 'ToArray' -and $_.GetParameters().Count -eq 1 }
            "DATA=$([Convert]::ToBase64String($read.Invoke($null, [object[]]@($signed.Result.PSObject.BaseObject))))"
        }
    }
    'delete' {
        $m = $asTask | Where-Object { $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncAction' } | Select-Object -First 1
        $m.Invoke($null, @($manager::DeleteAsync($name))).GetAwaiter().GetResult(); 'DELETE=Done'
    }
}
