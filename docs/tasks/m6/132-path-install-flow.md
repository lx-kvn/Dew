# 132：安裝、升級、解除安裝時處理 PATH，並通知其他視窗

- 狀態：完成（`feat(stub): 安裝和升級時修改 PATH`）
- 危險區：是。`install.rs` 和 `ops/`
- 建議模型：Sonnet
- 審查：Opus 逐行審查
- 依賴：130、131
- 相關：ADR-0013、ADR-0017 第 1、3、5 節

## 要做什麼

安裝流程在 commit 之前，依照負載的 `path_exe` 修改 PATH。解除安裝和回滾已經由 131 的還原處理，這張單只補上測試。PATH 改變後，程式在工作完成之後通知其他視窗。

## 要改的檔案

- `crates/stub/src/install.rs`，新增 `crates/stub/src/install/path.rs` 和 `crates/stub/src/install/path/tests.rs`
- `crates/stub/src/install/tests.rs`（停靠點清單）
- `crates/stub/src/ops/path_env.rs` 和它的測試
- `crates/stub/src/env.rs`，以及因為 `Env` 多了欄位而無法編譯的測試
- `crates/stub/src/main.rs`（只加入通知的呼叫）
- `crates/stub/src/uninstall/tests.rs`
- `crates/stub/Cargo.toml`，只在需要新的 `windows` 功能名稱時

## 1. 要加入的資料夾

`install/path.rs` 提供：

```rust
/// 這次要加進 PATH 的資料夾。`path_exe` 沒有值，或路徑無法安全地加進 PATH 時是 `None`。
fn wanted(install_dir: &Path, manifest: &Manifest, log: &mut dyn FnMut(&str)) -> Option<PathBuf>
```

- `path_exe` 是 `cli.exe` 時，結果是安裝資料夾本身。是 `tools/bin/cli.exe` 時，結果是 `<安裝資料夾>\tools\bin`。使用現有的 `relative_path`，不能留下 `/`，結尾也不能有 `\`。
- 結果不是正確的 UTF-16，或沒有通過 `payload::path_dir_is_safe` 時，回傳 `None`，並記錄「安裝資料夾的路徑含有無法加進 PATH 的字元，沒有加進 PATH」。安裝照常繼續。

## 2. 修改 PATH

```rust
/// 依照新舊版的設定修改 PATH。先記日誌再修改。
pub(super) fn apply(ctx: &mut Ctx, rec: &mut Recorder, manifest: &Manifest) -> Result<(), InstallError>
```

`run_steps` 在建立捷徑之後、`before_commit` 之前呼叫它。`before_commit` 停靠點保留在它的後面。函式結束前加入新的停靠點 `after_path`，不論是否修改了 PATH 都會經過，全新安裝和升級都有。`run_steps` 的說明和測試中的停靠點清單也要更新。

先算出下列資料：

- `owned`：全新安裝時是 `None`。其他情況是 `journal::owned_path_entry(&prior.runs)`。
- `wanted`：第 1 節的結果。
- `same`：兩者都有值，而且 `files::path_key` 相同。
- `reinstall`：`payload::version::compare(新版, prior.runs 最後一段的 app_version)` 是 `Same`。使用專案現有的匯出方式取得這個函式。

依序判斷：

| 情況 | 處理方式 |
|---|---|
| `owned` 和 `wanted` 都沒有 | 不處理，也不讀取 PATH |
| 只有 `wanted` | `path_env::add` |
| `same`，而且是 `reinstall` | `path_env::add`。項目還在時它會回傳 `AlreadyThere` |
| `same`，不是 `reinstall` | 不處理，也不讀取 PATH。使用者移除過的項目因此不會加回來 |
| `owned` 有，`wanted` 沒有 | `path_env::remove(owned)` |
| 兩者都有，但是不同 | 先呼叫 `path_env::remove(owned)`。它回傳 `true`，或這次是 `reinstall` 時，再呼叫 `path_env::add(wanted)`。其他情況代表使用者已經移除項目，所以不加入 |

登錄表的位置使用 `ctx.roots.path_location()`。

錯誤的處理方式如下：

- 任何錯誤都以 `step("修改 PATH")` 轉成 `InstallError`，由現有的流程回滾。
- 只有一個例外。`owned` 有而 `wanted` 沒有，錯誤又是 `InvalidData` 時，記錄訊息並繼續安裝。這時不需要加入任何項目，PATH 無法辨識不應該阻止更新。

每一種結果都記錄一行訊息，內容使用「已加進 PATH：…」「PATH 已經有相同的項目，沒有更動」「已從 PATH 移除舊的項目：…」「使用者已經移除 PATH 的項目，沒有再加入」「PATH 不需要更動」。

## 3. 通知

`Env` 新增 `pub notify_environment: bool`。`current_user` 和 `all_users` 是 `true`，兩種測試環境都是 `false`。

`path_env.rs` 新增：

- 執行緒區域變數 `CHANGED: Cell<bool>`。`store` 和 `delete_value` 成功時設為 `true`。安裝和解除安裝都在同一個執行緒完成修改和通知，所以不需要跨執行緒的狀態，測試也不會互相影響。說明文字要寫出這個原因。
- `fn take_changed() -> bool`：取出目前的值並重設成 `false`。
- `pub fn notify(env: &Env, log: &mut dyn FnMut(&str))`：先呼叫 `take_changed`。結果是 `false`，或 `env.notify_environment` 是 `false` 時直接結束。其他情況以 `SendMessageTimeoutW` 傳送 `WM_SETTINGCHANGE` 給 `HWND_BROADCAST`，`lParam` 是 `"Environment"`，旗標是 `SMTO_ABORTIFHUNG`，每個視窗最多等待 1000 毫秒。失敗時只記錄一行訊息，沒有回傳值。

只有 `main.rs` 呼叫 `notify`，每一處都在結果送出之後，而且和安裝或解除安裝在同一個執行緒。成功和失敗都要呼叫，因為回滾和收拾上次的安裝也可能修改 PATH。

| 位置 | 呼叫的時間 |
|---|---|
| `InstallWorker::start` 的執行緒 | `for_thread.done(outcome)` 之後 |
| `UninstallWorker::start` 的執行緒 | `for_thread.done(...)` 之後 |
| 寫檔程式的安裝和解除安裝 | `send_finished` 之後、回傳結束代碼之前 |
| `run_install` 和沒有畫面的解除安裝 | 記錄結果之後 |

其他直接呼叫 `install::` 或 `uninstall::uninstall` 的正式程式路徑也要列在回報裡。

## 4. 測試環境

`prepare_test_env` 除了現有的機碼，也建立 `env.path_key` 機碼。先確認它以 `reg_root` 開頭，不符合時和現有的檢查一樣失敗。把建立機碼的程式抽成小函式共用，不要複製一份。

## 測試

全部使用 `TestEnv`。比較 PATH 時比對原始資料和類型。

`install/path/tests.rs`，每個情境都實際執行安裝，不只呼叫 `apply`：

- `沒有設定就不碰`：`path_exe` 是 `None` 時，`Environment` 機碼不存在也能安裝，日誌沒有 PATH 項目。
- `全新安裝加入再解除安裝`：主程式在最上層和 `tools/bin` 各一次，兩種範圍的 `Env` 各一次。解除安裝後 PATH 的原始資料和安裝前相同。值原本不存在的情況也要測。
- `原本就有的項目不動`：安裝不記錄，解除安裝後項目還在。
- `路徑含有不安全的字元就略過`：安裝到名稱含有 `;` 的資料夾，安裝成功而且 PATH 不變。
- `無法處理的_path_會讓安裝回滾`：類型是 `REG_BINARY`。安裝失敗，檔案、登錄表和捷徑都清除，PATH 不變。
- `更新時不變`：PATH 和日誌都沒有新的項目。`Environment` 的內容無法處理時也能更新。
- `更新換了資料夾`、`更新取消設定`、`更新才開始設定`。
- `使用者移除後更新和降版不加`、`使用者移除後更新並換了資料夾也不加`、`使用者移除後重新安裝會加`。重新安裝後再解除安裝，PATH 會恢復。
- `取消設定時_path_無法處理也能更新`。
- `升級失敗會恢復原本的_path`：分別在 `after_path` 和 `before_commit` 失敗。換了資料夾和取消設定各一次。項目原本在中間，恢復後位置相同。
- `取消安裝會恢復`：在 `after_path` 取消。
- `當機後再次執行會恢復`：在 `after_path` 模擬當機，全新安裝和升級各一次。再次安裝成功後，PATH 只有一個項目。
- `多次更新後解除安裝`：依序是加入 A、換成 B、取消設定、再加入 A，之後解除安裝，PATH 和最初相同。
- `解除安裝保留後來加入的項目`：安裝後由測試在前後各加入其他項目。

`path_env` 的測試：`修改之後才算有改變`，涵蓋沒有修改、加入、已經存在、移除、還原和刪除值。`測試環境不傳送通知` 確認 `notify` 會重設狀態，而且兩種測試環境的 `notify_environment` 都是 `false`。**測試不能傳送真正的通知。**

`prepare_test_env`：兩種環境都建立 `path_key`，位置不在測試機碼底下時失敗。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p stub -- --test-threads=1 install::
cargo test --locked -p stub -- --test-threads=1 path_env
cargo test --locked -p stub -- --test-threads=1 uninstall::
```

完整測試由 Opus 執行。

## 審查時會特別檢查的地方

- 沒有設定 `path_exe` 而且舊版也沒有加入過項目時，完全不讀取 PATH。
- 錯誤都會走現有的回滾，沒有另外寫一套還原。
- 通知不會在結果送出之前執行，而且不影響結果和結束代碼。

## 不要做的事

- 不要讀寫真正的 `HKCU\Environment` 和 `HKLM`，不要使用 `setx`，不要執行正式環境的 `notify`。
- 不要執行任何安裝檔、解除安裝程式或 `Dew.exe`，不要觸發權限確認視窗，不要使用 `runas` 或 `--cleanup`。`cargo test` 既有的整合測試除外。
- 不要修改安裝畫面。不要修改 `docs/`、`CLAUDE.md` 和 `CONTEXT.md`。不要 commit，也不要推送。

單子沒有寫到、需要自行判斷的地方，要在回報中逐項列出。
