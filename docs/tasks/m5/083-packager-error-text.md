# 083：打包工具對每一種錯誤各顯示一句畫面用的文字

- 狀態：完成（commit 見 git log 中「任務單 083」）
- 危險區：否
- 建議模型：DeepSeek
- 審查：Opus
- 依賴：081
- 相關：M5 第三項（找不合理的設計）的第 1 點、CLAUDE.md「畫面上的文字」

## 要做什麼

打包工具在兩個地方把打包核心的錯誤直接顯示在畫面上。

- `crates/packager/src/window.rs` 的 `load` 掃描來源資料夾或讀設定檔失敗時，以 `e.to_string()` 取得文字，顯示在空白頁的紅字。
- `crates/packager/src/make.rs` 的 `run` 製作失敗時，以 `friendly(&e)` 取得文字，顯示在「無法製作安裝檔」頁的說明。`friendly` 目前只改寫了 `OutputInsideSource`，其他錯誤照 `Display` 的文字顯示。

`BuildError` 與 `ConfigError` 的 `Display` 是寫給命令列 `dew-builder` 的，例如「從主程式挖圖示失敗：…」「讀 link 失敗：是資料夾或檔案連結（symlink／junction），不支援」，而且後面會接上系統錯誤的原文和錯誤代碼。本張單讓打包工具對每一種錯誤各顯示一句符合畫面文字規則的句子。命令列的文字一個字都不改。

### 1. `BuildError` 新增 `Link`

`crates/builder/src/error.rs` 的 `BuildError` 在 `ReadSource` 後面新增一個變體：

```rust
/// 來源資料夾裡有資料夾或檔案連結（符號連結或交接點），不打包。`path` 是相對來源資料夾、以 `/` 分隔的路徑。
Link { path: String },
```

`Display` 的文字必須與現在命令列看到的完全一樣：

```rust
Self::Link { path } => write!(f, "讀 {path} 失敗：是資料夾或檔案連結（symlink／junction），不支援"),
```

`crates/builder/src/scan.rs` 的 `scan` 遇到 `ty.is_symlink()` 時，改成回傳 `BuildError::Link { path: rel_path(source, &path) }`，不再用 `read_err` 包一個 `io::Error::other`。其他錯誤照舊回傳 `ReadSource`。

### 2. `make.rs` 的畫面文字

`crates/packager/src/make.rs` 新增兩個函式，並改寫 `friendly`。三個函式都是 `pub`。

```rust
/// 系統錯誤在畫面上的原因。認得的種類回傳一句話（以「。」結尾），其他回傳空字串。
pub fn io_reason(e: &std::io::Error) -> &'static str

/// 給畫面看的製作錯誤。命令列的文字見 `BuildError` 的 `Display`，這裡不影響它。
pub fn friendly(e: &builder::BuildError) -> String

/// 給畫面看的設定檔錯誤。命令列的文字見 `ConfigError` 的 `Display`，這裡不影響它。
pub fn friendly_config(e: &builder::ConfigError) -> String
```

`io_reason` 依照下表判斷，由上往下比對，第一個符合的就回傳。

| 條件 | 回傳 |
|---|---|
| `e.raw_os_error()` 是 `Some(32)` 或 `Some(33)`（檔案共用衝突、鎖定衝突） | `檔案正由其他程式使用中。` |
| `e.raw_os_error()` 是 `Some(112)`，或 `e.kind()` 是 `ErrorKind::StorageFull` | `磁碟空間不足。` |
| `e.kind()` 是 `ErrorKind::PermissionDenied` | `沒有存取權限。` |
| `e.kind()` 是 `ErrorKind::NotFound` | `找不到此檔案或資料夾。` |
| 其他 | 空字串 |

`friendly` 每一種變體的文字如下。表中的「原因」是 `io_reason(source)` 的結果，直接接在句子後面，中間不加空白。「最後一段」是既有的 `last_part(path)`。

| 變體 | 畫面文字 |
|---|---|
| `OutputInsideSource { source, .. }` | `安裝檔不能儲存在來源資料夾「{最後一段(source)}」中。請選擇其他位置。` |
| `ReadSource { path, source }` | `無法讀取來源資料夾中的「{path}」。{原因}` |
| `Link { path }` | `來源資料夾中的「{path}」是符號連結或目錄連接，無法打包。請改用實際的檔案或資料夾。` |
| `ReadIcon { path, source }` | `無法讀取圖示「{最後一段(path)}」。{原因}` |
| `ExtractIcon(_)` | `無法從主程式取得圖示。` |
| `RoundIcon(_)` | `無法讀取圖示。檔案可能不是有效的 PNG 圖片。` |
| `StampResources(_)` | `無法寫入安裝檔的圖示和版本資訊。` |
| `ReadStub { .. }` | `無法讀取「stub.exe」。請確認此檔案和「{PRODUCT_NAME}.exe」在同一個資料夾中。` |
| `TooLarge` | `來源資料夾中的檔案總大小過大。` |
| `Manifest(_)` | `打包設定不正確。` |
| `WriteOutput { path, source }` | `無法儲存安裝檔「{最後一段(path)}」。{原因}` |
| `Payload(payload::PayloadError::Io(e))` | `無法寫入安裝檔的內容。{io_reason(e)}` |
| `Payload(_)`（其他） | `無法寫入安裝檔的內容。` |

`friendly_config` 每一種變體的文字如下。

| 變體 | 畫面文字 |
|---|---|
| `Read { path, source }` | `無法讀取設定檔「{最後一段(path)}」。{原因}` |
| `Write { path, source }` | `無法儲存設定檔「{最後一段(path)}」。{原因}` |
| `Parse { path, .. }` | `無法辨識設定檔「{最後一段(path)}」的內容。` |
| `NewerFormat(_)` | `此設定檔由較新版本的 {PRODUCT_NAME} 建立。請更新 {PRODUCT_NAME} 後再開啟。` |
| `BadFormat(_)` | `設定檔的格式版本不正確。` |
| `BadId(_)` | `設定檔中的可讀 ID 不正確。` |
| `BadFolderName(_)` | `設定檔中的安裝資料夾名稱不正確。` |
| `BadConflictFolderName(_)` | `設定檔中的備用資料夾名稱不正確。` |
| `BadPath { path, source }` | `無法使用路徑「{最後一段(path)}」。{原因}` |

- `PRODUCT_NAME` 從 `ui::product::PRODUCT_NAME` 取得，不要寫死 `Dew`。packager 已經依賴 `ui` crate。如果 `ui::product` 不是 `pub`，停下來回報。
- `friendly` 與 `friendly_config` 的 `match` 不可以有 `_ =>` 或 `other =>` 這種一網打盡的分支，`Payload` 裡面除外。以後新增變體時，編譯器才會要求補上文字。
- 原因是空字串時，句子結尾就是前一句的「。」，不會多出空白或標點。

### 3. 呼叫的地方

- `make.rs` 的 `run`：`cfg.to_plan(version).map_err(|e| e.to_string())` 改成 `.map_err(|e| friendly_config(&e))`。`builder::build(...).map_err(|e| friendly(&e))` 不變。
- `make.rs` 的 `run` 存設定檔失敗時，`format!("無法儲存設定檔：{e}")` 改成 `friendly_config(&e)`。先確認 `cfg.save` 回傳的錯誤型別是 `ConfigError`。如果不是，停下來回報。
- `window.rs` 的 `load`：兩個 `builder::scan(...).map_err(|e| e.to_string())` 改成 `.map_err(|e| make::friendly(&e))`。`builder::BuildConfig::load(&p).map_err(|e| e.to_string())` 改成 `.map_err(|e| make::friendly_config(&e))`。

### 4. 測試

`make.rs` 既有的測試 `長路徑只留資料夾名` 改成新的文字：`安裝檔不能儲存在來源資料夾「haze-0.2.0」中。請選擇其他位置。`。

`crates/packager/src/view.rs` 的測試 `太長的訊息截成三行並加刪節號_短的不動` 裡的 `short` 改成 `安裝檔不能儲存在來源資料夾「x」中。`。

`crates/builder/src/scan/tests.rs` 的 `scan_reports_junction`，以及 `crates/builder/src/tests.rs` 的 `來源裡有交接點就不打包`、`來源裡有指向上層的交接點也會停止`，把 `BuildError::ReadSource { path, .. }` 改成 `BuildError::Link { path }`，比對的路徑不變。

`make.rs` 的測試模組新增下列測試：

| 測試名稱 | 輸入 | 預期 |
|---|---|---|
| `系統錯誤的原因` | `io::Error::from_raw_os_error(32)`、`from_raw_os_error(33)`、`from_raw_os_error(112)`、`io::Error::from(ErrorKind::PermissionDenied)`、`io::Error::from(ErrorKind::NotFound)`、`io::Error::other("x")` | 依序為表中的四句話（32 和 33 同一句），最後一個是空字串 |
| `每種製作錯誤都有畫面文字` | `BuildError` 的每一種變體各建一個，路徑用 `C:\\a\\b\\icon.png` 這類假的路徑，`ReadSource` 的 `path` 用 `sub/a.dll`，系統錯誤用 `ErrorKind::PermissionDenied` | 每一個都等於表中的文字。`ReadIcon` 與 `WriteOutput` 只顯示最後一段 |
| `每種設定檔錯誤都有畫面文字` | `ConfigError` 的每一種變體各建一個 | 每一個都等於表中的文字 |
| `畫面文字不含命令列用語` | 上面兩個測試建的全部錯誤 | `friendly` 與 `friendly_config` 的結果都不含 `失敗`、`symlink`、`junction`、`你`、`(os error` 這幾個字串 |
| `原因空白時不多出空白` | `ReadSource { path: "a.dll", source: io::Error::other("x") }` | 結果等於 `無法讀取來源資料夾中的「a.dll」。` |

`crates/builder/src/error.rs` 沒有測試模組的話，不必新增。命令列的文字由既有的 `crates/builder/tests/` 整合測試把關，那些測試不可以修改。

## 要改的檔案（不在這裡的不要碰）

- `crates/builder/src/error.rs`
- `crates/builder/src/scan.rs`
- `crates/builder/src/scan/tests.rs`
- `crates/builder/src/tests.rs`
- `crates/packager/src/make.rs`
- `crates/packager/src/window.rs`
- `crates/packager/src/view.rs`（只改上面說的那一個測試字串）
- `docs/tasks/m5/083-packager-error-text.md`、`docs/tasks/README.md`（狀態）

## 做完長什麼樣子

- `rg "e.to_string\(\)" crates/packager/src/window.rs` 在 `load` 裡沒有結果。
- `friendly` 與 `friendly_config` 沒有一網打盡的分支（`Payload` 裡面除外）。
- `BuildError::Link` 的 `Display` 與原本命令列的文字一字不差。
- `crates/builder/tests/` 沒有被修改，而且全部通過。
- 四個自動檢查都通過。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
```

## 不要做的事

- 不要改 `BuildError`、`ConfigError` 既有變體的 `Display` 文字。
- 不要改 `crates/builder/src/bin/dew-builder.rs`。
- 不要改畫面版面、字型或「無法製作安裝檔」這個標題。
- 不要改 083 以外的畫面文字。其他文字由 085 處理。
- 單子沒有寫到、需要自行判斷的地方，在回報中逐項列出，不要默默決定。

### 審查

- Opus 看過 diff，並自己重跑四個自動檢查，全部通過。packager 的測試從 75 個增加到 80 個。
- 實作的模型為 `crates/packager/Cargo.toml` 加上對 `payload` 的依賴，並同步更新 `Cargo.lock`。單子的表要求直接比對 `payload::PayloadError::Io`，所以這個依賴是必要的。單子漏列這兩個檔案。
- 既有測試 `輸出在來源裡面會失敗` 原本檢查訊息含「裡面」，新文字沒有這兩個字，所以改成檢查「來源資料夾「src」中」。單子沒有點名這個測試。
- `window.rs` 的 `request_preview` 裡還有一個 `e.to_string()`。它是圖示預覽的錯誤，畫面只顯示「圖示讀不了」，不顯示錯誤內容，所以不在本張單的範圍內。
