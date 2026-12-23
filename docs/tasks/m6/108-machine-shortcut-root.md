# 108：正式的整台電腦範圍可以使用所有人的程式集資料夾

- 狀態：完成（跟這次 commit 一起）
- 危險區：是（`crates/stub/src/roots.rs`）
- 建議模型：Sonnet
- 審查：Opus 逐行審查
- 依賴：090
- 相關：ADR-0006、ADR-0015，任務單 098

## 要做什麼

任務單 098 的手測步驟 B1 失敗。使用者開啟安裝檔時出現訊息框，內容是「無法使用預設的安裝位置。」，原因是「拒絕「…\Start Menu\Programs」：不能用這個位置：所有人的程式集」。

`Env::all_users` 的 `start_menu_dir` 是 `FOLDERID_CommonPrograms`。`AllowedRoots::for_run` 檢查捷徑資料夾時，會拒絕 `SYSTEM_DIRS` 裡的每一個資料夾，而 `SYSTEM_DIRS` 包含 `FOLDERID_CommonPrograms`。所以正式的整台電腦範圍一定失敗。測試環境使用暫存資料夾，自動測試沒有遇到這個情況。

本單讓正式的整台電腦範圍可以把所有人的程式集當成捷徑資料夾，並補上使用正式環境的唯讀測試。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/roots.rs`
- `crates/stub/src/roots/tests.rs`
- `crates/stub/src/install/tests.rs`（只新增一個測試）

## 作法

1. 在 `SYSTEM_DIRS` 上方新增常數 `const COMMON_PROGRAMS: &str = "所有人的程式集";`，`SYSTEM_DIRS` 裡 `FOLDERID_CommonPrograms` 那一項改用這個常數。`SYSTEM_DIRS` 的項目不增加也不減少。
2. 在 `for_run` 檢查捷徑資料夾的迴圈（`if same(dir, &shortcut)` 那一段）之前，計算 `let machine = env.scope == Scope::AllUsers && env.reg_root == RegRoot::Hklm;`。
3. 迴圈裡遇到 `machine` 成立而且 `*what == COMMON_PROGRAMS` 的項目時跳過，其他項目照原本的方式比對。
4. 在 `SYSTEM_DIRS` 的文件注釋補充說明：正式的整台電腦範圍以所有人的程式集作為捷徑的根，所以只有檢查捷徑資料夾時略過這一項，檢查安裝目錄時仍然拒絕。

各種情況的結果如下。

| `scope` | `reg_root` | `start_menu_dir` | 結果 |
|---|---|---|---|
| `AllUsers` | `Hklm` | 所有人的程式集 | 允許 |
| `AllUsers` | `Hkcu` | 所有人的程式集 | 拒絕，`ForbiddenRoot(COMMON_PROGRAMS)` |
| `CurrentUser` | `Hklm` | 所有人的程式集 | 拒絕，`ForbiddenRoot(COMMON_PROGRAMS)` |
| `CurrentUser` | `Hkcu` | 所有人的程式集 | 拒絕，`ForbiddenRoot(COMMON_PROGRAMS)` |
| `AllUsers` | `Hklm` | 其他系統資料夾 | 拒絕。離磁碟機根目錄不到兩層時是 `TooShallow`，其他是 `ForbiddenRoot(_)` |

安裝目錄和本程式自己的資料夾的檢查都不改。`check_shortcut` 也不改，捷徑仍然只能是捷徑資料夾直接底下的 `.lnk`。

## 測試

下列測試使用正式環境的路徑，但是只能呼叫 `for_run`、`check_*` 和 `install::check`。這些函式只讀取屬性和登錄表，不會寫入。測試不可以建立、修改或刪除正式位置的任何檔案、資料夾和機碼。路徑一律從 `Env::all_users()` 或 `known_folder` 取得，不可以寫死。

`crates/stub/src/roots/tests.rs`：

1. `整台電腦的正式環境建得出允許的根`：以 `Env::all_users()` 和安裝目錄 `programs_dir\DewTest-108` 呼叫 `for_run`，結果成功。接著檢查下列項目。
   - `check_shortcut(start_menu_dir\DewTest-108.lnk)` 成功。
   - `check_shortcut(start_menu_dir\DewTest-108\a.lnk)` 是 `NotShortcut`。
   - `check_shortcut(start_menu_dir\DewTest-108.txt)` 是 `NotShortcut`。
   - `check_shortcut(start_menu_dir)` 是 `IsRoot`。
   - `check_in_install_dir(安裝目錄\a.exe)` 成功。
   - `check_in_uninstall_dir(uninstall_dir(&env, APP)\uninstall.exe)` 成功。
   - `check_key("HKLM", uninstall_key_parent\APP)` 成功，根改成 `"HKCU"` 時是 `BadRegRoot`。
2. `只有正式的整台電腦範圍可以用所有人的程式集`：以 `Env::all_users()` 為基礎，分別改成上表第二到第四列的組合，安裝目錄用 `install()`。三種都是 `ForbiddenRoot(COMMON_PROGRAMS)`。
3. `整台電腦範圍的捷徑資料夾不能是其他系統資料夾`：以 `Env::all_users()` 為基礎，把 `start_menu_dir` 分別換成 `FOLDERID_CommonStartMenu`、`FOLDERID_ProgramData`、`FOLDERID_Desktop` 和 `FOLDERID_ProgramFiles`。`FOLDERID_ProgramData` 和 `FOLDERID_ProgramFiles` 只有一層，結果是 `TooShallow`。另外兩個是 `ForbiddenRoot(_)`。
4. `整台電腦範圍的安裝目錄不能在所有人的程式集`：以 `Env::all_users()` 呼叫 `for_run`，安裝目錄分別是 `start_menu_dir`、`start_menu_dir\Foo` 和 `start_menu_dir` 的上層，都是 `ForbiddenRoot(_)`。

`crates/stub/src/install/tests.rs`：

5. `整台電腦的正式環境可以檢查安裝檔`：在 `TestEnv` 的暫存資料夾寫一個測試安裝檔，`app_id` 是 `de000000000000000000000000000108`，`folder_name` 是 `DewTest-108`。以 `Env::all_users()` 呼叫 `check`，結果成功，`kind` 是 `Fresh`，`install_dir` 是 `programs_dir\DewTest-108`，`conflict` 是 `None`。

修正之前，測試 1 和 5 必須失敗。請先寫測試並執行一次，把失敗訊息寫在回報裡，再修改 `roots.rs`。

## 做完長什麼樣子

- 五個新測試和所有既有測試都通過，既有測試沒有修改。
- 三個自動檢查都通過，沒有新增 `#[allow]`。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
```

## 審查重點

- 略過的項目只有所有人的程式集，條件同時檢查 `scope` 和 `reg_root`。
- 安裝目錄的檢查沒有放寬。
- 使用正式環境的測試沒有任何寫入。

## 不要做的事

- 不要執行 `setup.exe`、`uninstall.exe` 或 `--cleanup`，不要使用 `runas`，不要觸發權限確認視窗。
- 不要寫入 `HKLM`、Program Files、ProgramData 或開始功能表。
- 不要從 `SYSTEM_DIRS` 移除項目，不要改錯誤訊息的文字。
- 不要 commit，也不要推送。
- 單子沒有寫到、需要自行判斷的地方，在回報中逐項列出。
