# 183：安裝和升級時登錄檔案關聯

- 狀態：完成（`feat(stub): 安裝和升級時登錄檔案關聯`）
- 危險區：是。修改 `crates/stub/src/install.rs` 和 `install/`
- 建議模型：Sonnet
- 審查：Opus 逐行審查。特別確認升級的順序、失敗時恢復舊版的狀態，以及使用者移除過的項目不會再加入
- 依賴：181、182
- 相關：ADR-0013、ADR-0022、[Issue 3](https://github.com/lx-kvn/Dew/issues/3)

## 要做什麼

安裝、升級、重新安裝和降版時，依照負載的 `file_types` 呼叫 182 的函式，完成之後通知 Windows。解除安裝和回滾由 182 的還原處理，這張單只確認結果。

## 要改的檔案

- 新增 `crates/stub/src/install/file_types.rs` 和 `install/file_types/tests.rs`
- `install.rs`、`install/tests.rs`（加入停靠點，以及需要的 `Setup` 欄位）
- `ops/file_type.rs`、`ops/file_type/tests.rs`：只新增第 3、4 節的函式
- `main.rs`、`silent/install.rs`、`silent/uninstall.rs`：只在第 4 節列出的位置加入呼叫
- 測試需要時可以修改 `env.rs` 的 `testing`

## 1. 類型名稱

```rust
/// 沒有設定類型名稱時使用的名稱。
fn default_type_name(ext: &str, lang: Lang) -> String;
```

`HAZE` 是副檔名轉成大寫的結果。語言使用 `Lang::system()`。

| 語言 | 內容 |
|---|---|
| 繁體中文 | `HAZE 檔案` |
| 简体中文 | `HAZE 文件` |
| English | `HAZE File` |
| 日本語 | `HAZE ファイル` |

負載沒有設定名稱，而且舊版已經以 ProgID 登錄這個副檔名時，沿用舊版的名稱。這樣改變系統語言之後升級，不會只為了名稱而重新登錄。

## 2. 安裝流程

```rust
pub(super) fn apply(ctx: &mut Ctx, rec: &mut Recorder, manifest: &Manifest, main_exe: &Path)
    -> Result<(), InstallError>;
```

`run_steps` 在桌面捷徑之後、PATH 之前呼叫它。結束之前一律經過停靠點 `after_file_types`，並更新 `run_steps` 上方的停靠點說明。

只有寫入日誌失敗和停靠點會傳回錯誤。日誌失敗使用 `record_step("記檔案關聯")`。判斷或讀寫登錄表失敗時寫進記錄，繼續處理其他副檔名，安裝不會失敗。

### 2.1 先決定每一個副檔名的做法

`old` 是 `prior` 的 `journal::owned_file_types`，沒有 `prior` 時是空的。`reinstall` 使用 `path::is_reinstall`。在修改登錄表之前，先依照下表決定全部副檔名的做法。

| 負載 | 舊版的登錄 | 做法 |
|---|---|---|
| 有 | 沒有 | 以 `handler` 判斷。`None` 時以 ProgID 登錄，`Other` 時以 `SupportedTypes` 登錄 |
| 有 | ProgID，名稱和 `exe` 相同，一般升級或降版 | 不讀取也不修改登錄表 |
| 有 | ProgID，名稱和 `exe` 相同，重新安裝 | `is_registered` 是 `true` 時不修改。否則先移除，再以 `handler` 判斷並登錄 |
| 有 | ProgID，名稱或 `exe` 不同 | 先移除，再以 ProgID 登錄，不使用 `handler`。這個 App 可能已經是使用者的預設，之後才出現的其他 App 不應該改變它 |
| 有 | `SupportedTypes`，`exe` 相同，一般升級或降版 | 不讀取也不修改登錄表 |
| 有 | `SupportedTypes`，`exe` 相同，重新安裝 | 以 `handler` 判斷。`Other` 時呼叫 `add_command` 和 `add_supported` 補上缺少的內容。`None` 時移除 `SupportedTypes`，改用 ProgID 登錄 |
| 有 | `SupportedTypes`，`exe` 不同 | 先移除，再以 `handler` 判斷並登錄 |
| 沒有 | 任何一種 | 移除 |

- 比較 `exe` 使用 `files::path_key`。比較名稱要完全相同。
- 正常情況下，一個副檔名只有一種登錄。兩種都有時以 ProgID 的列處理，並移除 `SupportedTypes`。
- `main_exe` 不符合 `journal::app_exe_ok`，例如安裝路徑含有 `%` 時，不登錄任何副檔名，寫進記錄，並移除舊版的登錄。
- `handler` 失敗時不移除也不登錄這個副檔名，只寫進記錄。

### 2.2 執行的順序

1. 移除需要移除的 `SupportedTypes`。
2. 移除不再需要的命令。`old.commands` 的 `exe` 和 `main_exe` 不同，或沒有任何副檔名會使用 `SupportedTypes` 時移除。新舊主程式的檔名相同但資料夾不同時，App 的機碼是同一個，所以一定要先移除舊的命令，才能寫入新的命令。
3. 依照負載的順序處理每一個副檔名。需要先移除 ProgID 時，移除之後立刻登錄。
4. 移除負載已經沒有的 ProgID。

第一個以 `SupportedTypes` 登錄的副檔名之前呼叫一次 `add_command`。它傳回 `Conflict` 或 `Failed` 時，這次不加入任何 `SupportedTypes`，並寫進記錄。

### 2.3 移除之後是否重新登錄

- `Done`：重新登錄。
- `NotThere`：使用者已經移除。一般升級和降版不重新登錄，重新安裝時重新登錄。
- `Failed`：不登錄新的內容，舊的內容可能還在。
- `Conflict` 不會由移除的函式傳回，收到時和 `Failed` 相同。

`SupportedTypes` 換成新的 `exe` 時也使用相同的規則。

### 2.4 記錄

每一個副檔名最多一行，寫出副檔名和結果。沒有任何副檔名而且舊版也沒有登錄時，只寫「檔案關聯不需要更動」。

## 3. `is_registered`

```rust
/// 三個預設值和清單的值都和 Dew 寫入的相同。
pub fn is_registered(roots: &AllowedRoots, ext: &str, name: &str, exe: &Path) -> io::Result<bool>;
```

從 `add_type` 開頭的檢查取出，`add_type` 改為呼叫它，行為不變。

## 4. 通知

```rust
pub fn notify(env: &Env);
```

- 做法和 `path_env::notify` 相同。`write_value` 和刪除值成功時，把執行緒的 `CHANGED` 設成 `true`。`notify` 取出並重設它，而且只有 `env.notify_environment` 是 `true` 時才呼叫 `SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None)`。這個 API 沒有傳回值，所以沒有失敗的情況。
- `main.rs`、`silent/install.rs` 和 `silent/uninstall.rs` 每一個呼叫 `path_env::notify` 的地方，在它之前呼叫 `file_type::notify`，並使用相同的 `env`。PATH 的通知最多可能等待好幾秒，所以檔案關聯先通知。

## 測試

使用 `TestEnv` 和既有的 `install` 測試工具，並檢查登錄表的完整內容。至少包含下列情況。

- 全新安裝：沒有其他 App 時是 ProgID，有其他 App 時是 `SupportedTypes`，兩種混合時各自正確。沒有設定名稱時使用預設名稱。解除安裝之後和安裝之前相同，其他 App 的內容不變。
- 沒有 `file_types` 時，登錄表和日誌都沒有新的項目。
- 一般升級，設定不變：日誌沒有新的檔案關聯項目。使用者刪除過 ProgID、`OpenWithProgids` 的值或 `SupportedTypes` 時不會再加入，改變過的命令也保留。
- 重新安裝：上述內容會恢復，完整時不寫日誌。其他 App 已經移除時，由 `SupportedTypes` 改成 ProgID。
- 升級時增加、移除副檔名，以及改變名稱。已經有其他 App 時，改變名稱仍然保留 ProgID。
- 主程式改成不同檔名，以及檔名相同但在不同的子資料夾，兩種登錄都要測試。
- 升級之後由舊版沒有設定變成有設定，以及相反的情況。
- `Applications\<主程式>` 已經屬於其他 App：不修改，安裝成功，記錄中有說明，之後的解除安裝也不修改。
- 安裝資料夾的名稱含有 `%`：安裝成功，沒有登錄。
- 上述每一種升級，在 `after_file_types`、`after_path` 和 `before_commit` 失敗和取消時，登錄表和升級之前完全相同。全新安裝也相同。
- 升級兩次之後解除安裝，登錄表和第一次安裝之前相同。
- 日誌寫入失敗時傳回錯誤並回滾。登錄表無法寫入時安裝成功，記錄中有說明。沒有既有的方法可以產生這種失敗時，在回報說明，不要為此修改產品程式。
- 沒有設定名稱時改變語言再升級，名稱不變。以純函式測試決定做法的部分即可。
- 所有使用者範圍：寫在 `Machine\Classes`，並看得到目前使用者位置的其他 App。
- `notify`：測試環境不傳送，但是會重設狀態。
- `default_type_name` 的四種語言。

## 要跑的指令

- `cargo fmt --check`
- `cargo clippy --all-targets --locked -- -D warnings`
- `cargo test --locked -p stub -- --test-threads=1 file_type`，以及 `install::tests`、`install::desktop`、`install::path` 的測試。完整的測試由 Opus 執行

## 不要做的事

- 不要修改 182 的刪除和還原規則，也不要新增日誌項目。
- 不要修改畫面和打包工具，不要新增相依套件，不要修改 docs，不要 commit。

## 回報

單子沒有寫到而需要自行判斷的地方，要逐項列出。發現單子寫錯、情況互相矛盾，或照著做會刪除其他 App 的內容時，停下來回報。

## 審查結果

2026-12-28 由 Sonnet 實作，Opus 逐行審查。單子原本漏列靜默安裝和靜默解除安裝的通知，已經補上。

使用者自己刪除 `SupportedTypes` 的值並留下空的機碼時，重新安裝失敗的回滾會一併刪除這個空的機碼。內容沒有遺失，所以維持這個行為。

## 虛擬機測試

2026-12-29 在 Windows 11 25H2 以真正的安裝檔測試，10 項都通過。腳本是 `../實驗/22-檔案關聯/dew_test.py`。

- 目前使用者範圍使用靜默安裝，所有使用者範圍使用滑鼠拖曳。測試沒有自行通知 Windows，所以安裝檔傳送的通知有效。
- 沒有其他 App 使用的副檔名直接由新的 App 開啟，類型名稱和圖示正確，含有空格和中文的路徑也正確傳入。
- 已經有其他 App 的副檔名仍然由原本的 App 開啟，新的 App 出現在完整的清單中。開啟 `.txt` 時沒有出現詢問視窗。
- 升級時改變名稱、增加和移除副檔名都正確。使用者移除過的項目不會在升級時加入，同一版本重新安裝時會加入。
- 解除安裝之後，`Software\Classes` 的全部內容和安裝之前相同，兩種範圍都確認過。

第一次執行有 2 項失敗。原因是測試腳本的函式名稱和 PowerShell 內建的別名 `Diff` 相同，實際上沒有比較內容。改名之後重新執行並通過。

## 全部單子共用的規定

- 測試不可以碰使用者真正的檔案和登錄表。登錄表一律在 `HKCU\Software\DewTest\` 底下，由 `TestEnv` 建立和刪除。
- 有 `unsafe` 的地方，上面寫 `// SAFETY:` 說明為什麼安全。
- 錯誤訊息和註解用繁體中文的書面語。不要為了通過檢查而加上 `#[allow(...)]`。
