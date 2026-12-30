# 202：打包時指定解除安裝畫面的背景圖

- 狀態：完成，commit 是「feat(builder): 打包時可以指定解除安裝畫面的背景圖」
- 危險區：否
- 建議模型：Sonnet
- 審查：Opus
- 依賴：200、201
- 相關：ADR-0023「解除安裝畫面的背景圖」、ADR-0011、`ui-copy` skill、[Issue 7](https://github.com/lx-kvn/Dew/issues/7)

## 要做什麼

安裝檔的清單已經有 `uninstall_background` 和 `uninstall_plain`，但是打包時還不能設定。這張單在打包核心、設定檔和命令列加入這個設定。打包工具的畫面由下一張單製作。

## 要改的檔案

- `crates/builder/src/lib.rs`、`config.rs`、`texts.rs`、`tests.rs`、`config/tests.rs`、`messages.rs`（只改測試的預期文字）
- `crates/builder/src/bin/dew-builder/main.rs`、`help.rs`、`texts.rs`
- `crates/builder/tests/cli.rs`
- `crates/packager/src/` 中建立 `BuildConfig` 的地方，只填入預設值

其他檔案不要修改。需要修改時停下來回報。`packager` 的 `form.rs` 在這張單完成後，儲存時還不會保留這個設定，下一張單會處理。

## 1. 型別和打包核心

`lib.rs` 在 `ArrowSource` 旁邊新增並公開：

```rust
/// 解除安裝畫面的背景圖從哪裡來（ADR-0023）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum UninstallBackground {
    /// 和安裝畫面相同，包括深色模式的背景圖。
    #[default]
    Same,
    /// 不使用背景圖。
    Plain,
    /// 另外選擇的圖片，PNG 或 JPEG。
    Image(PathBuf),
}
```

`Plan` 和 `BuildConfig` 在 `background_dark` 之後新增 `uninstall_background: UninstallBackground`。`build` 依照下表填入清單。

| 設定 | 有安裝畫面的背景圖 | 沒有安裝畫面的背景圖 |
|---|---|---|
| `Same` | 兩個欄位都不設定 | 兩個欄位都不設定 |
| `Plain` | `uninstall_plain` 是 `true` | 兩個欄位都不設定 |
| `Image` | `uninstall_background` 是 `picture::background_image(path, plan.aspect)` 的結果 | 兩個欄位都不設定，而且不讀取檔案 |

沒有安裝畫面的背景圖時忽略設定，這一點和 `background_dark` 相同。圖片讀取失敗的錯誤和背景圖相同，不要新增錯誤的種類。

## 2. 設定檔

欄位名稱是 `uninstall_background`，寫在 `background_dark` 之後，寫法和 `arrow` 相同。

```json
"uninstall_background": { "kind": "none" }
"uninstall_background": { "kind": "image", "path": "assets/uninstall.jpg" }
```

- `Same` 不寫進檔案。讀到 `{ "kind": "same" }` 時視為 `Same`。先看 `ArrowRepr` 目前使用的標籤名稱和不認得的值的處理，兩者採用相同的做法。標籤名稱和上面的例子不同時，以 `ArrowRepr` 的做法為準，並在回報中說明。
- 路徑的儲存和讀取規則和 `background` 相同。
- `check_background` 在沒有 `background` 而 `uninstall_background` 不是 `Same` 時，也傳回 `ConfigError::NeedsBackground`。
- `CFG_NEEDS_BACKGROUND` 的四種文字目前只提到比例和深色模式的背景圖。改成下列文字：
  - 繁體中文：`設定檔缺少背景圖。視窗比例、深色模式的背景圖和解除安裝畫面的背景圖必須和背景圖一起設定。`
  - 簡體中文：`配置文件缺少背景图片。窗口比例、深色模式的背景图片和卸载界面的背景图片必须与背景图片一起设置。`
  - 英文：`The configuration file doesn't include a background image. An aspect ratio, dark mode background image, or uninstaller background image requires one.`
  - 日文：`設定ファイルに背景画像がありません。縦横比、ダークモードの背景画像、アンインストール画面の背景画像を設定するには、背景画像が必要です。`
  - 先確認專案中設定檔、解除安裝畫面目前使用的詞，不一致時使用專案的詞，並在回報中說明。

## 3. 命令列

`init` 新增兩個選項：

| 選項 | 說明文字（繁中／簡中／英／日） |
|---|---|
| `--uninstall-background <IMAGE>` | `解除安裝畫面的背景圖。未指定時與安裝畫面相同`／`卸载界面的背景图片。未指定时与安装界面相同`／`Background image for the uninstaller window. Defaults to the installer background`／`アンインストール画面の背景画像。省略するとインストール画面と同じ画像を使用` |
| `--no-uninstall-background` | `解除安裝畫面不使用背景圖`／`卸载界面不使用背景图片`／`Don't use a background image in the uninstaller window`／`アンインストール画面で背景画像を使用しない` |

- 沒有 `--background` 而使用任何一個時，顯示 `USE_NEEDS_BACKGROUND`，`{o}` 是使用的選項。
- 兩個同時使用時顯示新的 `USE_UNINSTALL_BACKGROUND_CONFLICT`，寫法和 `USE_ARROW_CONFLICT` 相同。同時使用而且沒有 `--background` 時，先顯示哪一個都可以，但要有測試固定下來。
- 指定圖片時，和 `--background-dark` 一樣先以選好的比例產生一次，失敗就不寫入設定檔。
- `help.rs` 把兩個選項放在 `--background-dark` 之後。檔案開頭的用法說明也要更新。
- `init` 的摘要在深色模式的背景圖之後顯示 `K_UNINSTALL_BACKGROUND`，文字是 `解除安裝畫面的背景圖`／`卸载界面的背景图片`／`Uninstaller background image`／`アンインストール画面の背景画像`。`Same` 時不顯示，`Plain` 時使用新的 `V_NONE`：`無`／`无`／`None`／`なし`。專案中已經有相同意思的文字時直接使用。

## 4. 測試

- `lib` 的測試：
  - `解除安裝的背景寫進負載`：三種設定各一次，確認清單的兩個欄位，`Image` 的內容等於 `background_image` 的結果。
  - `沒有背景圖時忽略解除安裝的背景`：`Image` 指到不存在的檔案時仍然成功。
  - `解除安裝的背景讀不到時打包失敗`：檔案不存在和不是圖片，錯誤的種類和 `background` 相同，而且沒有留下輸出檔。
- 設定檔的測試：
  - 三種設定存了再讀回來相同。圖片的路徑是相對路徑，`Same` 不寫進檔案。
  - 沒有 `background` 時，`Plain` 和 `Image` 在讀取、儲存和建立 `Plan` 時都是 `NeedsBackground`。
  - 不認得的 `kind`、缺少 `path`、`null` 都是錯誤。
- 命令列的測試：
  - 指定圖片、指定不使用、兩者都不指定，確認設定檔的內容和摘要。
  - 缺少 `--background`、兩個選項同時使用、圖片不存在時失敗，而且沒有寫入設定檔。
  - 從 `init` 到 `build`，讀出安裝檔的清單確認圖片存在。
- 四種語言的說明沒有缺少文字。現有的測試會檢查欄寬時，確認新的選項通過。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p builder
cargo test --locked -p packager
```

## 不要做的事

- 不要修改打包工具的畫面。
- 不要修改 `stub`、`payload` 和文件。
- 不要新增相依套件。
- 不要執行 `git commit`、`git stash`、`git reset` 或切換分支。
- 單子沒有寫到、需要自行判斷的地方，在回報中逐項列出。
