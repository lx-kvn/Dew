# 155：無訊息模式的參數、結束代碼和記錄檔

- 狀態：完成（commit `feat(stub): 新增無訊息模式的參數、結束代碼和記錄檔`）
- 危險區：是。記錄檔會覆寫既有的檔案，並在受保護的資料夾建立檔案
- 建議模型：Sonnet
- 審查：Opus 逐行審查
- 依賴：154
- 相關：ADR-0019 第 2、3、9、10 節、[Issue 2](https://github.com/lx-kvn/Dew/issues/2)

## 要做什麼

新增模組 `stub::silent`，包含參數解析、結束代碼和記錄檔。這張單只建立這些零件和測試，不接到 `main.rs`。執行檔收到 `/quiet` 時仍然以代碼 2 結束，下一張單才會改變。

## 要改的檔案

- 新增 `crates/stub/src/silent.rs`，只宣告子模組
- 新增 `crates/stub/src/silent/args.rs`、`crates/stub/src/silent/code.rs`、`crates/stub/src/silent/log.rs`
- `crates/stub/src/lib.rs`，加入 `pub mod silent;`
- `crates/stub/src/secure.rs`，新增 `create_logs`
- 定義 `TRASH_DIR_NAME` 的檔案，在旁邊新增 `LOGS_DIR_NAME`，值是 `_logs`

測試寫在各檔案的 `mod tests`。

## 1. 參數：`args.rs`

```rust
pub enum Job { Install, Uninstall }
pub enum CloseApps { No, Ask, Force }
pub struct Silent {
    pub scope: Option<InstallScope>,
    pub dir: Option<PathBuf>,
    pub close_apps: CloseApps,
    pub allow_downgrade: bool,
}
/// 有任何一個以 `/` 開頭的參數。
pub fn is_silent(args: &[String]) -> bool;
pub fn parse(job: Job, args: &[String]) -> Result<Silent, String>;
```

型別都要有 `Debug`、`PartialEq`、`Eq`，前兩個列舉另外要有 `Clone`、`Copy`。`parse` 收到的只有以 `/` 開頭的參數，測試用的參數由呼叫的人先取出。

| 情況 | 結果 |
|---|---|
| 參數名稱的大小寫不同 | 視為相同。`/dir=` 後面的路徑保留原本的大小寫 |
| 沒有 `/quiet` | 錯誤 |
| 同一個參數出現兩次，包含大小寫不同和 `/dir` 的值不同 | 錯誤 |
| 不認得的參數，或不是以 `/` 開頭的內容 | 錯誤 |
| 不接受值的參數帶有 `=`，例如 `/quiet=1` | 錯誤 |
| 解除安裝使用 `/currentuser`、`/allusers`、`/dir=`、`/allowdowngrade` | 錯誤 |
| 同時使用 `/currentuser` 和 `/allusers` | 錯誤 |
| 同時使用 `/closeapps` 和 `/forcecloseapps` | 可以，結果是 `Force` |
| `/dir` 沒有 `=`，或 `=` 後面是空的 | 錯誤 |
| `/dir=` 的路徑不是磁碟機代號開頭的完整路徑，例如 `C:foo`、`\foo`、`foo`、`\\server\share\x`、`\\?\C:\x`、`\\.\C:\x` | 錯誤 |
| `/dir=` 的路徑有一層的名稱是 `..`，或含有 `/`、`"`、控制字元 | 錯誤。`My..App` 這種名稱可以使用 |
| `/dir=` 的路徑結尾有 `\` | 可以，移除結尾所有的 `\`。`C:\` 移除之後只剩磁碟機，視為錯誤 |

位置是否可以使用由之後的單子檢查，不屬於參數錯誤。錯誤訊息使用英文，因為它會寫入記錄檔或顯示給系統管理員。

## 2. 結束代碼：`code.rs`

```rust
#[repr(u8)]
pub enum Code {
    Done = 0,
    Failed = 1,
    BadArgs = 2,
    NeedsAdmin = 10,
    InUse = 11,
    NewerInstalled = 12,
    FolderTaken = 13,
    BadDir = 14,
    WrongScope = 15,
    UnknownInstall = 16,
    Incomplete = 20,
}
impl Code { pub fn value(self) -> u8; }
```

每一個變體的注釋寫上 ADR-0019 第 3 節的意義。測試要列出全部的數值，因為發布之後不能改變。

## 3. 記錄檔：`log.rs`

```rust
pub struct Log { file: Option<File> }
impl Log {
    /// 開啟並清空記錄檔，寫入第一行。失敗時回傳不寫入任何內容的 `Log`。
    pub fn open(env: &Env, app_id: &str, job: Job) -> Log;
    pub fn line(&mut self, text: &str);
    /// 寫入最後一行。
    pub fn finish(self, code: Code);
}
```

- 路徑是 `<env.data_dir>\_logs\<App ID>-install.log` 或 `<App ID>-uninstall.log`。App ID 只接受英數字，其他情況不建立任何東西。
- 由呼叫的人選擇 `env`。所有使用者範圍但沒有系統管理員權限時，呼叫的人會傳入目前使用者的環境。
- 建立資料夾：正式的所有使用者範圍呼叫 `secure::create_logs(env)`，做法和 `create_trash` 完全相同，只有資料夾名稱不同。其他情況依序建立 `data_dir` 和 `_logs`，已經存在時不修改。
- 建立之後，確認 `data_dir` 和 `_logs` 都是資料夾，而且不是重新導向點。不符合時不寫入。
- 開啟檔案時使用 `FILE_FLAG_OPEN_REPARSE_POINT`，不存在時建立，已經存在時**不可以在開啟時清空**。開啟之後以同一個 handle 確認四件事：它是一般檔案、不是重新導向點、硬連結的數量是 1，而且實際開啟的路徑就是預期的路徑。四項都符合才以 `set_len(0)` 清空。任何一項不符合時不寫入，也不修改檔案。檢查硬連結是為了避免一般權限的程式先建立連結，讓有系統管理員權限的 Dew 清空其他檔案。檢查實際路徑是為了避免 `_logs` 在檢查之後、開啟之前被換成 junction。以系統管理員權限安裝給目前使用者時，一般權限的程式可以修改這個資料夾。這項檢查在 Sonnet 回報問題之後加入。
- 分享模式只允許其他程式讀取。
- 每一行的格式是 `2026-12-27T08:30:05Z 內容`，時間使用 UTC，精確到秒，結尾是 `\r\n`。`text` 裡的換行字元改成空格，避免一則內容變成好幾行。每一行寫入之後都要 flush。
- 第一行的內容是 `<PRODUCT_NAME> <版本> install <App ID>`，解除安裝時是 `uninstall`。版本使用 `env!("CARGO_PKG_VERSION")`。
- 最後一行的內容是 `Exit code: <數值>`。
- 寫入失敗時停止寫入，不傳回錯誤，也不能 panic。

## 測試

- 參數：上表的每一列都要有測試，包含兩種 `Job`。另外測試全部的參數一起使用時的完整結果，以及只有 `/quiet` 時的預設值。
- 代碼：全部的數值。
- 記錄檔，全部使用 `TestEnv`：
  - 第一行、內容行和最後一行的文字。測試時間格式時只檢查格式，不檢查目前的時間。時間轉換使用固定的輸入另外測試，包含閏年的 2 月 29 日。
  - 第二次開啟會取代前一次較長的內容。
  - 安裝和解除安裝使用不同的檔案。
  - `data_dir` 不存在時會建立。
  - 記錄檔是另一個檔案的硬連結時不寫入，另一個檔案的內容不變。
  - `_logs` 是 junction 時不寫入，目標資料夾裡沒有新的檔案。建立 junction 的做法沿用現有的測試。
  - 記錄檔的位置已經有資料夾時不寫入，也不會 panic。
  - 內容含有 `\r\n` 時只產生一行。
  - App ID 含有 `\` 或 `.` 時不建立任何東西。
- `create_logs`：沿用 `create_trash` 現有測試的做法。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p stub -- --test-threads=1
```

## 審查時會特別檢查的地方

- 清空檔案之前，四項檢查都使用同一個 handle。
- 沒有任何路徑會刪除檔案或修改既有資料夾的權限，`create_logs` 沿用 `create_trash` 的部分除外。
- 錯誤時不會 panic。

## 不要做的事

- 不要修改 `main.rs`，也不要接上安裝或解除安裝的流程。
- 不要加入新的套件。需要 `windows` 的其他功能時可以加入，並在回報中說明。
- 不要修改 `docs/`、`CLAUDE.md` 和 `CONTEXT.md`。不要 commit，也不要推送。

單子沒有寫到、需要自行判斷的地方，要在回報中逐項列出。
