# 219：複製成功時按鈕顯示「已複製」

- 狀態：完成（commit 標題「複製成功時按鈕顯示「已複製」」）。使用者在 2027-01-02 試用並確認
- 危險區：否
- 建議模型：Sonnet
- 審查：Opus，畫面由使用者確認
- 依賴：217
- 相關：[Issue 15](https://github.com/lx-kvn/Dew/issues/15)、`ui-copy` skill、`ui-design` skill

## 要做什麼

任務單 217 規定按下「複製」之後按鈕的文字不改變。使用者在 2027-01-02 試用時指出，這樣無法分辨有沒有複製成功。本單在複製成功之後把按鈕的文字改成「已複製」，兩秒之後恢復。畫面不增加其他內容。

## 要改的檔案

`crates/packager/src/view.rs`、`window.rs`、`texts.rs`。其他檔案需要修改時停下來回報。文件由 Opus 更新。

## 做法

1. `texts.rs` 新增 `COPIED`，內容是「已複製」「已复制」「Copied」「コピーしました」。
2. `App` 新增私有欄位 `copied_until: Option<Instant>`，初始值是 `None`。
3. `App` 新增 `pub fn copied(&mut self)`。在失敗頁時把 `copied_until` 設成現在加兩秒，並呼叫 `kick`。不在失敗頁時不做任何事。顯示期間再次複製成功時，重新計時兩秒。
4. `step_dt` 處理 `copied_until` 的方式和現有的 `hint_until` 相同。時間到了就設成 `None`，還沒到就繼續推進。
5. `back` 和 `begin_build` 把 `copied_until` 設成 `None`，再次失敗時才會從「複製」開始。
6. `window.rs` 的 `Hit::CopyError` 只在 `ui::clipboard::set_text` 傳回 `Ok` 時呼叫 `copied`，之後重畫視窗。失敗時不顯示「已複製」，也不顯示其他內容。Ctrl+C 已經使用同一個動作，不需要另外處理。
7. 繪製失敗頁時，`copied_until` 有值就顯示 `COPIED`，否則顯示 `COPY`。文字直接更換，不使用動畫。
8. `fail_layout` 的兩個按鈕寬度以 `COPY`、`COPIED` 和 `LABEL_BACK` 三個文字計算，文字更換時按鈕的位置和寬度才不會改變。`button_pair` 的其他使用者維持不變。

## 測試

| 測試 | 預期結果 |
|---|---|
| `複製成功顯示兩秒` | 呼叫 `copied` 之後有值，而且 `animating` 是真。三秒之後以 `step_dt` 推進一格，變成 `None`，`animating` 是假 |
| `不在失敗頁時不顯示已複製` | 填資料頁呼叫 `copied` 之後仍然是 `None` |
| `返回之後不再顯示已複製` | 呼叫 `copied` 再呼叫 `back`，變成 `None` |
| `複製按鈕放得下兩種文字` | 四種語言以 DirectWrite 量出 `COPY`、`COPIED`、`LABEL_BACK` 的寬度，都小於按鈕的寬度 |

**測試不可以呼叫 `clipboard::set_text`**，因為它會覆蓋使用者的剪貼簿。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
```

## 不要做的事

- 不要增加圖示、提示框或動畫。
- 不要修改安裝檔。安裝檔的結果頁沒有「複製」按鈕，只有 Ctrl+C。
- 不要 commit，也不要推送。
- 單子沒有寫到而需要自行判斷的地方，在回報中逐項列出。

## 審查重點

- 只有剪貼簿確實寫入成功時才顯示「已複製」。
- 兩秒之後畫面停止推進，不會一直重畫。
- 按鈕的文字更換時，按鈕的位置和寬度不變。
