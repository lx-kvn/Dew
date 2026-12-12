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

use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use payload::{Manifest, Payload, PayloadError};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_OPTION_NON_VOLATILE, RegCloseKey, RegCreateKeyExW,
};
use windows::core::HSTRING;

use crate::env::Env;
use crate::journal::{self, JournalWriter, Op, RunBegin, RunScope};
use crate::ops::files::FileInstaller;
use crate::ops::registry::{self, RegistryWriter};
use crate::ops::shortcut::create_shortcut;
use crate::pending::{self, Marker, PendingError};
use crate::roots::{AllowedRoots, Reject, uninstall_dir};
use crate::undo::{
    Mode, Outcome, Report, remove_install_dir_if_ours, remove_uninstall_dir_if_empty, undo,
};
use crate::uninstall::{self, UninstallError};

#[cfg(test)]
pub(crate) mod tests;

/// 手動測試用的機碼一定要在這個前綴底下。
pub const TEST_REG_PREFIX: &str = r"Software\DewTest\";

/// uninstall.exe 的檔名（放在解除安裝資料夾裡，ADR-0009）。
pub const UNINSTALL_EXE: &str = "uninstall.exe";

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
}

/// 這次做到哪了；失敗要回滾時需要。
#[derive(Default)]
struct Progress {
    /// 安裝目錄是這次建出來的（決定 `install_dir_created`）。
    created_dir: bool,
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
    install_with(env, exe, install_dir, &Hooks::default(), log)
}

/// 日誌是不是剛好一次已經 commit 的安裝。
fn is_finished_install(journal_path: &Path) -> bool {
    matches!(journal::read(journal_path), Ok(runs) if runs.len() == 1 && runs[0].committed)
}

fn install_with(
    env: &Env,
    exe: &Path,
    install_dir: &Path,
    hooks: &Hooks,
    log: &mut dyn FnMut(&str),
) -> Result<InstallReport, InstallError> {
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
    if key_there || journal_there {
        let version = if key_there {
            installed_version(&uninstall_key)
        } else {
            None
        };
        log("這個程式已經安裝了，什麼都不做");
        return Err(InstallError::AlreadyInstalled { version });
    }

    // 3. 檢查安裝目錄。
    match fs::symlink_metadata(install_dir) {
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

    let mut ctx = Ctx {
        env,
        exe,
        install_dir,
        payload: &payload,
        roots: &roots,
        hooks,
        log,
    };
    let mut prog = Progress::default();
    match run_steps(&mut ctx, &mut prog) {
        Ok(done) => {
            // 13. 最後一步：刪未完成標記。裝已經完成了，這步失敗只算警告。
            let mut warnings = Vec::new();
            let r = point(hooks, "after_commit")
                .and_then(|()| pending::remove(env, &app_id).map_err(step("刪未完成標記")));
            match r {
                Ok(()) => ctx.say("已刪除未完成標記，安裝完成"),
                Err(e) if crashing(hooks) => return Err(e),
                Err(e) => warnings.push(e.to_string()),
            }
            Ok(InstallReport {
                install_dir: install_dir.to_path_buf(),
                main_exe: done.main_exe,
                shortcut: done.shortcut,
                files: payload.manifest().files.len(),
                bytes: payload.manifest().total_size().unwrap_or(0),
                previous_cleanup,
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

struct Done {
    main_exe: PathBuf,
    shortcut: PathBuf,
}

fn relative_path(base: &Path, rel: &str) -> PathBuf {
    let mut p = base.to_path_buf();
    p.extend(rel.split('/'));
    p
}

fn begin_info(ctx: &Ctx, prog: &Progress) -> RunBegin {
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
/// `after_uninstall_exe`、`after_registry`、`before_commit`（commit 之後還有 `after_commit`）。
fn run_steps(ctx: &mut Ctx, prog: &mut Progress) -> Result<Done, InstallError> {
    let hooks = ctx.hooks;
    let manifest = ctx.manifest().clone();
    let app_id = manifest.app_id.clone();

    // 4. 未完成標記（在動任何東西之前）。
    pending::write(ctx.env, &app_id, &marker_for(ctx, None)).map_err(step("寫未完成標記"))?;
    ctx.say("已寫入未完成標記");
    point(hooks, "after_pending")?;

    // 5. 建安裝目錄（只建最後一層）。
    match fs::symlink_metadata(ctx.install_dir) {
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            fs::create_dir(ctx.install_dir).map_err(step("建安裝資料夾"))?;
            prog.created_dir = true;
            ctx.say("已建立安裝資料夾");
        }
        Err(e) => return Err(step("建安裝資料夾")(e)),
    }
    point(hooks, "after_dir")?;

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
    point(hooks, "after_uninstall_dir")?;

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
    point(hooks, "after_begin")?;

    // 8. 檔案。
    {
        let installer = FileInstaller::new(&mut w, ctx.install_dir.to_path_buf());
        #[cfg(test)]
        let installer = match hooks.batch_files {
            Some(n) => installer.with_batch(n, u64::MAX),
            None => installer,
        };
        let mut installer = installer;
        let files = ctx.payload.files().map_err(step("讀安裝內容"))?;
        let stats = installer
            .install_all(&manifest, files)
            .map_err(step("寫檔案"))?;
        let msg = format!("已寫入 {} 個檔案、{} 個資料夾", stats.files, stats.dirs);
        ctx.say(&msg);
    }
    point(hooks, "after_files")?;

    // 9. uninstall.exe。
    let uninstall_exe = udir.join(UNINSTALL_EXE);
    let stub_len = ctx.payload.stub_len();
    write_uninstall_exe(&mut w, ctx.exe, stub_len, &uninstall_exe)?;
    ctx.say("已寫入 uninstall.exe");
    point(hooks, "after_uninstall_exe")?;

    // 10. 登錄表。
    let main_exe = relative_path(ctx.install_dir, &manifest.main_exe);
    let key = ctx.roots.uninstall_key();
    let total = manifest.total_size().unwrap_or(0).saturating_add(stub_len);
    let size_kb = u32::try_from(total.div_ceil(1024)).unwrap_or(u32::MAX);
    let uninstall_string = format!("\"{}\"", uninstall_exe.display());
    {
        let mut reg = RegistryWriter::new(&mut w);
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
        r.map_err(step("寫登錄表"))?;
    }
    ctx.say("已寫入登錄表的解除安裝資訊");
    point(hooks, "after_registry")?;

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
    point(hooks, "before_commit")?;

    // 12. commit。
    w.commit().map_err(step("寫入完成記號"))?;
    ctx.say("日誌已 commit");
    Ok(Done { main_exe, shortcut })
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
fn roll_back(ctx: &mut Ctx, prog: &Progress, cause: InstallError) -> InstallError {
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
    if runs.len() != 1 {
        return Err(InstallError::PendingMismatch(format!(
            "日誌裡有 {} 個 run，只預期一個",
            runs.len()
        )));
    }
    let run = &runs[0];
    if marker.run.as_ref().is_some_and(|id| *id != run.id)
        || run.begin.app_id != app_id
        || run.begin.install_dir != marker.install_dir
    {
        return Err(InstallError::PendingMismatch(
            "標記和日誌的 run、App ID 或安裝資料夾不一樣".into(),
        ));
    }
    if run.committed {
        log("上次其實已經裝完，只是沒來得及刪標記，只刪標記");
        pending::remove(env, app_id).map_err(step("刪未完成標記"))?;
        return Ok(Some(Report::default()));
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
