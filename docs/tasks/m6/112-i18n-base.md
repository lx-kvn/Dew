# 112：`ui` 新增語言、翻譯表的格式和依語言選字型

- 狀態：完成（commit 訊息開頭為「feat(ui): 新增語言」）
- 危險區：否
- 建議模型：DeepSeek（沒有回應時改派 Sonnet）
- 審查：Opus
- 依賴：無
- 相關：路線圖「多語系」、實驗 15

## 背景

安裝檔、解除安裝程式和打包工具要支援繁體中文、簡體中文、英文和日文。這張單只在 `ui` 建立共用的基礎，畫面上的文字和行為都不改變。兩支程式各自的翻譯表由 113 和 117 建立。

目前 `crates/ui/src/text.rs` 的 `format()` 把 DirectWrite 的語言標記寫死為 `zh-tw`。實驗 15 確認，只要換成對應的語言標記，系統就會替繁體中文、簡體中文和日文選到正確的字型。

## 要做什麼

### 1. 新增 `crates/ui/src/i18n.rs`

在 `lib.rs` 加入 `pub mod i18n;`，並把檔案開頭的模組說明補上「語言」。

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang { ZhTw, ZhCn, En, Ja }

impl Lang {
    /// 四種語言，順序和 `Text` 的欄位相同。
    pub const ALL: [Lang; 4] = [Lang::ZhTw, Lang::ZhCn, Lang::En, Lang::Ja];
    /// DirectWrite 的語言標記。
    pub fn locale(self) -> &'static str;
    /// Windows 的語言代碼（LANGID）對應的語言。
    pub fn from_langid(id: u16) -> Lang;
    /// Windows 的顯示語言。
    pub fn system() -> Lang;
}

/// 一句文字的四種語言。
#[derive(Clone, Copy, Debug)]
pub struct Text([&'static str; 4]);

impl Text {
    pub const fn new(all: [&'static str; 4]) -> Self;
    pub fn get(self, lang: Lang) -> &'static str;
    pub fn fill(self, lang: Lang, args: &[(&str, &str)]) -> String;
}

/// 檢查翻譯表，回傳每一個問題的說明。沒有問題時是空的。
pub fn problems(all: &[(&str, Text)]) -> Vec<String>;
```

`locale` 依序回傳 `zh-tw`、`zh-cn`、`en-us`、`ja-jp`。

`from_langid` 的規則如下。主要語言是 `id & 0x3ff`。

| 條件 | 結果 |
|---|---|
| `0x0404`、`0x0c04`、`0x1404`、`0x7c04` | `ZhTw` |
| 其他主要語言是 `0x04` 的值 | `ZhCn` |
| 主要語言是 `0x11` | `Ja` |
| 其他所有的值，包括 `0` 和 `0x1000` | `En` |

`system` 呼叫 `GetUserDefaultUILanguage`，再把結果交給 `from_langid`。在 `crates/ui/Cargo.toml` 的 `windows` 功能清單加入 `Win32_Globalization`，並依照字母順序排列。不要讀取地區格式、鍵盤語言或登錄表。

`fill` 把 `{名稱}` 換成 `args` 中同名的值，規則如下：

- 從頭到尾只掃描範本一次，代入的值不再掃描。程式名稱含有 `{v}` 這類文字時，必須原樣顯示。因此不可以用連續的 `replace` 實作。
- 同一個占位符出現兩次時，兩處都要代入。
- `args` 沒有對應的名稱時，原樣保留 `{名稱}`，不要 panic。
- 只有 `{` 而沒有 `}` 時，原樣保留後面的文字。
- `args` 有多餘的項目時忽略。

### 2. 翻譯表的 macro

在同一個檔案以 `#[macro_export]` 提供 `texts!`。每一句的四種語言排在一起，少寫一種語言就無法編譯。使用的寫法如下：

```rust
ui::texts! {
    /// 結果頁的按鈕。
    CLOSE { tw: "關閉", cn: "关闭", en: "Close", ja: "閉じる" }
    OPEN_NAMED { tw: "開啟「{n}」", cn: "打开“{n}”", en: "Open “{n}”", ja: "「{n}」を開く" }
}
```

- 每一項展開成 `pub const 名稱: $crate::i18n::Text`，並保留文件注釋。
- 另外展開 `#[cfg(test)] pub const ALL: &[(&str, $crate::i18n::Text)]`，內容是每一項的名稱和值，順序和書寫順序相同。
- 四個標籤的順序固定是 `tw`、`cn`、`en`、`ja`。順序不同或標籤不同時無法編譯。
- 逗號接受結尾多一個。

`problems` 檢查以下項目，每個問題的說明都要包含項目名稱和語言標記：

- 文字是空的。
- 開頭或結尾有空白字元。
- `{` 和 `}` 沒有配對。
- 占位符的種類或次數和繁體中文不同。順序可以不同。

`problems` 不可以加 `#[cfg(test)]`，因為 `stub` 和 `packager` 的測試要呼叫它。

### 3. `text::format` 依語言選字型

新增下列型別，並把 `format` 的 `family: &str` 參數換成 `face: Face`。其他參數的名稱、型別和順序都不變。

```rust
/// 字型家族和語言標記。同一個漢字在不同語言的字形不同，由語言標記決定。
#[derive(Clone, Copy)]
pub struct Face<'a> {
    pub family: &'a str,
    pub locale: &'a str,
}
```

`CreateTextFormat` 的最後一個參數改用 `face.locale`。

呼叫端這次全部傳入 `Lang::ZhTw.locale()`，所以畫面不會改變：

- `crates/stub/src/ui/gfx.rs` 的 `Fonts::new`。
- `crates/packager/src/view.rs` 的 `Fonts::new`。

兩個 `Fonts::new` 的簽章都不改，之後的單子會加入語言參數。

## 要改的檔案

- `crates/ui/src/i18n.rs`（新增）
- `crates/ui/src/lib.rs`
- `crates/ui/src/text.rs`
- `crates/ui/Cargo.toml`
- `crates/stub/src/ui/gfx.rs`
- `crates/packager/src/view.rs`
- 功能清單變動造成的 `Cargo.lock` 變更

## 測試

測試寫在 `i18n.rs` 的 `mod tests`，名稱如下：

| 測試 | 內容 |
|---|---|
| `語言代碼_中文分成繁簡` | `0x0404`、`0x0c04`、`0x1404`、`0x7c04` 是 `ZhTw`。`0x0804`、`0x1004`、`0x0004` 是 `ZhCn` |
| `語言代碼_日文` | `0x0411` 和 `0x0011` 是 `Ja` |
| `語言代碼_其他都用英文` | `0x0409`、`0x0809`、`0x040c`、`0x0412`、`0`、`0x1000` 是 `En` |
| `讀得到系統語言` | 呼叫 `Lang::system()` 不會 panic，不檢查結果，因為 CI 的語言不同 |
| `取出每一種語言` | 以 macro 建立的項目，四種語言都取得對應的文字 |
| `代入_同一個占位符兩次` | `{n} 和 {n}` 的兩處都代入 |
| `代入_值裡的大括號原樣保留` | 範本 `{n} {v}` 代入 `n = "{v}"`、`v = "1.0"`，結果是 `{v} 1.0` |
| `代入_缺少的值原樣保留` | 沒有提供 `v` 時，結果仍然包含 `{v}` |
| `代入_沒有配對的大括號` | 範本 `a{b` 的結果是 `a{b` |
| `檢查_正確的表沒有問題` | 四種語言的占位符順序不同但種類相同，結果是空的 |
| `檢查_找得出每一種問題` | 空字串、結尾空白、少一個占位符、多一個占位符、大括號沒有配對，各建立一項，每項都至少回報一個問題，說明中含有項目名稱 |

## 做完長什麼樣子

- `Text`、`Lang` 和 `texts!` 可以從 `ui` 以外的 crate 使用。macro 內的路徑都以 `$crate` 開頭。
- 安裝檔和打包工具的畫面和原本相同。Opus 會比較修改前後的 `ui_shots` 截圖。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p ui
cargo test --locked -p packager
```

第一次編譯前，如果 `--locked` 回報 `Cargo.lock` 需要更新，可以先執行一次 `cargo check`。`stub` 的完整測試由 Opus 執行。

## 審查重點

- `fill` 只掃描一次範本。
- `from_langid` 對未知的值回傳英文，不會 panic。
- 沒有新增 `windows` 以外的相依套件，沒有更新既有套件的版本。

## 不要做的事

- 不要在這張單加入實際的翻譯文字，也不要修改畫面上的文字。
- 不要新增全域變數保存目前的語言。語言由呼叫端以參數傳入，測試才能同時檢查四種語言。
- 不要執行安裝檔或解除安裝程式，不要使用 runas。
- 不要 commit，也不要推送。
- 單子沒有寫到而需要自行判斷的地方，在回報中逐項列出。

## 結果

`Win32_System_Com` 原本沒有列在 `ui` 的功能清單，單獨編譯 `ui` 時會失敗，所以一併加入。修改前後的 106 張 `ui_shots` 截圖完全相同。
