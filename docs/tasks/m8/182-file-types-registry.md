# 182：檔案關聯的登錄表、日誌和還原

- 狀態：完成（`feat(stub): 新增檔案關聯的登錄、日誌和還原`）
- 危險區：是。`Software\Classes` 由所有程式共用，寫錯或刪錯會影響其他 App
- 建議模型：Sonnet
- 審查：Opus 逐行審查。特別確認每一條刪除的路徑只會刪除 Dew 寫入而且沒有改變的內容
- 依賴：181
- 相關：ADR-0002、ADR-0022 第 2、4 節、[Issue 3](https://github.com/lx-kvn/Dew/issues/3)

## 要做什麼

新增登錄和移除檔案關聯的底層函式、日誌項目，以及回滾和解除安裝時的還原。安裝流程由任務單 183 呼叫這些函式，這張單不修改安裝流程。

Windows 的行為見 `experiments/22-file-types/README.md`。

## 要改的檔案

- 新增 `crates/stub/src/ops/file_type.rs` 和 `ops/file_type/tests.rs`，並在 `ops/mod.rs` 加入模組
- `env.rs`、`roots.rs`、`roots/tests.rs`
- `journal/mod.rs`、`journal/tests.rs`
- `undo.rs`、`undo/tests.rs`
- `uninstall.rs`、`silent/uninstall.rs` 只補上 `match` 的新分支。新的項目都屬於「本體」，在 `path_of` 傳回 `exe`
- `main.rs` 的 `left_over` 和 `uninstall/tests.rs` 只補上 `match` 的新分支
- `ops/registry.rs` 只可以把需要的函式改成 `pub(crate)`，或新增讀取和刪除單一值的小函式

## 1. 位置

`Env` 新增下列欄位，都是登錄表的相對路徑。

| 欄位 | 目前使用者 | 所有使用者 | 測試 |
|---|---|---|---|
| `classes_key`，根是 `reg_root` | `Software\Classes` | `Software\Classes` | `<測試機碼>\Classes`，所有使用者是 `<測試機碼>\Machine\Classes` |
| `classes_lookup: Vec<(RegRoot, String)>` | `HKCU` 和 `HKLM` 的 `Software\Classes` | 相同 | 上述兩個測試的位置，根都是 `HKCU` |
| `user_choice_key`，根固定是 `HKCU` | `Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts` | 相同 | `<測試機碼>\FileExts` |

`AllowedRoots` 新增 `classes_key` 和 App ID，並提供 `pub(crate) fn classes_location(&self) -> (RegRoot, &str)` 和 `pub(crate) fn prog_id(&self, ext: &str) -> String`。位置只取自 `Env`，不取自日誌。測試中的程式不可以讀寫真正的 `Software\Classes`。

## 2. 名稱和內容

- ProgID 是 `Dew.<App ID>.<ext>`。
- 開啟的命令是 `"<exe>" "%1"`，圖示是 `"<exe>",0`，類型都是 `REG_SZ`。
- `exe` 是主程式的完整路徑。路徑含有 `%` 或 `"` 時不登錄，因為 Windows 會把 `%` 當作參數。
- 字串的比較要求類型是 `REG_SZ`，而且內容完全相同。比較時忽略結尾的 NUL。
- 「App 的機碼」是 `<classes_key>\Applications\<exe 的檔名>`。

## 3. 日誌項目

```rust
/// 登錄 ProgID，並加入副檔名的 OpenWithProgids。
AddFileType { ext: String, name: String, exe: PathBuf, created_ext: bool, created_list: bool },
/// 移除由舊版登錄的檔案類型。listed 表示移除之前 OpenWithProgids 有這個值。
RemoveFileType { ext: String, name: String, exe: PathBuf, listed: bool },
/// 在 App 的機碼寫入開啟的命令。
AddAppCommand { exe: PathBuf },
RemoveAppCommand { exe: PathBuf },
/// 在 App 的機碼的 SupportedTypes 加入副檔名。
AddSupportedType { ext: String, exe: PathBuf },
RemoveSupportedType { ext: String, exe: PathBuf },
```

- `op` 的名稱是 `add_file_type`、`remove_file_type`、`add_app_command`、`remove_app_command`、`add_supported_type`、`remove_supported_type`。`Op::NAMES` 也要增加。
- `created_ext` 表示寫入之前 `.ext` 機碼不存在，`created_list` 表示 `OpenWithProgids` 機碼不存在。
- `Op::check`：`ext` 必須是 `payload::normalize_ext` 的結果，而且通過 `payload::check_file_types`。`exe` 是絕對路徑，副檔名是 `.exe`，不含 `%` 和 `"`。`name` 不是空白、沒有控制字元，最多 512 個字元。
- `file_content`、`written` 和 `moved_aside` 對新的項目都傳回 `None`。
- `AllowedRoots::check_op`：`exe` 在安裝資料夾底下，而且不是安裝資料夾本身，檢查的方式和桌面捷徑的 `target` 相同。再檢查一次 `ext`。

新增由日誌計算目前狀態的函式，依照順序走過沒有回滾的段：

```rust
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OwnedFileTypes {
    /// 以 ProgID 登錄的項目：ext、name、exe。
    pub types: Vec<(String, String, PathBuf)>,
    /// 以 SupportedTypes 登錄的項目：ext、exe。
    pub supported: Vec<(String, PathBuf)>,
    /// 已經寫入命令的 exe。
    pub commands: Vec<PathBuf>,
}
pub fn owned_file_types(runs: &[Run]) -> OwnedFileTypes;
```

加入相同的 `ext`（`types`），或相同的 `ext` 和 `exe`（`supported`）時取代原本的項目，移除時清除。`exe` 以 `files::path_key` 比較。

## 4. `ops/file_type.rs`

```rust
pub enum Handler { None, Other }
/// 判斷副檔名是否已經有其他 App。只讀取，不修改。
pub fn handler(env: &Env, roots: &AllowedRoots, ext: &str) -> io::Result<Handler>;

pub enum Changed { Done, NotThere, Conflict, Failed(io::Error) }
pub fn add_type(rec, roots, ext, name, exe) -> Result<Changed, RecordError>;
pub fn remove_type(rec, roots, ext, name, exe) -> Result<Changed, RecordError>;
pub fn add_command(rec, env, roots, exe) -> Result<Changed, RecordError>;
pub fn remove_command(rec, roots, exe) -> Result<Changed, RecordError>;
pub fn add_supported(rec, roots, ext, exe) -> Result<Changed, RecordError>;
pub fn remove_supported(rec, roots, ext, exe) -> Result<Changed, RecordError>;
```

只有寫入日誌失敗時傳回 `Err`。讀寫登錄表失敗時傳回 `Failed`，由安裝流程寫進記錄後繼續。每個函式先讀取目前的狀態，再寫日誌，最後修改登錄表。讀取失敗時不寫日誌，也不修改。

### `handler`

下列任何一項成立時是 `Other`，否則是 `None`。

1. 使用者選擇過其他 App。`<user_choice_key>\.ext` 底下的 `UserChoiceLatest` 或 `UserChoice` 機碼存在。選擇的 ProgID 先讀取 `UserChoiceLatest\ProgId` 子機碼的 `ProgId` 值，沒有時讀取 `UserChoice` 的 `ProgId` 值。它是 `roots.prog_id(ext)` 時直接傳回 `None`，不再檢查其他項目，因為使用者選擇過這個 App，重新安裝時必須登錄相同的 ProgID。
2. 在 `classes_lookup` 的任何一個位置，`.ext` 的預設值是不空白的字串，不是 `roots.prog_id(ext)`，而且這個名稱的機碼存在於任何一個位置。
3. 在任何一個位置，`.ext\OpenWithProgids` 有名稱不是 `roots.prog_id(ext)` 的值，而且這個名稱的機碼存在於任何一個位置。名稱空白的值不算。

名稱的比較不分大小寫。讀到的名稱含有 `\` 或 NUL 時視為不存在，因為它不是正確的 ProgID，而且不可以用來組成其他機碼的路徑。

### `add_type`

1. ProgID 的三個預設值都和要寫入的內容相同，而且 `OpenWithProgids` 已經有這個值時，傳回 `NotThere`，不寫日誌。否則重新安裝失敗時，回滾會刪除舊版登錄的內容。
2. 查詢 `.ext` 和 `.ext\OpenWithProgids` 是否存在，得到 `created_ext` 和 `created_list`。
3. 寫日誌 `AddFileType`。
4. 建立 ProgID 的機碼。預設值是 `name`，`DefaultIcon` 的預設值是圖示，`shell\open\command` 的預設值是命令。這個名稱只屬於這個 App，所以已經存在時直接覆寫。
5. 最後才在 `.ext\OpenWithProgids` 加入名稱是 ProgID 的值，類型是 `REG_NONE`，內容是空的。這樣 Windows 不會看到還沒有命令的項目。

不寫入 `.ext` 的預設值。內容不同的舊項目由任務單 183 先呼叫 `remove_type`，再呼叫 `add_type`，這樣回滾才能恢復舊的內容。

### `remove_type`

1. `OpenWithProgids` 沒有這個值，而且 ProgID 的機碼不存在時，傳回 `NotThere`，不寫日誌。
2. 寫日誌 `RemoveFileType`。
3. 先刪除 `OpenWithProgids` 的值，再以第 5 節的方式刪除 ProgID。不刪除 `.ext` 和 `OpenWithProgids`，因為它們由原本 `add_file_type` 的還原處理。

### `add_command`

- App 的機碼底下 `shell\open\command` 的預設值不存在時，寫日誌並寫入命令，傳回 `Done`。
- 已經存在而且相同時，傳回 `NotThere`，不寫日誌。Windows 可能在使用者自己選擇這個 App 時寫入相同的內容，解除安裝時不可以刪除它。
- 已經存在但是不同時，傳回 `Conflict`，不寫日誌，也不修改。`classes_lookup` 的其他位置有不同的命令時也相同，避免目前使用者的項目蓋過 `HKLM` 中其他 App 的同名項目。

### `remove_command`

預設值和命令相同時，寫日誌並刪除，再由內到外刪除空的 `command`、`open`、`shell` 和 App 的機碼。不同或不存在時傳回 `NotThere`。

### `add_supported`、`remove_supported`

- `add_supported` 先確認 App 的機碼的命令和這個 `exe` 相同，不同或不存在時傳回 `Conflict`。`SupportedTypes` 已經有 `.ext` 這個值時傳回 `NotThere`。否則寫日誌，再加入名稱是 `.ext`、內容是空字串的 `REG_SZ`。
- `remove_supported` 在值不存在，或命令屬於其他 `exe` 時傳回 `NotThere`。否則寫日誌並刪除這個值，再刪除空的 `SupportedTypes` 和 App 的機碼。

## 5. 還原

| 項目 | 回滾 | 解除安裝 |
|---|---|---|
| `add_file_type` | 刪除 `OpenWithProgids` 的值、刪除 ProgID，再依照 `created_list` 和 `created_ext` 刪除空的機碼 | 相同 |
| `remove_file_type` | 逐一檢查 ProgID 的三個預設值，不存在時才重新寫入，存在時不論內容都不修改。`listed` 是 `true` 而且 `OpenWithProgids` 沒有這個值時，最後才加入它。全部不需要修改時傳回 `Skipped` | `Skipped(NotFound)` |
| `add_app_command` | 命令相同時刪除它。命令不存在時只刪除空的機碼，因為可能在寫入之前中斷。命令不同時不修改 | 相同 |
| `remove_app_command` | 命令不存在時重新寫入，存在時 `Skipped` | `Skipped(NotFound)` |
| `add_supported_type` | 和 `remove_supported` 相同，但是不寫日誌。值不存在時只刪除空的機碼 | 相同 |
| `remove_supported_type` | 命令屬於這個 `exe`，而且值不存在時重新加入，否則 `Skipped` | `Skipped(NotFound)` |

`remove_supported_type` 的回滾會在 `remove_app_command` 的回滾之後執行，因為還原的順序和日誌相反。安裝流程移除時會先移除 `supported`，再移除命令。

移除可能在任何一步中斷，而且使用者改變過的 ProgID 會被保留。所以 `remove_file_type` 的回滾不可以只依照 ProgID 是否存在來決定要不要跳過，否則 `OpenWithProgids` 的值不會恢復。

`add_file_type` 的還原不論 ProgID 是否存在，都要依照 `created_list` 和 `created_ext` 檢查並刪除空的機碼。升級時可能已經由 `remove_type` 移除 ProgID，空的機碼要由原本的項目處理。

刪除 ProgID 時只處理第 4 節寫入的三個預設值，以及 `shell\open\command`、`shell\open`、`shell`、`DefaultIcon` 和 ProgID 這五個機碼。

- 每一個預設值和 Dew 寫入的內容相同時才刪除。不同時保留。
- 機碼只有在完全空白時才刪除，一律使用 `delete_key_if_empty`，不可以使用會刪除整個樹狀結構的函式。
- 有任何內容保留時傳回 `Kept`，但是仍然處理其他部分。
- `OpenWithProgids` 的值以名稱辨識。ProgID 的名稱只屬於這個 App，所以不檢查值的內容。
- 全部不存在時傳回 `Skipped(NotFound)`，因為日誌可能在修改登錄表之前中斷。
- 其中一步失敗時仍然繼續其他步驟，最後傳回第一個錯誤。

## 測試

測試一律使用 `TestEnv`。比較登錄表時，先建立測試的 `Classes` 機碼，因為正式環境一定有這個機碼，日誌也不會記錄它。至少包含下列情況。

- `handler`：完全沒有、只有自己的項目、`UserChoice`、另一個位置的預設值、預設值指向不存在的 ProgID、`OpenWithProgids` 的其他項目和過期的項目、大小寫不同的自己的名稱、名稱含有 `\`。
- `add_type`：內容、類型和順序正確，`.ext` 沒有預設值。原本已經有 `.ext` 和其他 App 的項目時，其他內容完全不變。
- `add_type` 之後還原：登錄表和之前完全相同，包括原本不存在的 `.ext`。原本存在但是空白的 `.ext` 要保留。
- 其他 App 在安裝之後加入 `OpenWithProgids` 或預設值，還原之後它們的內容不變，`.ext` 也保留。
- 使用者改變 ProgID 的命令、加入其他值或子機碼時，還原會保留它們，而且移除 `OpenWithProgids` 的值。
- `add_file_type` 只寫了日誌、只寫了一部分的登錄表時，回滾都會清除乾淨。
- `remove_type` 在刪除 `OpenWithProgids` 的值之後中斷，或刪除一部分 ProgID 之後中斷時，回滾都會恢復原狀。使用者改變過命令時，回滾保留改變的命令，並恢復 `OpenWithProgids` 的值。
- `add_type` 的內容已經相同時不寫日誌，之後回滾這一段不會刪除任何內容。
- 第一段 `add_type`，第二段 `remove_type` 再 `add_type` 新的名稱。回滾第二段之後和第一段完成時相同。兩段都解除安裝之後和安裝之前相同，由 Dew 建立的 `.ext` 也會刪除。
- `remove_type` 回滾之後恢復原狀，`listed` 是 `false` 時不加入清單。解除安裝模式不重新登錄。
- 兩個 App 使用相同的副檔名，以兩種順序解除安裝，最後都沒有殘留。第一個 App 建立 `.ext` 而且先解除安裝時，`.ext` 會留到第二個 App 移除之後，最後留下空的機碼。這是可以接受的結果，測試要固定這個行為。
- `add_command`：不存在、相同、不同的命令。相同而且不是 Dew 寫入時，解除安裝之後仍然存在。
- `add_supported` 和 `remove_supported`：其他副檔名的值不變。命令屬於其他 `exe` 時不修改。
- 依序執行 `add_command`、兩個 `add_supported`，再倒著還原，登錄表和之前完全相同。
- 日誌：六種項目寫入再讀回相同。拒絕不正確的 `ext`、`exe`、`name`。`ext` 是 `exe` 或含有 `\` 時，還原之前就會拒絕，而且登錄表不變。
- `check_op`：安裝資料夾以外的 `exe` 和安裝資料夾本身都拒絕。
- `owned_file_types`：加入、取代、移除、回滾的段和路徑大小寫不同的情況。
- `Env`：兩種測試範圍的位置都在測試機碼底下，而且彼此不同。

## 要跑的指令

- `cargo fmt --check`
- `cargo clippy --all-targets --locked -- -D warnings`
- `cargo test --locked -p stub -- --test-threads=1 file_type`，以及 `journal`、`roots`、`undo`、`uninstall`、`env` 的測試。完整的測試由 Opus 執行

## 不要做的事

- 不要寫入或刪除 `.ext` 的預設值，也不要修改 `UserChoice`。
- 不要修改安裝流程，也不要通知 Windows。這些由任務單 183 處理。
- 不要新增相依套件，不要修改 docs，不要 commit。

## 回報

單子沒有寫到而需要自行判斷的地方，要逐項列出。發現單子寫錯，或照著做會刪除其他 App 的內容時，停下來回報。

## 審查結果

2026-12-28 由 Sonnet 實作，Opus 逐行審查。第一版的刪除都會先比對內容，機碼也只在空白時刪除。審查後修改了下列各項，單子的內容已經同步更新。

- 使用者選擇過這個 App，解除安裝之後再重新安裝時，原本會判斷成有其他 App。
- 原本只查看 `UserChoice`。實機上有 22 個副檔名只有 `UserChoiceLatest`。
- 原本只檢查寫入位置的 `Applications` 項目，目前使用者的安裝可能蓋過 `HKLM` 的同名項目。
- 在建立機碼和寫入值之間中斷時，原本會留下空的機碼。

`Applications` 這一層原本不存在時，還原之後會留下空的機碼。它由所有 App 共用，所以不刪除。

## 全部單子共用的規定

- 測試不可以碰使用者真正的檔案和登錄表。登錄表一律在 `HKCU\Software\DewTest\` 底下，由 `TestEnv` 建立和刪除。
- 有 `unsafe` 的地方，上面寫 `// SAFETY:` 說明為什麼安全。
- 錯誤訊息和註解用繁體中文的書面語。不要為了通過檢查而加上 `#[allow(...)]`。
