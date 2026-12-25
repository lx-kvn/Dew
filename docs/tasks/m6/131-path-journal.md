# 131：讀寫 PATH、兩種日誌項目、允許的根和還原

- 狀態：完成（commit 訊息開頭為「feat(stub): 讀寫 PATH 和還原」）
- 危險區：是。寫錯會破壞使用者的 PATH，使其他程式無法執行
- 建議模型：Sonnet
- 審查：Opus 逐行審查
- 依賴：130
- 相關：ADR-0002、ADR-0013、ADR-0017，`CONTEXT.md` 的「PATH 項目」

## 要做什麼

加入修改 PATH 的底層函式、日誌的兩種項目，以及它們的檢查和還原。這張單不接上安裝流程，所以安裝檔的行為不變。

## 要改的檔案

- 新增 `crates/stub/src/ops/path_env.rs`，測試放在 `crates/stub/src/ops/path_env/tests.rs`。`crates/stub/src/ops/mod.rs` 加入模組
- `crates/stub/src/ops/registry.rs`，只在需要共用低階函式時調整可見範圍，現有行為不變
- `crates/stub/src/env.rs`
- `crates/stub/src/journal/mod.rs` 和 `journal/tests.rs`
- `crates/stub/src/roots.rs` 和 `roots/tests.rs`
- `crates/stub/src/undo.rs` 和 `undo/tests.rs`
- `crates/stub/src/uninstall.rs` 的 `split`、`crates/stub/src/main.rs` 的 `left_over`，以及其他因為新增列舉值而必須補上的 `match`

## 1. 位置

`Env` 新增 `pub path_key: String`，它是 `reg_root` 底下的相對路徑。值的名稱固定是 `Path`。

| 建立方式 | `path_key` |
|---|---|
| `current_user` | `Environment` |
| `all_users` | `SYSTEM\CurrentControlSet\Control\Session Manager\Environment` |
| `for_test` | `{reg_root}\Environment` |
| `for_test_all_users` | `{reg_root}\Machine\Environment` |

`AllowedRoots::for_run` 從 `Env` 複製 `reg_root` 和 `path_key`，並提供 `pub(crate) fn path_location(&self) -> (RegRoot, &str)`。還原時只使用這個位置，不從日誌取得位置。

## 2. 日誌

`Op` 新增兩種項目，放在列舉的最後，`NAMES` 依照相同順序加入。

```rust
/// 在 PATH 加入一個項目。`created_value` 代表 `Path` 這個值原本不存在。
AddPathEntry { dir: PathBuf, created_value: bool },
/// 從 PATH 移除一個由舊版加入的項目。`index` 是它原本的位置，從 0 開始。
RemovePathEntry { dir: PathBuf, index: u32 },
```

- `op` 名稱是 `add_path_entry` 和 `remove_path_entry`。
- `check` 要求 `dir` 是絕對路徑。
- `file_content`、`written`、`moved_aside` 都回傳 `None`。
- `SCHEMA` 維持 1。

新增 `pub fn owned_path_entry(runs: &[Run]) -> Option<PathBuf>`。它依照順序走過 `live_runs`，遇到 `AddPathEntry` 時記住 `dir`，遇到 `RemovePathEntry` 時清除，回傳最後的結果。呼叫的人只傳入已經完成的段。

## 3. 允許的根

`check_op` 對兩種項目使用同一個檢查。

- `dir` 以現有的 `normalize` 正規化，結果必須等於安裝目錄，或在安裝目錄底下。比對以路徑元件為單位。不符合時是 `Rule::OutsideRoots`。
- `dir` 的文字必須通過 `payload::path_dir_is_safe`，不符合時是 `Rule::BadChar`。
- 不檢查資料夾是否存在，也不檢查重新導向點。這裡只會修改 PATH 的文字，不會開啟這個資料夾。

## 4. PATH 的內容

`path_env.rs` 以項目的清單處理內容。

- 讀取原始資料時，類型必須是 `REG_SZ` 或 `REG_EXPAND_SZ`，資料長度必須是偶數。移除結尾的所有 NUL 之後，中間不能有 NUL，而且必須是正確的 UTF-16。任何一項不符時是「無法處理的內容」。
- 內容是空字串時，清單是空的。其他情況以每一個 `;` 分割，引號不影響分割。空的項目保留在清單裡。
- 寫回時以 `;` 連接，加上一個 NUL，並使用原本的類型。沒有修改的項目必須和原本的文字完全相同。
- 加入是在清單最後面放一個項目。例如 `a;` 加入 `d` 之後是 `a;;d`，移除 `d` 之後會恢復成 `a;`。

兩個項目是否相同的規則如下。

0. `"` 的數量是奇數時一律不相同。它是引號包住的項目被 `;` 切開後的一部分。審查時加入這一條。
1. 去除前後的空白和 `"`，把 `/` 換成 `\`，再去除結尾的 `\`。
2. 以現有的 `eq_ci` 規則比對，不分大小寫。空的項目不等於任何項目。
3. 不相同、類型是 `REG_EXPAND_SZ`，而且 PATH 的項目含有 `%` 時，以 `ExpandEnvironmentStringsW` 展開，再重複前兩步。展開後的文字只用於比對，不能寫回。展開失敗時視為不相同。

## 5. 函式

```rust
/// 加入的結果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Added { Added, AlreadyThere }

pub fn contains(root: RegRoot, key: &str, dir: &Path) -> io::Result<bool>;
pub fn add(rec: &mut Recorder, root: RegRoot, key: &str, dir: &Path) -> io::Result<Added>;
/// 回傳是否移除了項目。
pub fn remove(rec: &mut Recorder, root: RegRoot, key: &str, dir: &Path) -> io::Result<bool>;
pub(crate) fn undo_add(root: RegRoot, key: &str, dir: &Path, created_value: bool) -> io::Result<Outcome>;
pub(crate) fn undo_remove(root: RegRoot, key: &str, dir: &Path, index: u32) -> io::Result<Outcome>;
```

所有函式都以 `registry::open` 開啟機碼，不建立機碼。值的名稱是 `Path`，寫入時不改變登錄表裡原有的大小寫，因為 Windows 會保留它。

### `contains`

機碼或值不存在時是 `false`。內容無法處理時回傳 `InvalidData` 錯誤。

### `add`

1. 開啟機碼並讀取內容。機碼不存在時回傳 `NotFound`，內容無法處理時回傳 `InvalidData`。這兩種情況都不寫日誌。
2. 已經有相同的項目時回傳 `AlreadyThere`，不寫日誌也不修改。
3. 計算加入後的長度，不含結尾的 NUL。超過 32,767 個 UTF-16 單位時回傳 `InvalidInput`，不寫日誌。
4. 以 `Recorder::record` 記錄 `AddPathEntry`。
5. **重新讀取**內容，再加入項目並寫回。寫日誌需要時間，這段期間其他程式可能修改了 PATH，所以不能使用第 1 步讀到的內容。重新讀取後已經有相同的項目時，不修改並回傳 `Added`。重新讀取後內容無法處理或超過長度時，回傳錯誤，由呼叫的人回滾。
6. 值不存在時以 `REG_EXPAND_SZ` 建立。

### `remove`

讀取內容並找出**最後一個**相同的項目。機碼、值或項目不存在時回傳 `false`，不寫日誌。內容無法處理時回傳 `InvalidData`。找到時記錄 `RemovePathEntry`，重新讀取，再次找出最後一個相同的項目並移除。重新讀取後找不到時不修改，回傳 `true`。移除後內容是空的時候寫回空字串，不刪除值。

### `undo_add`

1. 機碼或值不存在時是 `Skipped(NotFound)`。
2. 內容無法處理時是 `Kept(Modified)`，不修改。PATH 已經被其他程式改成無法辨識的樣子，這時不能讓解除安裝永遠無法完成。
3. 找到時移除最後一個相同的項目，結果是 `Done`。找不到時是 `Skipped(NotFound)`。
4. 不論第 3 步是否找到，`created_value` 是 `true` 而且內容是空字串時，刪除 `Path` 這個值。這個步驟處理同一個值經過多次安裝的情況。刪除了值時，結果是 `Done`。
5. 讀取或寫入失敗時回傳錯誤，由 `undo` 轉成 `Failed`。

### `undo_remove`

1. 機碼不存在時是 `Skipped(NotFound)`。內容無法處理時是 `Kept(Modified)`。
2. 已經有相同的項目時是 `Skipped(NotFound)`，因為移除還沒有發生，或項目已經恢復。
3. 把 `dir` 放回 `min(index, 清單長度)` 的位置。值不存在時以 `REG_EXPAND_SZ` 建立。加入後超過長度上限時回傳錯誤。

## 6. 還原

| 項目 | `Mode::Rollback` | `Mode::Uninstall` |
|---|---|---|
| `AddPathEntry` | `undo_add` | `undo_add` |
| `RemovePathEntry` | `undo_remove` | `Skipped(NotFound)` |

- `undo_one` 照舊先呼叫 `check_op`，被拒絕的項目不能修改 PATH。
- `uninstall.rs` 的 `split` 把兩種項目都算成本體。
- `main.rs` 的 `left_over` 對兩種項目都使用 `Item::Registry`。

## 測試

所有測試使用 `TestEnv`，並在測試機碼底下自行建立 `Environment`。**任何測試都不能讀寫真正的 PATH。**比較內容時比對原始資料和類型，不只比對文字。

`path_env`：

- `加入再還原_內容完全相同`：原本的內容分別是一般項目、結尾有 `;`、中間有空的項目、空字串、含有 `%SystemRoot%`、含有引號、結尾沒有 NUL。兩種類型各跑一次。還原後文字和類型都相同，結尾允許統一成一個 NUL。
- `值不存在時建立_還原後刪除`。
- `值原本是空字串_還原後仍是空字串`。
- `已經有相同的項目就不加也不記`：大小寫不同、結尾有 `\`、有引號、使用 `/`、使用環境變數。環境變數使用測試行程一定存在的變數，不修改行程的環境變數。
- `REG_SZ_不展開環境變數`。
- `不誤認相似的資料夾`：`C:\t\App2`、`C:\t\App\bin` 不等於 `C:\t\App`。
- `還原只移除自己的項目`：加入之後，由測試在前面和後面各加入其他項目，還原後其他項目都在，順序不變。
- `使用者先移除了也算成功`。
- `有兩個相同的項目只移除最後一個`。
- `無法處理的內容不修改`：`REG_BINARY`、`REG_DWORD`、奇數長度、中間有 NUL、錯誤的 UTF-16。`add`、`remove` 都失敗，兩個 `undo` 都是 `Kept`，原始資料完全相同，日誌沒有新的項目。
- `太長就不加`：剛好 32,767 時成功，多一個字元時失敗。
- `機碼不存在就失敗也不建立機碼`。
- `先記再做`：允許的根拒絕時 PATH 不變。日誌已記錄但尚未寫入時，還原不改變內容。
- `記錄之後別人改了_PATH_不會被蓋掉`：以只在測試中存在的停靠點，在記錄和重新讀取之間加入其他項目，`add` 和 `remove` 各測一次。
- `移除再還原會回到原本的位置`，位置分別是最前面、中間、最後面。另外測試清單變短之後放在最後面。

`journal`：兩種項目寫入再讀出相同；`dir` 是相對路徑時拒絕；`NAMES` 的順序；`owned_path_entry` 的五種情況，包括沒有項目、加入、加入後移除、移除後加入另一個、只有回滾過的段加入。

`roots`：安裝目錄本身和子資料夾可以；上一層、相似名稱、其他磁碟機、含有 `..`、含有 `;` 或 `%` 都拒絕。

`undo`：兩種模式各跑一次；日誌的 `dir` 改成安裝目錄以外時是 `Refused`，而且 PATH 不變；同一個值經過兩段安裝，解除安裝後值被刪除。

`env`：兩種測試環境的 `path_key` 都以測試機碼開頭。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p stub -- --test-threads=1 path_env
cargo test --locked -p stub -- --test-threads=1 journal
cargo test --locked -p stub -- --test-threads=1 roots
cargo test --locked -p stub -- --test-threads=1 undo
```

完整測試由 Opus 執行。

## 審查時會特別檢查的地方

- 每一條寫回 PATH 的路徑，都使用剛讀到的內容，而且沒有改變其他項目。
- 讀取失敗、內容無法處理和長度超過上限時，一定不會寫入。
- 日誌的內容不能讓程式寫入安裝目錄以外的項目，或寫入其他登錄表位置。
- 正式環境的 `path_key` 只在 `env.rs` 出現一次，測試無法取得它。

## 不要做的事

- 不要讀寫真正的 `HKCU\Environment` 和 `HKLM`，不要使用 `setx`。
- 不要執行任何安裝檔、解除安裝程式或 `Dew.exe`，不要觸發權限確認視窗，不要使用 `runas` 或 `--cleanup`。
- 不要傳送 `WM_SETTINGCHANGE`。通知屬於任務單 132。
- 不要加入新的套件。`windows` 套件需要新的功能名稱時可以加入，並寫在回報裡。
- 不要修改 `docs/`、`CLAUDE.md` 和 `CONTEXT.md`。不要 commit，也不要推送。

單子沒有寫到、需要自行判斷的地方，要在回報中逐項列出。
