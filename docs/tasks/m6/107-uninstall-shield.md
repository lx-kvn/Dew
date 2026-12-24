# 107：整台電腦範圍的解除安裝畫面在「資源回收筒」前面顯示盾牌

- 狀態：完成，使用者已確認盾牌的位置（commit 訊息開頭為「feat(stub): 解除安裝畫面顯示需要權限的盾牌」）
- 危險區：否
- 建議模型：DeepSeek
- 審查：Opus，使用者看截圖
- 依賴：106
- 相關：ADR-0015，CONTEXT.md 的「安裝範圍」

## 要做什麼

整台電腦範圍的解除安裝，會在圖示拖進資源回收筒之後要求系統管理員權限。這張單在「資源回收筒」文字的前面加上 UAC 盾牌圖示，預先提示這個動作需要權限。使用者在 2026-12-23 比較三種位置之後選擇這一種。圖示和大小與安裝畫面勾選框旁邊的盾牌相同。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/ui/view.rs`

## 做法

1. 新增模組層級的函式，計算盾牌和文字的水平位置。整組以 `cx` 為中心。盾牌寬 16，與文字的間距是 6。

   ```rust
   /// 盾牌加文字置中在 `cx` 時，盾牌左緣和文字左緣的 x。`tw` 是文字寬度。
   fn shield_label_x(cx: f32, tw: f32) -> (f32, f32) {
       let l = cx - (16.0 + 6.0 + tw) / 2.0;
       (l, l + 22.0)
   }
   ```

2. `draw_drag` 目前以 `self.text(g, tl, &self.fonts.label, col(TARGET.0, ly, 20.0), t.text, a)` 畫目的地的名稱。改為下列兩種情況。

   | 情況 | 畫法 |
   |---|---|
   | `!install && self.is_machine()`，而且 `g.shield` 是 `Some(s)` | `tw` 是 `measure(&self.dw, tl, &self.fonts.label, 400.0).0 + 2.0`。以 `shield_label_x(TARGET.0, tw)` 取得 `(sx, tx)`。盾牌畫在 `rect(sx, ly, sx + 16.0, ly + 16.0)`，文字畫在 `rect(tx, ly, tx + tw, ly + 20.0)` |
   | 其他，包含取不到盾牌圖示 | 與現在相同，不改變任何位置 |

   盾牌的 `DrawBitmap` 參數與 `draw_scope` 相同，透明度是 `a`。

3. 拖曳、等待權限、解除安裝中和被拒絕之後，盾牌都一直顯示，文字的位置也不改變。

4. 使用者看截圖後指出盾牌偏低。量測 200% 縮放的截圖，盾牌的中心比文字的中心低 2.5 像素，所以第 2 點的盾牌由 `ly + 1.0` 改為從 `ly` 開始。安裝畫面的勾選框和盾牌也比文字低 3 像素，因此 `draw_scope` 裡 `OPT_LABEL` 的文字框由 `OPT_Y - 9.0` 到 `OPT_Y + 11.0` 改為 `OPT_Y - 8.0` 到 `OPT_Y + 12.0`。勾選框和盾牌的位置不改變。位移使用整數，避免 100% 縮放時圖示變模糊。

## 測試

在 `view.rs` 的 `grace_tests` 新增 `盾牌和文字整組置中`。輸入是 `cx = 450.0`、`tw = 66.0`，預期是 `(406.0, 428.0)`，並確認盾牌左緣和文字右緣到 `cx` 的距離相同。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p stub -- --test-threads=1 grace_tests
cargo run --release --example ui_shots -p stub -- ../實驗/107-輸出
```

## 不要做的事

- 不要 commit，不要改任務單以外的檔案。
- 不要手動執行安裝檔或解除安裝程式，不要觸發權限確認視窗。
- 不要加 `#[allow(...)]`。

## 回報時要逐項列出

- 改了哪些函式，以及四個指令的結果。
- 單子沒有寫到、自己判斷的地方。
