# 214：安裝中的「取消」和緩慢前進的進度條

- 狀態：完成（commit 標題「安裝期間可以按「取消」，等待時進度條緩慢前進」）。使用者在 2027-01-02 試用並確認
- 危險區：否
- 建議模型：DeepSeek，沒有回應時改用 Sonnet。實際由 Sonnet 完成
- 審查：Opus，畫面由使用者確認
- 依賴：213，因為修改相同的檔案
- 相關：[Issue 15](https://github.com/lx-kvn/Dew/issues/15)、`docs/hig-gaps.md` 的 B1、`docs/roadmap.md` 的「畫面和操作」、`ui-design` skill

## 要做什麼

安裝期間只能以關閉鈕或 Esc 取消，畫面上沒有說明。使用者在 2027-01-02 看過雛形，選擇和「變更…」相同外觀的文字「取消」，不使用按鈕，讓畫面保持簡潔。

進度條在兩次回報之間會停住。安裝大型檔案時看起來像是沒有回應，所以等待期間要緩慢前進。

兩項都只用在安裝畫面（`Mode::Install`，包含更新、重新安裝和降版）。解除安裝畫面不改變。

## 要改的檔案

- `crates/stub/src/ui/view.rs`、`window.rs`
- `crates/stub/src/ui/shots.rs`、`crates/stub/examples/ui_shots.rs`、`ui_background.rs`，只限於新增截圖

文字使用現有的 `texts::CANCEL`。其他檔案需要修改時停下來回報。文件由 Opus 更新。

## 1. 「取消」

### 顯示的條件

新增 `fn cancel_ready(&self) -> bool`，下列條件全部成立時是真。

- 模式是安裝，`working` 是真，`waiting` 和 `cancelling` 是假，`prev` 是 `None`。
- 目前是 `Page::Drag`，階段是 `Phase::Working`，`done` 是 `None`，`bar_vis.x` 大於 0.3。

繪製的不透明度是進度文字的不透明度（沒有背景圖時是 `progress_alpha`，有背景圖時是 `draw_drag_bar` 的 `content`）。`waiting` 或 `cancelling` 是真，或 `done` 是 `Some` 時不繪製。等待系統管理員權限期間不顯示，因為這時要在系統的視窗決定。

### 位置

新增 `fn cancel_rect(&self) -> D2D_RECT_F`，傳回文字框。

| 版面 | 位置 |
|---|---|
| 沒有背景圖 | 水平置中。上緣是 `progress_y() + 40`，高 16，字型是 `fonts.sub` |
| 有背景圖 | 右緣是 `w - bar::PAD`，和進度文字同一列，以 `bar::line_rect(…, cy, 11.0)` 取得。字型是 `fonts.bar_path` |

- 寬度是文字的寬度無條件進位再加 2，和 `change_rect` 相同。`Measured` 新增 `cancel_w`，有背景圖時使用量好的值。
- 有背景圖時，安裝畫面的進度條右端改成 `w - bar::PAD - cancel_w - PROGRESS_GAP`。按下「取消」之後文字消失，進度條的右端不移動。
- `progress_max_w` 在安裝模式也要保留「取消」和至少 `UNDO_BAR_MIN_W` 寬的進度條，做法和解除安裝的「復原」相同。
- 點擊範圍比文字框每一邊大 6。

### 外觀和操作

- `draw_change` 畫的文字連結抽成共用的函式，`draw_change` 和「取消」都使用它。顏色、滑過時的底線、按下時的顏色和鍵盤焦點框都要相同。「變更…」的外觀不可以改變。
- 新增 `Hit::Cancel` 和 `Stop::Cancel`。`hit` 在 `cancel_ready` 是真而且位於點擊範圍時傳回 `Hit::Cancel`，有背景圖時也要符合現有的 `in_bar`。
- `activate(Hit::Cancel)` 呼叫 `request_close`，不另外詢問，因為取消會還原，而且可以重新安裝。
- `focus_stops` 在 `cancel_ready` 是真時傳回 `vec![Stop::Cancel]`。`tab` 的行為和「復原」相同。
- Enter 只有在焦點是 `Stop::Cancel` 時才取消，空白鍵相同。沒有焦點時 Enter 不做任何事。
- 開始取消、收到結果或進入等待權限時，如果焦點是 `Stop::Cancel`，要清除焦點。

## 2. 緩慢前進的進度條

- `App` 新增 `creep: Option<Creep>`。`Creep` 記錄最近一次回報的進度 `reported: f32` 和之後經過的秒數 `idle: f32`。
- `work_progress` 在安裝模式設定 `reported`，並把 `idle` 歸零。同一個值再次回報時也歸零。開始安裝但是還沒有回報時，`reported` 是 0。
- 新增 `pub fn creeping(&self) -> bool`。安裝模式、`working` 是真、`waiting` 和 `cancelling` 是假，目前是 `Phase::Working` 的拖曳頁而且 `done` 是 `None` 時是真。
- 新增 `pub fn creep(&mut self, elapsed: f32)`。`creeping` 是假時不做任何事。

計算方式如下。上限是 `cap = reported + (0.99 - reported).max(0.0) * 0.3`，時間常數是 15 秒。

1. `idle += elapsed`。`idle` 不到 0.5 秒時結束。
2. `bar.target` 大於或等於 `cap` 時結束。
3. 新的目標值是 `cap - (cap - bar.target) * exp(-elapsed / 15)`。

- `elapsed` 最多算 1 秒，避免電腦從睡眠恢復時一次前進太多。
- 進度不可以後退。之後回報的值小於目前的目標值時，`work_progress` 現有的 `max` 會讓進度條停在原位。
- 收到結果之後由現有的程式把進度條補滿，所以等待期間最多只到 99%。
- 系統要求減少動態時也要前進，因為它代表工作仍在進行。

不可以讓 `animating` 在整個安裝期間都是真，否則畫面會以螢幕的更新頻率持續重畫。改用計時器，每 100 毫秒處理一次。

- `window.rs` 新增 `CREEP_TIMER`，值是 2。訊息迴圈每一輪處理完訊息之後，依照 `creeping` 的值啟動或停止它。狀態沒有改變時不可以重複呼叫 `SetTimer`，否則計時會一直重新開始。
- `WM_TIMER` 收到 `CREEP_TIMER` 時，以實際經過的時間呼叫 `creep`，再重畫。

## 3. 截圖

`Scene::Working` 已經會顯示「取消」。新增 `Scene::CancelHover` 和 `Scene::Cancelling`，在 `ui_shots` 各加上淺色和深色，在 `ui_background` 加上一張 `Scene::CancelHover`。檔名的編號接在現有的最後一個之後。

## 測試

| 測試 | 預期結果 |
|---|---|
| `安裝中按取消會要求還原` | 在 `cancel_rect` 中心按下並放開，`actions` 是一個 `Action::Cancel`，`quit` 是假 |
| `取消只會要求一次` | 按下之後 `cancel_ready` 是假，再按同一個位置沒有新的 `Action` |
| `等待權限時沒有取消` | `waiting` 是真時 `hit` 不是 `Hit::Cancel`，`focus_stops` 是空的。`elevation_ready` 之後可以使用 |
| `解除安裝沒有取消` | 倒數中和真正開始之後 `cancel_ready` 都是假 |
| `安裝中按_enter_要先移到取消才有作用` | 沒有焦點時沒有 `Action`，按 Tab 之後 Enter 和空白鍵都會取消 |
| `收到結果之後沒有取消` | `work_done` 之後 `cancel_ready` 是假，焦點已經清除 |
| `取消和其他內容不重疊` | 五種視窗比例、四種語言、有背景圖和沒有背景圖、全新安裝和更新，文字框都在視窗內，和進度文字、進度條都不重疊，而且進度條寬度至少是 `UNDO_BAR_MIN_W` |
| `進度條等待時緩慢前進` | 回報 0.4 之後以 0.1 秒呼叫，0.5 秒內目標值不變，10 秒後大於 0.4，10 分鐘後小於或等於 `0.4 + 0.59 * 0.3` |
| `進度條不會超過百分之九十九也不會後退` | 回報 0.98 之後等待 10 分鐘仍小於 0.99。前進之後回報較小的值，目標值不變 |
| `取消之後進度條停住` | `cancelling` 之後 `creep` 不改變目標值 |
| `等待期間畫面可以休眠` | 安裝中彈簧停止之後 `animating` 是假，`creeping` 是真 |

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p stub -- --test-threads=1
```

## 不要做的事

- 不要改變解除安裝的進度條、「復原」或倒數。
- 不要在按下「取消」之後再詢問。
- 不要 commit，也不要推送。
- 單子沒有寫到而需要自行判斷的地方，在回報中逐項列出。

## 審查重點

- 計時器在取消、收到結果和關閉視窗之後都會停止。
- 安裝期間沒有持續重畫。
- 「變更…」的繪製結果沒有改變。
