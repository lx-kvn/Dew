# 071：打包工具在畫面上顯示版本號的提示

- 狀態：待做（版面未定，070 完成後由 Opus 補齊）
- 危險區：否
- 建議模型：DeepSeek
- 審查：Opus＋使用者看實際視窗
- 依賴：070
- 相關：任務單 070、ADR-0010（打包工具的畫面）、ADR-0014（顏色的用途）

## 要做什麼

任務單 070 新增了 `builder::version_warning`，它在版本號比不出新舊時回傳提示文字。本張單把這段提示顯示在打包工具的填資料頁上。

本張單也要在 `crates/packager/src/form.rs` 的 `impl Form` 裡、`can_make` 之前新增下列方法，並由畫面呼叫它。這個方法原本屬於任務單 070，但畫面沒有呼叫它時 clippy 會失敗，所以移到本張單：

```rust
/// 版本號比不出新舊時的提示。不影響「製作安裝檔」能不能按。
pub fn version_warning(&self) -> Option<&'static str> {
    builder::version_warning(&self.version)
}
```

`can_make` 不改。`form.rs` 的測試模組新增 `版本號比不出新舊_有提示但能製作`：其他欄位都合格、版本填 `"v1.2"` 時，`version_warning()` 是 `Some(_)`，`can_make()` 是 `true`。

### 還沒決定的事

目前的版面放不下這段提示。`crates/packager/src/view.rs` 的 `FIELDS` 把四個欄位的標籤放在 y = 24、84、144、204，輸入框在標籤下方 20～50 DIP，所以「版本」輸入框的底部（y = 134）和下一個標籤（y = 144）之間只有 10 DIP。只有「可讀 ID」底下有兩行高的提示區（`hint_rect`，y = 258～290）。

Opus 要先提出兩、三種版面給使用者選，例如：

- 所有欄位往下移，在「版本」底下多留一行提示區，填資料頁跟著變高。
- 提示文字放在「可讀 ID」底下的提示區，可讀 ID 沒有錯誤時才顯示。
- 只把版本號輸入框的外框改成警告色，滑鼠移上去時才顯示說明。

使用者選定之後，Opus 補齊本張單的版面座標、顏色欄位（依 ADR-0014，提示文字用 `warning_text`）、要改的函式和測試，再交給實作的模型。

## 要改的檔案（不在這裡的不要碰）

版面決定後補上。預計是 `crates/packager/src/view.rs`。

## 做完長什麼樣子

版面決定後補上。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
```

## 不要做的事

- 版面還沒決定之前不要開始做。
- 不要讓提示影響「製作安裝檔」按鈕能不能按。

## 結果

（實作完成後填寫）
