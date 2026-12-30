# 196：安裝檔可以包含背景、比例和箭頭

- 狀態：完成，commit 是「feat(payload): 安裝檔可以包含背景、比例和箭頭」
- 危險區：否。不修改 `pe.rs` 和 `read.rs`
- 建議模型：DeepSeek
- 審查：Opus
- 依賴：195
- 相關：ADR-0023、ADR-0008、[Issue 7](https://github.com/lx-kvn/Dew/issues/7)

## 要做什麼

安裝畫面已經可以顯示背景圖、不同的比例和自訂的箭頭，但是安裝檔的清單還沒有這些欄位。這張單在清單加入欄位和檢查，並讓安裝檔使用這些值。打包時處理圖片、設定檔和命令列由下一張單製作。

## 要改的檔案

- `crates/payload/src/background.rs`、`manifest.rs`、`lib.rs`、`tests.rs`，以及新增的 `image.rs`
- `crates/builder/src/lib.rs`、`id.rs`，只在建立 `Manifest` 的地方填入沒有設定的值
- `crates/stub/src/main.rs`，只改 `screen_from_check` 和測試
- `crates/stub/src/env.rs`，只在建立測試清單的地方填入沒有設定的值

其他檔案不要修改。其他地方也建立 `Manifest` 而無法編譯時，填入沒有設定的值，並在回報中列出。

## 1. 清單的欄位

`Manifest` 在 `icon_png` 之後新增下列欄位。全部都可以省略，沒有設定時不寫進 JSON，格式版本不改變。

```rust
/// 安裝畫面的視窗比例。省略時是 10:7（ADR-0023）。
pub aspect: Aspect,
/// 安裝畫面的背景圖，PNG 或 JPEG 檔的內容。
pub background: Option<Vec<u8>>,
/// 深色模式使用的背景圖。省略時兩種模式共用 `background`。
pub background_dark: Option<Vec<u8>>,
/// 自訂的箭頭，PNG 檔的內容。
pub arrow_png: Option<Vec<u8>>,
/// 不顯示箭頭。
pub arrow_hidden: bool,
```

圖片使用 base64。目前的 `icon_b64` 模組固定使用 `MAX_ICON_LEN` 和 `icon_png` 的錯誤文字。把共用的部分移到可以指定上限和欄位名稱的函式，背景和箭頭使用相同的函式。解碼之前先檢查字串長度，這一點和圖示相同。`icon_png` 的行為和錯誤文字不改變。

常數放在 `background.rs`，並由 `lib.rs` 公開。

| 名稱 | 值 | 用途 |
|---|---|---|
| `MAX_BACKGROUND_LEN` | `2 << 20` | 每張背景圖的檔案大小 |
| `MAX_BACKGROUND_SIDE` | 4096 | 背景圖的寬和高 |
| `MAX_ARROW_LEN` | `256 << 10` | 箭頭的檔案大小 |
| `MAX_ARROW_SIDE` | 512 | 箭頭的寬和高 |

## 2. 讀取圖片的格式和尺寸

`image.rs` 新增下列內容，並由 `lib.rs` 公開。`payload` 不可以新增相依套件，也不可以使用 WIC，所以只解析檔頭。

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageFormat { Png, Jpeg }

/// 從檔頭讀出格式和尺寸（像素）。不是 PNG 或 JPEG、檔頭不完整，或寬高是 0 時傳回 `None`。
pub fn image_info(bytes: &[u8]) -> Option<(ImageFormat, u32, u32)>
```

- PNG：前 8 個位元組是 `PNG_SIGNATURE`，接著的長度欄位必須是 13，類型是 `IHDR`，再讀取大端序的寬和高。寬高超過 `i32::MAX` 時傳回 `None`。
- JPEG：前兩個位元組是 `FF D8`，再逐一走過各個標記。標記前面可以有多個 `FF`。`C0` 到 `CF` 之中除了 `C4`、`C8`、`CC` 之外都是 SOF，依序是 2 個位元組的長度、1 個位元組的精度、2 個位元組的高、2 個位元組的寬。`01` 和 `D0` 到 `D7` 沒有長度。遇到 `D9`、`DA` 或資料結束而還沒有 SOF 時傳回 `None`。長度小於 2 時傳回 `None`。
- 輸入來自外部檔案。任何輸入都不可以造成 panic 或無限迴圈，索引使用 `get`，加法不可以溢位。

## 3. 檢查

`Manifest::validate` 增加下列檢查，錯誤使用現有的 `ManifestInvalid`。

- 背景圖和深色背景圖的大小不超過上限，`image_info` 可以讀出尺寸，寬高都不超過 `MAX_BACKGROUND_SIDE`。
- 箭頭的大小不超過上限，格式是 PNG，寬高都不超過 `MAX_ARROW_SIDE`。
- 有 `background_dark` 而沒有 `background` 時是錯誤。
- `aspect` 不是 10:7 而沒有 `background` 時是錯誤，因為沒有背景圖的畫面固定使用 10:7。
- `arrow_png` 和 `arrow_hidden` 同時設定時是錯誤。

## 4. 安裝畫面

`screen_from_check` 依照清單填入 `aspect`、`background` 和 `arrow`。`arrow_hidden` 對應 `Arrow::Hidden`，`arrow_png` 對應 `Arrow::Image`，其他情況是 `Arrow::Builtin`。解除安裝畫面、寫檔程式和無訊息安裝不改變，也不把圖片寫到使用者的電腦。

## 測試

- 沒有設定新欄位的清單轉成 JSON 時，不包含任何新的欄位名稱。沒有這些欄位的舊 JSON 可以讀取，值是預設值。
- 五種比例、兩張背景和箭頭寫入負載再讀出，內容相同。不認得的比例是錯誤。
- 第 3 節的每一項檢查各有一個剛好在上限和一個超過上限的案例。JSON 中太長的 base64 在解碼之前就被拒絕，錯誤文字指出欄位名稱。
- 欄位的值是 `null` 時是錯誤，和 `icon_png` 相同。
- `image_info`：正常的 PNG、基線和漸進式 JPEG、SOF 之前有 APP1 和多個 `FF`、每一個長度的截斷資料、長度是 0 或 1 的區段、寬高是 0、空的輸入、GIF 檔頭。測試資料在程式中組成位元組，不要加入圖片檔案。另外以固定種子的簡單虛擬亂數修改位元組至少 10,000 次，確認不會 panic。
- 兩張剛好在上限的背景圖加上 1 MB 的圖示，清單仍然小於 `MAX_MANIFEST_LEN`。
- `screen_from_check`：沒有設定時和目前相同，三種箭頭、背景和比例都正確傳到畫面。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1 畫面
```

## 不要做的事

不要 commit，不要修改文件，不要開啟視窗，不要新增 `#[allow]` 或相依套件。不要一次執行全部的 stub 測試，由 Opus 執行。單子沒有寫到、需要自行判斷的地方，在回報中逐項列出。

## 審查重點

- 外部資料的長度都先檢查再配置記憶體。
- 舊的安裝檔和沒有設定背景的安裝檔，清單內容和行為都不改變。
