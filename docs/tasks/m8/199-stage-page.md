# 199：在打包工具選擇安裝畫面的背景圖、比例和箭頭

- 狀態：完成（和這份紀錄在同一個 commit）
- 危險區：否
- 建議模型：Sonnet
- 審查：Opus，畫面由使用者確認
- 依賴：198
- 相關：ADR-0023「打包工具的畫面」、`ui-copy` 和 `ui-design` skill、[Issue 7](https://github.com/lx-kvn/Dew/issues/7)

## 要做什麼

填資料頁的左下方顯示安裝畫面的縮圖和「變更…」。按下「變更…」之後開啟子頁，打包的人在子頁選擇背景圖、深色模式的背景圖、視窗比例和箭頭，並且看到實際的安裝畫面。使用者已同意設計稿，位置和尺寸以這張單為準。

## 要改的檔案

- `crates/packager/src/` 的 `view.rs`、`window.rs`、`form.rs`、`texts.rs`、`dialog.rs`、`main.rs`、`stage.rs`
- 新的版面和畫法放在 `crates/packager/src/stage_page.rs`（新增），避免 `view.rs` 繼續變大。寫法參考 `welcome.rs`

`stage.rs` 只能在下文沒有提到、但是無法完成工作的情況下修改，並且要在回報中說明。其他檔案不要修改。`main.rs` 的 `mod stage;` 移除 `expect(dead_code)`。

## 1. 表單（`form.rs`）

```rust
/// 安裝畫面的設定。
#[derive(Clone, Debug, PartialEq)]
pub struct StageSettings {
    pub aspect: Aspect,
    pub background: Option<PathBuf>,
    pub background_dark: Option<PathBuf>,
    pub arrow: ArrowSource,
}
impl Form {
    pub fn stage(&self) -> StageSettings;
    pub fn set_stage(&mut self, s: StageSettings);
}
```

`set_stage` 在 `background` 是 `None` 時，把 `background_dark` 改成 `None`，把 `aspect` 改成 `Standard`，因為設定檔不接受這種組合。四個欄位原本的注釋提到「由後續任務單製作」，要一起更新。

## 2. 狀態（`view.rs`）

新增 `Page::Stage`，以及 `Hit::{StageEdit, StageBackground, StageDark, StageAspect, StageArrow, StageLightView, StageDarkView, StageDone}`。

`App` 新增一個欄位 `stage: StageState`，型別放在 `stage_page.rs`，內容如下。

| 欄位 | 用途 |
|---|---|
| `shot: Option<Shot>`、`aspect: Aspect` | 目前顯示的預覽圖和它的比例 |
| `version: u64` | 預覽圖更換時加一，畫圖時依此重新建立點陣圖 |
| `gen_id: u64` | 最近一次要求的編號 |
| `last: Option<StageKey>` | 最近一次要求的內容，用來判斷是否需要新的要求 |
| `pick: Option<Pick>` | 使用者剛選擇、還沒有確認可以使用的設定 |
| `error: Option<String>` | 使用者剛才的選擇無法使用 |
| `broken: Option<String>` | 已經儲存在表單的設定無法使用，例如設定檔指定的圖片不存在 |
| `dark_view: bool` | 子頁的預覽是不是深色 |

`Pick` 和 `StageSettings` 相同，但是 `aspect` 是 `Option<Aspect>`，`None` 代表由圖片決定。

### 使用者的選擇

- 每一次選擇都建立新的 `Pick`，以進行中的 `Pick` 為基礎，沒有時以表單的設定為基礎。同時清除 `error`，並把 `last` 設成 `None`。`last` 一定要清除，否則重新選擇相同的檔案時不會有新的要求，`Pick` 永遠不會結束。
- 選擇背景圖時 `aspect` 改成 `None`。移除背景圖時，深色背景圖是 `None`，比例是 `Some(Standard)`。
- 選單的框顯示進行中的選擇。`Pick` 的比例是 `None` 時，比例的框仍然顯示表單的比例。
- 選擇和目前相同的項目時不做任何事。以檔案對話方塊選擇的檔案除外，因為內容可能已經改變。
- `Pick` 進行中時，`Hit::Make` 不能按。

### 要求預覽

```rust
/// 需要新的預覽時傳回要求，不需要時傳回 `None`。
pub fn stage_request(&mut self) -> Option<StageReq>;
```

- 只在 `Page::Form` 和 `Page::Stage` 有表單時產生要求。圖示的預覽還是 `Preview::Pending` 時不產生，才不會先出現錯誤的圖示。
- `StageKey` 包含語言、深淺色、名稱、版本、資料夾名稱、圖示的 `preview_version`、範圍的兩個設定、安裝畫面的四個設定，以及 `fit`。內容和 `last` 相同時傳回 `None`。不可以在 `StageKey` 放入 PNG 的內容，也不可以在比較之前呼叫 `stage::install_path`，因為這個函式每一格都會執行。
- 名稱去掉頭尾空白。名稱是空的時候使用空字串。
- 填資料頁的 `fit` 是 128×90 DIP，深淺色跟隨 Dew。子頁的 `fit` 是 304×336 DIP，深淺色使用 `dark_view`。DIP 換算成像素時四捨五入。
- 圖示是 `Preview::Png` 時傳入內容，其他情況傳入 `None`。
- `window.rs` 在 `render` 的開頭呼叫這個函式，有要求時交給 `Stage`。這樣所有會改變預覽的操作都不需要另外通知。

### 收到結果

```rust
pub fn finish_stage(&mut self, gen_id: u64, result: Result<StageDone, StageError>);
```

- 編號和 `gen_id` 不同，或沒有表單時忽略。
- 成功時更新 `shot`、`aspect` 和 `version`，並清除 `broken`。有 `Pick` 時把它寫進表單，比例使用結果的 `aspect`，再清除 `Pick`。
- 失敗而且有 `Pick` 時，清除 `Pick`，並把訊息放進 `error`。表單和目前的預覽圖保持不變。
- 失敗而且沒有 `Pick` 時，把訊息放進 `broken`，並清除 `shot`。
- `StageError::Picture` 的訊息使用 `builder::build_message`，`StageError::Draw` 使用 `STAGE_DRAW_FAILED`。
- 失敗之後 `last` 維持不變。有 `Pick` 的失敗會讓設定恢復成表單的值，因此下一格自然會產生新的要求。沒有 `Pick` 的失敗不會重複要求。

`finish_loading` 成功時和 `clear_data` 把 `stage` 恢復成初始值，但是 `gen_id` 要保留並加一，舊的結果才不會被接受。`finish_change` 不清除設定，但是有 `Pick` 時保留它。

`form_error` 依序是現有的操作錯誤、圖示預覽的錯誤、`stage.error`、`stage.broken`、主程式不存在。

### 換頁

- `open_stage(by_keyboard)`：只能從填資料頁進入。頁面改成 `Page::Stage`，`dark_view` 設成 `self.dark`，清除 `error`。以鍵盤進入時焦點在 `StageBackground`。
- `close_stage(by_keyboard)`：回到填資料頁。以鍵盤離開時焦點在 `StageEdit`。
- 兩者都呼叫 `leave_page`，並且保留捲動的位置、「進階」的狀態和所有填寫的資料。`focus_field` 設成 `None`。
- `Page::Stage` 的視窗高度是 `form_height(false)`。`resize_window` 和 `set_client_height` 使用同一個計算每一頁高度的函式，不要重複寫。收起「進階」時，開啟子頁不可以改變視窗的大小。

## 3. 版面（DIP）

### 填資料頁

| 項目 | 位置 |
|---|---|
| 標籤「安裝畫面」 | x 32，y 272 到 288，使用 `fonts.label` 和 `t.sub` |
| 「變更…」 | 文字靠右對齊 x 160，和標籤同一列，使用強調色的文字，大小和標籤相同。點擊範圍是文字的範圍上下各加 4、左右各加 4，高度至少 24 |
| 縮圖 | 範圍 x 32 到 160、y 292 到 382，等比例放入，水平置中，靠上對齊 |

- 按下縮圖也會開啟子頁，和「變更…」是同一個 `Hit`。`layout` 可以放入兩個相同 `Hit` 的範圍，但是鍵盤焦點框只畫在「變更…」上，Tab 也只停一次。
- 沒有預覽圖時，在 128×90 的範圍畫 `t.track` 顏色的方塊。
- 縮圖和底部的內容不可以重疊。這些項目屬於可以捲動的部分。
- Tab 的順序是圖示的按鈕之後、`Reset` 之前。現有的順序中 `Round` 後面是 `Reset`，所以放在 `Round` 之後。

### 子頁

| 項目 | 位置 |
|---|---|
| 預覽 | 範圍 x 32 到 336、y 32 到 368，等比例放入，靠左上對齊 |
| 標籤「背景圖」和框 | 標籤 y 28，框 x 360 到 528、y 48 到 78 |
| 標籤「深色模式的背景圖」和框 | 標籤 y 90，框 y 110 到 140 |
| 標籤「視窗比例」和框 | 標籤 y 152，框 y 172 到 202 |
| 標籤「箭頭」和框 | 標籤 y 214，框 y 234 到 264 |
| 標籤「預覽」和切換鈕 | 標籤 y 290，切換鈕 x 360 到 528、y 310 到 338 |
| 「完成」 | 右緣 x 528，垂直位置和填資料頁的「製作安裝檔」相同，寬度跟著文字，最少 80 |
| 提示或錯誤 | x 32 到「完成」的左緣減 16，最多兩行，和「完成」垂直置中對齊 |

- 預覽圖和縮圖以一個圖片像素對一個螢幕像素繪製，左上角對齊實體像素。預覽圖的大小和目前頁面的 `fit` 不同時，等比例縮放到目前的範圍，直到新的圖片完成。外圍有 1 DIP 的細線，顏色是 `(128,128,128)`、不透明度 0.35。
- 四個框使用現有的 `draw_dropdown`。文字以 `fonts.fit` 縮短成一行，框線使用一般狀態的顏色。沒有背景圖時，深色模式的背景圖和視窗比例不能按，標籤和框的不透明度是 0.4，Tab 也不停留。
- 切換鈕的底色是 `t.btn2`，圓角 8。左半邊是「淺色」，右半邊是「深色」。選擇的一邊畫內縮 2、圓角 6 的方塊，淺色主題使用白色，深色主題使用 `#636366`。兩邊是各自的 `Hit`，各有鍵盤焦點框。
- 沒有背景圖而且沒有錯誤時，提示是 `STAGE_DROP_HINT`，顏色是 `t.sub`。有 `error` 或 `broken` 時顯示錯誤，顏色是 `t.danger`，優先顯示 `error`。其他情況沒有文字。

## 4. 選單和操作（`window.rs`）

| 選單 | 項目依序 |
|---|---|
| 背景圖 | 「無」、目前的檔名、「選擇圖片…」 |
| 深色模式的背景圖 | 「與背景圖相同」、目前的檔名、「選擇圖片…」 |
| 視窗比例 | 10:7、16:9、4:3、1:1、3:4 |
| 箭頭 | 「預設樣式」、「不顯示」、目前的檔名、「選擇圖片…」 |

- 沒有選擇檔案時不列出檔名的項目。目前的項目打勾。
- 選單使用 `popup_menu`。子頁不捲動，不需要 `menu_anchor`。
- `dialog.rs` 新增 `pick_picture(owner, lang, png_only: bool)`。背景圖可以選擇 `*.png;*.jpg;*.jpeg`，箭頭只能選擇 `*.png`。
- 選單和對話方塊開啟時會處理其他訊息，所以關閉之後要重新確認目前仍然是 `Page::Stage`，才套用選擇。
- 在子頁拖入檔案時，第一個項目當作背景圖。檔案不能使用時由預覽的結果顯示錯誤，不需要另外判斷副檔名。`accepts_input` 的行為不改變，所以不可以開啟新的資料夾。
- `Hit::StageDone` 和 Esc 都離開子頁。沒有焦點時，Enter 也是離開子頁。Alt+↓ 可以開啟四個選單。
- 以鍵盤按下「變更…」或「完成」時，焦點依照第 2 節移動。寫法參考 `close_settings(true)`。
- `Stage` 在建立視窗時啟動，放在 `Res`。結果使用新的 `WM_STAGE` 和信箱，寫法和 `WM_ICON` 相同。`deliver` 在背景執行緒執行，只可以寫入信箱和呼叫 `PostMessageW`。
- 視窗關閉時釋放 `Res`，不可以等待背景執行緒。
- 預覽圖以 `ID2D1RenderTarget::CreateBitmap` 建立，格式是 `B8G8R8A8_UNORM` 和預乘的透明度，列寬是 `width * 4`。只在 `version` 改變或裝置重建時建立。

## 5. 文字（`texts.rs`）

| 名稱 | 繁中 | 簡中 | 英文 | 日文 |
|---|---|---|---|---|
| `STAGE_TITLE` | 安裝畫面 | 安装界面 | Installer | インストール画面 |
| `STAGE_CHANGE` | 變更… | 更改… | Change… | 変更… |
| `STAGE_BACKGROUND` | 背景圖 | 背景图 | Background | 背景画像 |
| `STAGE_DARK` | 深色模式的背景圖 | 深色模式的背景图 | Background in dark mode | ダークモードの背景画像 |
| `STAGE_ASPECT` | 視窗比例 | 窗口比例 | Window aspect ratio | ウィンドウの縦横比 |
| `STAGE_ARROW` | 箭頭 | 箭头 | Arrow | 矢印 |
| `STAGE_PREVIEW` | 預覽 | 预览 | Preview | プレビュー |
| `STAGE_LIGHT` | 淺色 | 浅色 | Light | ライト |
| `STAGE_NIGHT` | 深色 | 深色 | Dark | ダーク |
| `STAGE_NONE` | 無 | 无 | None | なし |
| `STAGE_SAME` | 與背景圖相同 | 与背景图相同 | Same as background | 背景画像と同じ |
| `STAGE_PICK` | 選擇圖片… | 选择图片… | Choose Image… | 画像を選択… |
| `STAGE_ARROW_DEFAULT` | 預設樣式 | 默认样式 | Default | 標準 |
| `STAGE_ARROW_HIDDEN` | 不顯示 | 不显示 | Hidden | 表示しない |
| `STAGE_DROP_HINT` | 也可以將圖片拖到此視窗。 | 也可以将图片拖到此窗口。 | You can also drag an image to this window. | 画像をこのウィンドウにドラッグすることもできます。 |
| `STAGE_DRAW_FAILED` | 無法顯示預覽。 | 无法显示预览。 | The preview couldn’t be displayed. | プレビューを表示できませんでした。 |
| `DLG_PICTURE` | 選擇圖片 | 选择图片 | Choose an Image | 画像の選択 |
| `TYPE_PICTURE` | PNG 和 JPEG 圖片 | PNG 和 JPEG 图片 | PNG and JPEG images | PNG・JPEG 画像 |

「完成」使用現有的 `DONE`，「無」不使用 `PATH_NONE`。

## 6. 測試

不要開啟視窗。依照現有測試的寫法，直接操作 `App` 和版面函式。

1. 兩頁的項目在四種語言都不重疊，也不超出視窗。包含「進階」展開和最長的錯誤訊息。
2. 每一種文字在四種語言都放得進它的位置，寬度以實際的字型量測。
3. 選擇背景圖之後，表單在收到成功的結果之前不改變。結果的比例寫進表單。
4. 選擇失敗時表單和預覽圖不變，顯示錯誤，下一次 `stage_request` 傳回表單原本的設定，再下一次傳回 `None`。
5. 連續選擇兩次，第一次的結果被忽略，第二次包含兩次的選擇。
6. 重新選擇相同的檔案仍然產生新的要求。
7. 移除背景圖之後，深色背景圖是 `None`，比例是 10:7。
8. `Pick` 進行中時不能製作，結束之後可以。離開子頁之後收到的結果仍然寫進表單。
9. 內容沒有改變時 `stage_request` 傳回 `None`。名稱、範圍、圖示、深淺色和 DPI 改變時各產生一次要求。圖示還沒準備好時不產生。
10. 設定檔指定的圖片不存在時顯示錯誤，而且不會重複要求。
11. 沒有背景圖時，兩個選單不能按，Tab 也不停留。列出兩種狀態的 Tab 順序。
12. 進入和離開子頁保留填寫的資料、「進階」的狀態和捲動位置。以鍵盤操作時焦點的位置正確，以滑鼠操作時沒有焦點框。
13. 收起「進階」時，兩頁的視窗高度相同，而且「完成」和「製作安裝檔」的上緣和下緣相同。
14. 回到歡迎頁再開啟另一個資料夾，舊的結果被忽略，舊的預覽圖不出現。
15. 從設定檔開啟，修改背景圖和箭頭之後，`build_config` 包含新的值。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo build --release --locked -p packager
```

回報 release 版 `Dew.exe` 的大小，修改前是 1,227,776 位元組。

## 不要做的事

不要 commit，不要修改文件，不要開啟視窗，不要啟動 `Dew.exe`。不要新增相依套件或停用警告。單子沒有寫到、需要自行判斷的地方，在回報中逐項列出。單子互相矛盾時停下來回報。

## 審查重點

- 選擇的圖片只有在確認可以使用之後才寫進表單，任何順序都不會讓 `Pick` 停留在沒有要求的狀態。
- 每一格不會重複要求，也不會複製 PNG 的內容。
- 對話方塊和選單開啟時沒有借用狀態。
- `CreateBitmap` 的列寬和長度正確。
- 填資料頁原本的項目位置不改變。

## 結果

- 格式、Clippy 和全部測試都通過。`Dew.exe` 從 1,227,776 增加到 1,548,288 位元組，匯入的 DLL 沒有增加。
- 英文的標籤原本是「Installer window」，和「Change…」放在同一列時超出寬度，因此改為「Installer」。
- 離開子頁時清除選擇失敗的錯誤，因為表單的設定仍然可以使用。離開之後才失敗的選擇仍然在填資料頁顯示錯誤。
- 審查截圖時發現，同一張背景圖的縮圖使用白色文字，子頁的預覽卻使用黑色文字。文字顏色依照筆畫後方的像素決定，直接以縮小的倍率繪製時，兩種大小的結果不同。`stage.rs` 改為先以安裝檔在這個螢幕上的實際大小繪製，再縮小成預覽圖。重新產生的截圖中，兩者的文字顏色相同。
- 子頁的錯誤文字改用 `danger_text`，因為 `danger` 在深色模式的對比不足。
- 截圖檢查了繁體中文、簡體中文、英文和日文，並包含沒有背景圖、16:9、1:1、3:4 和圖片不存在的情況。
- 圖片已經快取時，產生一次預覽約需 12 到 43 毫秒，在背景執行緒進行。量測使用單色的背景圖，還沒有以照片量測。
- 選單、選擇圖片的對話方塊、拖曳圖片和鍵盤操作還沒有在真正的視窗確認，由使用者試用。
