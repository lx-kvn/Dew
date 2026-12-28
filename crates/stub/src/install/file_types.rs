//! 安裝和升級時依照負載的 `file_types` 登錄檔案關聯（ADR-0022）。
//!
//! 這裡只決定每一個副檔名要怎麼做，並依照固定的順序呼叫 [`file_type`]。讀寫登錄表和記日誌由
//! 那個模組處理。解除安裝和回滾由日誌的還原處理，不在這裡。
//!
//! 修改登錄表之前先以 [`decide`] 決定全部副檔名的做法，再依照下列順序執行。
//!
//! 1. 移除需要移除的 `SupportedTypes`。
//! 2. 移除不再需要的命令。
//! 3. 依照負載的順序處理每一個副檔名。
//! 4. 移除負載已經沒有的 ProgID。

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};

use ::ui::i18n::Lang;
use payload::Manifest;

use super::path::is_reinstall;
use super::{Ctx, InstallError, record_step};
use crate::env::Env;
use crate::journal::{self, OwnedFileTypes, app_exe_ok};
use crate::ops::file_type::{self, Changed, Handler};
use crate::ops::files::path_key;
use crate::ops::recorder::{RecordError, Recorder};
use crate::roots::AllowedRoots;

#[cfg(test)]
mod tests;

/// 舊版對一個副檔名的登錄。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Old {
    /// 以 ProgID 登錄時的類型名稱和主程式。
    prog: Option<(String, PathBuf)>,
    /// 以 `SupportedTypes` 登錄時的主程式。正常情況下最多一個。
    supported: Vec<PathBuf>,
}

impl Old {
    fn of(owned: &OwnedFileTypes, ext: &str) -> Old {
        Old {
            prog: owned
                .types
                .iter()
                .find(|(e, _, _)| e == ext)
                .map(|(_, name, exe)| (name.clone(), exe.clone())),
            supported: owned
                .supported
                .iter()
                .filter(|(e, _)| e == ext)
                .map(|(_, exe)| exe.clone())
                .collect(),
        }
    }
}

/// 登錄的方式。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    ProgId,
    Supported,
}

/// 一個副檔名的做法。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    /// 不讀取也不修改登錄表。
    Keep,
    /// 舊版沒有登錄。
    Register(Kind),
    /// 移除舊版的 ProgID 之後登錄。
    ReplaceProgId(Kind),
    /// 移除舊版的 `SupportedTypes` 之後登錄。
    ReplaceSupported(Kind),
    /// 補上 `SupportedTypes` 缺少的內容。
    Repair,
    /// 移除舊版的登錄。
    Remove,
}

impl Action {
    /// 這個做法是否要移除舊版的 `SupportedTypes`。已經以 ProgID 登錄的副檔名不應該同時
    /// 有 `SupportedTypes`，所以一併移除。
    fn removes_supported(self, old: &Old) -> bool {
        !old.supported.is_empty()
            && (old.prog.is_some() || matches!(self, Action::Remove | Action::ReplaceSupported(_)))
    }

    /// 執行之後是否使用 App 機碼的開啟命令。
    fn uses_command(self, old: &Old) -> bool {
        match self {
            Action::Register(kind)
            | Action::ReplaceProgId(kind)
            | Action::ReplaceSupported(kind) => kind == Kind::Supported,
            Action::Repair => true,
            Action::Keep => old.prog.is_none(),
            Action::Remove => false,
        }
    }
}

fn kind_for(handler: Handler) -> Kind {
    match handler {
        Handler::None => Kind::ProgId,
        Handler::Other => Kind::Supported,
    }
}

/// 依照舊版的登錄和這次的內容決定做法（任務單 183 第 2.1 節的表）。
///
/// `new` 是類型名稱和主程式，`None` 表示這次不登錄這個副檔名。`handler` 和 `registered`
/// 只在需要時呼叫，它們失敗時傳回錯誤，呼叫的人不移除也不登錄這個副檔名。
fn decide(
    old: &Old,
    new: Option<(&str, &Path)>,
    reinstall: bool,
    handler: impl FnOnce() -> io::Result<Handler>,
    registered: impl FnOnce(&str, &Path) -> io::Result<bool>,
) -> io::Result<Action> {
    let Some((name, exe)) = new else {
        return Ok(Action::Remove);
    };
    let same_exe = |other: &Path| path_key(other) == path_key(exe);
    Ok(match &old.prog {
        Some((old_name, old_exe)) if old_name == name && same_exe(old_exe) => {
            if !reinstall || registered(name, exe)? {
                Action::Keep
            } else {
                Action::ReplaceProgId(kind_for(handler()?))
            }
        }
        // 這個 App 可能已經是使用者的預設，之後才出現的其他 App 不應該改變它。
        Some(_) => Action::ReplaceProgId(Kind::ProgId),
        None if old.supported.is_empty() => Action::Register(kind_for(handler()?)),
        None if old.supported.iter().any(|x| same_exe(x)) => {
            if !reinstall {
                Action::Keep
            } else {
                match handler()? {
                    Handler::Other => Action::Repair,
                    Handler::None => Action::ReplaceSupported(Kind::ProgId),
                }
            }
        }
        None => Action::ReplaceSupported(kind_for(handler()?)),
    })
}

/// 沒有設定類型名稱時使用的名稱。
fn default_type_name(ext: &str, lang: Lang) -> String {
    let ext = ext.to_uppercase();
    match lang {
        Lang::ZhTw => format!("{ext} 檔案"),
        Lang::ZhCn => format!("{ext} 文件"),
        Lang::En => format!("{ext} File"),
        Lang::Ja => format!("{ext} ファイル"),
    }
}

/// 這次使用的類型名稱。沒有設定名稱時沿用舊版的名稱，改變系統語言之後升級才不會只為了
/// 名稱而重新登錄。
fn type_name(configured: Option<&str>, old: &Old, ext: &str, lang: Lang) -> String {
    match (configured, &old.prog) {
        (Some(name), _) => name.to_string(),
        (None, Some((name, _))) => name.clone(),
        (None, None) => default_type_name(ext, lang),
    }
}

/// 一個副檔名的計畫。
struct Plan {
    ext: String,
    name: String,
    old: Old,
    /// 無法決定做法時是原因。
    action: Result<Action, String>,
}

/// 依照新舊版的設定登錄或移除檔案關聯。先記日誌再修改。
///
/// 判斷或讀寫登錄表失敗時只寫入記錄。只有寫入日誌失敗和停靠點會回傳錯誤。
/// 不論是否修改了登錄表，結束前都經過停靠點 `after_file_types`。
pub(super) fn apply(
    ctx: &mut Ctx,
    rec: &mut Recorder,
    manifest: &Manifest,
    main_exe: &Path,
) -> Result<(), InstallError> {
    change(ctx, rec, manifest, main_exe)?;
    ctx.stop_point("after_file_types")
}

const UNCHANGED: &str = "檔案關聯不需要更動";
const BAD_EXE: &str = "主程式的路徑含有無法用在開啟命令的字元，沒有登錄";
const USER_REMOVED: &str = "使用者已經移除，沒有再登錄";
const COMMAND_TAKEN: &str = "開啟命令屬於其他程式，沒有登錄";

fn change(
    ctx: &mut Ctx,
    rec: &mut Recorder,
    manifest: &Manifest,
    main_exe: &Path,
) -> Result<(), InstallError> {
    let prior = ctx.prior;
    let owned = prior
        .map(|p| journal::owned_file_types(&p.runs))
        .unwrap_or_default();
    if manifest.file_types.is_empty()
        && owned.types.is_empty()
        && owned.supported.is_empty()
        && owned.commands.is_empty()
    {
        ctx.say(UNCHANGED);
        return Ok(());
    }
    let reinstall = is_reinstall(prior, manifest);
    // 由路徑元件重新組合，安裝目錄裡的 `/` 會換成 `\`。
    let main_exe: PathBuf = main_exe.components().collect();
    let exe_ok = app_exe_ok(&main_exe);
    let plans = plans(ctx, manifest, &owned, &main_exe, exe_ok, reinstall);
    execute(ctx, rec, &owned, &plans, &main_exe, exe_ok, reinstall)
        .map_err(record_step("記檔案關聯"))
}

/// 決定全部副檔名的做法。只讀取登錄表。負載的副檔名依照負載的順序排在前面，
/// 之後是負載已經沒有的副檔名。
fn plans(
    ctx: &Ctx,
    manifest: &Manifest,
    owned: &OwnedFileTypes,
    main_exe: &Path,
    exe_ok: bool,
    reinstall: bool,
) -> Vec<Plan> {
    let (env, roots) = (ctx.env, ctx.roots);
    let lang = Lang::system();
    let mut plans: Vec<Plan> = manifest
        .file_types
        .iter()
        .map(|t| {
            let old = Old::of(owned, &t.ext);
            let name = type_name(t.name.as_deref(), &old, &t.ext, lang);
            let action = decide(
                &old,
                exe_ok.then_some((name.as_str(), main_exe)),
                reinstall,
                || file_type::handler(env, roots, &t.ext),
                |name, exe| file_type::is_registered(roots, &t.ext, name, exe),
            )
            .map_err(|e| e.to_string());
            Plan {
                ext: t.ext.clone(),
                name,
                old,
                action,
            }
        })
        .collect();
    let owned_exts = owned
        .types
        .iter()
        .map(|(e, _, _)| e)
        .chain(owned.supported.iter().map(|(e, _)| e));
    for ext in owned_exts {
        if plans.iter().all(|p| &p.ext != ext) {
            plans.push(Plan {
                ext: ext.clone(),
                name: String::new(),
                old: Old::of(owned, ext),
                action: Ok(Action::Remove),
            });
        }
    }
    plans
}

/// 移除舊的登錄之後的結果。
enum Removal {
    Done,
    /// 使用者已經移除。
    NotThere,
    /// 舊的內容可能還在。
    Failed(String),
}

impl From<Changed> for Removal {
    fn from(changed: Changed) -> Removal {
        match changed {
            Changed::Done => Removal::Done,
            Changed::NotThere => Removal::NotThere,
            Changed::Conflict => Removal::Failed("目前的內容屬於其他程式".to_string()),
            Changed::Failed(e) => Removal::Failed(e.to_string()),
        }
    }
}

impl Removal {
    /// 同一個副檔名移除了多項時的整體結果。
    fn merge(self, other: Removal) -> Removal {
        match (self, other) {
            (Removal::Failed(e), _) | (_, Removal::Failed(e)) => Removal::Failed(e),
            (Removal::Done, _) | (_, Removal::Done) => Removal::Done,
            (Removal::NotThere, Removal::NotThere) => Removal::NotThere,
        }
    }
}

/// 移除舊的登錄之後是否接著登錄（任務單 183 第 2.3 節）。不登錄時傳回記錄的內容。
fn may_register(removal: Removal, reinstall: bool) -> Result<(), String> {
    match removal {
        Removal::Done => Ok(()),
        Removal::NotThere if reinstall => Ok(()),
        Removal::NotThere => Err(USER_REMOVED.to_string()),
        Removal::Failed(e) => Err(format!("無法移除舊的登錄，沒有登錄新的內容：{e}")),
    }
}

/// 登錄副檔名時共用的資料。
struct Registrar<'a> {
    env: &'a Env,
    roots: &'a AllowedRoots,
    main_exe: &'a Path,
    /// 開啟命令只寫一次。失敗時保留原因，這次不加入任何 `SupportedTypes`。
    command: Option<Result<(), String>>,
}

impl Registrar<'_> {
    /// 以指定的方式登錄，傳回記錄的內容。
    fn register(
        &mut self,
        rec: &mut Recorder,
        plan: &Plan,
        kind: Kind,
    ) -> Result<String, RecordError> {
        let (roots, ext, exe) = (self.roots, plan.ext.as_str(), self.main_exe);
        if kind == Kind::ProgId {
            return Ok(
                match file_type::add_type(rec, roots, ext, &plan.name, exe)? {
                    Changed::Done => "已登錄，按兩下時使用這個程式開啟".to_string(),
                    Changed::NotThere => "已經登錄，沒有更動".to_string(),
                    Changed::Conflict => "目前的內容屬於其他程式，沒有登錄".to_string(),
                    Changed::Failed(e) => format!("無法登錄，照常繼續：{e}"),
                },
            );
        }
        let command = match self.command.take() {
            Some(known) => known,
            None => match file_type::add_command(rec, self.env, roots, exe)? {
                Changed::Done | Changed::NotThere => Ok(()),
                Changed::Conflict => Err(COMMAND_TAKEN.to_string()),
                Changed::Failed(e) => Err(format!("無法寫入開啟命令，沒有登錄：{e}")),
            },
        };
        if let Err(why) = self.command.insert(command) {
            return Ok(why.clone());
        }
        Ok(match file_type::add_supported(rec, roots, ext, exe)? {
            Changed::Done => "已加入「開啟檔案」的清單".to_string(),
            Changed::NotThere => "已經在「開啟檔案」的清單，沒有更動".to_string(),
            Changed::Conflict => COMMAND_TAKEN.to_string(),
            Changed::Failed(e) => format!("無法登錄，照常繼續：{e}"),
        })
    }
}

fn execute(
    ctx: &mut Ctx,
    rec: &mut Recorder,
    owned: &OwnedFileTypes,
    plans: &[Plan],
    main_exe: &Path,
    exe_ok: bool,
    reinstall: bool,
) -> Result<(), RecordError> {
    let (env, roots) = (ctx.env, ctx.roots);

    // 1. 移除舊的 SupportedTypes。
    let mut removed: HashMap<&str, Removal> = HashMap::new();
    for plan in plans {
        let Ok(action) = plan.action else { continue };
        if !action.removes_supported(&plan.old) {
            continue;
        }
        for exe in &plan.old.supported {
            let now = Removal::from(file_type::remove_supported(rec, roots, &plan.ext, exe)?);
            let all = match removed.remove(plan.ext.as_str()) {
                Some(before) => before.merge(now),
                None => now,
            };
            removed.insert(&plan.ext, all);
        }
    }

    // 2. 移除不再需要的命令。新舊主程式的檔名相同時，App 的機碼是同一個，
    //    所以一定要先移除舊的命令，才能寫入新的命令。
    let uses_command = exe_ok
        && plans.iter().any(|p| match p.action {
            Ok(action) => action.uses_command(&p.old),
            // 沒有更動的 SupportedTypes 仍然需要命令。
            Err(_) => p.old.prog.is_none() && !p.old.supported.is_empty(),
        });
    for exe in &owned.commands {
        if uses_command && path_key(exe) == path_key(main_exe) {
            continue;
        }
        if let Changed::Failed(e) = file_type::remove_command(rec, roots, exe)? {
            ctx.say(&format!("無法移除舊的開啟命令，照常繼續：{e}"));
        }
    }

    // 3. 依照負載的順序處理每一個副檔名。
    let mut registrar = Registrar {
        env,
        roots,
        main_exe,
        command: None,
    };
    for plan in plans {
        let ext = plan.ext.as_str();
        let mut message = match &plan.action {
            Err(why) => format!("無法判斷目前的狀態，沒有更動：{why}"),
            Ok(Action::Keep) => "不需要更動".to_string(),
            Ok(Action::Register(kind)) => registrar.register(rec, plan, *kind)?,
            Ok(Action::Repair) => registrar.register(rec, plan, Kind::Supported)?,
            Ok(Action::ReplaceProgId(kind)) => {
                // `ReplaceProgId` 只在舊版有 ProgID 時出現。
                let removal = match &plan.old.prog {
                    Some((name, exe)) => {
                        Removal::from(file_type::remove_type(rec, roots, ext, name, exe)?)
                    }
                    None => Removal::NotThere,
                };
                match may_register(removal, reinstall) {
                    Ok(()) => registrar.register(rec, plan, *kind)?,
                    Err(why) => why,
                }
            }
            Ok(Action::ReplaceSupported(kind)) => {
                // 移除的結果只在這裡使用，取出之後下面不會重複寫出失敗的原因。
                let removal = removed.remove(ext).unwrap_or(Removal::NotThere);
                match may_register(removal, reinstall) {
                    Ok(()) => registrar.register(rec, plan, *kind)?,
                    Err(why) => why,
                }
            }
            // 在所有登錄之後移除。
            Ok(Action::Remove) => continue,
        };
        if let Some(Removal::Failed(e)) = removed.get(ext) {
            message.push_str(&format!("；無法移除舊的 SupportedTypes：{e}"));
        }
        ctx.say(&format!(".{ext}：{message}"));
    }

    // 4. 移除負載已經沒有的登錄。
    for plan in plans {
        if plan.action != Ok(Action::Remove) {
            continue;
        }
        let ext = plan.ext.as_str();
        let mut removal = removed.remove(ext);
        if let Some((name, exe)) = &plan.old.prog {
            let now = Removal::from(file_type::remove_type(rec, roots, ext, name, exe)?);
            removal = Some(match removal {
                Some(before) => before.merge(now),
                None => now,
            });
        }
        let message = match removal {
            None if !exe_ok => BAD_EXE.to_string(),
            None => continue,
            Some(removal) => {
                let result = match removal {
                    Removal::Done => "已移除舊的登錄".to_string(),
                    Removal::NotThere => "使用者已經移除舊的登錄".to_string(),
                    Removal::Failed(e) => format!("無法移除舊的登錄，照常繼續：{e}"),
                };
                if exe_ok {
                    result
                } else {
                    format!("{BAD_EXE}；{result}")
                }
            }
        };
        ctx.say(&format!(".{ext}：{message}"));
    }
    Ok(())
}
