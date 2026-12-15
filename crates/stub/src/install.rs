//! 完整的安裝流程（任務單 009）：把檔案、登錄表、捷徑串起來，失敗就回滾。
//!
//! 順序（ADR-0002、ADR-0007）：
//! 1. 先收拾上次沒做完的（有未完成標記就照日誌還原）。
//! 2. 已經裝過同一個程式就擋下來，什麼都不做。
//! 3. 檢查安裝目錄。
//! 4. 寫未完成標記。
//! 5. 建安裝目錄（不存在的話）。
//! 6. 建解除安裝資料夾（ADR-0009）。
//! 7. 開始日誌（放在解除安裝資料夾裡）。
//! 8. 寫所有檔案。
//! 9. 寫 uninstall.exe（放在解除安裝資料夾裡）。
//! 10. 寫登錄表的解除安裝資訊。
//! 11. 建開始功能表捷徑。
//! 12. commit。
//! 13. 刪未完成標記（最後一步）。
//!
//! 除了未完成標記、安裝目錄、解除安裝資料夾（它們在日誌之前，ADR-0007、ADR-0009），
//! 所有有副作用的動作都先記日誌再做。
//!
//! 升級、重新安裝、降版（任務單 058，ADR-0013）：日誌已經是完整的一次安裝、而且裝在 `Check` 給的
//! 安裝目錄時，不擋下來，改接在同一份日誌後面開新的一段，只寫有變的檔案（見 [`run_upgrade`]）。
//! 失敗或取消只還原這一段，寫一行 `abort`，日誌留著。commit 之後做收尾（任務單 059，見 [`finish`]）：
//! 刪掉用不到的備份和空資料夾，使用者改過的舊檔改名留在原資料夾。
//!
//! 畫面用的（任務單 017）：[`check`] 唯讀地看一眼要裝什麼、是不是裝過了；
//! [`install_watched`] 一邊裝一邊回報進度，可以中途取消。取消跟一般失敗走同一條回滾。

use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use payload::{Manifest, Payload, PayloadError};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_OPTION_NON_VOLATILE, RegCloseKey, RegCreateKeyExW,
};
use windows::core::HSTRING;

use crate::env::Env;
use crate::journal::{self, JournalWriter, Op, Run, RunBegin, RunScope};
use crate::ops::files::{self, Backups, FileInstaller, Recorded, Upgrade};
use crate::ops::registry::{self, RegistryWriter};
use crate::ops::shortcut::{create_shortcut, shortcut_path};
use crate::pending::{self, Marker, PendingError};
use crate::roots::{AllowedRoots, Reject, backup_dir_name, uninstall_dir};
use crate::undo::{
    Mode, Outcome, Report, remove_install_dir_if_ours, remove_uninstall_dir_if_empty, undo,
};
use crate::uninstall::{self, UninstallError};
use crate::version::{self, VersionOrder};

mod finish;

#[cfg(test)]
pub(crate) mod tests;

/// 手動測試用的機碼一定要在這個前綴底下。
pub const TEST_REG_PREFIX: &str = r"Software\DewTest\";

/// uninstall.exe 的檔名（放在解除安裝資料夾裡，ADR-0009）。
pub const UNINSTALL_EXE: &str = "uninstall.exe";

/// 打包時放的圖示存在解除安裝資料夾的檔名，解除安裝畫面優先用它（任務單 026）。
pub const ICON_PNG: &str = "icon.png";

/// 裝好了。
#[derive(Debug)]
pub struct InstallReport {
    pub install_dir: PathBuf,
    pub main_exe: PathBuf,
    pub shortcut: PathBuf,
    /// 清單裡的檔案數和總大小（不含 uninstall.exe）。
    pub files: usize,
    pub bytes: u64,
    /// 有收拾上次沒完成的安裝（或只是清掉一個沒用的標記）就是 `Some`。
    pub previous_cleanup: Option<Report>,
    /// 升級時使用者改過、已經改名留在原資料夾的檔案。
    pub kept_beside: Vec<PathBuf>,
    /// 升級收尾時刪不掉、留在備份暫存資料夾的東西。下次執行安裝檔時會再處理。
    pub left_behind: Vec<PathBuf>,
    /// 裝好了但有小問題（例如最後刪不掉標記）。
    pub warnings: Vec<String>,
}

type BoxErr = Box<dyn std::error::Error + Send + Sync>;

#[derive(Debug)]
pub enum InstallError {
    /// 讀安裝檔的負載失敗。
    Payload(PayloadError),
    /// 這個 exe 後面沒有負載。
    NoPayload,
    /// 未完成標記讀不懂：不猜，不刪標記，不繼續。
    PendingCorrupt(PendingError),
    /// 標記和日誌對不起來（例如日誌裡有別的 run）：不動。
    PendingMismatch(String),
    /// 收拾上次的安裝時有項目沒拆掉：日誌和標記都留著。
    PreviousCleanupIncomplete { report: Report },
    /// 已經裝過同一個程式（M1 直接擋）。
    AlreadyInstalled { version: Option<String> },
    /// 使用者取消了。還沒動手就取消時直接回這個；動手之後取消一律包在
    /// `RolledBack` / `RollbackIncomplete` 的 `cause` 裡。用 [`InstallError::is_cancelled`] 判斷。
    Cancelled,
    /// 上次解除安裝沒做完，這次接著收也沒收乾淨：不裝。
    PreviousUninstallIncomplete(UninstallError),
    /// 安裝目錄不被允許。
    Roots(Reject),
    /// 安裝目錄已經存在而且不是空的（或根本不是資料夾）。
    DirNotEmpty { path: PathBuf },
    /// 某一步失敗。
    Step { step: &'static str, source: BoxErr },
    /// 失敗後已經還原乾淨。
    RolledBack {
        cause: Box<InstallError>,
        report: Report,
    },
    /// 失敗後還原沒拆乾淨，標記留著，下次開安裝檔會再試一次。
    RollbackIncomplete {
        cause: Box<InstallError>,
        report: Report,
        note: Option<String>,
    },
    /// 有程式開著這次升級要取代或搬走的檔案（程式名稱，不重複）。什麼都還沒寫。
    InUse { apps: Vec<String> },
}

impl fmt::Display for InstallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Payload(e) => write!(f, "讀安裝檔的內容失敗：{e}"),
            Self::NoPayload => f.write_str("這個檔案後面沒有要安裝的內容"),
            Self::PendingCorrupt(e) => {
                write!(f, "上次安裝留下的紀錄讀不懂，為了安全先不動：{e}")
            }
            Self::PendingMismatch(why) => {
                write!(f, "上次安裝留下的紀錄對不起來，為了安全先不動：{why}")
            }
            Self::PreviousCleanupIncomplete { report } => write!(
                f,
                "上次沒裝完的東西沒有清乾淨（{} 項沒拆掉），下次會再試一次",
                report.problems().count()
            ),
            Self::AlreadyInstalled { version } => match version {
                Some(v) => write!(f, "這個程式已經安裝了（版本 {v}）"),
                None => f.write_str("這個程式已經安裝了"),
            },
            Self::Cancelled => f.write_str("已取消安裝"),
            Self::PreviousUninstallIncomplete(e) => {
                write!(f, "上次解除安裝沒做完，接著收拾也沒成功：{e}")
            }
            Self::Roots(r) => write!(f, "安裝位置不被允許：{r}"),
            Self::DirNotEmpty { path } => {
                write!(f, "安裝資料夾不是空的或不是資料夾：{}", path.display())
            }
            Self::Step { step, source } => write!(f, "{step}失敗：{source}"),
            Self::RolledBack { cause, .. } => {
                write!(f, "安裝失敗，已經還原：{cause}")
            }
            Self::RollbackIncomplete {
                cause,
                report,
                note,
            } => {
                write!(
                    f,
                    "安裝失敗，而且還原沒有拆乾淨（{} 項沒拆掉，下次開安裝檔會再試一次）：{cause}",
                    report.problems().count()
                )?;
                if let Some(n) = note {
                    write!(f, "；{n}")?;
                }
                Ok(())
            }
            Self::InUse { apps } => {
                write!(f, "有程式正在使用要更新的檔案：{}", apps.join("、"))
            }
        }
    }
}

impl InstallError {
    /// 是不是使用者取消的（不管有沒有還原乾淨）。
    pub fn is_cancelled(&self) -> bool {
        match self {
            Self::Cancelled => true,
            Self::RolledBack { cause, .. } | Self::RollbackIncomplete { cause, .. } => {
                matches!(**cause, Self::Cancelled)
            }
            _ => false,
        }
    }
}

impl std::error::Error for InstallError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Payload(e) => Some(e),
            Self::PendingCorrupt(e) => Some(e),
            Self::Roots(e) => Some(e),
            Self::Step { source, .. } => Some(source.as_ref()),
            Self::RolledBack { cause, .. } | Self::RollbackIncomplete { cause, .. } => {
                Some(cause.as_ref())
            }
            _ => None,
        }
    }
}

fn step<E>(name: &'static str) -> impl FnOnce(E) -> InstallError
where
    E: std::error::Error + Send + Sync + 'static,
{
    move |e| InstallError::Step {
        step: name,
        source: Box::new(e),
    }
}

fn step_msg(name: &'static str, msg: impl Into<String>) -> InstallError {
    InstallError::Step {
        step: name,
        source: Box::new(io::Error::other(msg.into())),
    }
}

/// 只有測試才有欄位：故意失敗、模擬當機。
#[derive(Default)]
struct Hooks {
    /// 第 N 次（從 0 數）`JournalWriter::record` 失敗。
    #[cfg(test)]
    fail_record_at: Option<usize>,
    /// 在這個停靠點失敗，名稱見 `run_steps`。
    #[cfg(test)]
    fail_point: Option<&'static str>,
    /// 失敗後什麼都不收，模擬程式被殺掉。
    #[cfg(test)]
    crash: bool,
    /// 檔案分批的大小；測試用小批次，讓日誌被切成好幾批。
    #[cfg(test)]
    batch_files: Option<usize>,
    /// 走到這個停靠點時把取消旗標設起來（模擬使用者剛好在這時按關閉）。
    #[cfg(test)]
    cancel_at: Option<&'static str>,
    /// 進度回報的節流間隔；`None` 用 [`REPORT_EVERY`]。
    #[cfg(test)]
    report_every: Option<Duration>,
    /// 升級時，在某個停靠點的第 N 個（從 0 數）失敗，例如 `("after_backup", 1)`。
    /// 停靠點名稱見 [`files::Upgrade::gate`]。
    #[cfg(test)]
    fail_nth: Option<(&'static str, usize)>,
    /// 升級時，走到某個停靠點的第 N 個時把取消旗標設起來。
    #[cfg(test)]
    cancel_nth: Option<(&'static str, usize)>,
    /// 跳過「有沒有程式開著」的檢查：模擬檢查完到真的動手之間才被開起來。
    #[cfg(test)]
    skip_in_use_check: bool,
}

/// 測試停靠點：`Hooks` 指定在這裡失敗就回傳錯誤。
fn point(hooks: &Hooks, name: &'static str) -> Result<(), InstallError> {
    #[cfg(test)]
    if hooks.fail_point == Some(name) {
        return Err(step_msg(name, "測試用的故意失敗"));
    }
    let _ = (hooks, name);
    Ok(())
}

/// 升級時檔案那邊的停靠點（`n` 是第幾個）：取消了就停，再看測試要不要在這裡失敗。
/// 測試的 `fail_point`、`cancel_at` 對同名停靠點的每一個都有效，`fail_nth`、`cancel_nth` 只指定那一個。
fn gate_point(
    hooks: &Hooks,
    cancel: &AtomicBool,
    name: &'static str,
    n: usize,
) -> Result<(), files::InstallError> {
    #[cfg(test)]
    {
        if hooks.cancel_at == Some(name) || hooks.cancel_nth == Some((name, n)) {
            cancel.store(true, Ordering::Release);
        }
        if cancel.load(Ordering::Acquire) {
            return Err(files::InstallError::Stopped);
        }
        if hooks.fail_point == Some(name) || hooks.fail_nth == Some((name, n)) {
            return Err(files::InstallError::Interrupted {
                why: format!("測試在 {name} 第 {n} 個故意失敗"),
            });
        }
        Ok(())
    }
    #[cfg(not(test))]
    {
        let _ = (hooks, name, n);
        if cancel.load(Ordering::Acquire) {
            return Err(files::InstallError::Stopped);
        }
        Ok(())
    }
}

fn report_every(hooks: &Hooks) -> Duration {
    #[cfg(test)]
    if let Some(d) = hooks.report_every {
        return d;
    }
    let _ = hooks;
    REPORT_EVERY
}

fn crashing(hooks: &Hooks) -> bool {
    #[cfg(test)]
    {
        hooks.crash
    }
    #[cfg(not(test))]
    {
        let _ = hooks;
        false
    }
}

/// 一次安裝的共用資料。
struct Ctx<'a> {
    env: &'a Env,
    exe: &'a Path,
    install_dir: &'a Path,
    payload: &'a Payload,
    roots: &'a AllowedRoots,
    hooks: &'a Hooks,
    log: &'a mut dyn FnMut(&str),
    report: Reporter<'a>,
    cancel: &'a AtomicBool,
    /// 升級、重新安裝、降版時，日誌裡已經裝好的那幾段；第一次安裝是 `None`。
    prior: Option<&'a Prior>,
}

/// 升級開始前讀到的日誌。
struct Prior {
    /// 跳過回滾完的段，每一段都已經 commit（`uninstall::installed` 的結果）。
    runs: Vec<Run>,
    /// 日誌裡全部的段數（含回滾完的）。這次的新一段會是第 `total` 段（從 0 數），回滾靠它找到自己那段。
    total: usize,
}

impl Ctx<'_> {
    fn manifest(&self) -> &Manifest {
        self.payload.manifest()
    }

    fn uninstall_dir(&self) -> PathBuf {
        uninstall_dir(self.env, &self.manifest().app_id)
    }

    fn journal_path(&self) -> PathBuf {
        self.uninstall_dir().join(journal::FILE_NAME)
    }

    fn say(&mut self, msg: &str) {
        (self.log)(msg);
    }

    /// 停靠點：取消了就停（回滾由呼叫的人做），再看測試要不要在這裡失敗。
    /// commit 之後的 `after_commit` 不走這裡：已經裝好了，不理會取消。
    fn stop_point(&self, name: &'static str) -> Result<(), InstallError> {
        #[cfg(test)]
        if self.hooks.cancel_at == Some(name) {
            self.cancel.store(true, Ordering::Release);
        }
        if self.cancel.load(Ordering::Acquire) {
            return Err(InstallError::Cancelled);
        }
        point(self.hooks, name)
    }
}

/// 安裝進度。`total_bytes` 是清單裡所有檔案的大小加總（不含 uninstall.exe）。
/// `done_bytes` 只增不減；等於 `total_bytes` 的那一次只會在全部做完（commit）之後出現。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    pub done_bytes: u64,
    pub total_bytes: u64,
}

/// 進度回報最快多久一次。畫面一秒 60 格，再快也看不出來，只會塞爆訊息佇列。
pub const REPORT_EVERY: Duration = Duration::from_millis(16);

/// 把檔案那邊每一塊都來的回報節流成最多每 [`REPORT_EVERY`] 一次。
struct Reporter<'a> {
    f: &'a mut dyn FnMut(Progress),
    total: u64,
    every: Duration,
    last_at: Option<Instant>,
    last_done: Option<u64>,
}

impl Reporter<'_> {
    /// 寫檔案途中：沒變、離上次太近、或已經到 100%（留給 [`Reporter::finish`]）就不報。
    fn during(&mut self, done: u64) {
        if done >= self.total || self.last_done.is_some_and(|d| done <= d) {
            return;
        }
        let now = Instant::now();
        if self
            .last_at
            .is_some_and(|t| now.duration_since(t) < self.every)
        {
            return;
        }
        self.last_at = Some(now);
        self.last_done = Some(done);
        (self.f)(Progress {
            done_bytes: done,
            total_bytes: self.total,
        });
    }

    /// 全部做完：報 100%。
    fn finish(&mut self) {
        self.last_done = Some(self.total);
        (self.f)(Progress {
            done_bytes: self.total,
            total_bytes: self.total,
        });
    }
}

/// 這次做到哪了；失敗要回滾時需要。
#[derive(Default)]
struct Made {
    /// 安裝目錄是這次建出來的（決定 `install_dir_created`）。升級時安裝目錄原本就在，一定是 `false`。
    created_dir: bool,
    /// 這次是升級、重新安裝或降版：值是開始前日誌裡的段數（見 [`Prior::total`]）。
    upgrade_base: Option<usize>,
}

/// 安裝。`exe` 是負載所在的安裝檔。
pub fn install(env: &Env, exe: &Path, install_dir: &Path) -> Result<InstallReport, InstallError> {
    install_logged(env, exe, install_dir, &mut |_| {})
}

/// 跟 [`install`] 一樣，每一步用 `log` 回報一行。
pub fn install_logged(
    env: &Env,
    exe: &Path,
    install_dir: &Path,
    log: &mut dyn FnMut(&str),
) -> Result<InstallReport, InstallError> {
    let cancel = AtomicBool::new(false);
    install_with(
        env,
        exe,
        install_dir,
        &Hooks::default(),
        log,
        &mut |_| {},
        &cancel,
    )
}

/// 給畫面用的安裝：`progress` 收進度（見 [`Progress`]，已經節流過），
/// `cancel` 被別的執行緒設成 `true` 就盡快停下來並回滾。
///
/// 取消的結果用 [`InstallError::is_cancelled`] 判斷：還沒動手是 `Cancelled`，
/// 動手之後是 `RolledBack { cause: Cancelled }`（或沒拆乾淨的 `RollbackIncomplete`）。
/// commit 之後就不理會取消，照樣回傳成功。
pub fn install_watched(
    env: &Env,
    exe: &Path,
    install_dir: &Path,
    progress: &mut dyn FnMut(Progress),
    cancel: &AtomicBool,
) -> Result<InstallReport, InstallError> {
    install_with(
        env,
        exe,
        install_dir,
        &Hooks::default(),
        &mut |_| {},
        progress,
        cancel,
    )
}

/// [`check`] 的結果。
#[derive(Debug)]
pub struct Check {
    /// 安裝檔裡的清單（名稱、版本、之後的圖示）。
    pub manifest: Manifest,
    /// 真的會裝到哪：升級、重新安裝、降版是日誌最後一段裝好的安裝目錄；
    /// 其他是預設安裝目錄 `programs_dir\<folder_name>`，撞名時仍然是預設位置，改裝的位置見 `conflict`。
    pub install_dir: PathBuf,
    /// 已經裝過就是 `Some`。`kind` 認得的話（升級、重新安裝、降版）[`install_watched`] 會接著升級，
    /// 認不得（`Kind::Unrecognized`）才回 `AlreadyInstalled`。
    pub installed: Option<Installed>,
    /// 第一次、升級、重新安裝還是降版（ADR-0013 第 1 點）。
    pub kind: Kind,
    /// 新版跟日誌裡已經裝好的版本比的結果。只有升級、重新安裝、降版有；
    /// 畫面靠它分出「比不出來」（`Kind::Upgrade` 也包含比不出來）。
    pub version_order: Option<VersionOrder>,
    /// 有上次沒裝完的東西，真的開始安裝時會先還原它。
    pub previous_unfinished: bool,
    /// 第一次安裝、預設位置又被別的資料夾使用時是 `Some`。其他情況都是 `None`。
    /// 這時 `install_dir` 仍然是預設位置，改裝的位置在 `Conflict::proposed`。
    pub conflict: Option<Conflict>,
}

/// 預設位置被別的資料夾使用時，`check` 找到的改裝位置（ADR-0013 第 6 點）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    /// 預設位置，也就是撞名的那個資料夾或檔案。
    pub existing: PathBuf,
    /// 可以改裝的位置。從撞名時的名稱開始往後加數字，試到 99 都被使用時是 `None`。
    pub proposed: Option<PathBuf>,
}

/// 已經裝過的那一份。
#[derive(Debug, PartialEq, Eq)]
pub struct Installed {
    /// 已經裝好的版本：認得日誌的話取日誌最後一段裝好的 `app_version`（登錄表誰都改得到）；
    /// 認不得日誌就退回登錄表的 `DisplayVersion`，讀不到就是 `None`。
    pub version: Option<String>,
}

/// 這次安裝是哪一種情況。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// 沒裝過（或上次沒裝完、會先還原掉；或上次解除安裝沒收完、會先收完）。
    Fresh,
    /// 新版比較新，或比不出來（畫面兩個版本號都寫、不說誰新）。`from` 是已經裝好的版本。
    Upgrade { from: String },
    /// 同一版：當成修復，覆蓋一次。
    Reinstall,
    /// 新版比較舊：畫面先警告。
    Downgrade { from: String },
    /// 裝過，但不是 Dew 正常會留下的樣子：沒有日誌只有登錄表、日誌讀不懂或對不起來。
    /// 不猜，照舊擋下來（ADR-0013 第 1 點第 3 項）。
    Unrecognized,
}

/// 唯讀地看一眼：要裝什麼、裝到哪、是不是已經裝過了。畫面一開就叫它決定要顯示哪一頁。
///
/// **不能有任何副作用**：不收拾上次的、不建資料夾、不寫登錄表。判斷規則跟
/// [`install_watched`] 開頭一樣（收拾完上次的之後會不會被擋），但真的安裝時會再檢查一次，
/// 因為使用者看畫面的期間狀態可能變了。
pub fn check(env: &Env, exe: &Path) -> Result<Check, InstallError> {
    let payload = payload::open(exe)
        .map_err(InstallError::Payload)?
        .ok_or(InstallError::NoPayload)?;
    let manifest = payload.manifest().clone();
    let app_id = manifest.app_id.clone();
    let install_dir = env.programs_dir.join(&manifest.folder_name);
    let roots = AllowedRoots::for_run(env, &install_dir, &app_id).map_err(InstallError::Roots)?;
    let uninstall_key = roots.uninstall_key();
    let journal_path = uninstall_dir(env, &app_id).join(journal::FILE_NAME);

    let marker = pending::read(env, &app_id).map_err(InstallError::PendingCorrupt)?;
    let journal_there = match fs::symlink_metadata(&journal_path) {
        Ok(_) => true,
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        Err(e) => return Err(step("檢查是否已經安裝")(e)),
    };
    // 讀不懂就是 `None`：當成認不得，不猜。
    let runs = journal_there
        .then(|| journal::read(&journal_path).ok())
        .flatten();
    let finished = runs.as_deref().is_some_and(is_finished);
    // 有標記、日誌又不是每一段都裝好：安裝會先把最後那段還原掉，判斷時當它已經不在。
    // 有標記但日誌最後一段已經 commit（收尾沒做完）：安裝只刪標記，照最後一段判斷。
    let previous_unfinished = marker.is_some() && !finished;

    // 判斷時算數的段：跳過回滾完的；有上次沒裝完的，再去掉最後面沒 commit 的那段。
    let counted: Option<Vec<Run>> = runs.as_deref().map(|runs| {
        let mut live: Vec<Run> = journal::live_runs(runs).cloned().collect();
        if previous_unfinished {
            while live.last().is_some_and(|r| !r.committed) {
                live.pop();
            }
        }
        live
    });

    let installed = if previous_unfinished {
        // 還原完之後，前面裝好的段還在的話就還算裝過。
        counted.as_ref().filter(|c| !c.is_empty()).map(|_| None)
    } else {
        let key_there = registry::key_exists(&uninstall_key).map_err(step("檢查是否已經安裝"))?;
        let listed = key_there
            && registry::read_value(&uninstall_key, "DisplayName")
                .map_err(step("檢查是否已經安裝"))?
                .is_some();
        if !listed && journal_there && finished {
            // 上次解除安裝拆到登錄表之後停了：安裝會先接著收完，不算裝過。
            None
        } else if key_there || journal_there {
            Some(
                key_there
                    .then(|| installed_version(&uninstall_key))
                    .flatten(),
            )
        } else {
            None
        }
    };

    // 認得日誌（每一段都裝好、同一個程式裝在同一個地方）才分得出是哪一種；
    // 認不得就照舊擋下來，裝到預設位置的判斷也不換。
    let recognized = counted
        .as_deref()
        .filter(|c| !c.is_empty())
        .and_then(|c| uninstall::installed(env, c).ok())
        .map(|i| i.runs[i.runs.len() - 1].begin.clone())
        .filter(|last| last.app_id == app_id);

    let (installed, kind, version_order, install_dir) = match (installed, recognized) {
        (None, _) => (None, Kind::Fresh, None, install_dir),
        (Some(_), Some(last)) => {
            let order = version::compare(&manifest.app_version, &last.app_version);
            let from = last.app_version.clone();
            let kind = match order {
                VersionOrder::Newer | VersionOrder::Unknown => Kind::Upgrade { from },
                VersionOrder::Same => Kind::Reinstall,
                VersionOrder::Older => Kind::Downgrade { from },
            };
            let installed = Installed {
                version: Some(last.app_version),
            };
            (Some(installed), kind, Some(order), last.install_dir)
        }
        (Some(version), None) => (
            Some(Installed { version }),
            Kind::Unrecognized,
            None,
            install_dir,
        ),
    };

    // 只有第一次安裝才看預設位置有沒有被別人使用。日誌記錄過的安裝目錄一律當成能裝。
    let conflict = if kind == Kind::Fresh {
        let ours: Vec<PathBuf> = runs
            .as_deref()
            .map(|runs| runs.iter().map(|r| r.begin.install_dir.clone()).collect())
            .unwrap_or_default();
        find_conflict(env, &manifest, &ours)
    } else {
        None
    };

    Ok(Check {
        manifest,
        install_dir,
        installed,
        kind,
        version_order,
        previous_unfinished,
        conflict,
    })
}

/// 撞名時依序要試的資料夾名稱：先是 `base` 本身，再往後加數字，數字最大到 99。
fn conflict_candidates(base: &str) -> Vec<String> {
    let mut names = vec![base.to_string()];
    // 結尾是「一個半形空白＋一個以上的 ASCII 數字」，而且前面的部分不是空字串時，從那個數字接著往後數。
    let numbered = base.rsplit_once(' ').and_then(|(stem, digits)| {
        let ok =
            !stem.is_empty() && !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit());
        if ok {
            digits.parse::<u32>().ok().map(|n| (stem, n))
        } else {
            None
        }
    });
    match numbered {
        Some((stem, n)) => {
            // `n` 大於或等於 99 時不再產生名稱，同時避免 `n + 1` 溢位。
            if n < 99 {
                for next in (n + 1)..=99 {
                    names.push(format!("{stem} {next}"));
                }
            }
        }
        None => {
            for next in 2..=99 {
                names.push(format!("{base} {next}"));
            }
        }
    }
    names
}

/// 比較路徑用的字串：轉成小寫、去掉結尾的 `\`。
fn path_key(path: &Path) -> String {
    path.to_string_lossy()
        .to_lowercase()
        .trim_end_matches('\\')
        .to_string()
}

/// 這個位置能不能裝：不存在，或是空資料夾。
/// `ours` 是這個 App ID 的日誌記錄過的安裝目錄，日誌記錄過的位置一律當成能裝。
fn is_free(path: &Path, ours: &[PathBuf]) -> bool {
    let key = path_key(path);
    if ours.iter().any(|p| path_key(p) == key) {
        return true;
    }
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) => return e.kind() == io::ErrorKind::NotFound,
    };
    // 符號連結與 junction 的 `is_dir` 為假（`symlink_metadata` 不跟隨連結），所以一併當成不能裝。
    if !meta.is_dir() {
        return false;
    }
    match fs::read_dir(path) {
        Ok(mut entries) => entries.next().is_none(),
        Err(_) => false,
    }
}

/// 第一次安裝時找撞名的改裝位置。預設位置能裝就回傳 `None`。
fn find_conflict(env: &Env, manifest: &Manifest, ours: &[PathBuf]) -> Option<Conflict> {
    let existing = env.programs_dir.join(&manifest.folder_name);
    if is_free(&existing, ours) {
        return None;
    }
    let existing_key = path_key(&existing);
    let proposed = conflict_candidates(&manifest.conflict_folder_name_or_default())
        .into_iter()
        .map(|name| env.programs_dir.join(name))
        .filter(|path| path_key(path) != existing_key)
        .find(|path| is_free(path, ours));
    Some(Conflict { existing, proposed })
}

/// 日誌是不是一次裝好的安裝：跳過回滾完的段，至少剩一段，而且每一段都已經 commit（任務單 054）。
fn is_finished_install(journal_path: &Path) -> bool {
    journal::read(journal_path).is_ok_and(|runs| is_finished(&runs))
}

fn is_finished(runs: &[Run]) -> bool {
    let mut live = journal::live_runs(runs).peekable();
    live.peek().is_some() && live.all(|r| r.committed)
}

/// 升級前要查的檔案：`files::upgrade_targets` 的結果，加上解除安裝資料夾裡會被取代、而且存在的檔案。
fn in_use_targets(
    env: &Env,
    install_dir: &Path,
    manifest: &Manifest,
    prior: &Prior,
) -> Vec<PathBuf> {
    let recorded = Recorded::from_runs(&prior.runs);
    let mut files = files::upgrade_targets(install_dir, manifest, &recorded);
    let udir = uninstall_dir(env, &manifest.app_id);
    let exe = udir.join(UNINSTALL_EXE);
    // 升級一律會取代解除安裝程式。
    if fs::symlink_metadata(&exe).is_ok() {
        files.push(exe);
    }
    // 新版沒有圖示時，舊圖示不會被動到，所以只在新版有圖示時才查。
    if manifest.icon_png.is_some() {
        let icon = udir.join(ICON_PNG);
        if fs::symlink_metadata(&icon).is_ok() {
            files.push(icon);
        }
    }
    files
}

fn install_with(
    env: &Env,
    exe: &Path,
    install_dir: &Path,
    hooks: &Hooks,
    log: &mut dyn FnMut(&str),
    progress: &mut dyn FnMut(Progress),
    cancel: &AtomicBool,
) -> Result<InstallReport, InstallError> {
    // 還沒動手就取消：什麼都不做。
    if cancel.load(Ordering::Acquire) {
        return Err(InstallError::Cancelled);
    }
    let payload = payload::open(exe)
        .map_err(InstallError::Payload)?
        .ok_or(InstallError::NoPayload)?;
    let app_id = payload.manifest().app_id.clone();

    // 1. 先收拾上次的。
    let previous_cleanup = cleanup_previous(env, &app_id, log)?;

    // 2. 已經裝過就擋。
    let roots = AllowedRoots::for_run(env, install_dir, &app_id).map_err(InstallError::Roots)?;
    // 解除安裝資訊機碼在，或解除安裝資料夾裡有日誌，都算裝過（ADR-0009 第 7 點）。
    let uninstall_key = roots.uninstall_key();
    let journal_path = uninstall_dir(env, &app_id).join(journal::FILE_NAME);
    let key_there = registry::key_exists(&uninstall_key).map_err(step("檢查是否已經安裝"))?;
    let journal_there = match fs::symlink_metadata(&journal_path) {
        Ok(_) => true,
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        Err(e) => return Err(step("檢查是否已經安裝")(e)),
    };
    // 「設定 → 應用程式」看不到它（機碼不在，或 DisplayName 已經拆掉）、日誌卻是完整的一次安裝：
    // 上次解除安裝拆到登錄表之後停了（任務單 013），先接著收完。
    // 日誌沒 commit 或讀不懂就照舊當成裝過，不猜。
    let listed = key_there
        && registry::read_value(&uninstall_key, "DisplayName")
            .map_err(step("檢查是否已經安裝"))?
            .is_some();
    let (key_there, journal_there) =
        if !listed && journal_there && is_finished_install(&journal_path) {
            log("上次解除安裝沒做完，先接著收拾");
            let done = uninstall::uninstall(env, &journal_path)
                .map_err(InstallError::PreviousUninstallIncomplete)?;
            log(&format!(
                "收拾完了（留下 {} 個改過的檔案、{} 個資料夾）",
                done.kept_files.len(),
                done.kept_dirs.len()
            ));
            let key_there =
                registry::key_exists(&uninstall_key).map_err(step("檢查是否已經安裝"))?;
            (key_there, false)
        } else {
            (key_there, journal_there)
        };
    // 已經裝過：日誌認得、而且就是裝在這個安裝目錄，就是升級、重新安裝或降版（ADR-0013 第 1 點）。
    // 認不得（只有登錄表、日誌讀不懂或對不起來、裝在別的資料夾）照舊擋下來。
    let mut prior = None;
    if key_there || journal_there {
        if journal_there {
            prior = recognize_prior(env, &journal_path, &app_id, install_dir);
        }
        if prior.is_none() {
            let version = if key_there {
                installed_version(&uninstall_key)
            } else {
                None
            };
            log("這個程式已經安裝了，什麼都不做");
            return Err(InstallError::AlreadyInstalled { version });
        }
    }

    // 3. 檢查安裝目錄。
    match fs::symlink_metadata(install_dir) {
        Ok(m) if prior.is_some() => {
            // 升級：安裝目錄原本就該在。
            if !m.is_dir() {
                return Err(InstallError::DirNotEmpty {
                    path: install_dir.to_path_buf(),
                });
            }
            roots
                .check_is_install_dir(install_dir)
                .map_err(InstallError::Roots)?;
        }
        Err(e) if prior.is_some() && e.kind() == io::ErrorKind::NotFound => {
            // 日誌說裝過、資料夾卻不在了（例如上次解除安裝拆到一半）：升級不建安裝資料夾，
            // 照舊當成已經安裝，使用者要先解除安裝。
            log("日誌說已經安裝，但安裝資料夾不在，什麼都不做");
            let version = if key_there {
                installed_version(&uninstall_key)
            } else {
                None
            };
            return Err(InstallError::AlreadyInstalled { version });
        }
        Ok(m) => {
            if !m.is_dir()
                || fs::read_dir(install_dir)
                    .map_err(step("檢查安裝資料夾"))?
                    .next()
                    .is_some()
            {
                return Err(InstallError::DirNotEmpty {
                    path: install_dir.to_path_buf(),
                });
            }
            roots
                .check_is_install_dir(install_dir)
                .map_err(InstallError::Roots)?;
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(step("檢查安裝資料夾")(e)),
    }
    // 解除安裝資料夾（ADR-0009）也在動手之前先查一次：被換成 junction 之類的就什麼都不做。
    roots
        .check_is_uninstall_dir(&uninstall_dir(env, &app_id))
        .map_err(InstallError::Roots)?;
    log("安裝資料夾檢查通過");

    // 4. 升級前先查有沒有程式開著要取代或搬走的檔案（ADR-0013 第 7 點）。
    //    問不到（Restart Manager 自己失敗）就照常升級，與解除安裝的做法相同。
    if let Some(p) = &prior {
        #[cfg(test)]
        let check = !hooks.skip_in_use_check;
        #[cfg(not(test))]
        let check = true;
        if check {
            let files = in_use_targets(env, install_dir, payload.manifest(), p);
            match uninstall::in_use::who_uses(&files) {
                Ok(apps) if !apps.is_empty() => {
                    log(&format!(
                        "有程式正在使用要更新的檔案：{}，什麼都沒做",
                        apps.join("、")
                    ));
                    return Err(InstallError::InUse { apps });
                }
                Ok(_) => {}
                Err(e) => log(&format!("無法查詢是否有程式正在使用檔案（{e}），照常繼續")),
            }
        }
    }

    // 收拾上次的、檢查都做完了，還沒寫任何東西：這時取消不用回滾。
    if cancel.load(Ordering::Acquire) {
        log("已取消，什麼都沒做");
        return Err(InstallError::Cancelled);
    }

    let total = payload.manifest().total_size().unwrap_or(0);
    let mut ctx = Ctx {
        env,
        exe,
        install_dir,
        payload: &payload,
        roots: &roots,
        hooks,
        log,
        report: Reporter {
            f: progress,
            total,
            every: report_every(hooks),
            last_at: None,
            last_done: None,
        },
        cancel,
        prior: prior.as_ref(),
    };
    let mut prog = Made {
        upgrade_base: prior.as_ref().map(|p| p.total),
        ..Made::default()
    };
    match run_steps(&mut ctx, &mut prog) {
        Ok(done) => {
            // 已經 commit：從這裡開始不理會取消。
            ctx.report.finish();
            let mut warnings = Vec::new();
            let mut kept_beside = Vec::new();
            let mut left_behind = Vec::new();
            // 停靠點失敗（只有測試會）時，標記留著，但收尾照做：收尾不依賴標記有沒有刪掉。
            let mut remove_marker = true;
            if let Err(e) = point(hooks, "after_commit") {
                if crashing(hooks) {
                    return Err(e);
                }
                warnings.push(e.to_string());
                remove_marker = false;
            }
            // 升級的收尾（任務單 059）：失敗只算警告，不影響升級的結果，也不回滾。
            // 只有模擬當機時 `finish` 會回傳錯誤，這時標記要留著，所以直接回傳。
            if prior.is_some() {
                match journal::read(&ctx.journal_path()) {
                    Ok(runs) => {
                        let done = finish::finish(&runs, &roots, hooks, &mut *ctx.log)?;
                        kept_beside = done.kept_beside;
                        left_behind = done.left_behind;
                        warnings.extend(done.warnings);
                    }
                    Err(e) => {
                        let msg = format!("升級的收尾沒有做：讀回日誌失敗：{e}");
                        ctx.say(&msg);
                        warnings.push(msg);
                    }
                }
            }
            // 13. 最後一步：刪未完成標記。裝已經完成了，這步失敗只算警告。
            if remove_marker {
                match pending::remove(env, &app_id).map_err(step("刪未完成標記")) {
                    Ok(()) => ctx.say("已刪除未完成標記，安裝完成"),
                    Err(e) if crashing(hooks) => return Err(e),
                    Err(e) => warnings.push(e.to_string()),
                }
            }
            Ok(InstallReport {
                install_dir: install_dir.to_path_buf(),
                main_exe: done.main_exe,
                shortcut: done.shortcut,
                files: payload.manifest().files.len(),
                bytes: payload.manifest().total_size().unwrap_or(0),
                previous_cleanup,
                kept_beside,
                left_behind,
                warnings,
            })
        }
        Err(cause) => {
            if crashing(hooks) {
                // 模擬程式被殺掉：什麼都不收。
                return Err(cause);
            }
            Err(roll_back(&mut ctx, &prog, cause))
        }
    }
}

/// 日誌認得、可以接著升級嗎？日誌讀得懂、跳過回滾完的段之後每一段都已經 commit、
/// 同一個 App ID、同一個安裝目錄，而且那個安裝目錄就是這次要裝的位置（`Check` 給的）。
/// 任何一項不符都是 `None`，呼叫的人照舊擋下來。
fn recognize_prior(
    env: &Env,
    journal_path: &Path,
    app_id: &str,
    install_dir: &Path,
) -> Option<Prior> {
    let all = journal::read(journal_path).ok()?;
    let inst = uninstall::installed(env, &all).ok()?;
    let last = inst.runs.last()?;
    if last.begin.app_id != app_id || inst.roots.check_is_install_dir(install_dir).is_err() {
        return None;
    }
    Some(Prior {
        runs: inst.runs,
        total: all.len(),
    })
}

struct Done {
    main_exe: PathBuf,
    shortcut: PathBuf,
}

fn relative_path(base: &Path, rel: &str) -> PathBuf {
    let mut p = base.to_path_buf();
    p.extend(rel.split('/'));
    p
}

fn begin_info(ctx: &Ctx, prog: &Made) -> RunBegin {
    RunBegin {
        scope: RunScope::User,
        app_id: ctx.manifest().app_id.clone(),
        app_version: ctx.manifest().app_version.clone(),
        install_dir: ctx.install_dir.to_path_buf(),
        install_dir_created: prog.created_dir,
    }
}

fn marker_for(ctx: &Ctx, run: Option<String>) -> Marker {
    Marker {
        schema: pending::SCHEMA,
        run,
        scope: RunScope::User,
        install_dir: ctx.install_dir.to_path_buf(),
        journal: ctx.journal_path(),
    }
}

/// 步驟 4～12。失敗就直接回傳錯誤，寫日誌的 writer 隨函式結束關掉；回滾由呼叫的人做。
///
/// 測試停靠點：`after_pending`、`after_dir`、`after_uninstall_dir`、`after_begin`、`after_files`、
/// `after_uninstall_exe`、`after_icon`、`after_registry`、`before_commit`（commit 之後還有 `after_commit`）。
fn run_steps(ctx: &mut Ctx, prog: &mut Made) -> Result<Done, InstallError> {
    if let Some(prior) = ctx.prior {
        return run_upgrade(ctx, prog, prior);
    }
    #[cfg(test)]
    let hooks = ctx.hooks;
    let manifest = ctx.manifest().clone();
    let app_id = manifest.app_id.clone();

    // 4. 未完成標記（在動任何東西之前）。
    pending::write(ctx.env, &app_id, &marker_for(ctx, None)).map_err(step("寫未完成標記"))?;
    ctx.say("已寫入未完成標記");
    ctx.stop_point("after_pending")?;

    // 5. 建安裝目錄（只建最後一層）。
    //    例外：上層剛好是系統的「使用者程式」資料夾（%LOCALAPPDATA%\Programs）時，
    //    它在新電腦上可能還不存在（020 手動測試踩到），先把它建起來。它是系統資料夾，
    //    別的程式也會用，所以不記日誌、回滾也不刪；其他位置的上層照舊一定要已經存在。
    match fs::symlink_metadata(ctx.install_dir) {
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if ctx.install_dir.parent() == Some(ctx.env.programs_dir.as_path()) {
                fs::create_dir_all(&ctx.env.programs_dir).map_err(step("建程式資料夾"))?;
            }
            fs::create_dir(ctx.install_dir).map_err(step("建安裝資料夾"))?;
            prog.created_dir = true;
            ctx.say("已建立安裝資料夾");
        }
        Err(e) => return Err(step("建安裝資料夾")(e)),
    }
    ctx.stop_point("after_dir")?;

    // 6. 解除安裝資料夾：上層是本程式自己的資料夾（create_dir_all、不記日誌），
    //    `<App ID>` 這層也在日誌之前建，所以不記日誌；回滾時空了才刪。
    let udir = ctx.uninstall_dir();
    let parent = udir
        .parent()
        .ok_or_else(|| step_msg("建解除安裝資料夾", "沒有上層"))?;
    fs::create_dir_all(parent).map_err(step("建解除安裝資料夾"))?;
    ctx.roots
        .check_is_uninstall_dir(&udir)
        .map_err(InstallError::Roots)?;
    match fs::create_dir(&udir) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            // 原本就在：必須是空的資料夾（第 2 步已經確認沒有日誌）。
            let empty = fs::symlink_metadata(&udir).is_ok_and(|m| m.is_dir())
                && fs::read_dir(&udir)
                    .map_err(step("建解除安裝資料夾"))?
                    .next()
                    .is_none();
            if !empty {
                return Err(step_msg(
                    "建解除安裝資料夾",
                    format!("已經存在而且不是空的：{}", udir.display()),
                ));
            }
        }
        Err(e) => return Err(step("建解除安裝資料夾")(e)),
    }
    ctx.say("已建立解除安裝資料夾");
    ctx.stop_point("after_uninstall_dir")?;

    // 7. 開始日誌，並把 run 識別碼補進標記。
    let mut w = JournalWriter::begin(&ctx.journal_path(), begin_info(ctx, prog))
        .map_err(step("開始日誌"))?;
    #[cfg(test)]
    {
        w.fail_record_at = hooks.fail_record_at;
    }
    pending::write(
        ctx.env,
        &app_id,
        &marker_for(ctx, Some(w.run_id().to_string())),
    )
    .map_err(step("更新未完成標記"))?;
    ctx.say("日誌已開始");
    ctx.stop_point("after_begin")?;

    // 8. 檔案。每一塊都回報進度、問一次要不要取消。
    {
        let report = &mut ctx.report;
        let cancel = ctx.cancel;
        let mut watch = |done: u64| {
            report.during(done);
            !cancel.load(Ordering::Acquire)
        };
        let installer =
            FileInstaller::new(&mut w, ctx.install_dir.to_path_buf()).with_watch(&mut watch);
        #[cfg(test)]
        let installer = match hooks.batch_files {
            Some(n) => installer.with_batch(n, u64::MAX),
            None => installer,
        };
        let mut installer = installer;
        let files = ctx.payload.files().map_err(step("讀安裝內容"))?;
        let stats = installer
            .install_all(&manifest, files)
            .map_err(|e| match e {
                files::InstallError::Stopped => InstallError::Cancelled,
                e => step("寫檔案")(e),
            })?;
        let msg = format!("已寫入 {} 個檔案、{} 個資料夾", stats.files, stats.dirs);
        ctx.say(&msg);
    }
    ctx.stop_point("after_files")?;

    // 9. uninstall.exe。
    let uninstall_exe = udir.join(UNINSTALL_EXE);
    let stub_len = ctx.payload.stub_len();
    write_uninstall_exe(&mut w, ctx.exe, stub_len, &uninstall_exe)?;
    ctx.say("已寫入 uninstall.exe");
    ctx.stop_point("after_uninstall_exe")?;

    // 9b. 打包時放的圖示，給解除安裝畫面用（任務單 026）。清單沒有就不寫、不記。
    //     它在解除安裝資料夾裡，拆的時候算「入口」，跟 uninstall.exe 一起最後拆（024）。
    if let Some(png) = &manifest.icon_png {
        write_new_file(&mut w, &udir.join(ICON_PNG), png, "寫圖示")?;
        ctx.say("已寫入圖示");
    }
    ctx.stop_point("after_icon")?;

    // 10. 登錄表。
    let main_exe = relative_path(ctx.install_dir, &manifest.main_exe);
    write_registry(&mut w, ctx, &main_exe, &uninstall_exe, stub_len)?;
    ctx.say("已寫入登錄表的解除安裝資訊");
    ctx.stop_point("after_registry")?;

    // 11. 捷徑。開始功能表資料夾正式環境一定存在，測試環境不一定，這個資料夾不記日誌。
    fs::create_dir_all(&ctx.env.start_menu_dir).map_err(step("建開始功能表資料夾"))?;
    let shortcut = create_shortcut(
        &mut w,
        &ctx.env.start_menu_dir,
        &manifest.app_name,
        &main_exe,
    )
    .map_err(step("建開始功能表捷徑"))?;
    ctx.say("已建立開始功能表捷徑");
    ctx.stop_point("before_commit")?;

    // 12. commit。
    w.commit().map_err(step("寫入完成記號"))?;
    ctx.say("日誌已 commit");
    Ok(Done { main_exe, shortcut })
}

/// 舊版建立、而且之後沒有被 `remove_file` 搬走的捷徑，依第一次出現的順序。
/// `runs` 是 `Prior::runs`（已經跳過回滾完的段，每一段都已經 commit）。
fn prior_shortcuts(runs: &[Run]) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = Vec::new();
    for op in runs.iter().flat_map(|r| r.ops.iter()) {
        match op {
            Op::CreateShortcut { path } => {
                let key = files::path_key(path);
                if !found.iter().any(|p| files::path_key(p) == key) {
                    found.push(path.clone());
                }
            }
            Op::RemoveFile { path, .. } => {
                let key = files::path_key(path);
                found.retain(|p| files::path_key(p) != key);
            }
            _ => {}
        }
    }
    found
}

/// 升級、重新安裝、降版（任務單 058）。接在同一份日誌後面開新的一段，只寫有變的檔案。
///
/// 順序：
/// 1. 寫未完成標記。
/// 2. 接著寫日誌（`run_begin`，`install_dir_created` 是 `false`），把 run 識別碼補進標記。
/// 3. 記 `create_dir`，建備份暫存資料夾 `<安裝目錄>\.dew-<run>\`。
/// 4. 檔案：不存在就新建，內容一樣就跳過，其他的先記 `replace_file`、舊檔改名搬進備份、再寫新檔。
/// 5. 舊版有、新版沒有、而且使用者沒改過的檔案，記 `remove_file` 並搬進備份。
/// 6. `uninstall.exe`、`icon.png` 一律換成新的。
/// 7. 登錄表。
/// 8. 開始功能表捷徑：舊版建立的先記 `remove_file` 並搬進備份，再建立新的。新的位置已經有別的檔案時不動它。
/// 9. commit。
///
/// 測試停靠點：`after_pending`、`after_begin`、`after_backup_dir`、`before_replace`、`after_backup`、
/// `after_replace`（後三個每個取代的檔案各一次）、`after_files`、`before_remove_file`、
/// `after_remove_file`、`after_remove`、`before_replace_uninstall_exe`、`after_backup_uninstall_exe`、
/// `after_uninstall_exe`、`before_replace_icon`、`after_backup_icon`、`after_icon`、`after_registry`、
/// `before_remove_shortcut`、`after_remove_shortcut`（每個舊捷徑各一次）、
/// `before_commit`（commit 之後還有 `after_commit`）。
///
/// 這段不收尾：備份暫存資料夾和裡面的舊檔留著，commit 之後由 [`finish::finish`] 處理。
fn run_upgrade(ctx: &mut Ctx, prog: &mut Made, prior: &Prior) -> Result<Done, InstallError> {
    let hooks = ctx.hooks;
    let cancel = ctx.cancel;
    let roots = ctx.roots;
    let manifest = ctx.manifest().clone();
    let app_id = manifest.app_id.clone();

    // 1. 未完成標記（在動任何東西之前）。
    pending::write(ctx.env, &app_id, &marker_for(ctx, None)).map_err(step("寫未完成標記"))?;
    ctx.say("已寫入未完成標記");
    ctx.stop_point("after_pending")?;

    // 2. 接著寫日誌。安裝資料夾和解除安裝資料夾都原本就在，不建。
    let mut w = JournalWriter::append_run(&ctx.journal_path(), begin_info(ctx, prog))
        .map_err(step("接續日誌"))?;
    #[cfg(test)]
    {
        w.fail_record_at = hooks.fail_record_at;
    }
    let run_id = w.run_id().to_string();
    pending::write(ctx.env, &app_id, &marker_for(ctx, Some(run_id.clone())))
        .map_err(step("更新未完成標記"))?;
    ctx.say("日誌已接續");
    ctx.stop_point("after_begin")?;

    // 3. 備份暫存資料夾。
    let backup_dir = ctx.install_dir.join(backup_dir_name(&run_id));
    let op = Op::CreateDir {
        path: backup_dir.clone(),
    };
    roots.check_op(&op, &run_id).map_err(InstallError::Roots)?;
    w.record(&[op]).map_err(step("記備份資料夾"))?;
    fs::create_dir(&backup_dir).map_err(step("建備份資料夾"))?;
    ctx.say("已建立備份資料夾");
    ctx.stop_point("after_backup_dir")?;

    let mut backups = Backups::new(backup_dir);
    let recorded = Recorded::from_runs(&prior.runs);
    let mut guard = |op: &Op| roots.check_op(op, &run_id).map_err(|r| r.to_string());
    let mut gate = |name: &'static str, n: usize| gate_point(hooks, cancel, name, n);

    // 4. 檔案。每一塊都回報進度、問一次要不要取消。
    {
        let report = &mut ctx.report;
        let mut watch = |done: u64| {
            report.during(done);
            !cancel.load(Ordering::Acquire)
        };
        let installer =
            FileInstaller::new(&mut w, ctx.install_dir.to_path_buf()).with_watch(&mut watch);
        #[cfg(test)]
        let installer = match hooks.batch_files {
            Some(n) => installer.with_batch(n, u64::MAX),
            None => installer,
        };
        let mut installer = installer;
        let files = ctx.payload.files().map_err(step("讀安裝內容"))?;
        let mut up = Upgrade {
            recorded: &recorded,
            backups: &mut backups,
            guard: &mut guard,
            gate: &mut gate,
        };
        let stats = installer
            .upgrade_all(&manifest, files, &mut up)
            .map_err(upgrade_err)?;
        let msg = format!(
            "新建 {} 個、取代 {} 個、沒變 {} 個檔案，新建 {} 個資料夾",
            stats.created, stats.replaced, stats.skipped, stats.dirs
        );
        ctx.say(&msg);
    }
    ctx.stop_point("after_files")?;

    // 5. 舊版有、新版沒有的檔案。
    {
        let report = &mut ctx.report;
        let mut watch = |done: u64| {
            report.during(done);
            !cancel.load(Ordering::Acquire)
        };
        let mut installer =
            FileInstaller::new(&mut w, ctx.install_dir.to_path_buf()).with_watch(&mut watch);
        let mut up = Upgrade {
            recorded: &recorded,
            backups: &mut backups,
            guard: &mut guard,
            gate: &mut gate,
        };
        let gone = installer
            .remove_obsolete(&manifest, &mut up)
            .map_err(upgrade_err)?;
        let msg = format!(
            "新版已經沒有的檔案：搬走 {} 個、使用者改過所以留下 {} 個",
            gone.removed.len(),
            gone.kept.len()
        );
        ctx.say(&msg);
    }
    ctx.stop_point("after_remove")?;

    // 6. uninstall.exe（一律換成新的）和圖示。
    let udir = ctx.uninstall_dir();
    let uninstall_exe = udir.join(UNINSTALL_EXE);
    let stub_len = ctx.payload.stub_len();
    let exe = ctx.exe;
    put_file(
        &mut w,
        &PutFile {
            roots,
            run: &run_id,
            dest: &uninstall_exe,
            content: Content::Prefix { exe, len: stub_len },
            what: "寫 uninstall.exe",
            points: ("before_replace_uninstall_exe", "after_backup_uninstall_exe"),
        },
        &mut backups,
        &mut |name| ctx.stop_point(name),
    )?;
    ctx.say("已寫入 uninstall.exe");
    ctx.stop_point("after_uninstall_exe")?;

    // 新版沒有圖示、舊版有的話，舊的 `icon.png` 留著（`remove_file` 只能搬安裝目錄底下的檔案）。
    if let Some(png) = &manifest.icon_png {
        put_file(
            &mut w,
            &PutFile {
                roots,
                run: &run_id,
                dest: &udir.join(ICON_PNG),
                content: Content::Bytes(png),
                what: "寫圖示",
                points: ("before_replace_icon", "after_backup_icon"),
            },
            &mut backups,
            &mut |name| ctx.stop_point(name),
        )?;
        ctx.say("已寫入圖示");
    }
    ctx.stop_point("after_icon")?;

    // 7. 登錄表。
    let main_exe = relative_path(ctx.install_dir, &manifest.main_exe);
    write_registry(&mut w, ctx, &main_exe, &uninstall_exe, stub_len)?;
    ctx.say("已更新登錄表的解除安裝資訊");
    ctx.stop_point("after_registry")?;

    // 8. 捷徑：先把舊版建立的搬進備份，再建立新的。
    fs::create_dir_all(&ctx.env.start_menu_dir).map_err(step("建開始功能表資料夾"))?;
    for old in prior_shortcuts(&prior.runs) {
        match fs::symlink_metadata(&old) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(step("檢查開始功能表捷徑")(e)),
            Ok(meta) if !meta.file_type().is_file() => {
                ctx.say(&format!(
                    "開始功能表的捷徑位置不是檔案，沒有更動：{}",
                    old.display()
                ));
            }
            Ok(_) => {
                let backup = backups.take();
                let op = Op::RemoveFile {
                    path: old.clone(),
                    backup: backup.clone(),
                };
                roots.check_op(&op, &run_id).map_err(InstallError::Roots)?;
                w.record(&[op]).map_err(step("記移除舊捷徑"))?;
                ctx.stop_point("before_remove_shortcut")?;
                files::move_aside(&old, &backup).map_err(step("移除舊捷徑"))?;
                ctx.stop_point("after_remove_shortcut")?;
                ctx.say("已移除舊的開始功能表捷徑");
            }
        }
    }
    let new = shortcut_path(&ctx.env.start_menu_dir, &manifest.app_name, &main_exe);
    let shortcut = match fs::symlink_metadata(&new) {
        Ok(_) => {
            ctx.say("開始功能表已經有其他捷徑，沒有更動");
            new
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let made = create_shortcut(
                &mut w,
                &ctx.env.start_menu_dir,
                &manifest.app_name,
                &main_exe,
            )
            .map_err(step("建開始功能表捷徑"))?;
            ctx.say("已建立開始功能表捷徑");
            made
        }
        Err(e) => return Err(step("檢查開始功能表捷徑")(e)),
    };
    ctx.stop_point("before_commit")?;

    // 9. commit。
    w.commit().map_err(step("寫入完成記號"))?;
    ctx.say("日誌已 commit");
    Ok(Done { main_exe, shortcut })
}

/// 升級時檔案那邊的錯誤轉成安裝的錯誤：取消照樣是取消。
fn upgrade_err(e: files::InstallError) -> InstallError {
    match e {
        files::InstallError::Stopped => InstallError::Cancelled,
        e => step("寫檔案")(e),
    }
}

/// 要寫進解除安裝資料夾的內容。
enum Content<'a> {
    /// 安裝檔自己的前 `len` bytes（uninstall.exe）。
    Prefix {
        exe: &'a Path,
        len: u64,
    },
    Bytes(&'a [u8]),
}

/// [`put_file`] 的參數。
struct PutFile<'a> {
    roots: &'a AllowedRoots,
    run: &'a str,
    dest: &'a Path,
    content: Content<'a>,
    what: &'static str,
    /// 取代時的兩個停靠點：記完日誌之後、搬進備份之後。
    points: (&'static str, &'static str),
}

/// 升級時寫一個檔案：原本不存在就先記 `create_file` 再用 `create_new` 寫；
/// 原本有就先記 `replace_file`，舊檔改名搬進備份，再用 `create_new` 寫。
/// 目標是資料夾或連結就失敗。每個動作都先過允許的根檢查才記日誌。
fn put_file(
    w: &mut JournalWriter,
    p: &PutFile,
    backups: &mut Backups,
    stop: &mut dyn FnMut(&'static str) -> Result<(), InstallError>,
) -> Result<(), InstallError> {
    let what = p.what;
    // 先算出大小和 CRC32（讀一遍來源）。
    let (size, crc) = match &p.content {
        Content::Prefix { exe, len } => {
            let mut src = File::open(exe).map_err(step(what))?;
            (
                *len,
                copy_prefix(&mut src, *len, &mut io::sink()).map_err(step(what))?,
            )
        }
        Content::Bytes(b) => (b.len() as u64, crc32fast::hash(b)),
    };
    let backup = match fs::symlink_metadata(p.dest) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Ok(m) if m.is_file() => Some(backups.take()),
        Ok(_) => {
            return Err(step_msg(
                what,
                format!("目標不是一般檔案：{}", p.dest.display()),
            ));
        }
        Err(e) => return Err(step(what)(e)),
    };
    let op = match &backup {
        None => Op::CreateFile {
            path: p.dest.to_path_buf(),
            size,
            crc32: crc,
        },
        Some(b) => Op::ReplaceFile {
            path: p.dest.to_path_buf(),
            backup: b.clone(),
            size,
            crc32: crc,
        },
    };
    p.roots.check_op(&op, p.run).map_err(InstallError::Roots)?;
    w.record(&[op]).map_err(step(what))?;

    if let Some(b) = &backup {
        stop(p.points.0)?;
        files::move_aside(p.dest, b).map_err(step(what))?;
        stop(p.points.1)?;
    }
    let mut out = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(p.dest)
        .map_err(step(what))?;
    let crc2 = match &p.content {
        Content::Prefix { exe, len } => {
            let mut src = File::open(exe).map_err(step(what))?;
            copy_prefix(&mut src, *len, &mut out).map_err(step(what))?
        }
        Content::Bytes(b) => {
            out.write_all(b).map_err(step(what))?;
            crc
        }
    };
    out.sync_all().map_err(step(what))?;
    if crc2 != crc {
        return Err(step_msg(what, "安裝檔在讀取途中被改過"));
    }
    Ok(())
}

/// 寫登錄表的解除安裝資訊（第一次安裝和升級共用）。機碼已經在的話值照舊先記舊值再覆蓋。
fn write_registry(
    w: &mut JournalWriter,
    ctx: &Ctx,
    main_exe: &Path,
    uninstall_exe: &Path,
    stub_len: u64,
) -> Result<(), InstallError> {
    let manifest = ctx.manifest();
    let key = ctx.roots.uninstall_key();
    let total = manifest.total_size().unwrap_or(0).saturating_add(stub_len);
    let size_kb = u32::try_from(total.div_ceil(1024)).unwrap_or(u32::MAX);
    let uninstall_string = format!("\"{}\"", uninstall_exe.display());
    let mut reg = RegistryWriter::new(w);
    let r = (|| -> io::Result<()> {
        reg.ensure_key(&key)?;
        reg.set_string(&key, "DisplayName", &manifest.app_name)?;
        reg.set_string(&key, "DisplayVersion", &manifest.app_version)?;
        reg.set_string(&key, "Publisher", &manifest.publisher)?;
        reg.set_string(
            &key,
            "InstallLocation",
            &ctx.install_dir.display().to_string(),
        )?;
        reg.set_string(&key, "DisplayIcon", &main_exe.display().to_string())?;
        reg.set_string(&key, "UninstallString", &uninstall_string)?;
        reg.set_string(
            &key,
            "QuietUninstallString",
            &format!("{uninstall_string} /quiet"),
        )?;
        reg.set_dword(&key, "EstimatedSize", size_kb)?;
        reg.set_dword(&key, "NoModify", 1)?;
        reg.set_dword(&key, "NoRepair", 1)
    })();
    r.map_err(step("寫登錄表"))
}

/// 讀 `DisplayVersion`（字串值），讀不到就是 `None`。
fn installed_version(key: &str) -> Option<String> {
    let v = registry::read_value(key, "DisplayVersion").ok()??;
    if v.kind != 1 && v.kind != 2 {
        return None;
    }
    let units: Vec<u16> = v
        .data
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|&u| u != 0)
        .collect();
    Some(String::from_utf16_lossy(&units))
}

/// 先記 `create_file`，成功後才寫 uninstall.exe：內容是安裝檔自己的前 `stub_len` bytes。
fn write_uninstall_exe(
    w: &mut JournalWriter,
    exe: &Path,
    stub_len: u64,
    dest: &Path,
) -> Result<(), InstallError> {
    const S: &str = "寫 uninstall.exe";
    let mut src = File::open(exe).map_err(step(S))?;
    let crc = copy_prefix(&mut src, stub_len, &mut io::sink()).map_err(step(S))?;
    w.record(&[Op::CreateFile {
        path: dest.to_path_buf(),
        size: stub_len,
        crc32: crc,
    }])
    .map_err(step(S))?;

    src.seek(SeekFrom::Start(0)).map_err(step(S))?;
    let mut out = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dest)
        .map_err(step(S))?;
    let crc2 = copy_prefix(&mut src, stub_len, &mut out).map_err(step(S))?;
    out.sync_all().map_err(step(S))?;
    if crc2 != crc {
        return Err(step_msg(S, "安裝檔在讀取途中被改過"));
    }
    Ok(())
}

/// 寫一個全新的小檔案：先記日誌，再用 `create_new` 寫（已經有同名檔就失敗，不蓋掉別人的）。
fn write_new_file(
    w: &mut JournalWriter,
    dest: &Path,
    data: &[u8],
    what: &'static str,
) -> Result<(), InstallError> {
    w.record(&[Op::CreateFile {
        path: dest.to_path_buf(),
        size: data.len() as u64,
        crc32: crc32fast::hash(data),
    }])
    .map_err(step(what))?;
    let mut out = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dest)
        .map_err(step(what))?;
    out.write_all(data).map_err(step(what))?;
    out.sync_all().map_err(step(what))?;
    Ok(())
}

/// 把 `src` 的前 `len` bytes 寫到 `out`，回傳這些 bytes 的 CRC32；不夠長就是錯誤。
fn copy_prefix(src: &mut File, len: u64, out: &mut dyn Write) -> io::Result<u32> {
    let mut hasher = crc32fast::Hasher::new();
    let mut left = len;
    let mut buf = vec![0u8; 64 * 1024];
    while left > 0 {
        let want = left.min(buf.len() as u64) as usize;
        let n = src.read(&mut buf[..want])?;
        if n == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "安裝檔比空殼長度短",
            ));
        }
        hasher.update(&buf[..n]);
        out.write_all(&buf[..n])?;
        left -= n as u64;
    }
    Ok(hasher.finalize())
}

/// 失敗後回滾：讀回日誌、倒著還原、刪日誌、刪安裝目錄（如果是我們建的）、
/// 刪解除安裝資料夾（空了的話）、刪標記。
/// 有任何一項沒拆乾淨就不刪標記，讓下次開安裝檔再試一次。
fn roll_back(ctx: &mut Ctx, prog: &Made, cause: InstallError) -> InstallError {
    if let Some(base) = prog.upgrade_base {
        return roll_back_upgrade(ctx, base, cause);
    }
    let journal_path = ctx.journal_path();
    let app_id = ctx.manifest().app_id.clone();
    let begin = begin_info(ctx, prog);
    let incomplete = |cause: InstallError, report: Report, note: Option<String>| {
        InstallError::RollbackIncomplete {
            cause: Box::new(cause),
            report,
            note,
        }
    };

    let runs = match fs::symlink_metadata(&journal_path) {
        Ok(_) => match journal::read(&journal_path) {
            Ok(r) => r,
            Err(e) => {
                let note = format!("讀回日誌失敗：{e}");
                return incomplete(cause, Report::default(), Some(note));
            }
        },
        Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return incomplete(cause, Report::default(), Some(format!("找日誌失敗：{e}"))),
    };
    ctx.say("安裝失敗，開始還原");
    let report = undo(&runs, Mode::Rollback, ctx.roots);
    if !report.is_clean() {
        return incomplete(cause, report, None);
    }

    if journal_path.exists() {
        if let Err(r) = ctx.roots.check_in_uninstall_dir(&journal_path) {
            return incomplete(cause, report, Some(format!("日誌位置不被允許：{r}")));
        }
        if let Err(e) = fs::remove_file(&journal_path) {
            return incomplete(cause, report, Some(format!("刪日誌失敗：{e}")));
        }
    }
    let dir = remove_install_dir_if_ours(&begin, ctx.roots);
    if dir.is_problem() {
        return incomplete(cause, report, Some(format!("安裝資料夾：{dir}")));
    }
    if let Err(note) = drop_uninstall_dir(ctx.roots) {
        return incomplete(cause, report, Some(note));
    }
    if let Err(e) = pending::remove(ctx.env, &app_id) {
        return incomplete(cause, report, Some(format!("刪未完成標記失敗：{e}")));
    }
    ctx.say("已還原乾淨");
    InstallError::RolledBack {
        cause: Box::new(cause),
        report,
    }
}

/// 升級失敗後回滾：只還原這一段，寫一行 `abort`，日誌和前面的段都不動（ADR-0013 第 3 點）。
///
/// 這一段是日誌裡第 `base` 段（從 0 數，`base` 是升級開始前的段數）。
/// 日誌裡沒有這一段（失敗在 `run_begin` 寫進去之前）就沒有東西要還原，只刪標記。
/// 這一段已經 commit 了就不回滾，標記留著。還原有項目沒拆乾淨、或 `abort` 寫不進去，標記也留著，
/// 下次開安裝檔會由 `cleanup_previous` 再試一次。
fn roll_back_upgrade(ctx: &mut Ctx, base: usize, cause: InstallError) -> InstallError {
    let journal_path = ctx.journal_path();
    let app_id = ctx.manifest().app_id.clone();
    let incomplete = |cause: InstallError, report: Report, note: Option<String>| {
        InstallError::RollbackIncomplete {
            cause: Box::new(cause),
            report,
            note,
        }
    };
    let runs = match journal::read(&journal_path) {
        Ok(r) => r,
        Err(e) => {
            let note = format!("讀回日誌失敗：{e}");
            return incomplete(cause, Report::default(), Some(note));
        }
    };
    ctx.say("升級失敗，開始還原這一次的動作");
    let mut report = Report::default();
    if runs.len() > base {
        if runs.len() != base + 1 {
            let note = "日誌裡多了不明的段，為了安全先不動".to_string();
            return incomplete(cause, report, Some(note));
        }
        let ours = &runs[base];
        if ours.committed {
            let note = "這一段已經 commit，不能還原".to_string();
            return incomplete(cause, report, Some(note));
        }
        if !ours.aborted {
            report = undo(std::slice::from_ref(ours), Mode::Rollback, ctx.roots);
            if !report.is_clean() {
                return incomplete(cause, report, None);
            }
            if let Err(e) = journal::write_abort(&journal_path, &ours.id) {
                return incomplete(cause, report, Some(format!("寫入 abort 失敗：{e}")));
            }
        }
    }
    if let Err(e) = pending::remove(ctx.env, &app_id) {
        return incomplete(cause, report, Some(format!("刪未完成標記失敗：{e}")));
    }
    ctx.say("已還原，回到升級之前的狀態");
    InstallError::RolledBack {
        cause: Box::new(cause),
        report,
    }
}

/// 解除安裝資料夾空了就刪；不在也算好。裡面還有東西就是問題（不該有我們以外的東西）。
fn drop_uninstall_dir(roots: &AllowedRoots) -> Result<(), String> {
    match remove_uninstall_dir_if_empty(roots) {
        Outcome::Done | Outcome::Skipped(_) => Ok(()),
        other => Err(format!(
            "解除安裝資料夾 {}：{other}",
            roots.uninstall_dir().display()
        )),
    }
}

/// 步驟 1：有未完成標記就收拾上次的。回傳 `Some` 代表有標記（報告可能是空的）。
fn cleanup_previous(
    env: &Env,
    app_id: &str,
    log: &mut dyn FnMut(&str),
) -> Result<Option<Report>, InstallError> {
    let Some(marker) = pending::read(env, app_id).map_err(InstallError::PendingCorrupt)? else {
        return Ok(None);
    };
    log("發現上次沒完成的安裝，先收拾");
    let roots =
        AllowedRoots::for_run(env, &marker.install_dir, app_id).map_err(InstallError::Roots)?;
    let journal_path = uninstall_dir(env, app_id).join(journal::FILE_NAME);
    if marker.journal != journal_path {
        return Err(InstallError::PendingCorrupt(PendingError::Corrupt(
            "日誌路徑不是這個程式的解除安裝資料夾".into(),
        )));
    }
    roots
        .check_in_uninstall_dir(&journal_path)
        .map_err(InstallError::Roots)?;
    // 解除安裝資料夾（空了才刪）和標記，最後一起收。
    let drop_marker = || {
        drop_uninstall_dir(&roots).map_err(|n| step_msg("收拾上次的解除安裝資料夾", n))?;
        pending::remove(env, app_id).map_err(step("刪未完成標記"))
    };

    match fs::symlink_metadata(&journal_path) {
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            log("日誌不存在，上次什麼都還沒做，只刪標記");
            drop_marker()?;
            return Ok(Some(Report::default()));
        }
        Err(e) => return Err(step("找上次的日誌")(e)),
    }
    let runs = journal::read(&journal_path).map_err(step("讀上次的日誌"))?;
    if runs.is_empty() {
        log("日誌裡沒有完整的紀錄，刪掉日誌和標記");
        fs::remove_file(&journal_path).map_err(step("刪上次的日誌"))?;
        drop_marker()?;
        return Ok(Some(Report::default()));
    }
    // 日誌可以有好幾段（升級接在後面）。最後一段以外都要已經完成或回滾完。
    let Some((run, earlier)) = runs.split_last() else {
        unreachable!("前面已經處理過空日誌");
    };
    if earlier.iter().any(|r| !r.committed && !r.aborted) {
        return Err(InstallError::PendingMismatch(
            "日誌裡有不只一段沒完成".into(),
        ));
    }
    let single = earlier.is_empty();
    // 標記的 run 是 `None` 而最後一段已經完成或回滾完：代表新的一段連 `run_begin` 都還沒寫，
    // 這時標記的安裝資料夾是這次要裝的位置，不一定等於日誌裡的。
    let finished = run.committed || run.aborted;
    let skip_dir = marker.run.is_none() && finished;
    if marker.run.as_ref().is_some_and(|id| *id != run.id)
        || run.begin.app_id != app_id
        || (!skip_dir && run.begin.install_dir != marker.install_dir)
    {
        return Err(InstallError::PendingMismatch(
            "標記和日誌的 run、App ID 或安裝資料夾不一樣".into(),
        ));
    }
    if finished {
        if run.committed && runs.len() >= 2 {
            // 升級已經 commit，只是收尾或刪標記沒做完：接著收尾，最後才刪標記（ADR-0013 第 3 點）。
            // 收尾失敗只會留下項目和警告，不會讓這裡失敗；這裡不使用測試停靠點。
            log("上次的升級已經完成，接著做收尾");
            finish::finish(&runs, &roots, &Hooks::default(), log)?;
        } else {
            log("上次其實已經做完，只是沒來得及刪標記，只刪標記");
        }
        pending::remove(env, app_id).map_err(step("刪未完成標記"))?;
        return Ok(Some(Report::default()));
    }

    if !single {
        // 升級做到一半：只還原最後這一段，寫 abort，日誌和前面的段都留著。
        let report = undo(std::slice::from_ref(run), Mode::Rollback, &roots);
        if !report.is_clean() {
            return Err(InstallError::PreviousCleanupIncomplete { report });
        }
        journal::write_abort(&journal_path, &run.id).map_err(step("寫上次的 abort"))?;
        pending::remove(env, app_id).map_err(step("刪未完成標記"))?;
        log("上次沒做完的升級已經還原，回到升級之前的狀態");
        return Ok(Some(report));
    }

    let report = undo(&runs, Mode::Rollback, &roots);
    if !report.is_clean() {
        return Err(InstallError::PreviousCleanupIncomplete { report });
    }
    fs::remove_file(&journal_path).map_err(step("刪上次的日誌"))?;
    let dir = remove_install_dir_if_ours(&run.begin, &roots);
    if dir.is_problem() {
        return Err(step_msg("收拾上次的安裝資料夾", dir.to_string()));
    }
    drop_marker()?;
    log("上次的安裝已經還原乾淨");
    Ok(Some(report))
}

/// 手動測試用：確認 `reg_root` 在測試前綴底下，並把測試環境的 Uninstall 上層機碼和
/// 開始功能表資料夾先建好（正式環境裡它們一定存在，不記日誌）。
pub fn prepare_test_env(env: &Env, reg_root: &str) -> io::Result<()> {
    let ok = reg_root.starts_with(TEST_REG_PREFIX)
        && reg_root.len() > TEST_REG_PREFIX.len()
        && !reg_root.contains("..")
        && !reg_root.ends_with('\\')
        && env.uninstall_key_parent.starts_with(reg_root);
    if !ok {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("測試機碼一定要在 {TEST_REG_PREFIX} 底下"),
        ));
    }
    fs::create_dir_all(&env.start_menu_dir)?;
    let sub = HSTRING::from(env.uninstall_key_parent.as_str());
    let mut key = HKEY::default();
    // SAFETY: key 是我們自己的輸出變數，建立成功後立刻關閉；機碼路徑已確認在測試前綴底下。
    unsafe {
        let err = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            &sub,
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut key,
            None,
        );
        if err.is_err() {
            return Err(io::Error::from_raw_os_error(err.0 as i32));
        }
        let _ = RegCloseKey(key);
    }
    Ok(())
}
