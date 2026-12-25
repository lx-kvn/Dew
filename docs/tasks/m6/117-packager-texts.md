# 117：打包工具的文字改用翻譯表

- 狀態：完成（commit 訊息開頭為「feat(packager): 打包工具的文字改用翻譯表」）
- 危險區：否。只修改打包工具的畫面和文字
- 建議模型：Sonnet
- 審查：Opus＋使用者看截圖
- 依賴：112
- 相關：路線圖「多語系」、`117-packager-strings.tsv`

## 背景

打包工具的文字目前直接寫在程式裡。這張單把它們改從翻譯表取得，並讓版面依照文字的寬度調整。語言預設仍然是繁體中文，118 和 119 完成後才能由使用者選擇。

文字和翻譯在同一個資料夾的 `117-packager-strings.tsv`，一共 86 句。欄位以 tab 分隔，`\n` 兩個字元代表換行，其他的反斜線是文字本身。

## 要做什麼

### 1. 新增 `crates/packager/src/texts.rs`

以 `ui::texts!` 建立翻譯表，內容逐字照 tsv，常數名稱是 id 的大寫。不可以自行修改文字，發現問題時在回報中列出。加上測試 `翻譯表沒有問題`，內容是 `ui::i18n::problems(ALL)` 為空。

### 2. 傳入語言

- `view::App::new(dpi, dark, lang: Lang)`，`App` 新增 `pub lang: Lang`。
- `view::Fonts::new(dw, lang: Lang)`，語言標記使用 `lang.locale()`。
- `main.rs` 新增不公開的參數 `--lang <zh-TW|zh-CN|en|ja>`，供截圖和手測使用。沒有這個參數或值不正確時使用 `Lang::ZhTw`。以 `window::run` 的新參數傳入。
- `window.rs` 需要語言時從 `App` 讀取。在背景執行緒讀取檔案或製作時，先取得 `lang` 再傳進去。

### 3. 換用翻譯表

- `view.rs` 的五個 `LABEL_*` 常數和 `FIELDS` 改用 `Text`。`FIELDS` 的型別是 `[(Text, f32); 4]`。
- `view.rs` 所有畫在畫面上的中文改用翻譯表。
- `make.rs` 的 `friendly`、`friendly_config`、`io_reason` 和 `run` 新增 `lang` 參數。說明和系統原因是兩句話，以 `with_reason` 組合。英文在兩句之間加一個空格，其他語言直接相接。系統原因是空的時候，結尾不可以留下空格。
- `form.rs` 的 `ConflictError` 刪除 `Display`，改為 `pub fn text(&self, lang: Lang) -> String`。
- `form.rs` 新增 `pub fn id_error_text(e: &IdError, lang: Lang) -> String`，對應 `id_err_*`。字數上限和下限使用 `builder` 的常數，沒有公開的話就在 `builder/src/id.rs` 和 `lib.rs` 公開。
- `version_warning` 改為回傳 `bool`，畫面使用 `VERSION_NOT_COMPARABLE`。`builder` 的常數保留給命令列使用。
- `dialog.rs` 的四個函式新增 `lang` 參數。標題和檔案類型的名稱用 `HSTRING` 保存，必須活到對話方塊關閉。
- `main.rs` 的 `fatal` 使用 `FATAL_WINDOW`，後面不再附上錯誤的原文。改為附上 Windows 的錯誤碼，格式是 `(0x80070005)`，前面加一個空格。

`{app}` 是 `PRODUCT_NAME`。`ERR_STUB` 的 `{p}` 是 `Dew.exe`，由 `PRODUCT_NAME` 組成。

不翻譯的內容是 `expect` 和 `unreachable!` 的訊息、注釋、測試，以及 `format_size` 的單位。`builder` 和 `payload` 的 `Display` 都不修改。

### 4. 版面依照文字調整

版面函式仍然不使用 DirectWrite，寬度沿用 `est_text_w` 估計。

| 位置 | 修改 |
|---|---|
| `empty_buttons`、`done_layout`、`fail_layout`、`layout_with` | 新增 `lang` 參數，按鈕寬度依照該語言的文字計算 |
| 「選擇其他資料夾」（`reset_rect`） | 左緣不變，寬度是文字的估計寬度加 32，最少 116 |
| 「製作安裝檔」（`make_rect`） | 右緣不變，寬度是文字的估計寬度加 32，最少維持現在的寬度 |
| 底下的資料夾資訊（`info_rect`） | 左緣是「選擇其他資料夾」的右緣加 12，右緣是「製作安裝檔」的左緣減 12 |
| 「進階」的點擊範圍和文字 | 寬度依照文字計算，最少維持現在的寬度 |
| 「套用圓角」的文字範圍 | 右緣由 160 改為 184 |
| 開關那一整列（`switch_row`） | 右緣改為文字的估計右緣加 4，不小於 160，不大於 184 |
| 圖示下方的小字（`note_rect`） | 左緣改為 16，右緣改為 176 |

繁體中文的按鈕和文字位置要和現在相同，只有資料夾資訊的置中範圍可以改變。如果估計的寬度讓繁體中文的按鈕變寬，就在回報中列出，不要自行更改公式。

### 5. 按鈕文字的垂直位置

打包工具的格式以 `DWRITE_PARAGRAPH_ALIGNMENT_CENTER` 置中，基線會隨使用的字型改變。`Fonts::new` 的 `button`、`body`、`field`、`note`、`label` 和 `title` 傳入固定的行高和基線，行高是字級的 1.27 倍，基線是字級的 1.0156 倍。英文的 `button` 基線再減 0.5 DIP。`arrow`、`error`、`msg` 和 `hint` 維持不變。

## 要改的檔案

- `crates/packager/src/texts.rs`（新增）
- `crates/packager/src/view.rs`、`window.rs`、`make.rs`、`form.rs`、`dialog.rs`、`main.rs`
- `crates/builder/src/id.rs`、`lib.rs`：只在需要公開字數的常數時修改

另一個模型正在同時修改 `crates/stub/`。不要讀寫 `crates/stub/` 的檔案，也不要還原不是自己修改的檔案。

## 測試

現有測試比對的繁體中文改成翻譯表的文字，不可以刪除或放寬。另外新增以下測試：

| 測試 | 內容 |
|---|---|
| `按鈕在四種語言都不重疊也不超出視窗` | 四種語言、每一種 `Page`、`adv_open` 兩種值。`layout_with` 的矩形兩兩不重疊，並且在視窗內。原本就允許重疊的組合沿用現有測試的條件 |
| `按鈕放得下文字` | 四種語言的每個按鈕，以 DirectWrite 量出的文字寬度加 16 不大於按鈕寬度 |
| `一行的文字放得下` | 四種語言，以 DirectWrite 量出 `VERSION_NOT_COMPARABLE`、`ROUND`、`SCOPE_MACHINE`、`SCOPE_CHANGE`、`NO_ICON`、`EXE_NO_ICON`、`ICON_UNREADABLE` 和五個欄位的標籤，不大於各自的範圍 |
| `提示不超過兩行` | 四種語言的 `ID_HINT_EMPTY`、`ID_HINT`、`CONFLICT_HINT`（`{p}` 是 `Haze 2`）和每一種 ID 的錯誤 |
| `英文的錯誤和原因之間有空格` | 英文的 `ReadSource` 加上存取被拒是 `“a.txt” in the source folder couldn’t be read. Access was denied.`，原因不明時結尾沒有空格 |
| `每一種錯誤在四種語言都沒有留下占位符` | `BuildError`、`ConfigError`、`ConflictError` 和 `IdError` 的每一種 |

放不下時不要縮短翻譯，也不要縮小字級。在回報中列出放不下的文字和差距，並先讓該項測試保持失敗。

## 要跑的指令

```
cargo fmt -p packager -p builder --check
cargo clippy -p packager -p builder --all-targets --locked -- -D warnings
cargo test --locked -p packager
cargo test --locked -p builder
```

## 不要做的事

- 不要製作歡迎視窗、語言選單和設定檔。
- 不要執行產生的安裝檔。可以執行 `Dew.exe` 檢查畫面，但是只能關閉自己啟動的行程。
- 不要使用 runas，不要寫入登錄表。
- 不要 commit，也不要推送。
- 單子沒有寫到而需要自行判斷的地方，在回報中逐項列出。

## 結果

「選擇其他資料夾」按鈕依照文字寬度計算後，繁體中文由 116 變成 123 DIP，資料夾資訊的左緣因此往右移 7 DIP。簡體中文、深色模式，以及製作中、完成和失敗頁的截圖尚未檢查，併入任務單 120。
