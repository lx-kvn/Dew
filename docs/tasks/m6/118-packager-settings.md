# 118：打包工具儲存語言和最近使用的設定檔

- 狀態：完成（commit 訊息開頭為「feat(packager): 儲存介面語言和最近使用的設定檔」）
- 危險區：否。只讀寫打包工具自己的設定檔，不刪除任何使用者的檔案
- 建議模型：Sonnet
- 審查：Opus
- 依賴：117
- 相關：路線圖「多語系」

## 背景

打包工具目前沒有自己的設定。歡迎視窗需要記住介面語言和最近使用的 `.dew.json` 設定檔。這張單完成儲存、讀取和更新的時機，畫面由 119 製作。

## 已經決定的事

- 設定檔是 `%LOCALAPPDATA%\Dew\settings.json`，資料夾名稱使用 `PRODUCT_NAME`。最近使用的清單是這台電腦的路徑，所以不放在會漫遊的 `%APPDATA%`。
- 最近使用的清單最多保留 6 筆，剛好是歡迎視窗不需要捲動就能顯示的數量。
- 兩個視窗同時開啟時，每次更新都先重新讀取檔案，只修改這次改變的欄位，再寫回。兩個視窗在同一瞬間寫入時以後寫入的為準。

## 要做什麼

### 1. 新增 `crates/packager/src/settings.rs`

```rust
/// 介面語言的選擇。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LangChoice { #[default] System, Fixed(Lang) }

impl LangChoice {
    /// 實際使用的語言。
    pub fn lang(self) -> Lang;
}

/// 最近使用的一個設定檔。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recent { pub path: PathBuf, pub name: String }

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settings { pub language: LangChoice, pub recent: Vec<Recent> }

/// 設定檔的位置。
#[derive(Clone, Debug)]
pub struct Store { path: PathBuf }

impl Store {
    /// 使用者的設定檔。取不到系統資料夾時是 `None`。
    pub fn for_user() -> Option<Self>;
    pub fn at(path: PathBuf) -> Self;
    /// 讀取設定。檔案不存在或無法辨識時是預設值。
    pub fn load(&self) -> Settings;
    /// 重新讀取，套用修改，再寫回。
    pub fn update(&self, change: impl FnOnce(&mut Settings)) -> io::Result<Settings>;
}

impl Settings {
    /// 把設定檔移到清單的最前面。
    pub fn remember(&mut self, path: &Path, name: &str);
    pub fn forget(&mut self, path: &Path);
}
```

檔案格式如下。語言的值是 `system`、`zh-TW`、`zh-CN`、`en` 和 `ja`。

```json
{ "format": 1, "language": "system", "recent": [{ "path": "...", "name": "Haze" }] }
```

- `load` 遇到檔案不存在、不是 JSON、`format` 不是 1 或檔案大於 1 MB 時，回傳預設值。`language` 不認得時使用 `System`。`recent` 中某一筆不正確時只略過那一筆，不影響其他內容。不是絕對路徑的項目也略過。
- `update` 發現檔案存在而且 `format` 大於 1 時，不寫入並回傳錯誤，避免舊版覆蓋新版的設定。
- 寫入時先建立資料夾，在同一個資料夾寫入名稱含有行程 id 的暫存檔，再以取代的方式改名。改名失敗時刪除自己建立的暫存檔。
- `remember` 比較路徑時不分大小寫，並把 `/` 視為 `\`。相同的檔案只保留一筆，使用新的名稱。超過 6 筆時移除最舊的項目。
- 名稱是設定檔裡的程式名稱，去掉前後的空白。空的時候使用檔名。

### 2. 連接到打包工具

- `main.rs` 新增不公開的參數 `--settings <檔案>`，供測試和手測指定設定檔的位置。沒有指定時使用 `Store::for_user()`。
- 啟動時讀取設定。介面語言的優先順序是 `--lang`、設定檔。預設是 `System`，所以打包工具從這張單開始跟隨系統的語言。
- 成功開啟 `.dew.json` 之後呼叫 `remember`。
- 製作完成並且成功儲存設定檔之後，也對這個設定檔呼叫 `remember`。沒有儲存設定檔時不呼叫。`make::run` 的 `Built` 新增 `config: Option<PathBuf>`，記錄成功儲存的設定檔。
- 寫入設定失敗時不顯示錯誤，因為它不影響打包。
- 讀寫設定都很快，可以在畫面執行緒執行。

`forget` 由 119 使用。如果因為沒有呼叫而出現警告，這張單先不加入 `forget`，並在回報中說明。

## 要改的檔案

- `crates/packager/src/settings.rs`（新增）
- `crates/packager/src/main.rs`、`window.rs`、`make.rs`、`view.rs`
- `crates/packager/Cargo.toml`：可以加入 workspace 已經使用的 `serde`、`serde_json` 和 `windows` 功能。`Cargo.lock` 中既有套件的版本不可以改變

## 測試

| 測試 | 內容 |
|---|---|
| `沒有檔案時使用預設值` | 語言是 `System`，清單是空的 |
| `寫入後讀回相同` | 五種語言，兩筆清單，路徑含有中文 |
| `壞掉的檔案使用預設值` | 空檔案、不是 JSON、`format` 是 2 |
| `較新格式不會被覆蓋` | `update` 回傳錯誤，檔案內容不變 |
| `一筆不正確時保留其他項目` | 缺少 `path`、相對路徑、型別錯誤各一筆，加上一筆正確的 |
| `不認得的語言跟隨系統` | 清單仍然保留 |
| `同一個檔案只有一筆` | 大小寫和斜線不同的相同路徑 |
| `最多六筆_最新的在前面` | 加入七筆 |
| `更新時保留另一個視窗的修改` | 兩個 `Store` 指向同一個檔案，一個修改語言，另一個加入清單 |
| `寫入後沒有留下暫存檔` | 資料夾裡只有設定檔 |
| `製作完成後記得設定檔` | `Built::config` 在儲存成功時有值，`KeepOther` 時是 `None` |

測試一律使用自己建立的暫存資料夾，不可以呼叫 `Store::for_user()` 之後寫入。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p packager
```

## 不要做的事

- 不要製作歡迎視窗和語言選單。
- 不要讀寫 `%LOCALAPPDATA%\Installer Cache`，那裡由解除安裝程式管理。
- 執行 `Dew.exe` 檢查時一定要使用 `--settings` 指向測試用的檔案，只能關閉自己啟動的行程。
- 不要 commit，也不要推送。
- 單子沒有寫到而需要自行判斷的地方，在回報中逐項列出。

## 結果

`Settings::forget` 由任務單 119 加入，因為目前沒有呼叫它的程式。
