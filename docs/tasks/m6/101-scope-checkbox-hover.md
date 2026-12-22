# 101：加強勾選框在滑鼠移上去和按下時的變化

- 狀態：完成（commit 訊息開頭為「feat(stub): 加強勾選框在滑鼠移上去和按下時的變化」）。使用者已親手確認
- 危險區：否
- 建議模型：DeepSeek
- 審查：Opus 看 diff，使用者看截圖並親手移動滑鼠確認
- 依賴：096
- 相關：任務單 096、100 的「手測結果」，CONTEXT.md 的「安裝範圍」

## 要做什麼

096 在安裝畫面加了「安裝給此電腦上的所有使用者」的勾選框。2026-12-22 手測時，使用者回報滑鼠移上去時的變化太小，幾乎看不出來。目前的寫法有兩個原因讓變化不明顯。

- 沒勾選時，滑鼠移上去只把外框從 `t.tertiary` 換成 `t.sub`，兩個都是灰色。勾選時只把底色從 `t.accent` 換成 `t.accent_hover`，兩個藍色很接近。
- 顏色是一瞬間切換的，沒有漸變。

這張單把變化改大，加上按下時的變化，並以彈簧做出短暫的漸變。點擊的範圍不變。`scope_rect()` 已經包含方框、盾牌和文字，滑鼠移到文字上也算是移到勾選框上。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/ui/view.rs`
- `crates/stub/src/ui/shots.rs`
- `crates/stub/examples/ui_shots.rs`

## 1. 新增的狀態

在 `App` 加兩個欄位，並在建立 `App` 的地方初始化。

```rust
/// 滑鼠在勾選框上的程度，0 是不在上面，1 是在上面。
scope_hot: Spring,
/// 勾選框被按住的程度，0 是沒按，1 是按住。
scope_down: Spring,
```

兩個都用 `Spring::new(0.0, 0.15, 1.0)`。

## 2. 目標值

新增私有方法 `fn update_scope_targets(&mut self)`，依目前狀態設定兩個彈簧的 `target`。

| 條件 | `scope_hot.target` | `scope_down.target` |
|---|---|---|
| `self.s.scope` 是 `None`，或 `enabled` 是 `false`，或 `scope_ready()` 是 `false` | 0.0 | 0.0 |
| 以上都不成立，且 `self.hover == Hit::Scope`，且 `self.pressed == Some(Hit::Scope)` | 1.0 | 1.0 |
| 以上都不成立，且 `self.hover == Hit::Scope` | 1.0 | 0.0 |
| 其他 | 0.0 | 0.0 |

呼叫的地方如下。

- `set_hover` 的結尾。
- `mouse_down` 設定 `self.pressed` 之後。勾選框不是 `Hit::AppIcon`，所以要在 `return false` 之前呼叫。
- `mouse_up` 清掉 `self.pressed` 之後。
- `toggle_scope` 的結尾。切換後 `enabled` 不變，但呼叫一次可以保持一致。
- 其他把 `self.hover` 設成 `Hit::None` 或把 `self.pressed` 設成 `None` 的地方，例如換頁和 `mouse_leave`。實作時請用 `grep` 找出 `self.hover = Hit::None` 和 `self.pressed = None` 的每一處，逐一在後面呼叫。

改變目標值之後，只有在改變前畫面沒有動畫、而且目標值確實改變時，才把 `self.last_tick` 設成 `Instant::now()`。畫面沒有動畫時 `last_tick` 是很久以前的時間，不重設的話第一格的時間會太長。畫面正在動畫時重設會丟掉經過的時間，滑鼠在視窗上移動時，進行中的動畫和解除安裝的倒數會因此停住。

## 3. 動畫

- `advance` 裡，在 `match &mut self.page` 之前，對兩個彈簧呼叫 `run(dt, 0.002, instant)`。`instant` 是 `self.reduced`，減少動態時直接跳到目標值。
- `animating` 在兩個彈簧任一個沒有 `at_rest(0.002)` 時回傳 `true`。這個判斷放在 `match &self.page` 之前。

## 4. 畫法（`draw_scope`）

新增私有函式 `fn mix(a: D2D1_COLOR_F, b: D2D1_COLOR_F, t: f32) -> D2D1_COLOR_F`，四個分量各自以 `a + (b - a) * t` 計算，`t` 先夾在 0 到 1 之間。

令 `h = self.scope_hot.x.clamp(0.0, 1.0)`，`p = self.scope_down.x.clamp(0.0, 1.0)`。勾選框灰色（`enabled` 是 `false`）時，`h` 和 `p` 依目標值本來就是 0，不需要另外判斷。現有的 `hot` 變數刪掉。

沒勾選時的畫法如下。

- 底色是 `mix(t.box_bg, t.accent, 0.10 * h + 0.10 * p)`。滑鼠移上去時帶一點藍色，按下時再深一點。
- 外框顏色是 `mix(t.tertiary, t.accent, h)`。
- 外框粗細維持 1.2。

勾選時的畫法如下。

- 底色先算 `mix(t.accent, t.accent_hover, h)`，再算 `mix(前一步的結果, 黑色, 0.18 * p)`。黑色是 `rgba(0x000000, 1.0)`。
- 深色模式的 `t.accent` 和 `t.accent_hover` 太接近，使用者實際操作時看不出變化。所以深色模式的第一步改為 `mix(t.accent, 白色, 0.20 * h)`，滑鼠移上去時變亮，第二步不變。
- 勾號維持白色，粗細不變。

其他部分不變，包括盾牌、文字、文字顏色、灰色時的透明度、淡出的透明度和游標。游標維持箭頭，因為 Windows 的勾選框不會換成手形。

## 5. 截圖

`shots.rs` 的 `Scene` 加兩種。

```rust
/// 滑鼠在勾選框上
ScopeHover,
/// 滑鼠在勾選框上並按住
ScopePressed,
```

`view.rs` 加兩個截圖用的方法 `pub fn shot_scope_hover(&mut self)` 和 `pub fn shot_scope_pressed(&mut self)`。前者把 `self.hover` 設成 `Hit::Scope` 並呼叫 `update_scope_targets`，再對兩個彈簧呼叫 `settle()`。後者另外把 `self.pressed` 設成 `Some(Hit::Scope)`。`shots.rs` 的 `shoot` 裡對應呼叫這兩個方法。

`ui_shots.rs` 在 `44-blocked-both` 後面加四張，淺色和深色各拍一次，與現有的寫法相同。

| 檔名 | 畫面資料 | 場景 |
|---|---|---|
| `45-scope-off-hover` | `scope_off` | `ScopeHover` |
| `46-scope-off-pressed` | `scope_off` | `ScopePressed` |
| `47-scope-on-hover` | `scope_on` | `ScopeHover` |
| `48-scope-on-pressed` | `scope_on` | `ScopePressed` |

## 6. 不處理的情況

- 不改點擊範圍、文字、盾牌和版面位置。
- 不加鍵盤焦點框。勾選框目前不能用 Tab 選到，這張單也不處理。
- 不改 `crates/ui` 的顏色表。

## 做完長什麼樣子

- 滑鼠移到勾選框的方框、盾牌或文字上時，方框在約 0.15 秒內明顯變色。移開時以同樣的速度變回來。
- 按住時方框再深一點，放開後回到滑鼠移上去的樣子。
- 灰色的勾選框在滑鼠移上去和按下時都不變色。
- 減少動態開啟時，顏色直接切換，沒有漸變。
- 截圖 45～48 的淺色和深色各一張，共 8 張。

## 測試

在 `view.rs` 的 `mod tests` 加以下測試。建立 `App` 的方式照現有的 `勾選框_可以切換`，取座標用現有的 `scope_center`。

| 測試名稱 | 情境 | 預期 |
|---|---|---|
| `勾選框_滑鼠移上去時目標是一` | 可以切換的勾選框，對 `scope_center` 呼叫 `mouse_move` | `scope_hot.target == 1.0`，`scope_down.target == 0.0` |
| `勾選框_按住時兩個目標都是一` | 同上，再呼叫 `mouse_down` | 兩個 `target` 都是 1.0 |
| `勾選框_移開後目標回到零` | 移上去之後呼叫 `mouse_leave` | 兩個 `target` 都是 0.0 |
| `勾選框_灰色時沒有變化` | `enabled` 是 `false` 的勾選框，移上去並按下 | 兩個 `target` 都是 0.0 |
| `勾選框_滑鼠移上去時要畫動畫` | 可以切換的勾選框，移上去後還沒呼叫 `advance` | `animating()` 是 `true` |
| `顏色_mix_的兩端和中間` | `mix(a, b, 0.0)`、`mix(a, b, 1.0)`、`mix(a, b, 0.5)` 和 `mix(a, b, 2.0)` | 分別等於 `a`、`b`、兩者的平均和 `b` |

如果 `mouse_down` 或 `mouse_move` 的簽章需要的參數跟上表不同，照實際簽章呼叫，並在回報中說明。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
cargo run --release --example ui_shots -p stub -- ../實驗/101-shots
```

## 不要做的事

- 不要執行安裝檔，不要開啟真的安裝畫面，不要帶 `--cleanup` 執行任何東西。
- 不要改上面列出以外的檔案。
- 不要 commit。
- 不要加 `#[allow(...)]`。

## 回報時要逐項列出

- 改了哪些函式，新增了哪些欄位和方法。
- 加了 `update_scope_targets` 呼叫的每一個位置。
- 每個新測試的名稱和結果，以及五個指令的結果。
- 截圖的輸出位置。
- 單子沒有寫到、自己判斷的地方。

## 實作與確認

- 審查時發現第一版的 `update_scope_targets` 每次呼叫都重設 `last_tick`，會讓解除安裝的倒數在移動滑鼠時停住。修正後加了測試 `勾選框_動畫中移動滑鼠不重設時間`。`set_hover` 也改成只在路徑的目標值改變時才重設 `last_tick`。
- 2026-12-22 使用者在 release 版的測試安裝畫面親手移動滑鼠。第一版在深色模式勾選時看不出變化，改為往白色混合後，使用者確認看得出來。

