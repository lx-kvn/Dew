# 073：先記再做都經過同一個入口，記之前一律檢查允許的根

- 狀態：待做
- 危險區：是
- 建議模型：Sonnet
- 審查：Opus 逐行審查，並在本機跑三個自動檢查
- 依賴：072（兩張單都改 `install.rs`，照順序做）
- 相關：ADR-0002（日誌、先記再做）、任務單 004（允許的根）、任務單 058、059、064、CONTEXT.md 的「先記再做」「允許的根」、M5 架構檢討的候選 01

## 要做什麼

### 問題

「先記再做」目前沒有共用的入口。每個會寫東西的地方都自己拿 `JournalWriter`，自己呼叫 `record`，再自己動手：

| 寫入的地方 | 記之前有沒有檢查允許的根 |
|---|---|
| `ops/files.rs` 的 `FileInstaller::install_all`（全新安裝的檔案和資料夾） | **沒有** |
| `ops/files.rs` 的 `FileInstaller::upgrade_all`、`remove_obsolete`（升級） | 有，透過 `Upgrade::guard` 閉包 |
| `install.rs` 的 `write_uninstall_exe`、`write_new_file`（全新安裝的 uninstall.exe 和圖示） | **沒有** |
| `install.rs` 的 `put_file`（升級時的 uninstall.exe 和圖示） | 有，直接呼叫 `check_op` |
| `install.rs` 的 `run_upgrade` 第 3 步（備份暫存資料夾）、移除舊捷徑 | 有，直接呼叫 `check_op` |
| `ops/registry.rs` 的 `RegistryWriter`（全新安裝和升級的登錄表） | **沒有** |
| `ops/shortcut.rs` 的 `create_shortcut`（全新安裝和升級的捷徑） | **沒有** |

還原時 `undo.rs` 的 `undo_one` 每一項都會再檢查一次，所以目前不會刪到允許的根以外的東西。但寫入這一端的保護只做了一半，而且要靠每個寫入的地方各自記得。

### 改法

新增一個型別 `Recorder`，它是「先記」唯一的入口。它把 `JournalWriter` 和 `AllowedRoots` 包在一起，`record` 時先逐項檢查允許的根，整批都通過才寫進日誌。所有正式程式中會寫日誌項目的地方都改成拿 `Recorder`，不再直接拿 `JournalWriter`。

`JournalWriter` 本身不改。`begin`、`append_run`、`commit`、`write_abort` 仍然直接用 `JournalWriter`。測試仍然可以直接用 `JournalWriter::record` 寫出不合法的日誌，用來測還原時的拒絕。

### 1. 新增 `crates/stub/src/ops/recorder.rs`

```rust
//! 先記再做的入口（ADR-0002）：每一項先通過允許的根檢查，整批都通過才寫進日誌。
//!
//! 正式程式裡要記日誌項目，一律透過 [`Recorder::record`]，不直接呼叫 `JournalWriter::record`。

use std::fmt;
use std::io;

use crate::journal::{JournalWriter, Op};
use crate::roots::{AllowedRoots, Reject};

/// 寫日誌項目的唯一入口。
pub struct Recorder<'j, 'r> {
    journal: &'j mut JournalWriter,
    roots: &'r AllowedRoots,
}

impl<'j, 'r> Recorder<'j, 'r> {
    pub fn new(journal: &'j mut JournalWriter, roots: &'r AllowedRoots) -> Self;

    /// 這一段的識別碼（`JournalWriter::run_id`）。
    pub fn run_id(&self) -> &str;

    /// 先逐項呼叫 `roots.check_op(op, run_id)`。任何一項被拒，整批都不寫，回傳
    /// `RecordError::Refused`。全部通過才呼叫 `JournalWriter::record`，它失敗時回傳
    /// `RecordError::Journal`。空的批次直接回傳 `Ok(())`，不檢查也不寫。
    pub fn record(&mut self, batch: &[Op]) -> Result<(), RecordError>;
}

#[derive(Debug)]
pub enum RecordError {
    /// 有一項沒有通過允許的根檢查。日誌沒有被寫入任何東西。
    Refused(Reject),
    /// 寫日誌失敗。
    Journal(io::Error),
}
```

`RecordError` 要實作下列 trait：

- `fmt::Display`：`Refused(r)` 輸出 `動作沒有通過允許的根檢查：{r}`，`Journal(e)` 輸出 `記日誌失敗：{e}`。
- `std::error::Error`：`source()` 在 `Journal(e)` 時回傳 `Some(e)`，在 `Refused` 時回傳 `None`。
- `From<RecordError> for io::Error`：`Refused(r)` 轉成 `io::Error::new(io::ErrorKind::PermissionDenied, format!("動作沒有通過允許的根檢查：{r}"))`，`Journal(e)` 直接回傳 `e`。這讓回傳 `io::Result` 的 `RegistryWriter` 和 `create_shortcut` 可以繼續用 `?`。

`crates/stub/src/ops/mod.rs` 加上 `pub mod recorder;`。

### 2. `crates/stub/src/ops/files.rs`

1. `FileInstaller` 的欄位 `journal: &'a mut JournalWriter` 改成 `recorder: &'a mut Recorder<'j, 'r>`，`FileInstaller::new` 的第一個參數跟著改。生命週期參數依編譯器的需要加，回報時寫出最後的簽章。
2. `install_all`、`upgrade_all`、`remove_obsolete` 裡每個 `self.journal.record(...)` 改成 `self.recorder.record(...)`，錯誤用下面的函式轉換：

   ```rust
   fn record_err(e: RecordError) -> InstallError {
       match e {
           RecordError::Refused(r) => InstallError::Refused { why: r.to_string() },
           RecordError::Journal(source) => InstallError::Journal { source },
       }
   }
   ```

3. 刪除 `Upgrade::guard` 欄位和它的文件注釋。`upgrade_all`（約第 610 行）和 `remove_obsolete`（約第 706 行）原本呼叫 `(up.guard)(…)` 的地方刪除，檢查改由 `Recorder` 負責。`upgrade_all` 的文件注釋「每一批的動作都先通過 `up.guard`（允許的根檢查）才記日誌」改成「每一批的動作都由 `Recorder` 先檢查允許的根才記日誌」。
4. 檢查原本 `guard` 被呼叫的位置與 `record` 之間有沒有其他動作。如果 `guard` 原本是在 `record` 之前、而且中間沒有任何副作用，直接刪除即可。如果中間有副作用（例如建資料夾或搬檔案），停下來回報。

### 3. `crates/stub/src/ops/registry.rs`

`RegistryWriter` 的欄位 `journal: &'a mut JournalWriter` 改成 `recorder: &'a mut Recorder<'j, 'r>`，`RegistryWriter::new` 的參數跟著改。`self.journal.record(...)?` 改成 `self.recorder.record(...)?`。這兩個地方回傳 `io::Result`，靠 `From<RecordError> for io::Error` 轉換，不需要另外處理。

### 4. `crates/stub/src/ops/shortcut.rs`

`create_shortcut` 的參數 `journal: &mut JournalWriter` 改成 `recorder: &mut Recorder`，`journal.record(...)?` 改成 `recorder.record(...)?`。

### 5. `crates/stub/src/install.rs`

1. 新增錯誤轉換函式，放在 `step_msg` 之後：

   ```rust
   /// `Recorder::record` 的錯誤：被允許的根拒絕就是 `InstallError::Roots`，其他照 `step`。
   fn record_step(name: &'static str) -> impl FnOnce(RecordError) -> InstallError {
       move |e| match e {
           RecordError::Refused(r) => InstallError::Roots(r),
           RecordError::Journal(e) => step(name)(e),
       }
   }
   ```

2. `run_steps`（全新安裝）：`JournalWriter::begin` 成功、設好測試用的 `fail_record_at` 之後，先取出 `let roots = ctx.roots;`，再建立 `let mut rec = Recorder::new(&mut w, roots);`。第 8～11 步原本傳 `&mut w` 的地方（`FileInstaller::new`、`write_uninstall_exe`、`write_new_file`、`write_registry`、`create_shortcut`）全部改傳 `&mut rec`。第 12 步 `w.commit()` 之前讓 `rec` 結束（離開區塊或 `drop(rec)`）。更新未完成標記用的 `w.run_id()` 維持在建立 `rec` 之前取得。
3. `run_upgrade`（升級）：`JournalWriter::append_run` 成功之後同樣建立 `rec`。
   - 第 3 步（備份暫存資料夾）：刪除 `roots.check_op(&op, &run_id).map_err(InstallError::Roots)?;`，`w.record(&[op]).map_err(step("記備份資料夾"))?` 改成 `rec.record(&[op]).map_err(record_step("記備份資料夾"))?`。
   - 刪除 `let mut guard = …` 閉包，以及兩個 `Upgrade { … }` 裡的 `guard` 欄位。
   - 移除舊捷徑（約第 1419 行）：同第 3 步的改法，`what` 是 `"記移除舊捷徑"`。
   - 其他原本傳 `&mut w` 的地方改傳 `&mut rec`。
   - `w.commit()` 之前讓 `rec` 結束。
4. `put_file`：第一個參數改成 `rec: &mut Recorder`。刪除 `p.roots.check_op(&op, p.run).map_err(InstallError::Roots)?;`，`w.record(&[op]).map_err(step(what))?` 改成 `rec.record(&[op]).map_err(record_step(what))?`。如果 `PutFile` 的 `roots`、`run` 欄位因此不再被使用，刪除這兩個欄位，建立 `PutFile` 的地方也跟著改。
5. `write_registry`、`write_uninstall_exe`、`write_new_file` 的 `w: &mut JournalWriter` 參數改成 `rec: &mut Recorder`。`write_uninstall_exe`、`write_new_file` 裡的 `w.record(...).map_err(step(…))` 改成 `rec.record(...).map_err(record_step(…))`。
6. 全新安裝改完之後，被拒的錯誤型別是 `InstallError::Roots`，與升級一致。

### 執行順序不變

每一個寫入的地方，順序都必須維持「檢查允許的根 → 寫進日誌並存進硬碟 → 動手」。本張單只是把第一步從各處搬進 `Recorder::record`，不可以讓任何動作提前到 `record` 成功之前。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/ops/recorder.rs`（新增）
- `crates/stub/src/ops/recorder/tests.rs`（新增，`recorder.rs` 結尾以 `#[cfg(test)] mod tests;` 引入）
- `crates/stub/src/ops/mod.rs`
- `crates/stub/src/ops/files.rs`
- `crates/stub/src/ops/files/tests.rs`
- `crates/stub/src/ops/registry.rs`
- `crates/stub/src/ops/registry/tests.rs`
- `crates/stub/src/ops/shortcut.rs`
- `crates/stub/src/ops/shortcut/tests.rs`
- `crates/stub/src/install.rs`
- `crates/stub/src/install/tests.rs`（只在建立寫入者的地方需要改成 `Recorder` 時修改）
- `docs/tasks/m5/073-recorder-checks-roots.md`（這張單，做完填「結果」一節）

`undo.rs`、`uninstall.rs`、`roots.rs`、`journal/` 都不要改。測試檔裡原本直接呼叫 `JournalWriter::record` 寫日誌的輔助函式（例如 `undo/tests.rs`、`uninstall/tests.rs`）不要改，它們需要繞過檢查才能寫出不合法的日誌。

## 做完長什麼樣子

- 在 `crates/stub/src` 底下，排除所有 `tests.rs` 之後，`\.record\(` 只出現在 `ops/recorder.rs`（`JournalWriter::record` 的定義在 `journal/write.rs`，也算在內）。可以用 `rg "\.record\(" crates/stub/src --glob '!**/tests.rs'` 確認。
- 正式程式裡 `check_op` 只剩 `ops/recorder.rs` 和 `undo.rs` 兩處呼叫。
- `Upgrade` 沒有 `guard` 欄位。
- 既有的測試全部通過。測試裡需要改的只有「建立寫入者」那幾行，斷言都不改。
- 下列新測試通過。

### 新增的測試

`crates/stub/src/ops/recorder/tests.rs`。每個測試用 `TestEnv::new()` 建環境，安裝目錄是 `t.env.programs_dir.join("Foo")`（先建立），`AllowedRoots::for_run(&t.env, &install_dir, APP_ID)`，日誌用 `JournalWriter::begin` 寫在測試的暫存資料夾裡。`APP_ID` 用 32 個小寫十六進位字元。

| 測試名稱 | 情境 | 預期 |
|---|---|---|
| `通過的項目照寫進日誌` | `record(&[CreateDir { install_dir/"a" }])` | 回傳 `Ok(())`；`journal::read` 讀回來，這一段的 `ops` 正好是那一項 |
| `有一項被拒_整批都不寫` | `record(&[CreateDir { install_dir/"a" }, CreateFile { t 的暫存根目錄/"外面.txt", size: 0, crc32: 0 }])` | 回傳 `Err(RecordError::Refused(_))`；讀回來這一段的 `ops` 是空的 |
| `被拒時錯誤寫出目標` | 同上 | `Refused(r)` 的 `r.target` 含有 `外面.txt` |
| `空的批次不寫` | `record(&[])` | `Ok(())`；`ops` 是空的 |
| `轉成_io_Error_是_PermissionDenied` | 把上面被拒的錯誤用 `io::Error::from` 轉換 | `kind()` 是 `PermissionDenied` |

`crates/stub/src/ops/files/tests.rs`：

| 測試名稱 | 情境 | 預期 |
|---|---|---|
| `全新安裝_目的地在允許的根外面_什麼都不記也不寫` | `AllowedRoots` 用 `programs_dir/"Foo"` 建立，`FileInstaller` 的目的地是另一個已建立的空資料夾 `programs_dir/"Bar"`，負載至少有一個檔案 | `install_all` 回傳 `InstallError::Refused`；日誌這一段的 `ops` 是空的；`Bar` 資料夾仍然是空的 |

`crates/stub/src/ops/shortcut/tests.rs`：

| 測試名稱 | 情境 | 預期 |
|---|---|---|
| `捷徑在允許的根外面_不建立` | 捷徑資料夾傳 `t 的暫存根目錄/"別的資料夾"`（先建立），不是 `t.env.start_menu_dir` | 回傳的錯誤 `kind()` 是 `PermissionDenied`；那個資料夾裡沒有 `.lnk`；日誌這一段的 `ops` 是空的 |

`crates/stub/src/ops/registry/tests.rs`：

| 測試名稱 | 情境 | 預期 |
|---|---|---|
| `機碼在允許的根外面_不寫` | `ensure_key` 傳一個不在 `uninstall_key_parent\<APP_ID>` 底下的測試機碼 | 回傳的錯誤 `kind()` 是 `PermissionDenied`；機碼沒有被建立；日誌這一段的 `ops` 是空的 |

測試機碼一律放在 `TestEnv` 提供的測試機碼底下，不可以寫到其他位置。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
```

stub 的測試約需 5 分鐘，不要平行執行。

## 審查重點

- 每一個寫入的地方，「檢查 → 記 → 做」的順序是否維持，沒有任何動作提前到 `record` 成功之前。
- 一批裡有一項被拒時，日誌是否完全沒有被寫入（`JournalWriter::record` 根本沒有被呼叫）。
- 全新安裝原本沒有檢查的四類項目（檔案與資料夾、uninstall.exe 與圖示、登錄表、捷徑），既有測試全部通過，代表正常安裝的每一項都在允許的根內。
- `rec` 的生命週期：`w.commit()` 之前 `rec` 已經結束；更新未完成標記用的 run 識別碼與日誌的一致。
- 測試用的 `fail_record_at` 仍然生效，失敗注入的測試沒有被跳過。

## 不要做的事

- 不要改 `JournalWriter`、`AllowedRoots::check_op` 和 `undo.rs`。
- 不要改測試檔裡直接用 `JournalWriter::record` 寫日誌的輔助函式。
- 不要改變任何寫入、搬移、刪除的順序。
- 不要加 `#[allow(...)]`。
- 不要 commit。Opus 審查後才 commit。

## 回報

做完在下面「結果」一節寫出以下內容：

- 改了哪些地方，以及四個指令的結果（通過的測試數量）。
- `FileInstaller`、`RegistryWriter`、`Recorder` 最後的簽章（含生命週期參數）。
- 原本 `guard` 被呼叫的位置與 `record` 之間有沒有其他動作的確認結果。
- 單子沒有寫到、自己判斷的地方，逐項列出。

## 結果

（實作完成後填寫）
