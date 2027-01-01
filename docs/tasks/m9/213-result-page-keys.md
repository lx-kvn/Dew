# 213：結果頁的「取消」、Esc、鍵盤捲動和複製

- 狀態：完成（commit 標題「結果頁以「取消」放棄繼續，並支援鍵盤捲動和複製」）
- 危險區：否
- 建議模型：DeepSeek，沒有回應時改用 Sonnet
- 審查：Opus
- 依賴：無
- 相關：[Issue 15](https://github.com/lx-kvn/Dew/issues/15)、`docs/hig-gaps.md` 的 B4、B5、B7、B12、`ui-copy` skill

## 要做什麼

這張單不改變安裝檔和解除安裝畫面的版面，只修正按鈕的文字和鍵盤操作。

## 要改的檔案

- `crates/stub/src/ui/view.rs`、`texts.rs`、`window.rs`
- `crates/stub/src/ui/clipboard.rs`（新增）和 `crates/stub/src/ui/mod.rs`（只加上模組宣告）
- `crates/stub/Cargo.toml`，只加上 `windows` 的 `Win32_System_DataExchange` 和 `Win32_System_Memory`

其他檔案需要修改時停下來回報。文件由 Opus 更新。

## 1. 放棄繼續的按鈕使用「取消」（B4）

`busy_page` 的每一個頁面，`Act::Done` 的按鈕文字都改成 `texts::CANCEL`。

- 區域函式 `close` 刪除，四個 `vec![close(), retry()]` 改成 `vec![cancel(), retry()]`。
- `texts::END_CANCEL` 刪除，使用它的按鈕改成 `cancel()`。
- 按鈕的動作仍然是 `Act::Done`，順序和主要按鈕不變。
- 其他頁面（完成、失敗、已取消、已安裝）的「關閉」不變，因為這些頁面沒有可以放棄的工作。

## 2. Esc 和「取消」相同（B5）

在 `view.rs` 新增 `pub fn escape(&mut self)`，`window.rs` 的 `VK_ESCAPE` 改成呼叫它。關閉鈕和 `WM_CLOSE` 仍然呼叫 `request_close`。

| 情況 | `escape` 的處理 |
|---|---|
| 目前是 `Page::Info`，而且有 `Act::Back` 的按鈕，`prev` 是 `None` | 以 `activate(Hit::Button(n))` 按下那個按鈕，回到拖曳頁，不關閉視窗 |
| 同上，但是 `prev` 是 `Some`（正在換頁） | 不做任何事 |
| 其他所有情況 | 呼叫 `request_close` |

有 `Act::Back` 的頁面是撞名的詢問頁和無法使用安裝位置的頁面。

按住 Esc 產生的重複訊息要忽略。否則按住不放時，會先回到拖曳頁，再關閉整個視窗。這一項由審查補上。

## 3. 以鍵盤捲動清單（B7）

在 `view.rs` 新增：

```rust
/// 鍵盤捲動清單的方式。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ScrollKey { LineUp, LineDown, PageUp, PageDown, Start, End }

pub fn scroll_key(&mut self, key: ScrollKey)
```

| 按鍵 | `ScrollKey` | `scroll.target` 的改變 |
|---|---|---|
| ↑、↓ | `LineUp`、`LineDown` | 一行 |
| Page Up、Page Down | `PageUp`、`PageDown` | 清單框可以看到的內容高度減一行，至少一行 |
| Home、End | `Start`、`End` | 0、最大值 |

- 結果限制在 0 到最大值之間。有背景圖時最大值是 `bar_max_scroll`、一行是 `bar::LINE`，沒有背景圖時是 `Info::max_scroll` 和 `LINE_H`。把 `wheel` 現有的最大值判斷抽成函式 `max_scroll_of(&self, i: &Info) -> f32` 供兩處使用。
- 可以看到的內容高度是清單框的高度減去上下內距。
- 目前不是 `Page::Info`、清單是空的、正在換頁或最大值是 0 時不做任何事。
- 不需要先以 Tab 移到清單，也不新增 `Stop`。頁面上沒有其他項目使用這些按鍵。
- 改變目標值時，如果原本沒有動畫，要把 `last_tick` 設成現在。正在動畫時不可以重設，做法和 `update_scope_targets` 相同。
- `window.rs` 對應 `VK_UP`、`VK_DOWN`、`VK_PRIOR`、`VK_NEXT`、`VK_HOME`、`VK_END`。按住不放可以連續捲動。

## 4. 以 Ctrl+C 複製訊息（B12）

- `view.rs` 新增 `Action::Copy(String)`、`pub fn copy(&mut self)` 和 `fn copy_text(&self) -> Option<String>`。
- `copy_text` 在 `Page::Info` 傳回標題、說明和清單的全部項目。標題使用 `Info::title`，說明使用 `Info::msg`，不可以使用為了排版加入換行的 `msg_draw`。各部分之間和清單項目之間以 `\r\n` 分隔，空的部分略過，`msg` 裡的 `\n` 也換成 `\r\n`，結尾不加換行。
- 不是 `Page::Info` 或正在換頁時傳回 `None`，`copy` 不送出任何 `Action`。
- `window.rs` 在 `WM_KEYDOWN` 收到 `C` 鍵，而且 Ctrl 按下、Alt 沒有按下、不是重複訊息時呼叫 `copy`。處理 `Action::Copy` 時呼叫 `clipboard::set_text(hwnd, &text)`。
- 畫面不顯示任何回應，和 Windows 的訊息方塊相同。失敗時也不顯示錯誤，程式不可以結束。

`clipboard.rs` 只有一個公開函式 `pub fn set_text(hwnd: HWND, text: &str) -> windows::core::Result<()>`。

1. 先準備好以 0 結尾的 UTF-16 內容，再以 `GlobalAlloc(GMEM_MOVEABLE, …)` 取得記憶體並寫入。
2. `OpenClipboard(Some(hwnd))`。失敗時每隔 10 毫秒再試，最多五次。
3. `EmptyClipboard`，再以 `SetClipboardData(CF_UNICODETEXT, …)` 交出記憶體。
4. 無論成功或失敗都要 `CloseClipboard`。`SetClipboardData` 成功之後記憶體屬於系統，不可以釋放。其他失敗的路徑都要 `GlobalFree`。

## 測試

測試加在 `view.rs` 現有的測試模組旁邊，名稱使用中文。

| 測試 | 預期結果 |
|---|---|
| `程式正在使用檔案的每一種頁面都使用取消` | 依序以一般程式、沒有視窗的程式、檔案總管、系統服務、權限不足、`Stage::Left`、`Stage::ForceFailed` 和四種語言建立頁面，每一頁 `Act::Done` 的按鈕文字都是該語言的 `CANCEL` |
| `撞名的頁面按_esc_回到拖曳頁` | `escape` 之後是 `Page::Drag`，`quit` 是假，沒有 `Action` |
| `無法使用安裝位置的頁面按_esc_回到拖曳頁` | 同上，有建議位置和沒有建議位置各測一次 |
| `撞名的頁面按關閉鈕仍然關閉視窗` | `request_close` 之後 `quit` 是真 |
| `換頁期間按_esc_不關閉撞名的頁面` | `prev` 是 `Some` 時 `quit` 是假，頁面不變 |
| `其他畫面按_esc_和關閉鈕相同` | 拖曳頁關閉視窗，安裝中送出一次 `Action::Cancel` |
| `鍵盤可以捲動清單` | 20 個項目時，六種按鍵的目標值符合上表，而且不超出範圍。有背景圖和沒有背景圖各測一次 |
| `清單不需要捲動時按鍵沒有作用` | 1 個項目、沒有清單和拖曳頁的狀態都不改變 |
| `複製的內容包含標題、說明和全部項目` | 內容完全相符，而且沒有 `msg_draw` 的換行 |
| `拖曳頁不能複製` | 沒有 `Action` |

**測試不可以呼叫 `clipboard::set_text`**，因為它會覆蓋使用者的剪貼簿。現有測試因為「關閉」改成「取消」而失敗時，更新預期的文字，並在回報中列出改了哪些測試。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p stub -- --test-threads=1
```

## 不要做的事

- 不要改變任何版面、顏色或按鈕的動作。
- 不要新增相依套件，只能增加 `windows` 的功能。
- 不要 commit，也不要推送。
- 單子沒有寫到而需要自行判斷的地方，在回報中逐項列出。

## 審查重點

- 剪貼簿的每一條失敗路徑都有關閉剪貼簿，記憶體沒有重複釋放，也沒有遺漏。
- Esc 在安裝期間仍然只要求一次取消。
