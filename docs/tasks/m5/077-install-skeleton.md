# 077：全新安裝和升級共用一輪安裝的骨架

- 狀態：完成
- 危險區：是
- 建議模型：Sonnet
- 審查：Opus 逐行審查，並在本機跑四個自動檢查
- 依賴：076
- 相關：ADR-0002、ADR-0007、ADR-0013、任務單 058、059、076、078、M5 架構檢討的候選 02

## 要做什麼

`crates/stub/src/install.rs` 的 `run_steps`（全新安裝）和 `run_upgrade`（升級、重新安裝、降版）各自從頭寫一遍同一套步驟。本張單把兩者合成一個 `run_steps`，共同的步驟只寫一次，不同的步驟各抽成一個函式，在函式裡依這一輪是全新安裝還是升級分開處理。

本張單只重新安排程式碼，**不改變任何行為**。下列各項都要與現在完全相同：

- 每一個步驟的先後順序。
- 寫進日誌的每一筆項目，以及它們的順序和分批方式。
- 每一個停靠點的名稱、出現的位置和次數。
- 每一個錯誤的種類和步驟名稱（`step("…")` 的字串）。
- 每一則 `ctx.say` 的文字。

原本的 077 還包含「取消」和「測試用的停靠點」兩項。Opus 在 2026-12-19 讀過程式後，決定把這兩項移到任務單 078，等骨架合併後再依新的程式碼寫細。本張單不碰這兩項。

### 現在兩條路的步驟對照

下表的「停靠點」指 `ctx.stop_point(…)`。表中的「相同」代表兩邊的程式碼除了變數名稱以外一字不差。

| 順序 | 全新安裝（`run_steps`） | 升級（`run_upgrade`） | 合併後 |
|---|---|---|---|
| 1 | 寫未完成標記，說「已寫入未完成標記」，停靠點 `after_pending` | 相同 | 骨架 |
| 2 | 建安裝資料夾（停靠點 `after_dir`）、建解除安裝資料夾（停靠點 `after_uninstall_dir`） | 沒有這一步 | `make_dirs`，只有全新安裝呼叫 |
| 3 | `JournalWriter::begin`，錯誤步驟名稱「開始日誌」，說「日誌已開始」 | `JournalWriter::append_run`，錯誤步驟名稱「接續日誌」，說「日誌已接續」 | `open_run` |
| 3 | 兩邊都設定測試用的 `fail_record_at`、把 run 識別碼補進標記（錯誤步驟名稱「更新未完成標記」）、停靠點 `after_begin` | 相同 | `open_run` |
| 4 | 沒有這一步 | 記 `create_dir` 並建備份暫存資料夾，說「已建立備份資料夾」，停靠點 `after_backup_dir` | `open_backups`，只有升級呼叫 |
| 5 | `install_all`，說「已寫入 N 個檔案、M 個資料夾」，停靠點 `after_files` | `upgrade_all`，說「新建…」，停靠點 `after_files`。接著 `remove_obsolete`，說「新版已經沒有的檔案…」，停靠點 `after_remove` | `write_files` |
| 6 | `write_uninstall_exe`，說「已寫入 uninstall.exe」，停靠點 `after_uninstall_exe` | `put_file`，說「已寫入 uninstall.exe」，停靠點 `after_uninstall_exe` | `write_uninstall_exe_for` |
| 7 | 有圖示才 `write_new_file`，說「已寫入圖示」。不論有沒有圖示都經過停靠點 `after_icon` | 有圖示才 `put_file`，說「已寫入圖示」。停靠點 `after_icon` | `write_icon` |
| 8 | `write_registry`，說「已寫入登錄表的解除安裝資訊」，停靠點 `after_registry` | `write_registry`，說「已更新登錄表的解除安裝資訊」，停靠點 `after_registry` | 骨架 |
| 9 | 建開始功能表資料夾，`create_shortcut`（已經有同名檔案就失敗），說「已建立開始功能表捷徑」 | 建開始功能表資料夾，把舊版的捷徑搬進備份，新的位置沒有檔案才建立 | `place_shortcut` |
| 10 | 停靠點 `before_commit`，`commit`，說「日誌已 commit」 | 相同 | 骨架 |

第 9 步兩邊的規則不同，全新安裝遇到同名捷徑會失敗，升級則不動它。本張單保留這個差異，不要讓全新安裝改用升級的規則。

### 新增的型別

在 `install.rs` 的 `Made` 後面新增：

```rust
/// 升級這一輪才有的東西：舊版的日誌、備份暫存資料夾，以及舊版記過的檔案。
struct UpgradeRun<'p> {
    prior: &'p Prior,
    backups: Backups,
    recorded: Recorded,
}
```

`Backups` 和 `Recorded` 是 `crate::ops::files` 裡現有的型別，`install.rs` 已經 import。兩者都不帶生命週期參數。

### 骨架

`run_steps` 改成下面的樣子。`run_upgrade` 整個刪掉。函式開頭的文件注釋把兩邊原本的停靠點清單合在一起，並分別標出哪些只有全新安裝有、哪些只有升級有。

```rust
fn run_steps(ctx: &mut Ctx, prog: &mut Made) -> Result<Done, InstallError> {
    let manifest = ctx.manifest().clone();
    let app_id = manifest.app_id.clone();

    // 1. 未完成標記（在動任何東西之前）。
    pending::write(ctx.env, &app_id, &marker_for(ctx, None)).map_err(step("寫未完成標記"))?;
    ctx.say("已寫入未完成標記");
    ctx.stop_point("after_pending")?;

    // 2. 全新安裝才建安裝資料夾和解除安裝資料夾。升級時兩者都原本就在。
    if ctx.prior.is_none() {
        make_dirs(ctx, prog)?;
    }

    // 3. 開始或接續日誌，並把 run 識別碼補進標記。
    let mut w = open_run(ctx, prog)?;
    let run_id = w.run_id().to_string();
    let roots = ctx.roots;
    let mut rec = Recorder::new(&mut w, roots);

    // 4. 升級才有備份暫存資料夾。
    let mut up = match ctx.prior {
        Some(prior) => Some(open_backups(ctx, &mut rec, prior, &run_id)?),
        None => None,
    };

    // 5～7. 檔案、uninstall.exe、圖示。
    write_files(ctx, &mut rec, &manifest, up.as_mut())?;
    let uninstall_exe = write_uninstall_exe_for(ctx, &mut rec, up.as_mut())?;
    write_icon(ctx, &mut rec, &manifest, up.as_mut())?;

    // 8. 登錄表。
    let main_exe = relative_path(ctx.install_dir, &manifest.main_exe);
    let stub_len = ctx.payload.stub_len();
    write_registry(&mut rec, ctx, &main_exe, &uninstall_exe, stub_len)?;
    ctx.say(if up.is_some() {
        "已更新登錄表的解除安裝資訊"
    } else {
        "已寫入登錄表的解除安裝資訊"
    });
    ctx.stop_point("after_registry")?;

    // 9. 開始功能表捷徑。
    let shortcut = place_shortcut(ctx, &mut rec, &manifest, &main_exe, up.as_mut())?;
    ctx.stop_point("before_commit")?;

    // 10. commit。
    w.commit().map_err(step("寫入完成記號"))?;
    ctx.say("日誌已 commit");
    Ok(Done { main_exe, shortcut })
}
```

上面的程式碼示範各步驟的順序和呼叫方式。借用檢查不允許時（例如 `rec` 借用 `w`，`commit` 前要先結束 `rec` 的借用），可以調整寫法，但不可以改變順序，並在回報中說明改了什麼。現在的兩個函式都在 `rec` 還活著時呼叫 `w.commit()`，如果這樣可以編譯，就照原本的寫法。

### 各步驟的函式

每一個函式的內容，都從現在 `run_steps` 或 `run_upgrade` 的對應段落原封不動搬過來。函式裡的注釋也一起搬過來。

1. `fn make_dirs(ctx: &mut Ctx, prog: &mut Made) -> Result<(), InstallError>`
   - 內容是現在 `run_steps` 的第 5 步和第 6 步，即建安裝資料夾（含 `%LOCALAPPDATA%\Programs` 的例外）、停靠點 `after_dir`、建解除安裝資料夾、停靠點 `after_uninstall_dir`。
   - `prog.created_dir = true` 照原本的位置設定。

2. `fn open_run(ctx: &mut Ctx, prog: &Made) -> Result<JournalWriter, InstallError>`
   - `ctx.prior` 是 `None` 時呼叫 `JournalWriter::begin`，錯誤步驟名稱是「開始日誌」。是 `Some` 時呼叫 `JournalWriter::append_run`，錯誤步驟名稱是「接續日誌」。兩者的參數都是 `(&ctx.journal_path(), begin_info(ctx, prog))`。
   - 接著在 `#[cfg(test)]` 下設定 `w.fail_record_at = ctx.hooks.fail_record_at;`。
   - 接著把 run 識別碼寫進標記，錯誤步驟名稱是「更新未完成標記」。
   - 接著說「日誌已開始」或「日誌已接續」，然後停靠點 `after_begin`。

3. `fn open_backups<'p>(ctx: &mut Ctx, rec: &mut Recorder, prior: &'p Prior, run_id: &str) -> Result<UpgradeRun<'p>, InstallError>`
   - 內容是現在 `run_upgrade` 的第 3 步：記 `Op::CreateDir`（錯誤是 `record_step("記備份資料夾")`）、`fs::create_dir`（錯誤是 `step("建備份資料夾")`）、說「已建立備份資料夾」、停靠點 `after_backup_dir`。
   - 最後回傳 `UpgradeRun { prior, backups: Backups::new(backup_dir), recorded: Recorded::from_runs(&prior.runs) }`。

4. `fn write_files(ctx: &mut Ctx, rec: &mut Recorder, manifest: &Manifest, up: Option<&mut UpgradeRun>) -> Result<(), InstallError>`
   - `up` 是 `None` 時，內容是現在 `run_steps` 的第 8 步，最後是停靠點 `after_files`。
   - `up` 是 `Some` 時，內容是現在 `run_upgrade` 的第 4 步和第 5 步，依序是 `upgrade_all`、說明、停靠點 `after_files`、`remove_obsolete`、說明、停靠點 `after_remove`。
   - 三處建 `FileInstaller` 和 `watch` 閉包的程式碼收成一個輔助函式，簽章如下。生命週期照編譯器的要求寫。

     ```rust
     /// 建一個寫檔案用的 `FileInstaller` 交給 `f`：每一塊都回報進度、問一次要不要取消。
     /// 測試可以用 `Hooks::batch_files` 改批次大小。`files::InstallError::Stopped` 轉成 `InstallError::Cancelled`，
     /// 其他錯誤的步驟名稱是「寫檔案」。
     fn with_installer<T>(
         ctx: &mut Ctx,
         rec: &mut Recorder,
         f: impl FnOnce(&mut FileInstaller) -> Result<T, files::InstallError>,
     ) -> Result<T, InstallError>
     ```

   - 錯誤的對應就是現在的 `upgrade_err`。全新安裝原本在閉包裡寫了一模一樣的對應。合併後兩邊都經過 `with_installer`，`upgrade_err` 改名為 `files_err`，供 `with_installer` 使用。
   - `ctx.payload.files()` 在呼叫 `with_installer` 之前取得，錯誤步驟名稱仍然是「讀安裝內容」。現在的程式是在建好 `FileInstaller` 之後才取得，但建 `FileInstaller` 沒有任何副作用，所以順序對調不影響行為。
   - 升級時 `Upgrade { recorded, backups, gate }` 裡的 `gate` 閉包照現在的寫法，在 `write_files` 裡建立：`|name, n| gate_point(hooks, cancel, name, n)`。
   - 現在 `remove_obsolete` 的那一段沒有套用 `Hooks::batch_files`。合併後會套用，但 `remove_obsolete` 不使用批次大小（`ops/files.rs` 只有 `install_all` 和 `upgrade_all` 呼叫 `batch_end`），所以行為不變。實作時要確認這一點，並在回報中寫出確認的結果。

5. `fn write_uninstall_exe_for(ctx: &mut Ctx, rec: &mut Recorder, up: Option<&mut UpgradeRun>) -> Result<PathBuf, InstallError>`
   - 回傳 `uninstall.exe` 的路徑（`ctx.uninstall_dir().join(UNINSTALL_EXE)`）。
   - `up` 是 `None` 時呼叫現有的 `write_uninstall_exe`。是 `Some` 時呼叫 `put_file`，參數與現在 `run_upgrade` 相同。
   - 兩邊之後都說「已寫入 uninstall.exe」，然後停靠點 `after_uninstall_exe`。

6. `fn write_icon(ctx: &mut Ctx, rec: &mut Recorder, manifest: &Manifest, up: Option<&mut UpgradeRun>) -> Result<(), InstallError>`
   - 清單有圖示時，`up` 是 `None` 呼叫 `write_new_file`，是 `Some` 呼叫 `put_file`，參數與現在相同，之後說「已寫入圖示」。
   - 清單沒有圖示時什麼都不寫。
   - 不論有沒有圖示，最後都經過停靠點 `after_icon`。

7. `fn place_shortcut(ctx: &mut Ctx, rec: &mut Recorder, manifest: &Manifest, main_exe: &Path, up: Option<&mut UpgradeRun>) -> Result<PathBuf, InstallError>`
   - 兩邊都先 `fs::create_dir_all(&ctx.env.start_menu_dir)`，錯誤步驟名稱是「建開始功能表資料夾」。
   - `up` 是 `None` 時，內容是現在 `run_steps` 第 11 步的 `create_shortcut` 和說明。
   - `up` 是 `Some` 時，內容是現在 `run_upgrade` 第 8 步的舊捷徑迴圈（用 `prior_shortcuts(&up.prior.runs)` 和 `up.backups.take()`）和新捷徑的 `match`。
   - 停靠點 `before_commit` 留在骨架裡，不放進這個函式。

`put_file` 的 `stop` 參數現在傳 `&mut |name| ctx.stop_point(name)`。搬進新函式後照樣這樣傳。如果因為 `ctx` 同時被可變借用而編不過，改成先取出 `let hooks = ctx.hooks; let cancel = ctx.cancel;`，再寫一個只用這兩個值的閉包，行為要與 `Ctx::stop_point` 相同。不要為此修改 `Ctx::stop_point`。

`run_steps` 開頭現在的 `if let Some(prior) = ctx.prior { return run_upgrade(ctx, prog, prior); }` 刪掉。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/install.rs`
- `docs/tasks/m5/077-install-skeleton.md`（這張單，做完填「結果」一節）

`install/tests.rs`、`install/finish.rs`、`install/rewind.rs`、`install/state.rs`、`ops/` 底下的檔案都不要改。

## 測試

本張單不新增測試，也不修改任何既有測試。既有測試就是行為沒變的證明，要全部通過，而且一個都不能改。下面六個測試逐一走過每一個停靠點，最能發現順序或停靠點的錯誤：

- `每個停靠點失敗_都還原乾淨`（全新安裝的 9 個停靠點）
- `每個停靠點當機_再裝一次收拾乾淨`
- `每個停靠點取消_還原乾淨`
- `每個停靠點失敗_只還原這一段_日誌留著`（升級的 26 個停靠點，含第幾個）
- `每個停靠點當機_再裝一次_回到升級之前再升級完`
- `每個停靠點取消_舊版完整回來`

如果有任何既有測試失敗，代表行為變了。這時要找出原因並修正實作，不可以修改測試。真的找不出原因時，停下來回報。

## 做完長什麼樣子

- `run_upgrade` 不存在了。`JournalWriter::begin`、`JournalWriter::append_run`、`FileInstaller::new` 在 `install.rs` 裡各只出現一次。
- `install.rs` 的行數比現在少。在回報中寫出前後的行數。
- 四個自動檢查全部通過，stub 的測試數量與現在相同（341 個）。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
```

stub 的測試約需 3 到 7 分鐘。

## 審查時會特別檢查的地方

- 合併後每一條路徑的停靠點順序，逐一與上面的對照表比對。
- 錯誤的步驟名稱與 `ctx.say` 的文字，逐一與現在的程式碼比對。
- 全新安裝在第 9 步遇到同名捷徑時，仍然失敗，不會改成略過。
- `prog.created_dir` 和 `Made::upgrade_base` 的設定時機沒有改變。回滾依賴這兩個值。
- `with_installer` 對 `Stopped` 的轉換，以及 `batch_files` 只在 `#[cfg(test)]` 下生效。

## 不要做的事

- 不要改變回滾的順序和「記了但目標不存在就跳過」的規則。
- 不要讓全新安裝的 uninstall.exe 和圖示改用 `put_file`。兩者在同名檔案已經存在時的處理不同。
- 不要改取消的傳法和停靠點的型別，這兩項屬於任務單 078。
- 不要改 `install_with`、`roll_back`、`roll_back_upgrade`、`cleanup_previous`、`put_file`、`write_registry`。
- 不要加 `#[allow(...)]`。
- 不要 commit。Opus 審查後才 commit。

## 回報

做完在下面「結果」一節寫出以下內容：

- 新增和刪除的函式，以及 `install.rs` 前後的行數。
- 四個指令的結果，含 stub 通過的測試數量。
- `remove_obsolete` 不使用批次大小的確認結果。
- 為了通過借用檢查而調整寫法的地方，逐項列出。
- 單子沒有寫到、自己判斷的地方，逐項列出。

## 結果

- 新增的型別和函式：`UpgradeRun`、`make_dirs`、`open_run`、`open_backups`、`with_installer`、`write_files`、`write_uninstall_exe_for`、`write_icon`、`place_shortcut`。`upgrade_err` 改名為 `files_err`。刪除的函式：`run_upgrade`。`run_steps` 改為共用的骨架。
- `install.rs` 的行數從 1863 行變成 1885 行，增加 22 行，沒有達到「比現在少」的條件。原因是新增了 `UpgradeRun` 型別、七個函式的簽章、文件注釋，以及單子要求保留的各步驟注釋。重複的程式碼已經合併：`JournalWriter::begin`、`JournalWriter::append_run`、`FileInstaller::new` 在程式中各只出現一次（第 988 行的文件注釋另外提到前兩個名稱）。
- 四個指令全部通過。`cargo fmt --check` 沒有差異，`cargo clippy --all-targets --locked -- -D warnings` 沒有警告，`cargo test --locked --workspace --exclude stub` 全部通過，`cargo test --locked -p stub -- --test-threads=1` 通過 341 個測試，與原本相同。沒有新增或修改任何測試。
- `remove_obsolete` 不使用批次大小：`ops/files.rs` 裡 `batch_end` 只有第 448 行（`install_all`）和第 590 行（`upgrade_all`）兩處呼叫，`remove_obsolete` 沒有呼叫。因此 `with_installer` 套用 `Hooks::batch_files` 對它沒有影響，行為不變。
- 為了通過借用檢查而調整寫法的地方：沒有。骨架照單子的程式碼寫，`w.commit()` 在 `rec` 仍在作用域內時呼叫也可以編譯。`put_file` 的 `stop` 參數照單子寫成 `&mut |name| ctx.stop_point(name)`，沒有改用 `hooks` 和 `cancel` 的寫法。
- 單子沒有寫到、自己判斷的地方：
  - `open_run` 在非測試的組態下，如果直接寫 `let mut w` 再於 `#[cfg(test)]` 下賦值，會產生「不需要 mut」的警告。因此改成先 `let w = …`，再在 `#[cfg(test)]` 下以 `let w = { let mut w = w; w.fail_record_at = …; w };` 重新綁定。行為不變。
  - `write_files` 在 `match` 之前取得 `ctx.payload.files()`，兩條路徑共用。升級路徑的 `gate` 閉包在 `Some(up)` 分支內建立，由 `upgrade_all` 和 `remove_obsolete` 兩次呼叫共用。
  - `with_installer` 的 `f` 在升級路徑中每次呼叫都重新組出 `Upgrade`，因為 `Upgrade` 會借用 `up.backups` 和 `gate`，不能跨兩次呼叫保留。
  - `place_shortcut` 的全新安裝路徑以 `let Some(up) = up else { … return … }` 提早回傳，其餘為升級路徑。
  - `open_run` 的訊息以 `ctx.prior.is_some()` 選擇「日誌已接續」或「日誌已開始」。
  - `run_steps` 的文件注釋把原本兩邊的停靠點清單合併，並分成「兩條路都有」「只有全新安裝有」「只有升級有」三組。

### 審查

Opus 逐行比對了合併後的 `run_steps` 與七個步驟函式，並對照原本的 `run_steps` 和 `run_upgrade`。兩條路的步驟順序、停靠點、錯誤的步驟名稱與 `ctx.say` 的文字都與原本相同。全新安裝遇到同名捷徑時仍然失敗。`prog.created_dir` 仍然只在 `make_dirs` 建出安裝資料夾時設定，`Made::upgrade_base` 的設定沒有改動。升級的 `gate` 閉包與原本一樣由 `upgrade_all` 和 `remove_obsolete` 共用。`Recorded::from_runs` 改到建好備份暫存資料夾之後才呼叫，它沒有副作用，所以不影響行為。Opus 在本機重跑四個指令，全部通過，stub 仍然是 341 個測試。

單子要求 `install.rs` 的行數比原本少，實際多了 22 行。重複的程式碼都已經合併，增加的行數來自新的型別、七個函式的簽章和搬過來的注釋。Opus 認為這個結果可以接受，這項條件是單子寫得太樂觀。
