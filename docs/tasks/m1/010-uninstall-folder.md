# 010：uninstall.exe 和日誌搬到解除安裝資料夾

- 狀態：完成（見 git log 中「feat(install): uninstall.exe 和日誌搬到解除安裝資料夾」那筆）
- 危險區：**是**（允許的根、安裝流程、回滾）
- 建議模型：Opus
- 審查：—（Opus 自己寫）
- 依賴：009
- 相關：ADR-0009、ADR-0001、ADR-0007；CONTEXT.md「解除安裝資料夾」（這張單加）

## 要做什麼

照 ADR-0009，把 `uninstall.exe` 和日誌從安裝目錄搬到 `<data_dir>\Uninstall\<App ID>\`。安裝目錄只剩程式本身的檔案。009 的所有測試（故意失敗、當機再裝）改完要照樣通過。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/roots.rs`、`roots/tests.rs`：加第四個根
- `crates/stub/src/install.rs`、`install/tests.rs`
- `crates/stub/src/pending.rs`（標記裡的日誌路徑）
- `crates/stub/src/undo.rs`：加 `remove_uninstall_dir_if_empty`
- `docs/adr/0001-*.md`、`docs/adr/0007-*.md`：在被取代的地方加一句「位置改了，見 ADR-0009」
- `CONTEXT.md`：加「解除安裝資料夾 (Uninstall Folder)」

## 規格

### 位置

```rust
/// <data_dir>\Uninstall\<App ID>
pub fn uninstall_dir(env: &Env, app_id: &str) -> PathBuf;
```

放在 `install.rs`（或新的小模組，Opus 自己決定），日誌就是 `uninstall_dir.join(journal::FILE_NAME)`，`uninstall.exe` 就是 `uninstall_dir.join(UNINSTALL_EXE)`。

### 允許的根

- `AllowedRoots::for_run` 簽名不變，裡面多算一個 `uninstall_dir`（從 `env` 和 `app_id` 算，不讓呼叫的人傳）。`app_id` 本來就檢查過格式，不會拼出 `..`。
- `check_op`：`CreateFile` 落在解除安裝資料夾**直接底下**可以；子資料夾、`CreateDir`、捷徑都不行。
- 解除安裝資料夾跟安裝目錄不能互相包含（`for_run` 擋，回 `Rule::OutsideRoots` 或新的 Rule，Opus 決定）。
- 每一層一樣檢查不是重新導向點（004 的規則照用）。

### 流程（009 的順序，改的地方標出來）

1. 收拾上次的：標記裡的日誌路徑必須等於 `uninstall_dir(env, app_id)` 裡的日誌，不等就 `PendingCorrupt`。
2. 允許的根、**已經裝過**：解除安裝資訊機碼存在，**或**解除安裝資料夾裡有日誌 → `AlreadyInstalled`。（日誌在、機碼不在，是「解除安裝做到一半」，013 會處理，這張先擋下來。）
3. 安裝目錄檢查（不變）。
4. 寫標記（不變）。
5. 建安裝目錄（不變）。
6. **新**：`create_dir_all(<data_dir>\Uninstall)`，再建 `<App ID>` 這一層（不記日誌）。這一層原本就存在而且是空的 → 可以；不空 → 錯誤（不該發生，因為第 2 步會先擋）。
7. 日誌開始：路徑改成解除安裝資料夾裡。
8. 檔案（不變）。
9. `uninstall.exe`：寫到解除安裝資料夾。
10. 登錄表：`UninstallString`、`QuietUninstallString` 指到新位置。`DisplayIcon` 不變（主程式）。
11. 捷徑、`commit`、刪標記（不變）。

### 回滾

009 的順序之後多一步：日誌刪掉、`remove_install_dir_if_ours` 之後，呼叫 `remove_uninstall_dir_if_empty(roots)`：

- 只刪 `uninstall_dir` 這一層，空的才刪（用 `RemoveDirectoryW`，不遞迴）。
- 不在 → `Skipped(NotFound)`；不空 → `Kept(NotEmpty)`，**算問題**（裡面不該有我們以外的東西，留著讓人看）。
- 刪之前一樣過重新導向點檢查。

### 未完成標記

`Marker.journal` 改成新位置。schema 版本不用升（M1 還沒發佈）。

## 做完長什麼樣子

- 正常安裝後，安裝目錄裡**只有**負載的檔案；`uninstall.exe` 和日誌在 `<data_dir>\Uninstall\<App ID>\`；`UninstallString` 指到那裡。
- 009 的故意失敗測試全部照跑：每一種失敗回滾後，安裝目錄、解除安裝資料夾（含上層 `Uninstall` 以外的部分）、整棵測試機碼都跟安裝前一樣。`<data_dir>\Uninstall` 這層可以留著（本程式自己的資料夾）。
- 新測試：
  - 允許的根：解除安裝資料夾直接底下的檔案過；它的子資料夾、它的上層、`<data_dir>` 裡別的檔案都被拒絕。
  - 安裝目錄設成解除安裝資料夾裡面（或反過來）→ `for_run` 拒絕。
  - 解除安裝資料夾裡已經有日誌、機碼不在 → `AlreadyInstalled`，什麼都不動。
  - 標記的日誌路徑指到安裝目錄（舊位置）→ `PendingCorrupt`。
  - 解除安裝資料夾被換成 junction → 拒絕。
- 手動：用 `make_installer` 做 Haze 安裝檔，裝進測試環境，看安裝目錄只剩 `Haze.exe`、`LICENSE.txt`。測完清掉。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

## 不要做的事

- 不要做解除安裝本身（013）、身分判斷（012）。
- 不要刪 `<data_dir>` 或 `<data_dir>\Uninstall`。
- 不要遞迴刪資料夾。

## 做完的紀錄

Opus 自己寫。

- `roots::uninstall_dir(env, app_id)` 算位置；`AllowedRoots` 多了 `data_dir`、`uninstall_dir` 兩個欄位，`check_in_uninstall_dir`（只認直接底下的檔案）、`check_is_uninstall_dir`。重新導向點從 `data_dir` 那層開始查，所以 `Uninstall` 這層被換成 junction 也擋得到。
- `for_run` 多擋：安裝目錄在本程式自己的資料夾底下（含解除安裝資料夾）；`data_dir` 本身太淺、在 Windows 底下、是系統資料夾。App ID 的檢查移到最前面，因為解除安裝資料夾要用它拼路徑；拼完正規化之後一定要剛好多兩層，不然當成壞的 App ID。
- 安裝流程多一步「建解除安裝資料夾」（停靠點 `after_uninstall_dir`，故意失敗和當機測試都多跑這一點）。
- 跟單子不一樣：**解除安裝資料夾在動手之前就先檢查一次**（第 3 步，跟安裝目錄一起）。原本只在建的時候查，被換成 junction 時會先寫了標記、建了安裝目錄才發現，回滾又因為不能碰 junction 而變成「沒拆乾淨」。現在直接擋下、什麼都不動。
- 回滾、收拾上次的：日誌刪掉之後，解除安裝資料夾空了才刪；不空算問題（標記留著）。`<data_dir>\Uninstall` 這層不刪。
- 已經 commit、只是沒刪標記的那種情況，只刪標記，不碰解除安裝資料夾（裡面是裝好的東西）。
- `pending.rs` 不用改：標記裡本來就存日誌的絕對路徑，改的是 `install.rs` 拼出來的值和收拾時的比對。
- 測試：`install` 26 個（多 4 個：安裝目錄只有程式本身、日誌在但機碼不在也算裝過、標記指到舊位置、解除安裝資料夾是 junction）、`roots` 11 個（多 3 個）。全部 stub 94＋2 個、payload 30 個。
- 測試的環境快照原本整個跳過 `Data`，改成只跳過 `Data\Dew\pending`，解除安裝資料夾有沒有收乾淨也比得到。

### 手動測試（2026-12-12）

Haze 0.2.0 裝進測試環境（機碼 `Software\DewTest\m010`）：安裝目錄只剩 `Haze.exe`、`LICENSE.txt`；`uninstall.exe` 和日誌在 `Data\Dew\Uninstall\<App ID>\`；`UninstallString` 指到那裡。測完已刪掉測試機碼和測試資料夾。
