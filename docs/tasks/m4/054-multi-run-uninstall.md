# 054：解除安裝、判斷「裝過沒」改成看多段日誌

- 狀態：待做
- 危險區：是（解除安裝）
- 建議模型：Opus
- 審查：Opus 自己寫
- 依賴：052、053
- 相關：ADR-0013 第 1、4 點；任務單 013、024

## 要做什麼

把寫死「日誌只有一次安裝」的地方改掉，行為對單段日誌**完全不變**：

1. `crates/stub/src/uninstall.rs` 的 `runs.len() != 1`：改成 `live_runs` 每一段都要 `committed`，有一段沒 commit 就跟現在一樣擋下來（那段要先由安裝檔照 ADR-0007 收）。倒著退全部的段。
   - 「安裝目錄是不是這次建的」只看第一段的 `install_dir_created`。
   - 安裝目錄以最後一段為準；每一段的 `install_dir` 應該一樣，不一樣就當日誌壞掉、擋下來。
   - `split`（應用程式項目和 uninstall.exe 最後拆，任務單 024）、`files_to_check`（查程式開著）要涵蓋全部的段，含 `ReplaceFile` 的 `path`。
2. `crates/stub/src/main.rs` 的 `uninstall_screen`：同樣的規則，名稱、版本取 `last_committed`。
3. `crates/stub/src/install.rs` 的 `is_finished_install`：改成「`live_runs` 不是空的、而且每一段都 committed」。讀日誌那段（`cleanup_previous`）先別動，059 再改。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/uninstall.rs`、`uninstall/tests.rs`
- `crates/stub/src/main.rs`
- `crates/stub/src/install.rs`（只有 `is_finished_install`）

## 做完長什麼樣子

- 單段日誌的既有測試全部照過。
- 新測試：手寫兩段、三段日誌（含 `ReplaceFile`、`RemoveFile`、一段 aborted）的解除安裝：Dew 的拆乾淨、改過的留、使用者自己放的不碰、程式開著時什麼都不動；有一段沒 commit 時擋下來；兩段 `install_dir` 不一樣時擋下來。
- 三個自動檢查都過（stub 的測試照之前的習慣一個一個跑）。

## 要跑的指令

同 051。

## 不要做的事

- 安裝檔看到裝過照樣擋（`AlreadyInstalled`），升級是 057 之後的事。
- 不要改畫面文字。
