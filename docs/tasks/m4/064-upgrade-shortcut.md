# 064：升級時更新開始功能表捷徑

- 狀態：待做
- 危險區：是（允許的根、搬移開始功能表裡的檔案）
- 建議模型：Sonnet（Claude Code 的小幫手）
- 審查：Opus 逐行審查
- 依賴：058、059
- 相關：ADR-0013 第 3 點；任務單 058 的「結果」第 1 項；`CONTEXT.md` 的「允許的根」「日誌」

## 背景

任務單 058 的升級流程在開始功能表捷徑已經存在時不會更動它，原因是允許的根不接受開始功能表內的 `replace_file`。新版如果改變了主程式的位置（`main_exe`）或程式名稱（`app_name`），舊捷徑會指向舊位置，或是新舊兩個捷徑同時存在。本單讓升級流程移除舊版建立的捷徑，再建立新版的捷徑。

本單不使用 `replace_file`。`replace_file` 必須在寫入之前記錄新檔的大小與 CRC，而捷徑檔由 Windows 的 `IShellLinkW` 產生，寫入前無法得知內容。本單改用現有的兩種項目組合：先以 `remove_file` 把舊捷徑搬進備份暫存資料夾，再以 `create_shortcut` 建立新捷徑。回滾時 `create_shortcut` 會刪除新捷徑，`remove_file` 會把舊捷徑搬回來。解除安裝時，新一段的 `create_shortcut` 會刪除新捷徑，舊一段的 `create_shortcut` 看到檔案不在就跳過。這些行為都是現有程式已經支援的，不需要修改 `undo.rs`。

## 要做什麼

### 1. 允許的根：`remove_file` 可以搬移捷徑

修改 `crates/stub/src/roots.rs`：

- 把 `check_op` 中 `Op::CreateShortcut` 分支的檢查抽成一個方法 `pub fn check_shortcut(&self, path: &Path) -> Result<(), Reject>`。規則維持不變：路徑必須是 `shortcut_dir` 底下直接一層、副檔名為 `.lnk`（不分大小寫）的檔案，否則回傳 `Rule::NotShortcut`。
- `Op::CreateShortcut` 分支改為呼叫 `check_shortcut`。
- `Op::RemoveFile` 分支改為：`path` 通過 `check_in_install_dir` 或通過 `check_shortcut` 其中一項即可，`backup` 仍然必須通過 `check_backup`。兩項都不通過時，回傳 `check_in_install_dir` 的錯誤。
- `Op::ReplaceFile` 與其他分支不變。

### 2. 升級流程：先移除舊捷徑，再建立新捷徑

修改 `crates/stub/src/install.rs` 的 `run_upgrade` 第 8 步（目前是「捷徑：已經存在就不動」）。新的步驟如下：

1. 從 `prior.runs` 找出舊版建立的捷徑。依日誌順序讀過每一段的每個項目：`Op::CreateShortcut { path }` 把該路徑加入集合，`Op::RemoveFile { path, .. }` 把該路徑從集合移除。路徑比對不分大小寫，`/` 視同 `\`，請沿用 `ops/files.rs` 的 `path_key` 規則（如果需要從 `install.rs` 呼叫，可以把 `path_key` 改成 `pub(crate)`）。把這段邏輯寫成一個獨立函式 `fn prior_shortcuts(runs: &[Run]) -> Vec<PathBuf>`，依第一次出現的順序回傳。
2. 對每個舊捷徑：
   - 路徑不存在：不做任何事。
   - 路徑存在，但不是一般檔案（是資料夾或連結）：不做任何事，在 log 記一行。
   - 路徑存在而且是一般檔案：用 `backups.take()` 取得備份位置，組成 `Op::RemoveFile { path, backup }`，先通過 `roots.check_op`，再 `w.record`，之後依序經過停靠點 `before_remove_shortcut`、呼叫 `files::move_aside(path, backup)`、經過停靠點 `after_remove_shortcut`。停靠點用 `ctx.stop_point`。
   - 舊捷徑的內容不比對。捷徑是 Dew 建立的，使用者修改捷徑內容（例如改圖示）的情況不保留。
3. 計算新捷徑的路徑 `shortcut_path(&ctx.env.start_menu_dir, &manifest.app_name, &main_exe)`：
   - 路徑不存在：呼叫 `create_shortcut`，與第一次安裝相同。
   - 路徑存在：這個檔案不是舊版建立的（舊版建立的已在上一步搬走），所以不動它，也不建立新捷徑。在 log 記一行，`Done.shortcut` 回傳這個既有路徑，與 058 目前的行為相同。
4. 停靠點 `before_commit` 的位置不變。

### 3. 收尾：捷徑的備份一律刪除

任務單 059 的收尾會依照日誌記錄的 CRC，決定 `remove_file` 的備份要刪除，還是改名搬回原資料夾。捷徑沒有記錄 CRC，如果照這個規則處理，舊捷徑會被當成「使用者改過的檔案」，以 `<名稱> (<舊版本>).lnk` 的名稱搬回開始功能表。

本單要修改 `crates/stub/src/install/finish.rs` 的 `should_keep`：在最前面加一條規則，項目是 `Op::RemoveFile`，而且 `path` 通過 `roots.check_shortcut` 時，回傳 `false`，備份一律刪除。另外，收尾第 1 步第 4 點的改名目標檢查目前是 `check_in_install_dir`，捷徑不會走到那裡，所以不需要修改。

### 4. 讀取捷徑目標的測試輔助函式

在 `crates/stub/src/ops/shortcut.rs` 新增 `#[cfg(test)] pub fn link_target(path: &Path) -> io::Result<PathBuf>`，用 `IShellLinkW` 與 `IPersistFile::Load` 讀出捷徑指向的路徑。初始化 COM 的方式請沿用同一個檔案裡 `save_link` 的寫法。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/roots.rs`、`roots/tests.rs`（如果測試放在別的檔案，以實際位置為準）
- `crates/stub/src/install.rs`、`install/tests.rs`
- `crates/stub/src/ops/shortcut.rs`
- `crates/stub/src/ops/files.rs`（只限把 `path_key` 改成 `pub(crate)`）
- `crates/stub/src/install/finish.rs`（只修改 `should_keep`）

## 做完長什麼樣子

以下測試全部通過：

| 測試名稱 | 情境 | 預期結果 |
|---|---|---|
| `允許的根_捷徑可以remove_file` | `RemoveFile`，`path` 是捷徑資料夾直接一層的 `a.lnk`，`backup` 在 `.dew-<run>` 底下 | 通過 |
| `允許的根_捷徑資料夾的子資料夾不能remove_file` | `path` 是捷徑資料夾的 `sub\a.lnk` | `NotShortcut` 或 `check_in_install_dir` 的錯誤 |
| `允許的根_捷徑資料夾的非lnk不能remove_file` | `path` 是捷徑資料夾的 `a.txt` | 拒絕 |
| `允許的根_捷徑remove_file的備份不在暫存資料夾` | `backup` 在捷徑資料夾 | `NotBackup` |
| `升級_主程式換位置_捷徑指到新位置` | v1 的 `main_exe` 是 `a.exe`，v2 改成 `bin\a.exe` | 升級後捷徑資料夾只有一個捷徑，`link_target` 是新位置 |
| `升級_程式名稱改變_舊捷徑移除_新捷徑建立` | v1 的 `app_name` 是 `Haze`，v2 是 `Haze Pro` | 升級後只有 `Haze Pro.lnk`，`Haze.lnk` 不在 |
| `升級_使用者刪掉捷徑_升級後補回` | 升級前刪除捷徑 | 升級後捷徑存在，指向新位置 |
| `升級_新捷徑位置有別人的檔案_不動` | v2 改名後的捷徑路徑事先放一個別人的 `.lnk` | 那個檔案原封不動，舊捷徑已移除 |
| `升級_捷徑中斷點_回滾後回到升級前` | 在 `before_remove_shortcut`、`after_remove_shortcut`、`before_commit` 失敗、取消與當機 | 舊捷徑回到原處，`link_target` 是舊位置，日誌最後一行是 `abort` |
| `升級後解除安裝_捷徑拆乾淨` | 升級（主程式換位置）後解除安裝 | 捷徑資料夾裡沒有 Dew 建立的捷徑 |
| `升級_收尾刪除捷徑備份` | 升級並完成收尾 | 開始功能表裡沒有 `<名稱> (<舊版本>).lnk`，備份暫存資料夾已刪除 |

另外：

- 058 與 059 的既有測試全部通過。
- 三個自動檢查都通過。

## 審查時會特別檢查的地方

- `check_op` 放寬之後，`remove_file` 仍然只能搬移安裝目錄底下的檔案，或捷徑資料夾直接一層的 `.lnk`，不能搬移捷徑資料夾底下的其他東西。
- 移除舊捷徑的順序必須是先記錄日誌，再搬移。
- 判斷「舊版建立的捷徑」只能依據日誌裡的 `create_shortcut`，不能依據檔名猜測。
- 新捷徑的路徑如果已經有別人的檔案，不能刪除、搬移或覆蓋它。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p stub -- --test-threads=1
cargo test --locked --workspace --exclude stub
```

## 不要做的事

- 不要用 `replace_file` 處理捷徑。
- 不要修改 `undo.rs`。如果發現回滾或解除安裝需要改 `undo.rs` 才能通過測試，停下來回報原因。
- 不要比對舊捷徑的內容。
- 單子沒有寫到、需要自行判斷的地方，在回報中逐項列出。
