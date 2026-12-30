# 197：打包時處理背景圖和箭頭

- 狀態：完成，commit 是「feat(builder): 打包時處理背景圖、視窗比例和箭頭」
- 危險區：否
- 建議模型：DeepSeek。免費額度在製作途中用完，由 Sonnet 接手完成
- 審查：Opus
- 依賴：196
- 相關：ADR-0023、ADR-0011（設定檔）、`ui-copy` skill、[Issue 7](https://github.com/lx-kvn/Dew/issues/7)

## 要做什麼

打包的人在設定檔或命令列指定背景圖、深色背景圖、視窗比例和箭頭。打包核心裁切並縮小圖片，再放進安裝檔。打包工具的欄位和預覽由下一張單製作。

## 要改的檔案

- `crates/builder/src/`：新增 `picture.rs`，修改 `lib.rs`、`icon.rs`、`config.rs`、`config/tests.rs`、`error.rs`、`messages.rs`、`texts.rs`、`tests.rs`
- `crates/builder/src/bin/dew-builder/` 的 `main.rs`、`help.rs`、`texts.rs`，以及 `crates/builder/tests/cli.rs`
- `crates/builder/Cargo.toml`，只在需要 `windows` 的其他功能名稱時修改
- `crates/payload/src/manifest.rs`，只改第 6 節的 `b64::decode`
- `crates/packager/src/` 建立 `BuildConfig` 的地方，只填入沒有設定的值。從設定檔開啟再儲存時，新的欄位要原樣保留，不可以遺失

其他檔案不要修改。需要修改時停下來回報。

## 1. 型別

```rust
/// 圖示之間的箭頭從哪裡來。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ArrowSource {
    #[default]
    Builtin,
    /// 不顯示箭頭。
    Hidden,
    Png(PathBuf),
}
```

`Plan` 和 `BuildConfig` 在 `round_icon` 之後新增 `aspect: Aspect`、`background: Option<PathBuf>`、`background_dark: Option<PathBuf>` 和 `arrow: ArrowSource`。`builder` 重新公開 `payload::Aspect`。

## 2. 處理圖片（`picture.rs`）

```rust
/// 背景圖裁切成 `aspect` 並縮小之後的檔案內容。`build` 和打包工具的預覽都使用這個函式。
pub fn background_image(path: &Path, aspect: Aspect) -> Result<Vec<u8>, BuildError>;
/// 最接近這張圖片的比例。
pub fn nearest_aspect(path: &Path) -> Result<Aspect, BuildError>;
/// 自訂箭頭的檔案內容。
pub fn arrow_image(path: &Path) -> Result<Vec<u8>, BuildError>;
```

共用的規則如下。

- 檔案大小超過 64 MB 時是 `BadPicture`。先讀取檔案的大小，再讀取內容。
- 以 `payload::image_info` 判斷格式。背景接受 PNG 和 JPEG，箭頭只接受 PNG。讀不出尺寸，或寬乘以高超過 100,000,000 像素時是 `BadPicture`。
- 檔案讀不到時是 `ReadPicture`。WIC 傳回錯誤時是 `BadPicture`。

`background_image` 的步驟如下，全部使用 WIC。

1. JPEG 的 EXIF 方向（`/app1/ifd/{ushort=274}`）是 2 到 8 時，先以 `IWICBitmapFlipRotator` 轉正。讀不到方向時當成 1。`nearest_aspect` 也使用轉正之後的寬高。
2. 從正中間裁切成 `aspect.size()` 的比例，使用能放進圖片的最大範圍。寬高至少是 1 個像素。
3. 目標大小是 `aspect.size()` 的兩倍。裁切後的範圍比目標大時，以 `HighQualityCubic` 縮小到目標大小。比較小時不放大，維持裁切後的大小。
4. 透明的部分和 `ui::color::LIGHT_BG` 混合，結果是不透明的圖片。縮小時使用預乘透明度的格式，避免邊緣出現黑色。
5. 編碼成 JPEG，品質是 0.92，色度抽樣是 4:4:4。同一張圖片另外編碼成 24 位元的 PNG。PNG 不比 JPEG 大時使用 PNG，因為它沒有失真。否則使用 JPEG。
6. 結果大於 `MAX_BACKGROUND_LEN` 時，JPEG 的品質依序改成 0.85、0.75 和 0.6。仍然太大時是 `BadPicture`。
7. 輸出不可以包含來源檔案的中繼資料，例如拍攝位置。

旋轉、裁切和縮小要由 WIC 串接，最後才複製像素，不要先把整張原圖複製到記憶體。旋轉時 WIC 需要隨機存取來源，必要時可以先以 `CreateBitmapFromSource` 快取。

`nearest_aspect` 比較 `ln(圖片的寬 / 高)` 和 `ln(比例的寬 / 高)` 的差的絕對值，選擇最小的。相同時選擇 `Aspect::ALL` 中較前面的。

`arrow_image` 在寬高都不超過 256 時直接使用重新編碼的 PNG。超過時等比例縮小到 256×256 以內，寬高至少是 1，保留透明的部分。結果大於 `MAX_ARROW_LEN` 時是 `BadPicture`。畫面以像素當成 DIP，而且最大只畫到 64，所以縮小到 256 不會改變畫出來的大小。

`icon.rs` 的 `wic()` 和 `encode` 可以改成 `pub(crate)` 共用，它們的行為不可以改變。

## 3. 打包

`build` 在圖示之後處理圖片，填入 `Manifest`。任何圖片失敗時不建立輸出檔，也不改變原本存在的輸出檔。`background` 是 `None` 時不處理 `background_dark`，因為第 4 節的檢查已經拒絕這種設定。兩張背景使用相同的 `aspect`。

## 4. 設定檔

新的欄位都可以省略，`format` 不改變。放在 `round_icon` 之後，沒有設定時不寫入。

```json
"aspect": "16:9",
"background": "assets/bg.jpg",
"background_dark": "assets/bg-dark.jpg",
"arrow": { "kind": "png", "path": "assets/arrow.png" }
```

`arrow` 的 `kind` 是 `hidden` 或 `png`，內建時不寫入。也可以讀取 `{ "kind": "builtin" }`。路徑的規則和 `icon.path` 相同，存成相對於設定檔的路徑，讀取之後是絕對路徑。

`load`、`save` 和 `to_plan` 檢查下列兩項，錯誤是 `ConfigError::NeedsBackground`。這裡不檢查圖片檔案是否存在。

- 有 `background_dark` 而沒有 `background`。
- `aspect` 不是 10:7 而沒有 `background`。

## 5. 命令列和文字

`dew init` 新增下列選項。說明放在 `--round-icon` 之後。

| 選項 | tw | cn | en | ja |
|---|---|---|---|---|
| `--background <IMAGE>` | 安裝畫面的背景圖（PNG 或 JPEG） | 安装界面的背景图片（PNG 或 JPEG） | Background image for the installer window (PNG or JPEG) | インストール画面の背景画像（PNG または JPEG） |
| `--background-dark <IMAGE>` | 深色模式使用的背景圖 | 深色模式使用的背景图片 | Background image for dark mode | ダークモードで使用する背景画像 |
| `--aspect <RATIO>` | 視窗比例：10:7、16:9、4:3、1:1 或 3:4。未指定時選擇最接近背景圖的比例 | 窗口比例：10:7、16:9、4:3、1:1 或 3:4。未指定时选择最接近背景图片的比例 | Window aspect ratio: 10:7, 16:9, 4:3, 1:1, or 3:4. Defaults to the closest match for the background image | ウィンドウの縦横比: 10:7、16:9、4:3、1:1、3:4。省略すると背景画像に最も近い比率を使用 |
| `--arrow <PNG>` | 自訂的箭頭圖片 | 自定义的箭头图片 | Custom arrow image | 独自の矢印の画像 |
| `--no-arrow` | 不顯示箭頭 | 不显示箭头 | Hide the arrow | 矢印を表示しない |

- 有 `--background` 時，先以 `nearest_aspect` 或指定的比例決定 `aspect`，寫進設定檔。圖片讀不到或格式不對時失敗，不建立設定檔。`--background-dark` 和 `--arrow` 也在這時確認可以使用，方法是呼叫第 2 節的函式並捨棄結果。
- 只有 `--background-dark` 或 `--aspect` 而沒有 `--background` 時是使用錯誤，結束代碼是 2。
- `--arrow` 和 `--no-arrow` 同時出現時是使用錯誤。
- `--aspect` 的值不在清單時是使用錯誤。

成功時的輸出在圓角之後增加背景、深色背景、視窗比例和箭頭。沒有設定背景時不顯示前三項，使用內建箭頭時不顯示箭頭。背景和箭頭顯示路徑，不顯示箭頭時的值是「不顯示」。

| 名稱 | tw | cn | en | ja |
|---|---|---|---|---|
| 背景 | 背景圖 | 背景图片 | Background image | 背景画像 |
| 深色背景 | 深色模式的背景圖 | 深色模式的背景图片 | Background image for dark mode | ダークモードの背景画像 |
| 比例 | 視窗比例 | 窗口比例 | Window aspect ratio | ウィンドウの縦横比 |
| 箭頭 | 箭頭 | 箭头 | Arrow | 矢印 |
| 不顯示 | 不顯示 | 不显示 | Hidden | 非表示 |
| 缺少背景（使用錯誤） | {o} 必須和 --background 一起使用。 | {o} 必须与 --background 一起使用。 | {o} can only be used with --background. | {o} は --background と一緒に指定してください。 |
| 箭頭衝突（使用錯誤） | --arrow 和 --no-arrow 不能同時使用。 | --arrow 和 --no-arrow 不能同时使用。 | --arrow and --no-arrow can't be used together. | --arrow と --no-arrow は同時に指定できません。 |
| 比例錯誤（使用錯誤） | --aspect 只能是 10:7、16:9、4:3、1:1 或 3:4。 | --aspect 只能是 10:7、16:9、4:3、1:1 或 3:4。 | --aspect must be 10:7, 16:9, 4:3, 1:1, or 3:4. | --aspect には 10:7、16:9、4:3、1:1、3:4 のいずれかを指定してください。 |

`builder` 的錯誤訊息如下。英文使用彎引號，命令列會自行轉換。

| 錯誤 | tw | cn | en | ja |
|---|---|---|---|---|
| `BuildError::ReadPicture { path, source }`，後面加上系統的原因 | 無法讀取圖片「{p}」。 | 无法读取图片“{p}”。 | The image “{p}” couldn’t be read. | 画像「{p}」を読み込めませんでした。 |
| `BuildError::BadPicture { path, arrow: false, detail }` | 無法使用圖片「{p}」。請選擇其他 PNG 或 JPEG 圖片。 | 无法使用图片“{p}”。请选择其他 PNG 或 JPEG 图片。 | The image “{p}” can’t be used. Choose another PNG or JPEG image. | 画像「{p}」は使用できません。別の PNG または JPEG 画像を選択してください。 |
| `BuildError::BadPicture { path, arrow: true, detail }` | 無法使用箭頭圖片「{p}」。請選擇其他 PNG 圖片。 | 无法使用箭头图片“{p}”。请选择其他 PNG 图片。 | The arrow image “{p}” can’t be used. Choose another PNG image. | 矢印の画像「{p}」は使用できません。別の PNG 画像を選択してください。 |
| `ConfigError::NeedsBackground` | 設定檔有視窗比例或深色模式的背景圖，但是沒有背景圖。 | 配置文件中有窗口比例或深色模式的背景图片，但没有背景图片。 | The configuration file sets an aspect ratio or a dark mode background image, but no background image. | 設定ファイルに縦横比またはダークモードの背景画像がありますが、背景画像がありません。 |

訊息中的 `{p}` 只顯示檔名。詳細資料是完整路徑，`BadPicture` 的 `detail` 只在繁體中文顯示，做法和現有的錯誤相同。`Display` 也要加入對應的中文說明。

## 6. base64 的速度

`b64::decode` 目前對每個字元在 64 個字元的表中逐一尋找。背景圖讓資料變大，所以改成以位元組為索引的 256 格常數表。行為和嚴格程度完全不改變，現有的測試都要通過。

## 測試

圖片一律在測試中以 WIC 產生，不要加入圖片檔案。

- 五種比例都把較大的圖片裁切成兩倍的大小，中間的內容保留，兩側或上下的內容被裁掉。以四邊不同顏色的圖片確認。
- 較小的圖片不放大，但是比例正確，誤差在 1 個像素以內。1×1 的圖片不會失敗。
- 透明的圖片和 `LIGHT_BG` 混合。半透明的邊緣沒有黑色。
- 純色的圖片使用 PNG。以固定種子產生的雜訊圖片使用 JPEG，而且不超過 `MAX_BACKGROUND_LEN`。
- 帶有 EXIF 方向 6 的 JPEG 會轉正，`nearest_aspect` 使用轉正的寬高。測試可以把 APP1 區段插入產生的 JPEG。輸出沒有 APP1 中的 EXIF 資料。
- `nearest_aspect`：五種比例自己、1920×1080、3000×2000、1080×1920、1×1。
- 箭頭：小圖維持大小、512×128 變成 256×64、透明度保留、JPEG 被拒絕。
- 不存在的檔案、文字檔、只有檔頭的 PNG、宣告 20000×20000 的 PNG 都傳回正確的錯誤，而且輸出檔沒有建立，原有的輸出檔不改變。
- 打包之後以 `payload::open` 讀回清單，欄位和圖片內容正確。沒有設定時沒有新欄位。
- 設定檔：新欄位存檔再讀取相同、路徑是相對的、沒有設定時不寫入、舊的設定檔可以讀取、`NeedsBackground` 的兩種情況、不認得的比例。
- 打包工具：開啟有新欄位的設定檔再儲存，值不改變。
- 命令列：每一個選項、每一種使用錯誤、四種語言的說明對齊，以及成功時的輸出。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
```

## 不要做的事

不要 commit，不要修改文件，不要開啟視窗，不要新增 `#[allow]` 或相依套件。單子沒有寫到、需要自行判斷的地方，在回報中逐項列出。

## 審查重點

- 圖片的大小先檢查再配置記憶體。
- 輸出沒有來源圖片的中繼資料。
- `unsafe` 的緩衝區長度和傳給 WIC 的長度相同。
- 沒有設定背景的打包結果不改變。

## 結果

- 格式、Clippy 和全部測試都通過，其中空殼的測試有 1,111 個。
- `Cargo.toml` 為 `windows` 開啟 `Win32_System_Ole` 和 `Win32_System_Variant` 兩個功能，因為設定 JPEG 品質的介面需要它們。沒有新增相依套件。
- 圖片的處理以公開模組 `builder::picture` 提供，供打包工具的預覽使用。
- 三張 2400×1500 的照片以 16:9 打包，安裝檔分別增加約 127 KB、174 KB 和 312 KB。開啟時多花約 8 到 10 毫秒讀取和解碼圖片。這是 release 版重複 41 次的中位數。

## 已知限制

- 不處理圖片中的色彩描述檔。廣色域照片的顏色可能比原圖淡。
- 需要轉正的 JPEG 會把整張圖片放進記憶體。一億像素的圖片約需要 400 MB。
- 沒有測試 CMYK 的 JPEG。
