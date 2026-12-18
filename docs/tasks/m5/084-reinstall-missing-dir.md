# 084：安裝資料夾被刪除時，照升級的流程重新建立並安裝

- 狀態：完成（commit 見 git log 中「任務單 084」）
- 危險區：是
- 建議模型：Sonnet
- 審查：Opus（逐行）
- 依賴：078
- 相關：ADR-0013 第 1 點、M5 第三項（找不合理的設計）的第 2 點、CONTEXT.md 的「升級」「重新安裝」「未完成標記」

## 要做什麼

使用者自己刪掉安裝資料夾之後，日誌和登錄表都還在。這時再執行安裝檔，兩個地方的判斷不一致。

- `check`（安裝前檢查）把這種情況判斷為 `Kind::Reinstall`、`Kind::Upgrade` 或 `Kind::Downgrade`，所以畫面顯示可以安裝。
- `install_with` 在「3. 檢查安裝目錄」看到 `prior.is_some()` 而且安裝目錄不存在時，回傳 `InstallError::AlreadyInstalled`。畫面因此顯示「「Haze」1.0 已安裝」和「若要重新安裝，請先解除安裝目前的版本。」。

2026-12-19 使用者決定把這種情況當成重新安裝。本張單讓 `install_with` 在這種情況下先建立安裝目錄，再照升級的流程接著安裝。`check` 不必修改，因為它已經把這種情況判斷為可以安裝。

### 1. `install_with` 不再擋下來

`crates/stub/src/install.rs` 的 `install_with`，「3. 檢查安裝目錄」的這個分支：

```rust
Err(e) if prior.is_some() && e.kind() == io::ErrorKind::NotFound => {
    // 日誌說裝過、資料夾卻不在了（例如上次解除安裝拆到一半）：升級不建安裝資料夾，
    // 照舊當成已經安裝，使用者要先解除安裝。
    log("日誌說已經安裝，但安裝資料夾不在，什麼都不做");
    let version = observed.registry_version.clone();
    return Err(InstallError::AlreadyInstalled { version });
}
```

改成：

```rust
Err(e) if prior.is_some() && e.kind() == io::ErrorKind::NotFound => {
    // 日誌說裝過、資料夾卻不在了（使用者自己刪掉）：當成重新安裝。
    // 安裝目錄在 `run_steps` 寫完未完成標記之後才建立（`recreate_install_dir`）。
    roots
        .check_is_install_dir(install_dir)
        .map_err(InstallError::Roots)?;
    log("日誌說已經安裝，但安裝資料夾不在，重新建立後照升級的流程安裝");
    recreate_dir = true;
}
```

`recreate_dir` 是在這個 `match` 前面宣告的 `let mut recreate_dir = false;`。其他分支都不改。

### 2. `Ctx` 新增欄位

`Ctx` 在 `prior` 後面新增：

```rust
/// 升級、重新安裝、降版時，安裝目錄不在（使用者自己刪掉），要先建立。第一次安裝一定是 `false`。
recreate_dir: bool,
```

`install_with` 建 `Ctx` 時填入上一步的 `recreate_dir`。

### 3. `run_steps` 建立安裝目錄

`run_steps` 的「2.」改成：

```rust
// 2. 全新安裝才建安裝資料夾和解除安裝資料夾。升級時兩者都原本就在，
//    只有安裝資料夾被使用者刪掉時，先把安裝資料夾建回來。
if ctx.prior.is_none() {
    make_dirs(ctx, prog)?;
} else if ctx.recreate_dir {
    recreate_install_dir(ctx)?;
}
```

新增私有函式：

```rust
/// 升級才有：安裝資料夾被使用者刪掉時，在接續日誌之前把它建回來（只建最後一層）。
/// 規則與 `make_dirs` 建安裝目錄相同：上層是 `env.programs_dir` 時先 `create_dir_all` 它，
/// 其他位置的上層必須已經存在。這個資料夾不記日誌，`install_dir_created` 也維持 `false`，
/// 回滾時不刪（見「失敗時的狀態」）。
fn recreate_install_dir(ctx: &mut Ctx) -> Result<(), InstallError>
```

函式內容依序如下。

1. 如果 `ctx.install_dir.parent() == Some(ctx.env.programs_dir.as_path())`，呼叫 `fs::create_dir_all(&ctx.env.programs_dir).map_err(step("建程式資料夾"))?`。
2. 呼叫 `fs::create_dir(ctx.install_dir)`。
   - 成功時，呼叫 `ctx.say("已重新建立安裝資料夾")`。
   - 錯誤是 `AlreadyExists` 時（檢查之後才有人建立），不做任何事，當成成功。安裝目錄是不是資料夾，由後面的步驟照升級的規則處理。
   - 其他錯誤回傳 `step("建安裝資料夾")(e)`。
3. 回傳 `Ok(())`。

不要新增停靠點。新增停靠點會改變 078 的停靠點清單。

`prog.created_dir` 不改，所以這一段的 `run_begin` 的 `install_dir_created` 是 `false`。解除安裝時只看第一段的 `install_dir_created`（`uninstall.rs` 的 `remove_install_dir_if_ours(first, …)`），第一段由全新安裝寫入，所以解除安裝照樣會在安裝目錄清空後刪掉它。

### 4. 註解

- `run_steps` 開頭的說明，「全新安裝才建安裝資料夾和解除安裝資料夾。升級時兩者都原本就在，不建。」後面補一句：「升級時安裝資料夾被使用者刪掉的話，先把安裝資料夾建回來，不記日誌。」
- `Made::created_dir` 的說明「升級時安裝目錄原本就在，一定是 `false`。」改成「升級時一定是 `false`，安裝資料夾被刪掉而重新建立時也是。」
- `docs/adr/0013-upgrade-reinstall-downgrade.md` 第 1 點的最後加一段：「安裝資料夾被使用者刪掉、日誌和登錄表還在時，照日誌最後一段的版本判斷是升級、重新安裝或降版，先建回安裝資料夾再照升級的流程安裝。安裝資料夾不記日誌。升級失敗回滾後，重新建立的空資料夾留著，下次安裝或解除安裝時照常處理（2026-12-19 決定，任務單 084）。」

## 失敗時的狀態（審查重點）

| 在哪裡失敗 | 結果 |
|---|---|
| 第 1 步檢查允許的根失敗 | 回傳 `InstallError::Roots`。還沒寫未完成標記，什麼都沒動 |
| `recreate_install_dir` 失敗（例如上層不存在） | 未完成標記已寫入、日誌還沒接續。`roll_back_upgrade` 看到 `runs.len() == base`，只刪未完成標記，回傳 `RolledBack` |
| 建好安裝目錄之後，接續日誌之前當機 | 下次執行時 `cleanup_previous` 看到日誌每一段都已 commit，只刪標記。安裝目錄是空的資料夾，下次照一般的升級處理 |
| 接續日誌之後失敗 | `roll_back_upgrade` 照舊只還原這一段。重新建立的安裝目錄是空的資料夾，留著不刪 |

回滾時刻意不刪重新建立的資料夾。刪除需要在 `roll_back_upgrade` 新增一條刪除路徑，而留下的空資料夾在下次安裝時照升級處理，解除安裝時也會被刪除，所以不值得多一條刪除路徑。

## 測試

放在 `crates/stub/src/install/tests.rs`。

1. 既有的 `裝過但安裝資料夾不見了_不建資料夾_照舊擋下來` 改名為 `裝過但安裝資料夾不見了_重新安裝_補回全部檔案`，內容改成：
   - `Setup::new()`，`s.plain().unwrap()`，`fs::remove_dir_all(&s.dir).unwrap()`。
   - `s.plain()` 回傳 `Ok`。
   - `assert_installed(&s, &report)` 通過（安裝目錄、檔案內容、捷徑、登錄表都正確）。
   - 日誌有兩段，第二段已 commit，第二段的 `begin.install_dir_created` 是 `false`。
   - 安裝目錄裡沒有名稱以 `ui::product::BACKUP_PREFIX` 開頭的資料夾。
   - `s.marker()` 是 `false`。
2. 新增 `check_裝過但安裝資料夾不見了_是重新安裝`：
   - 裝好並刪除安裝目錄之後，記下 `look(&s)`。
   - `check(&s.t.env, &s.exe)` 的 `kind` 是 `Kind::Reinstall`，`installed` 是 `Some`，`install_dir` 等於 `s.dir`。
   - 之後 `look(&s)` 與記下的相同，`s.dir` 不存在。
   - `check` 的呼叫方式照同一個檔案裡既有的 `check_` 開頭的測試。
3. 新增 `升級時安裝資料夾不見了_照常升級`：
   - `ready_to_upgrade()`，刪除 `s.dir`，`s.plain().unwrap()`。
   - 新版的每一個檔案都存在而且內容正確。舊版有、新版沒有的檔案不存在。
   - 登錄表的 `DisplayVersion` 是 `2.0`。
4. 新增 `安裝資料夾不見了_重新安裝失敗_回滾後留下空的安裝資料夾`：
   - 裝好並刪除安裝目錄之後，記下 `look(&s)`（此時 `s.dir` 不存在）。
   - 以 `Hooks { fail_point: Some("after_files"), ..Hooks::default() }` 呼叫 `s.go(&hooks)`，回傳 `InstallError::RolledBack`，`report.is_clean()` 是 `true`。
   - `s.dir` 存在，是空的資料夾。
   - 刪掉這個空資料夾之後，`look(&s)` 與記下的相同（表示登錄表、捷徑、解除安裝資料夾都回到失敗前的樣子）。如果 `look` 比較的內容包含日誌，而日誌多了一段 `abort`，改為分別比較登錄表、捷徑與檔案，並在回報中說明。
   - `s.marker()` 是 `false`。
5. 新增 `安裝資料夾不見了_重新安裝後解除安裝_全部清乾淨`：
   - 裝好、刪除安裝目錄、`s.plain().unwrap()`，再呼叫 `uninstall::uninstall(&s.t.env, &journal_path(&s)).unwrap()`。
   - `s.dir` 不存在，登錄表機碼不存在，捷徑不存在，解除安裝資料夾不存在。判斷方式照同一個檔案裡既有的解除安裝測試。
6. 新增 `安裝資料夾不見了_上層也不見了_什麼都不建`：
   - `Setup::new()`，把 `s.dir` 改成 `s.t.env.programs_dir.join("nope").join("Foo")`，照既有測試 `其他位置的上層不存在_照舊不幫忙建` 的做法先建好 `nope` 再安裝。
   - 安裝完成後刪除整個 `nope` 資料夾。
   - `s.plain()` 回傳 `InstallError::RolledBack`。`nope` 不存在，`s.marker()` 是 `false`，日誌仍然只有一段。

stub 的單元測試數量從 346 變成 351。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/install.rs`
- `crates/stub/src/install/tests.rs`
- `docs/adr/0013-upgrade-reinstall-downgrade.md`
- `docs/tasks/m5/084-reinstall-missing-dir.md`、`docs/tasks/README.md`（狀態）

## 做完長什麼樣子

- `install_with` 裡沒有「安裝資料夾不在，什麼都不做」的分支。
- `recreate_install_dir` 只建立最後一層，`programs_dir` 例外。它不刪任何東西，也不記日誌。
- 停靠點清單沒有改變，078 的兩個測試照舊通過。
- 四個自動檢查都通過。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
```

## 不要做的事

- 不要改 `check`、`state.rs`、`uninstall.rs`、`undo.rs`、`rewind.rs`、`finish.rs`。
- 不要在 `roll_back_upgrade` 新增刪除安裝目錄的程式。
- 不要改 `make_dirs`。
- 不要改畫面文字。
- 單子沒有寫到、需要自行判斷的地方，在回報中逐項列出，不要默默決定。

### 審查

- Opus 逐行審查了 `install.rs` 和測試的改動，並自己重跑四個自動檢查，全部通過。stub 的單元測試從 346 個增加到 351 個。
- 這次沒有新增任何刪除檔案或資料夾的程式。重新建立的安裝資料夾不記日誌，`install_dir_created` 維持 `false`，所以回滾和解除安裝都照原本的規則處理它。
- 測試 1 原本指定用 `assert_installed` 檢查。這個函式要求日誌只有一段，重新安裝後日誌有兩段，所以實作改用 `assert_current(&s, 2)`，並另外檢查捷徑存在。
- 測試 4 用 `look` 比較失敗前後的狀態。`look` 只檢查日誌存不存在，所以多記的一段中止紀錄不影響比較。
