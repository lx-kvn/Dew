# 198：打包工具在背景畫出安裝畫面的預覽

- 狀態：完成，commit 是「feat(packager): 在背景畫出安裝畫面的預覽」
- 危險區：否
- 建議模型：DeepSeek。免費額度已經用完，由 Sonnet 完成
- 審查：Opus
- 依賴：197
- 相關：ADR-0023、[Issue 7](https://github.com/lx-kvn/Dew/issues/7)

## 要做什麼

打包工具需要顯示安裝畫面的預覽。這張單製作產生預覽圖的部分，不改變任何畫面。欄位、子頁和縮圖由任務單 199 製作。

`stub` 套件已經有程式庫，`stub::ui::Shooter` 可以在不開啟視窗的情況下畫出安裝畫面。打包工具直接相依 `stub` 的程式庫，並使用同一份畫法，所以預覽和安裝檔的畫面相同。繪圖的程式不搬到 `ui`。

## 要改的檔案

- `crates/stub/src/ui/shots.rs`，以及 `crates/stub/src/ui/mod.rs` 的 `pub use`
- `crates/packager/Cargo.toml`，新增 `stub = { path = "../stub" }`
- `crates/packager/src/stage.rs`（新增）和 `crates/packager/src/main.rs` 的 `mod stage;`
- `Cargo.lock`，只能因為上面的相依而改變

其他檔案不要修改。需要修改時停下來回報。

## 1. 空殼的程式庫（`shots.rs`）

```rust
/// 畫好的一格。像素是預乘透明度的 BGRA，每一列的長度是 `width * 4`，沒有補齊的位元組。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shot {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl Shooter {
    /// 改變放大倍率。
    pub fn set_scale(&mut self, scale: f32);
    /// 畫一格並傳回像素。`dark` 是系統的深淺色。
    pub fn render(&self, screen: &Screen, scene: &Scene, dark: bool) -> Result<Shot>;
}
```

- `shoot` 現在的內容拆成私有函式 `paint(&self, screen, scene, dark) -> Result<IWICBitmap>`，`shoot` 和 `render` 都呼叫它。`shoot` 的輸出不可以改變。
- `render` 以 `IWICBitmap::CopyPixels` 取出像素。緩衝區的長度以實際的 `GetSize` 計算。
- `canvas` 算出的寬或高是 0 時，傳回錯誤 `E_INVALIDARG`，不可以建立大小是 0 的點陣圖。
- `mod.rs` 重新公開 `Shot`。

## 2. 打包工具（`stage.rs`）

```rust
/// 預覽需要的資料。圖片以路徑表示，由背景執行緒讀取。
#[derive(Clone, Debug, PartialEq)]
pub struct StageReq {
    /// 要求的編號。結果附上相同的編號。
    pub gen_id: u64,
    pub lang: Lang,
    pub dark: bool,
    pub name: String,
    pub version: String,
    pub install_path: String,
    /// App 圖示的 PNG。`None` 時使用 Windows 一般的程式圖示。
    pub icon: Option<Vec<u8>>,
    /// 預設安裝給所有使用者。
    pub machine: bool,
    /// 安裝的人可以變更範圍。
    pub scope_changeable: bool,
    /// `None` 代表選擇最接近背景圖的比例。沒有背景圖時使用 10:7。
    pub aspect: Option<Aspect>,
    pub background: Option<PathBuf>,
    pub background_dark: Option<PathBuf>,
    pub arrow: ArrowSource,
    /// 預覽圖最大的寬和高（像素）。圖片等比例放進這個範圍。
    pub fit: (u32, u32),
}

/// 一次要求的結果。
pub struct StageDone {
    pub gen_id: u64,
    /// 實際使用的比例。
    pub aspect: Aspect,
    pub shot: Shot,
}

pub enum StageError {
    /// 圖片無法使用。
    Picture(BuildError),
    /// 畫面無法繪製。
    Draw(windows::core::Error),
}

/// 畫預覽的工具。只能在建立它的執行緒使用。
pub struct Painter { /* 私有 */ }
impl Painter {
    pub fn new() -> Self;
    pub fn paint(&mut self, req: &StageReq) -> Result<StageDone, StageError>;
}

/// 背景執行緒。釋放之後，執行緒在目前的工作完成之後結束。
pub struct Stage { /* 私有 */ }
impl Stage {
    /// `deliver` 在背景執行緒執行。
    pub fn spawn(deliver: impl Fn(u64, Result<StageDone, StageError>) + Send + 'static) -> Self;
    pub fn request(&self, req: StageReq);
}

/// 安裝檔預設的安裝路徑，只用於顯示。
pub fn install_path(machine: bool, folder: &str) -> String;
```

### `Painter::paint` 的步驟

1. 沒有背景圖時忽略 `background_dark` 和 `aspect`，比例固定是 `Aspect::Standard`。原因是設定檔不接受這種組合（`ConfigError::NeedsBackground`）。
2. 有背景圖而 `aspect` 是 `None` 時，使用 `builder::picture::nearest_aspect`。
3. 以 `builder::picture::background_image` 處理背景圖和深色背景圖，以 `arrow_image` 處理自訂的箭頭。任何一張失敗時傳回 `StageError::Picture`。即使目前預覽淺色，深色背景圖也要處理，錯誤才會立刻顯示。
4. 組成 `Screen`。`mode` 是 `Install`，`kind` 是 `Fresh`，`conflict` 和 `blocked` 是 `None`，`already_installed` 和 `elevated` 是 `false`。`scope` 是 `Some(ScopeOption { machine, enabled: scope_changeable, other })`。`scope_changeable` 是 `true` 時，`other` 是 `Some(ScopeTarget { install_path: 相同的路徑, conflict: None })`，否則是 `None`。
5. 放大倍率是 `min(fit.0 / 寬, fit.1 / 高)`，寬和高來自 `aspect.size()`。以 `Scene::Initial` 呼叫 `Shooter::render`。`fit` 的任何一邊是 0 時傳回 `StageError::Draw`，不可以當掉。

### 快取

- `Shooter` 保留到語言改變為止，因為字型依照語言建立。同一種語言只呼叫 `set_scale`。
- 處理過的圖片保留最近的 4 份。鍵是路徑、用途（背景和比例，或箭頭）、檔案大小和修改時間。檔案的內容改變之後要重新處理。讀不到檔案資訊時不使用快取，直接呼叫處理函式並傳回它的錯誤。
- 失敗的結果不放進快取。
- `nearest_aspect` 的結果也以相同的方式保留。

### `Stage`

- 使用 `std::sync::mpsc`。執行緒取得一個要求之後，以 `try_recv` 取出所有等待中的要求，只處理最後一個。被略過的要求不呼叫 `deliver`。
- `Painter` 在背景執行緒中建立。
- `request` 送不出去時不處理，不可以當掉。

### `install_path`

- 以 `SHGetKnownFolderPath` 取得資料夾。目前使用者使用 `FOLDERID_UserProgramFiles`，所有使用者使用 `FOLDERID_ProgramFiles`，和 `crates/stub/src/env.rs` 相同。寫法參考 `settings.rs`，回傳的字串也要釋放。
- 取不到時，分別使用 `%LOCALAPPDATA%\Programs` 和 `%ProgramFiles%` 這兩段文字。
- 後面接上 `\` 和 `folder`。

這張單沒有使用者呼叫 `stage.rs`，所以編譯器會回報沒有使用的程式碼。只允許在 `main.rs` 的 `mod stage;` 上方加 `#[cfg_attr(not(test), expect(dead_code, reason = "由任務單 199 使用"))]`。

## 3. 測試

測試用的圖片在測試中以 WIC 或現有的輔助函式產生，放在暫存資料夾，結束時刪除。不要開啟視窗。

`shots.rs`：

1. `render_的像素和_shoot_的檔案相同`：同一個 `Screen` 分別呼叫兩個函式，解碼 PNG 之後逐一比較像素。PNG 使用非預乘的格式時先轉成 `32bppPBGRA`，每個值的差距不超過 1。
2. `倍率太小時傳回錯誤`：倍率 0.0001 時傳回錯誤，沒有當掉。

`stage.rs`：

1. `五種比例都放進指定的範圍`：每一種比例以 304×336 要求，寬和高都不超過範圍，而且至少有一邊和範圍相差不超過 1，長寬比的誤差不超過 1 個像素。
2. `沒有背景圖時使用_10_7`：要求 `Aspect::Portrait` 和一張不存在的深色背景圖，結果是 `Standard` 而且成功。
3. `沒有指定比例時選擇最接近的`：1600×900 的圖片得到 `Wide`，900×1200 得到 `Portrait`。
4. `深色背景圖只在深色預覽使用`：淺色圖是全紅，深色圖是全藍。`dark` 分別是 `false` 和 `true` 時，圖片區左上角附近的像素分別是紅色和藍色。
5. `深色背景圖損壞時淺色預覽也傳回錯誤`：錯誤是 `StageError::Picture`。
6. `箭頭圖片損壞時傳回錯誤`，以及 `箭頭不顯示時畫面不同`。
7. `圖片內容改變之後重新處理`：同一個路徑先寫入紅色圖片，再寫入大小不同的藍色圖片，第二次的結果是藍色。
8. `相同的圖片不重複處理`：以只在測試中存在的計數器確認第二次要求沒有再次處理圖片。
9. `改變範圍時畫面不同`：`machine` 或 `scope_changeable` 改變之後像素不同。
10. `fit_是零時傳回錯誤`。
11. `背景執行緒傳回最後一個要求`：連續送出 20 個要求，在 30 秒內收到編號 20，收到的編號遞增。
12. `釋放_Stage_之後執行緒結束`：以 `deliver` 持有的 `Sender` 被釋放來確認，期限是 30 秒。
13. `安裝路徑以資料夾名稱結尾`：兩種範圍的路徑不同，而且都以 `\Haze` 結尾。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1 shots
```

另外回報 release 版的 `Dew.exe` 和 `stub.exe` 在修改前後的大小。

## 不要做的事

不要 commit，不要修改文件，不要開啟視窗，不要啟動 `Dew.exe`。不要新增外部的相依套件。除了第 2 節指定的位置，不要停用任何警告。單子沒有寫到、需要自行判斷的地方，在回報中逐項列出。

## 審查重點

- `shoot` 的輸出不改變，`stub.exe` 的大小不增加。
- 打包工具只使用 `stub::ui`，沒有呼叫安裝、日誌或登錄表的程式。
- `CopyPixels` 的緩衝區長度和傳入的列寬一致。
- 背景執行緒不會累積要求，結束時不會卡住視窗。

## 結果

- 格式、Clippy 和全部測試都通過。測試中預覽和截圖的像素相同。
- `stub.exe` 的大小沒有改變。`Dew.exe` 也沒有改變，因為目前還沒有地方呼叫預覽的程式。任務單 199 完成之後要重新量測大小，並確認匯入的 DLL。
- 倍率加上極小的量，因為畫布大小是無條件捨去的結果，浮點數的誤差會讓 3:4 的寬度少 1 個像素。
- 釋放 `Stage` 時另外設定停止的旗標，執行緒才不會在釋放之後處理最後一個等待中的要求。
