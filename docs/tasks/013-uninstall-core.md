# 013：解除安裝核心

- 狀態：完成（見 git log 中「feat(uninstall): 解除安裝核心」那筆）
- 危險區：**是**（會刪檔案、資料夾、登錄表）
- 建議模型：Opus
- 審查：—（Opus 自己寫）
- 依賴：010
- 相關：ADR-0002（改過的檔案保留）、ADR-0007（最後一個「影響」）、ADR-0009；CONTEXT.md「還原報告」

## 要做什麼

給一份日誌，照它倒著拆掉一次已經裝好的安裝，最後告訴使用者留下了什麼。這裡**不管自我刪除**（014、015），也不管畫面。測試裡的 `uninstall.exe` 不是正在跑的那支，所以照一般檔案刪。

## 要改的檔案（不在這裡的不要碰）

- 新增 `crates/stub/src/uninstall.rs`（測試放 `uninstall/tests.rs`）
- `crates/stub/src/lib.rs`：加模組
- `crates/stub/src/install.rs`、`install/tests.rs`：接「解除安裝做到一半」（見下面）
- `docs/adr/0007-*.md`：把「解除安裝跑到一半當掉要不要用同一招」改成定案（不用標記，理由見下面）
- `CONTEXT.md`：需要的話補詞

## 規格

```rust
pub struct UninstallReport {
    pub report: Report,          // 005 的還原報告，全部項目
    /// 使用者改過、所以留下來的檔案（Kept(Modified)）
    pub kept_files: Vec<PathBuf>,
    /// 因為裡面還有東西、所以留下來的資料夾（Kept(NotEmpty)），含安裝目錄本身
    pub kept_dirs: Vec<PathBuf>,
}

pub enum UninstallError { /* 繁體中文 Display */ }

pub fn uninstall(env: &Env, journal: &Path) -> Result<UninstallReport, UninstallError>;
```

### 流程

1. 讀日誌。必須剛好一個 run，而且已經 `commit`。不是 → 錯誤，什麼都不動（沒 commit 的是安裝當掉，交給安裝檔照未完成標記收拾）。
2. 日誌位置必須等於 `uninstall_dir(env, run.begin.app_id)` 裡的日誌（010）。不等 → 錯誤、不動。防止有人把 `uninstall.exe` 和一份改過的日誌搬到別的地方跑。
3. `AllowedRoots::for_run(env, &run.begin.install_dir, &run.begin.app_id)`，不過 → 錯誤、不動。
4. `undo(&runs, Mode::Uninstall, &roots)`。
5. 報告有問題（`Refused`、`Failed`）→ **日誌留著**，回傳錯誤（帶報告）。使用者重跑一次會接著拆（還原跑兩次本來就測過沒問題）。
6. 沒問題（`Kept` 不算問題）→ 刪日誌 → `remove_install_dir_if_ours` → `remove_uninstall_dir_if_empty`（010）。
7. 整理 `kept_files`、`kept_dirs`。安裝目錄因為裡面還有東西而沒刪，也放進 `kept_dirs`。

### 做到一半當掉怎麼辦（不加標記）

- 還原跑兩次沒問題，日誌是最後才刪 → 重跑 `uninstall` 就會接著拆完。
- 麻煩的是：倒著拆的順序是「捷徑 → 登錄表 → uninstall.exe → 檔案」，當在拆完登錄表之後，「設定 → 應用程式」就找不到它了。
- 所以安裝流程（010 的第 2 步）要分辨：解除安裝資料夾裡有**已 commit** 的日誌、解除安裝資訊機碼**不在** → 這是「上次解除安裝沒做完」，安裝檔先呼叫 `uninstall` 收完（log 寫一行），乾淨了再繼續正常安裝；不乾淨 → 回錯誤，不裝。
- 機碼還在 → 照舊 `AlreadyInstalled`。

### 使用者自己把安裝資料夾整個刪掉

照樣能拆：檔案項目都是 `Skipped(NotFound)`，登錄表和捷徑照常拆掉，報告是乾淨的。這是 ADR-0009 搬位置的主要理由，一定要有測試。

## 做完長什麼樣子

測試（全部用 `TestEnv`，先用 009 的 `install` 裝好再拆）：

- 正常拆：安裝目錄、解除安裝資料夾、捷徑、整棵 `<App ID>` 機碼都不見；`<data_dir>\Uninstall` 可以留著。整棵測試機碼跟安裝前一樣。
- 使用者改過一個檔案：那個檔案留著，列在 `kept_files`；安裝目錄因此留著，列在 `kept_dirs`；其他都拆掉，日誌刪掉。
- 使用者在安裝目錄裡加了自己的檔案：那個檔案和安裝目錄留著，我們的檔案拆掉。
- 使用者先把安裝資料夾整個刪了：報告乾淨，登錄表、捷徑、解除安裝資料夾都拆掉。
- 有一個檔案被鎖住（`share_mode(0)`）：回錯誤、日誌留著；放開後重跑成功。
- 日誌有兩個 run／沒 commit／位置不對／安裝目錄被改成 `C:\Windows`：都回錯誤，什麼都沒動（拆之前拍一次檔案樹和機碼，之後比對一樣）。
- 解除安裝做到一半（用 009 那種失敗點：第 N 項還原之後停下來，N 從 0 跑到全部項目數）：
  - 重跑 `uninstall` → 拆乾淨。
  - 或直接跑安裝檔 → 先收完再裝，裝好的結果跟一次全新安裝一樣。
- 跑兩次：第二次回「找不到日誌」之類的錯誤，不動任何東西。

失敗點：`undo` 是 005 的，不要為了測試改它的正常路徑。可以在 `uninstall.rs` 裡用 `#[cfg(test)]` 的 hooks，把日誌只拆前 N 項（例如讀出來之後截斷 `runs` 的 op 再呼叫 `undo`，模擬「拆到一半被殺掉」），Opus 自己決定。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

## 不要做的事

- 不要刪 `kept_files`、`kept_dirs` 裡的東西，也不要做「連改過的也刪」的選項（待辦，ADR-0002）。
- 不要做自我刪除、畫面、命令列（014～016）。
- 不要遞迴刪資料夾。

## 做完的紀錄

Opus 自己寫。

- `uninstall(env, journal)`：日誌要剛好一個已 commit 的 run；日誌位置用允許的根的 `check_in_uninstall_dir` 比（不分大小寫、擋重新導向點），檔名也要對。順序跟單子差一點：先用日誌裡的 App ID 建允許的根，再比日誌位置，因為比對要靠它。
- 收尾順序：刪日誌 → 安裝目錄（我們建的、空了）→ 解除安裝資料夾（空了）。安裝目錄因為裡面還有東西沒刪，放進 `kept_dirs`。
- 錯誤：`NoJournal`、`Journal`、`Mismatch`、`Roots` 都是什麼都沒動；`Incomplete`（帶報告）日誌留著；`Cleanup` 是項目都拆了、收尾失敗。
- **跟單子不一樣**：安裝檔接手的條件不是「機碼不在」，是「設定裡看不到」= 機碼不在，**或機碼在但 DisplayName 已經拆掉**。倒著拆的時候 DisplayName 先拿掉、機碼最後才刪，中間停下來的話使用者在設定裡找不到它、安裝檔又說已經裝過，會卡死。測試把每個停下來的點都跑過：設定裡還看得到的點照舊 `AlreadyInstalled`，看不到的點都會接著拆完再裝。
- 日誌沒 commit 或讀不懂：照舊當成裝過，不猜（010 的那個測試改成這種情況）。
- 接著拆沒拆乾淨 → 新錯誤 `InstallError::PreviousUninstallIncomplete`，什麼都不裝、不寫標記。
- 測試用的失敗點：`#[cfg(test)]` 的 `Hooks { stop_after }`，把 run 的 op 截到只剩最後 N 項再呼叫 `undo`，`undo` 本身沒改。
- `install/tests.rs` 的 `Setup`、`look`、`assert_installed` 改成 `pub(crate)` 給這裡用。
- 測試 10 個：正常拆、改過的檔案、自己加的檔案、整個安裝資料夾被刪掉、檔案被鎖住再重跑、跑兩次、5 種日誌不對（兩個 run、沒 commit、搬到別處、名字不對、安裝目錄改成 `C:\Windows`）、拆到一半重跑（N 從 0 到全部）、拆到一半直接跑安裝檔（同上，結果跟全新安裝比）、接著拆沒拆乾淨不裝。stub 全部 110 個。
