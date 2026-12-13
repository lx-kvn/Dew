# 041：完成頁的輕量完成動畫

- 狀態：待做
- 危險區：否
- 建議模型：Sonnet
- 審查：Opus（使用者親手看過才算數）
- 依賴：040
- 相關：任務單 039、040，`crates/stub/src/ui/view.rs` 的結果頁彈出（`POP_FROM`、`POP_RESPONSE`、`POP_DAMPING`），`apple-design` skill

## 背景

2026-12-14 使用者提出：製作完成時要不要有儀式感，像 App Store 上架成功那種動畫。Opus 建議做輕的版本，不做滿版動畫，因為一天打包好幾次的人會嫌煩。使用者說「做輕的」。

## 要做什麼

換到完成頁時播一次，總長大約半秒，**播的時候照樣能點按鈕、按鍵**（不擋輸入）：

1. **圖示彈出**：圖示從 0.85 倍彈到 1 倍，用 `ui::spring`，response 0.35、damping 0.8，會稍微衝過頭一點。縮放的中心是圖示中心。
2. **綠色勾**：在圖示右下角疊一個 28 DIP 的綠色圓，裡面是白色勾，跟安裝檔結果頁的勾一樣的畫法和顏色。圓的中心在圖示右下角往內 6 DIP。比圖示晚 120 ms 開始，從 0 倍彈到 1 倍，damping 0.7。
3. **文字淡入**：標題、檔名、大小、按鈕從透明淡入，跟圖示同時開始，response 0.25、damping 1.0，不位移。
4. **減少動態**（`ui::system::system_reduced_motion`）打開時：不縮放，圖示、勾、文字都只做 150 ms 淡入。
5. 動畫跟螢幕更新同步，走 039 那套一格一格推的迴圈，不要用 `SetTimer`。
6. 動畫進行中換頁（例如馬上按「製作另一個」），動畫直接停，不留殘影。

失敗頁不做動畫。

## 要改的檔案（不在這裡的不要碰）

- `crates/packager/`
- 本單、`docs/tasks/README.md`

## 做完長什麼樣子（可以檢查的條件）

- 三個自動檢查都過。動畫的參數和「第幾毫秒該在哪」寫成不開視窗也能測的函式：0 ms 時圖示是 0.85 倍、勾是 0；夠久之後都是 1；減少動態時一開始就是 1 倍。
- 用 release 版截幾張不同時間點的圖，放 `../實驗/041-截圖/`。
- **順不順、會不會太吵，請使用者親手看**，寫進「結果」。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
cargo build --release --locked -p packager
```

## 不要做的事

- 不加音效、不做彩帶或滿版效果。
- 不改 `crates/ui`、`crates/stub`、`crates/builder`。
