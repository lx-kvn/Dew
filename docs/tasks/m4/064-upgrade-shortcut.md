# 064：升級時更新開始功能表捷徑

- 狀態：完成（commit 見 README 總表；2026-12-16 Sonnet 實作、Opus 審查）
- 危險區：是（允許的根、搬移開始功能表裡的檔案）
- 建議模型：Sonnet（Claude Code 的小幫手）
- 審查：Opus 逐行審查
- 依賴：058、059
- 相關：ADR-0013 第 3 點；任務單 058 的「結果」第 1 項；`CONTEXT.md` 的「允許的根」「日誌」「備份暫存資料夾」

## 背景

任務單 058 的升級流程在開始功能表捷徑已經存在時不會更動它，原因是允許的根不接受開始功能表內的 `replace_file`。新版如果改變了主程式的位置（`main_exe`）或程式名稱（`app_name`），舊捷徑會指向舊位置，或是新舊兩個捷徑同時存在。本單讓升級流程移除舊版建立的捷徑，再建立新版的捷徑。

本單不使用 `replace_file`。`replace_file` 必須在寫入之前記錄新檔的大小與 CRC，而捷徑檔由 Windows 的 `IShellLinkW` 產生，寫入前無法得知內容。本單改用現有的兩種項目組合：先以 `remove_file` 把舊捷徑搬進備份暫存資料夾，再以 `create_shortcut` 建立新捷徑。

現有程式對這兩種項目的處理如下，本單不需要修改 `undo.rs`：

- 回滾時，`undo.rs` 對每一項先呼叫 `roots.check_op`，再處理。`create_shortcut` 會刪除新捷徑，`remove_file` 會用 `move_back` 把舊捷徑從備份搬回原位置。
- 解除安裝時，`remove_file` 一律跳過（`Skipped(NotFound)`）。新一段的 `create_shortcut` 刪除新捷徑，舊一段的 `create_shortcut` 看到檔案不在就跳過。
- `uninstall.rs` 的 `split` 把不在解除安裝資料夾裡的 `remove_file` 歸為「本體」，捷徑的 `remove_file` 因此歸為本體，這是正確的。

重新安裝（同一版）時，捷徑路徑沒有改變，本單的流程也會把舊捷徑搬進備份、再建立一個新的。這是刻意的設計，因為修復時也要把捷徑修好。

## 要做什麼

### 1. 允許的根：`remove_file` 可以搬移捷徑（`crates/stub/src/roots.rs`）

- 把 `check_op` 中 `Op::CreateShortcut` 分支的內容抽成一個方法：

  ```rust
  /// 是不是捷徑資料夾底下直接一層、副檔名為 `.lnk`（不分大小寫）的檔案。
  pub fn check_shortcut(&self, path: &Path) -> Result<(), Reject>
  ```

  規則維持不變：先 `check_under(path, &[&self.shortcut_dir])`，路徑段數必須剛好是 `shortcut_dir` 加一，最後一段必須以 `.lnk` 結尾，否則回傳 `Rule::NotShortcut`。`check_under` 本身的錯誤照原樣回傳。
- `Op::CreateShortcut` 分支改為呼叫 `self.check_shortcut(path)`。
- `Op::RemoveFile` 分支改為：

  ```rust
  Op::RemoveFile { path, backup } => {
      if let Err(e) = self.check_in_install_dir(path) {
          self.check_shortcut(path).map_err(|_| e)?;
      }
      self.check_backup(backup, run)
  }
  ```

  也就是 `path` 通過 `check_in_install_dir` 或 `check_shortcut` 其中一項即可，兩項都不通過時回傳 `check_in_install_dir` 的錯誤。`backup` 仍然必須通過 `check_backup`。
- `Op::ReplaceFile` 與其他分支不變。

### 2. 升級流程：先移除舊捷徑，再建立新捷徑（`crates/stub/src/install.rs`）

新增私有函式：

```rust
/// 舊版建立、而且之後沒有被 `remove_file` 搬走的捷徑，依第一次出現的順序。
/// `runs` 是 `Prior::runs`（已經跳過回滾完的段，每一段都已經 commit）。
fn prior_shortcuts(runs: &[Run]) -> Vec<PathBuf>
```

依日誌順序讀過每一段的每個項目：

- `Op::CreateShortcut { path }`：如果集合裡還沒有這個路徑，加到集合的最後面。
- `Op::RemoveFile { path, .. }`：如果集合裡有這個路徑，把它移除。
- 其他項目：略過。

路徑比對使用 `ops/files.rs` 的 `path_key`（不分大小寫，`/` 視同 `\`）。為了從 `install.rs` 呼叫，把 `ops/files.rs` 的 `fn path_key` 改成 `pub(crate) fn path_key`，函式內容不變。

修改 `run_upgrade` 的第 8 步（目前是「捷徑：已經存在就不動」），`fs::create_dir_all(&ctx.env.start_menu_dir)` 這一行保留在最前面。新的步驟如下：

1. 對 `prior_shortcuts(&prior.runs)` 的每個路徑 `old`，用 `fs::symlink_metadata(&old)` 判斷：

   | 情況 | 處理 |
   |---|---|
   | `NotFound` | 不做任何事 |
   | 其他錯誤 | 回傳 `step("檢查開始功能表捷徑")` 的錯誤，整個升級回滾 |
   | 存在但不是一般檔案（資料夾、符號連結、junction） | 不做任何事，用 `ctx.say` 記一行「開始功能表的捷徑位置不是檔案，沒有更動：{路徑}」 |
   | 一般檔案 | 照下面的順序搬進備份 |

   搬進備份的順序：
   1. `let backup = backups.take();`
   2. `let op = Op::RemoveFile { path: old.clone(), backup: backup.clone() };`
   3. `roots.check_op(&op, &run_id).map_err(InstallError::Roots)?;`
   4. `w.record(&[op]).map_err(step("記移除舊捷徑"))?;`
   5. `ctx.stop_point("before_remove_shortcut")?;`
   6. `files::move_aside(&old, &backup).map_err(step("移除舊捷徑"))?;`
   7. `ctx.stop_point("after_remove_shortcut")?;`
   8. `ctx.say("已移除舊的開始功能表捷徑");`

   舊捷徑的內容不比對。捷徑是 Dew 建立的，使用者修改捷徑內容（例如更換圖示）的情況不保留。`move_aside` 在跨磁碟時會失敗，這時整個升級回滾，不另外處理。

2. 計算新捷徑的路徑 `new = shortcut_path(&ctx.env.start_menu_dir, &manifest.app_name, &main_exe)`，再用 `fs::symlink_metadata(&new)` 判斷：

   | 情況 | 處理 |
   |---|---|
   | `NotFound` | 呼叫 `create_shortcut`，參數與現在相同，`ctx.say("已建立開始功能表捷徑")` |
   | 存在（任何種類） | 不動它，也不建立新捷徑。`ctx.say("開始功能表已經有其他捷徑，沒有更動")`。`Done.shortcut` 回傳 `new` |
   | 其他錯誤 | 回傳 `step("檢查開始功能表捷徑")` 的錯誤 |

   舊版建立的捷徑已經在上一步搬走，所以這時還存在的檔案不是 Dew 建立的。

3. 停靠點 `before_commit` 的位置不變。

`run_upgrade` 上方的文件注釋也要更新：第 8 步改寫成「開始功能表捷徑：舊版建立的先記 `remove_file` 並搬進備份，再建立新的。新的位置已經有別的檔案時不動它」，停靠點清單在 `after_registry` 與 `before_commit` 之間加入 `before_remove_shortcut`、`after_remove_shortcut`（每個舊捷徑各一次）。

### 3. 收尾：捷徑的備份一律刪除（`crates/stub/src/install/finish.rs`）

任務單 059 的收尾會依照日誌記錄的 CRC，決定 `remove_file` 的備份要刪除，還是改名搬回原資料夾。捷徑沒有記錄 CRC，如果照這個規則處理，舊捷徑會被當成「使用者改過的檔案」，以 `<名稱> (<舊版本>).lnk` 的名稱留在旁邊。

修改 `should_keep`：在現有的 `roots.check_in_uninstall_dir(path).is_ok()` 那條規則之後，加一條規則：

```rust
if matches!(op, Op::RemoveFile { .. }) && roots.check_shortcut(path).is_ok() {
    return Ok(false);
}
```

`finish.rs` 的其他地方不修改。改名留在旁邊時的目標檢查（`check_in_install_dir`）不會遇到捷徑，因為捷徑的備份一律刪除。

### 4. 讀取捷徑目標的測試輔助函式（`crates/stub/src/ops/shortcut.rs`）

新增：

```rust
/// 讀出捷徑指向的路徑（測試用）。
#[cfg(test)]
pub fn link_target(path: &Path) -> io::Result<PathBuf>
```

做法：`let _com = ComGuard::init()?;`，`CoCreateInstance` 建立 `IShellLinkW`，`cast` 成 `IPersistFile` 後以 `Load(路徑, STGM_READ)` 讀入，再用 `GetPath` 讀出路徑（緩衝區 `MAX_PATH` 個 `u16` 即可，旗標用 0 或 `SLGP_RAWPATH`），轉成 `PathBuf`。錯誤一律用現有的 `com_err` 轉成 `io::Error`。`unsafe` 區塊旁要寫 `SAFETY` 注釋，寫法比照 `save_link`。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/roots.rs`、`crates/stub/src/roots/tests.rs`
- `crates/stub/src/install.rs`、`crates/stub/src/install/tests.rs`
- `crates/stub/src/ops/shortcut.rs`（只新增 `link_target`）
- `crates/stub/src/ops/files.rs`（只把 `path_key` 改成 `pub(crate)`）
- `crates/stub/src/install/finish.rs`（只修改 `should_keep`）

## 既有測試的修改

只允許下面兩項修改。其他既有測試的斷言都不可以修改。如果其他既有測試因為本單失敗，停下來回報是哪個測試、哪個斷言、原因是什麼。

1. `install/tests.rs` 的 `UPGRADE_POINTS` 在 `("after_registry", 0)` 與 `("before_commit", 0)` 之間加入 `("before_remove_shortcut", 0)` 與 `("after_remove_shortcut", 0)`，陣列長度從 24 改成 26。`ready_to_upgrade` 的 1.0 版已經建立捷徑，所以這兩個停靠點在每次升級都會走到一次。這樣「每個停靠點失敗／取消／當機」三個既有測試就會涵蓋新的停靠點。
2. 058 的測試 `開始功能表已經有捷徑_不動它` 描述的是舊行為，改寫為 `重新安裝_捷徑換成新的`：裝好之後同一版再裝一次。`again.shortcut` 等於 `report.shortcut`，而且檔案存在。`link_target(&again.shortcut)` 等於 `s.dir.join("app.exe")`。`runs[1].ops` 依序含有路徑為該捷徑的 `Op::RemoveFile` 與 `Op::CreateShortcut`（`RemoveFile` 在前）。

## 測試用的準備

- `Setup` 新增欄位 `pub(crate) app_name: Option<String>`，預設 `None`。`rebuild` 在它是 `Some` 時把 `manifest.app_name` 設成這個值，`None` 時沿用 `manifest_for` 的「測試程式」。
- `manifest_for` 把第一個檔案當成 `main_exe`。要改變主程式的位置時，把新的主程式放在 `files` 的第一個。
- 改了 `app_name` 的測試不要呼叫 `assert_current`，因為它會檢查 `DisplayName` 是「測試程式」。
- 新增的測試放在 `install/tests.rs` 的最後，前面加一行分隔注釋「任務單 064：升級時更新開始功能表捷徑」。

## 做完長什麼樣子

### 允許的根（`roots/tests.rs`）

| 測試名稱 | 情境 | 預期結果 |
|---|---|---|
| `允許的根_捷徑可以remove_file` | `RemoveFile`，`path` 是捷徑資料夾直接一層的 `a.lnk`，`backup` 在 `<安裝目錄>\.dew-<run>\0` | 通過 |
| `允許的根_捷徑資料夾的子資料夾不能remove_file` | `path` 是捷徑資料夾的 `sub\a.lnk` | 拒絕，`rule` 等於 `check_in_install_dir` 對同一路徑回傳的 `rule` |
| `允許的根_捷徑資料夾的非lnk不能remove_file` | `path` 是捷徑資料夾的 `a.txt` | 拒絕 |
| `允許的根_捷徑remove_file的備份不在暫存資料夾` | `path` 是捷徑資料夾的 `a.lnk`，`backup` 在捷徑資料夾 | `NotBackup` |
| `允許的根_check_shortcut與create_shortcut規則相同` | 同一組路徑（直接一層的 `a.lnk`、`A.LNK`、`a.txt`、`sub\a.lnk`、安裝目錄裡的 `a.lnk`）分別給 `check_shortcut` 與 `check_op(CreateShortcut)` | 每一個的通過或拒絕結果都相同 |

### 升級（`install/tests.rs`）

| 測試名稱 | 情境 | 預期結果 |
|---|---|---|
| `升級_主程式換位置_捷徑指到新位置` | 1.0 的檔案第一個是 `a.exe`，2.0 改成第一個是 `bin/a.exe` | 升級成功。捷徑資料夾裡只有一個 `.lnk`，`link_target` 是 `s.dir.join(r"bin\a.exe")` |
| `升級_程式名稱改變_舊捷徑移除_新捷徑建立` | 1.0 的 `app_name` 是 `Haze`，2.0 是 `Haze Pro` | 升級成功。捷徑資料夾裡只有 `Haze Pro.lnk`，`Haze.lnk` 不在 |
| `升級_使用者刪掉捷徑_升級後補回` | 升級前刪除捷徑 | 升級成功。捷徑存在，`link_target` 指向 2.0 的主程式。新一段的日誌沒有 `RemoveFile` 指向捷徑 |
| `升級_新捷徑位置有別人的檔案_不動` | 1.0 是 `Haze`，2.0 是 `Haze Pro`，升級前在 `Haze Pro.lnk` 放入內容為 `別人的捷徑` 的檔案 | 升級成功。`Haze Pro.lnk` 的內容不變，`Haze.lnk` 不在，`report.shortcut` 是 `Haze Pro.lnk`，新一段的日誌沒有 `CreateShortcut` |
| `升級_舊捷徑位置是資料夾_不動` | 升級前刪除捷徑，在同一個路徑建立資料夾 | 升級成功，資料夾還在。新一段的日誌沒有指向這個路徑的 `RemoveFile` |
| `升級_捷徑中斷點_捷徑回到原處` | `before_remove_shortcut`、`after_remove_shortcut`、`before_commit` 三個停靠點，各用失敗與取消兩種方式，1.0 與 2.0 的主程式位置不同（同第一列） | 回傳回滾的錯誤，`assert_aborted` 通過，捷徑在原處，`link_target` 是 1.0 的主程式位置 |
| `升級_捷徑當機_再裝一次_捷徑正確` | 同上三個停靠點，`crash: true` | 再呼叫 `s.plain()` 成功，捷徑資料夾裡只有一個 `.lnk`，`link_target` 是 2.0 的主程式位置 |
| `升級後解除安裝_捷徑拆乾淨` | 主程式換位置的升級後，呼叫 `uninstall::uninstall` | 捷徑資料夾裡沒有任何 `.lnk` |
| `升級_收尾刪除捷徑備份` | `ready_to_upgrade` 後 `s.plain()` | 捷徑資料夾裡只有一個 `.lnk`，沒有名稱含有「(1.0)」的檔案，`backup_dirs(&s)` 是空的，`report.left_behind` 是空的 |
| `prior_shortcuts_建立後搬走就不算` | 直接組 `Run`：第一段 `CreateShortcut(A)`、`CreateShortcut(B)`，第二段 `RemoveFile(A)`、`CreateShortcut(C)`，路徑大小寫混用 | 回傳 `[B, C]` |

另外：

- 058、059、060、061 的既有測試，除了「既有測試的修改」列出的兩項以外，全部照原樣通過。
- 四個指令都通過。

## 審查時會特別檢查的地方

- `check_op` 放寬之後，`remove_file` 仍然只能搬移安裝目錄底下的檔案，或捷徑資料夾直接一層的 `.lnk`，不能搬移捷徑資料夾底下的其他東西。
- 移除舊捷徑的順序必須是先檢查允許的根、再記錄日誌、最後才搬移。
- 判斷「舊版建立的捷徑」只依據日誌裡的 `create_shortcut`，不依據檔名猜測。
- 新捷徑的路徑如果已經有別的檔案，不能刪除、搬移或覆蓋它。
- 收尾對捷徑的備份一律刪除，不會改名留在開始功能表。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
```

stub 的測試要用單一指令跑完，約需 2.5 分鐘，不要同時跑兩組測試。

## 回報

- 列出每個新測試與兩個修改過的既有測試的結果，以及四個指令的輸出摘要。
- 單子沒有寫到、需要自行判斷的地方，逐項列出。不可以默默決定。
- 不要 commit，也不要修改任務單的狀態。
- 結束前停掉自己啟動的背景工作。

## 不要做的事

- 不要用 `replace_file` 處理捷徑。
- 不要修改 `undo.rs`、`uninstall.rs`。如果發現回滾或解除安裝需要改這兩個檔案才能通過測試，停下來回報原因。
- 不要比對舊捷徑的內容。
- 不要依檔名判斷捷徑是不是 Dew 建立的。

## 結果

Sonnet 依照本單實作，Opus 逐行審查了 `check_shortcut`、`check_op` 的 `remove_file` 分支、`prior_shortcuts`、`run_upgrade` 第 8 步與 `should_keep` 新增的規則。

- 移除舊捷徑的順序是先檢查允許的根、再記錄日誌、最後才搬進備份。新捷徑的位置已經有別的檔案時，安裝檔不刪除、不搬移、也不覆蓋它。
- `remove_file` 放寬後，路徑仍然只能在安裝目錄底下，或是捷徑資料夾底下直接一層的 `.lnk`。
- `undo.rs` 與 `uninstall.rs` 沒有修改，回滾與解除安裝都照現有的規則處理新的項目。
- 既有測試只做了本單允許的兩項修改。`UPGRADE_POINTS` 加入兩個新的停靠點後，「每個停靠點失敗、取消、當機」三個既有測試都涵蓋了移除舊捷徑的步驟。
- 本單列出的測試全部通過，058 到 061 的其他既有測試也照原樣通過。

本單的測試表有一處預期值寫錯。`允許的根_捷徑remove_file的備份不在暫存資料夾` 的備份位於捷徑資料夾時，`check_backup` 會先檢查備份是否在安裝目錄底下，所以回傳的是 `OutsideRoots`，不是 `NotBackup`。實作者把這個測試寫成兩個斷言：備份在捷徑資料夾時回傳 `OutsideRoots`，備份在安裝目錄底下、但不在這一段的備份暫存資料夾時回傳 `NotBackup`。兩種情況都會被拒絕，`check_backup` 沒有修改。

實作者自行判斷、經 Opus 審查後接受的其他事項如下：

1. `prior_shortcuts` 以 `files::path_key` 比對路徑，回傳的路徑保留第一次出現時的大小寫。
2. `link_target` 呼叫 `GetPath` 時旗標用 0。
3. `prior_shortcuts` 的測試直接組成 `Run`，`RunBegin` 的欄位使用假的值。
4. 新增的測試輔助函式與 `link_target` 的 `use` 都放在 `install/tests.rs` 最後的 064 區塊內。
