# 008：開始功能表捷徑

- 狀態：待做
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

## 要跑的指令

同 001。

## 不要做的事

- 測試**不要**寫到真的開始功能表，一律用 `TestEnv` 的資料夾。
- 不要建桌面捷徑（M1 不做）。
