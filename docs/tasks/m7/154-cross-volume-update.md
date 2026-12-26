# 154：App 安裝在其他磁碟機時也能更新

- 狀態：完成（commit `fix(stub): 修正 App 安裝在其他磁碟機時無法更新`）
- 危險區：是。`roots.rs`、`install.rs`、`install/finish.rs`、`uninstall.rs`
- 建議模型：Sonnet
- 審查：Opus 逐行審查
- 依賴：151
- 相關：ADR-0019 第 6 節、ADR-0013 第 3 點、[Issue 2](https://github.com/lx-kvn/Dew/issues/2)

## 要做什麼

更新時，舊檔案以改名的方式移到安裝資料夾底下的 `.dew-<run>`。`uninstall.exe`、`icon.png` 和「開始」功能表捷徑在系統磁碟機，而改名不能跨磁碟機。所以安裝資料夾在其他磁碟機時，更新會失敗。這項推測來自程式碼，這張單要先以測試重現。

安裝資料夾和解除安裝資料夾在不同的磁碟區時，這三種檔案的備份改放在解除安裝資料夾。兩者在同一個磁碟區時，備份位置和日誌內容都不改變，所以 0.1.0 製作的解除安裝程式仍然可以讀取一般的更新紀錄。

## 要改的檔案

- `crates/stub/src/roots.rs`、`crates/stub/src/roots/tests.rs`
- `crates/stub/src/ops/files.rs`，只修改 `Backups` 和它的測試
- `crates/stub/src/install.rs`、`crates/stub/src/install/tests.rs`
- `crates/stub/src/install/finish.rs`
- `crates/stub/src/uninstall.rs`、`crates/stub/src/uninstall/tests.rs`

## 1. 位置和名稱

- 備份的路徑是 `<解除安裝資料夾>\.dew-<run>-<n>`，`n` 是從 0 開始的十進位數字，沒有多餘的 0。它是直接一層的檔案，不建立資料夾。
- 新增 `pub fn side_backup_name(run: &str, n: u64) -> String`，放在 `backup_dir_name` 旁邊。

## 2. 選擇位置

- 新增 `fn same_volume(a: &Path, b: &Path) -> io::Result<bool>`，以 `GetVolumePathNameW` 取得兩者的磁碟區根目錄，不分大小寫比對。兩個資料夾在呼叫時都已經存在。
- `UpgradeRun` 新增 `side: Option<Backups>`。`open_backups` 在兩個資料夾不同磁碟區時設成 `Some`，相同時是 `None`。查詢失敗時安裝失敗，這時還沒有取代任何檔案。
- `Backups` 改成可以產生兩種名稱。現有的 `Backups::new` 不變，新增 `Backups::in_uninstall_dir(dir: PathBuf, run: &str)`。
- 取代 `uninstall.exe` 和 `icon.png`，以及移除舊的「開始」功能表捷徑時，`side` 有值就使用它。安裝資料夾裡的檔案一律使用原本的位置。
- `Hooks` 新增 `force_side_backup: bool`，只供測試使用，讓單一磁碟區的電腦也能測試這個流程。

## 3. 允許的根

`check_backup` 新增參數 `path`，也就是備份對應的原本路徑：

| `path` 的位置 | 可以接受的 `backup` |
|---|---|
| 安裝資料夾 | 只有現有的 `<安裝資料夾>\.dew-<run>\` 底下 |
| 解除安裝資料夾，或捷徑資料夾直接一層的 `.lnk` | 現有的位置，或解除安裝資料夾直接一層、名稱等於 `side_backup_name(run, n)` 的檔案 |

- 名稱比對不分大小寫。`<n>` 只能包含 ASCII 數字，至少一個，最多 20 個。
- `run` 必須是這個項目所在的那一段。
- 新的位置要通過 `check_in_uninstall_dir`，所以同樣會檢查重新導向點。
- `path` 不能是備份本身，也不能是日誌、未完成標記或名稱以 `.dew-` 開頭的檔案。現有規則如果沒有禁止，只針對使用新位置的項目加上這項檢查，不改變其他項目。

## 4. 還原和收尾

- `undo.rs` 的 `move_back` 不需要修改。原位置和備份在同一個磁碟區，所以可以改名。
- `finish` 對解除安裝資料夾裡的備份一律刪除，沿用 `should_keep` 現有的前兩條規則。
- 解除安裝時，收尾沒有刪除的備份會使解除安裝資料夾無法移除。因此在刪除日誌之前，依照已經 commit 的段逐一處理：項目的 `backup` 在解除安裝資料夾而且通過 `check_op` 時，以 `delete_file(backup, None)` 刪除。不存在時略過。其他結果列入現有的報告，和其他入口項目失敗時的處理相同。只能刪除日誌裡列出的路徑，不能列舉資料夾再依照名稱刪除。

## 測試

- `重現`：先寫測試，再修改程式。安裝資料夾在另一個磁碟區時，更新在修改前失敗，在修改後成功。測試用的另一個位置取自目前測試執行檔所在的資料夾，並建立名稱不重複的子資料夾，結束時刪除。兩個位置在同一個磁碟區時，印出原因並略過。在回報中寫出這台電腦是否真的執行了這個測試，以及修改前的錯誤。
- 以 `force_side_backup` 執行：
  - 更新成功，三種檔案都是新的內容，兩個備份位置都沒有剩下檔案。之後解除安裝的結果是乾淨的。
  - 在 `before_replace_uninstall_exe`、`after_backup_uninstall_exe`、`before_replace_icon`、`after_backup_icon`、`before_remove_shortcut`、`after_remove_shortcut` 失敗時，回滾之後所有檔案和更新前相同，解除安裝資料夾沒有 `.dew-` 開頭的檔案。
  - 在 `after_remove_shortcut` 之後模擬當機，下次執行時可以還原。
  - commit 之後、收尾之前當機，下次執行時會完成收尾。
  - 收尾時無法刪除備份，之後解除安裝仍然可以移除整個解除安裝資料夾。
- 沒有使用 `force_side_backup` 而且在同一個磁碟區時，日誌中的備份路徑和修改前相同。
- 允許的根：表格的每一列；`run` 不同；`<n>` 是空的、含有英文字母、含有 `\`；備份在解除安裝資料夾的下一層；安裝資料夾裡的檔案使用新位置時被拒絕；`path` 是日誌時被拒絕。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p stub -- --test-threads=1
```

## 審查時會特別檢查的地方

- 修改過的日誌不能用新的位置刪除日誌、未完成標記或目前的 `uninstall.exe`。
- 任何時間當機，舊的 `uninstall.exe` 都還在原位置或備份位置。
- 同一個磁碟區的更新沒有任何改變。

## 不要做的事

- 不要加入複製檔案的備份方式，也不要使用 `MOVEFILE_COPY_ALLOWED`。
- 不要執行正式環境的安裝檔或解除安裝程式，不要讀寫真正的「開始」功能表和桌面。
- 不要加入新的套件。不要修改 `docs/`、`CLAUDE.md` 和 `CONTEXT.md`。
- 不要 commit，也不要推送。

單子沒有寫到、需要自行判斷的地方，要在回報中逐項列出。
