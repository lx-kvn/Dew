# 150：桌面的位置、兩種日誌項目、允許的根和還原

- 狀態：完成（`feat(stub): 日誌支援建立和移除桌面捷徑`）
- 危險區：是。`journal/`、`roots.rs`、`undo.rs`、`uninstall.rs` 和 `ops/`
- 建議模型：Sonnet
- 審查：Opus 逐行審查
- 依賴：149
- 相關：ADR-0020 第 2、3、5、6 節，ADR-0002

## 要做什麼

加入建立和移除桌面捷徑的動作，以及對應的日誌項目和還原。安裝流程還不會呼叫這些動作，由任務單 151 接上。

## 要改的檔案

- `crates/stub/src/env.rs`，以及因為 `Env` 多了欄位而無法編譯的測試
- `crates/stub/src/install.rs`，只修改 `prepare_test_env`
- `crates/stub/src/journal/mod.rs` 和它的測試
- `crates/stub/src/roots.rs`、`crates/stub/src/roots/tests.rs`
- 新增 `crates/stub/src/ops/desktop.rs` 和 `crates/stub/src/ops/desktop/tests.rs`；`ops/mod.rs` 只加入模組
- `crates/stub/src/ops/shortcut.rs`，只把 `save_link` 改成 `pub(crate)`
- `crates/stub/src/undo.rs`、`crates/stub/src/undo/tests.rs`
- `crates/stub/src/uninstall.rs` 的 `split`、`crates/stub/src/uninstall/tests.rs`
- `crates/stub/src/item.rs`、`crates/stub/src/main.rs` 的 `left_over`、`crates/stub/src/ui/view.rs` 的項目文字、`crates/stub/src/ui/texts.rs`
- `crates/stub/Cargo.toml`，只在需要新的 `windows` 功能名稱時

其他檔案只在新的列舉值讓 `match` 無法編譯時修改，並在回報中列出。

## 1. 位置

`Env` 新增欄位，放在 `start_menu_dir` 後面：

```rust
/// 桌面。查不到位置時是 `None`，這時不處理桌面捷徑（ADR-0020）。
pub desktop_dir: Option<PathBuf>,
```

| 建構函式 | 值 |
|---|---|
| `current_user` | `known_folder(&FOLDERID_Desktop).ok()` |
| `all_users` | `known_folder(&FOLDERID_PublicDesktop).ok()` |
| `for_test` | `Some(root.join("Desktop"))` |
| `for_test_all_users` | `Some(root.join("Machine").join("Desktop"))` |

`prepare_test_env` 在 `desktop_dir` 有值時建立它。正式的程式碼不建立桌面資料夾。

## 2. 日誌項目

`Op` 在最後新增兩個值，`NAMES` 依照相同順序加入名稱：

```rust
/// 在桌面建立捷徑。`name` 是包含 `.lnk` 的檔名，資料夾由 `Env` 決定（ADR-0020）。
CreateDesktopShortcut { name: String, target: PathBuf },
/// 從桌面移除由舊版建立的捷徑。`target` 用來在回滾時重新建立。
RemoveDesktopShortcut { name: String, target: PathBuf },
```

- `op` 的名稱是 `create_desktop_shortcut` 和 `remove_desktop_shortcut`。
- `file_content`、`written` 和 `moved_aside` 對兩者都回傳 `None`，注釋也要更新。
- `check` 要求 `target` 是絕對路徑，而且 `name` 通過下面的函式。

```rust
/// 桌面捷徑的檔名是否正確：只有一個元件，副檔名是 `.lnk`。
pub(crate) fn desktop_name_ok(name: &str) -> bool
```

下列任何一項成立時回傳 `false`：

- 不以 `.lnk` 結尾（不分 ASCII 大小寫），或除了 `.lnk` 沒有其他字元
- 含有 `\`、`/`、`:`、`*`、`?`、`"`、`<`、`>`、`|`，或 U+0000 到 U+001F 的字元
- 超過 255 個 UTF-16 單位

因為一定以 `.lnk` 結尾，所以不需要另外檢查 `.`、`..` 和結尾的空白。

另外新增：

```rust
/// 目前由 Dew 建立的桌面捷徑：最後一個還沒有被移除的 `create_desktop_shortcut`。
pub fn owned_desktop_shortcut(runs: &[Run]) -> Option<(String, PathBuf)>
```

依照順序讀取每一段的項目。遇到建立時記住它，遇到移除時清除記住的值。`runs` 只包含已經 commit 的段，和 `owned_path_entry` 的要求相同。

## 3. 允許的根

`AllowedRoots` 新增 `desktop_dir: Option<Comps>`。`for_run` 依照 `env.desktop_dir` 計算，下列任何一項成立時是 `None`，而且 `for_run` 不因此失敗：

- `env.desktop_dir` 是 `None`，或 `normalize` 失敗（包含網路路徑）
- 元件少於 2 個，也就是磁碟機的根目錄
- 等於 Windows 資料夾或在它底下
- 等於安裝目錄、捷徑資料夾、`data_dir`，或在其中任何一個底下

`SYSTEM_DIRS` 維持不變。安裝目錄仍然不能是桌面本身或它的上層。

```rust
/// 桌面上名稱為 `name` 的捷徑的完整路徑。沒有可以使用的桌面時是 `Ok(None)`。
pub(crate) fn desktop_shortcut_path(&self, name: &str) -> Result<Option<PathBuf>, Reject>
```

- `desktop_name_ok` 是 `false` 時回傳 `Rule::NotShortcut`。
- 從桌面資料夾到目標，每一層已經存在的項目都要檢查重新導向點。只允許雲端檔案的種類，其他種類回傳 `Rule::ReparsePoint`。查詢失敗而且不是「不存在」時回傳 `Rule::Io`。
- 雲端檔案的判斷是 `tag & 0xFFFF_0FFF == 0x9000_001A`，寫成獨立的函式 `is_cloud_tag(tag: u32) -> bool`，注釋寫出 `IO_REPARSE_TAG_CLOUD` 和 `IO_REPARSE_TAG_CLOUD_1` 到 `_F`。種類由 `FindFirstFileW` 的 `dwReserved0`，或以 `FILE_FLAG_OPEN_REPARSE_POINT` 開啟後的 `FileAttributeTagInfo` 取得。

`check_op` 對兩種新項目的規則相同：

1. `name` 通過 `desktop_name_ok`，否則是 `Rule::NotShortcut`。
2. `target` 正規化後在安裝目錄底下，而且不是安裝目錄本身。這裡只比對文字，不查詢檔案系統。
3. `desktop_dir` 是 `None` 時仍然接受，因為還原時不會做任何事。

現有的 `check_path`、`check_shortcut` 和其他項目的規則都不變，不能因此允許桌面。

## 4. 動作

`ops/desktop.rs`：

```rust
pub enum Created {
    Created,
    /// 桌面已經有同名的項目，沒有更動，也沒有寫進日誌。
    AlreadyThere,
    /// 沒有可以使用的桌面，沒有寫進日誌。
    Unavailable,
    /// 已經寫進日誌，但是無法建立捷徑。桌面沒有留下這次建立的檔案。
    Failed(io::Error),
}

pub enum Removed {
    Removed,
    /// 桌面沒有這個捷徑，沒有寫進日誌。
    NotThere,
    Unavailable,
    /// 已經寫進日誌，但是無法移除捷徑。
    Failed(io::Error),
}

/// 桌面捷徑的檔名，規則和「開始」功能表的捷徑相同。
pub fn shortcut_name(app_name: &str, target: &Path) -> String

/// 桌面目前是否有名稱為 `name` 的項目。沒有可以使用的桌面時是 `false`。
pub fn exists(roots: &AllowedRoots, name: &str) -> io::Result<bool>

pub fn create(rec: &mut Recorder, roots: &AllowedRoots, name: &str, target: &Path)
    -> Result<Created, RecordError>
pub fn remove(rec: &mut Recorder, roots: &AllowedRoots, name: &str, target: &Path)
    -> Result<Removed, RecordError>

pub(crate) fn undo_create(roots: &AllowedRoots, name: &str) -> Outcome
pub(crate) fn undo_remove(roots: &AllowedRoots, name: &str, target: &Path) -> Outcome
```

`shortcut_name` 使用現有的 `shortcut_path` 並取最後一個元件，不重新實作名稱的處理。

`create` 的順序：

1. 取得路徑。`None`、被拒絕，或桌面資料夾不存在時，回傳 `Unavailable`。
2. 以 `symlink_metadata` 檢查。已經存在任何種類的項目時回傳 `AlreadyThere`。查詢失敗而且不是「不存在」時回傳 `Unavailable`。
3. 寫入日誌。只有這一步的錯誤以 `Err` 回傳。
4. 以 `create_new` 建立空的檔案，再呼叫 `save_link`。
5. `create_new` 失敗時直接回傳 `Failed`，不刪除任何檔案。`save_link` 失敗時刪除剛建立的檔案，再回傳 `Failed`。

`remove` 的順序：

1. 取得路徑。`None`、被拒絕或查詢失敗時回傳 `Unavailable`。
2. 檔案不存在時回傳 `NotThere`。不是一般檔案時也回傳 `NotThere`，不更動它。
3. 寫入日誌，再以 `delete_link` 刪除。失敗時回傳 `Failed`。

`delete_link` 是這個模組的私有函式，由 `remove` 和 `undo_create` 共用：

- 以 `DELETE | FILE_READ_ATTRIBUTES` 和 `FILE_FLAG_OPEN_REPARSE_POINT` 開啟檔案。
- 以同一個 handle 確認它不是資料夾、重新導向點的種類是沒有或雲端檔案，而且 `GetFinalPathNameByHandleW` 的結果通過現有的 `opened_matches`。
- 以同一個 handle 刪除，使用專案現有的刪除函式。不能在檢查之後改用路徑刪除。

## 5. 還原

| 項目 | 回滾 | 解除安裝 |
|---|---|---|
| `CreateDesktopShortcut` | `undo_create` | `undo_create` |
| `RemoveDesktopShortcut` | `undo_remove` | `Skipped(Why::NotFound)`，和 `RemoveFile` 相同 |

`undo_create`：

| 情況 | 結果 |
|---|---|
| 沒有可以使用的桌面，或檔案不存在 | `Skipped(Why::NotFound)` |
| `desktop_shortcut_path` 被拒絕 | `Refused` |
| 是資料夾 | `Kept(Why::WrongKind)` |
| 已刪除 | `Done` |
| 其他錯誤 | `Failed` |

`undo_remove`：

| 情況 | 結果 |
|---|---|
| 沒有可以使用的桌面，或桌面資料夾不存在 | `Skipped(Why::NotFound)` |
| 被拒絕 | `Refused` |
| 桌面已有同名的項目 | `Skipped`。沿用 PATH 還原已經使用的原因，沒有合適的才新增 `Why::AlreadyThere` |
| 已重新建立 | `Done` |
| 其他錯誤 | `Failed`。`save_link` 失敗時先刪除剛建立的空檔案 |

`uninstall::split` 把兩種項目都當成本體，不是入口。

## 6. 畫面文字

`Item` 新增 `DesktopShortcut`。`left_over` 對兩種項目都使用它。

| 項目 | tw | cn | en | ja |
|---|---|---|---|---|
| `ITEM_DESKTOP` | 桌面捷徑 | 桌面快捷方式 | Desktop shortcut | デスクトップのショートカット |

## 測試

所有測試使用 `TestEnv` 的資料夾，不能取得或寫入真正的桌面。`Env` 現有的正式環境測試只檢查路徑，可以加上 `desktop_dir`。

- 日誌：兩種項目寫入再讀回相同；`desktop_name_ok` 的每一項規則；`name` 含有 `\` 或 `..\x.lnk` 時，讀取失敗；`target` 是相對路徑時失敗。
- `owned_desktop_shortcut`：沒有項目；只有建立；建立後移除；移除後再建立另一個名稱；兩段都有建立時取後面的。
- 允許的根：`desktop_dir` 是 `None`、網路路徑、`C:\`、安裝目錄底下時，`for_run` 成功，而且路徑是 `None`；`target` 在安裝目錄外、等於安裝目錄時被拒絕；`check_path` 和 `CreateFile` 仍然拒絕桌面上的檔案；`create_shortcut` 仍然拒絕桌面上的 `.lnk`。
- `is_cloud_tag`：`0x9000001A`、`0x9000101A`、`0x9000F01A` 是 `true`；junction 的 `0xA0000003`、符號連結的 `0xA000000C` 和 `0` 是 `false`。
- 重新導向點：桌面資料夾是 junction 時，建立回傳 `Unavailable`，還原是 `Refused`，junction 指向的資料夾沒有任何變更。
- 建立：成功後檔案存在，目標正確，日誌有一項；已有同名檔案時內容不變，日誌沒有新項目；桌面資料夾不存在時是 `Unavailable`，也不建立資料夾。
- 移除：成功後檔案不存在；檔案不存在時日誌沒有新項目；同名的資料夾不受影響。
- 還原：上面兩個表格的每一列。另外包含日誌已寫入但檔案還沒有建立，以及日誌已寫入但檔案還沒有移除的情況。
- 桌面移動：以 `Desktop` 建立捷徑後，把檔案移到另一個資料夾，再把 `Env` 的 `desktop_dir` 換成那個資料夾。解除安裝可以刪除捷徑，而且結果是乾淨的。
- 解除安裝：日誌含有 `CreateDesktopShortcut`，而 `desktop_dir` 是 `None` 時，可以完成。
- `left_over`：桌面捷徑沒有刪除時，清單包含 `DesktopShortcut`。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p stub -- --test-threads=1
```

## 審查時會特別檢查的地方

- 每一條刪除路徑都以同一個 handle 檢查和刪除，而且只能刪除桌面直接一層的 `.lnk`。
- 修改過的日誌不能用新的項目刪除或建立其他位置的檔案。
- 沒有放寬其他項目的重新導向點檢查。
- 先寫入日誌，再建立或移除捷徑。

## 不要做的事

- 不要執行正式環境的安裝檔或解除安裝程式，不要觸發權限確認視窗。
- 不要讀寫真正的桌面、「開始」功能表和 `HKCU\Software\DewTest` 以外的登錄表。
- 不要加入新的套件。不要修改 `docs/`、`CLAUDE.md` 和 `CONTEXT.md`。
- 不要 commit，也不要推送。

單子沒有寫到、需要自行判斷的地方，要在回報中逐項列出。
