# 008：開始功能表捷徑

- 狀態：完成（見 git log 中「feat(ops): 開始功能表捷徑」那筆）
- 危險區：否（刪除由 005 負責）
- 建議模型：Sonnet
- 審查：Opus 看一眼
- 依賴：003、005（測試要用回滾）
- 相關：ADR-0002

## 要做什麼

在開始功能表建一個主程式的捷徑（`.lnk`）。先記再做。

## 要改的檔案

- 新增 `crates/stub/src/ops/shortcut.rs`
- `crates/stub/Cargo.toml`：`windows` 加 `Win32_System_Com`、`Win32_UI_Shell`、`Win32_System_Com_StructuredStorage`（需要的再加）

## 規格

```rust
/// 在 dir 底下建 <name>.lnk，指向 target，工作目錄是 target 所在資料夾。
/// 先 record(create_shortcut { path })，成功後才建。檔案已經存在 → 錯誤 AlreadyExists。
pub fn create_shortcut(journal: &mut JournalWriter, dir: &Path, name: &str, target: &Path) -> Result<PathBuf>;
```

- 用 `IShellLinkW` + `IPersistFile::Save`。呼叫前 `CoInitializeEx(COINIT_APARTMENTTHREADED)`，自己初始化的自己 `CoUninitialize`（已經初始化過回傳 `S_FALSE`／`RPC_E_CHANGED_MODE` 的情況要處理）。
- `name` 是 Manifest 的 `app_name`（可以是中文），裡面不能出現的檔名字元（`\ / : * ? " < > |`）換成 `_`，結尾的空白和 `.` 拿掉，空字串的話用 `folder_name`。
- `dir` 由呼叫的人給（009 會給 `env.start_menu_dir`，測試給暫存資料夾）。

## 做完長什麼樣子

- 在暫存資料夾建捷徑，讀回來（`IShellLinkW::GetPath`）指向的目標對。
- 中文名稱、含 `:`、`?` 的名稱都建得出來，檔名符合上面的換字規則。
- 已經存在 → `AlreadyExists`，原本的檔案沒被改。
- 日誌裡有 `create_shortcut`，`Rollback` 後捷徑消失。

## 目前程式的樣子（2026-12-12 Opus 補，做之前先看）

- `Cargo.toml` 已經有 `Win32_System_Com`、`Win32_UI_Shell`；`IPersistFile` 如果要別的 feature 再加（只加需要的）。
- `crates/stub/src/ops/mod.rs` 加一行 `pub mod shortcut;`。
- 日誌：`crate::journal::{JournalWriter, Op}`，`Op::CreateShortcut { path }`（絕對路徑）。
- **允許的根**：還原時捷徑一定要是開始功能表程式集資料夾（`env.start_menu_dir`）**直接一層**的 `.lnk`，不然會被拒絕。所以測試的 `dir` 一律給 `t.env.start_menu_dir`（先 `create_dir_all`）。
- 回滾（測試用）：`crate::roots::AllowedRoots::for_run(&t.env, &t.env.programs_dir.join("Foo"), "0123456789abcdef0123456789abcdef")`，`crate::undo::undo(&crate::journal::read(&p)?, crate::undo::Mode::Rollback, &roots)`，`report.is_clean()` 要是 true。日誌檔放 `t.root` 底下就好。
- 錯誤型別用 `io::Result`；COM 的錯誤轉成 `io::Error`。注意 `windows` 套件的錯誤是 HRESULT（`0x8007xxxx`），檔案已經存在時 `IPersistFile::Save` 不會失敗、會直接蓋掉，所以「已經存在」要自己先檢查（用 `OpenOptions::create_new` 先佔住檔名再交給 Save，或 Save 前檢查；選一個並在紀錄說明）。
- 捷徑指向的目標不需要真的存在（測試可以指向 `t.root` 底下一個假的 `app.exe`）。

## 要跑的指令

同 001。

## 不要做的事

- 測試**不要**寫到真的開始功能表，一律用 `TestEnv` 的資料夾。
- 不要建桌面捷徑（M1 不做）。

## 做完的紀錄

Sonnet 實作，Opus 審過 diff、跑過三個檢查，補了保留名稱。

- `create_shortcut(journal, dir, name, target) -> io::Result<PathBuf>`，另外公開 `sanitize_name`。
- COM：`CoInitializeEx(COINIT_APARTMENTTHREADED)` 成功（含 `S_FALSE`）就自己收；`RPC_E_CHANGED_MODE` 代表別人用別的模式初始化過，直接用、不收（有測試）。
- 已經存在：記日誌**之前**先檢查（不然回滾會刪到別人的檔），記完再用 `create_new` 佔住檔名、交給 `Save` 寫進去（`Save` 本身會直接蓋掉）。記完到佔住之間被搶先建同名檔的極小空檔，這層消不掉。
- 名稱：單子的換字規則之外，控制字元也換、頭尾空白去掉；Windows 保留名稱（`CON`、`NUL`、`COM1`、`LPT9.app`……）在第一個 `.` 前面加 `_`（Opus 補的）。
- 名稱整個變空字串：簽名沒有 `folder_name`，所以改用 `target` 所在資料夾的名字（就是安裝資料夾名），再不行用檔名、最後 `App`。
- 測試 7 個；`min` 版 stub.exe 還是 97 KB（main 還沒用到這些）。

## 後記：stub 測試平行跑會整支崩掉（2026-12-13）

- 現象：`cargo test --locked -p stub --lib` 常常以 0xc0000409 結束、沒有任何訊息；一次跑一個測試就全過。
- 原因：放棄執行的不是我們的程式，是系統的 `Windows.FileExplorer.Common.dll`（透過 `ucrtbase.dll` 的 `abort`）。建捷徑每次都 `CoInitializeEx`／`CoUninitialize`，測試很多執行緒同時做，COM 反覆把外殼的 DLL 卸掉又載回來（當掉瞬間的快照裡已經卸了 13 次）。十份快照死法一樣，死在哪個測試每次不同，共通點是都會建捷徑。
- 修法：測試版用 `CoIncrementMTAUsage` 讓整個行程期間 COM 一直開著（`ops/shortcut.rs` 的 `keep_com_loaded`）。
- 安裝檔本身不改：畫面那條執行緒全程開著 COM，一次執行只建一個捷徑。
- 查法（下次沒訊息的崩潰可以照做）：事件檢視器「應用程式」紀錄看是哪個模組；`%LOCALAPPDATA%\CrashDumps` 的快照裡，執行緒名稱就是測試名稱。
