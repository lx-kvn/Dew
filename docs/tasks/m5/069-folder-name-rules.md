# 069：安裝資料夾名稱的規則只留在負載一份

- 狀態：完成
- 危險區：是（只改 `crates/stub/src/ops/shortcut.rs` 的保留名稱判斷，不改任何刪除或寫入的程式）
- 建議模型：Sonnet
- 審查：Opus 逐行審查，並在本機跑三個自動檢查
- 依賴：無
- 相關：ADR-0008（負載格式）、ADR-0013（撞名時的名稱）、CONTEXT.md 的「清單」「撞名時的名稱」、M5 架構檢討的候選 03

## 要做什麼

安裝資料夾名稱（清單的 `folder_name`）和撞名時的名稱（`conflict_folder_name`）的規則，目前散在四個地方，彼此不完全一致：

- `crates/payload/src/manifest.rs` 的 `check_folder_name`、`check_component`、`is_reserved`。這是正式的規則，安裝檔讀負載時也用它。
- `crates/builder/src/config.rs` 的 `check_conflict_folder_name`。它多了「撞名時的名稱不能跟安裝資料夾名稱相同（不分大小寫）」這條規則，但負載的 `Manifest::validate` 沒有這條規則。打包設定檔的 `folder_name` 本身在讀檔、存檔、`to_plan` 時都沒有被檢查，要到 `build` 才會失敗。
- `crates/builder/src/name.rs` 的 `folder_from_name` 自己判斷保留名稱，而且只擋 CON、PRN、AUX、NUL、COM0～9、LPT0～9，`CONIN$` 會通過。
- `crates/packager/src/form.rs` 的 `conflict_error` 為了顯示不同的原因，把負載的規則重寫一次（`is_reserved_name` 是負載 `is_reserved` 的逐字複本，`MAX_CONFLICT_NAME_LEN` 是 `MAX_COMPONENT_LEN` 的複本），最後再呼叫負載的檢查兜底。
- `crates/stub/src/ops/shortcut.rs` 的 `is_reserved` 是第三份保留名稱的判斷。

本張單讓負載成為唯一擁有這些規則的模組。負載的檢查改為回傳「哪一條規則沒通過」，其他地方都呼叫負載，不再自己寫規則。

### 1. 負載：`crates/payload/src/manifest.rs`

1. 新增下列型別，放在 `check_path` 之前：

   ```rust
   /// 安裝資料夾名稱或路徑元件不合格的原因。
   #[derive(Clone, Copy, Debug, PartialEq, Eq)]
   pub enum NameError {
       /// 空字串。
       Empty,
       /// 是 `.` 或 `..`。
       DotOrDotDot,
       /// 安裝資料夾名稱含 ASCII 以外的字元。只有 `check_folder_name` 會回傳這個。
       NonAscii,
       /// 含 U+0000～U+001F 的控制字元。
       Control,
       /// 含 `\ / : * ? " < > |` 之一。
       BadChar,
       /// 以空白或 `.` 結尾。
       Trailing,
       /// UTF-16 長度超過 `MAX_COMPONENT_LEN`。
       TooLong,
       /// 是 Windows 保留的名稱。
       Reserved,
   }

   impl NameError {
       /// 原因的說明文字。
       pub fn reason(self) -> &'static str
   }

   impl std::fmt::Display for NameError  // 輸出 `reason()`
   impl std::error::Error for NameError {}
   ```

   `reason()` 的文字沿用目前 `check_component` 與 `check_folder_name` 回傳的字串，對應如下：

   | 變體 | 文字 |
   |---|---|
   | `Empty` | `有空的路徑元件` |
   | `DotOrDotDot` | `不能是 . 或 ..` |
   | `NonAscii` | `安裝資料夾名只能用 ASCII` |
   | `Control` | `含控制字元` |
   | `BadChar` | `含不允許的字元 \ / : * ? " < > \|`（字串內容與目前程式碼相同） |
   | `Trailing` | `不能以空白或 . 結尾` |
   | `TooLong` | `路徑元件太長` |
   | `Reserved` | `是 Windows 保留的名稱` |

2. `check_component` 的簽章改成 `pub(crate) fn check_component(c: &str) -> Result<(), NameError>`。檢查的順序和條件都不改，只把每個 `Err("…")` 換成對應的變體。控制字元的條件維持 `(ch as u32) < 0x20`，不要改成 `char::is_control`，因為那會讓已經做好的安裝檔中檔名含 U+007F 的負載讀不出來。
3. `check_path` 裡的 `check_component(c).map_err(|r| bad_path(path, r))` 改成 `map_err(|r| bad_path(path, r.reason()))`。
4. `check_folder_name` 的簽章改成 `pub fn check_folder_name(name: &str) -> Result<(), NameError>`。ASCII 檢查在最前面，回傳 `NameError::NonAscii`，之後呼叫 `check_component`。
5. `is_reserved` 改名為 `is_reserved_name`，改成 `pub fn`，內容不改。文件注釋補一句「安裝檔的捷徑名稱和打包核心取安裝資料夾名稱時也用這個判斷」。
6. `Manifest::validate` 裡，檢查完 `conflict_folder_name` 的規則之後，加上下面的檢查：

   ```rust
   if name.eq_ignore_ascii_case(&self.folder_name) {
       return invalid("conflict_folder_name 不能跟 folder_name 一樣（不分大小寫）");
   }
   ```

   `validate` 裡另外兩處 `map_err(|r| bad_path(…, r))` 改成 `r.reason()`。

7. `crates/payload/src/lib.rs` 的 `pub use manifest::{…}` 加上 `NameError` 和 `is_reserved_name`。

### 2. 打包核心：`crates/builder`

1. `src/name.rs`：
   - 保留 `pub use payload::check_folder_name;`，並加上 `pub use payload::NameError;`。
   - `folder_from_name` 改成下面的寫法。過濾字元、去頭尾空白和結尾 `.` 的部分不改，最後的判斷改為呼叫負載的檢查：

     ```rust
     pub fn folder_from_name(name: &str) -> Option<String> {
         let kept: String = /* 與目前相同 */;
         let folder = kept.trim().trim_end_matches(['.', ' ']).to_string();
         check_folder_name(&folder).is_ok().then_some(folder)
     }
     ```

     文件注釋的最後一句改成「取完不符合 `check_folder_name` 的規則（例如是空的、是 Windows 保留的名稱或太長）就回傳 `None`」。
2. `src/lib.rs`：`pub use name::check_folder_name;` 那一行改成 `pub use name::{NameError, check_folder_name};`。
3. `src/config.rs`：
   - `ConfigError` 新增變體 `BadFolderName(String)`，文件注釋寫「安裝資料夾名稱不合格」。
   - `Display` 的 `BadFolderName(why)` 輸出 `安裝資料夾名稱不合格：{why}`。`BadConflictFolderName(why)` 的輸出改成 `撞名時的名稱不合格：{why}`。
   - `check_conflict_folder_name` 改名為 `check_folder_names`，內容如下：
     1. `check_folder_name(&self.folder_name)` 失敗時回傳 `ConfigError::BadFolderName(why.to_string())`。
     2. 沒有填撞名時的名稱就回傳 `Ok(())`。
     3. `check_folder_name(name)` 失敗時回傳 `ConfigError::BadConflictFolderName(why.to_string())`。
     4. 撞名時的名稱與安裝資料夾名稱相同（不分大小寫）時，回傳 `ConfigError::BadConflictFolderName("不能跟安裝資料夾名一樣（不分大小寫）".to_string())`。
   - `load`、`save`、`to_plan` 原本呼叫 `check_conflict_folder_name` 的三個地方都改成呼叫 `check_folder_names`。

### 3. 打包工具：`crates/packager/src/form.rs`

1. 刪除 `MAX_CONFLICT_NAME_LEN` 常數和 `is_reserved_name` 函式。
2. 刪除 `ConflictError::Rejected` 變體，以及 `Display` 裡對應的分支。
3. `conflict_error` 改成下面的內容：

   ```rust
   pub fn conflict_error(&self) -> Option<ConflictError> {
       let s = self.conflict_folder_name.trim();
       if s.is_empty() {
           return None;
       }
       if let Err(e) = builder::check_folder_name(s) {
           return Some(match e {
               NameError::NonAscii => ConflictError::NonAscii,
               NameError::Control | NameError::BadChar => ConflictError::BadChar,
               NameError::Empty | NameError::DotOrDotDot | NameError::Trailing => {
                   ConflictError::Trailing
               }
               NameError::Reserved => ConflictError::Reserved,
               NameError::TooLong => ConflictError::TooLong,
           });
       }
       let folder = self.folder_name();
       if s.eq_ignore_ascii_case(&folder) {
           return Some(ConflictError::SameAsFolder(folder));
       }
       None
   }
   ```

   `use builder::{…}` 加上 `NameError`。`ConflictError` 其他變體的畫面文字都不改。

4. 這樣改之後有一個行為改變。原本打包工具把 U+007F（DEL）當成不允許的字元，負載的規則允許它，Windows 也允許它。改完之後打包工具跟負載一致，允許 U+007F。這是刻意的改變。

### 4. 安裝檔：`crates/stub/src/ops/shortcut.rs`

1. 刪除 `is_reserved` 函式。
2. `sanitize_name` 裡的 `is_reserved(&out)` 改成 `payload::is_reserved_name(&out)`。
3. 兩個函式的差別只有取主檔名之後去尾端空白的方式（`trim_end()` 與 `trim_end_matches(' ')`）。`sanitize_name` 在判斷之前已經把控制字元換成 `_`、去掉頭尾空白，所以結果相同。實作時確認這一點，並寫在回報裡。

## 要改的檔案（不在這裡的不要碰）

- `crates/payload/src/manifest.rs`
- `crates/payload/src/lib.rs`
- `crates/payload/src/tests.rs`（新增測試）
- `crates/builder/src/name.rs`
- `crates/builder/src/lib.rs`
- `crates/builder/src/config.rs`
- `crates/builder/src/config/tests.rs`（新增測試）
- `crates/builder/src/tests.rs`（只在 `folder_from_name` 的既有測試需要配合時修改，並在回報中說明）
- `crates/packager/src/form.rs`（含檔案內的測試）
- `crates/stub/src/ops/shortcut.rs`
- `docs/tasks/m5/069-folder-name-rules.md`（這張單，做完填「結果」一節）

## 做完長什麼樣子

- 整個 workspace 只剩 `payload::manifest::is_reserved_name` 一份保留名稱的判斷。`rg "fn is_reserved" crates` 只找到這一個。
- `rg "MAX_CONFLICT_NAME_LEN|ConflictError::Rejected" crates` 找不到任何結果。
- `payload::check_folder_name` 回傳 `NameError`，`check_path` 的錯誤訊息文字和改之前相同。
- `Manifest::validate` 拒絕撞名時的名稱與安裝資料夾名稱相同的清單。
- 打包設定檔的 `folder_name` 不合格時，`load`、`save`、`to_plan` 都回傳 `ConfigError::BadFolderName`。
- 下列新測試都通過，既有的測試都不需要修改斷言（`builder/src/tests.rs` 的例外要在回報中說明）。

### 新增的測試

`crates/payload/src/tests.rs`：

| 測試名稱 | 輸入 | 預期 |
|---|---|---|
| `資料夾名稱_各種原因` | 逐一測下列輸入：`""`→`Empty`，`"."`→`DotOrDotDot`，`".."`→`DotOrDotDot`，`"Haze\u{e9}"`→`NonAscii`，`"a\u{1}b"`→`Control`，`"a:b"`→`BadChar`，`"Haze."`→`Trailing`，`"Haze "`→`Trailing`，`"a"` 重複 256 次→`TooLong`，`"CON"`→`Reserved`，`"conin$.txt"`→`Reserved` | `check_folder_name` 回傳對應的 `Err` |
| `資料夾名稱_合格` | `"Haze"`、`"Haze 2"`、`"a\u{7f}b"`、`"COM10"`、`"LPT"` | `Ok(())` |
| `保留名稱` | `"CON"`、`"con.txt"`、`"Com1"`、`"COM¹"`、`"LPT9.app"`、`"CONOUT$"` 為 `true`；`"COM10"`、`"CONSOLE"`、`"LPT"`、`"AUXX"` 為 `false` | `is_reserved_name` 的回傳值 |
| `清單_撞名時的名稱跟安裝資料夾同名_拒絕` | 合格的清單，`folder_name = "Haze"`、`conflict_folder_name = Some("haze")` | `validate()` 回傳 `PayloadError::ManifestInvalid`，訊息含 `conflict_folder_name` |
| `清單_路徑錯誤訊息不變` | 清單中一個檔案路徑是 `"a/CON"` | `validate()` 回傳 `BadPath`，`reason` 是 `"是 Windows 保留的名稱"` |

建立合格清單的方式沿用 `tests.rs` 既有的輔助函式。

`crates/builder/src/config/tests.rs`：

| 測試名稱 | 情境 | 預期 |
|---|---|---|
| `安裝資料夾名稱不合格_讀檔失敗` | 寫一份 `folder_name` 是 `"CON"` 的設定檔，再 `load` | `Err(ConfigError::BadFolderName(_))` |
| `安裝資料夾名稱不合格_存檔失敗` | `BuildConfig` 的 `folder_name` 是 `"a:b"`，呼叫 `save` | `Err(ConfigError::BadFolderName(_))`，而且檔案沒有被建立 |
| `安裝資料夾名稱不合格_to_plan_失敗` | 同上，呼叫 `to_plan("1.0")` | `Err(ConfigError::BadFolderName(_))` |

`crates/builder/src/name.rs` 如果沒有測試模組，在 `crates/builder/src/tests.rs` 加上：

| 測試名稱 | 輸入 | 預期 |
|---|---|---|
| `從名稱取資料夾_保留名稱` | `"CONIN$"`、`"con"` | `None` |
| `從名稱取資料夾_太長` | `"a"` 重複 300 次 | `None` |
| `從名稱取資料夾_一般` | `"Haze"`、`"Haze: Pro"` | `Some("Haze")`、`Some("Haze Pro")` |

`crates/packager/src/form.rs` 的測試模組：

| 測試名稱 | 情境 | 預期 |
|---|---|---|
| `撞名時的名稱_DEL_允許` | 撞名時的名稱填 `"Haze\u{7f}"` | `conflict_error()` 回傳 `None` |
| `撞名時的名稱_點點` | 填 `".."` | `Some(ConflictError::Trailing)` |
| `撞名時的名稱_太長` | 填 `"a"` 重複 256 次 | `Some(ConflictError::TooLong)` |

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
```

stub 的測試約需 5 分鐘，不要平行執行。

## 審查重點

- `check_component` 的檢查順序和條件是否與改之前完全相同，控制字元的條件是否仍是 `< 0x20`。
- `sanitize_name` 的結果在所有既有測試中是否不變。
- 打包工具的 `conflict_error` 是否不再自己判斷任何規則（只剩空字串和同名兩項）。

## 不要做的事

- 不要改 `check_component` 的規則本身，也不要改錯誤訊息的文字。
- 不要改打包工具畫面上的任何文字。
- 不要改 `crates/stub/src/ops/files.rs` 裡的 `check_component`。它檢查的是安裝時的檔案路徑，回傳型別不同，不在這張單的範圍。
- 不要加 `#[allow(...)]`。
- 不要 commit。Opus 審查後才 commit。

## 回報

做完在下面「結果」一節寫出以下內容：

- 改了哪些地方，以及四個指令的結果（通過的測試數量）。
- `sanitize_name` 行為相同的確認結果。
- 單子沒有寫到、自己判斷的地方，逐項列出。

## 結果

### 改了哪些地方

- `crates/payload/src/manifest.rs`：新增 `NameError` 與 `reason()`，`check_component` 和 `check_folder_name` 改回傳 `NameError`，`is_reserved` 改名為公開的 `is_reserved_name`。`Manifest::validate` 新增「撞名時的名稱不可與安裝資料夾名稱相同（不分大小寫）」的檢查。`check_component` 的檢查順序、條件（控制字元仍是 `< 0x20`）和訊息文字都沒有改。`crates/payload/src/lib.rs` 匯出 `NameError` 與 `is_reserved_name`。
- `crates/builder`：`name.rs` 的 `folder_from_name` 改為呼叫 `check_folder_name`，並匯出 `NameError`。`config.rs` 新增 `ConfigError::BadFolderName`，`check_conflict_folder_name` 改名為 `check_folder_names` 並先檢查 `folder_name`，兩個錯誤變體的 `Display` 改為「…不合格：{why}」。
- `crates/packager/src/form.rs`：刪除 `MAX_CONFLICT_NAME_LEN`、`is_reserved_name` 與 `ConflictError::Rejected`，`conflict_error` 只剩空字串、同名兩項自己的判斷，其餘規則由 `check_folder_name` 的 `NameError` 對應而來。
- `crates/stub/src/ops/shortcut.rs`：刪除 `is_reserved`，`sanitize_name` 改呼叫 `payload::is_reserved_name`。
- 新增的測試依單子所列的名稱加在 `payload/src/tests.rs`、`builder/src/tests.rs`、`builder/src/config/tests.rs`、`packager/src/form.rs`。既有測試的斷言都沒有修改。

### 四個指令的結果

- `cargo fmt --check`：通過。
- `cargo clippy --all-targets --locked -- -D warnings`：通過，沒有警告。
- `cargo test --locked --workspace --exclude stub`：全部通過，各測試檔通過的數量為 69、10、72、49、7，合計 207 個。
- `cargo test --locked -p stub -- --test-threads=1`：全部通過，各測試檔通過的數量為 308、28、1、6，合計 343 個。
- `rg "fn is_reserved" crates` 只剩 `is_reserved_name` 一個，`MAX_CONFLICT_NAME_LEN` 與 `ConflictError::Rejected` 已無任何結果。

### `sanitize_name` 行為相同的確認結果

stub 既有的 `sanitize_name` 測試全部不改而通過。分析上，在 ASCII 與一般空白的情況下，新舊判斷的結果相同。只有一種邊界情況不同：舊的 `trim_end()` 會去掉主檔名尾端的所有 Unicode 空白，新的 `trim_end_matches(' ')` 只去掉半形空白。因此 `CON` 後面接全形空白（U+3000）再接副檔名這類名稱，舊程式會判為保留名稱，新程式不會。Windows 是否把這種名稱當成裝置，這次沒有驗證。

### 自己判斷的地方

1. 上述 `trim_end()` 與 `trim_end_matches(' ')` 的差異，單子認為結果相同，實際上有這一個邊界差異，沒有處理，留待審查決定。
2. `check_component` 原本的文件注釋「檢查單一路徑元件」被夾在 `check_folder_name` 的注釋中間，搬到 `check_component` 上方。
3. `NameError` 放在 `check_path` 之前，並在 `Manifest::validate` 的兩處 `check_folder_name` 呼叫之後加入同名檢查，錯誤訊息文字依單子寫入。
4. `crates/packager/src/form.rs` 既有的測試「撞名時的名稱_跟負載的檢查一致」沒有修改而仍然通過。
5. 單子要求的 `builder/src/tests.rs` 測試因為 `name.rs` 沒有測試模組而加在該處，既有的 `folder_from_name` 測試不需要修改。
6. `config/tests.rs` 的讀檔失敗測試，是先用 `save` 存出合格的設定檔，再把檔案中的 `folder_name` 改成 `"CON"` 後呼叫 `load`。

### 審查

Opus 逐行審查了 diff，並在合併任務單 070 之後重跑四個指令，全部通過。`sanitize_name` 的邊界差異維持新的寫法。Windows 判斷裝置名稱時只去掉主檔名結尾的半形空白和 `.`，所以全形空白結尾的名稱不是裝置名稱，新的判斷比舊的準確。另外，`folder_from_name` 原本不把 `CONIN$`、`CONOUT$` 與 `COM¹` 這類名稱當成保留名稱，改用 `check_folder_name` 之後一併修正。
