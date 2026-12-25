# 138：把結束程式接到更新和解除安裝

- 狀態：完成（和這張單的狀態更新是同一個 commit）
- 危險區：是
- 建議模型：Sonnet
- 審查：Opus 逐行審查
- 依賴：136、137
- 相關：ADR-0018 第 3、4 節

## 要做什麼

畫面行程的兩個 `Worker` 實作 `end_apps`，以 136 的函式結束程式，並把結果送回 137 的畫面。整台電腦範圍在要求權限之前先查詢一次。

寫檔程式、管道的訊息種類和沒有畫面的執行方式都不變。

## 查詢要檢查的檔案

三個函式都只讀取資料，不寫入任何檔案和登錄表，也不收拾上次留下的內容。

```rust
// crates/stub/src/uninstall.rs
/// 解除安裝會刪除、所以要檢查的檔案。無法讀取日誌時是空的。
pub fn files_in_use_check(journal_path: &Path) -> Vec<PathBuf>;

// crates/stub/src/install.rs
/// 更新會取代或搬走、所以要檢查的檔案。第一次安裝或無法判斷時是空的。
pub fn files_in_use_check(env: &Env, exe: &Path, install_dir: &Path) -> Vec<PathBuf>;

// crates/stub/src/end_apps.rs
/// 正在使用檔案的程式，不包含自己。無法查詢時是空的。
pub fn find(files: &[PathBuf]) -> Vec<BusyApp>;
```

- 解除安裝的函式由 `in_use_now` 現有的前半段抽出。`in_use_now` 改成呼叫它，行為不變。
- 安裝的函式依序讀取負載、建立 `AllowedRoots`、呼叫 `state::observe` 和 `state::classify`。只有結果是 `Recognized`，而且安裝目錄通過 `check_is_install_dir` 時，才以 `in_use_targets` 傳回檔案。其他結果和任何錯誤都傳回空的清單。不可以呼叫 `cleanup_previous` 和 `secure::secure_existing`。

## `end_apps` 的實作

`InstallWorker` 和 `UninstallWorker` 都依照下列步驟。

1. 開啟名稱是 `end-apps` 的背景執行緒。無法開啟時，送出 `AppsLeft { apps, forced: force }`。這時 `apps` 由 `shown` 組成，種類是 `Window`。
2. 在背景執行緒取得要檢查的檔案。安裝使用目前選擇的範圍的 `env` 和 `install_dir`。解除安裝使用日誌的位置。
3. `force` 是真時呼叫 `end_apps::force`，否則呼叫 `end_apps::ask`。
4. 依照結果呼叫 `notify.done`。

| 結果 | 送出 |
|---|---|
| `Ended::All` | `AppsEnded` |
| `Ended::Changed(apps)` | 安裝是 `InstallInUse(apps)`，解除安裝是 `UninstallInUse(apps)` |
| `Ended::Left(apps)` | `AppsLeft { apps, forced: force }` |

5. 記錄檔寫入一行，內容是動作、畫面列出的名稱和結果。

步驟 3 和 4 寫成接受函式參數的共用函式，使測試可以換成假的 `ask` 和 `force`。

## 要求權限之前的檢查

- `InstallWorker::start_machine` 和 `UninstallWorker::start_machine` 在背景執行緒啟動寫檔程式之前，以 `end_apps::find` 查詢。
- 查到程式時送出 `InstallInUse` 或 `UninstallInUse`，不呼叫 `launcher`，並寫入記錄檔。
- 整台電腦範圍的解除安裝由解除安裝資料夾裡的程式直接開啟畫面，所以畫面行程自己正在使用 `uninstall.exe`。`find` 會排除自己。
- 視窗在要求權限之前會暫時置頂。確認這條路徑收到結果後會取消置頂。目前的程式沒有取消時，停下來回報。

## 要改的檔案

`crates/stub/src/` 的 `main.rs`、`install.rs`、`uninstall.rs`、`end_apps.rs`，以及它們的測試。不改 `elevated/`、`journal/`、`undo.rs` 和 `ui/`。

## 測試

| 名稱 | 內容 |
|---|---|
| `安裝要檢查的檔案_第一次安裝是空的` | 沒有安裝過時是空的清單 |
| `安裝要檢查的檔案_更新時包含舊的主程式` | 安裝後查詢，包含主程式和 `uninstall.exe` |
| `安裝要檢查的檔案_不寫入任何東西` | 查詢前後，暫存根目錄的檔案清單、大小和修改時間都相同。有未完成標記時也相同 |
| `解除安裝要檢查的檔案` | 安裝後查詢，包含主程式。日誌不存在時是空的 |
| `找程式時不包含自己` | 測試行程開啟檔案時，`find` 是空的 |
| `結束程式的結果對到畫面` | 三種結果、兩種身分、兩種動作，得到上表的內容 |
| `更新前查到程式時不要求權限` | 整台電腦範圍，測試 App 正在使用檔案，`launcher` 沒有被呼叫，結果是 `InstallInUse` |
| `解除安裝前查到程式時不要求權限` | 同上，結果是 `UninstallInUse` |
| `沒有程式時照常要求權限` | `launcher` 被呼叫一次 |

測試 App 使用 136 的做法，只能結束測試自己開啟的行程。

## 要跑的指令

`cargo fmt --check`、`cargo clippy --all-targets --locked -- -D warnings`、CLAUDE.md 規定的兩個測試指令。

## 審查重點

- 安裝核心和解除安裝核心自己的檢查仍然存在。
- 查詢檔案的函式沒有寫入任何東西。
- 只有使用者按下按鈕才會呼叫 `ask` 和 `force`。`start` 和 `check` 不會呼叫它們。

## 不要做的事

- 不要增加管道的訊息種類，不要讓寫檔程式結束程式。
- 不要執行安裝檔，不要使用 `runas`，不要寫入 HKLM 和 Program Files，不要 commit。
- 單子沒有寫到、需要自行判斷的地方，要在回報中逐項列出。
