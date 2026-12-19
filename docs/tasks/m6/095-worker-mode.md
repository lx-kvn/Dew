# 095：寫檔程式的執行模式，以及安裝畫面端的驅動函式

- 狀態：完成（commit 訊息開頭為「feat(stub): 寫檔程式的執行模式」）
- 危險區：是（寫檔程式以系統管理員權限呼叫安裝核心）
- 建議模型：Sonnet
- 審查：Opus
- 依賴：090、093、094
- 相關：ADR-0015 第 2 節，任務單 094，CONTEXT.md 的「寫檔程式」「具名管道」

## 實作時的調整

- 寫檔程式連上管道之後、安裝畫面還沒收到任何訊息就斷線時，`drive` 回傳 `NotConnected`，不回傳 `Lost`。寫檔程式核對管道建立者的 pid 不相符時就是這種情況。寫檔程式連上之後第一件事是送出 `Foreground`，在那之前不會動任何安裝相關的東西，所以這時什麼都沒有改變。Opus 審查後接受這個做法。

## 要做什麼

範圍是整台電腦時，安裝畫面以一般權限執行，並以系統管理員權限啟動寫檔程式（ADR-0015 第 2 節）。094 已經做好管道和訊息格式。這張單做兩件事。

1. 在 `stub.exe` 新增寫檔程式的執行模式 `--worker`。寫檔程式連上管道、自己讀負載、呼叫安裝核心，並把進度和結果送回安裝畫面。
2. 在程式庫新增安裝畫面端的驅動函式 `elevated::remote::drive`。它建立管道、呼叫呼叫者給的啟動函式、核對連線、轉送進度、轉送取消，最後回傳結果。

這張單不提升權限。整合測試以一般的 `std::process::Command` 啟動寫檔程式，所以不會出現權限確認視窗。以 `runas` 啟動、勾選框、最上層和前景的處理，以及安裝畫面實際改用 `drive`，都是 096 的範圍。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/main.rs`
- `crates/stub/src/elevated.rs`（加 `pub mod remote;` 和 `pub use`）
- `crates/stub/src/elevated/remote.rs`（新）
- `crates/stub/src/elevated/remote/tests.rs`（新，若需要單元測試）
- `crates/stub/tests/worker.rs`（新，整合測試）
- `crates/stub/Cargo.toml`（只能新增 `windows` 的 features）
- `docs/tasks/m6/095-worker-mode.md`、`docs/tasks/README.md`（完成時改狀態，由 Opus 處理，實作的模型不要改）

`install.rs`、`install/`、`journal/`、`ops/`、`undo.rs`、`roots.rs`、`elevated/pipe.rs`、`elevated/msg.rs` 都不要改。若認為非改不可，停下來回報。

## 1. 命令列（`main.rs`）

寫檔程式的命令列如下。順序固定，`--worker` 一定是第一個參數。

```text
stub.exe --worker <管道名稱> <畫面 pid> --install-to <資料夾> [--test-env <暫存根目錄> <測試機碼>] [--log <檔案>]
```

- 新增 `Launch::Worker(WorkerArgs)`。

  ```rust
  #[derive(Debug, PartialEq, Eq)]
  struct WorkerArgs {
      /// 管道的完整名稱。格式由 `elevated::connect` 檢查，這裡不檢查。
      pipe: String,
      /// 安裝畫面的 pid。
      ui_pid: u32,
      install_to: PathBuf,
      /// `--test-env` 的兩個值。沒有時是正式環境。
      test: Option<(PathBuf, String)>,
      log: Option<PathBuf>,
  }
  ```

- `launch()` 在處理暫存那份之前先判斷：`argv[0] == "--worker"` 時改呼叫新的 `parse_worker(&argv[1..])`，回傳 `Launch::Worker`。
- `parse_worker` 的規則如下。每一種錯誤都回傳 `Err(String)`，訊息用書面中文。
  - 前兩個值是管道名稱和畫面 pid，缺少時回傳「--worker 後面要接管道名稱和畫面的 pid」。pid 用 `u32` 解析，解析失敗或是 0 時回傳「畫面的 pid 不正確」。
  - 後面只接受 `--install-to`、`--test-env`、`--log`，每個最多一次。其他參數，包含 `--no-ui`、`--uninstall-from`、`--parent`、第二個 `--worker`，都回傳「不認得的參數：<參數>」。重複出現時回傳「<參數> 只能出現一次」。
  - 一定要有 `--install-to`，缺少時回傳「缺 --install-to <資料夾>」。它必須是 `plain()` 的路徑，否則回傳「安裝資料夾要是絕對路徑，而且不能有 ..」。
  - 有 `--test-env` 時，測試機碼和暫存根目錄的檢查與 `parse()` 相同（`TEST_REG_PREFIX`、`plain()`），安裝資料夾必須在暫存根目錄底下而且不等於它。請把 `parse()` 裡這段檢查抽成共用的私有函式，兩邊呼叫同一份，`parse()` 的行為不能改變。
- `main()` 的 `early_log` 和 `is_copy_run` 照舊。寫檔程式的 log 一律用 `File::create`。

## 2. 寫檔程式的流程（`main.rs` 新增 `fn run_worker(args: &WorkerArgs, say: &mut dyn FnMut(&str)) -> u8`）

`main()` 拿到 `Launch::Worker` 時，在建立環境之前就直接呼叫 `run_worker` 並回傳它的結束碼。寫檔程式不執行 `self_delete::sweep`，不開任何視窗，也不呼叫 `show_error`。

步驟依下面的順序執行。

1. **連上管道。** 呼叫 `elevated::connect(&args.pipe, args.ui_pid)`。失敗時寫 log「連不上安裝畫面：<錯誤>」，回傳 3。這一步之前不能讀寫任何安裝相關的東西。
2. **允許安裝畫面移到前景。** 呼叫 `AllowSetForegroundWindow(args.ui_pid)`，忽略它的錯誤，然後送出 `ToUi::Foreground`。送出失敗時寫 log，回傳 3。
3. **開始接收取消。** 用 `conn.sender()` 取得 `Sender`，失敗時回傳 3。開一條執行緒，名稱為 `worker-recv`，把 `Conn` 移進去，迴圈呼叫 `conn.recv::<ToWorker>()`。收到 `ToWorker::Cancel`、收到空的 `Vec`（安裝畫面關閉了管道）或發生錯誤時，把 `cancel: Arc<AtomicBool>` 設為 `true` 並結束迴圈。執行緒開不起來時，回傳 3。主執行緒之後只用 `Sender` 送訊息。
4. **建立環境。** 有 `test` 時用 `Env::for_test_all_users(root, reg)`，並呼叫 `install::prepare_test_env(&env, reg)`。沒有時用 `Env::all_users()`。失敗時送出 `Finished::RolledBack { cause: WireCause::Other }`，回傳 1。
5. **取得自己的位置。** 用 `std::env::current_exe()`。失敗時處理方式同第 4 步。
6. **核對身分和安裝資料夾。** 依序檢查下面四件事。任何一件不成立時，寫 log 說明是哪一件，送出 `Finished::RolledBack { cause: WireCause::Other }`，回傳 1。這時什麼都還沒有寫入。
   - `role::detect(&exe)` 是 `Ok(Role::Install)`。
   - `install::check(&env, &exe)` 成功。
   - 清單沒有鎖定在目前使用者，也就是 `!(manifest.scope_locked && manifest.scope_default == InstallScope::User)`。
   - `args.install_to` 等於 `check.install_dir`，或等於 `check.conflict` 的 `proposed`。比較時用 `Path` 的相等比較，不做大小寫轉換。這一條確保寫檔程式只會裝到安裝核心自己算出來的位置，命令列上的資料夾不能把它導到別的地方。
7. **安裝。** 呼叫 `install::install_watched(&env, &exe, &args.install_to, &mut progress, &cancel)`。`progress` 把每一次回報轉成 `ToUi::Progress { done: p.done_bytes, total: p.total_bytes }` 送出，送出失敗時忽略。安裝核心已經每 16 ms 最多回報一次，這裡不再節流。
8. **送出結果。** 把結果轉成 `Finished`（見第 3 節），送出 `ToUi::Finished`，送出失敗時寫 log。寫 log 一行說明結果。結果是 `Finished::Installed` 時回傳 0，其他回傳 1。
9. 回傳之前不等待 `worker-recv` 執行緒。行程結束時管道自動關閉。已經寫入管道的資料在寫檔程式結束之後仍然讀得到，整合測試會驗證這一點。

## 3. 結果的轉換（`main.rs`）

現有的 `outcome_of(result, install_dir) -> (UiOutcome, Option<PathBuf>)` 拆成兩個函式，`outcome_of` 改為兩者的組合，行為不變。既有的 `outcome_of` 測試不改期望值，必須全部通過。

```rust
/// 安裝核心的結果轉成管道上的結果。
fn finished_of(result: Result<InstallReport, InstallError>, install_dir: &Path) -> Finished
/// 管道上的結果轉成畫面的結果。第二個值是主程式的位置，只有安裝完成時有值。
fn ui_outcome(f: Finished) -> (UiOutcome, Option<PathBuf>)
fn outcome_of(result, install_dir) -> (UiOutcome, Option<PathBuf>) {
    ui_outcome(finished_of(result, install_dir))
}
```

對照如下。

| `Finished` | `UiOutcome` |
|---|---|
| `Installed { kept, left_behind, main_exe }` | `Installed { kept, left_behind }`，第二個值是 `Some(main_exe)` |
| `RolledBack { cause }` | `InstallRolledBack(cause)`，`WireCause` 與 `Cause` 一對一對應 |
| `Incomplete { left }` | `InstallIncomplete(left)` |
| `AlreadyInstalled` | `AlreadyInstalled` |
| `Cancelled` | `Cancelled` |
| `InUse { apps }` | `InstallInUse(apps)` |

新增 `fn wire_cause(c: Cause) -> WireCause` 和 `fn ui_cause(c: WireCause) -> Cause`。新增測試 `finished_與畫面結果一一對應`，每一種 `Finished` 各一筆，檢查 `ui_outcome` 的結果。

## 4. 安裝畫面端的驅動函式（`elevated/remote.rs`）

```rust
/// 已經啟動的寫檔程式。
pub struct WorkerProcess { /* 擁有的行程 handle 和 pid */ }

impl WorkerProcess {
    /// 從 `std::process::Child` 建立。取得 pid 之後接管它的行程 handle。
    pub fn from_child(child: std::process::Child) -> WorkerProcess
    /// 從擁有的行程 handle 建立（096 的 runas 使用）。pid 用 `GetProcessId` 取得，失敗時回傳錯誤。
    pub fn from_handle(h: std::os::windows::io::OwnedHandle) -> io::Result<WorkerProcess>
    pub fn pid(&self) -> u32
    /// 行程是否已經結束。`WaitForSingleObject(h, 0)` 等於 `WAIT_OBJECT_0` 時為 true。
    pub fn has_exited(&self) -> bool
    /// 最多等 `timeout`，回傳行程是否已經結束。
    pub fn wait(&self, timeout: Duration) -> bool
}

/// 驅動過程中發生的事件。
pub enum Event {
    /// 寫檔程式允許安裝畫面移到前景。
    Foreground,
    Progress { done: u64, total: u64 },
}

/// `drive` 的失敗。
#[derive(Debug)]
pub enum DriveError {
    /// 管道建立失敗，寫檔程式還沒啟動。
    Pipe(io::Error),
    /// 啟動函式回傳的錯誤，原樣保留，096 要從裡面讀出 1223。
    Launch(io::Error),
    /// 寫檔程式在連上之前就結束了、等太久，或 pid 不符。寫檔程式在連上之前不寫入任何東西，
    /// 所以這時什麼都沒有改變。
    NotConnected(io::Error),
    /// 連上之後，沒有收到結果就斷線，或收到格式錯誤的訊息。這時可能已經寫入了一部分。
    Lost(io::Error),
}

/// 連線的等待上限。
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(60);

pub fn drive(
    launch: &mut dyn FnMut(&str) -> io::Result<WorkerProcess>,
    on_event: &mut dyn FnMut(Event),
    cancel: &AtomicBool,
) -> Result<Finished, DriveError>
```

`drive` 的步驟如下。

1. `PipeServer::create()`，失敗時回傳 `Pipe`。
2. 呼叫 `launch(server.name())`，失敗時回傳 `Launch`。啟動函式負責把管道名稱和 `std::process::id()` 放進寫檔程式的命令列。
3. `server.accept(proc.pid(), CONNECT_TIMEOUT, &|| proc.has_exited())`，失敗時回傳 `NotConnected`。等待中 `cancel` 被設起來時，不中止等待。理由是寫檔程式還沒有連上，畫面已經在等權限確認視窗，096 會另外處理。
4. 連上之後取得 `Sender`，失敗時回傳 `Lost`。開一條執行緒，名稱為 `drive-recv`，把 `Conn` 移進去，迴圈呼叫 `recv::<ToUi>()`，把每一則訊息用 `std::sync::mpsc` 送回來。`recv` 回傳空的 `Vec` 或錯誤時，送出這個結果後結束。
5. 主迴圈用 `recv_timeout(50 ms)` 等訊息。
   - 每一圈先看 `cancel`。第一次看到 `true` 時送出 `ToWorker::Cancel`，之後不再送。送出失敗時忽略，因為接收那邊會看到斷線。
   - `Foreground` 和 `Progress` 交給 `on_event`。
   - `Finished` 就是結果。收到之後不再處理後面的訊息。
   - 對方關閉或錯誤，而且還沒收到 `Finished` 時，回傳 `Lost`。
6. 收到 `Finished` 之後，呼叫 `proc.wait(Duration::from_secs(5))`，不論結果都回傳 `Ok(finished)`。`drive-recv` 執行緒不 join，它會在寫檔程式結束、管道關閉時自行結束。

`drive` 不讀寫任何檔案和登錄表。

## 5. 整合測試（`crates/stub/tests/worker.rs`）

照 `tests/roundtrip.rs` 的寫法，用 `TestEnv`、`manifest_for`、`write_installer` 組出安裝檔。安裝目錄是 `Env::for_test_all_users(&t.root, &t.reg_root).programs_dir.join(<資料夾名稱>)`。啟動函式用 `Command::new(&installer).args(["--worker", name, &std::process::id().to_string(), "--install-to", …, "--test-env", root, reg, "--log", …]).spawn()`，再用 `WorkerProcess::from_child`。

| 測試名稱 | 情境 | 預期 |
|---|---|---|
| `寫檔程式裝得起來` | 正常安裝 | `drive` 回傳 `Finished::Installed`，`main_exe` 在安裝目錄裡。至少收到一次 `Event::Foreground`，而且它在所有 `Progress` 之前。安裝目錄、整台電腦範圍的捷徑和解除安裝資訊機碼都存在。目前使用者範圍（`Env::for_test`）的 `programs_dir` 和 `data_dir` 不存在。寫檔程式的結束碼是 0。最後用 `uninstall::uninstall` 拆掉並確認乾淨。 |
| `寫檔程式只裝到核心算出來的位置` | `--install-to` 給暫存根目錄底下的另一個資料夾 | `Finished::RolledBack { cause: Other }`，那個資料夾和安裝目錄都不存在，`look` 類的比對顯示暫存根目錄和測試機碼沒有新增任何東西（除了 log 和 `prepare_test_env` 建的開始功能表資料夾與機碼）。結束碼是 1。 |
| `鎖定在目前使用者時寫檔程式不安裝` | 清單 `scope_default = User`、`scope_locked = true` | 同上，回傳 `RolledBack`，什麼都沒有寫入。 |
| `取消後全部還原` | 負載放一個夠大的檔案（例如 64 MiB 的零），第一次收到 `Progress` 時把 `cancel` 設為 `true` | 回傳 `Finished::Cancelled`，或安裝已經完成時回傳 `Installed`。回傳 `Cancelled` 時安裝目錄、捷徑和機碼都不存在。若在測試機上幾乎都來不及取消，回報實際情形，不要用睡眠拖慢安裝核心。 |
| `寫檔程式沒連上就結束` | 啟動函式啟動的程式是 `stub.exe --worker <錯的名稱> …`，名稱格式不對，寫檔程式立刻以 3 結束 | `drive` 回傳 `DriveError::NotConnected`，不會等到 60 秒。 |
| `pid_不符時寫檔程式不動手` | 啟動函式給寫檔程式的畫面 pid 是 `u32::MAX`，這個 pid 不會是測試行程 | 寫檔程式以 3 結束。`drive` 回傳 `NotConnected`。暫存根目錄裡沒有安裝目錄。 |
| `寫檔程式的參數錯誤` | 直接執行（不經過 `drive`）下面幾組參數，檢查結束碼是 2 | 缺 pid、pid 是 0、缺 `--install-to`、`--install-to` 不在暫存根目錄底下、多一個 `--no-ui`、`--log` 出現兩次。 |

另外在 `main.rs` 的 `tests` 新增 `parse_worker` 的單元測試，名稱為 `parse_worker_正確的參數` 和 `parse_worker_每一種錯誤`，涵蓋第 1 節的每一條規則。並新增 `parse_的行為不變` 確認抽出共用檢查之後 `parse()` 的錯誤訊息不變（既有測試若已涵蓋，回報是哪幾個即可）。

## 做完長什麼樣子

- 三個自動檢查都通過，stub 用 `--test-threads=1`。
- 上面列的測試都存在且通過。
- 非測試的程式裡，沒有任何地方呼叫 `drive`、`ShellExecuteExW` 或 `runas`。安裝畫面的行為與修改前相同。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
```

## 不要做的事

- 不要以系統管理員權限執行任何東西，不要用 `runas`，不要觸發權限確認視窗。
- 不要寫入或開啟 HKLM。測試只用 `TestEnv` 的位置。
- 寫檔程式不能從管道讀取安裝目錄、檔案或任何會改變安裝內容的資訊。
- 寫檔程式不執行 `self_delete::sweep`，也不開視窗。
- 不要改安裝核心、日誌、回滾和 094 的檔案。

## 審查時會特別檢查的地方

- 寫檔程式在連上管道、核對 pid 之前，沒有讀寫任何安裝相關的東西。
- 第 2 節第 6 步的四項檢查都在 `install_watched` 之前，任何一項失敗都不寫入。
- 管道斷線時寫檔程式會設取消旗標，安裝核心因此還原。
- `drive` 的每一條失敗路徑都正確分成「什麼都沒改變」（`Pipe`、`Launch`、`NotConnected`）和「可能寫入了一部分」（`Lost`）。
- `outcome_of` 拆開之後，既有測試的期望值沒有改變。

## 回報時要逐項列出

- 單子沒有寫到、需要自行判斷的每一個地方，以及做了什麼決定。
- 新增的 Cargo features。
- `取消後全部還原` 實際收到的是 `Cancelled` 還是 `Installed`，跑了幾次。
- 新測試的實際名稱與檔案。
- 四個指令的結果。
