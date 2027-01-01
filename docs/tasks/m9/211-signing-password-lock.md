# 211：以 Windows Hello 保護主要金鑰的密碼

- 狀態：完成（commit 標題「以 Windows Hello 保護簽署更新的密碼」）。使用者在 2027-01-02 完成設定，通過 Windows Hello 之後可以解密
- 危險區：否
- 建議模型：Sonnet
- 審查：Opus 逐行審查
- 依賴：無
- 相關：ADR-0021 第 3 節和第 9 節、實驗 28

## 要做什麼

新增一個模組，把主要金鑰的密碼加密保存在使用者的電腦上。只有使用者通過 Windows Hello 的確認之後才能解密。另外新增設定用的指令碼，由使用者自己執行一次。

實驗 28 的 `hello.ps1` 和 `test.ps1` 已經確認做法可行，可以參考。

## 要改的檔案

- 新增 `scripts/hello.ps1`，由 Windows PowerShell 5.1 執行，檔案開頭要有 UTF-8 BOM。
- 新增 `scripts/password-lock.psm1`，由 PowerShell 7 使用。
- 新增 `scripts/signing-setup.ps1`。
- 新增 `scripts/password-lock-tests.ps1`。
- 修改 `.github/workflows/ci.yml` 和 `release.yml`，在 `update-key-tests.ps1` 的下一行執行新的測試。
- 修改 `docs/update-keys.md`，加入設定的方式。

## 固定的名稱

- 憑證的名稱是 `DewUpdateSigning`。
- 加密的檔案是 `%LOCALAPPDATA%\DewRelease\signing.json`。位置由 `[Environment]::GetFolderPath('LocalApplicationData')` 取得。不可以放在 `%LOCALAPPDATA%\Dew`，因為那是 Dew 自己使用的資料夾。
- 主要金鑰的位置從環境變數 `DEW_UPDATE_KEY` 讀取。

## `hello.ps1`

`param([ValidateSet('status', 'create', 'sign', 'delete')][string]$Do, [string]$Name, [string]$Challenge)`

`Name` 只接受 `\A[A-Za-z0-9]{1,40}\z`。每個動作只輸出下列格式的行，失敗時的結束代碼是 1。

| 動作 | 輸出 |
|---|---|
| `status` | `STATUS=Success` 或 `STATUS=NotFound` 等 Windows 傳回的狀態 |
| `create` | `CREATE=` 加上狀態。使用 `FailIfExists`，不取代現有的憑證 |
| `sign` | `SIGN=` 加上狀態。成功時另外輸出 `DATA=` 加上簽章的 Base64 |
| `delete` | `DELETE=Done` |

傳入和取出資料時使用 `WindowsRuntimeBufferExtensions`。實驗 28 記錄了 `CryptographicBuffer` 不能使用的原因。

## `password-lock.psm1`

| 函式 | 行為 |
|---|---|
| `Protect-SigningPassword -Password <securestring> -Path <string> -Sign <scriptblock>` | 產生 32 個位元組的隨機資料，呼叫 `Sign` 兩次。兩次的結果不同時擲出例外，不寫檔案。以結果加密密碼，寫進新的檔案，再重新讀取檔案並以相同的結果解密比對 |
| `Unprotect-SigningPassword -Path <string> -Sign <scriptblock>` | 讀取檔案，呼叫 `Sign` 一次，傳回唯讀的 `securestring` |
| `Invoke-HelloSign -Name <string> -Challenge <byte[]>` | 執行 `hello.ps1` 並傳回簽章的位元組。狀態不是 `Success` 時擲出例外 |

`Sign` 的參數是隨機資料，傳回值是簽章的位元組。測試以假的 `Sign` 代替 Windows Hello，所以測試不會顯示視窗。

- 鑰匙是 `HKDF-SHA256`，輸入是簽章，`salt` 是隨機資料，`info` 是 `dew-signing-password-v1`，長度是 32 個位元組。
- 加密使用 AES-256-GCM，`nonce` 是 12 個隨機的位元組，`tag` 是 16 個位元組。附加驗證的資料是格式版本和憑證名稱。
- 檔案是 JSON，欄位是 `format`（固定為 1）、`name`、`challenge`、`nonce`、`cipher` 和 `tag`。讀取時檢查每個欄位的型別和長度，有其他欄位時也視為錯誤。檔案超過 16 KB 時不讀取。
- 檔案已經存在時不覆蓋。寫入失敗時刪除這次建立的檔案。
- 密碼、簽章和鑰匙使用之後都要清除，也不可以出現在輸出、例外的文字和命令列參數中。

例外的文字如下。

| 情況 | 文字 |
|---|---|
| 檔案不存在 | `還沒有設定簽署的密碼。請在自己的終端機執行 scripts/signing-setup.ps1。` |
| 找不到憑證 | `找不到 Windows Hello 的憑證。請重新設定簽署的密碼。` |
| 使用者按下取消 | `已取消 Windows Hello 的確認。` |
| 解密失敗或格式不正確 | `無法讀取保存的密碼。請重新設定簽署的密碼。` |
| 其他狀態 | `Windows Hello 無法完成確認，狀態是 <狀態>。` |

## `signing-setup.ps1`

參數只有 `[switch]$Reset`。指令碼由使用者執行，Claude Code 和 OpenCode 不執行它。

1. 讀取 `DEW_UPDATE_KEY`。沒有設定或檔案不存在時顯示原因並結束，不顯示檔案的位置。
2. 檔案或憑證已經存在時，提示使用 `-Reset` 並結束。有 `-Reset` 時先顯示即將刪除保存的密碼，使用者輸入 `y` 之後才刪除檔案和憑證。
3. 以 `Read-Host -AsSecureString` 讀取密碼。
4. 以 `Test-UpdateKey` 和 `update-keys.txt` 中用途為 `main` 的公鑰確認金鑰和密碼。失敗時不建立任何東西。
5. 建立憑證，再呼叫 `Protect-SigningPassword`。失敗時刪除這次建立的憑證。
6. 顯示 `已設定完成。之後簽署更新時，以 Windows Hello 確認即可。`

## 測試

測試只使用暫存資料夾和隨機的密碼，不可以呼叫 `hello.ps1` 的 `create`、`sign` 和 `delete`，也不可以讀取 `DEW_UPDATE_KEY`。

- 加密之後可以解密，內容和原本的密碼相同，包含中文和符號。
- 兩次簽章不同時失敗，而且沒有留下檔案。
- 簽章和加密時不同，解密失敗。
- 分別修改 `name`、`challenge`、`nonce`、`cipher` 和 `tag`，每一種都失敗。
- 缺少欄位、多出欄位、長度錯誤、不是 JSON、超過 16 KB 都失敗。
- 檔案已經存在時失敗，原本的內容不變。
- 檔案不存在時顯示表格中的文字。
- 所有例外的文字和檔案的內容都不包含密碼。
- `Name` 包含空格、引號或超過 40 個字元時，`hello.ps1` 拒絕執行。

## 要跑的指令

```
pwsh -File scripts/password-lock-tests.ps1
pwsh -File scripts/update-key-tests.ps1
```

兩項測試可以同時執行。

## 審查重點

- 刪除的對象只有固定名稱的憑證和固定位置的檔案。刪除檔案之前確認它是一般的檔案。
- 失敗時不留下只完成一半的設定。
- 密碼不會寫進任何輸出。

## 不要做的事

- 不可以修改 `update-key.psm1` 的行為。
- 不可以執行 `signing-setup.ps1`，也不可以讀取真正的私鑰。
- 單子沒有寫到而需要自行判斷的地方，要在回報中逐項列出。
