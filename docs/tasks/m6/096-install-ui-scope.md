# 096：安裝畫面新增範圍的勾選框、等待權限的狀態和新的結果頁

- 狀態：完成（commit 訊息開頭為「feat(stub): 安裝畫面新增範圍的勾選框」）。使用者尚未看截圖
- 危險區：否。這張單只改安裝畫面（`crates/stub/src/ui/`），不碰任何寫入檔案或登錄表的程式。`main.rs` 只補上新欄位，行為不變
- 建議模型：DeepSeek
- 審查：Opus＋使用者看截圖
- 依賴：093、095
- 相關：ADR-0015 第 1、2、5 節，實驗 13（`experiments/13-elevation/src/ui.rs` 的 `draw_scope`），CONTEXT.md 的「安裝範圍」「寫檔程式」

## 要做什麼

整台電腦的範圍要讓安裝的人看得到，也能切換。這張單只做安裝畫面這一端，讓畫面能夠：

1. 在拖曳頁下方顯示範圍的勾選框，可以切換，也可以顯示成不能切換的灰色。
2. 圖示放進資料夾後，範圍是整台電腦時，顯示「正在等待系統管理員權限…」，並在權限確認視窗出現的期間把視窗暫時設為最上層。
3. 顯示三種新的結果。第一種是使用者在權限確認視窗按了「否」。第二種是寫檔程式中途結束。第三種是寫檔程式沒有啟動。
4. 開啟時直接顯示三種「不安裝」的結果頁。

畫面要做的事透過 `Worker` 和 `Notifier` 交給呼叫的人。真正以 `runas` 啟動寫檔程式、改用 `check_scopes` 和 `remote::drive`，是任務單 100 的工作，不在這張單裡。這張單做完時，`main.rs` 傳給畫面的新欄位一律是「不顯示」，所以實際的安裝檔看起來和現在完全相同。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/ui/mod.rs`
- `crates/stub/src/ui/view.rs`
- `crates/stub/src/ui/window.rs`
- `crates/stub/src/ui/gfx.rs`
- `crates/stub/src/ui/shots.rs`
- `crates/stub/examples/ui_shots.rs`
- `crates/stub/src/main.rs`：只在三個建立 `Screen` 的地方補上新欄位，見第 1 節最後
- `crates/stub/Cargo.toml`：只有在 `SHGetStockIconInfo` 需要新的 windows crate feature 時才改
- `docs/tasks/m6/096-install-ui-scope.md`、`docs/tasks/README.md`（完成時改狀態）

## 1. 新的型別與欄位（`ui/mod.rs`）

```rust
/// 拖曳頁下方範圍的勾選框。`Screen::scope` 是 `None` 時不畫。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ScopeOption {
    /// 目前勾選的範圍。`true` 代表整台電腦。
    pub machine: bool,
    /// 能不能切換。`false` 時勾選框畫成灰色，點了沒有反應。
    pub enabled: bool,
    /// 切換到另一個範圍時，要換上的安裝路徑和撞名資訊。`enabled` 是 `false` 時是 `None`。
    pub other: Option<ScopeTarget>,
}

/// 某一個範圍的安裝位置（顯示用）。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ScopeTarget {
    pub install_path: String,
    pub conflict: Option<ConflictPrompt>,
}

/// 開啟時就不安裝的原因（ADR-0015 第 5 節）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Blocked {
    /// 已安裝給目前使用者，此版本鎖定整台電腦
    LockedToMachine,
    /// 已安裝給整台電腦，此版本鎖定目前使用者
    LockedToUser,
    /// 兩種範圍都已安裝
    InstalledInBoth,
}
```

`Screen` 新增兩個欄位，放在 `conflict` 之後：

```rust
    /// 範圍的勾選框。解除安裝畫面一律是 `None`。
    pub scope: Option<ScopeOption>,
    /// 開啟時就不安裝。`Some` 時直接顯示不安裝的結果頁，優先於 `already_installed`。
    pub blocked: Option<Blocked>,
```

`Outcome` 新增三個值，放在 `InstallInUse` 之後：

```rust
    /// 使用者在權限確認視窗按了「否」：回到拖曳頁，勾選框下方顯示說明
    ElevationDenied,
    /// 寫檔程式在安裝途中意外結束：未完成的變更要等下次執行安裝程式時還原
    InstallInterrupted,
    /// 寫檔程式沒有啟動，或啟動後沒有連上：沒有變更任何檔案
    InstallNotStarted,
```

`Worker` 新增一個有預設實作的方法，放在 `use_proposed` 之後：

```rust
    /// 使用者切換了範圍。`machine` 是切換後的值。之後的 `start` 要用這個範圍安裝。
    fn set_scope(&mut self, _machine: bool) {}
```

`pub use` 加上 `Blocked`、`ScopeOption`、`ScopeTarget`。

`main.rs` 裡建立 `Screen` 的三個地方（`screen_for`，以及大約第 1142 行解除安裝用的那一個，第三個若存在也一樣）都補上 `scope: None, blocked: None`。`main.rs` 的其他地方不要改。`main.rs` 的 `match` 若因為 `Outcome` 多了新值而無法編譯，新值一律對到和 `Outcome::InstallRolledBack(Cause::Other)` 相同的處理，並在回報中列出改了哪幾行。

## 2. 勾選框（`view.rs`、`gfx.rs`）

### 外觀

照實驗 13 的 `draw_scope` 和 `scope_rect`，以下是要用的數值。

- `const OPT_Y: f32 = 366.0;` 是勾選框那一列的垂直中心。`const OPT_LABEL: &str = "供此電腦的所有使用者使用";`。
- 整列水平置中。寬度是 `16（勾選框）+ 8 + 16（盾牌）+ 6 + 文字寬度`，文字寬度以 `measure(&self.dw, OPT_LABEL, &self.fonts.label, 400.0).0` 量。左邊界 `l = ((W - 總寬) / 2.0).round()`。
- 勾選框是 `rect(l, OPT_Y - 8, l + 16, OPT_Y + 8)`，圓角 4。
  - 勾選時填 `t.accent`，滑過時填 `t.accent_hover`，中間用白色畫勾。勾的兩條線是 `(4, 0.5)→(7, 3.5)` 和 `(7, 3.5)→(12, -3.5)`，座標相對 `(l, OPT_Y)`，線寬 2，端點用 `g.round`。
  - 沒勾選時填 `t.box_bg`，外框畫在 `rect(l + 0.5, OPT_Y - 7.5, l + 15.5, OPT_Y + 7.5)`，圓角 3.5，線寬 1.2。外框平常用 `t.tertiary`，滑過時用 `t.sub`。ADR-0015 規定外框平常要比較淡，滑過才變亮。
- 盾牌畫在 `rect(l + 24, OPT_Y - 8, l + 40, OPT_Y + 8)`，見下面「盾牌圖示」。
- 文字畫在 `rect(l + 46, OPT_Y - 9, l + 46 + 文字寬度 + 2, OPT_Y + 11)`，字型 `fonts.label`，顏色 `t.text`。
- 點擊範圍是 `rect(l - 6, OPT_Y - 14, l + 總寬 + 6, OPT_Y + 14)`。請寫成 `fn scope_rect(&self) -> D2D_RECT_F`。
- `enabled` 是 `false` 時，整列（勾選框、盾牌、文字）的透明度乘上 `0.45`，滑過時的顏色變化不生效。

### 什麼時候畫

- 只有 `Page::Drag`、`Mode::Install`、`self.s.scope` 是 `Some` 時才畫。
- 透明度乘上頁面的透明度 `a` 和 `d.icon_alpha()`，所以圖示放進資料夾之後勾選框跟著淡出。
- 撞名的詢問頁、結果頁都不畫。

### 盾牌圖示

在 `gfx.rs` 的 `IconSources` 新增 `pub shield: Option<IWICBitmap>`，以 `SHGetStockIconInfo(SIID_SHIELD, SHGSI_ICON | SHGSI_SMALLICON, …)` 取得小圖示，再以 `CreateBitmapFromHICON` 轉成 WIC 點陣圖，用完 `DestroyIcon`。寫法照實驗 13 `gfx.rs` 的 `shield_icon`。`Gfx` 新增 `pub shield: Option<ID2D1Bitmap>`，轉換方式和其他圖示相同。取不到時是 `None`，畫面上不畫盾牌，其他照常。

### 命中與切換

- `Hit` 新增 `Scope`。`hit()` 在下列條件都成立時，滑鼠落在 `scope_rect()` 內回傳 `Hit::Scope`：
  - 目前是 `Page::Drag`，`d.phase` 是 `Phase::Idle` 或 `Phase::Returning`。
  - `self.s.scope` 是 `Some` 而且 `enabled` 是 `true`。
  - `self.prev` 是 `None`，也就是不在換頁的動畫中。
  - `self.waiting` 是 `false`（見第 3 節）。
- 條件不成立時不回傳 `Hit::Scope`，所以灰色的勾選框不會有滑過的效果，點了也沒有反應。
- 在 `Hit::Scope` 上按下再放開時呼叫 `toggle_scope()`。滑鼠游標比照按鈕。

`pub fn toggle_scope(&mut self)` 的步驟如下：

1. 上面的條件不成立就直接返回。
2. `self.denied = false`（見第 4 節）。
3. 把 `scope.machine` 反過來。
4. 把 `self.s.install_path`、`self.s.conflict` 和 `scope.other` 的 `install_path`、`conflict` 互換。互換之後 `other` 裝的是切換前的那一組，所以再切換一次就會換回來。
5. `self.actions.push(Action::SetScope(scope.machine))`。

`Action` 新增 `SetScope(bool)`。`window.rs` 處理 `Action` 的地方新增 `Action::SetScope(m) => work.set_scope(m)`。

勾選框沒有鍵盤操作，這張單不做。

## 3. 等待權限（`view.rs`、`window.rs`）

### 狀態

`App` 新增 `pub waiting: bool`，初始為 `false`。

目前 `self.actions.push(Action::Start)` 出現在三個地方（約第 878、993、1261 行）。請把三處改成呼叫同一個私有方法 `fn push_start(&mut self)`，它做兩件事：

1. `self.waiting = self.s.scope.as_ref().is_some_and(|s| s.machine)`。
2. `self.actions.push(Action::Start)`。

`waiting` 在下列任何一件事發生時變回 `false`：收到 `Notifier::foreground`（`App::elevation_ready()`）、收到進度（`work_progress`）、收到結果（`work_done`）。

### 畫面

`waiting` 為 `true` 時：

- 拖曳頁不畫進度條和「正在安裝…」那一行。
- 安裝路徑原本出現的位置，也就是 `rect(TARGET.0 - 150, ly + 22, TARGET.0 + 150, ly + 38)`，改畫「正在等待系統管理員權限…」，字型 `fonts.sub`，顏色 `t.sub`。這時不畫安裝路徑。
- 關閉按鈕照常可以按，按了照現有的流程要求取消。

### 暫時置頂

照 ADR-0015 第 2 節。下列都在 `window.rs` 的 UI 執行緒做。

- 處理 `Action::Start` 時，如果 `with_app(|a| a.waiting)` 是 `true`，先呼叫 `SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE)`，再呼叫 `SetTimer(hwnd, TOPMOST_TIMER, 10_000, None)`，最後才呼叫 `work.start(...)`。順序不能反過來，因為 `start` 開的執行緒會馬上呼叫 `runas`。
- 新增一個私有函式 `fn release_topmost(hwnd: HWND)`。它在置頂中時呼叫 `SetWindowPos(hwnd, Some(HWND_NOTOPMOST), …同上的旗標)` 和 `KillTimer(hwnd, TOPMOST_TIMER)`，不在置頂中時什麼都不做。是否置頂中用一個 `thread_local` 的 `Cell<bool>` 記錄。
- 下列三種情況呼叫 `release_topmost`：
  - 收到 `WM_FOREGROUND`（見下面）。
  - 收到 `WM_DONE`。
  - 收到 `WM_TIMER` 而且 id 是 `TOPMOST_TIMER`。這是保險，避免寫檔程式一直沒有回報時視窗永遠置頂。

### 交還前景

`Notifier` 新增：

```rust
    /// 寫檔程式已經交還前景的權利（`AllowSetForegroundWindow`）。
    /// 畫面會把自己拉到前景並取消暫時置頂。
    pub fn foreground(&self)
```

它以 `PostMessageW` 送出新的 `WM_FOREGROUND`（`WM_APP + 4`）。`wndproc` 收到時依序呼叫 `SetForegroundWindow(hwnd)`、`release_topmost(hwnd)`、`with_app(|a| a.elevation_ready())`，再要求重畫。`elevation_ready` 只把 `waiting` 設為 `false` 並更新 `last_tick`。

## 4. 新的結果（`view.rs`）

### 按了「否」

`work_done` 收到 `Outcome::ElevationDenied` 時，不走現有「把結果交給拖曳頁的動畫」的路，而是立刻：

1. `self.working = false`、`self.cancelling = false`、`self.waiting = false`。
2. `self.result = Some(Outcome::ElevationDenied)`。
3. `self.denied = true`。`denied` 是 `App` 的新欄位，初始為 `false`。
4. `self.go_to(Page::Drag(Drag::new(self.mode)))`，回到圖示在原位的拖曳頁。
5. 更新 `last_tick`。

`denied` 為 `true` 時，拖曳頁在勾選框下方畫「未取得系統管理員權限。」，位置 `rect(0, OPT_Y + 17, W, OPT_Y + 33)`，置中，字型 `fonts.sub`，顏色 `t.danger_text`，透明度和勾選框相同。`denied` 在下列情況變回 `false`：`toggle_scope` 成功切換時，以及在 `Hit::AppIcon` 上按下滑鼠開始拖曳時。

使用者這時可以再拖一次，會再出現一次權限確認視窗。也可以先取消勾選，改裝給目前使用者。

### 寫檔程式中途結束、沒有啟動

這兩個結果走現有的結果頁路徑（和 `InstallRolledBack` 一樣顯示在 `Info` 頁）。

| 結果 | 符號 | 標題 | 說明文字 | 按鈕 |
|---|---|---|---|---|
| `InstallInterrupted` | `Glyph::Cross` | `format!("無法{}「{n}」", self.verb())` | 安裝已中斷。下次執行安裝程式時，會還原未完成的變更。 | 「關閉」，主要按鈕 |
| `InstallNotStarted` | `Glyph::Cross` | `format!("無法{}「{n}」", self.verb())` | 沒有變更任何檔案。 | 「關閉」，主要按鈕 |

`n` 是 `self.s.name`。`verb()` 在升級時是「更新」，所以升級時的標題是「無法更新「Haze」」，和現有的失敗頁一致。

`ElevationDenied` 不會走到結果頁。若 `show_result` 的 `match` 需要涵蓋它，就讓它和 `InstallNotStarted` 顯示相同的頁面，並在注釋中寫明這條路正常不會走到。

## 5. 開啟時就不安裝（`view.rs`）

`App::new` 目前在 `Mode::Install && already_installed` 時改顯示 `blocked_info()`。改為先檢查 `self.s.blocked`：

- `Mode::Install` 而且 `blocked` 是 `Some(b)` 時，顯示 `Page::Info(self.scope_blocked_info(b))`。
- 否則照舊檢查 `already_installed`。

`fn scope_blocked_info(&self, b: Blocked) -> Info` 的內容如下。符號一律是 `Glyph::Info`，和現有的「已安裝」頁相同。標題一律是 `format!("無法安裝「{n}」")`。按鈕只有「關閉」（`Act::Done`，主要按鈕）。

| `Blocked` | 說明文字 |
|---|---|
| `LockedToMachine` | 「{n}」已安裝給目前使用者，此版本只能安裝給此電腦的所有使用者。解除安裝目前的版本後，再安裝一次。 |
| `LockedToUser` | 「{n}」已安裝給此電腦的所有使用者，此版本只能安裝給目前使用者。解除安裝目前的版本後，再安裝一次。 |
| `InstalledInBoth` | 「{n}」同時安裝給目前使用者和此電腦的所有使用者。解除安裝其中一份後，再安裝一次。 |

這三頁的結果（`run` 傳回的 `Outcome`）和現有的「已安裝」頁相同，也就是沒有結果。

## 6. 截圖（`shots.rs`、`examples/ui_shots.rs`）

`Scene` 新增兩個值：

- `Waiting`：拖曳頁，圖示已經放進資料夾，`waiting` 是 `true`。做法照 `shot_working`，但不設進度，並把 `waiting` 設為 `true`。
- `Denied`：拖曳頁在原位，`denied` 是 `true`。

`ui_shots.rs` 的 `screen()` 補上 `scope: None, blocked: None`，既有的截圖不變。在既有清單的最後，接著目前最後一個編號，新增下列截圖（名稱的數字部分接著排）：

| 名稱 | `Screen` | `Scene` |
|---|---|---|
| `NN-scope-off` | 安裝，`scope = Some(ScopeOption { machine: false, enabled: true, other: Some(整台電腦的路徑) })` | `Initial` |
| `NN-scope-on` | 同上但 `machine: true`，`install_path` 是 `C:\Program Files\Haze` | `Initial` |
| `NN-scope-fixed` | 安裝，`InstallKind::Upgrade`，`scope = Some(ScopeOption { machine: true, enabled: false, other: None })` | `Initial` |
| `NN-scope-waiting` | 同 `scope-on` | `Waiting` |
| `NN-scope-denied` | 同 `scope-on` | `Denied` |
| `NN-install-interrupted` | 安裝 | `Result(Outcome::InstallInterrupted)` |
| `NN-install-not-started` | 安裝 | `Result(Outcome::InstallNotStarted)` |
| `NN-blocked-locked-machine` | 安裝，`blocked = Some(Blocked::LockedToMachine)` | `Initial` |
| `NN-blocked-locked-user` | 安裝，`blocked = Some(Blocked::LockedToUser)` | `Initial` |
| `NN-blocked-both` | 安裝，`blocked = Some(Blocked::InstalledInBoth)` | `Initial` |

路徑一律用假的，例如 `C:\Users\x\AppData\Local\Programs\Haze` 和 `C:\Program Files\Haze`。

## 7. 測試（`view.rs` 的 `tests`）

測試裡建立 `Screen` 的地方都補上 `scope: None, blocked: None`。新增下列測試，名稱可以略有不同，但要在回報中對照列出。

- `勾選框_沒有範圍時不畫也點不到`：`scope` 是 `None` 時，`scope_rect()` 中心的 `hit()` 不是 `Hit::Scope`。
- `勾選框_可以切換`：`scope` 是 `machine: false, enabled: true` 時，中心的 `hit()` 是 `Hit::Scope`。呼叫 `toggle_scope()` 後，`machine` 是 `true`，`actions` 含 `Action::SetScope(true)`。
- `勾選框_切換時換上另一個範圍的路徑`：切換後 `s.install_path` 是原本 `other` 的路徑，`other` 是原本的路徑。再切換一次回到原狀。`conflict` 也一起互換。
- `勾選框_灰色時點不到`：`enabled: false` 時中心的 `hit()` 不是 `Hit::Scope`，`toggle_scope()` 不改變任何東西，也不加入任何 `Action`。
- `勾選框_拖曳中點不到`：`d.phase` 是 `Phase::Dragging` 時中心的 `hit()` 不是 `Hit::Scope`。
- `勾選框_在圖示和底下文字之間`：`scope_rect()` 的 `top` 大於 `TARGET.1 + ICON / 2.0 + 12.0 + 38.0`（安裝路徑那一行的底部），`bottom` 加上 33 小於等於 `H`。
- `整台電腦_放進資料夾後等待權限`：`machine: true` 時走一次放進資料夾的流程（照既有測試觸發 `Action::Start` 的寫法），`waiting` 是 `true`，`actions` 含 `Action::Start`。
- `目前使用者_放進資料夾後不等待`：`machine: false` 時同上，`waiting` 是 `false`。
- `等待中_收到前景就結束等待`：`waiting` 為 `true` 時呼叫 `elevation_ready()`，`waiting` 變成 `false`。
- `等待中_收到進度就結束等待`：同上，改呼叫 `work_progress(0.1)`。
- `按否_回到拖曳頁並顯示說明`：`work_done(Outcome::ElevationDenied)` 後，`page` 是 `Page::Drag`，`phase` 是 `Phase::Idle`，`denied` 是 `true`，`working` 和 `waiting` 都是 `false`。
- `按否後_切換範圍就清掉說明`：接著呼叫 `toggle_scope()`，`denied` 變成 `false`。
- `中途結束_顯示會在下次還原`：`show_result(&Outcome::InstallInterrupted)` 後，標題是「無法安裝「Haze」」，說明文字是「安裝已中斷。下次執行安裝程式時，會還原未完成的變更。」。
- `沒有啟動_顯示沒有變更`：同上，`InstallNotStarted` 的說明文字是「沒有變更任何檔案。」。
- `不安裝_三種原因的文字`：`blocked` 分別是三個值時，`App::new` 之後的頁面是 `Page::Info`，標題是「無法安裝「Haze」」，說明文字和第 5 節的表一字不差。
- `不安裝_優先於已安裝`：`blocked` 是 `Some` 而且 `already_installed` 是 `true` 時，顯示的是不安裝的頁面。

## 做完長什麼樣子

- 三個自動檢查都通過，stub 的測試用 `--test-threads=1` 跑。
- 上面列出的測試都存在。
- `cargo run --release --example ui_shots -p stub -- ../實驗/096-shots` 產出新的截圖，淺色和深色各一組。既有的截圖和修改前相同。
- `main.rs` 傳給畫面的 `scope` 和 `blocked` 都是 `None`，所以實際的安裝檔看起來和修改前相同。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
cargo run --release --example ui_shots -p stub -- ../實驗/096-shots
```

## 不要做的事

- 不要以 `runas` 啟動任何程式，也不要呼叫 `ShellExecuteExW`。不要執行任何會跳出權限確認視窗的指令。不要執行安裝檔。
- 不要改 `install.rs`、`install/`、`elevated/`、`journal/`、`ops/` 和 `env.rs`。
- 不要改 `main.rs` 裡 `Screen` 欄位以外的地方，除了第 1 節最後說明的 `match`。
- 不要新增表格以外的畫面文字。這張單的畫面文字只有：「供此電腦的所有使用者使用」「正在等待系統管理員權限…」「未取得系統管理員權限。」、第 4 節表中的兩句、第 5 節表中的三句。
- 不要替勾選框加鍵盤操作。

## 審查時會特別檢查的地方

- 置頂一定在 `work.start` 之前設定，而且每一條結束的路徑（前景、結果、計時器）都會取消置頂。
- 灰色的勾選框不會被點到，也不會送出 `SetScope`。
- `toggle_scope` 互換路徑之後，撞名的詢問頁顯示的是切換後那個範圍的資料夾。
- `ElevationDenied` 之後，再拖一次會再送出一次 `Action::Start`，而且 `working` 的狀態正確。
- 截圖裡勾選框和其他文字沒有重疊，深色模式下沒勾選的外框不會太亮。

## 回報時要逐項列出

- 單子沒有寫到、需要自行判斷的每一個地方，以及做了什麼決定。
- `main.rs` 改了哪幾行。
- 新測試的實際名稱，以及修改過期望值的既有測試。
- 新截圖的檔名。

## 實作時踩到的坑

- 在本機以 `SHGSI_ICON` 呼叫 `SHGetStockIconInfo` 取得盾牌時，函式回傳 E_OUTOFMEMORY（0x8007000E），連「應用程式」圖示也一樣。因此盾牌改用既有的 `stock_icon`，先以 `SHGSI_ICONLOCATION` 取得檔案和資源編號，再以 `SHDefExtractIconW` 取出圖示。
- 盾牌轉成 Direct2D 點陣圖時，大小照實驗 13 的寫法換算為 16 個 DIP 的像素數，不使用 App 圖示的大小。
