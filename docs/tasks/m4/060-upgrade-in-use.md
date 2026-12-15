# 060：升級前先查程式有沒有開著

- 狀態：待做
- 危險區：是（決定能不能開始動檔案）
- 建議模型：Sonnet（Claude Code 的小幫手）
- 審查：Opus 逐行審查
- 依賴：058
- 相關：ADR-0013 第 7 點；任務單 024、046；實驗 12（開著的 exe 改名會成功）

## 要做什麼

- 開始動手之前，算出這次會 `replace_file`／`remove_file` 的檔案（要先比對，所以會讀一遍；比對結果留著給後面用，不要讀兩次），丟給 `in_use::who_uses`。有人開著 → 回一個新的錯誤 `InstallError::InUse { apps }`，**什麼都還沒寫**（標記、日誌、備份資料夾都還沒有）。
- 跟 046 一樣，畫面一開（`check` 之後）就先問一次，查到就直接顯示「正在執行」頁；真的開始前核心再查一次。
- 被跳過的檔案不查（ADR-0013 第 2 點）。
- 第一次安裝不用查。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/install.rs`、`install/tests.rs`
- `crates/stub/src/main.rs`（`InstallWorker` 的 check，照 046 的 `UninstallWorker::check`）
- `crates/stub/src/ui/view.rs`：安裝也接上「正在執行」頁（文字先沿用解除安裝的，062 再修）

## 做完長什麼樣子

- 測試：測試裡開一個要被取代的檔案（不放 handle、用 Restart Manager 認得到的方式，參考 024 的測試）→ `InUse`、磁碟和日誌完全沒變；開的是會被跳過的檔案 → 照常升級。
- 三個自動檢查都過。

## 要跑的指令

同 051。

## 不要做的事

- 不要幫使用者關程式。
