# 072：收掉日誌相關的重複小工具

- 狀態：完成
- 危險區：是（改到 `journal/`、`install.rs`、`install/finish.rs`、`uninstall.rs`）
- 建議模型：Sonnet
- 審查：Opus 逐行審查，並在本機跑三個自動檢查
- 依賴：無
- 相關：ADR-0002（日誌）、ADR-0009（解除安裝資料夾）、ADR-0013、CONTEXT.md 的「日誌」「一次執行」「完成紀錄」、M5 架構檢討的候選 01

## 要做什麼

M5 架構檢討發現，日誌相關的幾個小判斷在不同檔案各寫了一份，規則還不完全一樣。本張單只收掉其中兩種，讓之後的 073、074 改起來比較單純。本張單不改變任何安裝、回滾或解除安裝的行為。

### 1. 「每一段都已經完成」的判斷

「跳過已經回滾完（`abort`）的段之後至少剩一段，而且剩下的每一段都已經 `run_commit`」這個判斷目前寫在下列地方：

| 位置 | 目前的寫法 | 本張單怎麼處理 |
|---|---|---|
| `crates/stub/src/install.rs` 的 `is_finished` | `live.peek().is_some() && live.all(\|r\| r.committed)` | 刪除這個函式，呼叫的地方改用 `journal::is_finished` |
| `crates/stub/src/journal/write.rs` 的 `open`（`strict` 分支） | `runs.iter().filter(\|r\| !r.aborted)` 加上同樣的條件 | 改成 `if !super::is_finished(&runs) { return Err(invalid("日誌裡有還沒完成的一段，不能接著寫")); }` |
| `crates/stub/src/uninstall.rs` 的 `in_use_now` | 先收集 `live`，再判斷 `live.is_empty() \|\| live.iter().any(\|r\| !r.committed)` | 改成先 `if !journal::is_finished(&runs) { return Vec::new(); }`，再收集 `live` |
| `crates/stub/src/uninstall.rs` 的 `installed` | 空的和沒完成分成兩種錯誤訊息 | **不改**，因為兩種情況要顯示不同的訊息 |
| `crates/stub/src/install/finish.rs` 的 `finish` | 過濾出 `committed && !aborted` 的段 | **不改**，因為它要的是過濾後的清單，不是判斷 |

在 `crates/stub/src/journal/mod.rs` 的 `live_runs` 之後新增：

```rust
/// 日誌是不是一次裝好的安裝：跳過已經回滾完（`abort`）的段之後至少剩一段，
/// 而且剩下的每一段都已經 `run_commit`（任務單 054）。
pub fn is_finished(runs: &[Run]) -> bool {
    let mut live = live_runs(runs).peekable();
    live.peek().is_some() && live.all(|r| r.committed)
}
```

`write.rs` 的 strict 分支裡，「最後一行寫到一半」的檢查放在 `is_finished` 之前，順序不變。

### 2. 比對路徑用的鍵 `path_key`

目前有三份 `path_key`，規則不一樣：

| 位置 | 規則 |
|---|---|
| `crates/stub/src/install.rs:695`（私有） | 轉小寫、去掉結尾的 `\` |
| `crates/stub/src/install/finish.rs:392`（私有） | `/` 換成 `\`、轉小寫 |
| `crates/stub/src/ops/files.rs:240`（`pub(crate)`） | `/` 換成 `\`、轉小寫 |

本張單只留 `ops/files.rs` 那一份，規則改成三者的聯集：`/` 換成 `\`、轉小寫、去掉結尾所有的 `\`。

```rust
/// 比對路徑用的鍵：`/` 當 `\`、不分大小寫、不管結尾的 `\`（跟允許的根的比對規則一致）。
pub(crate) fn path_key(p: &Path) -> String {
    p.to_string_lossy()
        .replace('/', "\\")
        .to_lowercase()
        .trim_end_matches('\\')
        .to_string()
}
```

刪除 `install.rs` 和 `finish.rs` 裡的兩份，改用 `crate::ops::files::path_key`。

這個改動對三個呼叫的地方都安全，理由如下。實作時要逐一確認，並寫在回報裡。

- `path_key` 只用來把兩個路徑都轉成鍵之後互相比較，或放進同一個 `HashSet`／`HashMap`。兩邊用同一條規則轉換，所以多去掉結尾的 `\` 不會讓原本相等的鍵變得不相等。
- 只有本來就以 `\` 結尾的路徑會受影響。`Path::join` 產生的路徑不會以 `\` 結尾。
- 如果發現有任何一處把 `path_key` 的結果拿去跟「沒有經過 `path_key` 的字串」比較，停下來回報。

### 3. 過時的說明

`crates/stub/src/journal/mod.rs` 開頭的說明和 `FILE_NAME` 的注釋還寫著日誌放在安裝目錄裡。任務單 010 已經把日誌搬到解除安裝資料夾（ADR-0009）。改成：

- 模組說明第二段第一句：「檔案是 `<解除安裝資料夾>\uninstall-journal.jsonl`（ADR-0009）：UTF-8，一行一個 JSON 物件，`\n` 結尾，只往後加。」
- `FILE_NAME` 的注釋：「日誌的檔名，放在解除安裝資料夾裡（ADR-0009）。」

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/journal/mod.rs`
- `crates/stub/src/journal/write.rs`
- `crates/stub/src/journal/tests.rs`（新增測試）
- `crates/stub/src/install.rs`
- `crates/stub/src/install/finish.rs`
- `crates/stub/src/uninstall.rs`
- `crates/stub/src/ops/files.rs`
- `crates/stub/src/ops/files/tests.rs`（新增測試）
- `docs/tasks/m5/072-journal-helpers.md`（這張單，做完填「結果」一節）

## 做完長什麼樣子

- `rg "fn path_key" crates` 只找到 `crates/stub/src/ops/files.rs` 一個結果。
- `rg "fn is_finished\b" crates` 只找到 `crates/stub/src/journal/mod.rs` 一個結果。`install.rs` 的 `is_finished_install` 保留，內容改成呼叫 `journal::is_finished`。
- 既有的測試全部通過，而且不需要修改。
- 下列新測試通過。

### 新增的測試

`crates/stub/src/journal/tests.rs`，用檔案裡既有的方式寫出日誌再讀回來：

| 測試名稱 | 日誌內容 | `is_finished` 預期 |
|---|---|---|
| `已完成_一段_commit` | 一段，有 `run_commit` | `true` |
| `已完成_回滾完的段不算` | 第一段 commit，第二段 `abort` | `true` |
| `未完成_最後一段沒_commit` | 第一段 commit，第二段沒有結尾 | `false` |
| `未完成_全部都回滾完` | 只有一段，以 `abort` 結尾 | `false` |
| `未完成_空的` | 沒有任何段（傳入空的切片） | `false` |

`crates/stub/src/ops/files/tests.rs`：

| 測試名稱 | 輸入 | 預期 |
|---|---|---|
| `路徑鍵_斜線和大小寫` | `C:/Foo/Bar.TXT` 和 `c:\foo\bar.txt` | 兩者的 `path_key` 相等 |
| `路徑鍵_結尾的反斜線` | `C:\Foo\` 和 `C:\Foo` | 兩者的 `path_key` 相等 |

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
```

stub 的測試約需 5 分鐘，不要平行執行。

## 審查重點

- `write.rs` 的 strict 分支：檢查順序、失敗時不改動日誌，這兩點必須和改之前相同。
- `in_use_now` 在日誌讀不出來、沒有完成的段、全部回滾完這三種情況下，仍然回傳空的清單。
- `path_key` 每個呼叫的地方，比較的兩邊是否都經過 `path_key`。

## 不要做的事

- 不要改 `uninstall::installed` 和 `finish::finish` 的判斷。
- 不要改 `undo.rs` 和 `ops/files.rs` 裡的 `crc_of`。兩份的參數型別不同，不在本張單的範圍。
- 不要改任何搬檔案、刪檔案的程式。
- 不要加 `#[allow(...)]`。
- 不要 commit。Opus 審查後才 commit。

## 回報

做完在下面「結果」一節寫出以下內容：

- 改了哪些地方，以及四個指令的結果（通過的測試數量）。
- `path_key` 每個呼叫的地方確認的結果。
- 單子沒有寫到、自己判斷的地方，逐項列出。

## 結果

**改了哪些地方**

- `journal/mod.rs`：在 `live_runs` 之後新增 `is_finished`，並依單子改了模組說明和 `FILE_NAME` 的注釋。
- `journal/write.rs`：`open` 的 strict 分支改成呼叫 `super::is_finished`。「最後一行寫到一半」的檢查仍在前面，順序不變，錯誤訊息不變。
- `uninstall.rs`：`in_use_now` 先判斷 `journal::is_finished`，再收集 `live`。
- `install.rs`：刪除私有的 `is_finished` 和 `path_key`。`is_finished_install` 和第 570 行改呼叫 `journal::is_finished`。`is_free` 和 `find_conflict` 改用 `files::path_key`。
- `install/finish.rs`：刪除私有的 `path_key`，改由 `crate::ops::files` 匯入。
- `ops/files.rs`：`path_key` 改成單子指定的規則（多去掉結尾所有的 `\`）。
- 新增測試：`journal/tests.rs` 五個（`已完成_一段_commit`、`已完成_回滾完的段不算`、`未完成_最後一段沒_commit`、`未完成_全部都回滾完`、`未完成_空的`），`ops/files/tests.rs` 兩個（`路徑鍵_斜線和大小寫`、`路徑鍵_結尾的反斜線`）。

**四個指令的結果**

- `cargo fmt --check`：通過。
- `cargo clippy --all-targets --locked -- -D warnings`：通過，沒有警告。
- `cargo test --locked --workspace --exclude stub`：全部通過（各測試檔的通過數量為 72、12、72、61、7，另有 1 個既有的忽略測試）。
- `cargo test --locked -p stub -- --test-threads=1`：全部通過（306、28、1、6），約 333 秒。既有測試沒有修改。
- `rg "fn path_key"` 只剩 `ops/files.rs`，`fn is_finished` 只剩 `journal/mod.rs`（以 grep 確認）。

**`path_key` 每個呼叫的地方**

- `install.rs` 的 `is_free`：`ours` 的每一項和 `path` 都經過 `path_key` 才比較。
- `install.rs` 的 `find_conflict`：`existing_key` 和候選路徑都經過 `path_key` 才比較。
- `install.rs` 的 `prior_shortcuts`：本來就用 `files::path_key`，兩邊都經過 `path_key`。
- `finish.rs` 的第 2 步：只用來放進同一個 `HashSet` 去重。重複的 `CreateDir` 路徑只差結尾 `\` 時會合併成同一個，指向同一個資料夾，沒有副作用。
- `finish.rs` 的 `is_backup_dir`：`parent` 和兩個安裝目錄都經過 `path_key` 才比較。
- `ops/files.rs` 的 `Recorded::set`、`last`：鍵和查詢都經過 `path_key`。
- `ops/files.rs` 的 `obsolete_candidates`：`wanted`、`prefix` 與 `Recorded` 的鍵都經過 `path_key`。
- 沒有任何一處把 `path_key` 的結果拿去跟沒有經過 `path_key` 的字串比較。

**單子沒寫到、自己判斷的地方**

- `obsolete_candidates` 的 `prefix` 是 `path_key(dest)` 加上 `\`。新規則下，若 `dest` 是磁碟機根目錄（例如 `C:\`），鍵會變成 `c:`，前綴變成 `c:\`，與以前的 `c:\\` 不同。安裝目錄不可能是磁碟機根目錄，所以沒有改，也沒有新增處理。
- 新增的 `journal/tests.rs` 測試共用一個輔助函式 `runs_ending`，由它依序寫出各段日誌再讀回，單子沒有指定這個寫法。
- 在 `finish.rs` 以 `use crate::ops::files::{Recorded, crc_of, path_key}` 匯入，沒有改成 `files::path_key` 的寫法。

### 審查

Opus 逐行審查了 diff，並在本機重跑四個指令，全部通過。`path_key` 的每一個呼叫處都是兩邊一起經過 `path_key` 再比較，或是放進同一個集合，所以多去掉結尾的 `\` 只會讓原本因結尾的 `\` 而比對不到的路徑變成相等。`obsolete_candidates` 的前綴在安裝目錄是磁碟機根目錄時會改變，但安裝目錄不會是磁碟機根目錄，所以維持現狀。刪除、取代與回滾的順序都沒有改變。
