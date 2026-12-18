# 080：搬檔案一律不覆蓋，`move_aside` 與收尾共用 `rename_new`

- 狀態：完成
- 危險區：是
- 建議模型：Sonnet
- 審查：Opus 逐行審查，並在本機跑四個自動檢查
- 依賴：079
- 相關：ADR-0013 第 4 點、任務單 058、059、079、M5 架構檢討的候選 01

## 要做什麼

搬檔案目前有三種寫法：

| 函式 | 位置 | 做法 | 目標已經有東西時 |
|---|---|---|---|
| `move_aside` | `ops/files.rs` | 先用 `symlink_metadata` 確認目標不存在，再呼叫 `fs::rename` | 確認時發現就失敗。確認之後才出現的東西會被覆蓋 |
| `rename_new` | `install/finish.rs` | `MoveFileExW`，不帶任何旗標 | 失敗，錯誤種類是 `AlreadyExists` |
| `rename_into` | `undo.rs` | 以打開的 handle 呼叫 `SetFileInformationByHandle`，`ReplaceIfExists` 為 `false` | 失敗 |

`rename_into` 和其他兩者的差別是刻意的。還原時要先打開並固定目標資料夾，確認它不是交接點，再用 handle 改名，這樣在檢查和改名之間沒有人能把路徑換掉（`undo.rs` 開頭的注釋有說明）。本張單不改 `rename_into`。

`move_aside` 和 `rename_new` 的用途相同，都是把一個檔案改名到同一顆磁碟上的另一個位置，而且不可以覆蓋。`move_aside` 使用的 `fs::rename` 在 Windows 上會取代已經存在的檔案，所以「確認不存在」和「改名」之間如果有別的程式在目標位置建立檔案，那個檔案會被蓋掉。目標是 `.dew-<run>` 備份暫存資料夾裡的位置，實際發生的機會很低，但寫法本身不安全。

本張單把 `rename_new` 搬到 `ops/files.rs`，讓 `move_aside` 改用它。改完後兩處都不會覆蓋。

### 1. `rename_new` 搬到 `ops/files.rs`

把 `install/finish.rs` 的 `rename_new` 搬到 `ops/files.rs`，放在 `move_aside` 前面，可見度是 `pub(crate)`。內容與文件注釋照搬，只做下列兩項修改：

- 錯誤轉換改用任務單 079 搬到 `crate::ops::remove` 的 `to_io`。原本函式裡的轉換與 `to_io` 完全相同。

  ```rust
  unsafe { MoveFileExW(&from, &to, MOVE_FILE_FLAGS(0)) }.map_err(to_io)
  ```

- 文件注釋最後加一句：「還原時要固定目標資料夾，改用 `undo` 裡以 handle 改名的做法，不使用這個函式。」

`ops/files.rs` 加入需要的 `use`：`windows::Win32::Storage::FileSystem::{MOVE_FILE_FLAGS, MoveFileExW}`、`windows::core::HSTRING`、`crate::ops::remove::to_io`。

### 2. `move_aside` 改用 `rename_new`

`move_aside` 的最後一行 `fs::rename(from, to).map_err(fail)` 改成 `rename_new(from, to).map_err(fail)`。前面用 `symlink_metadata` 確認目標不存在的那一段保留，因為它的錯誤訊息「備份位置已經有東西」比較清楚。函式的文件注釋補一句：「改名不會覆蓋，確認之後才出現在目標位置的東西也不會被蓋掉。」

`move_aside` 的回傳型別、錯誤種類（`InstallError::Move`）都不改。

### 3. `install/finish.rs`

- 刪掉 `rename_new`，改成 `use crate::ops::files::rename_new;`（可以併進現有的 `use crate::ops::files::{…}`）。
- 刪掉不再用到的 `use`，例如 `MOVE_FILE_FLAGS`、`MoveFileExW`、`HSTRING`。
- 呼叫的地方（目前約第 281 行）不改。它依賴錯誤種類 `AlreadyExists` 換下一個編號，`to_io` 轉出來的錯誤種類與原本相同。

### 4. 新增測試

放在 `crates/stub/src/ops/files/tests.rs`：

- `rename_new_目標已經有東西就失敗而且不覆蓋`：
  - 在暫存資料夾建立 `a.txt`（內容 `"A"`）和 `b.txt`（內容 `"B"`）。
  - 呼叫 `rename_new(a, b)`，結果是錯誤，`kind()` 是 `io::ErrorKind::AlreadyExists`。
  - `a.txt` 和 `b.txt` 都還在，內容分別仍是 `"A"`、`"B"`。
- `rename_new_目標不存在就改名`：
  - 建立 `a.txt`（內容 `"A"`），呼叫 `rename_new(a, c)`，`c.txt` 不存在。
  - 結果是 `Ok`，`a.txt` 不在了，`c.txt` 的內容是 `"A"`。

暫存資料夾的建立方式照 `ops/files/tests.rs` 現有測試的寫法。

`move_aside` 檢查之後才出現檔案的情況無法在測試中穩定重現，所以不寫測試，由上面兩個測試證明 `rename_new` 不會覆蓋。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/ops/files.rs`
- `crates/stub/src/ops/files/tests.rs`（只新增兩個測試）
- `crates/stub/src/install/finish.rs`
- `docs/tasks/m5/080-rename-no-replace.md`（這張單，做完填「結果」一節）

## 做完長什麼樣子

- `MoveFileExW` 在 `crates/stub/src` 裡只出現在 `ops/files.rs`。
- `crates/stub/src` 裡沒有任何正式程式碼呼叫 `fs::rename`。可以用 `grep -rn "fs::rename" crates/stub/src` 確認，結果只剩 `rename_new` 文件注釋裡說明 `std::fs::rename` 的那一行，以及測試檔裡的呼叫（如果有）。測試檔裡如果有，列在回報中。
- stub 的測試比 079 完成後多 2 個，全部通過。
- 四個自動檢查全部通過。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
```

stub 的測試約需 3 到 7 分鐘。

## 審查時會特別檢查的地方

- `rename_new` 沒有帶 `MOVEFILE_REPLACE_EXISTING` 和 `MOVEFILE_COPY_ALLOWED`。
- `finish.rs` 換編號的迴圈仍然靠 `AlreadyExists` 判斷。
- 升級的所有停靠點測試仍然通過。它們走過 `move_aside` 的每一條路徑。

## 不要做的事

- 不要改 `undo.rs` 的 `rename_into` 和 `move_back`。
- 不要拿掉 `move_aside` 開頭的存在確認。
- 不要修改既有測試。
- 不要加 `#[allow(...)]`。
- 不要 commit。Opus 審查後才 commit。

## 回報

做完在下面「結果」一節寫出以下內容：

- 改了哪些函式，新增了哪些測試。
- 四個指令的結果，含 stub 通過的測試數量。
- `fs::rename` 的搜尋結果。
- 單子沒有寫到、自己判斷的地方，逐項列出。

## 結果

### 改了什麼

- `ops/files.rs` 新增 `pub(crate) fn rename_new(from: &Path, to: &Path) -> io::Result<()>`，內容與文件注釋照搬自 `install/finish.rs`，錯誤轉換改用 `crate::ops::remove::to_io`，文件注釋最後加上單子指定的那一句。
- `move_aside` 最後一行改為呼叫 `rename_new`，文件注釋補上單子指定的那一句，開頭的存在確認保留。
- `install/finish.rs` 刪除 `rename_new` 與不再使用的 `MOVE_FILE_FLAGS`、`MoveFileExW`、`HSTRING` 的 `use`，並把 `rename_new` 併進 `use crate::ops::files::{…}`。
- `ops/files/tests.rs` 新增 `rename_new_目標已經有東西就失敗而且不覆蓋` 與 `rename_new_目標不存在就改名` 兩個測試，暫存資料夾使用 `TestEnv::new()` 的 `root`。

### 四個指令的結果

- `cargo fmt --check` 通過。
- `cargo clippy --all-targets --locked -- -D warnings` 通過，沒有警告。
- `cargo test --locked --workspace --exclude stub` 全部通過。
- `cargo test --locked -p stub -- --test-threads=1` 通過，單元測試 345 個，與預期相符。

### `fs::rename` 的搜尋結果

`grep -rn "fs::rename" crates/stub/src` 的正式程式碼只剩 `ops/files.rs` 第 279 行的文件注釋。其餘都是測試檔，包含 `undo/tests.rs` 的第 616、933、936、938 行，以及 `uninstall/tests.rs` 的第 506、519 行。

### 自行判斷的地方

- 單子寫「`MoveFileExW` 在 `crates/stub/src` 裡只出現在 `ops/files.rs`」，但 `pending.rs` 也呼叫 `MoveFileExW`。它帶 `MOVEFILE_REPLACE_EXISTING` 等旗標，用途是以寫穿的方式換上標記檔，與本張單無關，所以沒有更動。
- 其餘沒有需要自行判斷的地方。

### 審查

Opus 逐行看過 diff，並在本機重跑四個自動檢查，全部通過，stub 的單元測試有 345 個。審查確認了下列幾點。

- `rename_new` 以 `MOVE_FILE_FLAGS(0)` 呼叫 `MoveFileExW`，沒有帶 `MOVEFILE_REPLACE_EXISTING` 和 `MOVEFILE_COPY_ALLOWED`。
- `to_io` 的轉換與原本 `rename_new` 裡的寫法相同，所以收尾換編號的迴圈仍然以 `AlreadyExists` 判斷。
- `move_aside` 開頭的存在確認保留，錯誤種類仍是 `InstallError::Move`。
- `pending.rs` 也呼叫 `MoveFileExW`，並帶 `MOVEFILE_REPLACE_EXISTING`。它以寫穿的方式換上新的未完成標記，覆蓋舊標記是預期的行為。單子「`MoveFileExW` 只出現在 `ops/files.rs`」這一條寫錯了，實作沒有修改 `pending.rs` 是正確的。
