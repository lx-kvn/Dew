# 065：顏色改為依用途分組，並符合對比標準

- 狀態：完成（commit 見 `docs/tasks/README.md`）
- 危險區：否（只改顏色）
- 建議模型：DeepSeek V4.1 Flash（OpenCode 的 `build`）
- 審查：Opus 審查 diff 和截圖
- 依賴：062
- 相關：ADR-0014

## 要做什麼

依照 ADR-0014 修改 `crates/ui/src/color.rs` 的 `Theme`，並把安裝檔和打包工具裡每一個用到顏色的地方，改成依用途取用新的欄位。

### `Theme` 的欄位

修改後的 `Theme` 有下列欄位，順序照這張表：

| 欄位 | 淺色 | 深色 | 說明 |
|---|---|---|---|
| `bg` | 不變 | 不變 | 視窗背景 |
| `text` | `0x1d1d1f` | `0xf5f5f7` | 主要文字 |
| `sub` | `0x6e6e73` | `0x98989d` | 說明、版本、路徑 |
| `tertiary` | `0x86868b` | `0x8e8e93` | 箭頭、關閉鈕等圖示。取代原本的 `arrow` 和 `close` |
| `accent` | `0x0071e3` | `0x0071e3` | 主要按鈕底色、焦點框、資訊符號 |
| `accent_hover` | `0x0062c4` | `0x0a6fd8` | 主要按鈕滑過時 |
| `accent_text` | `0x0066cc` | `0x409cff` | 連結色的文字 |
| `progress` | `0x0071e3` | `0x409cff` | 進度條 |
| `track` | 不變 | 不變 | 進度條的軌道 |
| `success` | `0x2e9e4a` | `0x2e9e4a` | 成功符號的底色 |
| `success_text` | `0x1e7f37` | `0x30d158` | 成功的文字 |
| `warning` | `0xdd6e00` | `0xdd6e00` | 警告符號的底色 |
| `warning_text` | `0xb25000` | `0xff9f0a` | 警告的文字 |
| `danger` | `0xd70015` | `0xd70015` | 錯誤符號的底色 |
| `danger_text` | `0xd70015` | `0xff6961` | 錯誤的文字 |
| `neutral` | `0x6e6e73` | `0x8e8e93` | 使用者自己取消時的符號底色 |
| `hover`、`btn2`、`btn2_hover`、`box_bg`、`box_border` | 不變 | 不變 | 照舊 |

`green`、`red`、`orange`、`arrow`、`close` 這五個欄位刪除。每個欄位上方用一行注釋寫出它的用途，內容照上表的「說明」欄。

### 改寫的規則

每一個原本用到顏色的地方，依照它畫的是什麼來選欄位：

- 畫文字時，原本的 `red` 改用 `danger_text`，`orange` 改用 `warning_text`，`green` 改用 `success_text`。
- 畫圓圈、底色、圖形時，原本的 `red` 改用 `danger`，`orange` 改用 `warning`，`green` 改用 `success`。
- 原本的 `arrow` 和 `close` 改用 `tertiary`。
- 進度條已完成的部分，原本用 `accent` 的改用 `progress`。按鈕、焦點框、資訊符號仍然用 `accent`。

`crates/stub/src/ui/view.rs` 已經確認的對應如下：

| 位置 | 原本 | 改成 |
|---|---|---|
| 結果符號 `Glyph::Check` 的底色 | `t.green` | `t.success` |
| 結果符號 `Glyph::Cross` 的底色 | `t.red` | `t.danger` |
| 結果符號 `Glyph::Stopped` 的底色 | `t.sub` | `t.neutral` |
| 結果符號 `Glyph::Bang` 的底色 | `t.orange` | `t.warning` |
| 結果符號 `Glyph::Info` 的底色 | `t.accent` | 不變 |
| 降版警告的文字 | `t.orange` | `t.warning_text` |
| 拖曳頁的箭頭 | `t.arrow` | `t.tertiary` |
| 關閉鈕沒有滑過時 | `t.close` | `t.tertiary` |
| 進度條已完成的部分 | `t.accent` | `t.progress` |

`crates/packager/src/view.rs` 有 `t.red` 9 處、`t.orange` 2 處、`t.green` 1 處，另外有進度條和其他用到 `accent` 的地方。實作時依照上面的規則逐處判斷，並在回報中列出每一處的行號、畫的是什麼，以及改成哪個欄位。

### 測試

在 `crates/ui/src/color.rs` 新增 `#[cfg(test)] mod tests`，內含下列兩個輔助函式和測試：

```rust
/// WCAG 2.1 的相對亮度。
fn luminance(c: D2D1_COLOR_F) -> f32
/// WCAG 2.1 的對比值，結果介於 1 和 21 之間。
fn contrast(a: D2D1_COLOR_F, b: D2D1_COLOR_F) -> f32
```

相對亮度的公式是：每個色版 `x`（0～1）在 `x <= 0.04045` 時是 `x / 12.92`，否則是 `((x + 0.055) / 1.055)^2.4`，三個色版再以 0.2126、0.7152、0.0722 加權相加。對比值是（較亮的亮度 + 0.05）除以（較暗的亮度 + 0.05）。

| 測試名稱 | 對 `LIGHT` 和 `DARK` 各檢查 |
|---|---|
| `對比_黑白是21` | `contrast(hex(0x000000,1.0), hex(0xffffff,1.0))` 與 21 的差小於 0.01 |
| `文字對背景和清單框至少4點5` | `text`、`sub`、`accent_text`、`success_text`、`warning_text`、`danger_text` 對 `bg` 和 `box_bg` 都不小於 4.5 |
| `圖示對背景至少3` | `tertiary`、`accent`、`success`、`warning`、`danger`、`neutral` 對 `bg` 不小於 3.0 |
| `符號底色上的白色至少3` | 白色對 `success`、`warning`、`danger`、`neutral` 不小於 3.0 |
| `主要按鈕上的白字至少4點5` | 白色對 `accent` 和 `accent_hover` 不小於 4.5 |
| `進度條對軌道至少3` | `progress` 對 `track` 不小於 3.0 |

實作前先用公式算過表中的值。如果有任何一項不通過，停下來回報是哪一個值，不要自己改顏色。

## 要改的檔案（不在這裡的不要碰）

- `crates/ui/src/color.rs`
- `crates/stub/src/ui/view.rs`
- `crates/packager/src/view.rs`
- `crates/packager/src/window.rs`（只有在用到被刪除的欄位時才改）
- 這張單、`docs/tasks/README.md`

## 做完長什麼樣子

- `Theme` 只有上表的欄位，舊的五個欄位已刪除，整個 workspace 沒有任何地方用到它們。
- 上面的六個測試存在而且通過，原有的測試全部通過。
- 安裝檔的截圖 01～34 和打包工具的截圖都重新產生，交給 Opus 看。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
cargo run --release --example ui_shots -p stub -- ../實驗/065-輸出/stub
```

打包工具如果有截圖的範例程式，也一併執行，輸出到 `../實驗/065-輸出/packager`，並在回報中寫出執行的指令。

## 審查重點

- 每一處文字都改用 `*_text` 的欄位，每一處圖形都改用不帶 `_text` 的欄位，沒有混用。
- 顏色值與 ADR-0014 逐一相同。
- 測試的公式正確，而且沒有為了通過而放寬標準。

## 不要做的事

- 不要修改表中沒有列出的顏色值。
- 不要修改版面、文字或動畫。
- 不要加 `#[allow(...)]`。
- 單子沒有寫到、需要自行判斷的地方，在回報中逐項列出，不可以默默決定。

## 結果

程式由 DeepSeek V4.1 Flash 實作，Opus 審查 diff 與截圖 04、07（深色）、26。五個指令全部通過，截圖輸出到 `../實驗/065-輸出/stub`，共 68 張。打包工具沒有截圖的範例程式，所以沒有產生打包工具的截圖。

實作的模型回報了下列自行判斷的地方，Opus 都同意：

1. 沒有變更值的欄位，用途注釋由實作的模型依實際用途補寫。
2. 打包工具「進階」的箭頭與文字原本共用一個顏色變數。本次拆成兩個變數，箭頭用 `danger`，文字用 `danger_text`。
3. 打包工具欄位的錯誤外框屬於圖形，所以使用 `danger`。
4. 焦點框、主要按鈕和開關的軌道仍然使用 `accent`，只有進度條改用 `progress`。
5. 原本以 `sub` 畫的捲動條、虛線框和下拉箭頭沒有改成 `tertiary`。`sub` 的值變深後仍然清楚，所以維持原狀。
6. 安裝檔拖曳時的殘影仍然使用 `text`。
7. 目前沒有畫面使用 `accent_text`，所以本次只新增欄位。
