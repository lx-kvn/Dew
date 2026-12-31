# 204：切換鈕的游標回應和過渡動畫，以及開關的按壓動畫

- 狀態：程式已完成，commit 是「fix(packager): 加入切換鈕的回應並修正開關的抽動」。使用者在 2027-01-01 試用之後確認
- 危險區：否
- 建議模型：Sonnet
- 審查：Opus，動畫由使用者操作確認
- 依賴：203
- 相關：ADR-0023、[Issue 7](https://github.com/lx-kvn/Dew/issues/7)、`ui-design` skill、`apple-design` skill

## 要做什麼

使用者在 2026-12-31 試用打包工具之後回報兩個問題。

1. 選圖子頁的「安裝／解除安裝」和「淺色／深色」切換鈕，在游標移上去時沒有任何變化，切換時選取的底色也直接跳到另一邊。
2. 快速按一下「套用圓角」開關時，圓鈕看起來像在抽動。

第二個問題有兩個原因。按下的當下圓鈕就開始拉長，所以快速按一下也會先變形再縮回。`draw_switch` 又依照 `target` 決定拉長的方向，放開時 `target` 立刻改變，拉長的方向也立刻相反，圓鈕因此在一格之內向另一側跳動，最多 4 DIP。

## 要改的檔案

- `crates/packager/src/view.rs`
- `crates/packager/src/stage_page.rs`
- `crates/packager/src/window.rs`

其他檔案不要修改。需要修改時停下來回報。

## 1. 開關（五個開關共用）

### 按住一段時間才拉長

- 新增常數 `const LIFT_DELAY: f32 = 0.2;`，單位是秒。
- `App` 新增欄位 `lift_wait: Option<f32>`，記錄還要等待幾秒才拉長。沒有等待時是 `None`。
- `sync_lift` 的條件（按住開關，而且游標仍在這個開關上）維持不變。
  - 條件成立，而且 `lift.target` 是 0、`lift_wait` 是 `None` 時，把 `lift_wait` 設成 `Some(LIFT_DELAY)` 並呼叫 `kick()`。此時不改變 `lift.target` 和 `lift_hit`。
  - 條件不成立時，把 `lift_wait` 設成 `None`。`lift.target` 是 1 時改成 0 並呼叫 `kick()`。
- `step_dt` 在 `lift.run` 之前扣除 `dt`。剩餘時間小於或等於 0 時，`lift_wait` 改成 `None`，`lift_hit` 設成 `pressed`，`lift.target` 設成 1。等待期間 `moving` 必須是 `true`，否則計時會停止。
- 減少動態時（`reduced`）完全不拉長，也不等待。
- 換頁或其他把 `pressed` 直接設成 `None` 的地方，也不可以讓等待中的開關之後才拉長。`step_dt` 在時間到的時候要重新檢查條件，條件不成立就只清除 `lift_wait`。

### 按下的當下要有回應

- `SwitchDraw` 新增 `down: bool`，代表按住而且游標仍在這個開關上。`down` 時對軌道的顏色套用兩次 `shade`，`hot` 但沒有按住時維持一次。五個呼叫的地方都要填入。

### 拉長的方向要連續

- 移除 `SwitchDraw::target`。
- 圓鈕的左緣是 `kx - stretch * on`，右緣是 `kx + 20 + stretch * (1 - on)`。關閉時向右拉長，開啟時向左拉長，兩者之間隨 `on` 連續變化。因此圓鈕不會跳動，也不會超出軌道。
- 把這個計算抽成純函式 `fn knob_span(left: f32, on: f32, stretch: f32) -> (f32, f32)`，`left` 是軌道的左緣，`stretch` 是 0 到 1 的拉長程度，回傳圓鈕的左緣和右緣。

## 2. 選圖子頁的兩組切換鈕

### 狀態

在 `stage_page.rs` 新增：

```rust
/// 一組切換鈕的動畫。
pub struct ToggleAnim {
    /// 選取的底色的位置。0 是左半，1 是右半。
    pub thumb: Spring,
    /// 左右兩半的游標回應，0 到 1。
    pub hot: [Spring; 2],
}
```

- `thumb` 使用 `Spring::new(x, 0.3, 1.0)`，`hot` 使用 `Spring::new(0.0, 0.15, 1.0)`。
- `App` 新增 `view_toggle` 和 `theme_toggle` 兩個 `ToggleAnim`。放在 `App` 或 `StageState` 由實作決定，以不需要複製程式為準。
- 新增 `App::sync_toggles(&mut self)`，依照 `stage.uninstall_view`、`stage.dark_view`、`hover` 和 `page` 設定所有目標。目標有改變時呼叫 `kick()`。減少動態時直接到位。
  - `thumb` 的目標是目前選取的一半。
  - 沒有選取而且游標停在上面的一半，`hot` 的目標是 1。其他情況是 0。已經選取的一半按下去不會有作用，所以沒有游標回應。
- 下列地方要呼叫 `sync_toggles`：`mouse_move`、`mouse_leave`、`mouse_down`、`mouse_up`、`mouse_cancel`、`choose_stage` 改變預覽的畫面之後，以及 `window.rs` 處理 `StageInstallView`、`StageUninstallView`、`StageLightView`、`StageDarkView` 之後。使用鍵盤切換時也要有過渡動畫。
- `window.rs` 目前直接修改 `uninstall_view` 和 `dark_view`。改成呼叫 `App::set_uninstall_view(bool)` 和 `App::set_dark_view(bool)`，由這兩個函式修改欄位並呼叫 `sync_toggles`。
- `open_stage` 把兩個 `thumb` 直接放到定位，`hot` 歸零，不播放動畫。
- `step_dt` 推進全部六個彈簧，`eps` 使用 0.002，並且計入 `moving`。

### 繪製

`draw_toggle` 依照下列順序繪製，除了特別說明的部分，顏色和圓角維持不變。

1. 整體的底色。
2. 左右兩半的游標回應。範圍和選取的底色相同，也就是各邊內縮 2，圓角 6。顏色是 `t.btn2_hover`，不透明度是 `hot` 的值。確認淺色和深色模式下都看得出來和 `t.btn2` 的差別。
3. 按住沒有選取的一半時，再把第 2 點的顏色用 `shade` 加強一次。按下的當下就要改變，不經過彈簧。
4. 選取的底色，左緣依照 `thumb.x` 在左右兩半之間內插。只畫一次。
5. 兩半的文字。文字畫在底色的上面，切換途中也不淡出。
6. 鍵盤焦點框。

`shade` 目前是 `view.rs` 的私有函式時，改成 `pub(crate)`。

## 3. 測試

現有測試依照新的行為修改。不可以只刪除斷言。

`view.rs`：

| 測試 | 內容 |
|---|---|
| `快速按一下開關時圓鈕不拉長` | 按下，推進 0.1 秒，放開，再推進 0.5 秒。全程 `lift.x` 是 0，而且 `mouse_up` 回傳這個開關 |
| `按住開關一段時間後圓鈕才拉長` | 按下，推進 0.1 秒時 `lift.target` 是 0，超過 `LIFT_DELAY` 之後是 1。每一格的 `dt` 用 1/60 |
| `等待拉長時移開就不拉長` | 按下，把游標移出開關，推進 0.5 秒，`lift.x` 是 0 |
| `等待拉長時moving是真` | 按下後推進一格，`moving` 是 `true` |
| `圓鈕的左右邊緣連續而且不超出軌道` | `on` 和 `stretch` 各取 0 到 1 之間每 0.05 一個值。邊緣都在軌道內，相鄰兩個 `on` 的邊緣差距不超過 1.1 DIP |
| `長按後放開時圓鈕不跳動` | 拉長到位後放開並切換開關，比較放開前後的 `knob_span`，兩個邊緣完全相同 |
| `減少動態時開關不拉長` | `reduced` 時按住 0.5 秒，`lift.x` 是 0，`lift_wait` 是 `None` |

`stage_page.rs`：

| 測試 | 內容 |
|---|---|
| `游標移到沒有選取的一半才有回應` | 兩組切換鈕各測左右兩半 |
| `切換時選取的底色滑到另一半` | 切換後 `thumb.target` 立刻改變，`thumb.x` 還沒有改變。推進 1 秒後到位，`moving` 變成 `false` |
| `切換途中再切換回來時從目前的位置返回` | 推進幾格後切換回來，`thumb.x` 沒有跳動 |
| `選擇解除安裝的背景圖時底色一起滑過去` | 透過 `choose_stage` 切換預覽，`thumb.target` 是 1 |
| `開啟子頁時底色直接在定位` | 深色模式開啟子頁，`theme_toggle.thumb.x` 是 1 |
| `減少動態時底色直接到位` | `reduced` 時切換後 `thumb.x` 立刻等於目標 |

測試不可以依賴執行測試的電腦的「減少動態」設定。使用現有測試的做法固定 `reduced`。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p packager
```

## 審查時會檢查的地方

- 放開開關的那一格，圓鈕的位置和前一格是否連續。
- 等待拉長的時間在換頁、開啟對話框和滑鼠被其他視窗搶走之後是否清除。
- 動畫結束之後 `moving` 是否變成 `false`，避免持續重畫。
- 所有修改 `uninstall_view` 和 `dark_view` 的地方是否都更新了動畫的目標。

## 不要做的事

- 不要修改切換鈕和開關的位置、大小和文字。
- 不要 commit，也不要開啟 `Dew.exe`。測試不可以在使用者的桌面顯示視窗。
- 單子沒有寫到、需要自行判斷的地方，在回報中逐項列出。
