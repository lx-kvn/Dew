# 100：安裝流程改用兩種範圍的判斷，整台電腦範圍以權限確認視窗啟動寫檔程式

- 狀態：完成（commit 訊息開頭為「feat(stub): 安裝流程改用兩種範圍的判斷」）。2026-12-22 使用者在場手測，結果見「手測結果」一節
- 危險區：是。安裝畫面會以系統管理員權限啟動寫檔程式，寫檔程式寫入 `Program Files` 和 `HKLM`
- 建議模型：Sonnet
- 審查：Opus 逐行審查，使用者在場手測權限確認視窗
- 依賴：093、095、096
- 相關：ADR-0015 第 1、2、5 節，任務單 093、095、096，實驗 13（`experiments/13-elevation/src/elev.rs` 的 `runas`、`win32`），CONTEXT.md 的「安裝範圍」「寫檔程式」「具名管道」

## 要做什麼

096 已經在安裝畫面做好勾選框、等待權限的狀態和新的結果頁，但 `main.rs` 傳給畫面的新欄位一律是 `None`。這張單把安裝流程接上去，共有四件事。

1. 開啟安裝畫面時，改用 `install::check_scopes` 同時檢查兩種範圍，依照結果填入 `Screen::scope` 和 `Screen::blocked`。
2. `InstallWorker` 分別記住兩種範圍的環境和安裝位置，並依照畫面的 `set_scope` 切換。
3. 範圍是目前使用者時，安裝方式和現在相同，在安裝畫面的行程裡呼叫安裝核心。
4. 範圍是整台電腦時，以 `ShellExecuteExW` 的 `runas` 啟動寫檔程式（`stub.exe --worker`），由 `elevated::drive` 驅動，並把結果轉成畫面的結果頁。

寫檔程式本身（`run_worker`）、安裝核心、管道和畫面都不改。唯一的例外是 `ui/window.rs` 的 `Notifier` 要新增一個取得視窗代碼的方法，見第 5 節。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/main.rs`
- `crates/stub/src/ui/window.rs`（只能新增 `Notifier::hwnd`，見第 5 節）
- `crates/stub/Cargo.toml`（只能新增 `windows` 的 features，目前應該不需要）
- `docs/tasks/m6/100-install-flow-scope.md`、`docs/tasks/README.md`（完成時改狀態，由 Opus 處理，實作的模型不要改）

`install.rs`、`install/`、`elevated/`、`journal/`、`ops/`、`undo.rs`、`roots.rs`、`env.rs`、`pending.rs`、`ui/` 的其他檔案都不要改。若認為非改不可，停下來回報。

## 1. 建立兩種範圍的環境（`run`）

`run` 目前只建立一個 `Env`。安裝身分開畫面時，要多建立整台電腦範圍的環境，傳給 `run_install_ui`。

| 啟動方式 | 目前使用者 | 整台電腦 |
|---|---|---|
| `Launch::Production` | `Env::current_user()`（和現在相同） | `Env::all_users()` |
| `Launch::TestUi(args)` | `Env::for_test(&args.test_root, &args.reg_root)`（和現在相同） | `Env::for_test_all_users(&args.test_root, &args.reg_root)` |

- 整台電腦的環境只在 `role::detect` 回傳 `Role::Install` 並且要開畫面時才建立。解除安裝、暫存那份、`Launch::Headless` 的流程都不變，不要建立整台電腦的環境。
- `Env::all_users()` 失敗時，照目前 `Env::current_user()` 失敗的做法處理：`say` 記下錯誤，呼叫 `show_error("無法取得系統資料夾，無法繼續。")`，回傳 2。
- `TestUi` 時，對整台電腦的環境也呼叫 `install::prepare_test_env(&machine_env, &args.reg_root)`，失敗時照目前的做法記下「準備測試環境失敗」並回傳 2。
- `run_install_ui` 的簽章改為：

  ```rust
  fn run_install_ui(
      user: &Env,
      machine: &Env,
      exe: &Path,
      test: Option<&Args>,
      say: &mut dyn FnMut(&str),
  ) -> u8
  ```

  `test` 在 `Launch::Production` 時是 `None`，在 `Launch::TestUi(args)` 時是 `Some(args)`。它只用來組寫檔程式的命令列（第 4 節）。

## 2. 檢查與畫面資料（`run_install_ui`、`screen_for`）

`run_install_ui` 改為呼叫 `install::check_scopes(user, machine, exe)`。失敗時的處理和目前 `install::check` 失敗時相同：`say(&format!("安裝前檢查失敗：{e}"))`，`show_error(&check_error_text(&e))`，回傳 1。

`say` 的「開畫面」那一行改為記下決定，格式如下，`{decision:?}` 是 `ScopeDecision` 的 Debug 輸出。

```text
開畫面：{app_name}，範圍 {decision:?}，預設安裝到 {這次範圍的 install_dir}{（已安裝）}
```

`screen_for` 改為 `fn screen_for(sc: &ScopeCheck) -> Screen`。這次的範圍 `chosen` 依 `sc.decision` 決定如下。

| `sc.decision` | `chosen` | `Screen::scope` | `Screen::blocked` |
|---|---|---|---|
| `Choosable { initial }` | `initial` | `Some(ScopeOption { machine: initial == Machine, enabled: true, other: Some(另一個範圍的 ScopeTarget) })` | `None` |
| `Fixed { scope, .. }` | `scope` | `Some(ScopeOption { machine: scope == Machine, enabled: false, other: None })` | `None` |
| `Blocked(LockedToOther { installed: User })` | `User` | `None` | `Some(Blocked::LockedToMachine)` |
| `Blocked(LockedToOther { installed: Machine })` | `Machine` | `None` | `Some(Blocked::LockedToUser)` |
| `Blocked(InstalledInBoth)` | `User` | `None` | `Some(Blocked::InstalledInBoth)` |

- `name`、`version`、`install_path`、`icon`、`already_installed`、`kind`、`new_version`、`conflict` 都從 `sc.check_for(chosen)` 算，算法和目前的 `screen_for(&Check)` 完全相同。建議把目前的內容抽成 `fn screen_from_check(check: &Check) -> Screen`，`screen_for` 呼叫它之後再填 `scope` 和 `blocked`。
- 「另一個範圍的 `ScopeTarget`」是 `ScopeTarget { install_path: other.install_dir.display().to_string(), conflict: other.conflict.as_ref().map(conflict_prompt) }`，其中 `other` 是 `sc.check_for(另一個範圍)`。
- `Blocked::LockedToMachine` 的意思是「已安裝給目前使用者，此版本鎖定整台電腦」。`installed: User` 對到 `LockedToMachine`，`installed: Machine` 對到 `LockedToUser`。這兩個名稱容易對反，測試要各驗一次。
- `Choosable` 只會在兩種範圍都沒有安裝過時出現（`install/scope.rs` 的 `decide`），所以兩個範圍的 `kind` 都是 `Fresh`。畫面切換範圍時只換 `install_path` 和 `conflict`，不換 `kind`、`version`，這是正確的。請在 `screen_for` 加上 `debug_assert!`，確認 `Choosable` 時兩個 `Check` 的 `installed` 都是 `None`。

## 3. `InstallWorker` 的狀態

```rust
/// 某一個範圍要用的環境和安裝位置。
struct ScopeSlot {
    env: Env,
    install_dir: PathBuf,
    /// 撞名時可以改裝的位置（`Check::conflict` 的 `proposed`）。
    proposed: Option<PathBuf>,
}

struct InstallWorker {
    user: ScopeSlot,
    machine: ScopeSlot,
    /// 目前選的範圍。`true` 代表整台電腦。
    is_machine: bool,
    exe: PathBuf,
    /// 組寫檔程式命令列用的測試參數：(暫存根目錄, 測試機碼, 寫檔程式的記錄檔)。正式環境是 `None`。
    test: Option<(PathBuf, String, Option<PathBuf>)>,
    /// 啟動寫檔程式的方式。正式程式一律是 `runas_worker`。
    launcher: Launcher,
    cancel: Arc<AtomicBool>,
    main_exe: Arc<Mutex<Option<PathBuf>>>,
}

type Launcher = fn(exe: &Path, args: &[OsString], owner: Option<HWND>) -> io::Result<WorkerProcess>;
```

- `user` 和 `machine` 分別從 `sc.user`、`sc.machine` 建立。`install_dir` 是 `Check::install_dir`，`proposed` 是 `Check::conflict.as_ref().and_then(|c| c.proposed.clone())`。
- `is_machine` 的初始值是第 2 節的 `chosen == InstallScope::Machine`。
- `test` 在 `run_install_ui` 的 `test` 是 `Some(args)` 時，等於 `Some((args.test_root.clone(), args.reg_root.clone(), args.log.as_ref().map(|l| l.with_extension("worker.txt"))))`。例如 `--log C:\t\log.txt` 時，寫檔程式的記錄檔是 `C:\t\log.worker.txt`。
- 新增 `fn slot(&self) -> &ScopeSlot` 和 `fn slot_mut(&mut self) -> &mut ScopeSlot`，依 `is_machine` 回傳其中一個。
- `set_scope(&mut self, machine: bool)`：設定 `self.is_machine = machine`。不改兩個 `ScopeSlot`。
- `use_proposed`：改為只改目前範圍的 `slot_mut().install_dir`，規則和現在相同。
- `open_app`、`show_folder`：工作目錄和開啟的資料夾改用 `slot().install_dir`。「開啟」仍然由安裝畫面以一般權限的 `ShellExecuteW` 啟動，不經過寫檔程式（ADR-0015 第 2 節）。
- `Blocked` 時畫面不會送出 `Start`，`InstallWorker` 照常建立即可。

## 4. `start` 的兩條路

`start(&mut self, notify: Notifier)` 依 `is_machine` 分成兩條路。

### 4.1 目前使用者

和現在的程式相同，只是 `env` 和 `install_dir` 改用 `self.user`。不要改這條路的任何行為。

### 4.2 整台電腦

1. 複製下列值，在新的執行緒（名稱 `"elevate"`）裡執行：`exe`、`self.machine.install_dir`、`test`、`launcher`、`cancel`、`main_exe`、`notify.clone()`，以及 `notify.hwnd()`（第 5 節）。
2. 執行緒裡組出寫檔程式的參數，呼叫 `drive_install`：

   ```rust
   let mut launch = |pipe: &str| {
       let args = worker_args(pipe, std::process::id(), &install_dir, test.as_ref());
       launcher(&exe, &args, Some(owner))
   };
   let (outcome, installed) = drive_install(
       &mut launch,
       &mut |p| notify.progress(p),
       &mut || notify.foreground(),
       &cancel,
   );
   ```

3. `installed` 是 `Some` 時存進 `main_exe`，然後呼叫 `notify.done(outcome)`。這和 4.1 的順序相同。
4. 執行緒開不起來時，什麼都還沒動，呼叫 `notify.done(UiOutcome::InstallNotStarted)`。

### 4.3 新增的函式

```rust
/// 寫檔程式的參數，不含程式本身的路徑。順序固定，`--worker` 一定是第一個。
fn worker_args(
    pipe: &str,
    ui_pid: u32,
    install_to: &Path,
    test: Option<&(PathBuf, String, Option<PathBuf>)>,
) -> Vec<OsString>
```

- 正式環境的結果是 `["--worker", pipe, ui_pid, "--install-to", install_to]`。
- 測試環境在後面接 `"--test-env", 暫存根目錄, 測試機碼`。記錄檔是 `Some` 時再接 `"--log", 記錄檔`。
- 這個格式要和 `parse_worker` 讀的格式一致，測試要用 `parse_worker` 讀回來驗證。

```rust
/// 把參數接成一行命令列，引號和反斜線照 `CommandLineToArgvW` 的規則處理。
fn join_args(args: &[OsString]) -> OsString
```

- 參數之間以一個空白分開。
- 參數不是空字串，而且不含空白、`\t`、`\n`、`"` 時，原樣放入。
- 其他情況以 `"` 前後包起來，並逐字處理：
  - 連續 n 個 `\` 後面接著 `"` 時，輸出 2n+1 個 `\` 再輸出 `"`。
  - 連續 n 個 `\` 在參數的結尾時，輸出 2n 個 `\`，再輸出結尾的 `"`。
  - 連續 n 個 `\` 後面接著其他字元時，原樣輸出 n 個 `\`。
- 以 `encode_wide` 逐個 UTF-16 單位處理，不要先轉成 `String`，因為路徑可能不是合法的 UTF-8。
- 實驗 13 的 `quote` 沒有處理結尾的反斜線，不要照抄。

```rust
/// 以 `runas` 啟動寫檔程式。權限確認視窗在這裡出現，這個呼叫會等到使用者回應。
fn runas_worker(exe: &Path, args: &[OsString], owner: Option<HWND>) -> io::Result<WorkerProcess>
```

- 照實驗 13 的 `runas` 填 `SHELLEXECUTEINFOW`：`fMask` 是 `SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI`，`hwnd` 是 `owner`，`lpVerb` 是 `w!("runas")`，`lpFile` 是 `exe`，`lpParameters` 是 `join_args(args)`，`nShow` 是 `SW_SHOWNORMAL.0`。`lpDirectory` 不填。
- `ShellExecuteExW` 回傳 `Err(e)` 時，照實驗 13 的 `win32` 取出錯誤碼。HRESULT 的高 16 位元是 `0x8007` 時，回傳 `io::Error::from_raw_os_error((c & 0xffff) as i32)`，其他情況回傳 `io::Error::other(e)`。使用者按「否」時，錯誤碼是 `ERROR_CANCELLED`（1223）。
- 成功但 `hProcess` 無效時，回傳 `io::Error::other("沒有取得寫檔程式的行程")`。
- 成功時以 `OwnedHandle::from_raw_handle` 接管 `hProcess`，再呼叫 `WorkerProcess::from_handle`。`from_handle` 失敗時，`OwnedHandle` 會在 drop 時關閉，不要另外呼叫 `CloseHandle`。
- 不要在失敗時改用 `CreateProcess` 或 `std::process::Command` 重試。以一般權限啟動的寫檔程式寫不進 `Program Files`。

```rust
/// 驅動寫檔程式，回傳畫面的結果和裝好的主程式位置。
fn drive_install(
    launch: &mut dyn FnMut(&str) -> io::Result<WorkerProcess>,
    progress: &mut dyn FnMut(f32),
    foreground: &mut dyn FnMut(),
    cancel: &AtomicBool,
) -> (UiOutcome, Option<PathBuf>)
```

- 呼叫 `elevated::drive(launch, &mut on_event, cancel)`。`Event::Foreground` 呼叫 `foreground()`。`Event::Progress { done, total }` 在 `total > 0` 時呼叫 `progress(done as f32 / total as f32)`，`total` 是 0 時不呼叫。
- 結果交給 `drive_outcome`。

```rust
/// `drive` 的結果對到畫面的結果。
fn drive_outcome(r: Result<Finished, DriveError>) -> (UiOutcome, Option<PathBuf>)
```

| `r` | 畫面的結果 | 理由 |
|---|---|---|
| `Ok(f)` | `ui_outcome(f)` | 和目前使用者範圍相同 |
| `Err(Launch(e))`，`e.raw_os_error() == Some(1223)` | `UiOutcome::ElevationDenied` | 使用者按了「否」 |
| `Err(Launch(_))`，其他錯誤 | `UiOutcome::InstallNotStarted` | 寫檔程式沒有啟動 |
| `Err(Pipe(_))` | `UiOutcome::InstallNotStarted` | 管道建立失敗，寫檔程式還沒啟動 |
| `Err(NotConnected(_))` | `UiOutcome::InstallNotStarted` | 寫檔程式在動手之前就結束了（095 的說明） |
| `Err(Lost(_))` | `UiOutcome::InstallInterrupted` | 寫檔程式可能已經寫入一部分 |

第二個值只有 `ui_outcome` 回傳的才可能是 `Some`，其他都是 `None`。

## 5. `Notifier::hwnd`（`ui/window.rs`）

`runas_worker` 要把安裝畫面的視窗傳給 `ShellExecuteExW`，權限確認視窗才會以它為擁有者。實驗 13 的流程 b 也這樣做。新增：

```rust
/// 安裝畫面的視窗。給 `ShellExecuteExW` 當擁有者用，不要拿來直接操作視窗。
pub fn hwnd(&self) -> HWND {
    HWND(self.hwnd as _)
}
```

`window.rs` 的其他地方都不要改。

## 6. 不處理的情況

- `Launch::Headless`（`--install-to`）仍然只安裝給目前使用者，不呼叫 `check_scopes`。
- 寫檔程式不重新檢查目前使用者範圍有沒有安裝過。以另一個系統管理員帳號提升權限時，寫檔程式看到的 `HKCU` 和 `%LOCALAPPDATA%` 屬於那個帳號，檢查結果沒有意義（ADR-0015 的「影響」）。這個判斷只在安裝畫面做。寫檔程式原本就會拒絕鎖定目前使用者的安裝檔，也會核對安裝資料夾，這兩點不變。
- 整台電腦範圍有未完成標記，而安裝的人這次切換到目前使用者時，整台電腦那一份未完成的變更不會被還原，要等下次以整台電腦範圍安裝時才還原。這個情況由 Opus 另外記在路線圖，這張單不處理。
- 等待權限確認視窗時按關閉，`cancel` 會被設起來。`drive` 在連線之前不理會 `cancel`，連上之後才轉送取消，寫檔程式會停下來並還原。這是 095 的設計，這張單不改。

## 做完長什麼樣子

- 範圍是目前使用者時，安裝的行為和這張單之前完全相同，既有的測試都通過，而且期望值沒有修改。
- 正式的安裝檔一開就看得到勾選框。打包時沒有選範圍的安裝檔，勾選框一開始沒有勾。
- 勾選整台電腦後放進資料夾，出現權限確認視窗。按「是」後裝到 `%ProgramFiles%`，按「否」後回到拖曳頁並顯示「未取得系統管理員權限。」。這兩項由使用者手測，見「要跑的指令」最後一段。
- 下列測試都在 `main.rs` 的 `mod tests` 裡，而且都通過。

## 測試

以下測試都不能啟動寫檔程式，也不能呼叫 `runas_worker`。需要 `Launcher` 的地方用測試自己寫的函式或閉包，回傳指定的錯誤。需要安裝檔時用 `stub::env::testing` 的 `TestEnv`、`manifest_for`、`write_installer` 和 `fake_exe`。

| 測試名稱 | 情境 | 預期 |
|---|---|---|
| `命令列_一般的參數原樣放入` | `join_args(["--worker", r"C:\t\Foo"])` | `--worker C:\t\Foo` |
| `命令列_空白和引號` | `["a b", "a\"b", ""]` | `"a b" "a\"b" ""` |
| `命令列_結尾的反斜線加倍` | `[r"C:\a b\"]` | `"C:\a b\\"` |
| `命令列_和_CommandLineToArgvW_讀回一致` | 上面三組加上 `r"C:\x\\y z\\"`、含中文的路徑。在前面加上程式名稱 `x` 後以 `CommandLineToArgvW` 讀回 | 讀回的每個參數和原本相同 |
| `寫檔程式參數_正式環境` | `worker_args(pipe, 1234, dir, None)` | 剛好是五個參數，順序如 4.3。以 `parse_worker(&args[1..])` 讀回，`pipe`、`ui_pid`、`install_to` 相同，`test`、`log` 是 `None` |
| `寫檔程式參數_測試環境` | `test` 是 `Some((root, reg, Some(log)))` | `parse_worker` 讀回的 `test` 是 `Some((root, reg))`，`log` 是 `Some(log)` |
| `畫面_可以切換時預設目前使用者` | 清單沒有設定範圍，兩種範圍都沒有安裝過 | `scope` 是 `machine: false, enabled: true`，`install_path` 是目前使用者的位置，`other` 的 `install_path` 是整台電腦的位置，`blocked` 是 `None` |
| `畫面_預設整台電腦時一開始勾選` | 清單 `scope_default` 是 `Machine`，沒有鎖定 | `machine: true, enabled: true`，`install_path` 是整台電腦的位置，`other` 是目前使用者的位置 |
| `畫面_鎖定時灰色` | `scope_default` 是 `Machine`，`scope_locked` 是 `true` | `machine: true, enabled: false, other: None` |
| `畫面_上次裝在整台電腦時沿用` | 先以 `install::install_watched(&t.env_all_users, …)` 裝一次舊版本，再以新版本的安裝檔檢查 | `machine: true, enabled: false`，`kind` 是 `InstallKind::Upgrade`，`install_path` 是整台電腦的位置 |
| `畫面_三種不安裝` | 已裝給目前使用者而鎖定整台電腦、已裝給整台電腦而鎖定目前使用者、兩種都裝過 | 依序是 `LockedToMachine`、`LockedToUser`、`InstalledInBoth`，三種的 `scope` 都是 `None` |
| `寫檔工作_切換範圍換位置` | 建立 `InstallWorker`，呼叫 `set_scope(true)`、`use_proposed`、`set_scope(false)` | `use_proposed` 只改到整台電腦的 `install_dir`，目前使用者的不變 |
| `提升_按否是_ElevationDenied` | `drive_install` 的 `launch` 回傳 `io::Error::from_raw_os_error(1223)` | `(UiOutcome::ElevationDenied, None)`，`progress` 和 `foreground` 都沒有被呼叫 |
| `提升_其他啟動錯誤` | `launch` 回傳 `from_raw_os_error(2)` | `(UiOutcome::InstallNotStarted, None)` |
| `驅動結果_對應畫面` | 直接呼叫 `drive_outcome`，輸入 `Pipe`、`NotConnected`、`Lost` 和 `Ok(Finished::Installed { .. })` | 依序是 `InstallNotStarted`、`InstallNotStarted`、`InstallInterrupted`，以及 `Installed` 並帶回 `main_exe` |

`TestEnv` 會在結束時清掉暫存資料夾和測試機碼。測試只能使用 `TestEnv` 給的位置。

## 審查時會特別看的地方

- 寫檔程式的 `--install-to` 一定是 `self.machine.install_dir`，也就是整台電腦範圍的 `check` 算出的位置或撞名時的改裝位置。寫檔程式會再核對一次，但安裝畫面不能傳目前使用者的位置過去。
- 整台電腦範圍的路徑上沒有任何 `CreateProcess`、`std::process::Command` 或 `ShellExecuteW` 的退路。
- 1223 以外的錯誤不會被當成按「否」。
- `cancel` 是同一個 `Arc<AtomicBool>`，畫面按關閉時兩條路都收得到。
- 目前使用者的路徑和這張單之前逐行相同，只有變數來源改變。
- 測試裡沒有任何會跳出權限確認視窗的呼叫。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
```

手測由 Opus 和使用者一起做，實作的模型不要執行。手測時以 `--test-env` 開啟安裝畫面，確認按「是」、按「否」、等待中按關閉三種情況，並確認測試位置以外沒有留下任何東西。

## 不要做的事

- 不要執行任何安裝檔，也不要以 `runas` 或任何會跳出權限確認視窗的方式啟動程式。測試和驗證都不行。
- 不要寫入 `HKLM`，也不要執行 `--cleanup`。
- 不要改寫檔程式（`run_worker`）、`elevated/`、安裝核心和畫面的行為。
- 不要 commit。

## 回報時要逐項列出

- 單子沒有寫到、需要自行判斷的每一個地方，以及你的決定。
- 測試名稱和結果。stub 的測試若有失敗，列出失敗的測試名稱，並說明單獨重跑的結果。
- `main.rs` 裡目前使用者那條路改動的每一行。

## 手測結果

2026-12-22 使用者在場，以 release 版和 `--test-env` 手測。測試安裝檔名為「Haze DewTest」，預設範圍是目前使用者，可以切換。

| 情況 | 結果 |
|---|---|
| 勾選整台電腦後放進資料夾，在權限確認視窗按「是」 | 寫檔程式取得系統管理員權限，檔案和捷徑寫入測試根目錄的 `Machine` 底下，登錄表只寫在測試機碼的 `Machine` 底下。畫面顯示已安裝的結果頁，目前使用者範圍沒有任何變更。 |
| 勾選整台電腦後放進資料夾，在權限確認視窗按「否」 | 畫面回到拖曳頁並顯示「未取得系統管理員權限。」。記錄檔的結果是 `ElevationDenied`，測試根目錄裡沒有任何檔案。 |
| 等待權限時按關閉 | 無法手測。權限確認視窗出現時，系統會把其他畫面變暗，安裝畫面無法點按。按「是」之後安裝很快完成，也來不及按關閉。這條路徑只由 095 的自動測試涵蓋。 |

兩次的畫面都正常。使用者回報勾選框在滑鼠移上去時的變化太小，幾乎看不出來。這個問題由任務單 101 處理。

