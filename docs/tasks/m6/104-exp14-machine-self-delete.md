# 104：實驗 14，確認整台電腦範圍的解除安裝程式能刪除自己

- 狀態：完成（commit 訊息開頭為「exp: 記錄實驗 14 的結果」）
- 危險區：否。實驗只刪除自己在實驗資料夾裡建立的檔案，但結果會決定 097 的做法。
- 建議模型：Sonnet 寫程式，Opus 審查後和使用者一起執行
- 審查：Opus
- 依賴：103
- 相關：ADR-0015 第 5 節、ADR-0016、實驗 04、任務單 097

## 為什麼要做

ADR-0015 第 5 節決定，整台電腦範圍的寫檔程式解除安裝完其他東西之後，把正在執行的自己改名搬到 `<data_dir>\Trash`，登記為重新開機時刪除，再刪除原本的解除安裝資料夾。ADR-0016 的「影響」一節另外要求，建立整台電腦範圍的資料夾時要自行設定存取權限，只讓系統管理員寫入。

實驗 04 只在一般權限下量過這些做法。當時確認了正在執行的程式可以在同一顆磁碟裡改名，但登記重新開機時刪除需要系統管理員權限，所以失敗了。本實驗要以系統管理員權限確認以下五件事。

1. 以系統管理員權限執行的程式，能把正在執行的自己改名搬到同一顆磁碟的另一個資料夾。
2. 改名後的檔案可以用 `MoveFileExW(path, NULL, MOVEFILE_DELAY_UNTIL_REBOOT)` 登記，重新開機後確實被刪除。
3. 改名之後，原本的解除安裝資料夾可以刪除。
4. 重新開機之前在原位置再安裝一次，新的 `uninstall.exe` 在重新開機後仍然存在。
5. 以下面的存取權限建立的資料夾，一般權限的程式無法在裡面建立、改名或刪除檔案，但可以讀取和執行。已經存在、權限較寬的資料夾，以系統管理員權限重新設定後也是如此。

## 要寫的程式

在 `experiments/14-machine-self-delete/` 建立獨立的 Cargo 專案，套件名稱是 `exp14`，產出 `exp14.exe`。`Cargo.toml` 照 `experiments/13-elevation/Cargo.toml` 的寫法，包含 `[workspace]` 和 release 設定，`windows` crate 用 0.62，只開需要的功能。編譯產物照 `experiments/.cargo/config.toml` 放在 repo 外面。

### 測試的根目錄

程式一次處理三個根目錄。

| 名稱 | 位置 | 用途 |
|---|---|---|
| `new` | `<輸出資料夾>\new` | 在 D 槽新建資料夾 |
| `loose` | `<輸出資料夾>\loose` | 資料夾先以一般權限建立，再以系統管理員權限重新設定權限 |
| `c` | `%TEMP%\Dew-exp-14\new` | 在 C 槽新建資料夾，因為正式的 `Program Files` 在 C 槽 |

- `<輸出資料夾>` 由命令列傳入，必須是絕對路徑，而且最後一層的名稱必須是 `14-輸出`，不符合時印出錯誤並結束，結束碼是 2。
- `%TEMP%` 以 `GetTempPath2W` 取得，不要自己讀環境變數。
- 每個根目錄底下的結構如下。App ID 固定為 `0123456789abcdef0123456789abcdef`。

```
<根目錄>\Installer Cache\
├─ 0123456789abcdef0123456789abcdef\
│  ├─ uninstall.exe            exp14.exe 的複本
│  └─ uninstall-journal.jsonl  內容是一行假的文字
└─ Trash\
```

### 存取權限

資料夾 `Installer Cache` 使用下面的安全性描述元，以 `ConvertStringSecurityDescriptorToSecurityDescriptorW` 轉換。

```
O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;BU)
```

這個描述元的意思如下。

- 擁有者是 Administrators 群組。
- 不繼承上層資料夾的權限。
- SYSTEM 和 Administrators 有完整權限。
- Users 只有讀取和執行的權限。
- 子資料夾和檔案都繼承這些權限。

`Installer Cache` 底下的資料夾和檔案不另外設定權限，一律繼承。

### 子命令

所有子命令都把每一步的結果寫進 `<輸出資料夾>\log.txt`，以附加的方式寫入，每行開頭是時間和子命令名稱，同時印到主控台。每一步都要記錄成功或失敗，失敗時記錄 Windows 錯誤碼。

#### `exp14 drive <輸出資料夾>`

以一般權限執行。

1. 檢查自己沒有系統管理員權限（`GetTokenInformation` 的 `TokenElevation`）。有的話印出「請以一般權限執行」並結束，結束碼是 2。
2. 三個根目錄的 `Installer Cache` 只要有一個已經存在，就印出「請先執行 cleanup」並結束，結束碼是 2。
3. 以一般權限建立 `loose\Installer Cache`，不指定安全性描述元，讓它繼承上層的權限。在裡面以一般權限建立 `planted.txt`，內容是一行文字。記錄建立後的擁有者和 DACL（以 `ConvertSecurityDescriptorToStringSecurityDescriptorW` 轉成字串寫進記錄）。
4. 以 `ShellExecuteExW`（`lpVerb` 是 `runas`，`SEE_MASK_NOCLOSEPROCESS`）啟動 `exp14.exe elevated <輸出資料夾>`，等它結束，記錄結束碼。使用者按「否」時（`ERROR_CANCELLED`）記錄並結束，結束碼是 3。
5. 對每個根目錄，以一般權限做下列檢查，記錄每一項的結果。預期結果寫在括號裡。
   - 在 `Installer Cache` 裡建立 `probe.txt`（失敗，錯誤碼 5）。
   - 在 `<App ID>` 裡建立 `probe.txt`（失敗，錯誤碼 5）。
   - 在 `Trash` 裡建立 `probe.txt`（失敗，錯誤碼 5）。
   - 把 `<App ID>\uninstall.exe` 改名為 `<App ID>\x.exe`（失敗，錯誤碼 5）。
   - 刪除 `<App ID>\uninstall.exe`（失敗，錯誤碼 5）。
   - 讀取 `<App ID>\uninstall.exe` 的前 2 個位元組（成功，內容是 `MZ`）。
   - 只有 `loose`：刪除 `planted.txt`（失敗，錯誤碼 5）。
   - 任何一項的結果與預期不同時，在記錄裡標示「與預期不同」。若某項建立檔案意外成功，立刻刪除那個檔案並記錄。
6. 讀取 `HKLM\SYSTEM\CurrentControlSet\Control\Session Manager` 的 `PendingFileRenameOperations`（`REG_MULTI_SZ`，只讀）。把含有三個根目錄任一路徑的項目都寫進記錄，並記錄每一項後面接的目標是不是空字串。值不存在時記錄「沒有登記」。
7. 印出一張摘要表，每個根目錄一列，欄位是「改名搬走」「登記重新開機刪除」「刪除原資料夾」「再安裝一次」「一般權限寫不進去」，值是成功或失敗。

#### `exp14 elevated <輸出資料夾>`

由 `drive` 以權限確認視窗啟動。

1. 檢查自己有系統管理員權限，沒有的話記錄並結束，結束碼是 2。
2. 對 `new` 和 `c` 根目錄，以 `CreateDirectoryW` 加上前面的安全性描述元建立 `Installer Cache`。上層資料夾不存在時先以 `create_dir_all` 建立，上層不設定權限。`Installer Cache` 已經存在時記錄並跳過這個根目錄。
3. 對 `loose` 根目錄，`Installer Cache` 已經由 `drive` 建立。以 `SetNamedSecurityInfoW` 重新設定權限，同時設定擁有者為 Administrators，並以 `PROTECTED_DACL_SECURITY_INFORMATION` 設定前面的 DACL。設定擁有者前，先以 `AdjustTokenPrivileges` 啟用 `SeTakeOwnershipPrivilege` 和 `SeRestorePrivilege`，並記錄是否成功啟用。設定之後，對 `Installer Cache` 底下原本就有的檔案 `planted.txt`，也以 `SetNamedSecurityInfoW` 套用繼承的權限（`UNPROTECTED_DACL_SECURITY_INFORMATION` 加上空的 DACL，讓它改為繼承上層），並設定擁有者為 Administrators。記錄設定前後的擁有者和 DACL 字串。
4. 對每個根目錄，在 `Installer Cache` 底下建立 `<App ID>` 和 `Trash`，把自己（`GetModuleFileNameW` 取得的路徑）複製成 `<App ID>\uninstall.exe`，並寫入 `<App ID>\uninstall-journal.jsonl`。
5. 對每個根目錄，以 `CreateProcessW` 執行 `<App ID>\uninstall.exe selfdel <根目錄>`，子行程繼承系統管理員權限。等子行程結束，記錄結束碼。
6. 子行程結束後，對每個根目錄記錄下列狀態。
   - `<App ID>` 資料夾是否還在（預期不在）。
   - `Trash` 底下有哪些檔案（預期剛好一個 `<32 個十六進位字元>.exe`）。
7. 對每個根目錄模擬「重新開機之前再安裝一次」。重新建立 `<App ID>`，再把自己複製成 `<App ID>\uninstall.exe`，記錄結果。
8. 不要刪除 `Trash` 裡的檔案。它要留到重新開機時由系統刪除。

#### `exp14 selfdel <根目錄>`

以 `<根目錄>\Installer Cache\<App ID>\uninstall.exe` 的身分執行，繼承系統管理員權限。記錄寫到 `<根目錄>` 的上一層的 `log.txt`。對 `c` 根目錄來說，這個位置是 `%TEMP%\Dew-exp-14\log.txt`，`drive` 結束前要把這個檔案的內容附加到 `<輸出資料夾>\log.txt`。

1. 檢查自己的路徑是 `<根目錄>\Installer Cache\<App ID>\uninstall.exe`，不是的話記錄並結束，結束碼是 2。
2. 刪除 `uninstall-journal.jsonl`。
3. 嘗試直接刪除正在執行的自己，記錄錯誤碼（預期失敗）。這一步只是記錄，失敗不影響後面的步驟。
4. 以 `BCryptGenRandom` 產生 32 個小寫十六進位字元，用 `MoveFileExW(自己, Trash\<hex>.exe, 0)` 把自己改名搬走，不加 `MOVEFILE_COPY_ALLOWED`。失敗時記錄並結束，結束碼是 4。
5. 以 `MoveFileExW(Trash\<hex>.exe, NULL, MOVEFILE_DELAY_UNTIL_REBOOT)` 登記重新開機時刪除。失敗時記錄並結束，結束碼是 5。
6. 以 `RemoveDirectoryW` 刪除 `<App ID>` 資料夾。失敗時記錄並結束，結束碼是 6。
7. 結束碼是 0。

#### `exp14 verify <輸出資料夾>`

重新開機後以一般權限執行。

1. 對每個根目錄記錄 `Trash` 底下的檔案（預期沒有）。
2. 對每個根目錄記錄 `<App ID>\uninstall.exe` 是否存在（預期存在）。
3. 讀取 `PendingFileRenameOperations`，記錄是否還有含三個根目錄路徑的項目（預期沒有）。
4. 印出摘要表，欄位是「重新開機後已刪除」「再安裝的檔案還在」。

#### `exp14 cleanup <輸出資料夾>`

以一般權限執行，再以權限確認視窗啟動 `exp14.exe cleanup-elevated <輸出資料夾>`。

`cleanup-elevated` 對三個根目錄執行 `remove_dir_all`，刪除後再刪除空的 `%TEMP%\Dew-exp-14`。刪除之前要檢查下列條件，任何一項不符合就記錄並跳過那個路徑。

- 路徑是三個根目錄之一，計算方式與 `drive` 相同。
- `new` 和 `loose` 的上一層名稱是 `14-輸出`。
- `c` 的上一層是 `GetTempPath2W` 回傳的資料夾底下的 `Dew-exp-14`。

`cleanup` 不修改登錄表。重新開機前就執行 cleanup 的話，`PendingFileRenameOperations` 裡會留下指向不存在檔案的項目，系統在重新開機時會略過它們。README 要寫明這一點。

## README

`experiments/14-machine-self-delete/README.md` 照 `CLAUDE.md` 的「實驗守則」寫：日期、環境、怎麼跑、結果表格、發現、沒驗證到的部分。結果表格先留空，由 Opus 跑完後填寫。「怎麼跑」寫下面這個順序。

1. `cargo build --release`。
2. `exp14 drive <輸出資料夾>`，權限確認視窗出現時按「是」。
3. 請使用者打開「Windows 安全性 → 病毒與威脅防護 → 保護歷程記錄」，看有沒有新紀錄。
4. 重新開機。
5. `exp14 verify <輸出資料夾>`。
6. `exp14 cleanup <輸出資料夾>`，權限確認視窗出現時按「是」。

## 做完長什麼樣子

- `cargo build --release` 和 `cargo clippy --release -- -D warnings` 在 `experiments/14-machine-self-delete/` 裡都通過，沒有警告。
- `exp14 drive` 在沒有參數、參數不是絕對路徑、最後一層不是 `14-輸出` 時都會拒絕執行。這三項可以直接執行確認，因為它們在啟動權限確認視窗之前就結束。
- README 寫好「怎麼跑」，結果表格留空。

## 要跑的指令

```
cd experiments/14-machine-self-delete
cargo fmt --check
cargo clippy --release -- -D warnings
cargo build --release
```

## 不要做的事

- 不要執行 `exp14 drive`、`exp14 elevated`、`exp14 selfdel`、`exp14 cleanup` 和 `exp14 cleanup-elevated`，也不要以任何方式觸發權限確認視窗。只能執行上面那三個會被拒絕的參數錯誤情況和 `exp14 verify`（verify 只讀取，在實驗開始前執行只會記錄找不到資料夾）。
- 不要寫入登錄表。`PendingFileRenameOperations` 只能讀取，寫入只能透過 `MoveFileExW`。
- 不要碰三個根目錄以外的檔案和資料夾。不要碰 `Program Files`、`Common Files` 和 `%LOCALAPPDATA%`。
- 不要修改 `crates/` 底下的任何檔案。
- 不要 commit。
- 不要加 `#[allow(...)]`。

## 回報時要列出的事

- 實際用到的 `windows` crate 功能清單。
- 任務單沒有寫到、自行判斷的每一個地方。
- 執行參數錯誤的三種情況時，主控台的輸出。

## 做完的紀錄

五件事都成立，結果在 `experiments/14-machine-self-delete/README.md`。測試資料夾已經以 `cleanup` 刪除。使用者尚未回報防毒軟體的保護歷程記錄。
