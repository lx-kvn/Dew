# 054：解除安裝、判斷「裝過沒」改成看多段日誌

- 狀態：完成（commit 見 README 總表；2026-12-15）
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

## 結果

- `uninstall::installed(env, runs)`：解除安裝、畫面共用的檢查。跳過 `abort` 的段，剩下的至少一段、每一段都 commit；允許的根用最後一段建；每一段的 App ID 要一樣、`install_dir` 要通過 `check_is_install_dir`（不分大小寫，順便擋重新導向點），不一樣就 `Mismatch`，什麼都不動。
- `split`、`files_to_check` 改成吃全部的段；`files_to_check` 同一個路徑只列一次。
- 留下的檔案也認 `ReplaceFile` 的 `Kept(Modified)`；好幾段記了同一個檔案時 `kept_files`、`kept_dirs` 只列一次。
- 安裝目錄是不是我們建的只看第一段（剩下的段裡的第一段）。
- 畫面：名稱、版本、安裝目錄取最後一段（每一段都 commit 了，它就是 `last_committed`）。錯誤訊息只進紀錄，畫面文字沒改。
- `in_use_now`（倒數前先問）也改成看全部的段。
- 測試的「拆到一半停下」改成一項一項照實際順序做，因為還原要知道每一項是哪一段的。
- 既有的「日誌不對」測試裡原本有一個「兩個 run」的例子（同一份安裝抄兩次），現在兩段都 commit 是合法的，改成：第二段沒 commit、第二段的安裝目錄不一樣、第一段的安裝目錄被改掉、第二段的 App ID 不一樣。
- 新測試：三段日誌（升級取代、移除、新增，再一次升級失敗回滾完）拆乾淨；兩段都記了同一個檔案、使用者又改過 → 留下且只列一次，使用者自己的檔案不碰；第二段才有的檔案開著 → 什麼都不動；三段日誌每一項之後停下都能重跑拆完；拆到只剩入口時停下，安裝檔會先收完再裝；好幾段都裝好時安裝檔照樣說裝過了。
- 故意弄壞八處（不檢查 commit、不比安裝目錄、只拆最後一段、只查第一段開著、不去重、不跳過 abort、安裝目錄看最後一段、安裝檔判斷改回一段），每一處都有測試失敗。
- 手寫升級時踩到：備份資料夾的 `create_dir` 要記在 `replace_file`／`remove_file` **之前**，不然倒著退時資料夾比檔案先處理，還不是空的，就留在安裝目錄裡。058 照 ADR 的順序做就不會有這個問題，寫在這裡提醒。
