# 053：倒著還原支援取代、移除檔案

- 狀態：待做
- 危險區：是（還原，會刪檔案、搬檔案）
- 建議模型：Opus
- 審查：Opus 自己寫
- 依賴：052
- 相關：ADR-0013 第 3、4 點；ADR-0002；任務單 005、004

## 要做什麼

1. **允許的根**：`check_op` 認得 `ReplaceFile`、`RemoveFile`。`path` 照 `create_file` 的規則；`backup` 必須在 `<install_dir>\.dew-<run>\` 底下（`.dew` 從 `crates/ui/src/product.rs` 拿，新增常數），不能是安裝目錄本身以外的地方。
2. **回滾**（`Mode::Rollback`，只退這一段）：
   - `ReplaceFile`：刪 `path` 的新檔（不看內容）；`backup` 在 → 改名搬回 `path`；`backup` 不在 → 代表還沒搬，原檔沒動過，什麼都不做。搬回去用同一顆磁碟的改名，不用複製。
   - `RemoveFile`：`backup` 在 → 搬回 `path`；不在 → 什麼都不做。
   - 搬回去之前 `path` 上已經有東西（新檔還沒刪掉之類）的順序要想清楚：先刪新檔、再搬。搬的時候目標已經存在 → `Failed`，不要蓋。
3. **解除安裝**（`Mode::Uninstall`）：
   - `ReplaceFile` 跟 `CreateFile` 一樣：大小、CRC 跟記的一樣才刪，不一樣 `Kept(Modified)`。
   - `RemoveFile`：什麼都不做（`Skipped`）。
4. 搬檔案也照 `undo.rs` 現有的原則：不跟隨重新導向點、確認實際開到的位置就是日誌寫的那個（`opened_matches`），再用同一個 handle 改名（`SetFileInformationByHandle` + `FileRenameInfo`）。
5. 多段的倒著退本來就支援（`undo` 吃 `&[Run]`），這張單補測試：兩段日誌，後面那段 `ReplaceFile` 了前面那段 `CreateFile` 的檔案，解除安裝拆乾淨；改過的檔案兩段都留。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/undo.rs`、`undo/tests.rs`
- `crates/stub/src/roots.rs`、`roots/tests.rs`
- `crates/ui/src/product.rs`：加備份暫存資料夾的開頭 `.dew`（產品名稱一律從這裡拿，CLAUDE.md「名稱是 Dew」）

## 做完長什麼樣子

- 回滾每一種情況都測：備份在／不在、新檔在／不在、新檔被換成資料夾、`backup` 在備份資料夾外面（`Refused`）、`backup` 中間被換成 junction（`Refused` 或 `Failed`，不能搬到外面去）。
- 解除安裝：`ReplaceFile` 沒改過刪、改過留；`RemoveFile` 不動任何東西。
- 兩段日誌的解除安裝測試（上面第 5 點）。
- 三個自動檢查都過。

## 要跑的指令

同 051。

## 不要做的事

- 不要碰安裝流程（058）、不要碰收尾（059：刪備份、留在旁邊）。
- 不要用複製代替改名。
