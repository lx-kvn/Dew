# 009：串成完整安裝流程＋故意失敗的測試

- 狀態：完成（見 git log 中「feat(install): 完整安裝流程」那筆）
- 危險區：**是**（決定什麼時候回滾、什麼時候刪標記）
- 建議模型：Sonnet
- 審查：Opus
- 依賴：002～008
- 相關：ADR-0001、ADR-0002、ADR-0006、ADR-0007、`docs/tasks/README.md`「這一段的決定」

## 要做什麼

把 002～008 串成一個完整的安裝。**先不接畫面**，用命令列參數跑，畫面是之後的事。

## 要改的檔案

- 新增 `crates/stub/src/install.rs`、`crates/stub/src/pending.rs`
- 修改 `crates/stub/src/main.rs`（命令列入口）
- 新增 `crates/stub/tests/install_flow.rs`（整合測試）

## 規格

### 未完成標記（`pending.rs`，ADR-0007）

- 位置：`env.data_dir\pending\<App ID>.json`
- 內容：`{ "schema": 1, "run": …, "scope": "user", "install_dir": …, "journal": … }`
- 寫入：寫到同資料夾的暫存名稱 → `FlushFileBuffers` → `MoveFileExW(MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)`。
- 讀取壞掉（不是合法 JSON）→ 當作「不知道上次裝到哪」，**不要猜**：回報錯誤給使用者，不刪標記、不繼續安裝。

### 安裝流程

```rust
pub fn install(env: &Env, payload: &Payload, install_dir: &Path) -> Result<InstallReport, InstallError>;
```

依序：

1. **先收拾上次的**：有未完成標記 → 讀它指的日誌，用 005 `Rollback` 還原那些沒 commit 的 run → 刪日誌檔 → `remove_install_dir_if_ours` → 刪標記。日誌不存在 → 直接刪標記（ADR-0007 第 6 點）。報告裡記下「收拾了上次的安裝」。
2. **已經裝過就擋**：`HKCU\<uninstall_key_parent>\<App ID>` 存在 → `InstallError::AlreadyInstalled { version }`（讀 `DisplayVersion`），什麼都不做。
3. **檢查安裝目錄**：建好 004 的 `AllowedRoots`（不過 → 錯誤）。目錄存在而且不是空的 → 錯誤 `DirNotEmpty`。
4. **寫未完成標記**。
5. 安裝目錄不存在就建（記下 `install_dir_created`）。
6. `JournalWriter::begin`（`run_begin`）。
7. 006：寫所有檔案。
8. **uninstall.exe**：用 006 同一套（先記 `create_file` 再寫），內容是自己這支 exe 的前 `payload.stub_len()` bytes（ADR-0001）。
9. 007：在 `<uninstall_key_parent>\<App ID>` 寫：

   | 名稱 | 型別 | 值 |
   |---|---|---|
   | `DisplayName` | SZ | `app_name` |
   | `DisplayVersion` | SZ | `app_version` |
   | `Publisher` | SZ | `publisher` |
   | `InstallLocation` | SZ | 安裝目錄 |
   | `DisplayIcon` | SZ | 主程式完整路徑 |
   | `UninstallString` | SZ | `"<安裝目錄>\uninstall.exe"`（含引號） |
   | `QuietUninstallString` | SZ | 同上，後面加 ` /quiet`（參數之後解除安裝身分再實作） |
   | `EstimatedSize` | DWORD | 檔案總大小 KB（無條件進位） |
   | `NoModify`、`NoRepair` | DWORD | 1 |

10. 008：在 `env.start_menu_dir` 建主程式捷徑。
11. `commit`（`run_commit`）。
12. **刪未完成標記**（最後一步）。

### 失敗時

第 5～11 步任何一步失敗：

1. drop 掉 `JournalWriter`（關檔）
2. 讀回日誌 → 005 `Rollback` 這個 run
3. 刪日誌檔 → `remove_install_dir_if_ours`
4. 刪未完成標記
5. 回傳原本的錯誤，報告裡附上還原結果

回滾本身有項目 `Failed`／`Refused` → **不刪標記**（下次開安裝檔會再試一次），錯誤訊息要說明。

### 命令列（暫時的，給手動測試）

```
stub.exe --install-to <資料夾> [--test-env <暫存根目錄> <HKCU 底下的測試機碼>]
```

`--test-env` 時用 `Env::for_test`。結果印到 `--log <檔案>`（因為是視窗程式，沒有主控台）。

## 目前程式的樣子和補充決定（2026-12-12 Opus 補，以這節為準）

### 已經有的東西

- 負載：`payload::open(&exe) -> Result<Option<Payload>>`；`Payload::manifest()`、`files()`、`stub_len()`。清單欄位：`app_id`（32 個小寫十六進位）、`app_name`、`app_version`、`publisher`、`folder_name`、`main_exe`（`/` 分隔的相對路徑）、`files`。`Manifest::total_size()`。
- 日誌：`crate::journal::{JournalWriter, Op, RunBegin, RunScope, read, FILE_NAME}`，日誌檔是 `<安裝目錄>\uninstall-journal.jsonl`。
- 允許的根：`crate::roots::AllowedRoots::for_run(env, install_dir, app_id)`；`roots.uninstall_key()` 給 `uninstall_key_parent\<App ID>`。
- 還原：`crate::undo::{undo, Mode, Report, Outcome, remove_install_dir_if_ours}`，`report.is_clean()`。
- 檔案：`crate::ops::files::{FileInstaller, InstallError as FileError}`，`FileInstaller::new(&mut journal, dest).install_all(manifest, payload.files()?)`。
- 登錄表：`crate::ops::registry::{RegistryWriter, key_exists, read_value}`。`RegistryWriter::new(&mut journal)`、`ensure_key`、`set_string`、`set_dword`。
- 捷徑：`crate::ops::shortcut::create_shortcut(&mut journal, &env.start_menu_dir, &manifest.app_name, &主程式路徑)`。**呼叫前先 `create_dir_all(env.start_menu_dir)`**（正式環境一定存在，測試環境不一定；這個資料夾不記日誌）。
- 測試小工具：`crate::env::testing::{TestEnv, fake_exe, manifest_for, write_installer}`，用法看 `ops/files/tests.rs`。

### 補充決定

1. **簽名**：`pub fn install(env: &Env, exe: &Path, install_dir: &Path) -> Result<InstallReport, InstallError>`。`exe` 是負載所在的安裝檔，`install` 自己 `payload::open`。uninstall.exe 的內容是 `exe` 的前 `stub_len` bytes：先讀一遍算 CRC32，`record(CreateFile { size: stub_len, crc32 })` 成功後再用 `create_new` 寫出（已經存在 → 錯誤）。
2. **測試放在 crate 裡面**：故意失敗要用 `#[cfg(test)]` 的東西，整合測試（`tests/` 資料夾）看不到，所以測試改放 `crates/stub/src/install/tests.rs`（`install.rs` 底部 `#[cfg(test)] mod tests;`），不要建 `crates/stub/tests/install_flow.rs`。
3. **「第 N 個有副作用的動作」的失敗點放在 `JournalWriter::record`**：每個動作都一定先經過它（先記再做），所以「第 N 次 `record` 失敗」就等於「第 N 批動作之前失敗」。做法：
   - `JournalWriter` 加 `#[cfg(test)] pub(crate) fail_record_at: Option<usize>` 和計數，第 N 次（從 0 數）`record` 直接回傳錯誤、什麼都不寫。這是 003 的檔案，只准加這幾行 `#[cfg(test)]` 的東西，正常路徑一個字都不改。
   - `install` 的內部版本 `install_with(env, exe, install_dir, hooks: &Hooks)`，`Hooks` 只有測試時有欄位：`fail_record_at: Option<usize>`、`crash: bool`。`install()` 傳 `Hooks::default()`。
   - `crash: false`：照「失敗時」的流程回滾。`crash: true`：模擬程式被殺掉——失敗後**什麼都不收**，直接回傳錯誤（未完成標記、日誌、做到一半的東西都留著），然後測試再呼叫一次 `install`（不帶 hooks）要能收拾上次的並裝好。
   - 因為 `record` 失敗時這一批什麼都還沒做，「第 N 次 record 失敗後當機」＝「第 N−1 批做完後當機」。N 從 0 跑到「record 總次數」（最後一個 N 等於全部做完、只差 `commit`—— `commit` 不經過 `record`，另外用 `Hooks` 的 `fail_before_commit: bool` 試一次）。
   - 用小的樣本（例如 5 個檔案、批次預設），每次 `record` 都會寫進硬碟，N 太大會很慢。
   - 未完成標記和安裝目錄是在日誌之前寫的，另外各測一次「寫完標記就當機」：標記在、日誌不在 → 下次直接刪標記（ADR-0007 第 6 點）。
4. **收拾上次的**：只還原標記裡那個 `run` 而且沒 `commit` 的；日誌裡如果有別的 run（M1 擋掉重裝，理論上不會有）→ 回報錯誤、不動，不要猜。還原報告不乾淨（有 `Refused`／`Failed`）→ 不刪日誌、不刪標記、回傳錯誤。標記裡的安裝目錄、App ID 一樣要過 `AllowedRoots::for_run`。
5. **安裝目錄**：存在而且是空的 → `install_dir_created = false`（之後回滾不刪它）；不存在 → 建（只建最後一層；上層不存在 → 錯誤，M1 不幫忙建上層）；存在不空 → `DirNotEmpty`。
6. **未完成標記**放 `env.data_dir\pending\<App ID>.json`，`data_dir\pending` 用 `create_dir_all`（這是本程式自己的資料夾，不記日誌）。暫存檔名用 `<App ID>.json.tmp`。
7. **錯誤型別** `InstallError` 自己定，要有：`Payload`、`NoPayload`、`PendingCorrupt`、`PreviousCleanupIncomplete { report }`、`AlreadyInstalled { version: Option<String> }`、`Roots(Reject)`、`DirNotEmpty`、`Step { step: &'static str, source }`（哪一步失敗）、`RolledBack { cause, report }`（失敗後回滾乾淨）、`RollbackIncomplete { cause, report }`（回滾沒拆乾淨，標記留著）。都要有繁體中文的 `Display`。
8. **命令列**（`main.rs`）：`--test-env <根目錄> <機碼>` 的機碼**一定要以 `Software\DewTest\` 開頭**，不然拒絕執行（防止手動測試打錯字寫到真的地方）。沒給 `--test-env` 就拒絕執行（M1 第二步只給測試用，正式入口等畫面做好）。`--log` 寫純文字，每一步一行。
9. **做安裝檔的小工具**：`crates/stub/examples/make_installer.rs`，參數 `<空殼 exe> <來源資料夾> <輸出 exe> <app_id> <app_name> <版本> <主程式相對路徑>`，把來源資料夾整個（遞迴、依路徑排序）打進負載，用 `payload::write_payload`。手動測試由 Opus 跑，你只要做出工具、確認它能編譯，再用一個暫存資料夾的小例子跑一次。

## 做完長什麼樣子

整合測試全部用 `TestEnv`，負載用 002 的 `write_payload` 現場產生、接在一個測試用 exe 後面（可以用 `std::env::current_exe()` 的前段當空殼）：

- 正常安裝：檔案、uninstall.exe（大小等於 `stub_len`、內容等於空殼段）、登錄表值、捷徑都在；未完成標記不在；日誌最後一行是 `run_commit`。
- 裝完再裝一次 → `AlreadyInstalled`，什麼都沒動（比對檔案和登錄表）。
- **故意失敗，每一步都試**：用一個測試用的失敗點，讓「第 N 個有副作用的動作」失敗，N 從 0 到全部。每次失敗後檢查：測試資料夾、測試機碼、捷徑資料夾都跟安裝前一模一樣，未完成標記不在。
- **故意當機**：同上，但在第 N 個動作後直接停（不跑失敗處理，模擬程式被殺掉），然後再呼叫一次 `install` → 第 1 步收拾掉上次的、這次正常裝好。
- 未完成標記壞掉 → 回傳錯誤、不動任何東西。
- 安裝目錄已經有別的檔案 → `DirNotEmpty`，那些檔案沒被動到。

## 要跑的指令

同 001。另外手動跑一次命令列版，用測試環境裝 `../實驗/測試資料/haze-0.2.0`（相對 repo 根目錄）（要先用 002 的 `write_payload` 寫一個小工具或測試產生安裝檔），確認 `--log` 的內容看得懂。

## 不要做的事

- 測試和手動測試都**不要用 `Env::current_user()`**，一律 `--test-env`／`TestEnv`。
- 不要做升級、重裝、降版（M1 只擋下來）。
- 不要接畫面。
- 不要做解除安裝身分（下一段 M1 第三步）。

## 做完的紀錄

Sonnet 實作，Opus 審過 `cleanup_previous`、`roll_back`、`write.rs` 的改動，跑過三個檢查，手動裝過一次。

- 流程：收拾上次的 → 允許的根、已經裝過（`AlreadyInstalled`）→ 安裝目錄檢查 → 寫標記 → 建目錄 → 日誌開始 → 檔案 → `uninstall.exe` → 登錄表 → 捷徑 → `commit` → 刪標記。
- commit 之後刪標記失敗不算安裝失敗，只放進 `warnings`（下次啟動看到已 commit 的 run 只刪標記）。
- 故意失敗：`record` 第 N 次失敗（兩種起點各 N=0..15，N=16 裝完），加 7 個停靠點；每一種都測「失敗回滾」和「當機後再裝一次」，回滾後檔案樹和整棵測試機碼跟裝之前一模一樣。另外測了：標記壞掉 4 種、標記指到 `C:\Windows`、日誌有兩個 run、檔案被鎖住拆不掉（收拾時、回滾時各一次）。
- 跟單子不一樣的地方：
  - 標記的 `run` 先寫 `null`，日誌開始後補上（寫標記時還不知道 run id）。收拾時 `null` 代表「日誌裡唯一那個 run」。
  - 多了 `PendingMismatch`；`RollbackIncomplete` 多一個 `note` 放沒有還原報告的原因。
  - `EstimatedSize` 把 `uninstall.exe` 也算進去。
  - 命令列另外要求安裝資料夾在 `--test-env` 根目錄底下。
  - Opus 補：收拾時也比對日誌裡的安裝資料夾跟標記的一樣。
- 已知小缺口：剛好在「建完資料夾、日誌還沒開始」之間被殺掉，會留下一個空資料夾；下次安裝把它當成原本就在的空資料夾，之後不會刪它。不會刪錯東西，只是可能留一個空資料夾。

### 手動測試（2026-12-12）

`make_installer` 把 `../實驗/測試資料/haze-0.2.0` 打成安裝檔（5.2 MB），裝進 `../實驗/09-輸出/env/root`（測試環境，機碼 `Software\DewTest\m009`）：

| 項目 | 結果 |
|---|---|
| 上層資料夾不存在 | 照規定失敗，乾淨退回 |
| 正常安裝 | 0.48 秒，結束碼 0 |
| 檔案 | `Haze.exe` 跟來源逐 byte 相同；`uninstall.exe` 等於安裝檔前 `stub_len` bytes |
| 登錄表 | 10 個值都對（`EstimatedSize` 0x38ff KB） |
| 捷徑 | `StartMenu\Programs\Haze.lnk` |

測完已刪掉測試機碼和測試資料夾。

### 注意：stub.exe 變大

`min` 版 stub.exe 從 97 KB 變成 **441 KB**：`main` 開始真的用到負載解壓（xz）、JSON、COM。ADR 的體積目標要重新看是哪一塊佔最多，之後另外量。
