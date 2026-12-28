#Requires -Version 7
# 產生測試金鑰，以加密的 PKCS#8 PEM 保存再讀回，簽署 update.json，並以 CNG 驗證。
# 金鑰和密碼只供測試使用，每次執行都重新產生。
param([Parameter(Mandatory)][string]$Out, [Parameter(Mandatory)][string]$Exe, [string]$Setup, [string]$Version = '1.1.0')
$ErrorActionPreference = 'Stop'
$null = [IO.Directory]::CreateDirectory($Out)
$Out = (Resolve-Path -LiteralPath $Out).ProviderPath
$password = [Convert]::ToHexString([Security.Cryptography.RandomNumberGenerator]::GetBytes(16)).ToCharArray()
$curve = [Security.Cryptography.ECCurve+NamedCurves]::nistP256
$sha = [Security.Cryptography.HashAlgorithmName]::SHA256
$pbe = [Security.Cryptography.PbeParameters]::new('Aes256Cbc', $sha, 600000)

$new = [Security.Cryptography.ECDsa]::Create($curve)
[IO.File]::WriteAllText("$Out\test.pem", $new.ExportEncryptedPkcs8PrivateKeyPem($password, $pbe))
"PEM 開頭：$((Get-Content "$Out\test.pem")[0])"
$q = $new.ExportParameters($false).Q
[IO.File]::WriteAllText("$Out\public.txt", [Convert]::ToBase64String([byte[]]($q.X + $q.Y)))

$key = [Security.Cryptography.ECDsa]::Create()
try { $key.ImportFromEncryptedPem([IO.File]::ReadAllText("$Out\test.pem"), 'wrong'.ToCharArray()); '錯誤的密碼：沒有失敗' }
catch { "錯誤的密碼：$($_.Exception.InnerException.GetType().Name)" }
$watch = [Diagnostics.Stopwatch]::StartNew()
$key.ImportFromEncryptedPem([IO.File]::ReadAllText("$Out\test.pem"), $password)
"解鎖：$($watch.ElapsedMilliseconds) ms"

$hash = if ($Setup) { (Get-FileHash -LiteralPath $Setup).Hash.ToLowerInvariant() } else { '0' * 64 }
$size = if ($Setup) { (Get-Item -LiteralPath $Setup).Length } else { 0 }
$json = [ordered]@{ format = 1; product = 'test.dew.update'; version = $Version; file = "Dew-$Version-setup.exe"; size = $size; sha256 = $hash } | ConvertTo-Json
$bytes = [Text.Encoding]::UTF8.GetBytes($json)
[IO.File]::WriteAllBytes("$Out\update.json", $bytes)
$sig = $key.SignData($bytes, $sha)
[IO.File]::WriteAllText("$Out\update.json.sig", [Convert]::ToBase64String($sig))
$der = $key.SignData($bytes, $sha, [Security.Cryptography.DSASignatureFormat]::Rfc3279DerSequence)
[IO.File]::WriteAllText("$Out\der.sig", [Convert]::ToBase64String($der))
"簽章長度：預設 $($sig.Length)，DER $($der.Length)"

$bad = $bytes.Clone(); $bad[20] = $bad[20] -bxor 1; [IO.File]::WriteAllBytes("$Out\bad.json", $bad)
$other = [Security.Cryptography.ECDsa]::Create($curve).ExportParameters($false).Q
[IO.File]::WriteAllText("$Out\other.txt", [Convert]::ToBase64String([byte[]]($other.X + $other.Y)))
[IO.File]::WriteAllText("$Out\short.sig", [Convert]::ToBase64String($sig[0..62]))
[IO.File]::WriteAllText("$Out\zero.sig", [Convert]::ToBase64String([byte[]]::new(64)))
[IO.File]::WriteAllText("$Out\zero.txt", [Convert]::ToBase64String([byte[]]::new(64)))
function V($name, $p, $j, $s) { "${name}：$(& $Exe verify "$Out\$p" "$Out\$j" "$Out\$s")" }
V '正確' public.txt update.json update.json.sig
V '內容改了一個位元' public.txt bad.json update.json.sig
V '其他公鑰' other.txt update.json update.json.sig
V 'DER 格式' public.txt update.json der.sig
V '簽章太短' public.txt update.json short.sig
V '簽章全部是 0' public.txt update.json zero.sig
V '公鑰全部是 0' zero.txt update.json update.json.sig
Remove-Item -LiteralPath "$Out\test.pem"
# 連續簽署 200 次，確認長度固定，不會因為 r 或 s 開頭是 0 而縮短。
$lengths = 1..200 | ForEach-Object { $key.SignData([byte[]]($_, 1), $sha).Length } | Sort-Object -Unique
"200 次簽章的長度：$($lengths -join ',')"
