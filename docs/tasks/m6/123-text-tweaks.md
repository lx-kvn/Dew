# 123：檔案說明改用英文、更新畫面的進度往下移、縮短歡迎視窗的說明

- 狀態：完成（commit 訊息開頭為「feat: 檔案說明改用英文並調整兩處畫面」）
- 危險區：否。不改 `builder` 寫入檔案的流程，只改一段文字
- 建議模型：Sonnet
- 審查：Opus＋使用者看截圖
- 依賴：119、120、122
- 相關：ADR-0012、任務單 120 的「要由使用者決定的事」

## 要做什麼

使用者在任務單 120 的手測之後決定了三件事：

1. 安裝檔的「檔案說明」一律使用英文「<名稱> Setup」。這段文字在製作安裝檔時寫入，不能跟隨安裝的人的語言。
2. 更新中的畫面裡，版本文字和進度文字太接近，進度要往下移。
3. 歡迎視窗的說明文字換行後第二行很短，要縮短文字。

## 要改的檔案

- `crates/builder/src/lib.rs`、`crates/builder/src/tests.rs`
- `crates/stub/src/ui/view.rs`
- `crates/packager/src/texts.rs`，以及 `crates/packager/src/view.rs` 的測試

## 1. 檔案說明

`crates/builder/src/lib.rs` 的 `format!("{} 安裝工具", manifest.app_name)` 改成 `format!("{} Setup", manifest.app_name)`。`tests.rs` 裡三處「DewTest 安裝工具」改成「DewTest Setup」。

## 2. 更新畫面的進度

繪製進度的位置目前固定從 `y = 306.0` 開始。改成下列規則：

- `version_labels()` 是 `Some` 時，`y` 是 322.0。升級、重新安裝、降版和比不出新舊都屬於這種情況。
- `version_labels()` 是 `None` 時，`y` 維持 306.0。全新安裝和解除安裝的畫面不變，「復原」按鈕的位置也不變。

進度條仍然在 `y + 22.0`。把位置寫成一個回傳 `f32` 的方法 `progress_y(&self)`，繪製時使用它，測試也使用它。

進度條往下移之後，會和降版警告（340～358）在同一個位置。警告的透明度目前是 `a * (1.0 - bar_vis)`，改成 `a * (1.0 - 2.0 * bar_vis)`，並限制在 0 以上，讓警告在進度條明顯出現之前就消失。

確認 `draw_scope` 在進度出現時的透明度。如果勾選框和移動後的進度條會同時清楚顯示而重疊，停下來回報。

## 3. 歡迎視窗的說明

`WELCOME_DROP_HINT` 只改繁體中文和簡體中文，英文和日文不變。

- 繁體中文是「也可以拖入 App 的資料夾或 .dew.json 設定檔。」
- 簡體中文是「也可以拖入应用的文件夹或 .dew.json 配置文件。」

以 `fonts.hint` 量寬度。任何一句比 `hint_rect()` 寬時，兩種語言都拿掉「的」，成為「也可以拖入 App 資料夾或 .dew.json 設定檔。」和「也可以拖入应用文件夹或 .dew.json 配置文件。」。拿掉之後還是放不下時停下來回報。

## 測試

| 測試 | 內容 |
|---|---|
| 現有的檔案說明測試 | 預期值改成「DewTest Setup」 |
| `有版本文字時進度往下移` | 升級的 `progress_y()` 是 322，全新安裝和解除安裝是 306 |
| `歡迎視窗的中文說明只有一行` | 繁體中文和簡體中文的 `WELCOME_DROP_HINT` 寬度不超過 `hint_rect()` 的寬度 |

## 做完長什麼樣子

截圖放在 `../實驗/多語系截圖/123/`。修改之前和之後，為四種語言以 `--scale 1.25` 各產生一份，資料夾命名為 `修改前-<語言>` 和 `修改後-<語言>`。

- 只有升級、重新安裝、降版和比不出新舊的進行中畫面有改變。其他畫面逐張相同。
- 長名稱另外產生一份，使用 `--lang en --name "Contoso Creative Studio Professional Edition 2026"`，確認進度文字和版本文字沒有相碰。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
python -X utf8 ../實驗/多語系截圖/fulltest.py
cargo run --release --locked --example ui_shots -p stub -- <資料夾> --lang zh-TW --scale 1.25
```

## 不要做的事

- 不要執行任何安裝檔、解除安裝程式或打包工具，不要觸發權限確認視窗，不要使用 `runas` 或 `--cleanup`。
- 不要讀寫 `HKLM` 和 `Program Files`。
- 不要修改 ADR 和路線圖，由 Opus 處理。
- 不要 commit。

單子沒有寫到、需要自行判斷的地方，要在回報中逐項列出。

## 結果

- 2026-12-25 完成。完整測試列出 914 個，通過 913 個，略過 1 個。
- 截圖只有升級的進行中畫面改變，長名稱的進度文字也沒有碰到版本文字。
- 歡迎視窗的說明在繁體中文寬 252 DIP，簡體中文寬 259.6 DIP，欄寬是 276 DIP。兩句都保留「的」，並且在實際的視窗中只有一行。
- 降版警告的淡出是動畫，還沒有在實際的視窗中看過。
