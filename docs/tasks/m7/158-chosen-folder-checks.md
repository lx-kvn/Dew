# 158：檢查和建立自訂的安裝資料夾

- 狀態：完成（commit `feat(stub): 新增自訂安裝資料夾的檢查和建立`）
- 危險區：是。這張單決定系統管理員權限的行程可以在哪裡建立資料夾
- 建議模型：Sonnet
- 審查：Opus 逐行審查
- 依賴：157
- 相關：ADR-0019 第 5 節、實驗 19（`experiments/19-dir-permissions/`）、[Issue 2](https://github.com/lx-kvn/Dew/issues/2)

## 要做什麼

新增檢查和建立自訂安裝資料夾的函式。這張單不接上安裝流程，`/dir` 的行為不改變。下一張單才使用這些函式。

實驗 19 確認，從磁碟機根目錄到安裝資料夾只要有一層可以由一般使用者改名，App 就可以整個被替換。所以所有使用者範圍要檢查每一層，不存在的層由 Dew 建立並在建立時設定權限。

## 要改的檔案

- 新增 `crates/stub/src/install/place.rs` 和 `crates/stub/src/install/place/tests.rs`
- `crates/stub/src/install.rs`，只加入 `pub mod place;`
- `crates/stub/src/secure.rs`，新增第 2 節的函式和測試
- `crates/stub/Cargo.toml`，只在 `windows` crate 需要新的功能時修改。不新增套件

## 1. `install/place.rs`

```rust
/// 檢查之後的結果。
#[derive(Debug, PartialEq, Eq)]
pub struct Place {
    dir: PathBuf,
    /// 還不存在的上層資料夾，由上往下排列，不含 `dir`。目前使用者範圍一定是空的。
    missing: Vec<PathBuf>,
}

#[derive(Debug)]
pub enum PlaceError {
    /// 不是本機的固定磁碟機。
    NotFixedDrive,
    /// 磁碟機不支援存取權限，例如 exFAT。只用於所有使用者範圍。
    NoPermissions,
    /// 目前使用者範圍的上層資料夾不存在。
    ParentMissing(PathBuf),
    /// 這一層不是資料夾，或是重新導向點，或實際位置和路徑不同。
    NotPlainFolder(PathBuf),
    /// 一般使用者可以修改或替換這一層。
    NotProtected(PathBuf),
    Io(PathBuf, io::Error),
}

/// 只讀取，不建立也不修改任何東西。
pub fn check(env: &Env, dir: &Path) -> Result<Place, PlaceError>;

/// 建立不存在的上層資料夾和安裝資料夾。每建立一層上層資料夾就把 `parents` 加 1，
/// 建立安裝資料夾之後把 `created` 設成 `true`。失敗時不刪除已經建立的資料夾，由呼叫的人還原。
pub fn create(env: &Env, place: &Place, parents: &mut u32, created: &mut bool) -> Result<(), PlaceError>;
```

`PlaceError` 要實作 `Display`，使用中文，寫法和 `InstallError` 相同。

### `check` 的順序

呼叫的人已經以 `AllowedRoots::for_run` 檢查過 `dir`，並且會另外確認資料夾是空的。`check` 不重複這兩項。

1. 以磁碟機根目錄（例如 `D:\`）呼叫 `GetDriveTypeW`，結果必須是 `DRIVE_FIXED`。
2. 所有使用者範圍以 `GetVolumeInformationW` 確認有 `FILE_PERSISTENT_ACLS`。測試環境也執行這項檢查。
3. 由磁碟機根目錄往下檢查每一層，包含 `dir` 本身。
   - 存在時，以不跟隨重新導向點的方式開啟，確認它是資料夾、不是重新導向點，而且 `final_path` 和 `opened_matches` 確認實際位置相同。`subst` 產生的磁碟機代號會在這裡被拒絕。
   - 所有使用者範圍另外呼叫 `secure::is_protected`，結果是 `false` 時傳回 `NotProtected`。
   - 不存在時，它和之後的每一層都視為不存在，不繼續查詢。
4. 不存在的上層資料夾放入 `missing`。目前使用者範圍有任何不存在的上層時，傳回第一個 `ParentMissing`。

`dir` 本身已經存在時也要通過第 3 步。安裝在寫入日誌之前中斷時，會留下 Dew 建立的空資料夾，再執行一次必須可以繼續。

### `create` 的順序

1. 依序建立 `missing` 的每一層，再建立 `dir`。所有使用者範圍使用 `secure::create_protected`，目前使用者範圍使用 `fs::create_dir`。每次只建立一層，不使用 `create_dir_all`。
2. `missing` 的某一層在檢查之後由其他程式建立時，傳回 `Io`，不沿用它。
3. `dir` 在檢查時已經存在，建立時傳回 `AlreadyExists`，這是正常情況，`created` 維持 `false`。檢查時不存在而建立時已經存在，傳回 `Io`。`Place` 需要記錄這項差別時，可以增加私有欄位。
4. 全部建立之後，再呼叫一次 `check`，結果必須沒有不存在的層。這項檢查避免上層在兩次檢查之間被替換。

## 2. `secure.rs`

```rust
/// 以 `SDDL` 的權限建立資料夾，只建立最後一層。已經存在時傳回錯誤。
pub fn create_protected(env: &Env, dir: &Path) -> io::Result<()>;

/// 資料夾在路徑中的位置，決定適用的規則。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    /// 磁碟機的根目錄。
    Root,
    /// 上層資料夾。
    Parent,
    /// 安裝資料夾本身。
    Target,
}

/// 一般使用者不能修改或替換這個資料夾時是 `true`。`dir` 是已經開啟的資料夾，需要 `READ_CONTROL`。
pub fn is_protected(env: &Env, dir: &File, level: Level) -> io::Result<bool>;
```

- `applies(env)` 是 `false` 時，`create_protected` 使用 `fs::create_dir`，`is_protected` 傳回 `true`。測試沒有系統管理員權限，無法建立擁有者是 Administrators 的資料夾。
- `is_protected` 以 `GetSecurityInfo` 從已經開啟的 handle 讀取擁有者和 DACL，再交給私有的純函式 `descriptor_is_protected(sd: &Descriptor, level: Level) -> io::Result<bool>`。位置和權限必須取自同一個 handle。以路徑再開啟一次時，一般權限的程式可以在兩次開啟之間替換資料夾。測試以 SDDL 字串直接測試這個函式。

`descriptor_is_protected` 的規則如下。

- 可以信任的 SID 只有 `SYSTEM`、Administrators 和 `NT SERVICE\TrustedInstaller`（`S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464`）。
- 擁有者必須是可以信任的 SID，因為擁有者一定可以修改權限。沒有擁有者時傳回 `false`。
- 沒有 DACL，或 DACL 是空指標時傳回 `false`。DACL 存在但是沒有任何項目時傳回 `true`。
- 逐一檢查每個項目。只套用到下層的項目（`INHERIT_ONLY_ACE`）在 `Root` 和 `Parent` 略過，因為它不影響這個資料夾，而且 Dew 建立的資料夾不繼承上層。`Target` 不略過，因為 App 的檔案會繼承它。Dew 建立的安裝資料夾沒有這種項目，所以中斷之後仍然可以繼續。
- 拒絕存取的項目略過，不用它抵銷允許的項目。
- 允許存取的項目，SID 可以信任時略過。
- 其他 SID 的允許項目，`Parent` 和 `Target` 只能包含讀取和執行，也就是移除 `FILE_GENERIC_READ`、`FILE_GENERIC_EXECUTE`、`GENERIC_READ` 和 `GENERIC_EXECUTE` 的位元之後必須是 0。
- 根目錄不能刪除也不能改名，所以只拒絕 `FILE_DELETE_CHILD`、`WRITE_DAC`、`WRITE_OWNER` 和 `GENERIC_ALL`。一般使用者可以在根目錄建立資料夾，這不影響已經受到保護的資料夾。
- 遇到其他種類的項目時傳回 `false`，例如含有條件的允許項目。

## 3. 下一張單的使用方式

下一張單在安裝核心呼叫 `check` 和 `create`，並將 `parents` 寫入日誌，解除安裝時依照它移除空的上層資料夾。這張單不處理日誌和移除。

還沒有使用的公開函式如果讓 clippy 出現警告，停下來回報，不要加入 `#[allow]`。

## 測試

以下的 `root` 是 `true` 代表 `Level::Root`，`false` 代表 `Level::Parent`。

審查之後補上下列測試：

- 只套用到下層的完整控制，`Parent` 是 `true`，`Target` 是 `false`。`CREATOR OWNER` 的同類項目在 `Target` 也是 `false`。
- `SDDL` 常數在 `Target` 是 `true`。
- 以正式的所有使用者環境呼叫 `place::check`。這個函式只讀取，不需要系統管理員權限。暫存資料夾底下的位置傳回 `NotProtected`。`%ProgramFiles%` 底下兩層不存在的資料夾傳回成功，`missing` 只有上面那一層，而且沒有建立任何東西。


`secure.rs` 的 `descriptor_is_protected`，每一項都以 SDDL 測試：

- `SDDL` 常數本身，兩種 `root` 都是 `true`。
- `Program Files` 的權限，`true`。內容取自實驗 19 的 `results/raw.txt`，擁有者是 TrustedInstaller。
- 新格式化磁碟機的根目錄，`Authenticated Users` 有修改權限。`root` 是 `true` 時為 `true`，`root` 是 `false` 時為 `false`。
- 以預設方式在磁碟機底下建立的資料夾，`false`。
- `C:\` 根目錄，`root` 是 `true` 時為 `true`。
- 根目錄允許某個使用者完整控制，`false`。
- 擁有者是一般使用者，其他都符合，`false`。
- 沒有 DACL，`false`。沒有任何項目的 DACL，`true`。
- `Users` 只有單獨一項多餘的權限，逐一測試寫入檔案、新增資料夾、寫入屬性、刪除、刪除下層、修改權限和修改擁有者，不是根目錄時都是 `false`。
- 只套用到下層的完整控制，`true`。
- 先拒絕再允許同一個使用者寫入，`false`。
- 含有條件的允許項目，`false`。

`secure.rs` 的 `is_protected` 讀取真的資料夾：使用正式的所有使用者環境（`reg_root` 是 `Hklm`）查詢 `%ProgramFiles%`，傳回 `true`，查詢暫存資料夾傳回 `false`。這兩項只讀取，不需要系統管理員權限。

`install/place/tests.rs`：

- 目前使用者範圍，上層存在而且 `dir` 不存在，可以建立，`parents` 是 0，`created` 是 `true`。
- 目前使用者範圍，上層不存在，傳回 `ParentMissing`，沒有建立任何東西。
- 測試環境的所有使用者範圍，兩層上層不存在，全部建立，`parents` 是 2。
- `dir` 已經存在而且是空的，可以繼續，`created` 是 `false`。
- 中間某一層是 junction，傳回 `NotPlainFolder`，目標位置沒有改變。
- 中間某一層是檔案，傳回 `NotPlainFolder`。
- 不存在的磁碟機代號，傳回 `NotFixedDrive`。
- `check` 之後由測試建立其中一層上層，`create` 傳回 `Io`，而且沒有在它底下建立任何東西。
- `check` 不改變任何東西。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p stub -- --test-threads=1
```

## 審查時會特別檢查的地方

- 所有使用者範圍沒有任何路徑會略過 `is_protected`，測試環境除外。
- 讀取權限失敗時當成錯誤，不當成受到保護。
- 項目的長度和 SID 的位置在讀取之前已經確認沒有超出範圍。
- 權限在建立資料夾的同時設定，沒有先建立再修改的空檔。
- 任何路徑都不修改既有資料夾的權限，也不刪除任何東西。

## 不要做的事

- 不要修改安裝流程、日誌、還原和 `/dir` 的行為。
- 不要在測試中要求系統管理員權限，也不要修改真正的系統資料夾。
- 單子沒有寫到、需要自行判斷的地方，在回報中逐項列出。
