# 076：三條收拾路徑共用同一個「倒回」操作

- 狀態：完成
- 危險區：是
- 建議模型：Sonnet
- 審查：Opus 逐行審查，並在本機跑三個自動檢查
- 依賴：075
- 相關：ADR-0002、ADR-0007、ADR-0013 第 3 點、任務單 009、059、CONTEXT.md 的「回滾」「未完成標記」、M5 架構檢討的候選 02

## 要做什麼

### 範圍的調整

這張單原本也包含「全新安裝和升級共用一輪安裝的骨架」「取消的傳法收成一種」「測試停靠點改成列舉」。075 完成後，Opus 依照目前的程式碼決定把這三項移到任務單 077，這張單只處理收拾的部分。

### 問題

`crates/stub/src/install.rs` 有三個函式負責收拾，共有四條路徑：

| 函式 | 情況 | 做的事 |
|---|---|---|
| `roll_back` | 全新安裝失敗或取消 | 倒著還原全部的段 → 刪日誌 → 刪安裝目錄（這次建的才刪）→ 刪解除安裝資料夾（空了才刪）→ 刪未完成標記 |
| `roll_back_upgrade` | 升級失敗或取消 | 倒著還原這一段 → 寫 `abort` → 刪未完成標記 |
| `cleanup_previous`，日誌只有一段 | 下次開啟安裝檔時收拾沒裝完的全新安裝 | 與 `roll_back` 相同 |
| `cleanup_previous`，日誌有好幾段 | 下次開啟安裝檔時收拾沒裝完的升級 | 與 `roll_back_upgrade` 相同 |

同一件事寫了兩份，兩份之間只差在錯誤怎麼回報。本張單把「倒著還原之後收掉日誌或寫 `abort`」寫成一個共用的函式 `rewind`，四條路徑都呼叫它。每條路徑原本回報的錯誤種類和訊息都保持不變。

### 1. 新增 `crates/stub/src/install/rewind.rs`

`install.rs` 在 `mod state;` 旁邊加上 `mod rewind;`。`drop_uninstall_dir` 從 `install.rs` 搬到這個檔案，內容不變，改成 `pub(super)`。

```rust
//! 倒回：依照日誌倒著還原一次沒完成的安裝，再收掉這次留下的痕跡（ADR-0007、ADR-0013 第 3 點）。
//! 安裝失敗時的回滾，與下次開啟安裝檔時收拾上一次，都呼叫這裡。
//! 未完成標記不在這裡刪，由呼叫的人在 `rewind` 成功之後刪。

use std::fs;
use std::io;
use std::path::Path;

use crate::journal::{self, Run, RunBegin};
use crate::roots::{AllowedRoots, Reject};
use crate::undo::{Mode, Outcome, Report, remove_install_dir_if_ours, remove_uninstall_dir_if_empty, undo};

/// 要倒回的範圍。
pub(super) enum Target<'a> {
    /// 全新安裝：倒著還原 `runs` 全部的段，刪日誌，安裝目錄是這次建的就刪，解除安裝資料夾空了就刪。
    /// `runs` 可以是空的（日誌還沒寫）。`begin` 決定安裝目錄要不要刪。
    Whole { runs: &'a [Run], begin: &'a RunBegin },
    /// 升級：只倒著還原 `run` 這一段，然後在日誌裡寫一行這一段的 `abort`。
    /// 日誌和前面的段都不動，安裝目錄和解除安裝資料夾也不動。
    Last { run: &'a Run },
}

/// 倒回停在哪一步。
#[derive(Debug)]
pub(super) enum Stop {
    /// 倒著還原時有項目沒拆乾淨（`Report::is_clean` 是 `false`）。
    Unclean,
    /// 日誌不在解除安裝資料夾裡，不刪。
    JournalRefused(Reject),
    /// 刪日誌失敗。
    RemoveJournal(io::Error),
    /// 刪安裝目錄有問題（`Outcome::is_problem` 是 `true`）。
    InstallDir(Outcome),
    /// 解除安裝資料夾刪不掉，內容是 `drop_uninstall_dir` 的訊息。
    UninstallDir(String),
    /// 寫 `abort` 失敗。
    WriteAbort(io::Error),
}

/// 倒回沒有做完。`report` 是倒著還原的結果，`stop` 是停下來的那一步。
#[derive(Debug)]
pub(super) struct Failed {
    pub report: Report,
    pub stop: Stop,
}

/// 倒回。成功時回傳倒著還原的結果。
pub(super) fn rewind(journal_path: &Path, roots: &AllowedRoots, target: Target) -> Result<Report, Failed>;

/// 解除安裝資料夾空了就刪，不在也算成功。裡面還有東西就是問題（不該有我們以外的東西）。
pub(super) fn drop_uninstall_dir(roots: &AllowedRoots) -> Result<(), String>;
```

`Reject`、`Outcome`、`Report` 若沒有實作 `Debug`，`Stop` 和 `Failed` 就不要加 `#[derive(Debug)]`，不要為此去改其他檔案。

#### `rewind` 的內容

`Target::Whole { runs, begin }` 依序做下列步驟，任何一步失敗就回傳 `Err(Failed { report, stop })`，後面的步驟不做：

1. `let report = undo(runs, Mode::Rollback, roots);`。`!report.is_clean()` 時回傳 `Stop::Unclean`。
2. `journal_path.exists()` 是 `true` 時，先 `roots.check_in_uninstall_dir(journal_path)`，失敗回傳 `Stop::JournalRefused(r)`。再 `fs::remove_file(journal_path)`，失敗回傳 `Stop::RemoveJournal(e)`。日誌不存在時跳過這一步。
3. `let dir = remove_install_dir_if_ours(begin, roots);`。`dir.is_problem()` 時回傳 `Stop::InstallDir(dir)`。
4. `drop_uninstall_dir(roots)` 失敗時回傳 `Stop::UninstallDir(note)`。
5. 回傳 `Ok(report)`。

`Target::Last { run }` 依序做：

1. `let report = undo(std::slice::from_ref(run), Mode::Rollback, roots);`。`!report.is_clean()` 時回傳 `Stop::Unclean`。
2. `journal::write_abort(journal_path, &run.id)` 失敗時回傳 `Stop::WriteAbort(e)`。
3. 回傳 `Ok(report)`。

`rewind` 不寫任何記錄訊息（`log`、`ctx.say`），訊息由呼叫的人照原本的位置寫。

### 2. 改 `roll_back`

讀回日誌的部分（`fs::symlink_metadata`、`journal::read` 和它們的錯誤處理）不變。`ctx.say("安裝失敗，開始還原");` 之後到 `pending::remove` 之前改成：

```rust
let report = match rewind::rewind(&journal_path, ctx.roots, rewind::Target::Whole { runs: &runs, begin: &begin }) {
    Ok(report) => report,
    Err(rewind::Failed { report, stop }) => {
        let note = match stop {
            rewind::Stop::Unclean => None,
            rewind::Stop::JournalRefused(r) => Some(format!("日誌位置不被允許：{r}")),
            rewind::Stop::RemoveJournal(e) => Some(format!("刪日誌失敗：{e}")),
            rewind::Stop::InstallDir(dir) => Some(format!("安裝資料夾：{dir}")),
            rewind::Stop::UninstallDir(note) => Some(note),
            rewind::Stop::WriteAbort(_) => unreachable!("Whole 不寫 abort"),
        };
        return incomplete(cause, report, note);
    }
};
```

`unreachable!` 只用在這一個不可能發生的組合。如果你認為改成回傳一般的錯誤比較好，在回報中說明，不要自己改。

`pending::remove` 與 `ctx.say("已還原乾淨")` 以及回傳的 `RolledBack` 不變。

### 3. 改 `roll_back_upgrade`

讀日誌與檢查 `runs.len()`、`committed` 的部分不變。`if !ours.aborted { … }` 裡面改成：

```rust
report = match rewind::rewind(&journal_path, ctx.roots, rewind::Target::Last { run: ours }) {
    Ok(report) => report,
    Err(rewind::Failed { report, stop }) => {
        let note = match stop {
            rewind::Stop::Unclean => None,
            rewind::Stop::WriteAbort(e) => Some(format!("寫入 abort 失敗：{e}")),
            rewind::Stop::JournalRefused(_)
            | rewind::Stop::RemoveJournal(_)
            | rewind::Stop::InstallDir(_)
            | rewind::Stop::UninstallDir(_) => unreachable!("Last 只還原和寫 abort"),
        };
        return incomplete(cause, report, note);
    }
};
```

其他部分不變。

### 4. 改 `cleanup_previous`

前面的檢查（標記、日誌路徑、`runs.is_empty()`、`split_last`、段的狀態、`finished` 的處理）都不變。

日誌有好幾段（`!single`）的分支改成：

```rust
let report = rewind::rewind(&journal_path, &roots, rewind::Target::Last { run })
    .map_err(|f| match f.stop {
        rewind::Stop::Unclean => InstallError::PreviousCleanupIncomplete { report: f.report },
        rewind::Stop::WriteAbort(e) => step("寫上次的 abort")(e),
        rewind::Stop::JournalRefused(_)
        | rewind::Stop::RemoveJournal(_)
        | rewind::Stop::InstallDir(_)
        | rewind::Stop::UninstallDir(_) => unreachable!("Last 只還原和寫 abort"),
    })?;
pending::remove(env, app_id).map_err(step("刪未完成標記"))?;
log("上次沒做完的升級已經還原，回到升級之前的狀態");
return Ok(Some(report));
```

日誌只有一段的分支（函式最後）改成：

```rust
let report = rewind::rewind(&journal_path, &roots, rewind::Target::Whole { runs: &runs, begin: &run.begin })
    .map_err(|f| match f.stop {
        rewind::Stop::Unclean => InstallError::PreviousCleanupIncomplete { report: f.report },
        rewind::Stop::JournalRefused(r) => InstallError::Roots(r),
        rewind::Stop::RemoveJournal(e) => step("刪上次的日誌")(e),
        rewind::Stop::InstallDir(dir) => step_msg("收拾上次的安裝資料夾", dir.to_string()),
        rewind::Stop::UninstallDir(n) => step_msg("收拾上次的解除安裝資料夾", n),
        rewind::Stop::WriteAbort(_) => unreachable!("Whole 不寫 abort"),
    })?;
pending::remove(env, app_id).map_err(step("刪未完成標記"))?;
log("上次的安裝已經還原乾淨");
Ok(Some(report))
```

`JournalRefused` 在這裡實際上不會發生，因為函式前面已經用同一個 `roots` 檢查過日誌位置。對應成 `InstallError::Roots(r)`，與前面那次檢查失敗時的錯誤相同。

`drop_marker` 閉包仍然用在「日誌不存在」和「日誌是空的」兩個分支，保留不改，它呼叫的 `drop_uninstall_dir` 改成 `rewind::drop_uninstall_dir`。

### 行為要保持不變的地方

- 四條路徑的操作順序與原本相同：倒著還原 → 刪日誌或寫 `abort` → 刪安裝目錄 → 刪解除安裝資料夾 → 刪未完成標記。
- 任何一步失敗時，後面的步驟都不做，未完成標記留著。
- 每條路徑回報的錯誤種類和訊息與原本相同。
- 記錄訊息的內容和位置與原本相同。
- `cleanup_previous` 只有一段時，原本刪日誌前沒有再檢查一次 `check_in_uninstall_dir`，現在會多檢查一次。函式開頭已經用同一個 `roots` 對同一個路徑檢查過，所以結果相同。
- `cleanup_previous` 只有一段時，原本直接 `fs::remove_file`，日誌不存在時會失敗。現在 `rewind` 在日誌不存在時跳過刪除。這個分支前面已經確認過日誌存在，而且讀得到內容，所以結果相同。

### 5. 測試

既有的回滾、取消、收拾上次的測試都在 `install/tests.rs`，不改斷言，它們是行為不變的主要依據。

新增 `crates/stub/src/install/rewind/tests.rs`（`rewind.rs` 結尾加 `#[cfg(test)] mod tests;`），直接測 `rewind`。用 `crate::env::testing::TestEnv` 建暫存環境，用 `journal::JournalWriter` 寫日誌並用 `journal::read` 讀回。允許的根用 `AllowedRoots::for_run(&t.env, &install_dir, APP)`，`install_dir` 放在 `t.env.programs_dir` 底下，`APP` 是 32 個小寫十六進位字元。日誌放在 `roots.uninstall_dir()` 底下，檔名用 `journal::FILE_NAME`。

| 測試名稱 | 準備 | 呼叫 | 預期 |
|---|---|---|---|
| `全新_倒回後日誌和資料夾都不在` | 建安裝目錄和解除安裝資料夾，開始日誌（`install_dir_created` 是 `true`），記一個 `create_file` 並真的寫出那個檔案，不 commit | `Target::Whole`，`runs` 是讀回的日誌 | `Ok`，那個檔案、日誌、安裝目錄、解除安裝資料夾都不在 |
| `全新_沒有日誌_只刪資料夾` | 建安裝目錄和解除安裝資料夾，不寫日誌 | `Target::Whole`，`runs` 是空的，`begin.install_dir_created` 是 `true` | `Ok`，安裝目錄和解除安裝資料夾都不在 |
| `全新_安裝目錄不是這次建的_留著` | 同第一個，但 `install_dir_created` 是 `false` | `Target::Whole` | `Ok`，日誌不在，安裝目錄還在 |
| `全新_有項目沒拆乾淨_停在還原` | 開始日誌，記一個 `create_file`，寫出檔案後把內容改掉（大小或 CRC32 不同） | `Target::Whole` | `Err`，`stop` 是 `Unclean`，日誌還在 |
| `全新_解除安裝資料夾還有別的檔案_停在解除安裝資料夾` | 同第一個，另外在解除安裝資料夾放一個沒有記錄的檔案 | `Target::Whole` | `Err`，`stop` 是 `UninstallDir`，日誌已經不在 |
| `升級_只倒回最後一段並寫_abort` | 開始日誌並 commit 第一段，用 `JournalWriter::append_run` 開第二段，記一個 `create_file` 並寫出檔案，不 commit | `Target::Last`，`run` 是讀回的第二段 | `Ok`，那個檔案不在，日誌還在，讀回後第二段的 `aborted` 是 `true`，第一段不變，安裝目錄還在 |
| `升級_有項目沒拆乾淨_不寫_abort` | 同上，但寫出檔案後把內容改掉 | `Target::Last` | `Err`，`stop` 是 `Unclean`，讀回後第二段的 `aborted` 是 `false` |

`JournalWriter` 的用法請參考 `install.rs` 的 `run_steps`、`run_upgrade` 與 `journal/tests.rs`，不要改 `journal/`。記項目時用 `ops::recorder::Recorder`，或直接用 `JournalWriter` 的 `record`，兩者擇一，在回報中說明用了哪一個。如果某個情境因為既有的 API 做不到，停下來回報，不要改其他模組。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/install.rs`
- `crates/stub/src/install/rewind.rs`（新增）
- `crates/stub/src/install/rewind/tests.rs`（新增）
- `docs/tasks/m5/076-rewind.md`（這張單，做完填「結果」一節）

## 做完長什麼樣子

- `install.rs` 裡只有 `rewind.rs` 呼叫 `undo(`、`journal::write_abort`、`remove_install_dir_if_ours`。可以用 `grep` 檢查。
- `drop_uninstall_dir` 只在 `rewind.rs` 定義。
- 既有測試全部通過，斷言沒有改。新測試全部通過。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
```

stub 的測試約需 5 到 7 分鐘，不要平行執行。

## 審查重點

- 四條路徑的操作順序，以及每一步失敗時後面的步驟都沒有做。
- 每一種 `Stop` 在四條路徑對應到的錯誤，與原本的錯誤種類和訊息逐一相同。
- 未完成標記只在 `rewind` 成功之後才刪。
- `Target::Last` 不會刪日誌、安裝目錄和解除安裝資料夾。
- `roll_back_upgrade` 在這一段已經 `aborted` 時仍然跳過倒回，只刪標記。

## 不要做的事

- 不要改 `run_steps`、`run_upgrade`、`put_file`、取消的傳法和測試停靠點，那是任務單 077 的範圍。
- 不要改 `undo.rs`、`journal/`、`pending.rs`、`roots.rs`。
- 不要改變倒著還原的順序和「記了但目標不存在就跳過」的規則。
- 不要改既有測試的斷言。
- 不要加 `#[allow(...)]`。
- 不要 commit。Opus 審查後才 commit。

## 回報

做完在下面「結果」一節寫出以下內容：

- 改了哪些地方，以及四個指令的結果（通過的測試數量）。
- 有沒有用到 `unreachable!`，用在哪裡。
- 單子沒有寫到、自己判斷的地方，逐項列出。

## 結果

**改了什麼**

- 新增 `crates/stub/src/install/rewind.rs`，內容照單子的簽章：`Target`、`Stop`、`Failed`、`rewind`，並把 `drop_uninstall_dir` 搬進來。`Stop` 和 `Failed` 都加了 `#[derive(Debug)]`，因為 `Reject`、`Outcome`、`Report` 都已經實作 `Debug`。
- `install.rs` 加上 `mod rewind;`，`roll_back`、`roll_back_upgrade` 和 `cleanup_previous` 的兩個分支都改呼叫 `rewind::rewind`。`install.rs` 裡已經沒有 `undo(`、`journal::write_abort`、`remove_install_dir_if_ours` 和 `drop_uninstall_dir` 的定義。
- 新增 `crates/stub/src/install/rewind/tests.rs`，共 7 個測試，名稱與單子的表相同。記項目時用的是 `ops::recorder::Recorder`。

**四個指令的結果**

- `cargo fmt --check`：通過。
- `cargo clippy --all-targets --locked -- -D warnings`：通過。
- `cargo test --locked --workspace --exclude stub`：通過。
- `cargo test --locked -p stub -- --test-threads=1`：通過。stub 的單元測試 341 個全過（含新增的 7 個），整合測試 28、1、6 個全過。

**`unreachable!` 的位置**

- `roll_back`：`Stop::WriteAbort(_)`（`Whole` 不寫 abort）。
- `roll_back_upgrade`：`JournalRefused`、`RemoveJournal`、`InstallDir`、`UninstallDir` 四種（`Last` 只還原和寫 abort）。
- `cleanup_previous` 有好幾段的分支：同樣四種。
- `cleanup_previous` 只有一段的分支：`Stop::WriteAbort(_)`。

**單子沒寫到、自己判斷的地方**

1. `install/tests.rs` 透過 `use super::*` 取用 `Outcome`，而 `install.rs` 的 import 改完之後，正式程式不再用到 `Outcome`，測試因此編不過。我在 `install.rs` 加了 `#[cfg(test)] use crate::undo::Outcome;`，並寫了注釋，沒有改 `install/tests.rs`。
2. 單子的測試「有項目沒拆乾淨」寫的是把檔案內容改掉。回滾模式（`Mode::Rollback`）刪 `create_file` 時不比對大小和 CRC32，內容改掉並不會讓還原失敗。我改成用 `share_mode(0)` 開著那個檔案，讓刪除因共用違規而失敗，兩個「沒拆乾淨」的測試都這樣做。
3. 測試的 `Fixture` 把 `TestEnv` 放在欄位 `_t`，只為了讓暫存環境活到測試結束，避免未讀欄位的警告，沒有加 `#[allow]`。
4. `cleanup_previous` 的 `drop_marker` 閉包內的呼叫改成 `rewind::drop_uninstall_dir`，`cargo fmt` 重排了幾處換行，邏輯沒有變。

### 審查

Opus 逐行審查了 diff，並在本機重跑四個指令，全部通過（stub 本體 341 個測試）。四條路徑的操作順序與原本相同，任何一步失敗時後面的步驟都不做，未完成標記只在 `rewind` 成功之後才刪。每一種 `Stop` 對應到的錯誤種類和訊息都與原本逐一相同。`roll_back_upgrade` 在這一段已經 `aborted` 時仍然跳過倒回。

單子原本要求「沒拆乾淨」的測試以改掉檔案內容來製造。回滾模式刪除 `create_file` 時不比對大小和 CRC32，所以這個做法無效，是單子寫錯。實作改以不共用的方式開著那個檔案，讓刪除失敗，這個做法正確。`install.rs` 為了讓 `install/tests.rs` 繼續透過 `super::*` 取用 `Outcome`，加了一行只在測試時編譯的 `use`，這是單子限制不能改 `install/tests.rs` 造成的，可以接受。
