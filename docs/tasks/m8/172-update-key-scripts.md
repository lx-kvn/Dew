# 172：產生金鑰、確認備份和簽署更新的指令碼

- 狀態：完成（commit `feat: 新增產生更新金鑰和簽署更新的指令碼`）
- 危險區：否。指令碼不刪除既有的檔案，但是會處理私鑰，所以由 Opus 逐行審查
- 建議模型：DeepSeek，沒有回應時使用 Sonnet
- 審查：Opus 逐行審查，並確認密碼和私鑰不會出現在輸出、參數和暫存檔
- 依賴：無
- 相關：ADR-0021 第 2、3、4 節、實驗 21、[Issue 6](https://github.com/lx-kvn/Dew/issues/6)

## 要做什麼

新增 PowerShell 7 的指令碼，讓使用者在自己的終端機產生金鑰、確認每一份備份，以及簽署更新。這張單只使用測試時臨時產生的金鑰，不產生正式的金鑰，也不修改 Rust 的程式。

金鑰是 ECDSA P-256。私鑰以加密的 PKCS#8 PEM 保存。公鑰是 X 和 Y 各 32 個位元組接在一起，共 64 個位元組，以 Base64 表示。簽章使用 SHA-256，格式是 r 和 s 各 32 個位元組，也就是 `SignData` 的預設格式。寫法參考 `experiments/21-install-update/sign-test.ps1`。

## 要改的檔案

- 新增 `scripts/update-key.psm1`，放全部的函式
- 新增 `scripts/update-key.ps1`，產生金鑰和確認備份
- 新增 `scripts/sign-update.ps1`，簽署更新
- 新增 `scripts/update-key-tests.ps1`，測試
- 新增 `crates/packager/update-keys.txt`，放正式的公鑰。這張單只寫入注釋，沒有任何金鑰
- `.github/workflows/ci.yml` 和 `.github/workflows/release.yml` 的 `test` 工作，在 `licenses.ps1` 之後加上 `- run: pwsh -File scripts/update-key-tests.ps1`

## 1. `crates/packager/update-keys.txt`

編碼是 UTF-8，沒有 BOM，以 LF 換行。空白行和 `#` 開頭的行是注釋。其他每一行是 `<用途> <編號> <公鑰的 Base64>`，以一個空格分隔。

- 用途只能是 `main` 或 `backup`，每一種最多一行。
- 編號是 64 個位元組的公鑰計算 SHA-256 之後，前 8 個位元組的小寫十六進位，共 16 個字元。
- 檔案開頭以注釋說明格式、對應的 ADR，以及公鑰在備份全部確認之後才能加入。

## 2. `update-key.psm1`

只匯出下列函式。密碼的型別一律是 `[securestring]`，任何函式都不接受字串型別的密碼。

| 函式 | 行為 |
|---|---|
| `Get-PublicKeyText($Key)` | 傳回 `ECDsa` 公鑰的 Base64 |
| `Get-KeyId($PublicText)` | 傳回編號。Base64 解碼之後不是 64 個位元組時擲出例外 |
| `New-UpdateKey($Path, [securestring]$Password)` | 產生金鑰並寫入檔案，傳回 `Id` 和 `Public` |
| `Open-UpdateKey($Pem, [securestring]$Password)` | 從 PEM 的文字取得 `ECDsa`。呼叫的人負責 `Dispose` |
| `Test-UpdateKey($Pem, [securestring]$Password, $Public)` | 解鎖、簽署 32 個隨機位元組，並以 `$Public` 建立的另一個 `ECDsa` 驗證。全部通過時傳回編號，否則擲出例外 |
| `Read-UpdateKeys($Path)` | 讀取 `update-keys.txt`，傳回含有 `Use`、`Id` 和 `Public` 的物件。格式不符、編號和公鑰不一致、用途重複或公鑰重複時擲出例外 |
| `New-UpdateManifest($Version, $Setup)` | 傳回 `update.json` 的位元組 |
| `Write-UpdateSignature($Out, $Version, $Setup, $Pem, [securestring]$Password, $Keys)` | 建立並驗證 `update.json` 和 `update.json.sig` |

細節如下。

- PBE 參數是 AES-256-CBC、SHA-256 和 600000 次。
- `New-UpdateKey` 以 `FileMode.CreateNew` 建立檔案，檔案已經存在時失敗，不能覆蓋。寫入之後從磁碟重新讀取，並以 `Test-UpdateKey` 確認。確認失敗時保留檔案並擲出例外，文字要說明不要使用這個檔案。
- `New-UpdateKey` 拒絕把檔案放在 repo 裡面。以完整路徑比較，不分大小寫。上層資料夾不存在時擲出例外，不自動建立。
- 密碼少於 12 個字元時，`New-UpdateKey` 擲出例外。`Open-UpdateKey` 不檢查長度。
- PEM 的標籤不是 `ENCRYPTED PRIVATE KEY` 時，`Open-UpdateKey` 擲出例外，說明只接受加密的私鑰。密碼錯誤時擲出「無法解鎖金鑰。請確認密碼和檔案。」，不包含內部的例外內容。曲線不是 P-256 時也擲出例外。
- 密碼轉成字元陣列使用之後，以 `[Array]::Clear` 清除陣列。
- 所有例外的文字都不可以包含 PEM 的內容和密碼。

`New-UpdateManifest` 的規則如下。

- `$Version` 必須符合 `^[0-9]{1,6}\.[0-9]{1,6}\.[0-9]{1,6}(-[A-Za-z0-9.]{1,20})?$`，比對時區分大小寫。
- `$Setup` 的檔名必須是 `Dew-<版本>-setup.exe`，而且是一般的檔案，大小在 1 個位元組到 64 MB 之間。
- 輸出是壓縮成一行的 JSON，結尾加上一個 LF，編碼是沒有 BOM 的 UTF-8。欄位的順序固定如下。

```json
{"format":1,"product":"io.github.lx-kvn.dew","version":"0.3.0","file":"Dew-0.3.0-setup.exe","size":2716696,"sha256":"<64 個小寫十六進位字元>"}
```

`Write-UpdateSignature` 依照下列順序執行。

1. `$Out` 不存在時建立。`update.json` 或 `update.json.sig` 已經存在時擲出例外，不覆蓋。
2. 解鎖私鑰，並計算它的公鑰編號。編號不在 `$Keys` 裡時擲出例外，說明 Dew 沒有內嵌這把金鑰。
3. 簽署 `update.json` 的全部位元組，再以 `$Keys` 中的公鑰驗證，不使用私鑰物件驗證。
4. 以 `FileMode.CreateNew` 寫入兩個檔案。`update.json.sig` 的內容是 `<編號> <簽章的 Base64>` 加上一個 LF，編碼是 ASCII。
5. 從磁碟重新讀取兩個檔案並再驗證一次，同時重新計算安裝檔的大小和 SHA-256，確認和 `update.json` 相同。

## 3. `update-key.ps1`

第一個參數是動作。

- `new -Path <檔案>`：以 `Read-Host -AsSecureString` 輸入兩次密碼，兩次不同時停止。完成後顯示編號和公鑰，並提醒使用者這個檔案還沒有備份。
- `check -Public <Base64> -Path <檔案>`：輸入密碼並確認這份備份。
- `check -Public <Base64> -Clipboard`：從剪貼簿讀取 PEM，用來確認密碼管理器中的那一份，不建立任何檔案。讀取之後立即清除剪貼簿，清除之後才要求輸入密碼。
- `check` 成功時顯示「這份備份可以使用。」和編號。失敗時顯示原因，並以結束代碼 1 結束。
- `-Path` 和 `-Clipboard` 必須剛好有一個。沒有 `-Public` 時停止，不可以改為只確認能不能解鎖。

所有的動作都不接受密碼參數，也不從環境變數讀取密碼。

## 4. `sign-update.ps1`

`sign-update.ps1 -Version <版本> -Setup <安裝檔> -Key <私鑰檔案> -Out <資料夾>`

讀取 `crates/packager/update-keys.txt`，沒有任何公鑰時停止。輸入密碼之後呼叫 `Write-UpdateSignature`，最後顯示兩個檔案的路徑和使用的金鑰編號。這張單不上傳任何檔案。

## 5. 測試

`update-key-tests.ps1` 在 `[IO.Path]::GetTempPath()` 底下建立名稱含有 GUID 的資料夾，結束時在 `finally` 只刪除這個資料夾。不使用 Pester，也不安裝任何模組。每一項顯示名稱和結果，任何一項失敗時以結束代碼 1 結束。

- 產生、讀回並簽署成功。檔案的第一行是 `-----BEGIN ENCRYPTED PRIVATE KEY-----`，公鑰是 64 個位元組，編號是 16 個小寫十六進位字元。
- 檔案已經存在時失敗，原本的內容不變。
- 位置在 repo 裡面時失敗，而且沒有建立檔案。路徑使用大小寫不同的寫法，以及包含 `..` 的寫法，結果都相同。
- 密碼有 11 個字元時失敗，而且沒有建立檔案。
- 密碼錯誤、PEM 被截斷、沒有加密的 PEM、P-384 的加密 PEM 和另一把金鑰的公鑰，`Test-UpdateKey` 都失敗。例外的文字不包含密碼，也不包含 PEM 第二行的內容。
- `Read-UpdateKeys`：正常的兩行、只有注釋、編號不正確、用途重複、公鑰重複、不認得的用途、多一個欄位和不正確的 Base64。
- `New-UpdateManifest`：位元組和預期的字串完全相同。`0.3`、`v0.3.0`、`0.3.0/../x`、檔名不符和空的檔案都失敗。
- `Write-UpdateSignature`：成功、使用備用金鑰成功、金鑰不在清單時失敗且沒有寫入檔案、輸出已經存在時失敗且內容不變。
- 簽署之後改變 `update.json` 的一個位元，以公鑰驗證會失敗。
- `update-key.ps1` 和 `sign-update.ps1` 沒有名稱包含 `Password` 的參數。以 `Get-Command` 讀取參數清單確認。
- repo 中的 `crates/packager/update-keys.txt` 可以由 `Read-UpdateKeys` 讀取。

測試的密碼在執行時隨機產生。

## 要跑的指令

- `pwsh -NoProfile -File scripts/update-key-tests.ps1`

## 不要做的事

- 不要 commit，不要修改 `docs/`。
- 不要在電腦上尋找或讀取既有的 `.pem` 和 `.key` 檔案。
- 不要把測試用的私鑰放進 repo。
- 不要新增把私鑰匯出成沒有加密格式的功能。測試需要沒有加密的 PEM 時，在測試中直接呼叫 .NET 產生。
- 單子沒有寫到、需要自行判斷的地方，在回報中逐項列出。

## 審查結果

- 由 DeepSeek 實作，Opus 逐行審查。密碼和私鑰沒有出現在參數、輸出和暫存檔中。
- 審查之後要求寫入檔案時清空磁碟的快取，避免重新讀取隨身碟時只讀到記憶體中的內容。
- 使用者的操作步驟寫在 `docs/update-keys.md`。
