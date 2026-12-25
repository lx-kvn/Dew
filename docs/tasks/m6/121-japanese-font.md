# 121：日文文字使用 BIZ UDPGothic

- 狀態：完成（commit 訊息開頭為「feat(ui): 日文文字改用 BIZ UDPGothic」）
- 危險區：否
- 建議模型：Sonnet
- 審查：Opus＋使用者看截圖
- 依賴：112、114、117、119
- 相關：任務單 120 的 B2、路線圖「多語系」

## 要做什麼

使用者在任務單 120 的 B2 指出「ごみ箱」的文字擁擠，濁點看起來只有一個點。日文目前由系統遞補為 Yu Gothic UI，這個字型的假名寬度較窄。使用者看過對照圖之後，決定改用 Windows 內建的 BIZ UDPGothic。

英文字母和數字仍然使用 Segoe UI Variable，只有假名、漢字和日文標點改用 BIZ UDPGothic。繁體中文、簡體中文的字型不變。

## 要改的檔案

- `crates/ui/src/text.rs`
- `crates/ui/Cargo.toml` 和 `Cargo.lock`，只有功能清單需要增加時才修改
- `crates/stub/examples/ui_shots.rs`
- `crates/stub/src/ui/` 和 `crates/packager/src/` 裡的測試。只有測試的預期值因為日文字寬改變而失敗時才修改，並在回報中逐項說明

## 程式

### 1. `crates/ui/src/text.rs`

新增下列常數和函式：

```rust
/// 日文文字優先使用的字型。Yu Gothic UI 的假名較窄，小字的濁點會與筆畫連在一起。
const JA_FAMILY: &str = "BIZ UDPGothic";

/// 日文用的遞補規則。電腦上沒有 `JA_FAMILY` 時是 `None`，由系統決定字型。
fn ja_fallback(dw: &IDWriteFactory) -> Result<Option<IDWriteFontFallback>>
```

`ja_fallback` 依下列順序執行：

1. `has_family(dw, JA_FAMILY)` 是 `false` 時回傳 `Ok(None)`。
2. 把 `dw` 轉成 `IDWriteFactory2`，呼叫 `CreateFontFallbackBuilder`。
3. 以 `AddMapping` 加入一筆規則，字型是 `JA_FAMILY`，縮放是 1.0，字型集合、語言和基本字型都不指定。範圍如下：`U+3000–U+30FF`（日文標點、平假名、片假名）、`U+31F0–U+31FF`、`U+3400–U+4DBF`、`U+4E00–U+9FFF`、`U+F900–U+FAFF`、`U+FF00–U+FFEF`。
4. 以 `AddMappings` 加入 `GetSystemFontFallback` 取得的系統規則。
5. 呼叫 `CreateFontFallback`，回傳 `Ok(Some(…))`。

`format()` 的簽章不變。`face.locale` 是 `"ja-jp"` 時，在建立省略號之前呼叫 `ja_fallback`。結果是 `Some` 時，把格式轉成 `IDWriteTextFormat1` 並呼叫 `SetFontFallback`。其他語言標記完全不執行這一段，也不建立遞補規則。

判斷依據是語言標記，不是介面的語言。安裝檔的英文介面在日文地區格式的電腦上也使用 `ja-jp`，這種情況也使用 BIZ UDPGothic。

COM 呼叫失敗時以 `?` 回傳錯誤，和 `format()` 現有的呼叫相同。

### 2. `crates/stub/examples/ui_shots.rs`

`--scale` 增加 `1.25`，開頭的說明和 `USAGE` 也要更新。

### 3. 不處理的情況

- 打包工具的系統輸入框使用 GDI 字型，遞補由系統決定。這張單不修改。
- 系統訊息框的字型由 Windows 決定。這張單不修改。

## 測試

寫在 `crates/ui/src/text.rs` 的 `mod tests`。電腦上沒有 BIZ UDPGothic 時，前兩個測試直接結束，並以 `eprintln!` 說明原因，因為 CI 的電腦不一定有這個字型。

| 測試 | 內容 |
|---|---|
| `日文的假名比系統遞補的寬` | 以 `ja-jp` 的 `format()` 量「ごみ箱」。另外直接以 `CreateTextFormat` 建立沒有遞補規則的格式，字型和大小相同。前者的寬度大於後者 |
| `日文介面的英文字母不變` | 用同樣的兩種格式量「Haze 0.2.0」，寬度差小於 0.01 |
| `日文字型沒有的漢字仍然有寬度` | 以 `ja-jp` 的 `format()` 量「们」，寬度大於 0，而且不會失敗 |
| `中文不使用日文的遞補規則` | `zh-tw` 和 `zh-cn` 的 `format()` 量「確認」，寬度和沒有遞補規則的格式相同 |

## 做完長什麼樣子

- 日文截圖的假名改用 BIZ UDPGothic，文字沒有被截斷，也沒有互相重疊。
- 繁體中文、簡體中文的截圖和修改前逐張相同。英文截圖在這台電腦上也和修改前相同。
- 日文的字比較寬。按鈕、標題或說明文字放不下時停下來回報，不要自行縮小文字或修改翻譯。

截圖以下列指令產生，放在 `../實驗/多語系截圖/121/` 底下。修改程式之前，先為四種語言各產生一份到 `修改前-<語言>`。修改之後再產生到 `修改後-<語言>`，日文另外以 1.25 和 1 的比例各產生一份。

```
cargo run --release --locked --example ui_shots -p stub -- <資料夾> --lang ja --scale 1.25
```

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
python -X utf8 ../實驗/多語系截圖/fulltest.py
```

## 不要做的事

- 不要執行任何安裝檔或解除安裝程式，不要觸發權限確認視窗，不要使用 `runas` 或 `--cleanup`。
- 不要讀寫 `HKLM` 和 `Program Files`。
- 不要更改文字大小、基線、行高和翻譯。
- 不要把字型檔編進程式。
- 不要 commit，由 Opus 審查之後處理。

單子沒有寫到、需要自行判斷的地方，要在回報中逐項列出。

## 結果

- 2026-12-25 完成。完整測試列出 906 個，通過 905 個，略過 1 個。
- 繁體中文、簡體中文和英文的截圖各 106 張，和修改前完全相同。日文截圖沒有截斷或重疊。
- 在 125% 顯示比例下，「ごみ箱」的濁點與筆畫分開。
- 日文的字變寬之後，部分說明文字由一行變成兩行，並且在詞的中間換行，例如「不足していま／す。」。這張單不處理換行，是否改成優先在標點後面換行由使用者決定。
- Opus 在任務單 123 看過打包工具日文的歡迎視窗和填資料頁，文字沒有截斷或重疊。製作中、完成和失敗的頁面還沒有看過。
