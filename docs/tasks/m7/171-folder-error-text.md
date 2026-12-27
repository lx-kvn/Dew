# 171：來源資料夾的錯誤文字

- 狀態：完成（commit `fix(packager): 修正來源資料夾的錯誤文字`）。2026-12-27 在虛擬機確認兩種訊息都正確顯示
- 危險區：否
- 建議模型：Sonnet
- 審查：Opus 逐行審查
- 依賴：170
- 相關：任務單 126

任務單 170 在虛擬機測試時發現兩個問題。選擇沒有讀取權限的資料夾時，訊息是「無法讀取來源資料夾中的「」」，名稱是空的。換到沒有原本主程式的資料夾時，只有檔名變成紅色，沒有說明下一步。

## 要做什麼

1. `crates/builder/src/texts.rs` 新增 `ERR_READ_ROOT`：繁中「無法讀取此資料夾。」、簡中「无法读取此文件夹。」、英文「This folder couldn’t be read.」、日文「このフォルダーを読み込めませんでした。」
2. `crates/builder/src/messages.rs` 的 `build_message` 收到 `ReadSource`，而且 `path` 是空字串時，使用 `ERR_READ_ROOT`，後面仍然加上原因。其他情況不變。命令列的 `Display` 不變。
3. `crates/packager/src/texts.rs` 新增 `MAIN_MISSING`：繁中「資料夾中沒有「{p}」。請重新選擇主程式。」、簡中「文件夹中没有“{p}”。请重新选择主程序。」、英文「“{p}” isn’t in this folder. Choose the main program again.」、日文「「{p}」がありません。メインプログラムを選択し直してください。」
4. `crates/packager/src/view.rs` 填資料頁的紅字依序是 `self.error`、預覽的錯誤、主程式不存在。`form.main` 不是空字串，而且 `main_ok` 是 `false` 時，才顯示第三種。`{p}` 是主程式路徑的最後一段。資料夾中沒有任何執行檔時無法重新選擇，不顯示這個訊息。把選擇訊息的規則寫成 `App` 的函式，讓測試可以直接呼叫。訊息由目前的狀態算出，選擇新的主程式之後會自動消失。

## 測試

- `messages.rs`：`path` 是空字串和不是空字串，四種語言都沒有「「」」這種空的名稱。
- `view.rs`：三種紅字的順序、選擇主程式之後消失，以及沒有執行檔時不顯示。`MAIN_MISSING` 以 `DewTestEnd.exe` 量測，四種語言都可以在 `form_error_rect` 顯示一行。

## 不要做的事

- 不要修改以上四個檔案以外的程式。不要 commit，不要修改 `docs/`。
