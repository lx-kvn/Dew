# 115：寫檔程式回報的項目改由畫面翻譯

- 狀態：完成（commit 訊息開頭為「feat(stub): 結果清單的項目改由畫面翻譯」）
- 危險區：是。修改管道的訊息格式，以及安裝和解除安裝結果的整理
- 建議模型：Sonnet
- 審查：Opus
- 依賴：113
- 相關：ADR-0015、CONTEXT.md 的「寫檔程式」、路線圖「多語系」

## 背景

結果頁會列出沒有移除或保留下來的項目。檔案顯示路徑，其他項目顯示「開始功能表的捷徑」這類名稱。這些名稱目前由 `main.rs` 的 `left_over`、`kept_list` 和 `shown` 產生。整台電腦的範圍由寫檔程式產生，再經由管道把中文字串傳給畫面。

使用者以另一個系統管理員帳號提升權限時，寫檔程式讀到的是那個帳號的顯示語言，和畫面的語言可能不同。所以寫檔程式只傳送項目的種類，由畫面取得文字。

## 要做什麼

### 1. 新增 `crates/stub/src/item.rs`

```rust
/// 結果頁清單中的一個項目。固定的名稱只記錄種類，由畫面依照自己的語言取得文字。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Item {
    /// 檔案或資料夾。內容是顯示用的路徑，在安裝資料夾裡時是相對路徑。
    Path(String),
    /// 安裝資料夾本身。
    InstallDir,
    /// 開始功能表的捷徑。
    StartMenuShortcut,
    /// 登錄表中的項目。
    Registry,
    /// 無法得知是哪一個項目。
    Unknown,
}

impl Item {
    /// 檔案或資料夾在畫面上的項目。
    pub fn from_path(path: &Path, install_dir: &Path) -> Item;
}
```

`from_path` 沿用目前 `shown` 的規則。相對路徑是空的時候回傳 `InstallDir`，在安裝資料夾裡時是相對路徑，否則是完整路徑。原本的 `shown` 刪除。

### 2. 換用新的型別

以下欄位由 `Vec<String>` 改為 `Vec<Item>`：

- `elevated::msg::Finished` 的 `Installed.kept`、`Incomplete.left`、`Uninstalled.kept`、`UninstallIncomplete.left`。
- `ui::Outcome` 的 `Installed.kept`、`InstallIncomplete`、`Uninstalled.kept`、`UninstallIncomplete`。

`apps`、`UninstallInUse` 和 `InstallInUse` 是程式名稱，維持 `Vec<String>`。

`main.rs` 的 `left_over`、`kept_list` 改為回傳 `Vec<Item>`，並遵守以下規則：

- 列出哪些項目、項目的順序和去除重複的條件都不改變。
- `Op::CreateShortcut` 對應 `StartMenuShortcut`，`Op::RegCreateKey` 和 `Op::RegSetValue` 對應 `Registry`。
- 清單是空的時候放入一個 `Unknown`。目前這時會顯示 `note`，內容是「刪日誌失敗」這類給開發者看的中文。改為不顯示 `note`，並移除 `left_over` 的這個參數。`note` 仍然包含在 `InstallError` 的 `Display` 裡。
- 目前使用者範圍的安裝在 `InstallWorker::start` 的執行緒中執行，目前沒有記錄錯誤。改為仿照 `UninstallWorker` 的 `log: Arc<Mutex<Vec<String>>>` 記下 `失敗：{e}`，由 `run_install_ui` 在 `ui::run` 回傳後以 `say` 寫出。只修改 `main.rs`。成功時不需要記錄。
- 正式環境沒有 `--log`，所以 `note` 不會出現在任何地方。這是接受的結果，因為它是給開發者看的內容，畫面會以 `Unknown` 說明有項目沒有移除。
- `UninstallError::MoveAway` 對應 `Path(UNINSTALL_EXE)`。

`fit_list` 仍然用於 `apps`。項目另外新增 `fit_items(list: Vec<Item>) -> Vec<Item>`，規則和 `fit_list` 相同，每一項以 `路徑的位元組數 × 2 ＋ 16` 計算，沒有路徑的項目以 32 計算。

安裝和解除安裝的寫檔程式在傳送結果之前都要縮短清單。目前 `fit_finished` 只用於解除安裝，`run_install_worker` 傳送的 `Installed.kept` 和 `Incomplete.left` 太長時會編碼失敗，畫面會誤以為安裝中斷。改為兩者都經過 `fit_finished`。

### 3. 畫面的文字

`ui/texts.rs` 新增以下四項：

| 名稱 | 繁中 | 簡中 | 英文 | 日文 |
|---|---|---|---|---|
| `ITEM_INSTALL_DIR` | 安裝資料夾 | 安装文件夹 | Install folder | インストール先のフォルダー |
| `ITEM_SHORTCUT` | 「開始」功能表的捷徑 | “开始”菜单快捷方式 | Start menu shortcut | スタート メニューのショートカット |
| `ITEM_REGISTRY` | 登錄中的項目 | 注册表中的项目 | Registry entries | レジストリの項目 |
| `ITEM_UNKNOWN` | 部分已安裝的項目 | 部分已安装的项目 | Some installed items | インストールされた項目の一部 |

`Info` 的清單維持字串。`info_for` 建立頁面時，把 `Item` 轉成目前語言的文字。

`examples/ui_shots.rs` 的假資料改用新的型別。`07-install-incomplete` 使用 `Path("Haze.exe")`、`StartMenuShortcut` 和 `Registry`。

## 要改的檔案

- `crates/stub/src/item.rs`（新增）、`lib.rs`
- `crates/stub/src/elevated/msg.rs`、`elevated/tests.rs`
- `crates/stub/src/main.rs`
- `crates/stub/src/ui/mod.rs`、`view.rs`、`texts.rs`
- `crates/stub/examples/ui_shots.rs`

其他檔案的測試如果因為型別改變而無法編譯，可以修改測試，並在回報中列出。

## 測試

現有的測試換用新的型別，比對的條件不可以放寬。另外新增以下測試：

| 測試 | 內容 |
|---|---|
| `路徑項目_安裝資料夾裡是相對路徑` | 資料夾裡的檔案、資料夾本身、資料夾外的檔案各一個 |
| `每一種項目都能來回轉換` | 五種 `Item` 以 `encode` 轉成一行再讀回，結果相同 |
| `認不得的項目種類視為訊息錯誤` | JSON 的種類是 `other` 時回傳 `MsgError::Bad` |
| `沒有細節時列出不明的項目` | `left_over` 收到空的 `Report` 時是 `[Unknown]` |
| `項目太多時縮短到一則訊息放得下` | 三千個長路徑經過 `fit_items` 之後，`encode` 成功 |
| `安裝結果的清單太長時也會縮短` | `Installed.kept` 和 `Incomplete.left` 各三千個長路徑，經過 `fit_finished` 之後 `encode` 成功 |
| `清單的固定名稱使用畫面的語言` | 英文畫面的 `InstallIncomplete([StartMenuShortcut, Registry])`，清單是英文 |

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p stub -- --test-threads=1
```

## 審查重點

- `ToWorker` 沒有改變。寫檔程式仍然不從管道接收任何會影響安裝內容的資訊。
- 刪除、還原和取代的程式都沒有改變。
- 收到無法辨識的種類時中斷連線，和現在相同。

## 不要做的事

- 不要修改 `journal/`、`undo.rs`、`uninstall.rs`、`install.rs` 和 `ops/`。
- 不要執行安裝檔或解除安裝程式，不要使用 runas，不要使用 `--cleanup`，不要寫入 HKLM 和 Program Files。
- 不要 commit，也不要推送。
- 單子沒有寫到而需要自行判斷的地方，在回報中逐項列出。

## 結果

`fit_finished` 也會縮短安裝結果中的程式名稱清單。`tests/uninstall_worker.rs` 只因為型別改變而調整。`ui/texts.rs` 新增的四項不在實驗 15 的 `strings.tsv` 中。
