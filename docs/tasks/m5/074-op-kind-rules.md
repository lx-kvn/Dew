# 074：日誌項目種類共用的問題由 `Op` 回答

- 狀態：完成
- 危險區：是
- 建議模型：Sonnet
- 審查：Opus 逐行審查，並在本機跑三個自動檢查
- 依賴：073
- 相關：ADR-0002、ADR-0013、任務單 052～054、059、CONTEXT.md 的「日誌項目」「備份暫存資料夾」、M5 架構檢討的候選 01

## 要做什麼

### 問題

`journal::Op` 有七種項目。程式裡有好幾個地方各自用 `match` 或 `let ... else` 挑出其中幾種，再取出路徑、大小、CRC32 或備份位置。這些地方大多用 `_ => {}`、`else { continue }` 略過其他種類，所以以後新增一種項目時，編譯器不會提醒這些地方要不要處理它。另外，`journal/read.rs` 手寫了一份所有項目名稱的字串清單，與 `Op::name` 重複，新增種類時兩邊要一起改。

本張單把「跨模組重複問的問題」收進 `Op` 的方法。這些方法一律以窮舉的 `match` 寫成，不使用 `_`，新增種類時只要改 `journal/mod.rs`，編譯器就會要求每個方法決定新種類的答案。

### 這次的範圍

Opus 依 073 完成後的程式碼檢查過每一個依種類分支的地方，決定如下：

| 位置 | 處理方式 | 理由 |
|---|---|---|
| `journal/read.rs` 的名稱清單 | 改用 `Op::NAMES` | 與 `Op::name` 重複 |
| `ops/files.rs` 的 `Recorded::from_runs` | 改用 `Op::file_content` | 用 `_ => {}` 略過其他種類 |
| `uninstall.rs` 的 `files_to_check` | 改用 `Op::written` | 用 `if let` 略過其他種類 |
| `uninstall.rs` 的 `uninstall` 裡整理 `kept_files` 的迴圈（約第 255 行） | 改用 `Op::written` | 用 `_ => {}` 略過其他種類 |
| `install/finish.rs` 的 `finish` 第 1 步（約第 106 行） | 改用 `Op::moved_aside` | 用 `let ... else` 略過其他種類 |
| `install/finish.rs` 的 `should_keep`（約第 224 行） | 改用 `Op::moved_aside` | 同上 |
| `journal/mod.rs` 的 `Op::check` | 不改 | 已經是窮舉 |
| `roots.rs` 的 `check_op`、`undo.rs` 的 `undo_one` | 不改 | 已經是窮舉，而且每一種的處理方式本來就不同 |
| `uninstall.rs` 的 `split`、`main.rs` 的 `left_over` | 不改 | 已經是窮舉 |
| `install.rs` 的 `prior_shortcuts`、`finish.rs` 第 2 步只挑 `CreateDir` | 不改 | 只關心特定一兩種，新種類不會屬於它們 |
| `install/finish.rs` 第 1 步之外、`should_keep` 裡 `matches!(op, Op::RemoveFile { .. })` 的判斷 | 不改 | 這是「搬走的是捷徑」的特定規則 |

架構檢討時列出的另外三件事不在這張單：`undo.rs` 的刪除小工具被 `ops` 借用造成的循環依賴、三種搬檔案的寫法、測試輔助函式的重複。這三件記在路線圖，之後另外拆單。

### 1. `crates/stub/src/journal/mod.rs`

在 `impl Op` 裡新增下列項目。每個方法都用窮舉的 `match` 寫，**不可以使用 `_`**。

```rust
/// 所有種類在日誌裡的 `op` 名稱，順序與列舉的宣告順序相同。讀日誌時用來判斷一行是不是動作。
pub const NAMES: [&'static str; 7] = [
    "create_dir",
    "create_file",
    "reg_create_key",
    "reg_set_value",
    "create_shortcut",
    "replace_file",
    "remove_file",
];

/// 這一項之後，日誌認為這個檔案路徑上應該是什麼內容。
///
/// - `create_file`、`replace_file`：`Some((path, Some((size, crc32))))`，內容是新寫的檔案。
/// - `remove_file`：`Some((path, None))`，檔案已經被搬走。
/// - `create_dir`、`create_shortcut`、`reg_create_key`、`reg_set_value`：`None`。
///   捷徑沒有記錄大小和 CRC32，所以不算。
pub fn file_content(&self) -> Option<(&Path, Option<(u64, u32)>)>;

/// 這一項寫進去的檔案和它的大小、CRC32：`create_file`、`replace_file` 才有，其他都是 `None`。
/// 等於 `file_content` 的內層是 `Some` 的情況。
pub fn written(&self) -> Option<(&Path, u64, u32)>;

/// 這一項把原本的檔案搬到哪裡：`replace_file`、`remove_file` 回傳 `Some((path, backup))`，其他都是 `None`。
pub fn moved_aside(&self) -> Option<(&Path, &Path)>;
```

`written` 可以用 `file_content` 實作，也可以自己窮舉，兩種都可以，但不可以用 `_`。如果 `use std::path::Path` 還沒匯入，加上去。

### 2. `crates/stub/src/journal/read.rs`

把下面這段：

```rust
"create_dir" | "create_file" | "reg_create_key" | "reg_set_value" | "create_shortcut"
| "replace_file" | "remove_file" => {
```

改成：

```rust
name if Op::NAMES.contains(&name) => {
```

分支內容不變。`match` 的對象是 `op.as_str()`，若借用規則需要調整，只能調整寫法，不能改變判斷結果。未知名稱仍然回傳 `JournalError::UnknownOp`。

### 3. `crates/stub/src/ops/files.rs` 的 `Recorded::from_runs`

```rust
for op in &run.ops {
    if let Some((path, content)) = op.file_content() {
        r.set(path, content);
    }
}
```

結果必須與原本完全相同：`create_file`、`replace_file` 記新的大小和 CRC32，`remove_file` 記成 `None`，其他略過。

### 4. `crates/stub/src/uninstall.rs`

1. `files_to_check`：`if let Op::CreateFile { path, .. } | Op::ReplaceFile { path, .. } = op` 改成 `if let Some((path, _, _)) = op.written()`。後面的條件（還沒列過、現在是一般檔案）不變。`files.contains(path)` 和 `files.push(path.clone())` 因為 `path` 型別變成 `&Path`，要改成 `files.iter().any(|f| f == path)` 和 `files.push(path.to_path_buf())`。
2. `uninstall` 裡整理 `kept_files`、`kept_dirs` 的迴圈改成：

   ```rust
   for item in &report.items {
       match &item.outcome {
           Outcome::Kept(Why::Modified) => {
               if let Some((path, _, _)) = item.op.written() {
                   push(&mut kept_files, path);
               }
           }
           Outcome::Kept(Why::NotEmpty) => {
               if let Op::CreateDir { path } = &item.op {
                   push(&mut kept_dirs, path);
               }
           }
           _ => {}
       }
   }
   ```

   `push` 的參數型別若需要從 `&PathBuf` 改成 `&Path`，一起改，函式內 `list.contains(p)` 改成 `list.iter().any(|x| x == p)`、`list.push(p.clone())` 改成 `list.push(p.to_path_buf())`。這裡的 `_ => {}` 是對 `Outcome` 窮舉，不是對 `Op`，可以保留。後面 `push(&mut kept_dirs, &first.install_dir)` 也要能編譯。

### 5. `crates/stub/src/install/finish.rs`

1. `finish` 第 1 步：

   ```rust
   let Some((path, backup)) = op.moved_aside() else {
       continue;
   };
   ```

   `Job` 的 `path`、`backup` 欄位型別若是 `&PathBuf`，改成 `&Path`，用到它們的地方跟著調整。不可以改變處理的順序和 `gate`、`n` 的計數。
2. `should_keep`：

   ```rust
   let Some((path, _)) = op.moved_aside() else {
       return Err(io::Error::other("不是備份的項目"));
   };
   ```

   後面的邏輯不變，包括 `matches!(op, Op::RemoveFile { .. })` 和 `if let Op::ReplaceFile { size, crc32, .. } = op`。

### 行為不變

本張單是重構。任何刪除、搬移、還原、保留的結果和順序都不可以改變。既有測試的斷言都不可以改。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/journal/mod.rs`
- `crates/stub/src/journal/read.rs`
- `crates/stub/src/journal/tests.rs`（新增測試）
- `crates/stub/src/ops/files.rs`
- `crates/stub/src/uninstall.rs`
- `crates/stub/src/install/finish.rs`
- `docs/tasks/m5/074-op-kind-rules.md`（這張單，做完填「結果」一節）

## 做完長什麼樣子

- `journal/read.rs` 裡不再出現 `"create_dir" |` 這樣的名稱清單。
- `file_content`、`written`、`moved_aside` 的 `match` 裡沒有 `_`。
- 上表標為「改用」的六個地方都改好，標為「不改」的地方沒有被修改。
- 既有測試全部通過，斷言沒有改。
- 下列新測試通過。

### 新增的測試

全部放在 `crates/stub/src/journal/tests.rs`，使用檔案裡既有的 `every_op(dir)`，它會回傳七種項目各至少一個。

| 測試名稱 | 驗證的內容 |
|---|---|
| `名稱清單_涵蓋每一種` | `every_op` 的每一項，`Op::NAMES.contains(&op.name())` 都成立；`every_op` 出現過的名稱去掉重複後正好是 7 個，與 `Op::NAMES` 的集合相等 |
| `名稱清單_與日誌裡寫的一樣` | `every_op` 的每一項用 `serde_json::to_value` 轉成 JSON，`"op"` 欄位的字串等於 `op.name()` |
| `名稱清單_讀得回來` | 用 `JournalWriter` 把 `every_op` 全部記進一段並 commit，再用 `read` 讀回，讀回的項目與寫入的相等（如果既有測試已經涵蓋這件事，這個測試可以省略，並在回報說明是哪一個既有測試） |
| `檔案內容_每一種` | 對 `every_op` 的每一項檢查 `file_content()`：`CreateFile` 和 `ReplaceFile` 回傳自己的路徑與 `Some((size, crc32))`；`RemoveFile` 回傳自己的路徑與 `None`；其他四種回傳 `None` |
| `寫入的檔案_每一種` | 對每一項檢查 `written()`：`CreateFile`、`ReplaceFile` 回傳自己的路徑、大小、CRC32，其他回傳 `None` |
| `搬走的檔案_每一種` | 對每一項檢查 `moved_aside()`：`ReplaceFile`、`RemoveFile` 回傳自己的 `path` 和 `backup`，其他回傳 `None` |

測試裡判斷種類可以用 `match`，但要窮舉七種，不用 `_`，這樣新增種類時測試也會編譯失敗、提醒補上。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
```

stub 的測試約需 5 到 7 分鐘，不要平行執行。

## 審查重點

- `Recorded::from_runs` 的結果與原本相同，特別是 `remove_file` 仍然記成 `None`、捷徑仍然不記。
- `finish` 第 1 步處理的項目、順序與 `gate` 的計數不變。
- `uninstall` 回報的 `kept_files`、`kept_dirs` 內容與順序不變，同一個路徑仍然只列一次。
- `files_to_check` 回傳的檔案與順序不變。
- 三個新方法的 `match` 都是窮舉。

## 不要做的事

- 不要改 `undo.rs`、`roots.rs`、`install.rs`、`main.rs`、`uninstall.rs` 的 `split`。
- 不要改日誌的格式或任何項目的欄位。
- 不要加 `#[allow(...)]`。
- 不要 commit。Opus 審查後才 commit。

## 回報

做完在下面「結果」一節寫出以下內容：

- 改了哪些地方，以及四個指令的結果（通過的測試數量）。
- `Job`、`push` 等因為型別從 `&PathBuf` 改成 `&Path` 而調整的地方。
- 單子沒有寫到、自己判斷的地方，逐項列出。

## 結果

### 改了哪些地方

- `journal/mod.rs`：新增 `Op::NAMES`、`file_content`、`written`、`moved_aside`。三個方法的 `match` 都窮舉七種項目，沒有使用 `_`。`written` 以 `file_content` 實作，內層的 `match` 也窮舉。匯入改為 `use std::path::{Path, PathBuf}`。
- `journal/read.rs`：名稱清單改為 `name if Op::NAMES.contains(&name)`。
- `ops/files.rs`：`Recorded::from_runs` 改用 `op.file_content()`。
- `uninstall.rs`：`files_to_check` 與整理 `kept_files`、`kept_dirs` 的迴圈改用 `Op::written`。
- `install/finish.rs`：`finish` 第 1 步與 `should_keep` 改用 `Op::moved_aside`。
- `journal/tests.rs`：新增 `名稱清單_涵蓋每一種`、`名稱清單_與日誌裡寫的一樣`、`檔案內容_每一種`、`寫入的檔案_每一種`、`搬走的檔案_每一種`。

### 四個指令的結果

- `cargo fmt --check`：通過。
- `cargo clippy --all-targets --locked -- -D warnings`：通過，沒有警告。
- `cargo test --locked --workspace --exclude stub`：全部通過，沒有失敗。
- `cargo test --locked -p stub -- --test-threads=1`：stub 主要測試 320 個通過，0 個失敗。其餘測試目標也都通過。

### 型別調整

- `Job` 的 `path`、`backup` 原本就是 `&Path`，不需要調整。
- `uninstall` 裡的 `push` 參數由 `&PathBuf` 改為 `&Path`，內部改為 `list.iter().any(|x| x == p)` 與 `list.push(p.to_path_buf())`。`push(&mut kept_dirs, &first.install_dir)` 可以直接編譯。
- `files_to_check` 改為 `files.iter().any(|f| f == path)` 與 `files.push(path.to_path_buf())`。

### 自己判斷的地方

- 單子允許省略 `名稱清單_讀得回來`。既有測試 `來回_每種_op` 已經把 `every_op` 全部寫入日誌、讀回並比對，所以只在 `tests.rs` 留下一行注釋說明，沒有新增測試。
- 新測試需要一個絕對路徑給 `every_op`，所以以 `cfg!(windows)` 選擇 `C:\x` 或 `/x`。這些路徑只用來比對，不會碰檔案系統。
- `file_content` 的回傳型別在 `match` 分支內使用 `path.as_path()`，以符合 `&Path`。
- 執行 `cargo fmt` 後，格式只套用在本張單改過的檔案。

### 審查

Opus 逐行審查了 diff，並在本機重跑四個指令，全部通過（stub 本體 320 個測試）。`Recorded::from_runs` 仍然把 `remove_file` 記成 `None`、不記捷徑。`finish` 第 1 步處理的項目、順序與 `gate` 的計數不變。`kept_files`、`kept_dirs` 與 `files_to_check` 的內容和順序不變。三個新方法的 `match` 都是窮舉。省略 `名稱清單_讀得回來` 的理由成立，既有的 `來回_每種_op` 已經涵蓋寫入後讀回。
