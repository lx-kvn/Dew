# 186：打包工具的檔案類型欄位

- 狀態：完成（`feat(packager): 新增可開啟的檔案類型欄位`）
- 危險區：否。登錄表由任務單 182、183 處理，這張單只修改打包工具的畫面和設定檔的內容
- 建議模型：DeepSeek，沒有回應時改用 Sonnet
- 審查：Opus。特別確認設定檔中的類型名稱不會遺失，以及內容不正確時無法製作
- 依賴：181
- 相關：ADR-0022 第 3 節、[Issue 3](https://github.com/lx-kvn/Dew/issues/3)

## 要做什麼

打包工具的「進階」新增「可開啟的檔案類型」輸入框，位置在「加入 PATH 的執行檔」和「建立桌面捷徑」之間。使用者在 2026-12-29 選擇了雛形中的「一個輸入框」。打包的人在同一個輸入框填寫所有的副檔名，例如 `.haze, .hzt`。

展開「進階」之後，視窗的內容高度從 788 增加到 886。較小的螢幕會放不下，由下一張單加入捲動，這張單不處理。

## 要改的檔案

- `crates/packager/src/form.rs`
- `crates/packager/src/view.rs`
- `crates/packager/src/window.rs`
- `crates/packager/src/texts.rs`

不可以修改其他檔案。`payload` 已經有 `normalize_ext`、`check_file_types`、`FileType`、`FileTypeError` 和 `MAX_FILE_TYPES`，直接使用即可。

## 1. `form.rs`

新增錯誤的型別：

```rust
/// 「可開啟的檔案類型」不能使用的原因。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileTypesError {
    /// 不是正確的副檔名。內容是使用者輸入的那一段文字。
    Bad(String),
    /// 由系統執行的副檔名。內容不含開頭的點。
    Blocked(String),
    /// 重複的副檔名。內容不含開頭的點。
    Duplicate(String),
    /// 數量超過上限。
    TooMany,
}
impl FileTypesError {
    pub fn text(&self, lang: Lang) -> String;
}
```

`Form` 的 `file_types: Vec<FileType>` 換成下列兩個欄位：

- `file_types_text: String`，內容是輸入框中的文字，依照使用者輸入的樣子保存。
- `file_type_names: Vec<FileType>`，內容是開啟設定檔時的檔案類型，只用來查詢類型名稱，開啟之後不再修改。

`Form::new` 有設定檔時，`file_types_text` 是每一項的副檔名加上開頭的點，再以「, 」連接，例如 `.haze, .hzt`。沒有設定檔時是空字串。

新增下列方法：

```rust
pub fn file_types_text(&self) -> &str;
pub fn set_file_types(&mut self, s: &str);
/// 把輸入框的文字整理成檔案類型的清單。
fn parse_file_types(&self) -> Result<Vec<FileType>, FileTypesError>;
pub fn file_types_error(&self) -> Option<FileTypesError>;
```

`parse_file_types` 的步驟如下。

1. 以空白字元和 `,`、`，`、`、`、`;`、`；` 分隔文字，略過空的段落。空白字元使用 `char::is_whitespace` 判斷，所以包含全形空格。
2. 內容只有一個 `.` 的段落也略過，因為使用者正在輸入下一個副檔名。
3. 依序處理每一段。先呼叫 `normalize_ext`，任何錯誤都傳回 `Bad(這一段的原文)`。
4. 從 `file_type_names` 尋找相同的 `ext`，找到時使用它的 `name`，找不到時 `name` 是 `None`。
5. 每加入一項就對目前的清單呼叫 `check_file_types`，並依照下表轉換錯誤。這樣可以依照輸入的順序顯示第一個錯誤。

| `FileTypeError` | 傳回的錯誤 |
|---|---|
| `TooMany` | `TooMany` |
| `BlockedExt(e)` | `Blocked(e)` |
| `DuplicateExt(e)` | `Duplicate(e)` |
| `EmptyExt`、`ExtTooLong(_)`、`BadExt(_)`、`BadName(_)` | `Bad(這一段的原文)` |

`can_make` 增加 `file_types_error().is_none()` 的條件。`build_config` 使用 `parse_file_types` 的結果，錯誤時傳回 `None`。

使用者刪除一個副檔名再重新輸入時，設定檔中的類型名稱仍然會使用。使用者換成其他副檔名時，新的項目沒有名稱，由安裝檔產生。

## 2. `texts.rs`

依照檔案中既有的格式新增下列文字，內容不可以修改。

| 名稱 | 繁體中文 | 簡體中文 | 英文 | 日文 |
|---|---|---|---|---|
| `FIELD_FILE_TYPES` | 可開啟的檔案類型 | 可打开的文件类型 | File types the app can open | 開くことができるファイルの種類 |
| `FILE_TYPES_EXAMPLE` | 例如 .haze, .hzt | 例如 .haze, .hzt | For example, .haze, .hzt | 例: .haze, .hzt |
| `FILE_TYPES_HINT` | 其他 App 已開啟此類型的檔案時，不變更使用者的預設 App。 | 其他应用已打开此类型的文件时，不更改用户的默认应用。 | If another app already opens a file type, the user’s default app isn’t changed. | 別のアプリで開くように設定されている場合、既定のアプリは変更されません。 |
| `FILE_TYPES_ERR_BAD` | 「{e}」不是正確的副檔名。 | “{e}”不是正确的扩展名。 | “{e}” isn’t a valid file extension. | 「{e}」は正しい拡張子ではありません。 |
| `FILE_TYPES_ERR_BLOCKED` | 無法使用「.{e}」，此類型的檔案由系統執行。 | 无法使用“.{e}”，此类型的文件由系统运行。 | “.{e}” can’t be used because Windows runs this type of file. | 「.{e}」は Windows が実行する種類のファイルのため、使用できません。 |
| `FILE_TYPES_ERR_DUPLICATE` | 「.{e}」重複。 | “.{e}”重复。 | “.{e}” is listed more than once. | 「.{e}」が重複しています。 |
| `FILE_TYPES_ERR_MANY` | 檔案類型最多 {n} 項。 | 文件类型最多 {n} 项。 | You can add up to {n} file types. | ファイルの種類は {n} 個まで追加できます。 |

`{n}` 使用 `MAX_FILE_TYPES`。

## 3. `view.rs`

版面的位置如下。「建立桌面捷徑」和它下面的項目都往下移 98。

| 項目 | 位置 |
|---|---|
| `file_types_label_y()` | 600 |
| `file_types_box()` | `field_box(file_types_label_y())`，也就是 y 620 到 650 |
| `file_types_edit_rect()` | 框的內部，計算方式和 `adv_edit_rect` 相同 |
| `file_types_hint_rect()` | `rect(FIELD_X, 654.0, FIELD_R, 686.0)`，最多兩行 |
| `desktop_row()` | y 698 到 722 |
| `scope_machine_row()` | y 734 到 758 |
| `scope_changeable_row()` | y 770 到 794 |
| `ADV_EXTRA` | 406 |
| `form_height(true)` | 886 |

- 這個輸入框是第 6 個，編號是 5。`field_text(5)` 傳回 `file_types_text`，`user_typed(5, ..)` 呼叫 `set_file_types`。編號 4 維持備用資料夾名稱。兩個函式的 `match` 都要明確列出 4 和 5。
- `draw_form` 依照備用資料夾名稱的方式畫標籤、框和提示，並使用相同的淡入淡出。有錯誤時框線是 `t.danger`、寬度 1.5，提示換成錯誤的文字。有焦點時框線是 `t.accent`、寬度 2。
- 兩個輸入框的框線規則相同，可以抽出共用的函式，但是不可以改變其他欄位的畫法。
- `closed_error` 加入 `file_types_error`。收起「進階」而且檔案類型有錯誤時，「進階」顯示為紅色。
- `finish_loading` 在設定檔的 `file_types` 不是空的時候也展開「進階」。
- 展開「進階」時，`tab_stops` 在 `Hit::PathExe` 和 `Hit::Desktop` 之間加入 `Stop::Edit(5)`。`PathExe` 不能按的時候仍然要加入 `Stop::Edit(5)`。

## 4. `window.rs`

- `EDIT_COUNT` 改為 6。`place_edits` 的編號 5 使用 `file_types_edit_rect()`，只在展開「進階」時顯示。
- 輸入框是空的時候，在框內以較淡的顏色顯示 `FILE_TYPES_EXAMPLE`。`Dew.exe` 沒有使用第 6 版的通用控制項，`EM_SETCUEBANNER` 沒有作用，所以要自己畫。
  - 以 `SetWindowLongPtrW(GWLP_WNDPROC)` 替換編號 5 的視窗程序，並保存原本的程序。其他輸入框不替換。
  - 新的程序只處理 `WM_PAINT`。先以 `CallWindowProcW` 呼叫原本的程序，再以 `GetWindowTextLengthW` 確認內容是空的，然後以 `GetDC` 取得 DC、選入輸入框目前的字型、設定透明背景和文字顏色，在輸入框的格式矩形內畫出文字，最後還原字型並釋放 DC。畫之前呼叫 `HideCaret`，畫完呼叫 `ShowCaret`。
  - 其他訊息全部以 `CallWindowProcW` 交給原本的程序。
  - 文字起點要和真正輸入的文字對齊。格式矩形以 `EM_GETRECT` 取得。
  - 文字顏色是目前主題的 `t.sub`，語言是目前的介面語言。這些值和 `EDIT_STYLE` 一樣放在 `Cell` 中，在 `apply_theme` 和 `set_language` 更新。程序不可以借用 `APP` 或 `RES`，因為 `WM_PAINT` 可能在它們借出的時候傳來。
  - 收到編號 5 的 `EN_CHANGE` 時，對輸入框呼叫 `InvalidateRect` 並清除背景。系統的輸入框刪除最後一個字元時會直接畫在畫面上，不一定會傳送 `WM_PAINT`。更換語言和主題時也要重畫。
- 新的 `unsafe` 都要寫 `// SAFETY:`。

## 5. 測試

`form.rs`：

- `檔案類型_分隔的寫法`：`.haze, .hzt`、`haze，hzt`、`.haze、.hzt`、`.haze;.hzt`、`HAZE　.Hzt` 都得到 `haze` 和 `hzt`，而且沒有錯誤。
- `檔案類型_空白和還沒輸入完的點不算錯`：空字串、` , `、`.`、`.haze, .` 沒有錯誤，前三個得到空的清單。
- `檔案類型_錯誤依照輸入的順序`：`.haze, a*b, .exe` 得到 `Bad("a*b")`。`.exe, a*b` 得到 `Blocked("exe")`。`.haze, HAZE` 得到 `Duplicate("haze")`。33 個字元的副檔名得到 `Bad`。33 個不同的副檔名得到 `TooMany`，32 個沒有錯誤。
- `檔案類型_有錯誤時不能製作`：`can_make` 是 `false`，`build_config` 是 `None`，改正之後可以製作。
- `檔案類型_名稱依照副檔名保留`：設定檔有「haze，名稱是 Haze 專案」和「hzt，沒有名稱」。文字改為 `.new, .haze` 之後，結果是沒有名稱的 `new` 和名稱是「Haze 專案」的 `haze`。清空再輸入 `.haze` 之後仍然有名稱。
- 既有的 `設定檔的_file_types_原樣寫回` 必須仍然通過，不修改內容。

`view.rs`：

- 更新既有測試中的位置、高度和 Tab 順序。
- `一行的文字放得下` 加入 `FIELD_FILE_TYPES` 和 `FILE_TYPES_EXAMPLE`，後者的寬度上限是 `file_types_edit_rect()` 的寬度，格式使用 `fonts.field`。
- `提示不超過兩行` 加入 `FILE_TYPES_HINT` 和四種錯誤，`Bad` 和 `Blocked` 的內容使用 `settingcontent-ms`。
- `進階展開時各項不重疊` 和 `進階_收起和展開的版面` 加入新的框和提示。
- `檔案類型的輸入框可以讀寫`：`user_typed(5, ".haze")` 之後，`field_text(5)` 是 `.haze`，`field_text(4)` 沒有改變。
- `設定檔有檔案類型就一開始展開`：展開「進階」，而且 `field_text(5)` 是 `.haze, .hzt`。
- `收起進階時檔案類型錯誤仍然不能製作`：`enabled(Hit::Make)` 是 `false`。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p packager
```

## 做完長什麼樣子

- 上列指令全部通過。
- 展開「進階」可以看到新的欄位。空白時顯示範例，內容錯誤時顯示紅字，而且「製作安裝檔」無法使用。

## 不要做的事

- 不要 commit，不要修改文件。
- 不要加入捲動，也不要改變其他欄位的間距。
- 不要執行會讀寫使用者設定的 `Dew.exe`。手動開啟時一律加上沒有值的 `--settings`。
- 單子沒有寫到而需要自行判斷的地方，在回報中逐項列出。

## 結果（2026-12-29）

- DeepSeek 完成實作，Opus 逐行審查。簡體中文和英文的重複訊息遺漏副檔名前面的點，已經修正，並新增測試檢查四種語言的錯誤訊息。
- 以 release 版開啟七種情況並擷取視窗，包括空白、從設定檔開啟、兩種錯誤，以及清空設定檔的內容。範例文字和輸入的文字對齊，三種語言和深淺色都沒有重疊。簡體中文只以測試確認寬度。
- 單子沒有寫到的部分，實作時的決定是輸入框編號超出範圍時不做任何事。
