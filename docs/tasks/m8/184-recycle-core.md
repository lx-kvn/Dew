# 184：把修改過的檔案移到資源回收筒的核心

- 狀態：完成（`feat(stub): 新增移到資源回收筒的核心`）
- 危險區：是
- 建議模型：Sonnet
- 審查：Opus 逐行審查
- 依賴：183
- 相關：ADR-0024、ADR-0009、實驗 23（`experiments/23-recycle-bin/README.md`）、[Issue 13](https://github.com/lx-kvn/Dew/issues/13)

## 要做什麼

解除安裝成功之後，修改過的檔案會保留。這張單製作把這些檔案移到資源回收筒的核心，並在 `UninstallReport` 提供它需要的資料。這張單不修改畫面、管道訊息和 `main.rs` 的流程，那些由下一張單處理。

最重要的規則是任何情況都不可以永久刪除使用者的內容。實驗 23 確認，檔案超過資源回收筒的上限時，Windows 會回報成功並永久刪除，事前無法判斷。因此移動之前要先建立永久連結，確認檔案在資源回收筒之後才刪除連結。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/uninstall/recycle.rs`（新增），測試放在 `crates/stub/src/uninstall/recycle/tests.rs`
- `crates/stub/src/uninstall/shell_bin.rs`（新增），呼叫 Windows 的部分
- `crates/stub/src/uninstall.rs`、`crates/stub/src/uninstall/tests.rs`
- `crates/stub/src/ops/remove.rs`。只可以提高既有函式的可見度，或加入取得檔案識別碼的函式，不改變刪除的行為
- 因為 `UninstallReport` 增加欄位而無法編譯的測試，只補上欄位
- `crates/stub/Cargo.toml` 只有在缺少 `windows` 的功能時才修改，不新增套件

## 型別和函式

`uninstall.rs` 的 `UninstallReport` 增加欄位 `leftovers: Option<Leftovers>`。只有解除安裝成功，而且至少有一個可以處理的檔案時才是 `Some`。`Incomplete` 裡的報告一律是 `None`。

`recycle.rs`：

```rust
/// 檔案的識別。磁碟區序號和檔案索引相同時，兩個路徑指向同一個檔案。
pub(crate) struct FileId { volume: u64, index: [u8; 16] }   // FILE_ID_INFO

struct LeftFile { path: PathBuf, id: FileId, size: u64, modified: u64 }

/// 解除安裝結束時的保留檔案。只存在記憶體，不寫入磁碟。
#[derive(Debug)]
pub struct Leftovers { files: Vec<LeftFile>, dirs: Vec<PathBuf>, begin: RunBegin, roots: AllowedRoots }

/// 沒有移到資源回收筒的原因。
pub enum KeptWhy {
    /// 解除安裝之後又有變更，或已經換成別的檔案。
    Changed,
    /// 沒有通過允許的根或重新導向點的檢查。
    Refused,
    /// 無法建立永久連結。
    NoLink,
    /// 這個位置無法使用資源回收筒，或檔案沒有進入資源回收筒，已經恢復。
    NoBin,
    /// 檔案正在使用，或沒有權限等其他錯誤。
    Failed,
}

pub struct RecycleReport {
    /// 移到資源回收筒的檔案數。
    pub moved: usize,
    pub kept_files: Vec<(PathBuf, KeptWhy)>,
    /// 仍然存在、由 Dew 建立而且裡面還有內容的資料夾，包括安裝資料夾。
    pub kept_dirs: Vec<PathBuf>,
}

/// 將一個檔案移到資源回收筒。傳回它在資源回收筒裡的實際路徑。
pub trait Bin { fn recycle(&self, path: &Path) -> Result<Recycled, BinError>; }
pub enum Recycled { At(PathBuf), /** Windows 回報成功，但是沒有新項目。 */ Vanished }
pub enum BinError { /** `PreDeleteItem` 得知會永久刪除，已經中止。 */ WouldDelete, Other(io::Error) }

impl Leftovers {
    pub(super) fn capture(kept_files: &[PathBuf], dirs: Vec<PathBuf>, begin: &RunBegin, roots: AllowedRoots) -> Option<Leftovers>;
    /// 只能執行一次，所以取得自己的所有權。
    pub fn recycle(self, bin: &dyn Bin, say: &mut dyn FnMut(&str)) -> RecycleReport;
}
```

`shell_bin.rs` 提供 `pub struct ShellBin`，以 `IFileOperation` 實作 `Bin`。型別可以依照實際需要調整，但行為和下列各節必須相同，調整的地方要在回報中列出。

## 取得保留的檔案（`capture`）

- 在 `uninstall_with` 成功的最後呼叫，也就是刪除日誌、安裝資料夾和解除安裝資料夾的收尾都完成之後。
- `kept_files` 裡只處理通過 `roots.check_in_install_dir` 的檔案。以不跟隨重新導向點的方式開啟，確認 `opened_matches`、是一般檔案，再記錄識別碼、大小和修改時間。無法記錄的檔案不列入，仍然留在 `kept_files`。
- `dirs` 是日誌中全部的 `Op::CreateDir`，只保留在安裝資料夾底下的路徑，並去除重複。
- `begin` 是第一段的 `RunBegin`，和目前的收尾相同。
- 失敗時不影響解除安裝的結果。

## 移動的步驟（`recycle`）

第 1 到第 3 步逐一處理每個檔案。第 4 步在全部檔案都處理過之後才執行，因為後面的檔案可能讓資源回收筒清除前面的檔案。

1. 重新檢查。`check_in_install_dir` 沒有通過時是 `Refused`。以不跟隨重新導向點的方式開啟並確認 `opened_matches`，識別碼、大小或修改時間不同時是 `Changed`。檔案已經不存在時不列入 `kept_files`，也不計入 `moved`。因為正在使用而無法開啟時是 `Failed`。這個 handle 在第 3 步之前關閉。
2. 在同一個資料夾以 `CreateHardLinkW` 建立連結，檔名是 `.dew-keep-<行程識別碼>-<序號>`。檔名已經存在時改用下一個序號，最多嘗試 100 次，不可以覆寫。無法建立時是 `NoLink`，不移動檔案。建立之後開啟連結並確認識別碼和記錄的相同。不同時刪除剛才建立的連結，結果是 `Changed`。
3. 呼叫 `bin.recycle(path)`，保存結果。
4. 逐一決定結果，下表的「原檔」表示原本的路徑上識別碼相同的檔案。

| 狀態 | 處理 |
|---|---|
| `Recycled::At(p)`，而且開啟 `p` 得到的識別碼和連結相同 | 刪除連結，計入 `moved` |
| 其他情況，原檔仍然存在 | 刪除連結。原因是 `WouldDelete` 時為 `NoBin`，其他為 `Failed` |
| 其他情況，原本的路徑上沒有任何項目 | 以不覆寫的方式把連結改名成原本的檔名，結果是 `NoBin` |
| 其他情況，原本的路徑上已經有另一個項目 | 不變更那個項目，也不刪除連結。以連結的路徑列入 `kept_files`，結果是 `NoBin` |

   - 無法確認資源回收筒裡的檔案時，一律視為不在資源回收筒。使用者可能因此有兩份內容，但是不會遺失。
   - 改名失敗時不刪除連結，以連結的路徑列入 `kept_files`。
   - 確認 `p` 時只要求讀取屬性的權限，並允許其他程式讀取、寫入和刪除。
   - 刪除連結之前要再次確認連結的識別碼。刪除連結失敗時寫入記錄，並以連結的路徑列入 `kept_files`，原因是 `Failed`。這時檔案仍然計入 `moved`。
   - 刪除唯讀檔案的連結時，不可以變更檔案的唯讀屬性，因為屬性和資源回收筒裡的檔案共用。先確認 `ops/remove.rs` 目前的做法。不支援 `FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE` 而改為清除屬性時，刪除之後要恢復，或說明無法恢復的原因。
5. 清除空的資料夾。`dirs` 由深到淺逐一通過 `check_in_install_dir`，再以 `delete_empty_dir` 刪除。接著呼叫 `remove_install_dir_if_ours`，成功時再呼叫 `remove_parents_if_ours`。不可以刪除含有內容的資料夾，也不可以重新掃描資料夾尋找其他檔案。
6. 產生 `RecycleReport`。`kept_dirs` 不列出因為 `kept_files` 而保留的上層資料夾，規則和 `main.rs` 的 `kept_list` 相同。

每個檔案的結果都以 `say` 寫入一行記錄，包括連結恢復的情況。

## 資源回收筒的容量（2026-12-29 補充）

第一次在虛擬機測試時，40 個檔案共 8 MB，上限是 4 MB。核心回報移走 31 個，其中 3 個之後消失。總量超過上限時，Windows 由舊到新清除項目，直到總量不超過上限，而且清除可能發生在第 4 步的確認之後。因此同一批移動的總量不可以超過上限。

- `Bin` 增加 `fn capacity(&self, path: &Path) -> Capacity`。`Capacity` 的值是 `Limit(u64)`（單位是 bytes）、`Unset`（登錄值還不存在）和 `Unknown`（無法取得，或由群組原則決定）。
- `ShellBin` 先檢查 `HKCU` 和 `HKLM` 的 `Software\Microsoft\Windows\CurrentVersion\Policies\Explorer`。任一位置有 `RecycleBinSize` 時傳回 `Unknown`。
- 接著以 `GetVolumePathNameW` 和 `GetVolumeNameForVolumeMountPointW` 取得磁碟區的 GUID，讀取 `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume\{GUID}` 的 `MaxCapacity`。它是 `REG_DWORD`，單位是 MB。機碼或值不存在時傳回 `Unset`，其他錯誤和類型不同時傳回 `Unknown`。只讀取登錄表，不寫入。
- 可以使用的總量是 `Limit` 的 90%。每個檔案以大小向上取整到 4096 的倍數，再加上 4096 計算，因為每個檔案另外有一個記錄檔。
- 在第 1 步之後、第 2 步之前檢查。已經送出的檔案加上這個檔案超過可以使用的總量時，結果是 `NoBin`，不建立連結，也不移動。後面較小的檔案仍然繼續處理。只有 `WouldDelete` 不計入已經送出的總量，其他結果都計入。
- 一批檔案都在同一個安裝資料夾，但是仍然逐一呼叫 `capacity`。
- `Unset` 時，如果這一批還沒有送出過檔案，就處理這一個檔案，因為 Windows 會在第一次使用時寫入這個值。已經送出過檔案而仍然是 `Unset` 時，結果是 `NoBin`。
- `Unknown` 時結果一律是 `NoBin`。

增加的測試如下。測試用的 `Bin` 可以指定容量，現有的測試使用足夠大的 `Limit`。

- `總量超過上限時_後面的檔案保留而且不建立連結`
- `太大的檔案略過後_較小的檔案仍然移動`
- `剛好等於可用總量時移動_多一個位元組時保留`
- `容量未設定時只送出第一個檔案`，以及第一個檔案之後變成 `Limit` 時繼續處理其他檔案。
- `無法得知容量時全部保留`
- `會永久刪除而中止的檔案不計入總量`

## `ShellBin`

- 每次 `recycle` 建立一個 `IFileOperation`，只處理一個檔案。呼叫的執行緒要以 `COINIT_APARTMENTTHREADED` 初始化 COM。由 `ShellBin::new()` 初始化，並在 `Drop` 結束。`ShellBin` 不可以是 `Send`。
- 旗標是 `FOFX_RECYCLEONDELETE | FOFX_EARLYFAILURE | FOF_SILENT | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_NOCONFIRMMKDIR`。不可以使用 `FOF_WANTNUKEWARNING`，它會顯示 Windows 的視窗。加入 `FOFX_EARLYFAILURE` 是否改變結果要由虛擬機確認，所以在回報中提到它。
- 以 `Advise` 登錄 `IFileOperationProgressSink`。`PreDeleteItem` 的旗標沒有 `TSF_DELETE_RECYCLE_IF_POSSIBLE` 時傳回 `E_ABORT`，結果是 `WouldDelete`。
- `PostDeleteItem` 保存結果代碼和新項目的 `SIGDN_FILESYSPATH`。結果代碼成功但沒有新項目或無法取得路徑時是 `Vanished`。`0x80270027` 等失敗的代碼是 `Other`。
- `PerformOperations` 成功，但是 `PostDeleteItem` 沒有被呼叫，或 `GetAnyOperationsAborted` 是真時，結果是 `Other`。
- `SHCreateItemFromParsingName` 不接受 `\\?\` 開頭的路徑。路徑以它開頭時傳回 `Other`，不可以自行移除。
- 不可以使用 `SHFileOperationW`，也不可以有任何改為直接刪除的路徑。

## 測試

**不可以在這台電腦使用真正的資源回收筒。** `ShellBin` 只編譯，不寫會呼叫 `recycle` 的測試，也不要執行它。它由 Opus 在虛擬機測試。`recycle.rs` 使用測試用的 `Bin`，它把檔案改名到測試暫存資料夾裡的另一個資料夾。

- `移動成功時_檔案在回收筒_連結和空資料夾都移除`，包括兩層由 Dew 建立的資料夾和安裝資料夾。
- `使用者新增的檔案和它的資料夾保留`
- `Windows回報成功但永久刪除時_以連結恢復`。測試用的 `Bin` 刪除檔案並傳回 `Vanished`。確認內容、大小和修改時間都相同，也沒有留下連結。
- `後面的檔案讓前面的檔案從回收筒消失時_恢復前面的檔案`
- `回收筒傳回的路徑是另一個檔案時_恢復原本的檔案`
- `會永久刪除時中止_檔案不變_連結移除`
- `回收筒發生錯誤_檔案不變_連結移除`
- `原本的路徑已有另一個檔案時_兩個都保留`
- `解除安裝之後又修改的檔案保留`、`換成同名的另一個檔案時保留`、`檔案已經不存在時略過`
- `路徑上的資料夾換成junction時不處理`
- `無法建立連結時不移動`。以測試專用的掛勾模擬。
- `連結的檔名已存在時改用下一個_不覆寫`
- `唯讀檔案移動後仍然是唯讀`
- `capture_只列出安裝資料夾裡修改過的檔案`、`沒有保留檔案時沒有leftovers`、`解除安裝沒有做完時沒有leftovers`
- `升級過的安裝_同一個檔案只處理一次`

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p stub -- --test-threads=1 uninstall
```

全部的測試由 Opus 執行。

## 不要做的事

- 不要 commit，不要更新這張單的狀態。
- 不要修改其他刪除程式的行為，不要重構現有的解除安裝流程。
- 不要加入永久刪除的選項，也不要在資源回收筒失敗時改用其他方式刪除。
- 單子沒有寫到、需要自行判斷的地方，在回報中逐項列出。發現單子有錯誤時停下來回報。

## 審查和虛擬機測試的結果

2026-12-29 由 Opus 逐行審查。接受實作時的判斷，主要的項目如下。

- `leftovers` 的型別是 `Option<Box<Leftovers>>`，避免錯誤型別過大。
- 第 1 步要求刪除權限，所以其他程式不允許刪除時，不會留下刪不掉的連結。
- 刪除連結之前，在同一個函式確認另一個位置也有相同的檔案。確認之後到刪除之前仍然有極短的時間差，無法完全消除。
- 連結無法確認時保留連結，並把它列入保留的檔案。

全部的檢查都通過，`stub` 有 1021 個測試。接著以 `../實驗/24-移除修改過的檔案/bin_test.py` 在 Windows 11 25H2 虛擬機使用真正的資源回收筒，共 7 個情況。

- 一般檔案和唯讀檔案都移到資源回收筒，也能還原到原本的位置。使用者新增的檔案保留。
- 上限為 1 MB 時，5 MB 的檔案保留。上限為 4 MB 時，40 個 200 KB 的檔案移動 17 個，其餘保留。等待 6 秒之後沒有遺失內容。
- 設定為直接刪除時，檔案保留。
- 沒有上限的登錄值時，11 個檔案都移走。
- 所有使用者範圍以系統管理員權限執行時，檔案移到同一個使用者的資源回收筒。
- `FOFX_EARLYFAILURE` 沒有改變結果。

最後一次執行時有 2 個情況顯示失敗。原因是腳本的預期值錯誤，依照規則計算應該移動 17 個，腳本寫成 18 個，另一個是文字格式不同。實際的結果正確，修正預期值之後沒有再次執行。

## 審查重點

- 每一個會刪除項目的呼叫之前，內容是否一定還有另一個確認過的位置。
- 任何錯誤、提早傳回和 `?` 是否可能留下已經刪除而沒有恢復的檔案。
- 以路徑操作的步驟之間，路徑被替換時的結果。
