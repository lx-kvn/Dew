# 094：安裝畫面與寫檔程式之間的具名管道和訊息格式

- 狀態：完成（commit 訊息開頭為「feat(stub): 安裝畫面與寫檔程式之間的具名管道」）
- 危險區：是
- 建議模型：Sonnet
- 審查：Opus
- 依賴：090
- 相關：ADR-0015 第 2 節，實驗 13 的 `experiments/13-elevation/src/elev.rs`（`worker_session`、`accept`、`run_worker`），CONTEXT.md 的「寫檔程式」

## 要做什麼

範圍是整台電腦時，安裝畫面以一般權限執行，寫檔程式以系統管理員權限執行（ADR-0015 第 2 節）。兩者之間以具名管道溝通。這張單在 `stub` 的程式庫新增 `elevated` 模組，提供管道的建立與連線、身分核對，以及一行一個 JSON 的訊息格式。

本單只做傳輸的部分，不啟動任何程式，也不呼叫安裝核心。寫檔程式的執行模式與畫面端的接收是 095 的範圍。

這個模組在危險區，理由是以系統管理員權限執行的寫檔程式只透過它接收指令。這裡的每一個檢查，都是為了讓其他程式無法冒充安裝畫面或寫檔程式。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/lib.rs`（只新增 `pub mod elevated;`）
- `crates/stub/src/elevated.rs`（新檔案，只放 `mod`、`pub use` 和模組說明）
- `crates/stub/src/elevated/msg.rs`（新檔案）
- `crates/stub/src/elevated/pipe.rs`（新檔案）
- `crates/stub/src/elevated/tests.rs`（新檔案）
- `crates/stub/Cargo.toml`（只在 `windows` 的 `features` 加上缺少的項目，例如 `Win32_System_Pipes`、`Win32_System_IO`、`Win32_System_Threading`，並在回報中列出）
- `CONTEXT.md`（新增「具名管道」一詞，內容見第 4 節）
- `docs/tasks/m6/094-pipe-and-messages.md`、`docs/tasks/README.md`（完成時改狀態）

## 1. 訊息（`elevated/msg.rs`）

### 寫檔程式送給安裝畫面

```rust
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "msg", rename_all = "snake_case")]
pub enum ToUi {
    /// 寫檔程式已經呼叫 AllowSetForegroundWindow，安裝畫面可以把自己移到前景（ADR-0015 第 2 節）。
    Foreground,
    /// 進度。`done` 不大於 `total`。
    Progress { done: u64, total: u64 },
    /// 安裝結束。這是寫檔程式送出的最後一則訊息。
    Finished { result: Finished },
}

/// 安裝的結果，內容對應安裝畫面的結果頁。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Finished {
    /// 安裝完成。`kept` 是升級時改名保留的檔案（相對安裝資料夾的路徑），
    /// `left_behind` 表示有刪不掉、留到下次處理的暫存檔，`main_exe` 是主程式的絕對路徑。
    Installed { kept: Vec<String>, left_behind: bool, main_exe: PathBuf },
    /// 安裝失敗，已全部還原。
    RolledBack { cause: WireCause },
    /// 安裝失敗，還有沒拆掉的東西。`left` 是顯示用的項目。
    Incomplete { left: Vec<String> },
    /// 已經裝過，而且無法升級。
    AlreadyInstalled,
    /// 使用者取消，已全部還原。
    Cancelled,
    /// 有程式開著升級要取代或搬走的檔案，什麼都沒動。`apps` 是程式名稱。
    InUse { apps: Vec<String> },
}

/// 安裝失敗的原因，對應畫面的 `Cause`。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WireCause {
    DiskFull,
    Blocked,
    Other,
}
```

### 安裝畫面送給寫檔程式

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "msg", rename_all = "snake_case")]
pub enum ToWorker {
    /// 使用者按了關閉。寫檔程式盡快停下來並還原。
    Cancel,
}
```

`ToWorker` 只有 `Cancel`。寫檔程式不從管道接收任何會改變安裝內容的資訊，例如安裝目錄或檔案（ADR-0015 第 2 節）。之後若要新增種類，必須確認它不會改變要安裝什麼、裝到哪裡。請在 `ToWorker` 的文件注釋寫出這條規則。

### 格式

- 一則訊息是一行 UTF-8 的 JSON，以 `\n` 結尾，JSON 本身不含換行。`serde_json::to_string` 的輸出不含換行，直接使用。
- 一行最長 `MAX_LINE: usize = 64 * 1024` bytes，不含結尾的 `\n`。
- 新增：

  ```rust
  /// 把一則訊息轉成一行，含結尾的 `\n`。超過 MAX_LINE 時回傳錯誤。
  pub fn encode<T: Serialize>(msg: &T) -> io::Result<Vec<u8>>

  /// 從位元組流切出一行一行的訊息。
  pub struct LineReader { /* 私有欄位：已讀到但還沒成行的資料 */ }

  impl LineReader {
      pub fn new() -> Self
      /// 放入新讀到的資料，回傳這次湊成的每一則訊息。
      pub fn push<T: DeserializeOwned>(&mut self, data: &[u8]) -> Result<Vec<T>, MsgError>
  }

  #[derive(Debug)]
  pub enum MsgError {
      /// 一行超過 MAX_LINE，或還沒成行的資料已經超過 MAX_LINE。
      TooLong,
      /// 不是 UTF-8，或不是這個型別認得的 JSON（包含不認得的 `msg` 或 `kind`）。
      Bad(String),
  }
  ```

  `MsgError` 實作 `Display` 和 `std::error::Error`，文字用繁體中文。

- 每一種輸入的處理：

  | 輸入 | 結果 |
  |---|---|
  | 一次 `push` 收到半行 | 回傳空的 `Vec`，資料留著等下一次 |
  | 一次 `push` 收到多行 | 依序回傳每一則 |
  | 一行是空的（只有 `\n`） | `Bad` |
  | 一行以 `\r\n` 結尾 | `Bad`，因為 `\r` 不是 JSON 的一部分。不另外容忍 |
  | 不認得的 `msg` 或 `kind` | `Bad` |
  | 多出不認得的欄位 | 照 serde 預設忽略 |
  | 一行超過 `MAX_LINE`，或還沒成行的資料超過 `MAX_LINE` | `TooLong` |
  | 回傳錯誤之後再呼叫 `push` | 繼續回傳同樣的錯誤種類。呼叫者收到錯誤就要中斷連線，所以不需要從錯誤中恢復 |

## 2. 管道（`elevated/pipe.rs`）

### 安裝畫面這一端

```rust
/// 安裝畫面建立的管道。
pub struct PipeServer { /* 私有欄位：管道的 handle、重疊 I/O 用的事件 */ }

impl PipeServer {
    /// 建立一個新的管道。名稱是 `\\.\pipe\<PRODUCT_NAME>-<32 個小寫十六進位字元>`，
    /// 十六進位字元來自 BCryptGenRandom 的 16 bytes。
    pub fn create() -> io::Result<PipeServer>
    /// 管道的完整名稱，用來放在寫檔程式的命令列上。
    pub fn name(&self) -> &str
    /// 等寫檔程式連上，最多等 `timeout`，或 `give_up` 回傳 true 為止。連上之後核對
    /// 對方的 pid 等於 `expected_pid`，不相等就中斷連線並回傳錯誤。
    pub fn accept(self, expected_pid: u32, timeout: Duration, give_up: &dyn Fn() -> bool) -> io::Result<Conn>
}
```

- `CreateNamedPipeW` 的參數：
  - 開啟模式：`PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED`。`FILE_FLAG_FIRST_PIPE_INSTANCE` 讓名稱已經被別人建立時失敗，防止其他程式先建立同名管道冒充安裝畫面。
  - 管道模式：`PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS`。
  - 最多一個實例，緩衝區各 64 KiB，預設逾時 0，安全性描述元用預設值（`None`）。
- 名稱已經存在而 `CreateNamedPipeW` 失敗時，回傳錯誤，不重試。機率可以忽略，重試反而會讓審查變得困難。
- `accept`：
  - 以重疊 I/O 呼叫 `ConnectNamedPipe`。`ERROR_PIPE_CONNECTED` 視為已經連上，`ERROR_IO_PENDING` 就等事件。
  - 每 50 ms 檢查一次 `give_up()`。`give_up()` 回傳 true 或超過 `timeout` 時，呼叫 `CancelIoEx` 並等待取消完成，再回傳錯誤。錯誤種類是 `io::ErrorKind::TimedOut`，`give_up` 造成的是 `io::ErrorKind::Interrupted`。
  - 連上之後呼叫 `GetNamedPipeClientProcessId`。失敗或 pid 不等於 `expected_pid` 時，呼叫 `DisconnectNamedPipe`，回傳 `io::ErrorKind::PermissionDenied` 的錯誤，訊息寫出兩個 pid。
  - `expected_pid` 由 095 從啟動寫檔程式時取得的行程 handle，以 `GetProcessId` 取得。本單只接受一個數字。

### 寫檔程式這一端

```rust
/// 寫檔程式連上管道。連上之後核對管道的建立者 pid 等於 `expected_pid`。
pub fn connect(name: &str, expected_pid: u32) -> io::Result<Conn>
```

- `name` 必須以 `\\.\pipe\<PRODUCT_NAME>-` 開頭，後面剛好是 32 個小寫十六進位字元。不符合就回傳 `io::ErrorKind::InvalidInput`，不開啟任何東西。這個檢查讓命令列上的名稱無法指向其他路徑。
- 以 `CreateFileW` 開啟，存取權限是 `GENERIC_READ | GENERIC_WRITE`，共用模式 0，`OPEN_EXISTING`，旗標 `FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION`。`SECURITY_IDENTIFICATION` 讓管道的建立者只能辨識寫檔程式的身分，不能以寫檔程式的權限行事。
- 開啟之後呼叫 `GetNamedPipeServerProcessId`。失敗或不相等時關閉 handle，回傳 `io::ErrorKind::PermissionDenied` 的錯誤。
- 不重試。管道不存在時回傳開啟的錯誤。

### 連線

```rust
/// 一條已經核對過身分的連線。兩端用同一個型別。
pub struct Conn { /* 私有欄位 */ }

impl Conn {
    /// 送出一則訊息（用 msg::encode）。寫入到全部送出或失敗為止。
    pub fn send<T: Serialize>(&self, msg: &T) -> io::Result<()>
    /// 讀到至少一則訊息、對方關閉或出錯為止。對方關閉時回傳 Ok(空的 Vec)。
    pub fn recv<T: DeserializeOwned>(&mut self) -> io::Result<Vec<T>>
    /// 複製出一個只能送訊息的分身，讓另一條執行緒可以在 recv 等待時送出訊息。
    pub fn sender(&self) -> io::Result<Sender>
}

pub struct Sender { /* 私有欄位 */ }
impl Sender {
    pub fn send<T: Serialize>(&self, msg: &T) -> io::Result<()>
}
```

- `send` 與 `recv` 都用重疊 I/O，並以各自的事件等待完成，這樣同一個 handle 才能在兩條執行緒同時讀寫。`Sender` 以 `DuplicateHandle` 複製 handle，有自己的事件。
- `recv` 一次最多讀 4 KiB，交給 `LineReader`。`MsgError` 轉成 `io::ErrorKind::InvalidData` 的錯誤。`ERROR_BROKEN_PIPE` 和讀到 0 bytes 都視為對方關閉。對方關閉時若 `LineReader` 裡還有不成行的資料，回傳 `InvalidData`。
- `Conn` 與 `Sender` 在 `Drop` 時關閉自己的 handle 和事件。`Conn` 是安裝畫面那一端時，關閉前先呼叫 `FlushFileBuffers` 和 `DisconnectNamedPipe`，忽略兩者的錯誤。
- 所有 `unsafe` 都要有 `// SAFETY:` 注釋。重疊 I/O 的 `OVERLAPPED` 結構和緩衝區，在 I/O 完成或取消完成之前都不能被移動或釋放，注釋要寫出這一點是怎麼保證的。

## 3. 測試（`elevated/tests.rs`）

測試在同一個行程裡用兩條執行緒扮演兩端，所以兩端的 pid 都是 `std::process::id()`。

### 訊息

- `每一種訊息都轉得出也讀得回`：`ToUi` 的每一個變體、`Finished` 的每一個變體、`ToWorker::Cancel`，經 `encode` 再 `LineReader::push`，得到相同的值。
- `encode_的結果只有一行`：上一個測試的每一則，結果以 `\n` 結尾，而且只含一個 `\n`。
- `半行等下一次`：把一則訊息拆成兩半分兩次 `push`，第一次回傳空的，第二次回傳那一則。
- `一次收到多行`：三則訊息接在一起一次 `push`，依序回傳三則。
- `壞掉的行是錯誤`：空行、`\r\n` 結尾、不是 JSON、不認得的 `msg`、不認得的 `kind`、非 UTF-8 的位元組，各自回傳 `Bad`。
- `太長是錯誤`：一行 `MAX_LINE + 1` bytes 回傳 `TooLong`。沒有 `\n` 的資料累積超過 `MAX_LINE` 也回傳 `TooLong`。剛好 `MAX_LINE` bytes 的一行，若內容是合法的訊息則讀得出來。這一項可以用 `Finished::Incomplete` 塞長字串湊出長度。
- `encode_太長是錯誤`：`encode` 一則超過 `MAX_LINE` 的訊息回傳錯誤。

### 管道

- `兩端互傳訊息`：一條執行緒 `PipeServer::create()` 後 `accept(std::process::id(), 5 秒, &|| false)`，另一條執行緒 `connect(name, std::process::id())`。寫檔程式端送 `Foreground`、三則 `Progress`、一則 `Finished`，安裝畫面端依序收到。安裝畫面端再送 `Cancel`，寫檔程式端收到。
- `一端在等的時候另一條執行緒可以送`：寫檔程式端一條執行緒在 `recv` 等待，另一條執行緒用 `sender()` 送出 `Progress`，安裝畫面端收到。之後安裝畫面端送 `Cancel`，等待中的 `recv` 收到。
- `對方關閉時_recv_回傳空的`：寫檔程式端送完一則後 drop，安裝畫面端先收到那一則，下一次 `recv` 回傳 `Ok(空的)`。
- `pid_不符_accept_拒絕`：`accept` 的 `expected_pid` 給 `std::process::id() + 1`，另一端連上後 `accept` 回傳 `PermissionDenied`。
- `pid_不符_connect_拒絕`：`connect` 的 `expected_pid` 給 `std::process::id() + 1`，回傳 `PermissionDenied`。這時 `accept` 那一端會連上，讓它在測試結束時被 drop 即可。
- `名稱不對_connect_不開啟`：`connect` 的名稱給 `\\.\pipe\other`、`\\.\pipe\Dew-` 加 31 個字元、加 33 個字元、含大寫字元、`C:\x`，都回傳 `InvalidInput`。名稱的前綴用 `PRODUCT_NAME` 組，不要寫死 `Dew`。
- `同名管道已經存在時_create_不會共用`：先 `create()` 一個，再用同一個名稱以 `FILE_FLAG_FIRST_PIPE_INSTANCE` 呼叫 `CreateNamedPipeW` 一次，確認失敗。若 `create()` 無法指定名稱，就在 `pipe.rs` 加一個 `#[cfg(test)] fn create_named(name: &str)`，`create()` 內部也用它。
- `等太久_accept_逾時`：沒有人連線，`accept` 的 `timeout` 給 200 ms，回傳 `TimedOut`，耗時在 200 ms 到 2 秒之間。
- `give_up_讓_accept_停下來`：`give_up` 在呼叫 3 次之後回傳 true，`accept` 回傳 `Interrupted`。

## 4. `CONTEXT.md`

在「寫檔程式」那一列之後新增一列：

| **具名管道 (Named Pipe)** | 安裝畫面與寫檔程式之間的連線。安裝畫面建立它，名稱是隨機的。兩端連上後都會核對對方的 pid。寫檔程式送出進度與結果，安裝畫面只能送出取消。見 ADR-0015 | 提議中 |

## 做完長什麼樣子

- 三個自動檢查都通過。
- 上面列出的新測試都存在，名稱可以略有不同，但要在回報中對照列出。
- `elevated` 模組沒有啟動任何行程，也沒有呼叫安裝核心。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
```

## 不要做的事

- 不要啟動任何行程，不要呼叫 `ShellExecuteExW`，不要觸發權限確認視窗。
- 不要改 `main.rs`、安裝畫面和安裝核心。
- 不要為了方便讓 `ToWorker` 帶任何資料。
- 不要自己設定管道的安全性描述元。若認為預設值不夠，停下來回報。

## 審查時會特別檢查的地方

- `FILE_FLAG_FIRST_PIPE_INSTANCE`、`PIPE_REJECT_REMOTE_CLIENTS`、`SECURITY_IDENTIFICATION` 三個旗標都有設定。
- 兩端的 pid 核對都在送出或接收任何訊息之前完成，核對失敗時不會留下可用的連線。
- `connect` 的名稱檢查在開啟任何東西之前完成。
- 重疊 I/O 的結構和緩衝區在 I/O 完成之前不會被釋放，逾時與取消的路徑也一樣。
- `LineReader` 不會因為對方一直送不換行的資料而無限制地使用記憶體。

## 回報時要逐項列出

- 單子沒有寫到、需要自行判斷的每一個地方，以及做了什麼決定。
- `Cargo.toml` 新增的 `features`。
- 新測試的實際名稱。
