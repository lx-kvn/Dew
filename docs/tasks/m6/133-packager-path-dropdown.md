# 133：打包工具的「加入 PATH 的執行檔」下拉選單

- 狀態：完成（`feat(packager): 選擇加入 PATH 的執行檔`）
- 危險區：否
- 建議模型：Sonnet
- 審查：Opus，畫面由使用者確認
- 依賴：130
- 相關：ADR-0017、CONTEXT.md 的「PATH 項目」

## 要做什麼

填資料頁的「進階」新增下拉選單「加入 PATH 的執行檔」。它排在「備用資料夾名稱」下面、兩個開關上面，和頁面上方的欄位使用相同的直向排列。

2026-12-25 曾經先做成左右兩欄。使用者看過實際畫面後認為，它和上方的直向排列不一致，因此改成現在的做法。使用者也比較過以面板顯示「進階」的做法，最後選擇往下展開。展開後的視窗在 1080p、縮放 150% 的螢幕上會超出可用高度。收起「進階」後按鈕就會回到畫面內，而且已經填寫的內容不會消失。

## 要改的檔案

只修改 `crates/packager/src/` 的 `form.rs`、`view.rs`、`window.rs`、`texts.rs`。不要修改 `builder`、`payload`、`stub` 和文件。

## 1. 文字（`texts.rs`）

照抄下表。

| 名稱 | tw | cn | en | ja |
|---|---|---|---|---|
| `FIELD_PATH` | 加入 PATH 的執行檔 | 添加到 PATH 的可执行文件 | Executable to add to PATH | PATH に追加する実行ファイル |
| `PATH_NONE` | 無 | 无 | None | なし |
| `PATH_HINT` | 可從終端機執行此檔案和同一資料夾中的其他執行檔。 | 可从终端运行此文件和同一文件夹中的其他可执行文件。 | This program and others in the same folder can be run from a terminal. | このファイルと、同じフォルダー内の他の実行ファイルをターミナルから実行できます。 |
| `PATH_ERR_MISSING` | 來源資料夾中沒有此檔案。 | 源文件夹中没有此文件。 | This file isn’t in the source folder. | ソースフォルダーにこのファイルがありません。 |
| `PATH_ERR_UNSAFE` | 資料夾名稱含有「;」或「%」，無法加入 PATH。 | 文件夹名称包含“;”或“%”，无法添加到 PATH。 | A folder name contains “;” or “%”, so it can’t be added to PATH. | フォルダー名に「;」または「%」が含まれているため、PATH に追加できません。 |

## 2. 表單（`form.rs`）

`Form.path_exe` 維持私有。新增下列項目。

```rust
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PathError { Missing, Unsafe }

impl PathError { pub fn text(self, lang: Lang) -> &'static str }

impl Form {
    pub fn path_exe(&self) -> Option<&str>
    pub fn set_path_exe(&mut self, exe: Option<&str>)
    pub fn path_error(&self) -> Option<PathError>
}
```

- `Form` 新增私有欄位 `path_ok: bool`。`path_exe` 是 `None`，或 `scan.exes` 含有完全相同的字串時，`path_ok` 是 `true`。`Form::new` 依照掃描結果計算。`set_path_exe` 的值來自掃描結果，所以直接設成 `true`。
- `path_error` 的規則依序如下。
  1. `path_exe` 是 `None` 時傳回 `None`。
  2. `path_ok` 是 `false` 時傳回 `Missing`。
  3. `path_exe` 所在的資料夾、`folder_name()`、去除頭尾空白的 `conflict_folder_name` 之中，任何一個不符合 `payload::path_dir_is_safe` 時傳回 `Unsafe`。`path_exe` 沒有 `/` 時，所在的資料夾是空字串。
  4. 其他情況傳回 `None`。
- `can_make` 加上 `path_error().is_none()`。
- 換主程式不改變 `path_exe`。

## 3. 版面（`view.rs`）

座標的單位是 DIP。所有內容都使用現有欄位的左右邊界，也就是 `FIELD_X` 到 `FIELD_R`，寬度是 336。

| 項目 | y |
|---|---|
| 「備用資料夾名稱」的標籤 | 404 到 420 |
| 「備用資料夾名稱」的框 | 424 到 454 |
| 「備用資料夾名稱」的提示或錯誤 | 458 到 490，最多兩行 |
| 「加入 PATH 的執行檔」的標籤 | 502 到 518 |
| 「加入 PATH 的執行檔」的框 | 522 到 552 |
| 「加入 PATH 的執行檔」的提示或錯誤 | 556 到 588，最多兩行 |
| 「供此電腦的所有使用者使用」 | 600 到 624 |
| 「允許在安裝時變更安裝範圍」 | 636 到 660 |

- `ADV_EXTRA` 改成 272，所以展開時的內容高度是 752。收起時的版面不變。
- 提供 `path_label_y()`、`path_box()`、`path_hint_rect()`。框的位置都由 `field_box` 計算。備用資料夾名稱的三個位置都比修改前低 6，因為使用者希望「進階」和下面的標籤之間有較大的間距。
- 新增 `Hit::PathExe`。展開時它在 `layout_with` 的位置是 `ScopeMachine` 之前。`tab_stops` 的順序是 `Advanced`、`PathExe`、`ScopeMachine`、`ScopeChangeable`。
- `enabled(Hit::PathExe)` 在 `source.exes` 不是空的，或 `path_exe` 有值時是 `true`。後者讓使用者可以清除不存在的檔案。

### 繪製

- 把主程式的下拉選單抽成共用的方法，由主程式和新的下拉選單共同使用。底色、滑過、按下、外框、鍵盤焦點和箭頭都相同。方法要接受透明度，主程式傳入 1.0，新的下拉選單傳入 `adv`。主程式的畫面不能改變。
- 選單的文字在 `path_exe` 是 `None` 時顯示 `PATH_NONE`，使用一般的文字顏色。有值時顯示完整的相對路徑，寬度不足時以 `Fonts::fit` 限制成一行。`path_error()` 有值時，文字使用 `danger_text`，框線使用和「備用資料夾名稱」錯誤時相同的 `danger` 和 1.5。
- 下拉選單下方在沒有錯誤時顯示 `PATH_HINT`，有錯誤時以 `danger_text` 顯示錯誤。
- 兩個欄位的提示和錯誤都先經過 `Fonts::fit` 限制成兩行，因為 `CONFLICT_HINT` 含有長度不固定的名稱。
- 收起時若 `conflict_error()` 或 `path_error()` 有值，「進階」的箭頭和文字都使用現有的紅色。
- 所有新的內容都和現有內容一起依 `adv` 淡入淡出。

### 狀態

- `App::choose_path(&mut self, i: usize)`：0 代表「無」，`i` 代表 `source.exes[i - 1]`。超出範圍時不做任何事。
- 開啟設定檔時，`path_exe` 有值也會讓「進階」預設展開。現有的條件不變。

## 4. 視窗（`window.rs`）

- 新增 `pick_path`，做法和 `pick_main` 相同，選單開啟期間不能借用狀態。第一項是 `PATH_NONE`，其後是 `source.exes`。勾選目前的值。`path_exe` 不在清單時不勾選任何項目。選擇後呼叫 `choose_path`，不需要重新產生預覽。
- `exes` 是空的而且 `path_exe` 沒有值時不開啟選單。
- `do_action` 加上 `Hit::PathExe`。Alt+↓ 的條件加上 `Hit::PathExe`。
- `popup_menu` 把每個標籤的 `&` 換成 `&&`，否則系統選單會把檔名中的 `&` 當成快速鍵標記。

## 5. 測試

- `form.rs`
  - 現有的 `設定檔的_path_exe_原樣寫回` 改成只檢查存在的檔案和 `None`。不存在的檔案改由下一個測試檢查。
  - `path_exe_不存在時不能製作_清除後可以`：設定檔的值是 `tools/gone.exe`，結果是 `Missing`、`can_make()` 是 `false`、`path_exe()` 仍傳回原值。`set_path_exe(None)` 後可以製作。
  - `資料夾名稱不能加進_path_時不能製作`：分別把安裝資料夾名稱、備用資料夾名稱和執行檔所在的資料夾設成含有 `;` 和 `%`，結果都是 `Unsafe`。把 `path_exe` 設成 `None` 後沒有錯誤。
  - `換主程式不改變_path_exe`。
- `view.rs`
  - 更新展開高度和座標的現有測試。`進階展開時各項不重疊`：兩個框、兩段提示和兩個開關互不重疊，而且都在視窗內。
  - `選擇加入_path_的執行檔`：`choose_path(1)`、`choose_path(0)` 和超出範圍的值。
  - `開啟設定檔時_有_path_exe_就展開進階`。
  - `沒有執行檔時_path_選單不能按_有舊值時可以按`。
  - Tab 順序的現有測試加上 `PathExe`。
  - `一行的文字放得下`：加上 `FIELD_PATH`，寬度是 `FIELD_R - FIELD_X`。`PATH_NONE` 的可用寬度是框內扣除箭頭的寬度。
  - `提示不超過兩行`：保留原有的項目，加上 `PATH_HINT` 和兩個 `PathError`。放不下時停下來回報，不要自行修改文字。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p packager
```

## 不要做的事

- 不要 commit、推送或修改文件。
- 不要執行安裝檔，也不要修改真正的 PATH、登錄表或 Program Files。
- 不要使用 `runas`、`--cleanup` 或任何會觸發權限確認視窗的指令。
- 單子沒有寫到、需要自行判斷的地方，在回報中逐項列出。
