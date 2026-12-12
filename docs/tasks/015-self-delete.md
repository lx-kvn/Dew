# 015：解除安裝時刪掉自己

- 狀態：完成（見本單 commit；規格 2026-12-12 照 014 的結果補上，使用者同意）
- 危險區：**是**（自我刪除）
- 建議模型：Opus
- 審查：—（Opus 自己寫）
- 依賴：013、014
- 相關：ADR-0001 第 4 點、ADR-0009

## 要做什麼

從「設定 → 應用程式」按解除安裝時，Windows 執行的是解除安裝資料夾裡的 `uninstall.exe`。它要：

1. 把自己交給 014 選出來的做法（例如複製到暫存資料夾、從那裡重新啟動，原本那支立刻結束）。
2. 由「不是原檔」的那支呼叫 013 的 `uninstall`。這時原檔沒有在跑，`undo` 可以照一般檔案刪掉它，解除安裝資料夾也就能空掉、刪掉。
3. 暫存那份刪不掉自己（014），留給之後的「清殘留」。

## 已經知道的規格（不管 014 選哪個都一樣）

- 交棒時要把「日誌的絕對路徑」和測試用的 `--test-env` 參數原樣傳過去；暫存那份**不能**用「自己旁邊有沒有日誌」判斷身分（它旁邊沒有）。用一個只有 stub 自己會傳的參數（例如 `--uninstall-from <日誌>`），而且暫存那份要再檢查一次 013 的第 2 步（日誌位置必須等於 `uninstall_dir(env, app_id)` 裡的日誌）。
- 暫存那份的位置：`%TEMP%\Dew-<隨機>\`（`Dew` 從 `product.rs` 拿），隨機名稱用跟 run id 一樣的產生方式。有 `--test-env <根目錄>` 時改成 `<根目錄>\Temp\Dew-<隨機>\`，測試才不會碰到真的 `%TEMP%`。
- 原本那支等暫存那份確定啟動了才結束（例如等它開好一個事件，或至少 `CreateProcessW` 成功），不要用固定秒數。
- 暫存那份啟動失敗 → 原檔自己不做任何事，報錯結束（不要退回「原檔自己拆」，那樣刪不掉自己）。
- 解除安裝失敗（013 回錯誤）→ 原檔和日誌留在解除安裝資料夾，使用者可以再按一次；暫存那份一樣留給之後的清殘留（原本寫「收掉暫存那份」，014 證明做不到）。

## 014 之後定下來的做法（2026-12-12 使用者同意）

014 量到：正在跑的 exe 在 Windows 11 上怎麼刪都不行，所以**最後跑的那份一定會留下來**。照 Inno Setup 的做法：

1. 原檔（解除安裝資料夾裡的 `uninstall.exe`）把自己複製到 `<暫存>\Dew-<32 個十六進位>\uninstall.exe`，啟動那份，自己結束。
2. 暫存那份等原檔的行程結束（原檔把自己的行程 handle 繼承給它，不猜秒數），呼叫 013 的 `uninstall`。原檔、日誌、解除安裝資料夾照一般檔案刪。
3. 暫存那份留著（資料夾＋`uninstall.exe`）。之後**任何一支 Dew 程式**啟動時，先清掉暫存裡殘留的這種資料夾（「清殘留」）。還在跑的那份刪不掉，跳過。

## 規格

### 暫存位置

- `Env` 多一個欄位 `temp_dir`：正式是 `std::env::temp_dir()`（Windows 的 `GetTempPath2W`），測試是 `<根目錄>\Temp`。整個程式只從這裡拿暫存位置。
- 名字：`<PRODUCT_NAME>-` 加 32 個小寫十六進位（跟 run id 一樣用 `BCryptGenRandom`）。

### 交棒（`self_delete::hand_off`）

- 輸入：`env`、自己的路徑、日誌的絕對路徑、要原樣傳下去的參數（016 會傳 `--test-env`、`--log`）。
- 建資料夾（`create_dir`，已經存在就算失敗）、複製自己、複製一個**可以繼承、只有 SYNCHRONIZE 和 PROCESS_QUERY_LIMITED_INFORMATION**（查行程編號要用）的自己的行程 handle。
- `CreateProcessW` 只繼承那一個 handle（`PROC_THREAD_ATTRIBUTE_HANDLE_LIST`），命令列：`"<暫存那份>" --uninstall-from "<日誌>" --parent <handle 數值> <原樣傳下去的參數>`。引號照 Windows 的規則（反斜線接引號要加倍，014 踩到過）。
- 啟動失敗：刪掉剛複製的檔案和資料夾（還沒有人在跑，刪得掉），回錯誤；原檔什麼都不做。
- 成功就回傳，原檔接著結束。

### 暫存那份

- `self_delete::is_handed_off_copy(env, exe)`：自己必須剛好是 `<env.temp_dir>\Dew-<32 hex>\uninstall.exe`（不分大小寫）。016 看到 `--uninstall-from` 時一定要先過這關，而且自己不能有負載；不過關就不做事。
- `self_delete::wait_for_parent(值)`：等那個 handle（最多 60 秒，逾時就回錯誤、不拆），等完關掉。
- 接著由 016 呼叫 013 的 `uninstall(env, 日誌)`：日誌位置的檢查（必須在 `uninstall_dir(env, app_id)` 裡）由 013 做。

### 清殘留（`self_delete::sweep`，危險區）

只看 `env.temp_dir` 直接底下的東西，每一個都要全部符合才刪：

- 名字剛好是 `Dew-` 加 32 個小寫十六進位。
- 是資料夾、不是重新導向點。開著它（`DELETE`，**不**共用刪除，不跟隨重新導向點）防止中途被換掉。
- 裡面是空的，或只有一個 `uninstall.exe`（不分大小寫），而且是一般檔案（不是資料夾、不是重新導向點）。有別的東西就整個不碰。
- 開那個檔案（不跟隨重新導向點），確認實際開到的位置的上層就是剛剛開著的資料夾，再標記刪除（同 005 的方式：POSIX 刪除、檔案系統不支援才退回舊方式）。
- 檔案刪掉之後，再刪資料夾。
- 刪不掉（還在跑的那份是「存取被拒」）→ 記成跳過，不算錯。
- 呼叫時傳正在跑的自己（`sweep(env, exe)`）：自己就是暫存那份的話，跳過自己的資料夾、不寫進報告（2026-12-12 補，見 016 的紀錄）。只比資料夾名字，名字裡有 128 位元的隨機數。
- 回傳：刪掉了哪些、跳過了哪些（附原因），給 016 寫 log。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/env.rs`：加 `temp_dir`
- 新增 `crates/stub/src/self_delete.rs`（＋`self_delete/tests.rs`）、`crates/stub/src/lib.rs` 加模組
- `crates/stub/src/undo.rs`：只把 `final_path`、`mark_delete` 改成 `pub(crate)` 給清殘留用
- `crates/stub/Cargo.toml`：`windows` 加 `Win32_System_Threading`
- `main.rs` 不動，由 016 接。

## 做完長什麼樣子

- 單元測試（`TestEnv`，暫存一律是 `<根目錄>\Temp`）：
  - 清殘留：合格的資料夾（空的、只有 `uninstall.exe`）刪掉；名字不對（大寫、長度不對、`DewTest-…`、別的前綴）、裡面有別的檔案、`uninstall.exe` 是資料夾、資料夾是 junction（指到另一個有 `uninstall.exe` 的資料夾，那邊不能少東西）、`uninstall.exe` 被開著不能刪，都不碰或記成跳過；`temp_dir` 不存在不算錯。
  - `is_handed_off_copy`：對的位置過、別的位置（解除安裝資料夾、`temp_dir` 本身、多一層、名字不對）不過。
  - 命令列引號：有空白、結尾反斜線、中文的路徑都能被 `CommandLineToArgvW` 拆回原樣。
  - 交棒：用一個不會做事的 exe 測不準，所以真的啟動這段由 016 的整合測試驗（真的 stub.exe：裝好 → 跑 `uninstall.exe` → 等暫存那份結束 → 全部不見、暫存只剩一個 `Dew-…` → 清殘留 → 暫存是空的）。
- 014 README 裡的防毒檢查，用真正的 stub 再做一次（016 做完手動測試時一起做）。

## 不要做的事

- 不要用 `.bat`、`cmd /c del`、固定秒數的等待。
- 不要在測試裡用真的 `%TEMP%`。

## 做完的紀錄

Opus 自己寫（危險區）。

- `Env` 多了 `temp_dir`；`self_delete.rs` 有 `hand_off`、`is_handed_off_copy`、`wait_for_parent`、`sweep`，還有給 016 用的 `ARG_FROM`、`ARG_PARENT`、`COPY_NAME`。`undo.rs` 只把 `final_path`、`mark_delete` 改成 `pub(crate)`。
- **跟單子不一樣**：交給暫存那份的行程 handle 除了 SYNCHRONIZE 還要 `PROCESS_QUERY_LIMITED_INFORMATION`。暫存那份會先用 `GetProcessId` 確認那是別的行程（不是亂給的值、不是自己），只有 SYNCHRONIZE 的話查不到，交棒永遠失敗（測試抓到的）。
- 暫存那份的**工作資料夾設成它自己的資料夾**：如果繼承原檔的工作資料夾（例如解除安裝資料夾），那個資料夾會被佔住刪不掉。
- `is_handed_off_copy` 比上層資料夾時用 handle 拿實際路徑比，不比字串：`%TEMP%` 可能是短檔名（8.3）的寫法。
- 清殘留：開著資料夾時不共用刪除，所以中途不能被改名或換成 junction；檔案實際開到的位置的上層也要等於那個資料夾。名字不像我們的連報告都不列。
- 測試 15 個：名字規則、清殘留 6 種（合格的刪掉、名字不對、裡面有別的、名字像但是檔案、junction、被佔住→放掉再清）、暫存資料夾不存在、`is_handed_off_copy`、命令列用 `CommandLineToArgvW` 拆回原樣、等原檔（參數不對、真的等到子行程結束）、交棒失敗三種（日誌相對路徑、複製失敗、啟動失敗）都會收掉剛建的東西。stub 全部 125 個。
- **還沒驗證**：真的交棒（暫存那份啟動、等原檔、拆完、留下自己、下次清掉）要等 016 把 `main.rs` 接好，由 016 的整合測試和手動測試驗；用真正的 stub 再看一次防毒也在那時做。
