# 135：正在使用檢查傳回程式的種類

- 狀態：完成（和這張單的狀態更新是同一個 commit）
- 危險區：是（`install.rs`、`uninstall.rs`、`uninstall/`）
- 建議模型：Sonnet
- 審查：Opus 逐行審查
- 依賴：無
- 相關：ADR-0018 第 2 節、任務單 024 和 060、CONTEXT.md 的「正在使用檢查」

## 要做什麼

`who_uses` 目前只傳回程式的名稱。這張單讓它同時傳回種類、行程代碼和啟動時間，並讓種類一路傳到畫面。這張單不結束任何程式，也不改變畫面。

## 型別

新增 `crates/stub/src/busy.rs`，並在 `lib.rs` 或 `main.rs` 宣告模組，位置與 `item.rs` 相同。

```rust
/// 正在使用檔案的程式屬於哪一類（ADR-0018 第 2 節）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BusyKind { Window, NoWindow, Explorer, System }

/// 列在畫面上的程式。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BusyApp { pub name: String, pub kind: BusyKind }
```

`crates/stub/src/uninstall/in_use.rs`：

```rust
/// 正在使用檔案的一個行程。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Using { pub app: BusyApp, pub pid: u32, pub started: u64 }

/// 每個行程一筆，不合併，順序與 Windows 傳回的相同。
pub fn processes(files: &[PathBuf]) -> io::Result<Vec<Using>>;
/// 合併名稱相同的行程。順序是每個名稱第一次出現的順序。
pub fn merge(list: &[Using]) -> Vec<BusyApp>;
/// `processes` 之後呼叫 `merge`。
pub fn who_uses(files: &[PathBuf]) -> io::Result<Vec<BusyApp>>;
fn kind_of(rm_type: i32) -> BusyKind;
```

- `started` 由 `RM_UNIQUE_PROCESS.ProcessStartTime` 組成，算式是 `(高 32 位元 << 32) | 低 32 位元`。
- `kind_of` 的對應如下。1 和 2 是 `Window`。0 和 5 是 `NoWindow`。4 是 `Explorer`。3、1000 和其他值都是 `System`。
- `merge` 遇到名稱相同、種類不同的行程時，採用的優先順序是 `System`、`Explorer`、`Window`、`NoWindow`。
- 名稱是空白時，維持目前的「程式 <行程代碼>」。
- `files` 是空的時候，`processes` 傳回空的清單，不呼叫 Windows。

## 其他要改的地方

下列型別的 `Vec<String>` 都改成 `Vec<BusyApp>`，行為不變。

- `InstallError::InUse { apps }`、`UninstallError::InUse`、`in_use_now` 的傳回值
- `Finished::InUse { apps }`、`Finished::UninstallInUse { apps }`
- `Outcome::InstallInUse`、`Outcome::UninstallInUse`、`Notifier::in_use`、`InUseSlot`、`App::in_use_found`

錯誤訊息和記錄檔只寫名稱，文字與目前相同。`fit_finished` 縮短清單時只縮短名稱和項目數，種類不變。畫面目前仍然只使用名稱。

## 要改的檔案

`crates/stub/src/` 的 `busy.rs`、宣告模組的檔案、`uninstall/in_use.rs`、`uninstall.rs`、`install.rs`、`elevated/msg.rs`、`main.rs`、`ui/mod.rs`、`ui/view.rs`、`ui/window.rs`，以及使用這些型別的測試和 `examples/ui_shots.rs`。

## 測試

| 名稱 | 內容 |
|---|---|
| `種類的對應` | 0、1、2、3、4、5、1000、77 和 -1 分別得到上面規定的結果 |
| `合併名稱相同的行程` | 「A」的 `NoWindow`、「B」的 `NoWindow`、「A」的 `Window` 合併成「A」`Window`、「B」`NoWindow`，順序是 A、B |
| `合併時系統的種類優先` | 「A」的 `Window` 和 `System` 不論順序，都合併成 `System`。「A」的 `Window` 和 `Explorer` 合併成 `Explorer` |
| `查到自己開著的檔案` | 測試行程開啟暫存資料夾裡的檔案，`processes` 傳回的 `pid` 是自己的行程代碼，`started` 不是 0 |
| `種類可以來回轉換成 JSON` | `Finished::InUse` 帶有四種種類，編碼後再解碼，結果相同 |

原有的測試只調整型別，不刪除，也不放寬判斷。

## 要跑的指令

`cargo fmt --check`、`cargo clippy --all-targets --locked -- -D warnings`、CLAUDE.md 規定的兩個測試指令。

## 審查重點

- 安裝和解除安裝的檢查順序不變，查到程式時仍然不變更任何檔案。
- 查詢失敗時的處理不變。
- 解除安裝時排除寫檔程式自己的那一段不變。

## 不要做的事

- 不要呼叫 `RmShutdown`、`TerminateProcess`，也不要傳送任何訊息給其他程式。
- 不要執行安裝檔，不要使用 `runas`，不要寫入 HKLM 和 Program Files，不要 commit。
- 單子沒有寫到、需要自行判斷的地方，要在回報中逐項列出。
