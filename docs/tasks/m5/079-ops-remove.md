# 079：刪除檔案的底層工具搬到 `ops::remove`，解開 `undo` 與 `ops` 的互相依賴

- 狀態：完成
- 危險區：是
- 建議模型：Sonnet
- 審查：Opus 逐行審查，並在本機跑四個自動檢查
- 依賴：078（兩張單都會改到 `install/` 底下的檔案，要依序做）
- 相關：ADR-0002、ADR-0007、M5 架構檢討的候選 01、任務單 074

## 要做什麼

`crates/stub/src/undo.rs` 除了倒著還原之外，還放著刪除檔案和資料夾的底層工具。其他模組借用這些工具，形成下列依賴：

- `undo.rs` 使用 `crate::ops::registry`。
- `ops/registry.rs` 使用 `crate::undo::{Outcome, Why}`。
- `install/finish.rs` 使用 `crate::undo::{Outcome, Why, delete_empty_dir, delete_file}`。
- `self_delete.rs` 使用 `crate::undo::{final_path, mark_delete}`。

`undo` 與 `ops` 因此互相依賴。本張單新增 `crates/stub/src/ops/remove.rs`，把這些底層工具搬過去。搬完後 `undo` 依賴 `ops`，`ops` 不再依賴 `undo`。

本張單只搬移程式碼，**不改變任何行為**。被搬移的函式內容一字不改，包括注釋。

### 1. 新增 `ops/remove.rs`

檔案開頭的模組注釋寫成：

```rust
//! 刪除檔案和空資料夾的底層工具，還原、收尾和自我刪除共用。
//!
//! 每一個刪除都先以「不跟隨重新導向點」的方式打開目標，確認實際開到的位置就是要刪的路徑，
//! 再用同一個 handle 標記刪除。呼叫的人要先通過允許的根檢查。
```

從 `undo.rs` 原封不動搬進來的項目如下，可見度照下表設定：

| 項目 | 在 `ops::remove` 的可見度 |
|---|---|
| `enum Why` 與它的 `impl fmt::Display` | `pub` |
| `enum Outcome` 與它的 `impl Outcome`、`impl fmt::Display` | `pub` |
| `fn delete_file` | `pub(crate)` |
| `fn delete_empty_dir` | `pub(crate)` |
| `enum Kind` | 私有 |
| `fn remove` | 私有 |
| `fn remove_opened` | 私有 |
| `fn final_path` | `pub(crate)` |
| `fn crc_of` | 私有 |
| `fn mark_delete` | `pub(crate)` |
| `fn to_io` | `pub(crate)` |

各項目需要的 `use`（`std::fs`、`windows` crate 的常數、`crate::roots::{Reject, Rule, opened_matches}`）一起搬過來，只放用得到的。

`ops/mod.rs` 新增 `pub mod remove;`，並把模組注釋改成：

```rust
//! 有副作用的動作（ADR-0002）。`files`、`registry`、`shortcut` 的每個動作都先經過日誌記下來，
//! 才真的去做。`remove` 是刪除的底層工具，本身不記日誌，由呼叫的人負責。
```

### 2. `undo.rs` 留下的內容

`undo.rs` 刪掉上表搬走的項目，保留 `Mode`、`Item`、`Report`、`undo`、`undo_one`、`move_back`、`open_no_follow`、`open_pinned_dir`、`check_opened`、`rename_into`、`remove_uninstall_dir_if_empty`、`remove_install_dir_if_ours`。

- 在 `use` 區加入 `pub use crate::ops::remove::{Outcome, Why};`。`Outcome` 和 `Why` 是 `undo::Report` 的一部分，`main.rs`、`install.rs`、`install/rewind.rs`、`uninstall.rs` 都以 `undo::Outcome` 使用它們，重新匯出後這些檔案不用改。
- 另外 `use crate::ops::remove::{delete_empty_dir, delete_file, final_path, to_io};`，只放實際用到的。
- `undo.rs` 裡原本呼叫私有 `remove` 的三處改成呼叫公開的函式，行為相同：
  - `move_back` 裡的 `remove(path, Kind::File(None))` 改成 `delete_file(path, None)`。
  - `remove_uninstall_dir_if_empty` 和 `remove_install_dir_if_ours` 裡的 `remove(…, Kind::Dir)` 改成 `delete_empty_dir(…)`。
- 檔案開頭模組注釋的第一句「這是整個程式唯一會刪東西的地方。」已經不正確，改成「刪除的底層工具在 [`crate::ops::remove`]。」。其餘注釋不改。
- 不再用到的 `use` 刪掉。

### 3. 其他檔案改 `use`

- `ops/registry.rs`：`use crate::undo::{Outcome, Why};` 改成 `use crate::ops::remove::{Outcome, Why};`。
- `install/finish.rs`：`use crate::undo::{Outcome, Why, delete_empty_dir, delete_file};` 改成 `use crate::ops::remove::{Outcome, Why, delete_empty_dir, delete_file};`。
- `self_delete.rs`：`use crate::undo::{final_path, mark_delete};` 改成 `use crate::ops::remove::{final_path, mark_delete};`。

只改這幾行 `use`，這三個檔案的其他程式碼不改。

### 4. 測試

`undo/tests.rs` 有兩個測試直接呼叫私有的 `remove` 和 `Kind`（約第 529 行和第 537 行）。搬移後它們看不到這兩個項目，改成呼叫行為相同的公開函式：

- `remove(&…, Kind::File(None))` 改成 `delete_file(&…, None)`。
- `remove(&…, Kind::Dir)` 改成 `delete_empty_dir(&…)`。

`undo/tests.rs` 開頭是 `use super::*;`。如果 `delete_file`、`delete_empty_dir` 經由 `undo.rs` 的 `use` 已經看得到，就不用加 `use`。這兩處以外的測試都不改。如果還有其他測試因為搬移而編不過，在回報中列出，並用最小的改動讓它編過，不改變測試的意思。

不新增測試。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/ops/remove.rs`（新增）
- `crates/stub/src/ops/mod.rs`
- `crates/stub/src/undo.rs`
- `crates/stub/src/undo/tests.rs`（只改上面說的兩處）
- `crates/stub/src/ops/registry.rs`（只改 `use`）
- `crates/stub/src/install/finish.rs`（只改 `use`）
- `crates/stub/src/self_delete.rs`（只改 `use`）
- `docs/tasks/m5/079-ops-remove.md`（這張單，做完填「結果」一節）

## 做完長什麼樣子

- `crates/stub/src/ops/` 底下沒有任何檔案寫 `crate::undo`。可以用 `grep -rn "crate::undo" crates/stub/src/ops` 確認，結果是空的。
- `install/finish.rs` 和 `self_delete.rs` 不再從 `crate::undo` 取用 `delete_file`、`delete_empty_dir`、`final_path`、`mark_delete`。
- stub 的測試仍然是 343 個（078 完成後的數量），全部通過。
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

- 搬過去的每一個函式與原本的內容逐字相同。
- `undo.rs` 三處改呼叫 `delete_file`、`delete_empty_dir` 之後，傳給底層的 `Kind` 與原本相同。
- `undo::Outcome`、`undo::Why` 仍然可以從 `main.rs` 使用（`stub::undo::{Outcome, Report}`、`stub::undo::{Item, Why}`）。

## 不要做的事

- 不要改任何函式的內容，也不要改名。
- 不要搬 `move_back`、`open_no_follow`、`open_pinned_dir`、`check_opened`、`rename_into`。它們只有 `undo` 使用，任務單 080 會處理搬檔案的寫法。
- 不要改 `install/finish.rs` 的 `rename_new`，那屬於任務單 080。
- 不要加 `#[allow(...)]`。
- 不要 commit。Opus 審查後才 commit。

## 回報

做完在下面「結果」一節寫出以下內容：

- 搬了哪些項目，各自的可見度。
- 四個指令的結果，含 stub 通過的測試數量。
- 除了單子列出的兩處之外，是否還有測試需要修改。
- 單子沒有寫到、自己判斷的地方，逐項列出。

## 結果

### 搬移的項目

新增的 `ops/remove.rs` 內容逐字取自 `undo.rs`，各項目的可見度如下。

- `enum Why` 與它的 `impl fmt::Display`：`pub`。
- `enum Outcome` 與它的 `impl Outcome`、`impl fmt::Display`：`pub`。
- `delete_file`、`delete_empty_dir`、`final_path`、`mark_delete`：`pub(crate)`。
- `to_io`：原本是私有，依單子改成 `pub(crate)`。
- `enum Kind`、`remove`、`remove_opened`、`crc_of`：私有。

`undo.rs` 以 `pub use crate::ops::remove::{Outcome, Why};` 重新匯出，並另外取用 `delete_empty_dir`、`delete_file`、`final_path`、`to_io`。`ops/mod.rs` 新增 `pub mod remove;` 並更新模組注釋。`ops/registry.rs`、`install/finish.rs`、`self_delete.rs` 只改了 `use` 那一行。

### 四個指令的結果

- `cargo fmt --check`：通過。
- `cargo clippy --all-targets --locked -- -D warnings`：通過，沒有警告。
- `cargo test --locked --workspace --exclude stub`：全部通過。
- `cargo test --locked -p stub -- --test-threads=1`：343 個測試全部通過。

### 其他需要修改的測試

除了單子列出的兩處（`undo/tests.rs` 約第 529 行和第 537 行）之外，沒有其他測試需要修改。

### 自行判斷的地方

- `undo.rs` 的 `use` 區原本的標準庫與 `windows` 匯入，依搬移後實際用到的項目重新整理。`cargo fmt` 沒有改動其他檔案。
- 「做完長什麼樣子」的第一條 `grep -rn "crate::undo" crates/stub/src/ops` 並不是空的。剩下三筆都在測試檔，分別是 `ops/files/tests.rs`、`ops/registry/tests.rs`、`ops/shortcut/tests.rs`，它們使用 `crate::undo::{Mode, undo, Report}` 來做還原驗證。這些檔案不在單子允許修改的範圍內，所以沒有動。正式程式碼底下的 `ops/` 已經沒有任何 `crate::undo`。

### 審查

Opus 逐行比對了搬移前後的程式，並在本機重跑四個自動檢查，全部通過，stub 的單元測試有 343 個。審查確認了下列幾點。

- `ops/remove.rs` 裡的函式與原本 `undo.rs` 裡的內容相同，只有 `to_io` 的可見度改成 `pub(crate)`。
- `undo.rs` 改呼叫 `delete_file`、`delete_empty_dir` 的地方共有七處，比單子列的三處多。`undo_one` 裡的四處原本也直接呼叫私有的 `remove`，單子漏列了。每一處傳給底層的 `Kind` 都與原本相同。
- `ops/` 底下的三個測試檔仍然使用 `crate::undo`，以還原驗證動作的結果。這是測試對 `undo` 的依賴，正式程式碼的 `ops` 已經不依賴 `undo`，所以不修改。單子的驗收條件應限定在正式程式碼。
