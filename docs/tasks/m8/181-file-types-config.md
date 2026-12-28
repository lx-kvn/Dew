# 181：設定檔和負載的檔案類型

- 狀態：完成（`feat(builder): 設定檔和負載新增檔案類型`）
- 危險區：否。登錄表由後面的單處理
- 建議模型：DeepSeek，沒有回應時改用 Sonnet
- 審查：Opus。特別確認拒絕的副檔名，以及舊的設定檔和負載仍然可以讀取
- 依賴：無
- 相關：ADR-0022 第 3 節、[Issue 3](https://github.com/lx-kvn/Dew/issues/3)

## 要做什麼

打包的人可以設定 App 能開啟的副檔名。這張單新增設定檔、負載和命令列的欄位，並檢查內容。安裝檔還不會使用它們。打包工具的畫面由後面的單處理，這張單只要讓它保留設定檔原有的內容。

## 要改的檔案

- 新增 `crates/payload/src/file_type.rs`，並在 `lib.rs` 匯出
- `crates/payload/src/manifest.rs`、`tests.rs`
- `crates/builder/src/config.rs`、`config/tests.rs`、`lib.rs`、`id.rs`、`tests.rs`、`tests/cli.rs`
- `crates/builder/src/bin/dew-builder/` 底下的檔案
- `crates/packager/src/form.rs`、`make.rs`
- 其他直接列出 `Manifest`、`BuildConfig` 或 `Plan` 全部欄位的地方，例如 `crates/stub/src/env.rs`，只可以補上空的 `file_types`

## 1. `file_type.rs`

```rust
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileType {
    /// 小寫的副檔名，不含開頭的點。
    pub ext: String,
    /// 類型名稱。省略時由安裝檔產生。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}
pub const MAX_FILE_TYPES: usize = 32;
pub const MAX_EXT_LEN: usize = 32;
pub const MAX_TYPE_NAME_LEN: usize = 128;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileTypeError {
    EmptyExt, ExtTooLong(String), BadExt(String), BlockedExt(String),
    DuplicateExt(String), BadName(String), TooMany,
}
pub fn normalize_ext(text: &str) -> Result<String, FileTypeError>;
pub fn check_file_types(types: &[FileType]) -> Result<(), FileTypeError>;
```

- `normalize_ext` 去掉前後的空白，再去掉開頭的一個點，然後轉成小寫並檢查。
- 副檔名只接受 `a`–`z`、`0`–`9`、`-`、`_` 和 `+`，長度是 1 到 `MAX_EXT_LEN`。中間有點的副檔名不接受，例如 `tar.gz`，因為 Windows 只使用最後一段。
- `check_file_types` 要求 `ext` 已經是 `normalize_ext` 的結果，否則傳回 `BadExt`。它也檢查數量、重複、拒絕的副檔名和 `name`。`name` 有值時不可以只有空白、不可以有控制字元，最多 `MAX_TYPE_NAME_LEN` 個字元。`BadName` 的內容是對應的 `ext`。
- 檢查的順序是數量，再依照清單的順序檢查每一項。每一項依序檢查副檔名、重複和名稱。
- `FileTypeError` 實作 `Display`（繁體中文）和 `Error`。

拒絕的副檔名如下。這些檔案由系統執行，或會改變系統的設定。

`ade adp app appref-ms application appx appxbundle bat chm cmd com cpl desktop dll drv exe gadget hlp hta inf ins isp jar js jse lnk mmc msc msh msi msix msixbundle msp mst ocx pif ps1 ps1xml ps2 psc1 psd1 psm1 reg scf scr search-ms settingcontent-ms sct shb shs sys theme themepack url vb vbe vbs website ws wsc wsf wsh xbap`

## 2. 負載

- `Manifest` 在 `desktop_shortcut` 之後新增 `file_types: Vec<FileType>`，使用 `#[serde(default, skip_serializing_if = "Vec::is_empty")]`。
- `Manifest::validate` 呼叫 `check_file_types`，失敗時傳回 `ManifestInvalid`，內容以 `file_types ` 開頭，再接錯誤的說明。讀取和寫入負載都會經過這個檢查。
- 沒有 `file_types` 的舊負載讀成空的清單。空的清單不寫進負載，所以沒有設定時，負載和之前完全相同。

## 3. 設定檔和打包核心

- `BuildConfig` 和 `Plan` 在 `desktop_shortcut` 之後新增 `file_types: Vec<FileType>`。`FileRepr` 使用和 `Manifest` 相同的 serde 屬性，欄位也放在 `desktop_shortcut` 之後。
- `BuildConfig::load` 以 `normalize_ext` 整理每一個 `ext`，所以設定檔可以寫 `.Haze`。之後呼叫 `check_file_types`。`save` 在寫檔之前呼叫 `check_file_types`，失敗時不更動原本的檔案。
- 新增 `ConfigError::BadFileType(FileTypeError)`，說明是「檔案類型不合格：」再接錯誤的說明。
- `BuildConfig` 轉成 `Plan`，以及 `Plan` 轉成 `Manifest` 時都要帶上這個欄位。

設定檔的例子：

```json
"file_types": [
  { "ext": "haze", "name": "Haze 專案" },
  { "ext": "hzt" }
]
```

## 4. 命令列

- `init` 新增可以重複使用的 `--file-type <副檔名[=名稱]>`。第一個 `=` 之前是副檔名，之後是名稱，並去掉名稱前後的空白。有 `=` 但是名稱空白時，視為名稱不合格。
- 副檔名以 `normalize_ext` 整理。任何一項不合格時顯示錯誤，結束代碼和 `--path-exe` 找不到檔案時相同，而且不寫入設定檔。錯誤訊息要提供四種語言，做法和既有的錯誤相同。
- 建立設定檔後顯示的摘要，以及顯示設定的指令，在有檔案類型時增加一列，內容是 `.haze、.hzt`。英文使用 `, ` 分隔。
- 說明文字放在 `--no-desktop-shortcut` 之後，四種語言如下。

| 語言 | 說明 | 摘要的欄位名稱 |
|---|---|---|
| 繁體中文 | App 可以開啟的檔案類型，可重複使用 | 檔案類型 |
| 简体中文 | App 可以打开的文件类型，可重复使用 | 文件类型 |
| English | A file type the app can open; can be repeated | File types |
| 日本語 | App で開けるファイルの種類（複数回指定可） | ファイルの種類 |

## 5. 打包工具

`form.rs` 保留從設定檔讀到的 `file_types`，在 `build_config` 原樣寫回，做法和 `path_exe` 相同。沒有設定檔時是空的清單。畫面不變。

## 測試

- `normalize_ext`：`.Haze`、` haze `、`HAZE` 都得到 `haze`。空字串、只有點、`..haze`、`tar.gz`、`a b`、`中文`、`a\\b`、`a/b`、`a*`、33 個字元都失敗。32 個字元成功。
- 每一個拒絕的副檔名都失敗，大寫和開頭有點時也失敗。
- `check_file_types`：33 項、重複、未整理的大寫、名稱只有空白、名稱含控制字元、名稱 129 個字元都失敗，並確認錯誤的種類。32 項和 128 個字元成功。
- 負載：寫入再讀回的內容相同。舊負載沒有這個欄位時是空的。清單是空的時候，JSON 不含 `file_types`。清單含有 `exe` 時，讀取和寫入都失敗。
- 設定檔：寫入再讀回相同。`.Haze` 讀成 `haze`。不合格時 `load` 失敗，`save` 也失敗而且原檔不變。空的時候不寫欄位。
- 命令列：兩個 `--file-type` 寫進設定檔和負載，名稱正確。`exe` 失敗而且沒有寫入設定檔。沒有使用時設定檔不含這個欄位。
- 打包工具：設定檔的 `file_types` 原樣寫回。

## 要跑的指令

- `cargo fmt --check`
- `cargo clippy --all-targets --locked -- -D warnings`
- `cargo test --locked --workspace --exclude stub`

## 不要做的事

- 不要在安裝檔使用這個欄位，也不要修改登錄表相關的程式。
- 不要修改打包工具的畫面。
- 不要新增相依套件。不要修改 docs，不要 commit。

## 回報

單子沒有寫到而需要自行判斷的地方，要逐項列出。發現單子寫錯時停下來回報。

## 審查結果

2026-12-28 由 DeepSeek 實作，Opus 審查後沒有修改程式。拒絕的副檔名和單子相同，舊的設定檔和負載仍然可以讀取。

- 命令列沒有顯示設定的指令，所以只在 `init` 的摘要增加一列。單子這一段寫錯了。
- 新增 `ConfigError::BadFileType` 之後，`messages.rs` 和 `texts.rs` 也必須增加對應的分支和文字，單子沒有列出這兩個檔案。

## 全部單子共用的規定

- 測試不可以碰使用者真正的檔案和登錄表，檔案一律放在測試自己建立的暫存資料夾。
- 錯誤訊息和註解用繁體中文的書面語。不要為了通過檢查而加上 `#[allow(...)]`。
