# 004：允許的根檢查

- 狀態：完成（見 git log 中「feat(roots): 允許的根檢查」那筆）
- 危險區：**是**（這是防止「改日誌就能刪系統檔」的最後一道門）
- 建議模型：Opus
- 審查：—
- 依賴：001
- 相關：ADR-0002、ADR-0006、ADR-0007

## 要做什麼

給一個還原目標（檔案路徑或登錄表機碼），判斷它能不能動。005 在**每一個**還原動作之前都要呼叫它。

## 要改的檔案

- 新增 `crates/stub/src/roots.rs`

## 規格

```rust
pub struct AllowedRoots {
    dirs: Vec<PathBuf>,     // 正規化過的
    reg_keys: Vec<String>,  // HKCU 底下的路徑
}

impl AllowedRoots {
    /// 目前使用者範圍（ADR-0006）：安裝目錄、開始功能表程式集資料夾、
    /// uninstall_key_parent\<App ID>。
    pub fn for_run(env: &Env, install_dir: &Path, app_id: &str) -> Result<AllowedRoots, Reject>;
    pub fn check_path(&self, p: &Path) -> Result<(), Reject>;
    pub fn check_key(&self, root: &str, key: &str) -> Result<(), Reject>;
}
```

### 檔案路徑：全部要過才放行

1. 是絕對路徑，開頭是 `X:\`（磁碟機代號）。**拒絕** UNC（`\\server\…`）、`\\?\`、`\\.\`、`\??\`。
2. 不含 `:`（磁碟機代號那個除外）——擋掉替代資料流（`file.txt:stream`）。
3. 用 `GetFullPathNameW` 正規化（處理 `..`、`.`、多餘的 `\`），正規化前後如果元件數量變少（代表有 `..`）→ 拒絕。也就是說日誌裡根本不該出現 `..`。
4. 不分大小寫比對，必須在某個允許的根**底下**，而且是元件邊界：`C:\App` 不能放行 `C:\AppData\…`。
5. 目標**本身不能等於**允許的根本身（根資料夾的刪除另外處理，見 005）。例外：`create_dir` 的目標可以是安裝目錄底下的子資料夾。
6. 從根往下到目標的每一層，**已經存在的**都不能是重新導向點（junction、symlink：`FILE_ATTRIBUTE_REPARSE_POINT`）。根本身也檢查。避免有人把子資料夾換成指向 `C:\Windows` 的 junction。
7. 8.3 短檔名（含 `~`）：用 `GetLongPathNameW` 轉成長檔名後再比；轉不了（檔案不存在）就用原本的比。

### 允許的根本身也要檢查

`for_run` 建立時，根本身要符合 1～3，而且**不能是**這些（不分大小寫）：磁碟機根目錄、`%WINDIR%` 和它底下、`%ProgramFiles%`、`%ProgramFiles(x86)%`、使用者設定檔資料夾本身、`Programs` 資料夾本身、開始功能表 `Programs` 資料夾以外的系統資料夾。安裝目錄也不能是上面任何一個的**上層**，而且至少要在磁碟機根目錄底下兩層（`D:\Games\Foo` 可以，`D:\Foo` 不行；M1 先保守，之後有需要再放寬）。

### 登錄表

- `root` 只允許 `"HKCU"`。
- `key` 不分大小寫，必須等於或在 `uninstall_key_parent\<App ID>` 底下（元件邊界）。
- `key` 不能有空元件（`a\\b`）、開頭或結尾的 `\`。

### Reject

要能說出原因（哪一條規則），給 005 寫進紀錄、顯示給使用者看。

## 做完長什麼樣子

每一條規則都有「會被擋」和「會放行」的測試，至少包含：

- `C:\Users\x\AppData\Local\Programs\Foo\bin\a.exe` 放行
- `…\Foo\..\Bar\a.exe` 擋
- `…\FooBar\a.exe`（根是 `…\Foo`）擋
- `…\FOO\BIN\A.EXE` 放行（大小寫）
- `\\?\C:\…`、`\\server\share\…`、`…\a.exe:evil` 擋
- 安裝目錄底下建一個 junction 指到暫存區另一個資料夾，裡面的檔案 → 擋（測試用 `mklink /J` 或 `DeviceIoControl` 建，**只指向測試自己的暫存資料夾**）
- 根是 `C:\`、`C:\Windows`、`Programs` 資料夾本身 → `for_run` 失敗
- 登錄表：`…\Uninstall\<id>`、`…\Uninstall\<id>\x` 放行；`…\Uninstall\<id>x`、`…\Uninstall`、`Software\Microsoft\Windows\CurrentVersion\Run` 擋

## 要跑的指令

同 001。

## 不要做的事

- 不要因為檢查失敗就 panic，一律回傳 `Reject`。
- 不要用 `std::fs::canonicalize`（會跟著 junction 走、還會加 `\\?\`）。
- 不要在這裡刪任何東西。

## 做完的紀錄

跟單子不一樣、或單子沒寫到、我自己定的地方：

- 規則 3 做得比單子嚴：`.`、`..` 元件直接擋，元件結尾是 `.` 或空白也擋（系統會偷偷砍掉，等於另一個路徑）；然後 `GetFullPathNameW` 的結果必須跟字面一模一樣（只容許磁碟機代號大小寫、多餘的 `\`、正斜線）。也擋控制字元和 `* ? " < > |`。
- 多了 `check_op(&Op)`，005 應該呼叫這個而不是 `check_path`：
  - `create_file`、`create_dir` 只認**安裝目錄**（不能落在開始功能表裡）。
  - `create_shortcut` 只認開始功能表程式集**直接一層**的 `.lnk`。單子原本讓整個程式集資料夾都算允許的根，等於改過的日誌可以刪掉開始功能表裡任何東西；現在最多只能刪那層的捷徑。
  - 規則 5 的「`create_dir` 例外」其實不需要：子資料夾本來就在根**底下**，不是根本身。
- 多了 `check_is_install_dir`（給 005 的 `remove_install_dir_if_ours`）、`install_dir()`、`uninstall_key()`。
- 呼叫 Windows API 時一律用正規化後的路徑加 `\\?\` 前綴，超過 260 字的路徑也查得到重新導向點（有測試）。
- 允許的根的禁止清單從 Windows 拿（`SHGetKnownFolderPath`）：使用者資料夾、所有使用者資料夾、LocalAppData、AppData、使用者的 Programs、桌面、文件、下載、開始功能表、啟動、所有人的開始功能表／程式集、ProgramData、公用、Program Files（含 x86、Common Files）、System32，再加上 `Env` 的 `programs_dir` 和 `data_dir`。拿不到的略過。
  - 安裝目錄不能是它們本身或上層，也不能跟捷徑資料夾互相包含；不能在 Windows 資料夾底下；至少在磁碟機底下兩層。
  - `Program Files\Foo` 這種**底下**的資料夾目前放行（之後「整台電腦」範圍要用）。M1 的安裝目錄本來就由 009 決定，不會給到那裡。
  - 捷徑資料夾：不在 Windows 底下、不是上面任何一個本身、至少兩層。
- App ID 也檢查：不能是空的、`.`、`..`，不能含 `\`、`/`、NUL、前後空白。
- 機碼比對用 `CompareStringOrdinal` 不分大小寫，跟路徑一樣。

### 還沒處理：檢查和動手之間的空檔

這裡檢查完到 005 真的刪之間，如果有人剛好把中間某層換成 junction，這裡擋不到。005 刪檔時要再補一層：用不跟隨重新導向點的方式開（`FILE_FLAG_OPEN_REPARSE_POINT`）、確認開到的不是重新導向點再刪。
