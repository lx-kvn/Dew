# 071：打包工具在畫面上顯示版本號的提示

- 狀態：完成
- 危險區：否
- 建議模型：DeepSeek
- 審查：Opus＋使用者看實際視窗
- 依賴：070
- 相關：任務單 070、ADR-0010（打包工具的畫面）、ADR-0014（顏色的用途）

## 要做什麼

任務單 070 新增了 `builder::version_warning`，它在版本號比不出新舊時回傳提示文字。本張單把這段提示顯示在打包工具的填資料頁上，放在「版本」輸入框的正下方。

2026-12-19 使用者看過三種版面後，選定「在版本底下多留一行」。其他兩種做法是借用「可讀 ID」底下的提示區，或只把版本框的外框改成警告色。這兩種都會讓人看不出提示在講哪一欄，所以沒有採用。

### 1. 改提示文字（`crates/builder/src/lib.rs`）

使用者要求縮短提示，並拿掉降版的說明。`VERSION_NOT_COMPARABLE` 改成：

```rust
pub const VERSION_NOT_COMPARABLE: &str = "無法以此版本號比較新舊。安裝時一律視為升級。";
```

`dew-builder` 命令列印出的警告也使用這個常數，不需要另外改。`crates/builder/src/tests.rs` 的斷言比較的是常數本身，不用改。

### 2. `Form::version_warning`（`crates/packager/src/form.rs`）

在 `impl Form` 裡、`can_make` 之前新增：

```rust
/// 版本號比不出新舊時的提示。不影響「製作安裝檔」能不能按。
pub fn version_warning(&self) -> Option<&'static str> {
    builder::version_warning(&self.version)
}
```

`Form::version` 是 `String`，所以直接傳 `&self.version`。`can_make` 不改。

### 3. 版面（`crates/packager/src/view.rs`）

新增常數與函式，放在 `FIELDS` 旁邊：

```rust
/// 「版本」底下留給提示的高度。沒有提示時也保留，版面不會跳動。
pub const VERSION_ROW: f32 = 20.0;

/// 「版本」輸入框下面的提示，一行。
pub fn version_hint_rect() -> D2D_RECT_F {
    rect(FIELD_X, 138.0, FIELD_R, 154.0)
}

/// 填資料頁底下那排（換資料夾、資料夾資訊、製作、紅字）要往下移多少。
pub fn form_dy(adv_open: bool) -> f32 {
    VERSION_ROW + if adv_open { ADV_EXTRA } else { 0.0 }
}
```

「版本」輸入框的底部是 y = 134。提示從 138 開始，與「可讀 ID」輸入框底部（254）到它的提示（258）的距離相同。

下列座標都往下移 20（即 `VERSION_ROW`），寫成數字即可：

| 項目 | 原本 | 改成 |
|---|---|---|
| `FIELDS` 的「發行者（選填）」 | 144.0 | 164.0 |
| `FIELDS` 的「可讀 ID」 | 204.0 | 224.0 |
| `hint_rect` | y 258～290 | y 278～310 |
| `MAIN_Y` | 300.0 | 320.0 |
| `adv_toggle_rect` | y 354～378 | y 374～398 |
| `adv_label_y` | 378.0 | 398.0 |
| `adv_hint_rect` | y 432～464 | y 452～484 |

`form_height` 改成：

```rust
/// 填資料頁的內容高度：收起「進階」時 480，展開時 572。
pub fn form_height(open: bool) -> f32 {
    H + form_dy(open)
}
```

`H` 不改，其他頁仍然是 460。

`info_rect`、`form_error_rect`、`reset_rect`、`make_rect` 的數字不改，它們已經接受 `dy`。呼叫它們的兩個地方改成傳 `form_dy(…)`：

- `layout` 的 `Page::Form` 分支：`let dy = if adv_open { ADV_EXTRA } else { 0.0 };` 改成 `let dy = form_dy(adv_open);`。
- `draw_form` 的「底下：重選、資料夾資訊、製作」：`let dy = if self.adv_open { ADV_EXTRA } else { 0.0 };` 改成 `let dy = form_dy(self.adv_open);`。

如果 `view.rs` 或 `window.rs` 還有其他地方用 `if … { ADV_EXTRA } else { 0.0 }` 算填資料頁的位移，一樣改成 `form_dy`，並在回報中列出。

左邊那一欄（圖示預覽、套用圓角、選擇圖示、使用主程式圖示）的位置不改。

### 4. 畫提示（`draw_form`）

在畫完四個打字欄位的迴圈之後、畫「可讀 ID」提示之前，加上：

```rust
if let Some(w) = form.version_warning() {
    draw_text(w, &fonts.hint, version_hint_rect(), t.warning_text);
}
```

顏色依 ADR-0014 用 `warning_text`。字型用 `fonts.hint`，與「可讀 ID」的提示相同。版本框的外框顏色不改。

如果主題結構 `t` 沒有 `warning_text` 欄位，先確認 `ui` crate 的 `color.rs`（`warning_text` 在那裡），照 `danger_text` 的取法取得。如果 packager 的主題沒有轉接這個顏色，停下來回報，不要改 `ui` crate。

### 5. 視窗高度（`crates/packager/src/window.rs`）

`fit_window` 的程式已經是「填資料頁用 `form_height(adv_open)`，其他頁用 `H`」，不用改程式，只改注釋：

```rust
/// 外框高度跟著現在這一頁：填資料頁是 `form_height(adv_open)`，其他頁都是 `H`。
/// 左上角不動。長高後底邊超出螢幕工作區時，整個視窗往上移。
```

確認每一個切換到填資料頁的地方（例如讀完資料夾、從錯誤頁返回）之後都有呼叫 `fit_window`。原本收起「進階」時填資料頁與其他頁一樣高，所以可能有地方沒有呼叫。如果有沒呼叫的地方，補上 `fit_window(hwnd);`，並在回報中列出位置。

## 要改的檔案（不在這裡的不要碰）

- `crates/builder/src/lib.rs`（只改 `VERSION_NOT_COMPARABLE`）
- `crates/packager/src/form.rs`
- `crates/packager/src/view.rs`
- `crates/packager/src/window.rs`
- `docs/tasks/m5/071-packager-version-hint.md`（這張單，做完填「結果」一節）

## 測試

`form.rs` 的測試模組新增：

- `版本號比不出新舊_有提示但能製作`：其他欄位都合格、版本填 `"v1.2"` 時，`version_warning()` 是 `Some(_)`，`can_make()` 是 `true`。
- `版本號比得出新舊_沒有提示`：版本填 `"1.2.0"` 時，`version_warning()` 是 `None`。

`view.rs` 既有的版面測試要跟著新座標更新。只改預期的數字和視窗高度，不要刪掉任何檢查：

- `進階_收起和展開的版面`：
  - `form_height(false)` 改成 480，`form_height(true)` 改成 572。
  - 收起時「換資料夾」「製作」的 y 改成 418～450，`info_rect(form_dy(false))` 是 y 400～452，`form_error_rect(form_dy(false))` 是 y 454～476。
  - `adv_toggle_rect` 是 y 374～398。
  - 展開時的預期改成以 `form_dy(true)` 取代原本的 `ADV_EXTRA`。
- `填資料頁的版面都在視窗內且彼此不重疊`：
  - 視窗改成 `rect(0.0, 0.0, W, form_height(false))`。
  - `info_rect(0.0)`、`form_error_rect(0.0)` 改成傳 `form_dy(false)`。
  - 加入 `("版本提示".into(), version_hint_rect())`。
- `點進階會切換展開` 與其他寫死 `398.0 + ADV_EXTRA` 這類數字的測試：改成新的位置。

新增 `版本提示在版本框和下一個標籤之間`：`version_hint_rect()` 的 top 大於 `field_box(FIELDS[1].1)` 的 bottom，bottom 小於或等於 `FIELDS[2].1`。

## 做完長什麼樣子

- 版本填 `v1.2` 時，「版本」輸入框底下出現橘色的一行提示，「製作安裝檔」仍然可以按。
- 版本填 `1.2.0` 或空白時沒有提示，該行留白。
- 填資料頁比原本高 20 DIP，展開「進階」時再高 92 DIP。其他頁的高度不變。
- 四個指令全部通過。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
```

做完後由 Opus 用 `cargo run --release -p packager` 開打包工具，請使用者看實際的視窗，淺色和深色各看一次。

## 不要做的事

- 不要讓提示影響「製作安裝檔」按鈕能不能按。
- 不要改版本框的外框顏色。
- 不要改 `ui` crate、`stub` crate。
- 不要加 `#[allow(...)]`。
- 不要 commit。Opus 審查後才 commit。

## 回報

做完在下面「結果」一節寫出以下內容：

- 改了哪些地方，以及三個指令的結果（通過的測試數量）。
- 補了哪些 `fit_window` 的呼叫，或確認不用補。
- 改了哪些既有測試的預期數字。
- 單子沒有寫到、自己判斷的地方，逐項列出。

## 結果

- `crates/builder/src/lib.rs` 的 `VERSION_NOT_COMPARABLE` 改成「無法以此版本號比較新舊。安裝時一律視為升級。」。
- `crates/packager/src/form.rs` 新增 `Form::version_warning`，放在 `can_make` 之前。測試模組新增「版本號比不出新舊_有提示但能製作」和「版本號比得出新舊_沒有提示」兩個測試。
- `crates/packager/src/view.rs` 新增 `VERSION_ROW`、`version_hint_rect` 和 `form_dy`。四個打字欄位的「發行者（選填）」「可讀 ID」、`MAIN_Y`、`hint_rect`、`adv_toggle_rect`、`adv_label_y`、`adv_hint_rect` 都照單子往下移 20。`form_height` 改成 `H + form_dy(open)`。`layout` 和 `draw_form` 的位移改成呼叫 `form_dy`。`draw_form` 在畫完四個打字欄位之後、畫可讀 ID 提示之前，用 `fonts.hint` 和 `t.warning_text` 畫出版本號提示。
- `crates/packager/src/window.rs` 只改 `fit_window` 的注釋，程式沒有改。

三個指令的結果如下。

- `cargo fmt --check` 通過。
- `cargo clippy --all-targets --locked -- -D warnings` 通過。
- `cargo test --locked --workspace --exclude stub` 通過。builder 72 個通過、1 個忽略（需要 `../實驗/測試資料/haze-0.2.0`），builder 的命令列測試 12 個通過，packager 75 個通過，payload 61 個通過，ui 7 個通過，文件測試 0 個。合計 227 個通過、1 個忽略。

`fit_window` 的呼叫確認不用補。切換到填資料頁的地方有兩處，分別是 `WM_LOADED` 處理完掃描結果之後，以及失敗頁按「返回」之後，兩處都已經呼叫 `fit_window(hwnd)`。其他會換頁的地方也都有呼叫，包括開始讀取、切換「進階」、換資料夾、開始製作。

改了以下既有測試的預期數字。

- 「進階_收起和展開的版面」：`form_height(false)` 改成 480，`form_height(true)` 改成 572。收起時的「換資料夾」和「製作」改成 y 418 到 450，`info_rect` 改成 y 400 到 452，`form_error_rect` 改成 y 454 到 476，`adv_toggle_rect` 改成 y 374 到 398。展開時原本用 `ADV_EXTRA` 的地方改成用 `form_dy(true)`。
- 「填資料頁的版面都在視窗內且彼此不重疊」：視窗高度改成 `form_height(false)`，`info_rect` 和 `form_error_rect` 改成傳 `form_dy(false)`，並加入「版本提示」這一項。
- 「點進階會切換展開」：製作按鈕的位置改成新的數字。

單子沒有寫到、自己判斷的地方有一項。`draw_form` 自己畫的「進階」那一列有寫死的座標，箭頭中心原本在 y 366，文字矩形原本是 y 354 到 378。單子只列了版面函式，沒有列到這裡。如果只改 `adv_toggle_rect`，畫面上的字和箭頭會跟點擊範圍錯開，所以我把箭頭中心改成 y 386，文字矩形改成 y 374 到 398，跟新的 `adv_toggle_rect` 對齊。

狀態暫時保留「待做」，等 Opus 審查後 commit 時再改成「完成」並寫上 commit。

### 審查

Opus 看過 diff，並在本機重跑三個指令，全部通過。實作另外把「進階」那一列以固定座標畫的文字和箭頭往下移 20，與新的點擊範圍對齊。單子漏寫了這兩處，這個補充是正確的。Opus 也檢查了 packager 裡其他固定座標，沒有其他需要跟著移動的地方。

2026-12-19 使用者看過淺色與深色的實際視窗，提示的位置與對齊沒有問題。使用者另外指出淺色模式的 `warning_text`（`#B25000`）比深色模式（`#FF9F0A`）偏紅。這個顏色屬於 `ui` crate，安裝檔也會用到，所以另外處理，不在本張單的範圍內。
