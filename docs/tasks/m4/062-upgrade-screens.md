# 062：畫面：升級、重新安裝、降版警告、撞名

- 狀態：完成（commit 見 git log 中「任務單 062」）
- 危險區：否（本單只改畫面和接線，動手的規則在 057～061、064）
- 建議模型：DeepSeek V4.1 Flash（OpenCode 的 `build`）
- 審查：Opus 審查 diff，使用者看截圖
- 依賴：057、059、060、061、064（皆已完成）
- 相關：ADR-0013 第 1、6 點和「影響」；記憶「畫面文字不要 AI 味」；任務單 020、021、046

## 要做什麼

安裝畫面目前只要偵測到已經安裝過，就顯示「已安裝」頁並擋下來。核心從 057 起已經能夠升級、重新安裝和降版，061 也能找出撞名時的改裝位置，但畫面還沒有接上。本單把畫面接上核心，並依照下列文字顯示各種情況。

2026-12-16 使用者看過模擬畫面後同意下列文字和版面。畫面上的文字必須逐字照抄，包括全形標點和「」。

### 用詞

- 「動詞」依安裝的種類決定。第一次安裝、降版、版本比不出新舊時是「安裝」，升級時是「更新」，重新安裝時是「重新安裝」。
- 下文的 `{n}` 是程式名稱（`Screen::name`），`{new}` 是這支安裝檔的版本（`Screen::new_version`），`{from}` 是已經安裝的版本（`InstallKind` 帶的 `from`）。

### 拖曳頁

- 第一次安裝的拖曳頁不變。
- 升級、重新安裝、降版、比不出新舊時，兩欄名稱下方各多一行灰色小字。
  - 左欄（「{n}」下方）寫 `{new}`。
  - 右欄（「安裝位置」下方）寫 `已安裝 {from}`。
  - 字型是 `fonts.sub`，顏色是 `t.sub`，位置是 `ly + 22.0` 到 `ly + 38.0`，寬度與名稱相同（`col(…)`），透明度是 `a`。
  - 有這兩行時，安裝路徑（滑到資料夾上或拖曳中才出現的那一行）往下移到 `ly + 40.0` 到 `ly + 56.0`。沒有這兩行時，路徑的位置不變。
- 降版時多一行警告：`安裝後會以 {new} 取代較新的 {from}。`
  - 位置是 `rect(90.0, 340.0, 510.0, 358.0)`，置中，字型是 `fonts.sub`，顏色是 `t.orange`。
  - 透明度是 `a * (1.0 - bv)`，`bv` 是進度條的顯示程度（`d.bar_vis.x` 夾在 0～1）。開始安裝、進度條出現後，警告就淡出。
  - 不畫警告符號。

### 進度文字

`正在{動詞}「{n}」…`。取消中仍然是「正在取消…」，解除安裝仍然是「正在解除安裝「{n}」…」。

### 撞名

第一次安裝而且 `Screen::conflict` 是 `Some` 時，圖示拖進資料夾後照常被收下（同樣的收下動畫），但不開始安裝。收下的動畫結束後（`Phase::Working`），換到下列其中一頁。

- `proposed` 是 `Some` 時，顯示詢問頁：
  - 符號是 `Glyph::Info`。
  - 標題是 `已有名為「{existing}」的資料夾`。
  - 說明是 `此資料夾不是由「{n}」安裝的，其中的檔案不會變更。`
  - 按鈕由左到右是「取消」（一般按鈕）和 `安裝到「{proposed}」`（主要按鈕）。
- `proposed` 是 `None` 時，顯示無法安裝的頁面：
  - 符號是 `Glyph::Info`。
  - 標題是 `無法安裝「{n}」`。
  - 說明是 `安裝位置已有名為「{existing}」的資料夾，可改用的名稱也都已使用。沒有安裝任何東西。`
  - 按鈕只有「關閉」（主要按鈕，`Act::Done`）。

`{existing}` 和 `{proposed}` 是資料夾名稱，不是完整路徑。

詢問頁的按鈕這樣處理：

- 按「取消」時，換回一個新的拖曳頁（`Drag::new(mode)`，圖示在左邊，可以再拖一次），不送任何 `Action`。再拖進去時會再問一次。
- 按 `安裝到「…」` 時，依序做下列幾件事：
  1. 把 `self.s.install_path` 換成 `ConflictPrompt::proposed_path`，讓之後顯示的路徑正確。
  2. 依序送出 `Action::UseProposed` 和 `Action::Start`，順序不可以顛倒。
  3. `self.working = true`。
  4. 換到正在安裝的拖曳頁：`Drag::new(mode)`，`phase = Phase::Working`，`absorbed = true`，`ghost.x` 和 `ghost.target` 都是 `0.16`，`bar_vis.target = 1.0`。之後的進度和結果照一般安裝處理。
- 詢問頁和無法安裝的頁面都還沒開始安裝，所以按關閉鈕或 Esc 會直接關閉視窗。這是 `request_close` 現有的行為，不必修改。

### 結果頁

| 結果 | 標題 | 說明 | 清單 | 按鈕（由左到右） |
|---|---|---|---|---|
| 安裝完成，沒有保留的檔案，也沒有刪不掉的暫存檔 | 見下方 | 空字串 | 無 | 關閉、開啟（主要） |
| 安裝完成，只有刪不掉的暫存檔 | 見下方 | `部分暫存檔案無法刪除，下次執行安裝程式時會再試一次。` | 無 | 關閉、開啟（主要） |
| 安裝完成，只有保留的檔案 | 見下方 | `下列檔案在安裝後有變更，已改名保留：` | `kept` | 在檔案總管中顯示、關閉、開啟（主要） |
| 安裝完成，兩者都有 | 見下方 | `部分暫存檔案無法刪除，下次執行安裝程式時會再試一次。下列檔案在安裝後有變更，已改名保留：` | `kept` | 在檔案總管中顯示、關閉、開啟（主要） |

安裝完成的標題如下：

| 種類 | 標題 |
|---|---|
| 第一次安裝 | `已安裝「{n}」` |
| 升級 | `已更新「{n}」` |
| 重新安裝 | `已重新安裝「{n}」` |
| 降版、比不出新舊 | `已安裝「{n}」{new}`（版本號直接接在「」後面，中間沒有空格） |

其他結果頁只改標題的動詞，說明和按鈕不變：

| 結果 | 標題 | 說明 |
|---|---|---|
| `InstallRolledBack` | `無法{動詞}「{n}」` | 不變 |
| `InstallIncomplete` | `無法{動詞}「{n}」` | 不變 |
| `Cancelled` | `已取消{動詞}「{n}」` | 第一次安裝是 `沒有安裝任何東西。`，其他種類是 `沒有變更任何東西。` |
| `InstallInUse` | 不變 | 不變 |

「在檔案總管中顯示」送出 `Action::ShowFolder`，開啟安裝資料夾。

### 認不得的安裝

`Kind::Unrecognized` 照舊顯示「已安裝」頁並擋下來（`blocked_info`，文字不變）。升級、重新安裝、降版不再擋下來。

## 新增和修改的型別、函式

### `crates/stub/src/ui/mod.rs`

```rust
/// 這次安裝是哪一種（ADR-0013 第 1 點）。只影響畫面上的字。
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum InstallKind {
    /// 第一次安裝。解除安裝畫面也用這個值。
    Fresh,
    /// 新版比已經安裝的版本新。
    Upgrade { from: String },
    /// 版本比不出新舊，流程與升級相同，畫面不說哪一版比較新。
    Unordered { from: String },
    /// 同一版。
    Reinstall { from: String },
    /// 新版比已經安裝的版本舊。
    Downgrade { from: String },
}

/// 撞名時要問的內容（顯示用）。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ConflictPrompt {
    /// 預設位置上已經存在的資料夾名稱，例如「Haze」。
    pub existing: String,
    /// 改裝的資料夾名稱，例如「Haze 2」。找不到可用的名稱時是 `None`。
    pub proposed: Option<String>,
    /// 改裝位置的完整路徑（顯示用）。`proposed` 是 `None` 時也是 `None`。
    pub proposed_path: Option<String>,
}
```

`Screen` 加三個欄位：

```rust
    /// 安裝的種類。解除安裝畫面一律是 `InstallKind::Fresh`。
    pub kind: InstallKind,
    /// 這支安裝檔的版本。解除安裝畫面填已經安裝的版本。
    pub new_version: String,
    /// 第一次安裝、預設位置被別的資料夾使用時是 `Some`。其他情況都是 `None`。
    pub conflict: Option<ConflictPrompt>,
```

`Outcome::Installed` 改成帶資料：

```rust
    /// 安裝完成。`kept` 是升級時改名保留的檔案（相對安裝資料夾的路徑），
    /// `left_behind` 表示有刪不掉、留到下次處理的暫存檔。
    Installed { kept: Vec<String>, left_behind: bool },
```

`Worker` 加一個方法：

```rust
    /// 撞名時使用者選了改裝的位置。之後一定緊接著呼叫 `start`。
    fn use_proposed(&mut self) {}
```

`InstallKind` 和 `ConflictPrompt` 要從 `ui` 匯出（`pub use` 或直接在 `mod.rs` 定義即可，跟 `Screen` 一樣）。

### `crates/stub/src/ui/view.rs`

- `Action` 加 `UseProposed`（注釋寫「撞名時按了「安裝到…」：請改用改裝的位置，之後緊接著 `Start`」）。
- `Act` 加 `Back`（回到拖曳頁）和 `UseProposed`。`activate` 處理這兩個值，做法見上面「撞名」。
- `Drag` 加欄位 `ask: bool`，表示收下的動畫結束後要換到撞名的頁面。`Drag::new` 設成 `false`。
- `start_absorb`：安裝模式而且 `self.s.conflict.is_some()` 時，設 `d.ask = true`，不送 `Action::Start`，不設 `self.working`。其他情況不變。
- `advance`：`Phase::Absorbing` 換成 `Phase::Working` 的地方，如果 `d.ask` 是 `true`，就清掉 `d.ask`、不顯示進度條（不設 `bar_vis.target`），並在函式最後用 `self.go_to(Page::Info(self.conflict_info()))` 換頁。做法比照同一個函式裡 `finish` 的寫法，先記在區域變數，迴圈結束後再換頁。
- 新增下列私有函式，畫面和測試都透過它們取得文字，不要在 `draw_*` 裡另外組字串：

```rust
/// 畫面上的動詞：「安裝」「更新」「重新安裝」。
fn verb(&self) -> &'static str
/// 拖曳頁兩欄名稱下方的版本：（左欄, 右欄）。第一次安裝和解除安裝是 `None`。
fn version_labels(&self) -> Option<(String, String)>
/// 降版警告。不是降版時是 `None`。
fn downgrade_warning(&self) -> Option<String>
/// 進度文字（含取消中、解除安裝）。
fn progress_text(&self) -> String
/// 撞名時的頁面：詢問頁，或找不到可用名稱時無法安裝的頁面。
/// 只會在 `self.s.conflict` 是 `Some` 時呼叫；是 `None` 時回傳無法安裝的頁面也可以，但不可以 panic。
fn conflict_info(&self) -> Info
```

- `info_for` 依照上面「結果頁」的表格修改。成功與否的判斷 `matches!(f, Outcome::Installed | …)` 改成 `Outcome::Installed { .. }`。
- `draw_drag` 改用 `version_labels`、`downgrade_warning`、`progress_text`。
- `App::new` 不變：`already_installed` 是 `true` 才顯示「已安裝」頁。

### `crates/stub/src/ui/window.rs`

- 處理 `Action` 的 `match` 加 `Action::UseProposed => work.use_proposed()`。

### `crates/stub/src/ui/shots.rs`

- `Scene` 加 `Conflict`，用來拍撞名的頁面。拍這一格時直接顯示 `conflict_info()`，不彈出、不淡入，做法比照 `show_result`。為此在 `App` 加 `pub fn shot_conflict(&mut self)`。

### `crates/stub/src/main.rs`

- 新增兩個私有函式，`screen_for` 改用它們：

```rust
/// 核心的安裝種類對到畫面的種類。第二個值是 `true` 時要顯示「已安裝」頁並擋下來
/// （只有 `Kind::Unrecognized`）。
fn ui_kind(kind: &Kind, order: Option<VersionOrder>) -> (InstallKind, bool)

/// 撞名的資訊轉成畫面要顯示的字。資料夾名稱取路徑的最後一段（`file_name`）。
fn conflict_prompt(c: &Conflict) -> ConflictPrompt
```

- `ui_kind` 的對應：

| `kind` | `order` | 結果 |
|---|---|---|
| `Fresh` | 任何值 | `(Fresh, false)` |
| `Upgrade { from }` | `Some(VersionOrder::Unknown)` | `(Unordered { from }, false)` |
| `Upgrade { from }` | 其他值 | `(Upgrade { from }, false)` |
| `Reinstall` | 任何值 | `(Reinstall { from }, false)`，`from` 由 `screen_for` 從 `check.installed` 的版本取得，沒有版本時用 `manifest.app_version` |
| `Downgrade { from }` | 任何值 | `(Downgrade { from }, false)` |
| `Unrecognized` | 任何值 | `(Fresh, true)` |

  `Reinstall` 沒有帶版本，所以 `ui_kind` 多收一個參數也可以，例如 `fn ui_kind(kind: &Kind, order: Option<VersionOrder>, installed_version: &str)`。採用哪一種寫法要在回報中說明。

- `screen_for`：
  - `kind`、`already_installed` 取自 `ui_kind`。原本的 `already_installed: check.installed.is_some()` 要刪掉。
  - `new_version` 是 `manifest.app_version`。
  - `version` 的算法不變（給「已安裝」頁用）。
  - `conflict` 是 `check.conflict.as_ref().map(conflict_prompt)`。
- `InstallWorker`：
  - 加欄位 `proposed: Option<PathBuf>`，在 `run_install_ui` 建立時填 `check.conflict` 的 `proposed`。
  - `use_proposed`：`proposed` 是 `Some` 時把 `install_dir` 換成它。是 `None` 時什麼都不做（畫面不會在這時候送出）。
  - 加 `show_folder`，開啟 `install_dir`，寫法照抄 `UninstallWorker::show_folder`。
- `outcome_of`：成功時回傳 `UiOutcome::Installed { kept, left_behind }`。`kept` 是 `report.kept_beside` 的每一項經過 `shown(path, install_dir)`，`left_behind` 是 `!report.left_behind.is_empty()`。這裡的 `install_dir` 用 `report.install_dir`，因為撞名時實際的安裝位置跟一開始的不同。
- `run_install_ui` 的 `Ok(Some(UiOutcome::Installed))` 改成 `Ok(Some(UiOutcome::Installed { .. }))`。
- 解除安裝的 `Screen`（`uninstall_screen` 一帶）補上 `kind: InstallKind::Fresh`、`new_version` 與 `version` 相同、`conflict: None`。

### `crates/stub/examples/ui_shots.rs`

`screen(…)` 補上新欄位（預設 `Fresh`、`"0.2.0"`、`None`），並新增下列截圖。編號接在 20 後面：

| 檔名 | 畫面 |
|---|---|
| `21-upgrade` | 升級的拖曳頁，`Upgrade { from: "0.2.0" }`，`new_version` 是 `"0.3.0"` |
| `22-upgrade-dragging` | 同上，`Scene::Dragging`（看路徑往下移） |
| `23-upgrade-progress` | 同上，`Scene::Working` |
| `24-unordered` | `Unordered { from: "0.2.0" }`，`new_version` 是 `"build 7"` |
| `25-reinstall` | `Reinstall { from: "0.2.0" }`，`new_version` 是 `"0.2.0"` |
| `26-downgrade` | `Downgrade { from: "0.2.0" }`，`new_version` 是 `"0.1.0"` |
| `27-conflict` | 第一次安裝，`conflict` 的 `existing` 是 `"Haze"`、`proposed` 是 `"Haze 2"`，`Scene::Conflict` |
| `28-conflict-full` | 同上但 `proposed` 和 `proposed_path` 是 `None` |
| `29-upgrade-done` | 升級，`Installed { kept: [], left_behind: false }` |
| `30-upgrade-done-kept` | 升級，`kept` 是 `settings (0.2.0).json`、`themes\dark (0.2.0).css`，`left_behind: true` |
| `31-upgrade-done-left` | 升級，`kept` 是空的，`left_behind: true` |
| `32-upgrade-cancelled` | 升級，`Cancelled` |
| `33-upgrade-failed` | 升級，`InstallRolledBack(Cause::Other)` |
| `34-install-in-use` | 升級，`InstallInUse(["Haze"])` |

原本的 `04-install-done`、`06-install-done-keyboard` 改用 `Installed { kept: vec![], left_behind: false }`。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/ui/mod.rs`
- `crates/stub/src/ui/view.rs`（含測試）
- `crates/stub/src/ui/window.rs`
- `crates/stub/src/ui/shots.rs`
- `crates/stub/src/main.rs`（含測試）
- `crates/stub/examples/ui_shots.rs`
- 這張單、`docs/tasks/README.md`

`install.rs`、`install/` 底下、`uninstall.rs`、`undo.rs`、`roots.rs` 都不可以修改。需要核心多提供資料時，停下來回報。

## 測試

### `view.rs`

測試用的 `app(…)` 補上新欄位。另外新增一個輔助函式 `app_with(kind: InstallKind, new_version: &str, conflict: Option<ConflictPrompt>) -> App`，名稱固定是「Haze」、模式是安裝。

| 測試名稱 | 情境 | 預期 |
|---|---|---|
| `第一次安裝_沒有版本標籤也沒有警告` | `Fresh` | `version_labels()` 和 `downgrade_warning()` 都是 `None` |
| `升級_兩欄寫版本` | `Upgrade { from: "0.2.0" }`，新版 `"0.3.0"` | `version_labels()` 是 `("0.3.0", "已安裝 0.2.0")`，`downgrade_warning()` 是 `None` |
| `比不出新舊_兩欄寫版本不警告` | `Unordered { from: "0.2.0" }`，新版 `"build 7"` | `("build 7", "已安裝 0.2.0")`，沒有警告 |
| `重新安裝_兩欄同一版` | `Reinstall { from: "0.2.0" }`，新版 `"0.2.0"` | `("0.2.0", "已安裝 0.2.0")`，沒有警告 |
| `降版_有警告` | `Downgrade { from: "0.2.0" }`，新版 `"0.1.0"` | 警告是 `安裝後會以 0.1.0 取代較新的 0.2.0。` |
| `進度文字照種類換動詞` | 五種種類各一次，加上解除安裝 | `正在安裝「Haze」…`、`正在更新「Haze」…`、`正在安裝「Haze」…`（比不出新舊）、`正在重新安裝「Haze」…`、`正在安裝「Haze」…`（降版）、`正在解除安裝「Haze」…` |
| `取消中的進度文字` | 安裝中呼叫 `request_close` | `正在取消…` |
| `完成頁標題照種類` | 五種種類，`Installed { kept: [], left_behind: false }` | 依「安裝完成的標題」表格，說明是空字串，按鈕是「關閉」「開啟」 |
| `完成頁_只有暫存檔刪不掉` | 升級，`left_behind: true` | 說明是暫存檔那句，沒有清單，兩顆按鈕 |
| `完成頁_有保留的檔案` | 升級，`kept` 兩項 | 說明是保留那句，`lines` 等於 `kept`，按鈕依序是「在檔案總管中顯示」（`Act::OpenFolder`）、「關閉」（`Act::Done`）、「開啟」（`Act::OpenApp`，主要） |
| `完成頁_兩者都有` | 升級，`kept` 一項、`left_behind: true` | 說明是兩句接在一起，三顆按鈕 |
| `失敗和取消的標題照種類換動詞` | 升級和重新安裝，`InstallRolledBack(Cause::Other)`、`InstallIncomplete`、`Cancelled` | `無法更新「Haze」`、`已取消更新「Haze」`、`無法重新安裝「Haze」` 等；取消的說明是 `沒有變更任何東西。` |
| `第一次安裝取消_說沒有安裝任何東西` | `Fresh`，`Cancelled` | 標題 `已取消安裝「Haze」`，說明 `沒有安裝任何東西。` |
| `撞名_放開後先問不開始` | 有 `proposed` | `drop_in` 後 `run(1.0)`：頁面是 `Info`，標題 `已有名為「Haze」的資料夾`，按鈕是「取消」和 `安裝到「Haze 2」`（主要），`starts(&a) == 0`，`a.working` 是 `false` |
| `撞名_按安裝到_先換位置再開始` | 同上，按第二顆按鈕 | `actions` 依序含 `UseProposed`、`Start`（`UseProposed` 的位置在 `Start` 前面），`a.s.install_path` 等於 `proposed_path`，頁面是 `Drag` 而且 `phase == Phase::Working` |
| `撞名_按取消_回到拖曳頁再拖會再問` | 同上，按第一顆按鈕 | 頁面是 `Drag` 而且 `phase == Phase::Idle`，沒有任何 `Start`。再 `drop_in`、`run(1.0)` 後又是詢問頁 |
| `撞名_找不到名稱_說無法安裝` | `proposed` 是 `None` | `drop_in`、`run(1.0)` 後標題 `無法安裝「Haze」`，說明照上文，只有一顆「關閉」，沒有 `Start` |
| `撞名_詢問頁按關閉鈕直接關` | 詢問頁時呼叫 `request_close` | `a.quit` 是 `true`，沒有 `Cancel` |
| `升級不問撞名_放開馬上開始` | `Upgrade`，`conflict` 是 `None` | `drop_in` 後 `starts(&a) == 1` |

原有的測試只能修改建立 `Screen` 和比對 `Outcome::Installed` 的地方，斷言的內容不可以修改。

### `main.rs`

| 測試名稱 | 預期 |
|---|---|
| `種類對應_第一次安裝` | `(Fresh, false)` |
| `種類對應_升級` | `Upgrade { from: "1.0" }` 加 `Some(Newer)` 得到 `(Upgrade { from: "1.0" }, false)` |
| `種類對應_比不出新舊` | `Upgrade { from: "1.0" }` 加 `Some(Unknown)` 得到 `(Unordered { from: "1.0" }, false)` |
| `種類對應_重新安裝` | `Reinstall` 得到 `(Reinstall { from: <已安裝的版本> }, false)` |
| `種類對應_降版` | `(Downgrade { from: "1.1" }, false)` |
| `種類對應_認不得的擋下來` | `Unrecognized` 得到 `(Fresh, true)` |
| `撞名資訊取資料夾名稱` | `existing` 是 `C:\t\Programs\Haze`、`proposed` 是 `C:\t\Programs\Haze 2`，得到 `"Haze"`、`Some("Haze 2")`、`Some("C:\t\Programs\Haze 2")` |
| `撞名資訊_沒有名稱可用` | `proposed` 是 `None`，得到 `proposed` 和 `proposed_path` 都是 `None` |
| `成功回報保留的檔案和暫存檔` | `kept_beside` 是 `C:\t\Foo\sub\a (1.0).txt`、`left_behind` 有一項，得到 `Installed { kept: ["sub\\a (1.0).txt"], left_behind: true }` |

原有的 `成功回報主程式位置` 改成比對 `Installed { kept: vec![], left_behind: false }`。

## 做完長什麼樣子

- 上面的測試都存在而且通過，原有的測試全部通過。
- `cargo run --release --example ui_shots -- <資料夾>` 產生 21～34 的截圖（淺色、深色各一張），交給 Opus 看。
- 截圖不進 Git。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
cargo run --release --example ui_shots -p stub -- ../實驗/062-輸出/shots
```

`stub` 的測試約需 2.5 分鐘。

## 審查重點

- `Action::UseProposed` 一定排在 `Action::Start` 前面，而且只有按下 `安裝到「…」` 才會送出。
- 有撞名時，放開圖示不可以送出 `Action::Start`，也不可以把 `working` 設成 `true`。按「取消」之後同樣不可以。
- `InstallWorker::install_dir` 只在 `use_proposed` 換掉，而且換成的是 `check.conflict` 的 `proposed`。
- `already_installed` 只有 `Kind::Unrecognized` 時才是 `true`。
- 畫面上的每一段文字都和本單逐字相同。
- `outcome_of` 的 `kept` 用 `report.install_dir` 計算相對路徑。

## 不要做的事

- 不要修改核心（`install.rs`、`install/`、`uninstall.rs`、`undo.rs`、`roots.rs`）。
- 不要修改本單沒有列出的畫面文字。
- 不要加 `#[allow(...)]`。
- 單子沒有寫到、需要自行判斷的地方，在回報中逐項列出，不可以默默決定。

## 已知的限制

- 使用者看到詢問頁到按下按鈕的期間，改裝的位置可能被別的程式建立。本單不重新檢查，交由核心處理。M5 檢討時再確認核心在這種情況的行為。

## 結果

2026-12-18 DeepSeek V4.1 Flash 依照本單完成實作，Opus 審查 diff 並重新執行檢查。`cargo fmt --check` 和 `cargo clippy` 沒有任何警告。`stub` 以外的測試共 186 項通過，1 項略過。`stub` 的測試中，lib 305 項、main 28 項、整合測試 1 項和 6 項全部通過，lib 測試約需 304 秒。截圖 21～34 已由 Opus 檢查，版面與使用者同意的模擬畫面相符。

實作的模型回報下列自行判斷的地方，Opus 審查後全部接受：

1. `ui_kind` 採用三個參數的寫法，由呼叫端傳入已安裝的版本。`main.rs` 原本已有一個私有的 `enum Kind`，所以核心的 `Kind` 以 `CheckKind` 的名稱匯入。
2. `conflict_info` 在 `self.s.conflict` 是 `None` 時，以 `install_path` 的最後一段作為已存在的資料夾名稱，並顯示無法安裝的頁面。正常流程不會走到這個分支。
3. 收下動畫結束後換到撞名頁時，結果符號沒有彈出的動畫，只有換頁的淡入。
4. `conflict_prompt` 在路徑沒有最後一段時，資料夾名稱使用空字串。實際的路徑一定位於程式資料夾底下，不會遇到這種情況。
5. 測試「撞名_按取消_回到拖曳頁再拖會再問」在第二次拖曳前先讓換頁的淡入結束，因為淡入期間畫面只接受關閉鈕。這與既有的換頁行為一致。
6. `view.rs` 的測試模組新增 `conflict` 和 `click_button` 兩個輔助函式。原有測試的斷言沒有修改。
7. 降版警告畫在版本文字和安裝路徑之後、進度條之前。
