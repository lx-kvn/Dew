//! 打包設定檔 `.dew.json` 的讀寫（任務單 033、ADR-0011）。
//!
//! 存這個程式每一版都一樣的東西：可讀 ID、名稱、發行者、安裝資料夾名、主程式、圖示、
//! 要不要套圓角、來源資料夾。版本號不存（每次從主程式讀），App ID 也不存（從可讀 ID 算）。
//!
//! 規則：
//! - `source`、`icon.path` 存相對設定檔所在資料夾的路徑（`/` 分隔），算不出相對路徑
//!   （不同磁碟）才存絕對路徑。讀進來一律轉回絕對路徑。
//! - 不認得的欄位：讀的時候忽略，存的時候不保留。
//! - `format` 不是 1 就拒絕。
//! - 存檔先寫同資料夾的暫存檔再改名，失敗不留暫存檔、不動原本的設定檔。

use std::fmt;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};

use payload::{
    Aspect, FileType, FileTypeError, InstallScope, check_file_types, normalize_ext,
    path_dir_is_safe,
};
use serde::{Deserialize, Serialize};

use crate::name::check_folder_name;
use crate::{
    ArrowSource, IconSource, IdError, Plan, UninstallBackground, app_id_from,
    normalize_readable_id, temp_path,
};

/// 目前認得的設定檔格式版本。
const FORMAT: u32 = 1;

/// 設定檔讀寫失敗的原因。
#[derive(Debug)]
pub enum ConfigError {
    /// 讀設定檔失敗。
    Read { path: String, source: io::Error },
    /// 寫設定檔失敗（含建立、改名）。
    Write { path: String, source: io::Error },
    /// 不是合格的 JSON，或欄位對不上。`detail` 含行號。
    Parse { path: String, detail: String },
    /// `format` 比這版 Dew 認得的新。
    NewerFormat(u32),
    /// `format` 是 0（不可能是任何一版 Dew 寫的）。
    BadFormat(u32),
    /// 可讀 ID 不合格。
    BadId(IdError),
    /// 安裝資料夾名稱不合格。
    BadFolderName(String),
    /// 撞名時的名稱不合格。
    BadConflictFolderName(String),
    /// 要加進 PATH 的執行檔不合格。內容是 `path_exe` 的值。
    BadPathExe(String),
    /// 檔案類型不合格。
    BadFileType(FileTypeError),
    /// 路徑轉絕對路徑失敗。
    BadPath { path: String, source: io::Error },
    /// 有視窗比例、深色模式的背景圖或解除安裝畫面的背景設定，卻沒有背景圖。
    NeedsBackground,
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read { path, source } => write!(f, "讀設定檔 {path} 失敗：{source}"),
            Self::Write { path, source } => write!(f, "寫設定檔 {path} 失敗：{source}"),
            Self::Parse { path, detail } => write!(f, "設定檔 {path} 格式不對：{detail}"),
            Self::NewerFormat(n) => write!(
                f,
                "這個設定檔是比較新的 Dew 做的（格式 {n}，這一版只認得格式 {FORMAT}），請更新 Dew"
            ),
            Self::BadFormat(n) => write!(f, "設定檔的格式版本 {n} 不對，應該是 {FORMAT}"),
            Self::BadId(e) => write!(f, "設定檔裡的{e}"),
            Self::BadFolderName(why) => write!(f, "安裝資料夾名稱不合格：{why}"),
            Self::BadConflictFolderName(why) => write!(f, "撞名時的名稱不合格：{why}"),
            Self::BadPathExe(p) => write!(
                f,
                "無法將 {p} 所在的資料夾加入 PATH，檔案必須是 .exe，而且資料夾名稱不能包含「;」、「%」和引號。"
            ),
            Self::BadFileType(e) => write!(f, "檔案類型不合格：{e}"),
            Self::BadPath { path, source } => write!(f, "路徑 {path} 無法使用：{source}"),
            Self::NeedsBackground => {
                write!(
                    f,
                    "設定檔缺少背景圖，視窗比例、深色模式的背景圖和解除安裝畫面的背景圖必須和背景圖一起設定"
                )
            }
        }
    }
}

impl std::error::Error for ConfigError {}

/// 打包設定。路徑欄位在記憶體裡都是絕對路徑（或呼叫的人給什麼就是什麼，存檔時才轉相對）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildConfig {
    /// 整理過的可讀 ID。
    pub readable_id: String,
    pub name: String,
    /// 可以是空的。
    pub publisher: String,
    /// 著作權。空的就打包時自動填「© 年份 發行者」（見 `Plan::copyright`）。
    pub copyright: String,
    pub folder_name: String,
    /// 撞名時改用的安裝資料夾名，可以省略；不填時安裝檔用「<folder_name> 2」。
    pub conflict_folder_name: Option<String>,
    /// 用 `/` 分隔、相對來源資料夾。
    pub main_exe: String,
    /// 要加進 PATH 的執行檔，格式和 `main_exe` 相同。`None` 代表不加進 PATH（ADR-0017）。
    pub path_exe: Option<String>,
    /// 安裝時要不要建立桌面捷徑（ADR-0020）。
    pub desktop_shortcut: bool,
    /// App 可以開啟的檔案類型（ADR-0022）。
    pub file_types: Vec<FileType>,
    pub icon: IconSource,
    /// 圖示要不要套 G3 圓角（任務單 035）。
    pub round_icon: bool,
    /// 安裝畫面的視窗比例（ADR-0023）。
    pub aspect: Aspect,
    /// 安裝畫面的背景圖，PNG 或 JPEG。
    pub background: Option<PathBuf>,
    /// 深色模式使用的背景圖。
    pub background_dark: Option<PathBuf>,
    /// 解除安裝畫面的背景圖（ADR-0023）。
    pub uninstall_background: UninstallBackground,
    /// 圖示之間的箭頭從哪裡來。
    pub arrow: ArrowSource,
    /// 預設的安裝範圍（ADR-0015）。
    pub scope_default: InstallScope,
    /// 是否鎖定範圍。
    pub scope_locked: bool,
    pub source: PathBuf,
}

#[derive(Deserialize)]
struct Head {
    format: u32,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum IconRepr {
    None,
    FromMainExe,
    Png { path: String },
}

#[derive(Default, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum ArrowRepr {
    #[default]
    Builtin,
    Hidden,
    Png {
        path: String,
    },
}

#[derive(Default, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum UninstallRepr {
    #[default]
    Same,
    None,
    Image {
        path: String,
    },
}

/// 檔案裡的樣子；欄位順序就是存檔的順序。不認得的欄位讀的時候忽略（serde 預設）。
#[derive(Serialize, Deserialize)]
struct FileRepr {
    format: u32,
    readable_id: String,
    name: String,
    #[serde(default)]
    publisher: String,
    /// 空的（自動）就不寫進檔案。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    copyright: String,
    folder_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    conflict_folder_name: Option<String>,
    main_exe: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    path_exe: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    desktop_shortcut: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    file_types: Vec<FileType>,
    icon: IconRepr,
    #[serde(default)]
    round_icon: bool,
    #[serde(default, skip_serializing_if = "is_standard_aspect")]
    aspect: Aspect,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    background: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    background_dark: Option<String>,
    #[serde(default, skip_serializing_if = "is_same_uninstall")]
    uninstall_background: UninstallRepr,
    #[serde(default, skip_serializing_if = "is_builtin_arrow")]
    arrow: ArrowRepr,
    #[serde(default, skip_serializing_if = "is_user")]
    scope_default: InstallScope,
    #[serde(default, skip_serializing_if = "is_false")]
    scope_locked: bool,
    source: String,
}

fn is_user(s: &InstallScope) -> bool {
    *s == InstallScope::User
}

fn is_false(b: &bool) -> bool {
    !*b
}

fn is_standard_aspect(a: &Aspect) -> bool {
    *a == Aspect::Standard
}

fn is_builtin_arrow(a: &ArrowRepr) -> bool {
    matches!(a, ArrowRepr::Builtin)
}

fn is_same_uninstall(u: &UninstallRepr) -> bool {
    matches!(u, UninstallRepr::Same)
}

impl BuildConfig {
    /// 讀設定檔。`readable_id` 會整理（轉小寫等）並檢查，路徑轉成絕對路徑。
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let shown = path.display().to_string();
        let bytes = fs::read(path).map_err(|e| ConfigError::Read {
            path: shown.clone(),
            source: e,
        })?;
        let parse_err = |e: serde_json::Error| ConfigError::Parse {
            path: shown.clone(),
            // 位置用中文講在前面，後面附 serde 的原文（英文，講是哪個欄位、哪種錯）。
            detail: format!("第 {} 行第 {} 個字附近（{e}）", e.line(), e.column()),
        };
        // 先只看 format：新版的檔案欄位可能不一樣，不能因為對不上欄位就報成格式不對。
        let head: Head = serde_json::from_slice(&bytes).map_err(parse_err)?;
        match head.format {
            FORMAT => {}
            0 => return Err(ConfigError::BadFormat(0)),
            n => return Err(ConfigError::NewerFormat(n)),
        }
        let repr: FileRepr = serde_json::from_slice(&bytes).map_err(parse_err)?;

        let dir = config_dir(path)?;
        let icon = match repr.icon {
            IconRepr::None => IconSource::None,
            IconRepr::FromMainExe => IconSource::FromMainExe,
            IconRepr::Png { path } => IconSource::Png(resolve(&dir, &path)?),
        };
        let background = match repr.background {
            Some(path) => Some(resolve(&dir, &path)?),
            None => None,
        };
        let background_dark = match repr.background_dark {
            Some(path) => Some(resolve(&dir, &path)?),
            None => None,
        };
        let uninstall_background = match repr.uninstall_background {
            UninstallRepr::Same => UninstallBackground::Same,
            UninstallRepr::None => UninstallBackground::Plain,
            UninstallRepr::Image { path } => UninstallBackground::Image(resolve(&dir, &path)?),
        };
        let arrow = match repr.arrow {
            ArrowRepr::Builtin => ArrowSource::Builtin,
            ArrowRepr::Hidden => ArrowSource::Hidden,
            ArrowRepr::Png { path } => ArrowSource::Png(resolve(&dir, &path)?),
        };
        let mut file_types = Vec::with_capacity(repr.file_types.len());
        for ft in repr.file_types {
            let ext = normalize_ext(&ft.ext).map_err(ConfigError::BadFileType)?;
            file_types.push(FileType { ext, name: ft.name });
        }
        let config = BuildConfig {
            readable_id: normalize_readable_id(&repr.readable_id).map_err(ConfigError::BadId)?,
            name: repr.name,
            publisher: repr.publisher,
            copyright: repr.copyright,
            folder_name: repr.folder_name,
            conflict_folder_name: repr.conflict_folder_name,
            main_exe: repr.main_exe,
            path_exe: repr.path_exe,
            desktop_shortcut: repr.desktop_shortcut,
            file_types,
            icon,
            round_icon: repr.round_icon,
            aspect: repr.aspect,
            background,
            background_dark,
            uninstall_background,
            arrow,
            scope_default: repr.scope_default,
            scope_locked: repr.scope_locked,
            source: resolve(&dir, &repr.source)?,
        };
        config.check_folder_names()?;
        config.check_path_exe()?;
        check_file_types(&config.file_types).map_err(ConfigError::BadFileType)?;
        config.check_background()?;
        Ok(config)
    }

    /// 有深色模式的背景圖、不是預設的視窗比例，或解除安裝畫面的背景和安裝畫面不同時，
    /// 一定要有背景圖。不檢查圖片檔案是否存在。
    fn check_background(&self) -> Result<(), ConfigError> {
        if self.background.is_none()
            && (self.background_dark.is_some()
                || self.aspect != Aspect::Standard
                || self.uninstall_background != UninstallBackground::Same)
        {
            return Err(ConfigError::NeedsBackground);
        }
        Ok(())
    }

    /// 檢查安裝資料夾名稱；撞名時的名稱有填的話也要檢查，而且不能跟安裝資料夾名稱一樣。
    fn check_folder_names(&self) -> Result<(), ConfigError> {
        check_folder_name(&self.folder_name)
            .map_err(|why| ConfigError::BadFolderName(why.to_string()))?;
        let Some(name) = &self.conflict_folder_name else {
            return Ok(());
        };
        check_folder_name(name)
            .map_err(|why| ConfigError::BadConflictFolderName(why.to_string()))?;
        if name.eq_ignore_ascii_case(&self.folder_name) {
            return Err(ConfigError::BadConflictFolderName(
                "不能跟安裝資料夾名一樣（不分大小寫）".to_string(),
            ));
        }
        Ok(())
    }

    /// 檢查要加進 PATH 的執行檔：副檔名和會出現在 PATH 裡的資料夾名稱。不檢查檔案是否存在。
    fn check_path_exe(&self) -> Result<(), ConfigError> {
        let Some(path_exe) = &self.path_exe else {
            return Ok(());
        };
        let dir = path_exe.rsplit_once('/').map_or("", |(dir, _)| dir);
        let safe = path_dir_is_safe(dir)
            && path_dir_is_safe(&self.folder_name)
            && self
                .conflict_folder_name
                .as_deref()
                .is_none_or(path_dir_is_safe);
        if !path_exe.to_ascii_lowercase().ends_with(".exe") || !safe {
            return Err(ConfigError::BadPathExe(path_exe.clone()));
        }
        Ok(())
    }

    /// 存檔：縮排兩格，先寫暫存檔再改名。可讀 ID 不合格會拒絕。
    pub fn save(&self, path: &Path) -> Result<(), ConfigError> {
        self.check_folder_names()?;
        self.check_path_exe()?;
        check_file_types(&self.file_types).map_err(ConfigError::BadFileType)?;
        self.check_background()?;
        let dir = config_dir(path)?;
        let icon = match &self.icon {
            IconSource::None => IconRepr::None,
            IconSource::FromMainExe => IconRepr::FromMainExe,
            IconSource::Png(p) => IconRepr::Png {
                path: store_path(&dir, p)?,
            },
        };
        let store_opt = |p: &Option<PathBuf>| -> Result<Option<String>, ConfigError> {
            match p {
                Some(p) => Ok(Some(store_path(&dir, p)?)),
                None => Ok(None),
            }
        };
        let uninstall_background = match &self.uninstall_background {
            UninstallBackground::Same => UninstallRepr::Same,
            UninstallBackground::Plain => UninstallRepr::None,
            UninstallBackground::Image(p) => UninstallRepr::Image {
                path: store_path(&dir, p)?,
            },
        };
        let arrow = match &self.arrow {
            ArrowSource::Builtin => ArrowRepr::Builtin,
            ArrowSource::Hidden => ArrowRepr::Hidden,
            ArrowSource::Png(p) => ArrowRepr::Png {
                path: store_path(&dir, p)?,
            },
        };
        let repr = FileRepr {
            format: FORMAT,
            readable_id: normalize_readable_id(&self.readable_id).map_err(ConfigError::BadId)?,
            name: self.name.clone(),
            publisher: self.publisher.clone(),
            copyright: self.copyright.clone(),
            folder_name: self.folder_name.clone(),
            conflict_folder_name: self.conflict_folder_name.clone(),
            main_exe: self.main_exe.clone(),
            path_exe: self.path_exe.clone(),
            desktop_shortcut: self.desktop_shortcut,
            file_types: self.file_types.clone(),
            icon,
            round_icon: self.round_icon,
            aspect: self.aspect,
            background: store_opt(&self.background)?,
            background_dark: store_opt(&self.background_dark)?,
            uninstall_background,
            arrow,
            scope_default: self.scope_default,
            scope_locked: self.scope_locked,
            source: store_path(&dir, &self.source)?,
        };
        let mut text = serde_json::to_string_pretty(&repr).expect("固定結構一定能轉成 JSON");
        text.push('\n');

        let werr = |p: &Path, e: io::Error| ConfigError::Write {
            path: p.display().to_string(),
            source: e,
        };
        let tmp = temp_path(path);
        let result = (|| {
            let mut f = File::create(&tmp).map_err(|e| werr(&tmp, e))?;
            f.write_all(text.as_bytes()).map_err(|e| werr(&tmp, e))?;
            f.sync_all().map_err(|e| werr(&tmp, e))?;
            drop(f);
            fs::rename(&tmp, path).map_err(|e| werr(path, e))
        })();
        if result.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        result
    }

    /// 轉成打包用的 `Plan`。App ID 從可讀 ID 算；版本號直接放進去，格式由 `build` 檢查。
    pub fn to_plan(&self, version: &str) -> Result<Plan, ConfigError> {
        self.check_folder_names()?;
        self.check_path_exe()?;
        check_file_types(&self.file_types).map_err(ConfigError::BadFileType)?;
        self.check_background()?;
        let readable = normalize_readable_id(&self.readable_id).map_err(ConfigError::BadId)?;
        Ok(Plan {
            source: self.source.clone(),
            app_id: app_id_from(&readable),
            app_name: self.name.clone(),
            app_version: version.to_string(),
            publisher: self.publisher.clone(),
            copyright: self.copyright.clone(),
            folder_name: self.folder_name.clone(),
            conflict_folder_name: self.conflict_folder_name.clone(),
            main_exe: self.main_exe.clone(),
            path_exe: self.path_exe.clone(),
            desktop_shortcut: self.desktop_shortcut,
            file_types: self.file_types.clone(),
            icon: self.icon.clone(),
            round_icon: self.round_icon,
            aspect: self.aspect,
            background: self.background.clone(),
            background_dark: self.background_dark.clone(),
            uninstall_background: self.uninstall_background.clone(),
            arrow: self.arrow.clone(),
            scope_default: self.scope_default,
            scope_locked: self.scope_locked,
        })
    }
}

/// 設定檔所在資料夾的絕對路徑。
fn config_dir(config: &Path) -> Result<PathBuf, ConfigError> {
    let abs = std::path::absolute(config).map_err(|e| ConfigError::BadPath {
        path: config.display().to_string(),
        source: e,
    })?;
    Ok(abs.parent().map(Path::to_path_buf).unwrap_or(abs))
}

/// 把檔案裡存的路徑還原成絕對路徑：絕對的照用，相對的接在設定檔資料夾後面。
fn resolve(dir: &Path, stored: &str) -> Result<PathBuf, ConfigError> {
    let p = Path::new(stored);
    let joined = if p.is_absolute() {
        p.to_path_buf()
    } else {
        let mut j = dir.to_path_buf();
        j.extend(stored.split('/').filter(|s| !s.is_empty()));
        j
    };
    std::path::absolute(&joined).map_err(|e| ConfigError::BadPath {
        path: stored.to_string(),
        source: e,
    })
}

/// 存進檔案的樣子：能算相對路徑就存相對（`/` 分隔），不行才存絕對路徑。
fn store_path(dir: &Path, target: &Path) -> Result<String, ConfigError> {
    let abs = std::path::absolute(target).map_err(|e| ConfigError::BadPath {
        path: target.display().to_string(),
        source: e,
    })?;
    Ok(match relative(dir, &abs) {
        Some(rel) => rel,
        None => abs.to_string_lossy().into_owned(),
    })
}

/// 從 `base` 走到 `target` 的相對路徑（兩邊都要是絕對路徑），可以有 `..`。
/// 磁碟代號不同（算不出來）回傳 `None`。比對不分大小寫（Windows 的路徑不分）。
fn relative(base: &Path, target: &Path) -> Option<String> {
    let b: Vec<Component> = base.components().collect();
    let t: Vec<Component> = target.components().collect();
    let same = |x: &Component, y: &Component| {
        x.as_os_str().to_string_lossy().to_lowercase()
            == y.as_os_str().to_string_lossy().to_lowercase()
    };
    // 開頭的磁碟代號（Prefix）和根（RootDir）要一樣，否則算不出來。
    let head = b
        .iter()
        .take_while(|c| matches!(c, Component::Prefix(_) | Component::RootDir))
        .count();
    if head == 0 || t.len() < head || !b[..head].iter().zip(&t).all(|(x, y)| same(x, y)) {
        return None;
    }
    let common = b.iter().zip(&t).take_while(|(x, y)| same(x, y)).count();
    let mut parts: Vec<String> = Vec::new();
    for c in &b[common..] {
        if matches!(c, Component::Normal(_)) {
            parts.push("..".into());
        }
    }
    for c in &t[common..] {
        if let Component::Normal(s) = c {
            parts.push(s.to_string_lossy().into_owned());
        }
    }
    if parts.is_empty() {
        parts.push(".".into());
    }
    Some(parts.join("/"))
}

#[cfg(test)]
mod tests;
