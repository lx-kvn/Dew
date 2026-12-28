# 175：更新資料夾和安裝範圍

- 狀態：完成（commit `feat(packager): 新增更新資料夾和安裝範圍的判斷`）
- 危險區：是。這張單會刪除檔案和資料夾
- 建議模型：Sonnet
- 審查：Opus 逐行審查。特別確認刪除的每一條路徑，以及鎖定和重新導向點的檢查順序
- 依賴：174
- 相關：ADR-0021 第 5、6、7 節、實驗 21、[Issue 6](https://github.com/lx-kvn/Dew/issues/6)

## 要做什麼

在 `packager` 新增兩個模組。`folder.rs` 建立、鎖定和刪除更新資料夾。`installed.rs` 判斷目前的 Dew 是否由安裝檔安裝，以及安裝的範圍。這張單不修改畫面、不啟動程式，也還沒有其他程式呼叫這兩個模組。更新程式由任務單 176 製作。

## 要改的檔案

- 新增 `crates/packager/src/update/folder.rs`
- 新增 `crates/packager/src/update/installed.rs`
- `crates/packager/src/update.rs`，只加上兩個模組的宣告。暫時沒有呼叫的部分使用和 `download` 相同的 `#[allow(dead_code)]` 和注釋
- `crates/packager/Cargo.toml`，只加上需要的 `windows` 功能，不新增相依套件

## 1. `folder.rs`

更新資料夾是 `%LOCALAPPDATA%\Dew\Update`，鎖定檔是 `%LOCALAPPDATA%\Dew\update.lock`。路徑以 `SHGetKnownFolderPath` 和 `PRODUCT_NAME` 組成，寫法和 `Store::for_user` 相同。

資料夾中只會有下列四個固定名稱的檔案，名稱定義成常數。

| 常數 | 名稱 |
|---|---|
| `MANIFEST` | `update.json` |
| `SIGNATURE` | `update.json.sig` |
| `SETUP` | `setup.exe` |
| `UPDATER` | `updater.exe` |

```rust
/// 更新資料夾和鎖定檔的位置。
pub struct Place { dir: PathBuf, lock: PathBuf }

impl Place {
    /// 目前使用者的位置。取不到系統資料夾時是 `None`。
    pub fn for_user() -> Option<Self>;
    /// 測試使用。`base` 相當於 `%LOCALAPPDATA%\Dew`。
    fn at(base: &Path) -> Self;
    /// 取得鎖定，清除上次留下的檔案，再建立空的資料夾。
    pub fn create(&self) -> Result<Folder, FolderError>;
    /// 清除上次留下的資料夾。更新正在進行時不處理。
    pub fn clean(&self) -> Result<Cleaned, FolderError>;
}

/// 已經建立並鎖定的更新資料夾。
pub struct Folder { /* 路徑、資料夾的 handle、鎖定檔 */ }

impl Folder {
    /// `name` 只能是上表的常數，否則 panic。
    pub fn path(&self, name: &str) -> PathBuf;
    /// 建立新的檔案。已經存在時傳回錯誤。可以讀取和寫入，開啟期間只允許其他程式讀取。
    pub fn create_file(&self, name: &str) -> io::Result<File>;
    /// 鎖定檔的 handle，供任務單 176 交給更新程式。
    pub fn lock(&self) -> &File;
    /// 刪除資料夾和檔案，再釋放鎖定。
    pub fn remove(self) -> Result<Cleaned, FolderError>;
}

pub enum Cleaned {
    /// 資料夾本來就不存在，或已經刪除。
    Gone,
    /// 有不認得的項目，所以保留資料夾。
    Kept,
    /// 其他程式正在使用更新資料夾，沒有修改任何東西。只有 `Place::clean` 會傳回。
    Busy,
}

pub enum FolderError {
    /// 其他程式正在更新。
    Busy,
    /// 路徑是重新導向點、檔案，或實際位置不同。
    Unsafe,
    /// 保留了不認得的項目，所以不能建立空的資料夾。
    Kept,
    Io(io::Error),
}
```

### 鎖定

- 以讀取和寫入開啟鎖定檔，沒有時建立，共用模式是 0，並使用 `FILE_FLAG_OPEN_REPARSE_POINT`。
- 錯誤 32 代表其他程式正在使用，`create` 傳回 `Busy`，`clean` 傳回 `Cleaned::Busy`。
- 開啟之後確認它不是重新導向點和資料夾，否則傳回 `Unsafe`。
- 開啟時不截斷，也不寫入內容。鎖定檔不刪除，因為刪除之後兩個程式可能各自鎖定不同的檔案。
- `clean` 先確認更新資料夾是否存在。不存在時直接傳回 `Gone`，不建立鎖定檔和 `%LOCALAPPDATA%\Dew`。

### 刪除

刪除時一定要已經持有鎖定。依照下列順序處理。

1. 以 `FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS` 開啟更新資料夾，不給 `FILE_SHARE_DELETE`。不存在時傳回 `Gone`。
2. 確認它是資料夾而且不是重新導向點，再以 `GetFinalPathNameByHandleW` 確認它的實際位置是 `<%LOCALAPPDATA%\Dew 的實際位置>\Update`，比對時不分大小寫。`%LOCALAPPDATA%` 本身可能由使用者移到其他位置，所以以上一層的實際位置比對，不直接比對字串。不符合時傳回 `Unsafe`，不刪除任何東西。
3. 列出資料夾的內容。有任何一個名稱不在四個常數之中，或任何一個項目是資料夾或重新導向點時，傳回 `Kept`，不刪除任何東西。名稱比對不分大小寫。
4. 在第 1 步的 handle 仍然開啟時，以固定的名稱逐一刪除檔案，不使用列出的名稱組成路徑。檔案不存在時略過。唯讀的檔案先取消唯讀再刪除。其他錯誤傳回 `Io`。
5. 關閉第 1 步的 handle，再以 `fs::remove_dir` 刪除空的資料夾。這個函式只刪除空的資料夾，也不會跟隨重新導向點。

不可以使用 `remove_dir_all`，也不可以遞迴刪除。

更新程式結束之前，`updater.exe` 無法刪除。`Place::clean` 遇到錯誤 5 或 32 時不重試，由任務單 176 決定重試的方式。

### 建立

1. 需要時建立 `%LOCALAPPDATA%\Dew`。
2. 取得鎖定。
3. 執行上面的刪除。結果是 `Kept` 時傳回 `FolderError::Kept`。
4. 以 `fs::create_dir` 建立資料夾，已經存在時傳回錯誤。
5. 再次開啟資料夾並執行刪除步驟 1 和 2 的檢查。這個 handle 保留在 `Folder` 中，避免資料夾在下載期間被改名或替換。

`Folder::remove` 先釋放資料夾的 handle，再執行刪除，最後才釋放鎖定。`Folder` 沒有呼叫 `remove` 就離開範圍時，不刪除檔案，只釋放 handle。

## 2. `installed.rs`

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope { CurrentUser, AllUsers }

impl Scope {
    /// 安裝檔的參數，分別是 `/currentuser` 和 `/allusers`。
    pub fn argument(self) -> &'static str;
}

/// 目前的程式由安裝檔安裝時傳回範圍。壓縮檔版本和無法確認時是 `None`。
pub fn scope() -> Option<Scope>;
```

- 登錄表的位置是 `Software\Microsoft\Windows\CurrentVersion\Uninstall\<App ID>`，分別位於 `HKCU` 和 `HKLM`。使用 `KEY_READ | KEY_WOW64_64KEY`，只讀取，不建立和修改任何機碼。
- App ID 以 `builder` 的 `app_id_from("io.github.lx-kvn.dew")` 算出。可讀 ID 和 `verify.rs` 的 `PRODUCT_ID` 使用同一個常數，可以把它改成 `pub(super)`。`builder` 沒有公開這個函式時停下來回報，不要另外寫一份算法。
- 開始之前先確認 `/currentuser` 和 `/allusers` 是 `crates/stub` 接受的參數。不同時停下來回報。
- 讀取 `InstallLocation`。型別不是 `REG_SZ`、長度是 0、超過 32767 個字元、不是絕對路徑，或讀取失敗時，視為沒有這筆紀錄。
- 比對 `InstallLocation` 和目前程式所在的資料夾。兩邊都開啟資料夾並以 `GetFinalPathNameByHandleW` 取得實際位置，再不分大小寫比對。任何一邊無法開啟時視為不相符。
- 只有一個範圍相符時傳回那個範圍。兩個都相符或都不相符時傳回 `None`。
- 核心的比對寫成私有函式，由參數傳入登錄表的根、上層機碼和程式的資料夾，讓測試可以使用測試機碼。

## 3. 測試

檔案的測試使用暫存資料夾，登錄表的測試只在 `HKCU\Software\Dew-Test-<行程編號>-<名稱>` 底下建立機碼，結束時刪除。斷言失敗時也要清除，所以使用在離開範圍時清除的型別。不可以存取真正的 `%LOCALAPPDATA%\Dew`，也不可以寫入真正的 `Uninstall` 機碼。

更新資料夾：

- 沒有資料夾時，`clean` 傳回 `Gone`，而且沒有建立任何檔案和資料夾。
- `create` 之後資料夾存在而且是空的。`create_file` 建立四個檔案，再次建立相同的檔案失敗。
- `path` 和 `create_file` 收到其他名稱時 panic，例如 `../x`。
- `remove` 之後資料夾不存在，鎖定檔和 `%LOCALAPPDATA%\Dew` 中的其他檔案仍然存在，內容不變。
- 上次留下四個檔案時，`create` 清除它們。其中一個是唯讀檔案時也可以清除。
- 資料夾中有不認得的檔案、不認得的資料夾，以及名稱是 `setup.exe` 的資料夾時，`clean` 傳回 `Kept`，而且四個檔案和不認得的項目全部保留。
- 更新資料夾是 junction 時傳回 `Unsafe`。junction 指向的資料夾放入名稱相同的四個檔案，確認全部保留，junction 也保留。
- 更新資料夾的位置是一個檔案時傳回 `Unsafe`，檔案保留。
- `setup.exe` 是 hard link 時，刪除之後另一個連結的檔案仍然存在，內容不變。
- 持有 `Folder` 時，第二個 `create` 傳回 `Busy`，`clean` 傳回 `Cleaned::Busy`，檔案全部保留。釋放之後可以再次建立。
- 持有 `Folder` 時，更新資料夾不能改名。
- 其中一個檔案由其他程式開啟而不允許刪除時，傳回 `Io`，而且不會 panic。
- `%LOCALAPPDATA%\Dew` 的上層是 junction 時仍然可以建立和刪除。

安裝範圍：

- 只有目前使用者相符、只有所有使用者相符、兩個都相符，以及都不相符。測試以兩個測試機碼代表兩個範圍。
- 大小寫不同、結尾多一個 `\` 時視為相符。上一層資料夾、名稱開頭相同的資料夾和不存在的資料夾視為不相符。
- `InstallLocation` 不存在、是 `REG_DWORD`、是空字串和相對路徑時傳回 `None`。
- App ID 的固定值，避免之後改變算法。

建立 junction 可以參考 `crates/stub` 現有測試的做法。

## 要跑的指令

- `cargo fmt --check`
- `cargo clippy --all-targets --locked -- -D warnings`
- `cargo test --locked -p packager`

測試之後確認暫存資料夾和 `HKCU\Software` 沒有留下測試的項目。

## 不要做的事

- 不要 commit，不要修改 `docs/`、`crates/stub/` 和其他沒有列出的檔案。
- 不要啟動安裝檔或其他程式，也不要連線到網際網路。
- 單子沒有寫到、需要自行判斷的地方，在回報中逐項列出。單子有錯誤時停下來回報。

## 審查結果

- 由 Sonnet 實作，Opus 逐行審查，沒有需要修正的項目。刪除之前已經持有鎖定，並確認資料夾的類型和實際位置。正式程式沒有使用遞迴刪除。
- 鎖定檔的位置是資料夾或 junction 時，指定的旗標無法開啟它，所以在開啟失敗之後另外確認類型，並傳回 `Unsafe`。
- 開啟更新資料夾時要有讀取的權限。只要求屬性的權限時，共用模式不會阻止其他程式改名。
- 刪除以固定的路徑組成檔名。上一層如果在檢查之後被改到其他位置，影響的範圍仍然只有新位置的 `Update` 底下四個固定名稱的檔案。這個位置只有目前使用者可以修改，所以不另外處理。
- 唯讀的檔案如果是 hard link，取消唯讀也會影響另一個連結的屬性。檔案和內容不受影響。
