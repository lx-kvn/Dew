# 203：在打包工具選擇解除安裝畫面的背景圖

- 狀態：程式已完成，commit 是「feat(packager): 在選圖頁設定和預覽解除安裝畫面」。使用者在 2027-01-01 試用之後確認
- 危險區：否
- 建議模型：Sonnet
- 審查：Opus，畫面由使用者確認
- 依賴：198、199、201、202
- 相關：ADR-0023「解除安裝畫面的背景圖」、`ui-copy` skill、`ui-design` skill、[Issue 7](https://github.com/lx-kvn/Dew/issues/7)

## 要做什麼

選圖子頁新增「解除安裝畫面的背景圖」選單，並且可以預覽解除安裝畫面。預覽下方的切換鈕改成使用者選擇的排法。

## 要改的檔案

- `crates/packager/src/stage.rs`、`stage_page.rs`、`form.rs`、`view.rs`、`window.rs`、`texts.rs`

其他檔案不要修改。需要修改時停下來回報。

## 1. 表單

- `StageSettings`、`Form` 和 `Pick` 新增 `uninstall_background: UninstallBackground`。從設定檔讀取，並且由 `build_config` 寫回。任務單 202 在 `build_config` 填入的預設值要換成表單的值。
- `set_stage` 在沒有背景圖時把它改成 `Same`，原因和 `background_dark` 相同。

## 2. 預覽

`StageReq` 新增兩個欄位：

```rust
pub uninstall_background: UninstallBackground,
/// 畫解除安裝畫面，不是安裝畫面。
pub uninstall: bool,
```

- 不論預覽哪一個畫面，所有設定的圖片都要讀取和處理，錯誤才會立刻顯示。安裝畫面沒有背景圖時忽略 `uninstall_background`，也不讀取它的檔案。
- 解除安裝畫面依照下表繪製。

| 設定 | 比例 | 背景圖 | 深色模式的背景圖 |
|---|---|---|---|
| 沒有安裝畫面的背景圖 | 10:7 | 沒有 | 沒有 |
| `Same` | 和安裝畫面相同 | 安裝畫面的背景圖 | 安裝畫面的深色背景圖 |
| `Image` | 和安裝畫面相同 | 另外選擇的圖片 | 沒有 |
| `Plain` | 10:7 | 沒有 | 沒有 |

- 箭頭一律和安裝畫面相同。
- `Screen` 的 `mode` 是 `Mode::Uninstall`。其他欄位和 `crates/stub/src/main.rs` 的 `uninstall_screen` 組出的內容一致，預設安裝給所有使用者時也會顯示盾牌。
- `StageDone::aspect` 是要寫進表單的比例，也就是安裝畫面的比例。`Plain` 的解除安裝畫面以 10:7 繪製，但這個值不可以變成 10:7，否則使用者設定的比例會遺失。縮小預覽圖時使用畫面實際的比例。`StageState::aspect` 目前的說明是「預覽圖的比例」，先確認它的用途，再決定它的意義和註解。
- `CACHE_LEN` 改成 8，因為一組設定現在最多有四張圖片。

## 3. 使用者的選擇

- 新增 `Choice::Uninstall(UninstallBackground)` 和 `PickTarget::Uninstall`，做法和 `Dark` 相同。沒有背景圖時不處理。
- 選擇 `Background(None)` 時，`uninstall_background` 改成 `Same`。
- `StageState` 新增 `uninstall_view: bool`，代表子頁預覽的是解除安裝畫面。`open_stage` 把它設成 `false`。填資料頁的縮圖一律是安裝畫面。
- 選擇之後，預覽要顯示受到影響的畫面。內容沒有改變而提早結束的選擇不切換。
  - `Uninstall` 切換到解除安裝畫面。
  - `Background` 和 `Dark` 切換到安裝畫面。
  - `Aspect` 只有在 `uninstall_background` 是 `Plain` 時切換到安裝畫面。
  - `Arrow` 不切換。
- 把圖片拖到子頁時，預覽是解除安裝畫面而且已經有背景圖，就設定解除安裝畫面的背景圖。其他情況維持設定背景圖。

## 4. 版面

右欄的五個標籤依序是「背景圖」「深色模式的背景圖」「解除安裝畫面的背景圖」「視窗比例」「箭頭」，y 是 28、98、168、238、308。標籤高 16，選單在標籤的 y 加 20，高 30。

| 項目 | 位置 |
|---|---|
| 預覽的範圍 | x 32 到 336，y 28 到 274。圖片水平置中，靠上對齊 |
| 「安裝」和「解除安裝」 | x 32 到 336，y 290 到 320，左右各一半 |
| 「淺色」和「深色」 | x 32 到 336，y 328 到 358，左右各一半 |

- 移除「預覽」標籤。文字表的 `STAGE_PREVIEW` 沒有其他用途時一起刪除。
- 兩個切換鈕使用相同的樣式和同一個畫法。
- 「完成」和提示的位置不改變。視窗的高度不改變。
- 沒有背景圖時，「深色模式的背景圖」「解除安裝畫面的背景圖」和「視窗比例」的標籤和選單都變淡，而且不能按。
- 新增 `Hit::StageUninstall`、`Hit::StageInstallView` 和 `Hit::StageUninstallView`。Tab 的順序是五個選單由上到下、「安裝」、「解除安裝」、「淺色」、「深色」、「完成」。滑鼠、空白鍵、Enter 和 Alt+↓ 的行為和現有的選單、切換鈕相同。

## 5. 文字

| 名稱 | 繁體中文 | 簡體中文 | 英文 | 日文 |
|---|---|---|---|---|
| `STAGE_UNINSTALL` | 解除安裝畫面的背景圖 | 卸载界面的背景图 | Uninstaller background | アンインストールの背景画像 |
| `STAGE_UNINSTALL_SAME` | 與安裝畫面相同 | 与安装界面相同 | Same as installer | インストールと同じ |
| `STAGE_VIEW_INSTALL` | 安裝 | 安装 | Installer | インストール |
| `STAGE_VIEW_UNINSTALL` | 解除安裝 | 卸载 | Uninstaller | アンインストール |

選單的項目依序是「與安裝畫面相同」、目前選擇的檔名（有選擇圖片時）、「無」、「選擇圖片…」。「無」和「選擇圖片…」使用現有的文字。打勾的項目是目前的設定。

## 6. 測試

- 表單：三種設定從設定檔讀取後再寫回都相同。移除背景圖之後是 `Same`。
- 預覽（`stage.rs`）：
  - 上表的四種情況各畫一次，檢查尺寸和背景的顏色，淺色和深色都要有。
  - `Plain` 的解除安裝預覽是 10:7，而 `StageDone::aspect` 仍然是設定的比例。
  - 預覽安裝畫面時，解除安裝的圖片無法使用也傳回錯誤。沒有安裝畫面的背景圖時不讀取它。
  - 切換預覽的畫面時不重新處理圖片。
- 子頁（`stage_page.rs`）：
  - 選單的項目和打勾的項目，三種設定各一次。
  - 沒有背景圖時三個選單不能按，也不能透過 `choose_stage` 設定。
  - 每一種選擇之後預覽的畫面，以及內容沒有改變時不切換。
  - 切換預覽的畫面時各要求一次，回到填資料頁後縮圖是安裝畫面。
  - 選擇失敗時表單不改變，錯誤顯示檔名。
  - 拖放圖片的四種情況（預覽安裝或解除安裝，有背景圖或沒有）。判斷寫成 `App` 的函式，才能測試。
  - Tab 的順序。
  - 現有的重疊和文字寬度的測試加入新的項目。切換鈕的文字寬度依照新的寬度檢查。
  - `Plain` 時選擇比例，寫進表單的是選擇的比例。
- 現有的測試因為版面改變而需要修改時，在回報中逐項說明。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p packager
cargo build --release --locked -p packager -p stub
```

## 不要做的事

- 不要修改 `stub`、`builder`、`payload`、`ui` 和文件。
- 不要開啟視窗。截圖由審查的人處理。
- 不要新增相依套件。
- 不要執行 `git commit`、`git stash`、`git reset` 或切換分支。
- 單子沒有寫到、需要自行判斷的地方，在回報中逐項列出。
