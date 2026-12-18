# 075：安裝前檢查和真正安裝共用同一份「安裝狀態」判斷

- 狀態：完成
- 危險區：是
- 建議模型：Sonnet
- 審查：Opus 逐行審查，並在本機跑三個自動檢查
- 依賴：074
- 相關：ADR-0007（未完成標記）、ADR-0009 第 7 點、ADR-0013 第 1 點、任務單 013、017、054、057、061、CONTEXT.md 的「安裝前檢查」「未完成標記」、M5 架構檢討的候選 02

## 要做什麼

### 問題

`crates/stub/src/install.rs` 有兩個地方各自判斷「這個程式裝過沒、日誌認不認得」：

- `check`（安裝前檢查，畫面一開就呼叫，不能有任何副作用）。
- `install_with` 的第 2 步「已經裝過就擋」，以及它呼叫的 `recognize_prior`。

兩邊各自讀登錄表的機碼是否存在、`DisplayName` 是否存在、日誌檔是否存在，各自判斷「上次解除安裝拆到登錄表之後停了」，也各自判斷日誌認不認得。`check` 的注釋寫著判斷規則要跟 `install_with` 開頭一樣，但目前只靠人記得同步。

兩邊真正的差別只有一個：`install_with` 會先呼叫 `cleanup_previous` 收拾上次沒裝完的安裝，再判斷；`check` 不能動任何東西，所以用「假設已經收拾完」的方式判斷。

### 改法

新增模組 `crates/stub/src/install/state.rs`，分成三步：

1. `observe`：唯讀地讀出現況（登錄表、日誌）。
2. `assume_cleaned`：只給 `check` 用，把現況換成「上次沒裝完的那一段已經還原」之後的樣子。
3. `classify`：依現況判斷是哪一種情況。這是唯一一份判斷規則。

`check` 呼叫 1 → 2 → 3，`install_with` 在 `cleanup_previous` 之後呼叫 1 → 3。

本張單是重構。`check` 回傳的每一個欄位、`install_with` 回傳的每一種錯誤和它們的順序，都必須與原本相同。

### 1. 新增 `crates/stub/src/install/state.rs`

`install.rs` 在 `mod finish;` 旁邊加上 `mod state;`。

```rust
//! 安裝狀態：這個程式裝過沒、日誌認不認得（ADR-0013 第 1 點）。
//! 安裝前檢查（`check`）與真正安裝（`install_with`）共用這裡的判斷。
//! 這個模組只讀，不寫任何東西。

use std::fs;
use std::io;
use std::path::Path;

use super::{InstallError, step};
use crate::env::Env;
use crate::journal::{self, Run};
use crate::ops::registry;
use crate::uninstall;

/// 唯讀讀到的現況。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Observed {
    /// 解除安裝資訊的機碼在不在。
    pub key_there: bool,
    /// 機碼在，而且有 `DisplayName`（「設定 → 應用程式」看得到）。
    pub listed: bool,
    /// 登錄表的 `DisplayVersion`。機碼不在或讀不到是 `None`。
    pub registry_version: Option<String>,
    /// 日誌檔在不在。
    pub journal_there: bool,
    /// 日誌讀得懂時是全部的段（含回滾完的）。日誌不在或讀不懂是 `None`。
    pub runs: Option<Vec<Run>>,
}

/// 這次安裝面對的情況。
/// `uninstall::Installed` 沒有實作 `Debug`，所以這個列舉不加 `#[derive(Debug)]`。
pub(super) enum Situation {
    /// 沒有裝過。
    Fresh,
    /// 上次解除安裝拆到登錄表之後停了（任務單 013）：「設定 → 應用程式」看不到，
    /// 日誌卻是完整的一次安裝。真正安裝時要先接著解除安裝，安裝前檢查當成沒裝過。
    UninstallUnfinished,
    /// 裝過，而且日誌認得（每一段都裝好、同一個 App ID、同一個安裝目錄）。
    Recognized {
        installed: uninstall::Installed,
        /// 日誌裡全部的段數（含回滾完的），即 `Prior::total`。
        total: usize,
    },
    /// 裝過，但不是 Dew 正常會留下的樣子：只有登錄表、日誌讀不懂或對不起來。
    Unrecognized,
}

/// 讀出現況。只讀，不寫。
pub(super) fn observe(
    uninstall_key: &str,
    journal_path: &Path,
) -> Result<Observed, InstallError>;

/// 安裝前檢查用：上次沒裝完的話，回傳「那一段已經還原」之後的現況。
/// 第二個回傳值是「有上次沒裝完的東西」，也就是 `Check::previous_unfinished`。
pub(super) fn assume_cleaned(observed: Observed, marker: bool) -> (Observed, bool);

/// 判斷是哪一種情況。唯一一份判斷規則。
pub(super) fn classify(env: &Env, app_id: &str, observed: &Observed) -> Situation;

/// 讀 `DisplayVersion`（字串值），讀不到就是 `None`。
pub(super) fn installed_version(key: &str) -> Option<String>;
```

`step` 目前是 `install.rs` 的私有函式。子模組可以存取上層的私有項目，所以 `use super::step` 可以直接用。如果編譯器要求，改成 `pub(super)` 也可以，不要做其他改動。

#### `observe` 的內容

照下列順序讀，錯誤的轉換與現在的 `check`、`install_with` 相同：

1. `key_there = registry::key_exists(uninstall_key).map_err(step("檢查是否已經安裝"))?`
2. `listed = key_there && registry::read_value(uninstall_key, "DisplayName").map_err(step("檢查是否已經安裝"))?.is_some()`。`key_there` 是 `false` 時不讀。
3. `registry_version = if key_there { installed_version(uninstall_key) } else { None }`
4. `journal_there`：`fs::symlink_metadata(journal_path)`，`Ok` 是 `true`，`NotFound` 是 `false`，其他錯誤回傳 `step("檢查是否已經安裝")(e)`。
5. `runs = if journal_there { journal::read(journal_path).ok() } else { None }`

現在 `check` 先讀日誌、後讀登錄表，`install_with` 先讀登錄表、後讀日誌。統一成上面的順序。兩者都只讀，順序不影響結果，只影響同時有兩個錯誤時回報哪一個。

#### `assume_cleaned` 的內容

這段規則從現在的 `check` 搬過來：

```rust
let finished = observed.runs.as_deref().is_some_and(journal::is_finished);
let previous_unfinished = marker && !finished;
if !previous_unfinished {
    return (observed, false);
}
// 安裝時會把最後面沒 commit 的段還原掉：去掉回滾完的段，再去掉最後面沒 commit 的段。
let mut live: Vec<Run> = observed
    .runs
    .as_deref()
    .map(|runs| journal::live_runs(runs).cloned().collect())
    .unwrap_or_default();
while live.last().is_some_and(|r| !r.committed) {
    live.pop();
}
let after = if live.is_empty() {
    // 第一次安裝就沒裝完：還原後登錄表和日誌都不在。
    Observed { key_there: false, listed: false, registry_version: None, journal_there: false, runs: None }
} else {
    // 前面裝好的段還在：當成裝過。版本以日誌為準，不讀登錄表（登錄表還是沒裝完那段寫的）。
    Observed { key_there: true, listed: true, registry_version: None, journal_there: true, runs: Some(live) }
};
(after, true)
```

#### `classify` 的內容

```rust
let finished = observed.runs.as_deref().is_some_and(journal::is_finished);
if !observed.listed && observed.journal_there && finished {
    return Situation::UninstallUnfinished;
}
if !observed.key_there && !observed.journal_there {
    return Situation::Fresh;
}
let recognized = observed
    .runs
    .as_ref()
    .and_then(|all| {
        let installed = uninstall::installed(env, all).ok()?;
        let last = installed.runs.last()?;
        (last.begin.app_id == app_id).then_some((installed, all.len()))
    });
match recognized {
    Some((installed, total)) => Situation::Recognized { installed, total },
    None => Situation::Unrecognized,
}
```

`classify` 不檢查安裝目錄是不是這次要裝的位置，那是 `install_with` 自己的事（見下面第 3 節）。

#### `installed_version`

把 `install.rs` 的 `installed_version` 原封不動搬過來，改成 `pub(super)`，`install.rs` 的原本那份刪除。

### 2. 改 `check`

`check` 從 `let marker = …` 到 `let (installed, kind, version_order, install_dir) = match …` 之前的判斷改成：

```rust
let marker = pending::read(env, &app_id).map_err(InstallError::PendingCorrupt)?;
let observed = state::observe(&uninstall_key, &journal_path)?;
// 撞名時「日誌記錄過的安裝目錄」要用還原之前的全部段，所以先記下來。
let ours: Vec<PathBuf> = observed
    .runs
    .as_deref()
    .map(|runs| runs.iter().map(|r| r.begin.install_dir.clone()).collect())
    .unwrap_or_default();
let (observed, previous_unfinished) = state::assume_cleaned(observed, marker.is_some());
let situation = state::classify(env, &app_id, &observed);
```

接著把 `situation` 對應成 `(installed, kind, version_order, install_dir)`：

| `situation` | `installed` | `kind` | `version_order` | `install_dir` |
|---|---|---|---|---|
| `Fresh` 或 `UninstallUnfinished` | `None` | `Kind::Fresh` | `None` | 預設位置 `env.programs_dir.join(&manifest.folder_name)` |
| `Recognized { installed, .. }` | `Some(Installed { version: Some(last.app_version) })` | 依 `version::compare(&manifest.app_version, &last.app_version)`：`Newer` 或 `Unknown` 是 `Upgrade { from }`，`Same` 是 `Reinstall`，`Older` 是 `Downgrade { from }` | `Some(order)` | `last.install_dir` |
| `Unrecognized` | `Some(Installed { version: observed.registry_version.clone() })` | `Kind::Unrecognized` | `None` | 預設位置 |

`last` 是 `installed.runs` 最後一段的 `begin`，`from` 是 `last.app_version` 的複本。這張表與現在的程式結果相同。

撞名的判斷不變，`ours` 改用上面記下的值：

```rust
let conflict = if kind == Kind::Fresh { find_conflict(env, &manifest, &ours) } else { None };
```

刪除 `check` 裡原本的 `journal_there`、`runs`、`finished`、`counted`、`key_there`、`listed`、舊的 `installed` 與 `recognized` 計算。

### 3. 改 `install_with` 的第 2 步

從 `let key_there = registry::key_exists(…)` 到「已經裝過」那段 `if key_there || journal_there { … }` 結束，改成：

```rust
let mut observed = state::observe(&uninstall_key, &journal_path)?;
let mut situation = state::classify(env, &app_id, &observed);
if let state::Situation::UninstallUnfinished = situation {
    // 「設定 → 應用程式」看不到它、日誌卻是完整的一次安裝：
    // 上次解除安裝拆到登錄表之後停了（任務單 013），先接著收完。
    log("上次解除安裝沒做完，先接著收拾");
    let done = uninstall::uninstall(env, &journal_path)
        .map_err(InstallError::PreviousUninstallIncomplete)?;
    log(&format!(
        "收拾完了（留下 {} 個改過的檔案、{} 個資料夾）",
        done.kept_files.len(),
        done.kept_dirs.len()
    ));
    observed = state::observe(&uninstall_key, &journal_path)?;
    situation = state::classify(env, &app_id, &observed);
}
// 已經裝過：日誌認得、而且就是裝在這個安裝目錄，就是升級、重新安裝或降版（ADR-0013 第 1 點）。
// 認不得（只有登錄表、日誌讀不懂或對不起來、裝在別的資料夾）照舊擋下來。
let prior = match situation {
    state::Situation::Fresh => None,
    state::Situation::Recognized { installed, total }
        if installed.roots.check_is_install_dir(install_dir).is_ok() =>
    {
        Some(Prior { runs: installed.runs, total })
    }
    state::Situation::Recognized { .. }
    | state::Situation::Unrecognized
    | state::Situation::UninstallUnfinished => {
        log("這個程式已經安裝了，什麼都不做");
        return Err(InstallError::AlreadyInstalled {
            version: observed.registry_version.clone(),
        });
    }
};
```

- `uninstall::uninstall` 成功時會刪掉日誌，所以第二次 `classify` 不會再回傳 `UninstallUnfinished`。萬一還是回傳，照上面的寫法當成已經安裝而擋下，不會無限重試。
- 原本 `prior` 是 `let mut prior = None;`，改成上面的 `let prior = match …`。

第 3 步「檢查安裝目錄」裡，日誌說裝過、安裝資料夾卻不在的分支原本寫：

```rust
let version = if key_there { installed_version(&uninstall_key) } else { None };
```

改成 `let version = observed.registry_version.clone();`，結果相同。

刪除 `recognize_prior` 和 `is_finished_install`。如果刪除後還有其他地方用到它們，停下來回報。

### 4. 測試

`install/tests.rs` 的 `升級要查的檔案_清單正確` 原本呼叫 `recognize_prior`。在 `install/tests.rs` 新增一個測試用的輔助函式取代它，然後把那一行改成呼叫這個函式，斷言不改：

```rust
/// 照 `install_with` 的方式從日誌認出上一次的安裝。認不得就 panic。
fn prior_of(s: &Setup) -> Prior {
    let roots = AllowedRoots::for_run(&s.t.env, &s.dir, APP_ID).unwrap();
    let observed = state::observe(&roots.uninstall_key(), &journal_path(s)).unwrap();
    match state::classify(&s.t.env, APP_ID, &observed) {
        state::Situation::Recognized { installed, total } => Prior { runs: installed.runs, total },
        _ => panic!("日誌應該認得"),
    }
}
```

`Setup`、`journal_path`、`APP_ID` 是檔案裡既有的名稱。如果 `install/tests.rs` 存取不到 `state` 或 `Prior`，在 `tests.rs` 開頭用 `use super::state;` 等方式引入，不要改 `state` 的可見度以外的東西。

新增 `crates/stub/src/install/state/tests.rs`（`state.rs` 結尾加 `#[cfg(test)] mod tests;`），測試 `assume_cleaned` 與 `classify` 的每一條路徑。`Observed` 直接用結構字面值建立，不碰登錄表。`runs` 需要的 `Run` 用 `journal::JournalWriter` 寫到 `TestEnv` 的暫存資料夾再用 `journal::read` 讀回；如果 `journal/tests.rs` 已有可共用的輔助函式，可以參考它的寫法，但不要改 `journal/tests.rs`。`Recognized` 的情境需要 `uninstall::installed` 通過，所以 `run_begin` 的 `install_dir` 要放在 `t.env.programs_dir` 底下、`app_id` 用 32 個小寫十六進位字元。

| 測試名稱 | `Observed`（沒提到的欄位：`false` 或 `None`） | 其他輸入 | 預期 |
|---|---|---|---|
| `都不在_是第一次` | 全部 `false`／`None` | | `Fresh` |
| `只有登錄表_認不得` | `key_there`、`listed` 是 `true`，`registry_version` 是 `Some("1.0")` | | `Unrecognized` |
| `日誌讀不懂_認不得` | `journal_there` 是 `true`，`runs` 是 `None` | | `Unrecognized` |
| `日誌完整_機碼不在_解除安裝沒做完` | `journal_there` 是 `true`，`runs` 是一段已 commit 的安裝 | | `UninstallUnfinished` |
| `日誌完整_機碼在但沒有_DisplayName_解除安裝沒做完` | 同上，再加 `key_there` 是 `true`、`listed` 是 `false` | | `UninstallUnfinished` |
| `日誌完整_登錄表在_認得` | `key_there`、`listed`、`journal_there` 是 `true`，`runs` 是一段已 commit 的安裝 | `app_id` 與日誌相同 | `Recognized`，`total` 是 1 |
| `回滾完的段_算進總段數` | 同上，但 `runs` 是「一段已 commit」接著「一段 abort」 | | `Recognized`，`installed.runs` 只有 1 段，`total` 是 2 |
| `別的_App_ID_認不得` | 同 `日誌完整_登錄表在_認得` | `app_id` 換成另一個 32 字元的值 | `Unrecognized` |
| `最後一段沒_commit_認不得` | `key_there`、`listed`、`journal_there` 是 `true`，`runs` 是「一段已 commit」接著「一段沒 commit」 | | `Unrecognized` |
| `沒有標記_照原樣` | 任一 `Observed` | `marker` 是 `false` | 回傳的 `Observed` 與輸入相同，第二個值是 `false` |
| `有標記_日誌都完成_照原樣` | `runs` 是一段已 commit | `marker` 是 `true` | 與輸入相同，第二個值是 `false` |
| `有標記_第一段沒裝完_當成都不在` | `key_there`、`listed`、`journal_there` 是 `true`，`registry_version` 是 `Some("2.0")`，`runs` 是一段沒 commit | `marker` 是 `true` | 回傳的 `Observed` 全部是 `false`／`None`，第二個值是 `true` |
| `有標記_升級沒裝完_留下前面的段` | 同上，但 `runs` 是「一段已 commit」接著「一段沒 commit」 | `marker` 是 `true` | `key_there`、`listed`、`journal_there` 是 `true`，`registry_version` 是 `None`，`runs` 只有第一段，第二個值是 `true` |
| `有標記_日誌讀不懂_當成都不在` | `journal_there` 是 `true`，`runs` 是 `None` | `marker` 是 `true` | 全部 `false`／`None`，第二個值是 `true` |

`Observed` 已經實作 `PartialEq`，可以直接用 `assert_eq!` 比較。`Situation` 沒有實作 `Debug`，判斷是哪一種時用 `matches!` 或 `match`，例如 `assert!(matches!(classify(...), Situation::Fresh))`。不要為了測試替 `uninstall::Installed` 加上 `Debug`。

既有的 `check` 與 `install_with` 測試都不可以改斷言，它們是這張單行為不變的主要依據。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/install.rs`
- `crates/stub/src/install/state.rs`（新增）
- `crates/stub/src/install/state/tests.rs`（新增）
- `crates/stub/src/install/tests.rs`（只改 `升級要查的檔案_清單正確` 與新增 `prior_of`）
- `docs/tasks/m5/075-install-state.md`（這張單，做完填「結果」一節）

撞名時的名稱（`conflict_candidates`、`is_free`、`find_conflict`）留在 `install.rs`，這張單不搬。`main.rs` 的 `Kind`、`ui` 的 `InstallKind` 也不改。

## 做完長什麼樣子

- `install.rs` 裡不再有 `recognize_prior`、`is_finished_install`、`installed_version`。
- `registry::key_exists(&uninstall_key)` 和 `read_value(&uninstall_key, "DisplayName")` 只出現在 `state.rs`。
- `check` 和 `install_with` 判斷「裝過沒、認不認得」都經過 `state::classify`。
- 既有測試全部通過，斷言沒有改。新測試全部通過。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
```

stub 的測試約需 5 到 7 分鐘，不要平行執行。

## 審查重點

- `check` 回傳的 `installed`、`kind`、`version_order`、`install_dir`、`previous_unfinished`、`conflict` 在每一種情況都與原本相同，特別是有未完成標記時。
- `conflict` 的 `ours` 仍然使用還原之前的全部段。
- `install_with` 在接著解除安裝之後重新讀現況，擋下時的 `version` 與原本相同。
- `install_with` 沒有在 `cleanup_previous` 之前讀現況。
- `state.rs` 沒有任何寫入。

## 不要做的事

- 不要改 `cleanup_previous`、`roll_back`、`run_steps`、`run_upgrade`，那是任務單 076 的範圍。
- 不要改 `uninstall.rs`、`main.rs`、`ui/`。
- 不要改既有測試的斷言。
- 不要加 `#[allow(...)]`。
- 不要 commit。Opus 審查後才 commit。

## 回報

做完在下面「結果」一節寫出以下內容：

- 改了哪些地方，以及四個指令的結果（通過的測試數量）。
- `step`、`Prior`、`state` 的可見度有沒有調整。
- 單子沒有寫到、自己判斷的地方，逐項列出。

## 結果

### 改了什麼

- 新增 `crates/stub/src/install/state.rs`，內容是 `Observed`、`Situation`、`observe`、`assume_cleaned`、`classify`、`installed_version`，與單子的簽章相同。
- `install.rs` 的 `check` 與 `install_with` 第 2 步改成呼叫 `state::observe`、`state::classify`（`check` 另外呼叫 `state::assume_cleaned`）。`install_with` 第 3 步日誌說裝過、資料夾卻不在的分支，改用 `observed.registry_version`。
- 刪除 `install.rs` 的 `recognize_prior`、`is_finished_install`、`installed_version`，刪除後沒有其他地方使用。
- 新增 `state/tests.rs`，共 14 個測試，名稱與單子的表相同。
- `install/tests.rs` 新增 `prior_of`，`升級要查的檔案_清單正確` 改呼叫它，斷言沒有改。

### 四個指令

- `cargo fmt --check`：通過。
- `cargo clippy --all-targets --locked -- -D warnings`：通過。
- `cargo test --locked --workspace --exclude stub`：全部通過（72、12、72、61、7 個，另有 0 個的測試檔）。
- `cargo test --locked -p stub -- --test-threads=1`：334 個通過（含新增的 14 個），另有 28、1、6 個通過，沒有失敗。

### 可見度

`step`、`Prior`、`state` 的可見度都沒有調整。子模組直接存取上層的私有項目，編譯沒有問題。

### 自行判斷的地方

- `state/tests.rs` 沒有用 `JournalWriter` 寫檔再讀回，而是直接以結構字面值建立 `Run`（欄位都是公開的）。`uninstall::installed` 只看 `Run` 的內容，不讀檔案，所以結果相同，而且不需要暫存日誌檔。
- `check` 的 `Recognized` 分支以 `installed.runs[installed.runs.len() - 1]` 取最後一段，沿用原本程式的寫法。

### 審查

Opus 逐行審查了 diff，並在本機重跑四個指令，全部通過（stub 本體 334 個測試）。審查時逐一對照了下列情況，結果都與原本相同：沒裝過、只有登錄表、日誌讀不懂、日誌認得但安裝目錄不同、上次解除安裝拆到登錄表之後停了、有未完成標記而且第一段沒裝完、有未完成標記而且升級那段沒裝完。`check` 的 `conflict` 仍然使用還原之前的全部段。`install_with` 在 `cleanup_previous` 之後才讀現況，擋下時回報的版本仍然是登錄表的 `DisplayVersion`。

唯一的差別是，有未完成標記時 `check` 現在也會讀登錄表。這只會影響讀登錄表失敗時回報哪一個錯誤，判斷結果不變，單子已經說明接受這一點。測試直接以結構字面值建立 `Run`，不寫日誌檔，`uninstall::installed` 只看內容，所以結果相同。
