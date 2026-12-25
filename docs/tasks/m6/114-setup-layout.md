# 114：修正安裝畫面在四種語言下的排版

- 狀態：待做
- 危險區：否。只修改畫面和截圖工具
- 建議模型：Sonnet
- 審查：Opus＋使用者看截圖
- 依賴：113
- 相關：路線圖「多語系」、實驗 15 的 README 和 `changes.patch`

## 背景

實驗 15 在複本上修正過大部分的排版問題，並量測過結果。`experiments/15-i18n-shots/changes.patch` 裡的 `balanced_width`、`tr_fit`、`cluster_ends` 和 `gfx.rs` 的行高可以直接參考。複本以字串 id 查表，正式的程式使用 113 的 `Text` 和 `trf`，所以要改寫呼叫的方式。`record`、`layout_report`、環境變數和其他只供實驗使用的部分不要搬進來。

## 要做什麼

### 1. 固定行高和基線

`Fonts::new` 的單行格式一律傳入 `line` 參數：

| 格式 | 行高 | 基線 |
|---|---|---|
| `label`、`sub`、`title`、`list` | 字級 × 1.27 | 字級 × 1.0156 |
| `button`（英文） | 32 | 20.5 |
| `button`（其他語言） | 32 | 21 |
| `msg` | 維持 21 | 維持 16 |

`draw_button` 的文字框改為和按鈕相同，移除固定下移 8 DIP 的處理。英文的 20.5 是使用者比較對照圖之後選定的位置。旁邊的注釋要說明原因，小寫字母集中在下半部，和其他語言使用相同的基線時看起來偏下。

### 2. 名稱太長時只縮短名稱

新增兩種縮短方式，並以 `fn trf_fit(&self, t: Text, args: &[(&str, &str)], key: &str, keep: Keep, f: &IDWriteTextFormat, max_w: f32) -> String` 取得文字。整句放得下時，結果和 `trf` 相同。

```rust
/// 名稱放不下時保留哪一部分。
enum Keep {
    /// 保留開頭，例如「Northwind Photo…」。
    Start,
    /// 保留開頭和結尾，例如「企業級跨平台…專業版 2」。
    Ends,
}
```

- `Ends` 以字元叢集為單位。總共保留 k 個叢集時，結尾保留 `min(k / 2, 6)` 個，但是 k 大於 0 時至少 1 個，其餘保留在開頭。
- 「…」的前面和後面不留空白。
- 切割位置在 DirectWrite 的叢集邊界，並以二分搜尋取得放得下的最大 k。
- 一個叢集也放不下時，名稱只顯示「…」。

使用的位置如下。沒有列出的文字不縮短。

| 文字 | `key` | 方式 | 寬度上限 |
|---|---|---|---|
| 所有結果頁的標題 | 標題中的 `n`、`p` 或 `existing` | `Start` | 520 |
| `TITLE_CONFLICT` | `existing` | `Ends` | 520 |
| 進度文字 | `n` | `Start` | 320 |
| `INSTALL_TO` 按鈕 | `p` | `Ends` | 300 |

完成頁的「開啟」按鈕維持現在的做法，放不下時使用 `OPEN_APP`。

### 3. 內文各行的寬度接近

- 內文換行時，使用不增加行數的最小寬度。做法照複本的 `balanced_width`。
- 寬度在建立頁面時計算一次，存在 `Info` 的新欄位。繪製時只讀取這個欄位，不可以重新計算。
- 內文的高度和按鈕的位置不可以改變。行數相同，所以高度也相同。

### 4. 等待權限時不顯示已經安裝的版本

`draw_drag` 在 `self.waiting` 是 `true` 時不畫右欄的「已安裝 0.2.0」，左欄的版本照常顯示。

### 5. 英文介面中的漢字

- 在 `crates/ui/src/i18n.rs` 新增 `pub fn font_locale(lang: Lang) -> &'static str`。繁體中文、簡體中文和日文回傳 `lang.locale()`。英文依照 Windows 的地區格式決定。
- 另外新增可以單獨測試的 `fn han_locale(name: &str) -> &'static str`，不分大小寫，規則如下。`zh-TW`、`zh-HK`、`zh-MO` 和 `zh-Hant` 開頭的名稱回傳 `zh-tw`。其他 `zh` 開頭的名稱回傳 `zh-cn`。`ja` 開頭的名稱回傳 `ja-jp`。其他名稱和讀取失敗時回傳 `en-us`。
- `zh` 和 `ja` 必須是完整的語言，也就是名稱相同或後面接著 `-`。
- 地區格式以 `GetUserDefaultLocaleName` 讀取。
- `stub` 的 `Fonts::new` 改用 `font_locale(lang)`。

### 6. 截圖工具

`examples/ui_shots.rs` 新增以下參數，`Shooter::new` 新增對應的參數：

- `--scale <1|1.5|2>`，預設是 2。
- `--name <名稱>`，取代所有畫面的程式名稱「Haze」。撞名頁的資料夾名稱也使用它，改裝的資料夾是名稱後面加上「 2」。

## 要改的檔案

- `crates/ui/src/i18n.rs`
- `crates/stub/src/ui/gfx.rs`、`view.rs`、`shots.rs`
- `crates/stub/examples/ui_shots.rs`

## 測試

| 測試 | 內容 |
|---|---|
| `漢字字型_依地區格式` | 上面規則的每一類各一個名稱，另外包含空字串和 `zha-Latn` |
| `名稱放得下時不縮短` | 四種語言，名稱「Haze」，`trf_fit` 和 `trf` 相同 |
| `長名稱的標題保留完整的結果` | 四種語言，40 個字元的英文名稱，標題寬度不超過 520，並包含翻譯在名稱前後的全部文字 |
| `安裝到按鈕保留結尾的編號` | 20 個漢字加「 2」的名稱，按鈕文字包含「…」，名稱的部分以「 2」結尾，寬度不超過 300 |
| `縮短時不切開代理對` | 全部是 emoji 的長名稱，兩種方式的結果都不含 U+FFFD，結果中的每個 emoji 都完整 |
| `內文的寬度不增加行數` | 四種語言的每一段內文，新寬度的行數和 400 相同，而且不大於 400 |
| `按鈕的基線` | 英文是 20.5，其他語言是 21，以 `GetLineMetrics` 讀取 |

原有的測試不可以刪除或放寬。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p ui
cargo test --locked -p stub --lib ui:: -- --test-threads=1
```

## 不要做的事

- 不要處理中文和日文在詞中間換行的問題。
- 不要調整版本文字和進度文字的位置。兩者的行框重疊約 2 DIP，筆畫沒有重疊。
- 不要修改翻譯表。
- 不要執行安裝檔或解除安裝程式，不要使用 runas，不要使用 `--cleanup`。
- 不要 commit，也不要推送。
- 單子沒有寫到而需要自行判斷的地方，在回報中逐項列出。
