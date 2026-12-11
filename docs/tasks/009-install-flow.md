# 009：串成完整安裝流程＋故意失敗的測試

- 狀態：待做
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
