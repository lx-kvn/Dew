# 176：更新程式和重新開啟

- 狀態：完成（commit `feat(packager): 新增更新程式和重新開啟的流程`）
- 危險區：是。這張單會執行下載的安裝檔，並在下次開啟時刪除更新資料夾
- 建議模型：Sonnet
- 審查：Opus 逐行審查。特別確認驗證到執行之間沒有關閉安裝檔、handle 的繼承範圍，以及每一種失敗的結果
- 依賴：175
- 相關：ADR-0019、ADR-0021 第 6 節、實驗 21、[Issue 6](https://github.com/lx-kvn/Dew/issues/6)

## 要做什麼

更新程式是 `Dew.exe` 在更新資料夾中的複本。這張單製作啟動更新程式、等待 Dew 結束、重新驗證、執行安裝檔、重新開啟 Dew 和清除更新資料夾的程式。進度視窗、按鈕和畫面文字由任務單 177 製作，所以這張單完成時，還沒有畫面可以開始更新。

`experiments/21-install-update/src/main.rs` 已經確認這個流程，可以參考，但是不要照抄其中的 `unwrap` 和記錄檔。

## 要改的檔案

- 新增 `crates/packager/src/update/updater.rs`
- `crates/packager/src/update/folder.rs`，加上接手資料夾的函式
- `crates/packager/src/update/installed.rs`，只把 `actual_folder` 改成 `pub(super)`
- `crates/packager/src/update.rs`，加上模組和公開的函式
- `crates/packager/src/main.rs`，加上兩個內部參數
- `crates/packager/Cargo.toml`，只加上需要的 `windows` 功能，不新增相依套件

## 1. 內部參數

| 參數 | 用途 |
|---|---|
| `--run-update <行程> <鎖定> <範圍> <版本> <Dew.exe 的路徑>` | 以更新程式的身分執行 |
| `--update-result <結果>` | 更新程式重新開啟 Dew 時傳入結果 |

- `--run-update` 只有在它是第一個參數，而且剛好有五個值時有效。處理的位置在 `SetDefaultDllDirectories` 之後、解析其他參數之前。
- 有效時執行更新程式，然後結束，不開啟打包工具的視窗。無效時以結束代碼 2 結束，不顯示視窗。這個參數出現在其他位置時也是無效。
- 解析參數時使用 `args_os`，因為路徑可能包含不能轉成 UTF-8 的字元。其他參數的解析方式不變。
- 兩個 handle 以十進位的正整數表示，不接受正負號、多餘的 0 和相同的數字。範圍只能是 `/currentuser` 或 `/allusers`。
- `--update-result` 的值無法辨識時，視為沒有這個參數。這張單先把結果保存在變數，由任務單 177 顯示。

## 2. 結果

```rust
/// 更新的結果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// 安裝檔結束，內容是結束代碼。
    Exit(u32),
    /// 使用者沒有同意權限確認，或視窗逾時。
    Declined,
    /// 重新驗證沒有通過。
    Verify,
    /// 無法執行安裝檔，內容是 Windows 的錯誤代碼。
    Start(u32),
    /// 其他錯誤，例如無法開啟更新資料夾。
    Failed,
}
```

- 傳遞的文字分別是 `exit:<數字>`、`declined`、`verify`、`start:<數字>` 和 `failed`。數字是十進位的 `u32`，不接受正負號、空格和多餘的 0。
- 提供 `to_arg(self) -> String` 和 `from_arg(&str) -> Option<Self>`。

## 3. 啟動更新程式

```rust
/// 把目前的程式複製到更新資料夾並啟動。成功之後，呼叫的人要立即結束 Dew。
pub fn launch(folder: Folder, version: &str, scope: Scope) -> Result<(), LaunchError>;

pub struct LaunchError {
    /// 失敗時交還資料夾，由呼叫的人刪除。
    pub folder: Folder,
    pub error: io::Error,
}
```

1. 以 `Folder::create_file(UPDATER)` 建立檔案，寫入 `current_exe` 的內容，呼叫 `sync_all`，再關閉檔案。檔案開啟時無法執行。
2. 以 `DuplicateHandle` 複製目前行程的 handle，權限只有 `PROCESS_SYNCHRONIZE`，而且可以繼承。
3. 以 `DuplicateHandle` 複製鎖定檔的 handle，權限是 `SYNCHRONIZE | FILE_READ_ATTRIBUTES`，而且可以繼承。`adopt` 要讀取屬性，所以只有 `SYNCHRONIZE` 不夠。
4. 啟動 `updater.exe`。目前資料夾是 `GetWindowsDirectoryW` 傳回的資料夾，不使用環境變數。標準輸入、輸出和錯誤都使用 `Stdio::null`。
5. 啟動之後關閉複製的兩個 handle。任何失敗都要關閉已經複製的 handle。

`Folder` 在成功時離開範圍，但是不刪除檔案。更新程式持有的鎖定檔 handle 指向同一個開啟的檔案，所以 Dew 結束之後鎖定仍然有效。

每一個 `unsafe` 區塊都要有 SAFETY 注釋。複製的 handle 使用離開範圍時關閉的型別。

## 4. 接手資料夾

在 `folder.rs` 加上下列函式。

```rust
impl Place {
    /// 以繼承的鎖定檔接手已經建立的更新資料夾，不刪除任何東西。
    pub fn adopt(&self, lock: File) -> Result<Folder, FolderError>;
}
```

- 確認 `lock` 不是重新導向點和資料夾，而且實際位置是 `%LOCALAPPDATA%\Dew` 的實際位置加上 `update.lock`。不符合時傳回 `Unsafe`。
- 以現有的 `open_checked` 開啟資料夾。不存在時傳回 `Io`，種類是 `NotFound`。

## 5. 執行更新

```rust
/// 更新程式的主要流程。傳回結束代碼。
pub fn run(args: &RunArgs) -> i32;
```

依照下列順序處理。

1. 以 `GetHandleInformation` 確認兩個 handle 有效，並以 `SetHandleInformation` 取消兩者的繼承。無效時傳回 2，不做其他事。取消繼承一定要在啟動任何程式之前完成，否則重新開啟的 Dew 會持有鎖定，更新資料夾就無法刪除。
2. 等待 Dew 結束，最多 30 秒。逾時或等待失敗時傳回 1，不執行安裝檔，也不重新開啟 Dew，因為 Dew 仍然開啟。
3. 以 `Place::for_user` 和 `Place::adopt` 接手資料夾，並確認目前的程式位於這個資料夾，比對方式和 `installed.rs` 相同。失敗時的結果是 `Failed`。
4. 以唯讀和只允許其他程式讀取的方式開啟 `update.json`、`update.json.sig` 和 `setup.exe`。讀取前兩個檔案時，超過 173 的大小限制就視為驗證失敗。
5. 以 `verify::keys`、`verify::manifest` 和 `verify::setup` 重新驗證。預期的版本是參數的版本，目前的版本是 `CARGO_PKG_VERSION`。沒有通過時的結果是 `Verify`。
6. 在 `setup.exe` 的 handle 仍然開啟時執行安裝檔，參數是 `/quiet` 和範圍。不加上 `/closeapps`。
   - 目前使用者使用 `std::process::Command`。
   - 所有使用者使用 `ShellExecuteExW` 和 `runas`，旗標是 `SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI`。呼叫之前以 `CoInitializeEx` 初始化單一執行緒模式。
   - 兩者的目前資料夾都是 Windows 資料夾。
   - 錯誤 1223 的結果是 `Declined`，其他啟動的錯誤是 `Start`。
   - 等待安裝檔結束，不限制時間，因為中途停止安裝檔可能留下沒有完成的安裝。無法取得結束代碼時是 `Failed`。
7. 關閉 `setup.exe` 的 handle 和資料夾的 handle，並釋放鎖定，然後以 `--update-result <結果>` 啟動參數中的 `Dew.exe`。目前資料夾是 `Dew.exe` 所在的資料夾。
8. 開啟成功時傳回 0，失敗時傳回 1。

第 3 步到第 6 步的任何失敗都要執行第 7 步，讓使用者看到結果。更新程式不刪除更新資料夾，因為自己的檔案正在執行。

參數中的 `Dew.exe` 要是絕對路徑，而且檔名是 `Dew.exe`，比對時不分大小寫。不符合時視為無效的參數，結束代碼是 2。

主要流程和實際的系統操作要分開，讓測試可以替換「等待」「執行安裝檔」和「重新開啟」三項操作。做法由實作決定，但是正式程式不可以有切換到測試操作的參數。

## 6. 清除更新資料夾

- 在 `update.rs` 新增 `clean_up(retry: bool)`。它在背景執行緒呼叫 `Place::clean`。`retry` 是 `true` 而且結果是 `Busy` 或 `Io` 時，每 200 毫秒重試，最多 10 秒，其他結果立即結束。所有錯誤都忽略，因為下次開啟時會再處理。
- `main.rs` 在開啟視窗之前呼叫 `clean_up`，`retry` 是有沒有收到有效的 `--update-result`。有 `--settings` 參數時不呼叫，因為測試不可以接觸使用者的資料。
- 沒有 `--update-result` 時只嘗試一次，不重試。另一個 Dew 正在更新時，不需要等待它。

## 7. 測試

- 五種結果的文字可以來回轉換。`exit:`、`exit:-1`、`exit:+1`、`exit:01`、`exit:4294967296`、`exit: 1`、`Exit:0`、空字串和不認得的文字傳回 `None`。
- 解析 `--run-update`：正確的參數、少一個值、多一個值、錯誤的範圍、不是數字的 handle、相對路徑、其他檔名，以及包含空格和中文的路徑。
- `adopt`：正確的鎖定檔可以接手，而且檔案保留。其他檔案、位於其他資料夾的 `update.lock`，以及不存在的更新資料夾傳回錯誤。更新資料夾是 junction 時傳回 `Unsafe`。
- 主要流程使用測試的公鑰和 `testdata/update/`，並替換三項操作：
  - 驗證通過時，執行安裝檔的操作剛好呼叫一次。呼叫期間 `setup.exe` 無法寫入、改名和刪除。
  - 簽章、`update.json`、`setup.exe` 各改變一個位元組，或缺少其中一個檔案時，不執行安裝檔，並以 `Verify` 重新開啟。缺少檔案時可以是 `Failed`。
  - 要求的版本不同，以及目前的版本相同或比較新時，不執行安裝檔。
  - 等待逾時的時候，不執行安裝檔，也不重新開啟。
  - 安裝檔的操作傳回 `Exit(0)`、`Exit(11)`、`Declined` 和 `Start(5)` 時，重新開啟的操作收到相同的結果。
  - 重新開啟的操作執行時，鎖定已經釋放，另一個 `create` 可以成功。
- 繼承：以測試程式自己作為子行程，確認複製的鎖定檔 handle 在父行程關閉之後仍然維持鎖定，而且取消繼承之後，再下一層的子行程不會持有鎖定。
- 以 `Command` 執行安裝檔的函式：使用系統的 `whoami.exe` 或其他會立即結束的程式確認可以取得結束代碼。不存在的檔案傳回 `Start(2)`。
- 清除的重試：第一次是 `Busy`，釋放之後成功。沒有要求重試時只嘗試一次。

測試不可以出現權限確認視窗，不可以執行真正的安裝檔，也不可以存取真正的 `%LOCALAPPDATA%\Dew`。`ShellExecuteExW` 的路徑只在虛擬機測試，請在回報中說明沒有測試。

## 要跑的指令

- `cargo fmt --check`
- `cargo clippy --all-targets --locked -- -D warnings`
- `cargo test --locked -p packager`

測試之後確認沒有留下測試的行程和暫存資料夾。

## 不要做的事

- 不要 commit，不要修改 `docs/`、`crates/stub/`、`window.rs`、`view.rs` 和 `texts.rs`。
- 不要讓更新程式取得系統管理員權限。只有安裝檔可以要求權限。
- 不要以行程編號尋找或結束行程。
- 不要新增可以更換公鑰、網址或更新資料夾的參數。
- 單子沒有寫到、需要自行判斷的地方，在回報中逐項列出。單子有錯誤時停下來回報。

## 審查結果

- 由 Sonnet 實作，Opus 逐行審查，沒有需要修正的項目。安裝檔從驗證之前到安裝結束都保持開啟。兩個 handle 在啟動任何程式之前已經取消繼承。
- 原本的單子要求以相同的權限複製鎖定檔的 handle，寫法不清楚。只有 `SYNCHRONIZE` 時無法讀取屬性，更新一定會失敗。實作之前已經修正單子。
- 開啟 `update.json`、簽章和 `setup.exe` 時，另外拒絕重新導向點和資料夾。
- `%LOCALAPPDATA%` 或 `Dew` 資料夾本身是 junction 時，相同使用者權限的程式可以在驗證之後改變 junction 的目標。這種程式原本就可以修改使用者安裝的程式，因此不另外處理。安裝給所有使用者時仍然會出現權限確認視窗。
- 還沒有測試所有使用者的 `ShellExecuteExW` 和完整的更新流程。畫面完成之後在虛擬機測試，並確認沒有多出視窗。
