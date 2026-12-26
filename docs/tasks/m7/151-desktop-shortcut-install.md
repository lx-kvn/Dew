# 151：安裝和更新時處理桌面捷徑

- 狀態：進行中。Opus 已經依照任務單 150 的簽章核對過，不需要修改
- 危險區：是。`install.rs` 和 `install/`
- 建議模型：Sonnet
- 審查：Opus 逐行審查
- 依賴：149、150
- 相關：ADR-0013、ADR-0020 第 1、4、5 節

## 要做什麼

安裝流程依照負載的 `desktop_shortcut` 建立或移除桌面捷徑。解除安裝和回滾由任務單 150 的還原處理，這張單只補上完整流程的測試。

## 要改的檔案

- `crates/stub/src/install.rs`，只修改 `run_steps`、它的說明和模組宣告
- 新增 `crates/stub/src/install/desktop.rs` 和 `crates/stub/src/install/desktop/tests.rs`
- `crates/stub/src/install/tests.rs`，只修改停靠點清單和共用的測試工具
- `crates/stub/src/uninstall/tests.rs`

## 1. 函式

```rust
/// 依照新舊版的設定建立或移除桌面捷徑（ADR-0020 第 4 節）。
///
/// 建立或移除失敗時只寫入記錄。只有寫入日誌失敗和停靠點會回傳錯誤。
/// 不論是否更動桌面，結束前都經過停靠點 `after_desktop`。
pub(super) fn apply(
    ctx: &mut Ctx,
    rec: &mut Recorder,
    manifest: &Manifest,
    main_exe: &Path,
) -> Result<(), InstallError>
```

`run_steps` 在 `place_shortcut` 之後、`path::apply` 之前呼叫它。`run_steps` 的步驟編號、說明和測試中的停靠點清單都要更新。

## 2. 判斷

先取得下列資料：

- `owned`：全新安裝時是 `None`，其他情況是 `journal::owned_desktop_shortcut(&prior.runs)`。
- `wanted`：`manifest.desktop_shortcut` 是 `true` 時，是 `(desktop::shortcut_name(&manifest.app_name, main_exe), main_exe)`，否則是 `None`。
- `same`：兩者都有值，檔名不分大小寫相同，而且目標的 `files::path_key` 相同。檔名的比較使用 `files::path_key(Path::new(name))`。
- `reinstall`：算法和 `install/path.rs` 相同。把它移成兩個模組共用的私有函式，`path.rs` 的行為不能改變。這時 `install/path.rs` 也可以修改。

依序判斷：

| 情況 | 處理方式 |
|---|---|
| 兩者都沒有 | 不處理，也不讀取桌面 |
| 只有 `wanted` | `create` |
| `same`，是 `reinstall` | `create`。捷徑還在時會回傳 `AlreadyThere` |
| `same`，不是 `reinstall` | 不處理，也不讀取桌面 |
| 只有 `owned` | `remove(owned)` |
| 兩者不同 | `remove(owned)`，再依照下面的規則決定是否 `create(wanted)` |

兩者不同時，`remove` 的結果決定下一步：

| `remove` 的結果 | 下一步 |
|---|---|
| `Removed` | `create` |
| `NotThere` | `reinstall` 時 `create`，否則不建立 |
| `Unavailable`、`Failed` | 不建立，避免桌面同時有兩個捷徑 |

## 3. 記錄

| 情況 | 記錄 |
|---|---|
| 不處理 | 桌面捷徑不需要更動 |
| `Created` | 已建立桌面捷徑 |
| `AlreadyThere` | 桌面已經有同名的項目，沒有建立捷徑 |
| `Created::Unavailable`、`Removed::Unavailable` | 無法使用桌面資料夾，沒有更動桌面捷徑 |
| `Created::Failed(e)` | 無法建立桌面捷徑，照常繼續：{e} |
| `Removed` | 已移除舊的桌面捷徑 |
| `NotThere`，而且沒有接著建立 | 使用者已經移除桌面捷徑，沒有再建立 |
| `Removed::Failed(e)` | 無法移除舊的桌面捷徑，照常繼續：{e} |

`Created::Failed` 之後，日誌仍然有 `create_desktop_shortcut`，所以下次更新時 `owned` 有值。這時依照第 2 節的表格處理，不需要另外判斷捷徑是否真的存在。

`RecordError` 以現有的 `record_step("記桌面捷徑")` 轉換。

## 測試

每個測試都確認「開始」功能表的捷徑沒有受到影響。

全新安裝：

- 設定是 `false` 時，桌面沒有檔案，日誌沒有新項目。
- 設定是 `true` 時建立捷徑，目標是主程式。解除安裝後桌面沒有檔案。
- 桌面已有同名檔案時，安裝成功，檔案內容不變。解除安裝後檔案仍然存在。
- 桌面資料夾不存在、`desktop_dir` 是 `None` 時，安裝成功，解除安裝也成功。
- 整台電腦範圍的測試環境使用 `Machine\Desktop`，`Desktop` 沒有檔案。

更新：

- 相同設定更新時，捷徑的檔案識別碼、修改時間和內容都不變。
- 從 `false` 更新到 `true` 時建立，從 `true` 更新到 `false` 時移除。
- 使用者刪除捷徑後，更新和降版都不建立，相同版本重新安裝時建立。
- App 名稱改變時，只留下新名稱的捷徑。主程式改變時，捷徑指向新的主程式。
- 名稱改變，而且使用者已經刪除舊捷徑時，更新不建立，重新安裝時建立。
- 以沒有新項目的舊日誌更新到 `true` 時建立。
- 連續更新三次之後解除安裝，桌面沒有檔案。

失敗和取消：

- 全新安裝在 `after_desktop`、`after_path` 失敗時，捷徑已經移除。
- 更新並建立捷徑，之後在 `after_path` 失敗時，捷徑已經移除。
- 更新並移除捷徑，之後在 `after_path` 失敗時，捷徑重新建立，目標是舊的主程式。
- 更新並更換名稱，之後失敗時，只有舊名稱的捷徑存在。
- 在 `after_desktop` 模擬當機，再次執行安裝檔時會還原並完成安裝。
- 在 `after_desktop` 取消時，結果是取消，而且已經還原。
- `path.rs` 現有的測試全部通過，而且沒有修改。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
```

## 審查時會特別檢查的地方

- 第 2 節兩個表格的每一列都有測試。
- 捷徑不需要改變時，沒有任何寫入。
- 桌面的錯誤不會讓安裝失敗，日誌的錯誤一定會停止並回滾。
- `prior_shortcuts` 和 `finish.rs` 不處理桌面捷徑。

## 不要做的事

- 不要執行正式環境的安裝檔或解除安裝程式，不要觸發權限確認視窗。
- 不要讀寫真正的桌面、「開始」功能表和 `HKCU\Software\DewTest` 以外的登錄表。
- 不要加入新的套件。不要修改 `docs/`、`CLAUDE.md` 和 `CONTEXT.md`。
- 不要 commit，也不要推送。

單子沒有寫到、需要自行判斷的地方，要在回報中逐項列出。
