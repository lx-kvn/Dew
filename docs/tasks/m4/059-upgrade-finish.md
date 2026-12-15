# 059：升級的收尾：刪備份、改過的留在旁邊、可以重跑

- 狀態：完成（commit 見 README 總表；2026-12-16 Sonnet 實作、Opus 審查）
- 危險區：是（刪除檔案與資料夾、當機後的收拾）
- 建議模型：Sonnet（Claude Code 的小幫手）
- 審查：Opus 逐行審查
- 依賴：058
- 相關：ADR-0013 第 3 點「完成之後」、第 9 點；ADR-0007（未完成標記）；實驗 12；任務單 058 的「結果」

## 背景

任務單 058 完成後，升級在 commit 之後只刪除未完成標記。被取代或移除的舊檔仍然留在備份暫存資料夾 `<安裝目錄>\.dew-<run>\` 裡，檔名是 `0`、`1`、`2` 這類序號。本單在 commit 之後、刪除未完成標記之前加入「收尾」，依照 ADR-0013 第 3 點處理這些備份，並刪除不再使用的空資料夾。

收尾不另外記錄日誌。每一步都依照磁碟的現況與日誌的內容重新計算，所以中途當機後再執行一次，結果會相同。

## 名詞

- **有效的段**：日誌中已經 `run_commit`、而且沒有 `abort` 的段。
- **第 k 段之前的記錄**：把第 k 段之前所有有效的段交給 `files::Recorded::from_runs` 得到的結果。它代表第 k 段開始之前，每個檔案應該有的大小與 CRC。
- **第 k 段的舊版本**：第 k 段之前最後一個有效的段的 `begin.app_version`。第 k 段如果是第一個有效的段，就沒有舊版本，這種段不會有 `replace_file` 或 `remove_file`。

## 要做什麼

### 1. 新增模組 `crates/stub/src/install/finish.rs`

在 `install.rs` 加上 `mod finish;`。模組內容如下：

```rust
/// 收尾的結果。
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Finished {
    /// 改過、已經改名搬回原資料夾的檔案（新的路徑）。
    pub kept_beside: Vec<PathBuf>,
    /// 留在備份暫存資料夾裡的東西：刪不掉的檔案或資料夾，以及名稱試到 99 仍然撞名的檔案。
    pub left_behind: Vec<PathBuf>,
    /// 給使用者看的警告，每個留下的項目一則。
    pub warnings: Vec<String>,
}

/// 收尾：處理日誌裡每一個有效的段留下的備份，再刪除用不到的空資料夾與備份暫存資料夾。
/// 只有測試模擬當機時才會回傳錯誤。
pub(super) fn finish(
    runs: &[Run],
    roots: &AllowedRoots,
    hooks: &Hooks,
    log: &mut dyn FnMut(&str),
) -> Result<Finished, InstallError>;
```

`finish` 依序做以下三步。每一步的每個動作之前都要先通過允許的根檢查，不通過的項目不處理，記一則警告並加入 `left_behind`。

#### 第 1 步：處理每個備份

依日誌順序，對每個有效的段 k 的每個 `Op::ReplaceFile { path, backup, size, crc32 }` 與 `Op::RemoveFile { path, backup }`：

1. 用 `symlink_metadata(backup)` 檢查備份：
   - 不存在：這個備份已經處理過，或是在這一段中根本沒有搬走。跳過。
   - 存在但不是一般檔案：不處理，加入 `left_behind`，記一則警告。
   - 是一般檔案：繼續下一步。
2. 呼叫 `should_keep` 決定要刪除還是留在旁邊：

   ```rust
   /// 這個備份是使用者改過的（要留在旁邊），還是可以刪除。
   /// `before` 是第 k 段之前的記錄。
   fn should_keep(op: &Op, backup_len: u64, backup: &Path, before: &Recorded, roots: &AllowedRoots) -> io::Result<bool>;
   ```

   規則依序如下，先符合的先決定：
   - `path` 在解除安裝資料夾裡（`roots.check_in_uninstall_dir(path)` 通過，也就是 `uninstall.exe`、`icon.png`）：回傳 `false`，一律刪除。
   - `before.last(path)` 是 `Some(Some((size, crc)))`，而且備份的大小等於 `size`、CRC 等於 `crc`：沒有改過，回傳 `false`。
   - 這個項目是 `ReplaceFile`，而且備份的大小等於項目的 `size`、CRC 等於項目的 `crc32`：剛好與新版相同，回傳 `false`。
   - 其他情況：回傳 `true`。
   - 大小不同時不讀檔，只有大小相同時才讀整個檔案算 CRC。算 CRC 請沿用 `ops/files.rs` 的 `crc_of`（改成 `pub(crate)`）。
3. 要刪除時：呼叫 `undo.rs` 新增的 `delete_file(backup, None)`（見第 3 節）。結果不是 `Removed` 時，加入 `left_behind`，記一則警告。
4. 要留在旁邊時：
   - 用 `beside_name` 算出新名稱，放在 `path` 的上層資料夾，從編號 1 試到 99，第一個 `symlink_metadata` 回傳 `NotFound` 的名稱就是目標。
   - 用 `fs::rename(backup, target)` 搬過去。成功時把 `target` 加入 `kept_beside`。
   - 99 個名稱都已經存在，或改名失敗時，備份留在原處，加入 `left_behind`，記一則警告。
   - 搬回去的檔案不記錄日誌，之後解除安裝也不會刪除它。
5. 每處理完一個備份，經過停靠點 `finish_backup`，第幾個從 0 數。

`beside_name` 是純函式，必須有單元測試：

```rust
/// `<檔名> (<舊版本>)<副檔名>`，第 n 個（n ≥ 2）在括號後面加「 n」。
fn beside_name(file_name: &OsStr, old_version: &str, n: u32) -> OsString;
```

- 只在最後一個點切開檔名與副檔名。點在第一個字元（例如 `.env`），或檔名沒有點時，視為沒有副檔名。
- 版本號中的 `\ / : * ? " < > |` 與控制字元（U+0000 到 U+001F）換成 `_`。
- 範例：

  | 檔名 | 舊版本 | n | 結果 |
  |---|---|---|---|
  | `config.ini` | `1.0` | 1 | `config (1.0).ini` |
  | `config.ini` | `1.0` | 2 | `config (1.0) 2.ini` |
  | `README` | `1.0` | 1 | `README (1.0)` |
  | `lib.tar.gz` | `1.0` | 1 | `lib.tar (1.0).gz` |
  | `.env` | `1.0` | 1 | `.env (1.0)` |
  | `a.txt` | `1.0/beta` | 1 | `a (1.0_beta).txt` |

#### 第 2 步：刪除用不到的空資料夾

1. 收集所有有效的段中 `Op::CreateDir { path }` 的路徑，排除備份暫存資料夾本身（安裝目錄直接一層、名稱以 `product::BACKUP_PREFIX` 開頭的資料夾）。同一個路徑只算一次，比對不分大小寫。
2. 依路徑的層數由深到淺排序。
3. 對每個路徑：不存在就跳過。存在時呼叫 `undo.rs` 新增的 `delete_empty_dir(path)`。這個函式只刪除空的資料夾，不是空的就回傳 `Kept`，這是正常情況，不記警告。其他失敗加入 `left_behind`，記一則警告。
4. 每處理一個存在的資料夾，經過停靠點 `finish_dir`，第幾個從 0 數。

新版仍有檔案的資料夾、使用者放了東西的資料夾都不是空的，所以不會被刪除。安裝目錄本身不在 `create_dir` 裡，所以也不會被刪除。

#### 第 3 步：刪除備份暫存資料夾

對每個有效的段，`<安裝目錄>\.dew-<run>` 存在時，呼叫 `delete_empty_dir`。結果是 `Kept`（不是空的，代表有留下的備份）或失敗時，加入 `left_behind`，記一則警告。每處理一個存在的資料夾，經過停靠點 `finish_backup_dir`，第幾個從 0 數。

#### 停靠點與當機

`finish` 的停靠點只用於模擬當機。在停靠點上，`hooks.fail_point` 或 `hooks.fail_nth` 指定了這個停靠點，而且 `crashing(hooks)` 為真時，回傳錯誤。其他情況不回傳錯誤，`finish` 一定會做完。

### 2. 接上安裝流程

修改 `install.rs` 的 `install_with` 中 `Ok(done)` 的分支：

1. 停靠點 `after_commit` 的位置不變。
2. 這次是升級時（`prior.is_some()`），讀回日誌（`journal::read`），呼叫 `finish`：
   - 讀日誌失敗：記一則警告，不做收尾。
   - `finish` 回傳錯誤（只有模擬當機）：直接回傳這個錯誤，不刪除未完成標記。
   - 成功：把 `kept_beside`、`left_behind` 放進 `InstallReport`，`warnings` 接在 `InstallReport.warnings` 後面。
3. 之後才刪除未完成標記，與現在相同。收尾有留下的項目時，標記照樣刪除。

`InstallReport` 新增兩個欄位，放在 `warnings` 前面：

```rust
/// 升級時使用者改過、已經改名留在原資料夾的檔案。
pub kept_beside: Vec<PathBuf>,
/// 升級收尾時刪不掉、留在備份暫存資料夾的東西。下次執行安裝檔時會再處理。
pub left_behind: Vec<PathBuf>,
```

`main.rs` 與 `install/tests.rs` 中直接建立 `InstallReport` 的地方，補上這兩個欄位（空的 `Vec`）。`main.rs` 只能改這個地方。

### 3. `undo.rs` 新增兩個函式

```rust
/// 刪除一個檔案。`expect` 有值時，大小與 CRC 必須相同才刪除。呼叫前要先通過允許的根檢查。
pub(crate) fn delete_file(path: &Path, expect: Option<(u64, u32)>) -> Outcome;
/// 刪除一個空的資料夾，不是空的就回傳 `Kept`。呼叫前要先通過允許的根檢查。
pub(crate) fn delete_empty_dir(path: &Path) -> Outcome;
```

這兩個函式分別直接呼叫現有的 `remove(path, Kind::File(expect))` 與 `remove(path, Kind::Dir)`，不要修改 `remove` 本身。

### 4. 當機後的收拾

修改 `install.rs` 的 `cleanup_previous`。目前標記存在、最後一段已經完成時只刪除標記。改為：

- 最後一段已經 commit（不是 `abort`），而且日誌有兩段以上：先呼叫 `finish`，再刪除標記。`finish` 的警告用 `log` 記下來。這裡的 `finish` 不使用停靠點，請傳入一個沒有設定任何停靠點的 `Hooks`（`Hooks::default()`）。
- 其他情況與現在相同。

收拾完之後，安裝檔會照原本的流程繼續執行。因為程式已經安裝，這時會再進行一次重新安裝（修復），這是預期的行為。

### 5. 檢查每個備份時要用的允許的根

- 刪除備份、改名來源：`roots.check_backup(backup, run_id)`，`run_id` 是這個備份所在的段的 id。
- 改名目標：`roots.check_in_install_dir(target)`。
- 刪除資料夾：`roots.check_in_install_dir(path)`。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/install.rs`、`install/tests.rs`
- `crates/stub/src/install/finish.rs`（新增）
- `crates/stub/src/undo.rs`（只新增第 3 節的兩個函式）
- `crates/stub/src/ops/files.rs`（只把 `crc_of` 改成 `pub(crate)`）
- `crates/stub/src/main.rs`（只補 `InstallReport` 的兩個欄位）

## 做完長什麼樣子

以下測試全部通過。「升級」指的是 v1 安裝後再以 v2 升級，使用 058 的測試輔助函式。

| 測試名稱 | 情境 | 預期結果 |
|---|---|---|
| `旁邊的名稱_各種檔名`（單元測試） | 上面 `beside_name` 的六個範例 | 結果與表格相同 |
| `收尾_沒改過的備份刪除` | v2 取代了 v1 的 `a.txt`，使用者沒改過 | 備份暫存資料夾不在，`kept_beside` 是空的 |
| `收尾_改過的留在旁邊` | 使用者改了 `config.ini`，v2 也有 `config.ini` | 原資料夾有 `config (1.0).ini`，內容是使用者改的版本，`kept_beside` 有這個路徑 |
| `收尾_剛好改成新版的直接刪` | 使用者把檔案改成跟 v2 一樣的內容 | 沒有 `(1.0)` 的檔案 |
| `收尾_撞名加數字` | 原資料夾已經有 `config (1.0).ini` | 新的是 `config (1.0) 2.ini` |
| `收尾_撞到99留在備份` | `config (1.0).ini` 與 `config (1.0) 2.ini`～`config (1.0) 99.ini` 都存在 | 備份留在暫存資料夾，`left_behind` 有它，`warnings` 不是空的，標記已刪除 |
| `收尾_版本號有斜線` | v1 的版本是 `1.0/beta` | 名稱是 `config (1.0_beta).ini` |
| `收尾_移除的舊檔備份刪除` | v1 有 `old.txt`、v2 沒有，使用者沒改過 | `old.txt` 不在，備份暫存資料夾不在 |
| `收尾_空資料夾刪除` | v1 有 `sub\a.txt`，v2 沒有 `sub` 底下的檔案 | `sub` 不在 |
| `收尾_使用者放東西的資料夾不刪` | 同上，但使用者在 `sub` 放了 `mine.txt` | `sub\mine.txt` 還在 |
| `收尾_解除安裝資料夾的備份一律刪` | 升級後 | 安裝目錄底下沒有任何 `uninstall (` 或 `icon (` 開頭的檔案 |
| `收尾_每個停靠點當機後重跑結果一樣` | 對 `finish_backup`、`finish_dir`、`finish_backup_dir` 的每一個第 n 個，以及 `after_commit`，模擬當機後再執行一次 v2 的安裝檔 | 最後的安裝目錄（每個檔案的相對路徑與內容）、開始功能表、登錄表，與沒有當機的升級完全相同；標記不在；備份暫存資料夾都不在 |
| `收尾_備份被開著_升級成功並留下` | 測試中用不含 `FILE_SHARE_DELETE` 的方式開著某個備份檔，不放開 | 升級回傳 `Ok`，`left_behind` 不是空的，`warnings` 不是空的，標記已刪除，備份暫存資料夾還在 |
| `收尾_留下的備份下次收掉` | 接續上一個測試，放開 handle，再執行一次 v2 的安裝檔 | 備份暫存資料夾不在 |
| `收尾_第一次安裝不受影響` | 第一次安裝 | `kept_beside` 與 `left_behind` 都是空的 |

另外：

- 058 的既有測試全部通過。058 的測試中原本確認「commit 後備份暫存資料夾還在」的斷言，改為確認收尾後的狀態，並在回報中列出改了哪些斷言。
- 三個自動檢查都通過。

## 審查時會特別檢查的地方

- 刪除備份的條件只有 `should_keep` 的三條規則，不能多也不能少。
- 改名留在旁邊時不會覆蓋任何既有檔案。
- 刪除資料夾只刪空的，而且只刪日誌中 `create_dir` 記錄過的資料夾。
- 收尾的任何失敗都不會讓升級變成失敗，也不會觸發回滾。
- 收尾在刪除未完成標記之前執行。
- 每一個刪除或改名的動作之前都有允許的根檢查。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p stub -- --test-threads=1
cargo test --locked --workspace --exclude stub
```

## 不要做的事

- 收尾失敗不能讓升級變成失敗，更不能回滾（已經 commit 了）。
- 不要修改 `undo.rs` 的 `remove` 與現有函式。
- 不要處理開始功能表捷徑（任務單 064）。
- 不要修改解除安裝的流程。解除安裝遇到不是空的備份暫存資料夾時，照現有規則留下並列出。
- 單子沒有寫到、需要自行判斷的地方，在回報中逐項列出，不要默默決定。

## 結果

Sonnet 依照本單實作，Opus 逐行審查了 `finish.rs`、`install.rs` 的接線與 `undo.rs` 新增的兩個函式。

- 判斷備份去留的 `should_keep` 只有本單列出的三條規則。實作者刻意讓其中一條規則失效時，`收尾_改過的留在旁邊` 會失敗，確認測試能發現這類錯誤。
- `std::fs::rename` 在 Windows 上會取代已經存在的檔案。為了避免覆蓋既有檔案，改名留在旁邊時改用 `MoveFileExW`，而且不帶任何旗標。目標已經存在時改名會失敗，程式會改試下一個編號。
- 新增 15 個本單列出的測試，以及實作者另外加入的 `收尾_新版還有檔案的資料夾不刪`。058 有四個測試原本確認 commit 之後備份暫存資料夾仍然存在，現已改為確認收尾之後的狀態。其中 `重新安裝_修復缺的和壞的` 的壞掉的檔案會被視為使用者修改過，留成 `b (1.2.3).txt`。這與 ADR-0013「還沒驗證」一節記錄的情況相同。

實作者自行判斷、經 Opus 審查後接受的事項如下：

1. `after_commit` 停靠點在測試中失敗但沒有模擬當機時，收尾照常執行，未完成標記保留。
2. 收尾的警告由 `finish` 自己用 `log` 記錄，呼叫端不重複記錄。
3. 刪除備份的結果是 `Done`，或因為檔案已被刪除而得到 `Skipped(NotFound)` 時，都視為成功。
4. 先確認路徑存在，存在時才做允許的根檢查，檢查通過後才刪除或改名。
5. `finish_backup` 對每個備份項目都計數一次，包含已經不存在而跳過的項目。`finish_dir` 與 `finish_backup_dir` 只計算存在的資料夾。
6. 備份暫存資料夾因為還有留下的備份而無法刪除時，資料夾本身也會加入 `left_behind`。
7. 備份所在的段如果找不到舊版本，該備份會留在原處並記一則警告。正常情況下不會發生。
8. 控制字元以 `char::is_control` 判斷，範圍比本單寫的 U+0000 到 U+001F 更大，也包含 U+007F 到 U+009F。

實作者提出的已知缺口是：如果新版明確需要一個空資料夾，這個資料夾可能會被收尾刪除。清單（ADR-0008）只記錄檔案，不記錄資料夾，所以這種情況不會發生，不需要另外處理。

三個自動檢查都已通過。stub 的 248 個測試以單一指令完整執行，全部通過。
