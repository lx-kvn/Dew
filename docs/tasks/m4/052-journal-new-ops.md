# 052：日誌新增 replace_file、remove_file、abort

- 狀態：完成（commit 見 README 總表；2026-12-15）
- 危險區：是（日誌的格式和讀取）
- 建議模型：Opus
- 審查：Opus 自己寫（Claude Code 的分工；換到 OpenCode 時要 `review` 審）
- 依賴：無
- 相關：ADR-0002、ADR-0013 第 3、5 點；CONTEXT.md「取代檔案」「移除檔案」「備份暫存資料夾」

## 要做什麼

只改日誌本身（格式、寫、讀），還不改還原和安裝。

1. `Op` 多兩種：
   - `ReplaceFile { path, backup, size, crc32 }`：`path` 原本有檔案，先搬到 `backup` 再寫新的；`size`／`crc32` 是新檔的。
   - `RemoveFile { path, backup }`：舊版有、新版沒有，搬到 `backup`。
   - `Op::name`、`Op::check`（兩個路徑都要是絕對路徑；`backup` 不能等於 `path`）跟著補。
2. 一個 run 可以用一行 `abort` 結尾（跟 `run_commit` 一樣是 run 層級的行，不是 `Op`）：意思是「這段已經回滾完了」。`Run` 多一個 `aborted: bool`。
   - 規則：`abort` 只能出現在沒有 `run_commit` 的 run 的最後；`abort` 後面還有同一個 run 的行 → `Corrupt`；同一個 run 同時有 `run_commit` 和 `abort` → `Corrupt`。
   - `JournalWriter` 加一個寫 `abort` 的方法（跟寫 commit 一樣要 sync）。
3. 給之後的單用的小工具（放在 `journal`）：
   - `last_committed(runs) -> Option<&Run>`：最後一段 `committed` 的。
   - `live_runs(runs)`：跳過 `aborted` 的段，其他照順序。
4. `schema` 維持 1（ADR-0013 第 5 點）。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/journal/mod.rs`、`read.rs`、`write.rs`、`tests.rs`。
- 編譯不過的 `match op` 只補最小的分支讓它過（例如 `undo.rs`、`roots.rs` 裡碰到新項目先回 `Refused`／錯誤，**不能**當成成功或略過），真正的處理在 053。在程式碼旁註明「053 接手」。

## 做完長什麼樣子

- 新項目寫進去讀得回來（兩種都測，含 CRC 的十六進位格式）。
- `abort` 的規則每一條都有測試：正常結尾、後面還有行、跟 commit 同時出現、寫到一半的最後一行（照舊丟掉）。
- 舊格式的日誌（M1～M3 寫的，測試裡現有的範例）照樣讀得懂。
- `last_committed`、`live_runs` 有測試：多段、中間有 aborted、最後一段沒 commit。
- 三個自動檢查都過。

## 要跑的指令

同 051。

## 不要做的事

- 不要升 `schema`。
- 不要讓讀取時略過不認得的項目（ADR-0002：略過 = 拆不乾淨）。

## 結果

- 2026-12-15：Opus 寫。`Op::ReplaceFile`、`Op::RemoveFile`；`Run.aborted`；`JournalWriter::abort`（寫的那支程式還在時）和 `journal::write_abort(path, run)`（當掉後由下一支安裝檔補，只准補在最後一段、還沒完成也還沒 abort 的）；`last_committed`、`live_runs`。
- 還沒接手的地方都是「不動、回錯誤」：`undo_one` 遇到新項目回 `Failed`；`check_op` 先要求 `path`、`backup` 都在安裝目錄底下（053 改成備份資料夾的規則）。`left_over`、解除安裝的 `split`、`files_to_check` 已經照最後的行為認得新項目。
- 測試：每種項目來回（`every_op` 多了兩種，所以原本「從每一個 byte 截斷」也涵蓋到）、新欄位不合規則、寫入時檢查、abort 正常結尾、abort 後接新的一段、當掉後補 abort（含截掉寫一半的最後一行、不是最後一段、已經 abort、已經完成都拒絕）、abort／commit 的順序規則、多段找最後完成的、舊格式照樣讀得懂。
- 踩到的坑：「commit 之後還有行」這類測試，補的那行 `seq` 寫錯的話會被「seq 不連續」先擋下來，根本測不到要測的規則（原本 003 的測試就是這樣）。改成跟 commit／abort 那行同一個 `seq`，再把規則拿掉確認測試會失敗。
- 三個檢查都過（stub lib 179 個，一個一個跑）。
