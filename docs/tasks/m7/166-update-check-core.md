# 166：檢查更新的查詢和設定

- 狀態：完成（commit `feat(packager): 新增檢查更新的查詢和設定`）
- 危險區：否。不下載檔案，也不執行任何程式
- 建議模型：DeepSeek
- 審查：Opus 逐行審查
- 依賴：165
- 相關：路線圖「檢查 Dew 的更新」、實驗 20、[Issue 6](https://github.com/lx-kvn/Dew/issues/6)

## 要做什麼

新增查詢 GitHub 發布清單的模組，並在打包工具的設定檔加入兩個欄位。這張單不修改畫面，程式也還不會連線。畫面在 167。

## 要改的檔案

- 新增 `crates/packager/src/update.rs`，並在 `main.rs` 宣告模組
- `crates/packager/src/settings.rs`
- `crates/packager/Cargo.toml`，只在 `windows` 的 features 加上 `Win32_Networking_WinHttp`
- `crates/packager/build.rs`，加上 WinHTTP 的延遲載入

連線的程式只能放在 `packager`。不要修改 `stub`、`payload`、`ui` 和 `builder`，不要新增相依套件。這張單還沒有使用的函式會產生 `dead_code` 警告，可以在 `mod update;` 上方加 `#[allow(dead_code)]`，並以注釋說明任務單 167 會移除它。`settings.rs` 的新函式使用相同的方式處理。

## 1. `build.rs`

目標是 MSVC 時輸出下列兩行。旁邊以注釋說明，WinHTTP 會再載入其他系統 DLL，所以要等到 `main` 限制載入位置之後才載入。

```
cargo:rustc-link-arg-bins=/DELAYLOAD:winhttp.dll
cargo:rustc-link-arg-bins=delayimp.lib
```

## 2. `update.rs`

```rust
/// 檢查的結果。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Checked {
    /// 目前的版本已經是最新，或比發布的版本更新。
    Latest,
    /// 可以下載的新版本，內容不含開頭的 `v`。
    Newer(String),
}

/// 檢查失敗的原因。畫面不顯示細節，只用於測試和除錯。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckError {
    /// 無法連線、逾時或傳輸中斷，內容是 Windows 的錯誤代碼。
    Network(u32),
    /// 200 以外的狀態。
    Status(u32),
    TooLarge,
    /// 超過整體的時間限制。
    TimedOut,
    /// 內容不是預期的格式，或清單中沒有可以使用的版本。
    BadResponse,
}

/// 查詢 GitHub，會等到有結果為止，最多約 12 秒。必須在背景執行緒呼叫。
pub fn check(current: &str) -> Result<Checked, CheckError>;

/// 從回應中選出最新的版本，再和 `current` 比較。不連線。
fn pick(body: &[u8], current: &str) -> Result<Checked, CheckError>;

/// 標籤是 `v` 加上版本時傳回版本。
fn version_of(tag: &str) -> Option<&str>;

/// 下載頁的網址。`version` 不符合 `version_of` 的格式時是 `None`。
pub fn download_url(version: &str) -> Option<String>;
```

### 連線

- 常數：主機 `api.github.com`、連接埠 443、路徑 `/repos/lx-kvn/Dew/releases?per_page=30`、回應上限 1 MB、每一個步驟的限制 5 秒、整體的限制 10 秒。
- 做法照實驗 20 的 `experiments/20-update-check/src/main.rs` 的 `get`，包含以 `Drop` 關閉 handle、停用轉址、cookie 和帳號，以及先呼叫 `WinHttpQueryDataAvailable` 再讀取。不包含指定 Proxy 的部分，一律使用 `WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY`。
- User-Agent 是 `Dew/` 加上 `env!("CARGO_PKG_VERSION")`，產品名稱取自 `ui::product::PRODUCT_NAME`。標頭只加上 `Accept: application/vnd.github+json`。不可以傳送其他資料。
- 狀態不是 200 時傳回 `Status`，不讀取內容。
- `check` 另外開一條執行緒執行連線，以 `recv_timeout` 等待 12 秒，超過時傳回 `TimedOut`。這是因為對方每次只傳少量標頭時，整體的時間限制不會生效。無法建立執行緒時傳回 `Network(0)`。
- 把主機、連接埠、路徑、是否加密和時間限制放進私有的結構，讓測試可以連線到本機的伺服器。正式的程式只使用常數，沒有任何參數或環境變數可以改變主機。
- 每一個 `unsafe` 區塊上方寫 `// SAFETY:`。

### 選出版本

- 以 `serde_json` 解析，最外層必須是陣列，否則是 `BadResponse`。
- 每一個項目依照下列規則處理，不符合的項目只略過那一筆：`draft` 是 `true` 時略過，`tag_name` 不是字串或不符合 `version_of` 時略過。包含 `prerelease` 是 `true` 的項目。
- 以 `payload` 的 `version::compare` 選出最新的版本，不依賴清單的順序。比較結果是 `Unknown` 時略過後面的那一筆。
- 沒有可以使用的項目時是 `BadResponse`。
- 最新的版本和 `current` 比較，結果是 `Newer` 時傳回 `Checked::Newer`，其他結果都是 `Latest`。
- 只使用 `draft` 和 `tag_name` 兩個欄位。不可以使用回應中的網址和文字。
- `version_of` 只接受 `v主版本.次版本.修訂`，三個部分都是 1 到 6 位的 ASCII 數字，後面可以有 `-` 加上 1 到 20 個 ASCII 英數字或 `.`。其他內容都是 `None`。
- `download_url` 的結果是 `https://github.com/lx-kvn/Dew/releases/tag/v` 加上版本。

## 3. `settings.rs`

`Settings` 新增欄位：

```rust
/// 開啟視窗時自動檢查更新，預設關閉。
pub auto_update: bool,
/// 上次自動檢查的時間，1970-01-01T00:00:00Z 起算的秒數。
pub last_update_check: Option<u64>,
```

- JSON 的鍵是 `auto_update` 和 `last_update_check`。格式版本維持 1。
- 讀取時，`auto_update` 不是布林值就當成 `false`，`last_update_check` 不是非負整數就當成 `None`。其他欄位照常讀取。
- `last_update_check` 是 `None` 時不寫入這個鍵。`auto_update` 一律寫入。

```rust
/// 現在要不要自動檢查。`now` 的單位和 `last_update_check` 相同。
pub fn update_check_due(&self, now: u64) -> bool;
```

`auto_update` 是 `false` 時傳回 `false`。沒有上次的時間、上次的時間晚於 `now`，或已經過了 86400 秒以上時傳回 `true`。

## 測試

`update.rs`：

- `version_of`：`v0.2.0`、`v10.20.30`、`v0.2.0-beta.1` 可以使用。`0.2.0`、`v0.2`、`v0.2.0.1`、`v0.2.0-`、`v0.2.0/../x`、`v0.2.0 `、`v0.2.0-a_b`、`V0.2.0`、`v1234567.0.0`、全形數字和空字串都不可以使用。
- `pick`：順序打亂時仍然選出最新的版本，pre-release 也算，草稿不算，不符合格式的標籤略過，`0.10.0` 比 `0.9.0` 新。目前的版本相同或較新時是 `Latest`。空的陣列、物件、不完整的 JSON 和全部都不能使用時是 `BadResponse`。
- `download_url`：正常的版本和 `../x`。
- 連線：以 `TcpListener` 在 `127.0.0.1` 開啟伺服器，不加密，不連線到網際網路。包含 200 和有效的內容、404、302 而且沒有連線到轉址的目標、超過 1 MB、傳到一半中斷後由 `pick` 傳回 `BadResponse`、連線之後不回應、每 100 毫秒傳一個位元組而超過整體限制。後兩項把時間限制設成 1 秒以內，讓測試在幾秒內結束。每一個測試都要確認伺服器收到的要求中，User-Agent 是 `Dew/<版本>`，而且沒有 `Cookie` 和 `Authorization`。這項檢查放在共用的函式。

`settings.rs`：

- 沒有新欄位的舊檔案讀成預設值，而且語言和最近使用的清單仍然正確。
- 兩個欄位可以寫入再讀回。
- 型別不正確時只有那個欄位使用預設值。
- `update_check_due`：關閉、沒有上次的時間、86399 秒、86400 秒、上次的時間在未來。

## 要跑的指令

- `cargo fmt --check`
- `cargo clippy --all-targets --locked -- -D warnings`
- `cargo test --locked -p packager`

`Cargo.lock` 不應該改變。`--locked` 失敗時停下來回報。

## 不要做的事

- 不要 commit，不要修改 `docs/`。
- 不要在測試中連線到 GitHub。
- 單子沒有寫到而需要自行判斷的地方，在回報中逐項列出。
