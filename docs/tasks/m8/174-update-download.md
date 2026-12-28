# 174：下載更新

- 狀態：完成（commit `feat(packager): 新增更新的下載`）
- 危險區：否。只寫入呼叫的人已經開啟的檔案，不建立路徑、不刪除檔案，也不執行任何程式
- 建議模型：DeepSeek，沒有回應時使用 Sonnet
- 審查：Opus 逐行審查，並確認網址、轉址和大小的限制
- 依賴：173
- 相關：ADR-0021 第 5、8 節、實驗 20、實驗 21、[Issue 6](https://github.com/lx-kvn/Dew/issues/6)

## 要做什麼

在 `packager` 新增下載更新的模組，並把 `update.rs` 的 WinHTTP 程式移到共用的模組。這張單不修改畫面，也還沒有其他程式呼叫下載的函式。更新資料夾由任務單 175 建立和刪除。

## 要改的檔案

- 新增 `crates/packager/src/update/http.rs`，放共用的連線程式
- 新增 `crates/packager/src/update/download.rs`
- `crates/packager/src/update.rs`，改為使用 `http.rs`
- `crates/packager/build.rs`，加上測試伺服器的連接埠

不要修改 `verify.rs` 的正式程式。需要取得已簽署的測試資料時使用 `crates/packager/testdata/update/`。不要新增相依套件。

## 1. 測試用的編譯設定

- 新增環境變數 `DEW_UPDATE_TEST_PORT`，內容是 1 到 65535 的十進位整數。
- `DEW_UPDATE_TEST_KEYS` 和 `DEW_UPDATE_TEST_PORT` 必須同時設定或同時沒有設定。只有一個時讓編譯失敗，並說明缺少哪一個。空字串視為沒有設定。
- 兩個都有時，除了現有的 `update_test`，再以 `cargo:rustc-env=DEW_UPDATE_TEST_PORT_VALUE=<連接埠>` 傳給程式。
- `update_test` 沒有設定時，程式碼不可以讀取這個值。發行版在執行時不讀取任何環境變數和參數來改變連線的目標。

## 2. `http.rs`

```rust
/// 連線的目標。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Host {
    pub name: String,
    pub port: u16,
    pub tls: bool,
}

/// 時間的限制。
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// 解析名稱、連線、傳送和每一次接收的限制。
    pub step: Duration,
    /// 整個要求的限制。
    pub total: Duration,
}

/// 回應的標頭。
pub struct Head {
    pub status: u32,
    /// `Location` 標頭。沒有時是 `None`。
    pub location: Option<String>,
    /// `Content-Length` 標頭。沒有或不是十進位整數時是 `None`。
    pub length: Option<u64>,
}

pub enum HttpError {
    /// Windows 的錯誤代碼。
    Network(u32),
    TimedOut,
    /// `sink` 或 `head` 要求停止。
    Stopped,
}

/// 送出 GET。先以標頭呼叫 `head`，傳回 `true` 時才讀取內容，並分段交給 `sink`。
/// `head` 傳回 `false` 時不讀取內容，並傳回 `Ok`。`sink` 傳回 `false` 時立即停止。
pub fn get(
    host: &Host,
    path: &str,
    accept: Option<&str>,
    limits: Limits,
    head: &mut dyn FnMut(&Head) -> bool,
    sink: &mut dyn FnMut(&[u8]) -> bool,
) -> Result<(), HttpError>;
```

- 從 `update.rs` 的 `fetch` 移動現有的程式，行為維持相同：停用轉址、cookie 和帳號，User-Agent 是 `Dew/<版本>`，先呼叫 `WinHttpQueryDataAvailable` 再讀取，每一次讀取之前檢查整體的時間。
- `update.rs` 的查詢改用這個函式，`CheckError` 和公開的函式不改變。現有的測試不可以修改或刪除，並且全部通過。
- `update_test` 有設定時，查詢發布清單的目標改為 `http://127.0.0.1:<連接埠>`，路徑不變。
- 標頭的長度不固定，讀取 `Location` 時先取得需要的大小。超過 8 KiB 時視為沒有這個標頭。

## 3. `download.rs`

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadError {
    /// 無法連線、逾時或傳輸中斷。
    Network(u32),
    /// 200 和轉址以外的狀態。
    Status(u32),
    /// 轉址到不允許的位置，或轉址太多次。
    Redirect,
    /// 內容比限制大，或安裝檔的 `Content-Length` 和 `update.json` 不同。
    Size,
    TimedOut,
    Cancelled,
    /// 無法寫入檔案。
    Disk,
    /// 找不到簽章，或簽章和內容沒有通過驗證。
    Verify(VerifyError),
}

/// 下載 `update.json` 和簽章，並驗證。傳回驗證的結果和兩個檔案的原始內容。
pub fn manifest(
    version: &str,
    current: &str,
    cancel: &AtomicBool,
) -> Result<Manifest, DownloadError>;

pub struct Manifest {
    pub update: Update,
    pub json: Vec<u8>,
    pub sig: Vec<u8>,
}

/// 把安裝檔寫入 `file`，然後驗證大小和 SHA-256。`progress` 收到已經寫入的位元組數。
pub fn setup(
    update: &Update,
    file: &mut File,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64),
) -> Result<(), DownloadError>;
```

正式的函式只使用固定的來源。測試透過私有的結構指定主機、時間限制、公鑰和允許的轉址，寫法和 `update.rs` 的 `Target` 相同。

### 網址

- 第一個要求的主機是 `github.com`，連接埠 443，使用 TLS，路徑是 `/lx-kvn/Dew/releases/download/v<版本>/<檔名>`。
- `version` 不符合 `version_of` 對 `v<version>` 的規則時，傳回 `Verify(VerifyError::Version)`，不連線。
- 檔名只能是 `update.json`、`update.json.sig` 和 `Update::file`。
- `update_test` 有設定時，主機是 `127.0.0.1`，不使用 TLS，連接埠是編譯時的值，而且允許轉址到相同的主機和連接埠。

### 轉址

- 301、302、303、307 和 308 視為轉址。最多跟隨 3 次，第 4 次傳回 `Redirect`。沒有 `Location` 時也是 `Redirect`。
- 轉址的網址要符合下列全部條件，否則傳回 `Redirect`：
  - 開頭是 `https://`，比對時不分大小寫。不接受相對網址。
  - 主機轉成小寫之後以 `.githubusercontent.com` 結尾，前面至少有一個字元。主機只能有 ASCII 英數字、`-` 和 `.`，而且沒有空的標籤。
  - 沒有連接埠和帳號，也就是主機的部分不包含 `:` 和 `@`。
  - 整個網址是可以顯示的 ASCII 字元，不包含空格、控制字元、`\` 和 `#`，長度在 8192 個字元以內。
  - 主機後面以 `/` 開始路徑。沒有路徑時傳回 `Redirect`。
- 查詢字串要保留，因為 GitHub 使用它驗證下載的權限。任何錯誤和除錯資訊都不可以包含轉址的網址。

### 限制

| 項目 | `update.json` | `update.json.sig` | 安裝檔 |
|---|---|---|---|
| 大小 | 4096 | 256 | `Update::size` |
| 每一個步驟 | 10 秒 | 10 秒 | 20 秒 |
| 整體 | 20 秒 | 20 秒 | 30 分鐘 |

- 整體的限制包含全部的轉址，每一次要求只能使用剩下的時間。
- `Content-Length` 超過限制時立即停止，傳回 `Size`。沒有 `Content-Length` 時，收到的內容超過限制就停止。
- 安裝檔的 `Content-Length` 存在而且不等於 `Update::size` 時傳回 `Size`。收到的內容比較少時，由最後的驗證傳回 `Verify(VerifyError::File)`。
- `update.json` 或 `update.json.sig` 的狀態是 404 時，傳回 `Verify(VerifyError::Signature)`，因為這個版本沒有可以確認的簽章。安裝檔的 404 是 `Status(404)`。

### 順序和取消

- `manifest` 先下載 `update.json.sig`，再下載 `update.json`，最後呼叫 `verify::manifest`。
- `setup` 先把檔案的長度設成 0，並移到開頭。寫完之後呼叫 `sync_all`，再呼叫 `verify::setup`。
- 每一次要求之前、收到標頭之後和每一段資料之後檢查 `cancel`。已經取消時傳回 `Cancelled`。同時符合取消和其他錯誤時，傳回 `Cancelled`。
- `progress` 只在寫入成功之後呼叫，數字只會增加。
- 任何失敗都不刪除檔案，由呼叫的人處理。

## 4. 測試

全部使用 `127.0.0.1` 的伺服器，不連線到網際網路。`update.rs` 測試中的伺服器如果需要共用，可以移到只在測試時編譯的模組，但是測試的內容不變。

- 完整的下載：伺服器先傳回 302，再傳回內容。`manifest` 使用 `testdata/update/keys.txt` 的公鑰通過，`setup` 寫入的內容正確，`progress` 最後的數字等於大小。
- 要求的路徑剛好是預期的三個，而且沒有 `Cookie` 和 `Authorization`。
- 轉址的網址規則以純函式測試。通過的例子是 `https://release-assets.githubusercontent.com/a/b?x=1&y=%2F` 和主機有大寫的版本。不通過的例子是 `http://`、`https://githubusercontent.com/a`、`https://evilgithubusercontent.com/a`、`https://a.githubusercontent.com.evil.test/a`、`https://a.githubusercontent.com@evil.test/a`、`https://a.githubusercontent.com:8443/a`、`https://evil.test/a.githubusercontent.com/`、`https://a..githubusercontent.com/a`、`https://.githubusercontent.com/a`、`//a.githubusercontent.com/a`、`/a`、包含空格、換行、`\`、`#` 和非 ASCII 字元，以及太長的網址。
- 轉址到不允許的主機時傳回 `Redirect`，而且沒有連線到那個主機。以另一個本機伺服器確認。
- 轉址 3 次之後成功，轉址 4 次傳回 `Redirect`，沒有 `Location` 傳回 `Redirect`。
- 簽章 404、`update.json` 404、安裝檔 404 和 500。
- 簽章和 `update.json` 的大小剛好等於限制時不傳回 `Size`，多一個位元組時傳回 `Size`。有 `Content-Length` 和沒有 `Content-Length` 各測試一次。
- 安裝檔：`Content-Length` 不同、內容比較多、傳到一半中斷、內容相同大小但是改變一個位元組。
- 簽章不符合時，`manifest` 傳回 `Verify(VerifyError::Signature)`，伺服器沒有收到安裝檔的要求。
- 開始之前已經取消時沒有連線。下載到一半取消時在 2 秒內傳回 `Cancelled`。
- 對方每次只傳少量資料而超過整體的限制時傳回 `TimedOut`。轉址用掉的時間也計算在內。時間限制設成 1 秒以內。
- 以唯讀方式開啟的檔案傳回 `Disk`。
- 不正確的版本不連線。

所有網路的測試合計要在 20 秒內完成。

## 要跑的指令

- `cargo fmt --check`
- `cargo clippy --all-targets --locked -- -D warnings`
- `cargo test --locked -p packager`
- 設定 `DEW_UPDATE_TEST_KEYS`（`testdata/update/keys.txt` 的完整路徑）和 `DEW_UPDATE_TEST_PORT`（例如 `18080`）之後，再執行一次 clippy 和 `cargo test --locked -p packager`
- 只設定其中一個變數時，確認 `cargo check --locked -p packager` 失敗

## 不要做的事

- 不要 commit，不要修改 `docs/`。
- 不要在執行時讀取環境變數，也不要新增命令列參數。
- 不要使用 WinHTTP 的自動轉址。
- 單子沒有寫到、需要自行判斷的地方，在回報中逐項列出。

## 審查結果

- 由 DeepSeek 實作，Opus 逐行審查。審查的修正交給 DeepSeek 之後沒有回應，所以改由 Sonnet 完成。
- 剩餘時間小於 1 毫秒時，換算的結果是 0，而 WinHTTP 的 0 代表沒有時間限制。換算的結果現在最小是 1。
- 成功下載的測試原本只在設定測試公鑰時編譯，簽章不符合的測試在沒有公鑰時一定通過。兩者現在都直接讀取測試的公鑰清單。為此把 `verify.rs` 的 `parse_keys` 改成 `pub(super)`。
- 伺服器停止傳送資料時，取消要等到這一次接收逾時才會生效，安裝檔最多 20 秒。畫面不可以等待下載的執行緒結束。
- 還沒有以 `packager` 的程式從 GitHub 實際下載。實驗 21 已經確認相同的轉址流程，完整的流程在更新功能完成時測試。
