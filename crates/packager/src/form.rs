//! 填資料頁的欄位值和規則。不碰視窗，所以不用開視窗就能測。

use std::path::{Path, PathBuf};

use builder::{
    ArrowSource, Aspect, BuildConfig, IconSource, IdError, NameError, Scan, UninstallBackground,
    default_folder_name, normalize_readable_id, suggest_readable_id,
};
use payload::{
    FileType, FileTypeError, InstallScope, MAX_FILE_TYPES, check_file_types, normalize_ext,
};
use ui::i18n::Lang;

use crate::texts;

/// 撞名時的名稱不合格的原因。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConflictError {
    NonAscii,
    BadChar,
    Trailing,
    Reserved,
    TooLong,
    SameAsFolder(String),
}

impl ConflictError {
    /// 畫面上顯示的原因。
    pub fn text(&self, lang: Lang) -> String {
        match self {
            Self::NonAscii => texts::NAME_ERR_ASCII.get(lang).to_string(),
            Self::BadChar => texts::NAME_ERR_CHAR.get(lang).to_string(),
            Self::Trailing => texts::NAME_ERR_TRAILING.get(lang).to_string(),
            Self::Reserved => texts::NAME_ERR_RESERVED.get(lang).to_string(),
            Self::TooLong => texts::NAME_ERR_LONG.get(lang).to_string(),
            Self::SameAsFolder(name) => texts::NAME_ERR_SAME.fill(lang, &[("p", name)]),
        }
    }
}

/// 「加入 PATH 的執行檔」不能使用的原因。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PathError {
    /// 來源資料夾中沒有這個檔案。
    Missing,
    /// 路徑上的資料夾名稱不能加進 PATH。
    Unsafe,
}

impl PathError {
    /// 畫面上顯示的原因。
    pub fn text(self, lang: Lang) -> &'static str {
        match self {
            Self::Missing => texts::PATH_ERR_MISSING.get(lang),
            Self::Unsafe => texts::PATH_ERR_UNSAFE.get(lang),
        }
    }
}

/// 「可開啟的檔案類型」不能使用的原因。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileTypesError {
    /// 不是正確的副檔名。內容是使用者輸入的那一段文字。
    Bad(String),
    /// 由系統執行的副檔名。內容不含開頭的點。
    Blocked(String),
    /// 重複的副檔名。內容不含開頭的點。
    Duplicate(String),
    /// 數量超過上限。
    TooMany,
}

impl FileTypesError {
    /// 畫面上顯示的原因。
    pub fn text(&self, lang: Lang) -> String {
        match self {
            Self::Bad(e) => texts::FILE_TYPES_ERR_BAD.fill(lang, &[("e", e)]),
            Self::Blocked(e) => texts::FILE_TYPES_ERR_BLOCKED.fill(lang, &[("e", e)]),
            Self::Duplicate(e) => texts::FILE_TYPES_ERR_DUPLICATE.fill(lang, &[("e", e)]),
            Self::TooMany => {
                let n = MAX_FILE_TYPES.to_string();
                texts::FILE_TYPES_ERR_MANY.fill(lang, &[("n", &n)])
            }
        }
    }
}

/// 可讀 ID 欄位：使用者沒動過之前，改名稱或發行者就跟著重算；動過就不再動。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdField {
    pub text: String,
    /// 使用者親手改過，或本來就是設定檔存的
    pub touched: bool,
}

impl IdField {
    /// 名稱或發行者變了：沒動過的話照建議重算（想不出來就清空）。回傳字有沒有變。
    pub fn follow(&mut self, publisher: &str, name: &str) -> bool {
        if self.touched {
            return false;
        }
        let next = suggest_readable_id(publisher, name).unwrap_or_default();
        let changed = next != self.text;
        self.text = next;
        changed
    }

    /// 使用者自己打了字。
    pub fn user_edit(&mut self, text: &str) {
        self.text = text.to_string();
        self.touched = true;
    }
}

/// 五個要使用者看的欄位加上圖示選項。
#[derive(Clone, Debug, PartialEq)]
pub struct Form {
    pub name: String,
    pub version: String,
    pub publisher: String,
    pub id: IdField,
    /// 相對來源資料夾、用 `/` 分隔；資料夾裡沒有 exe 時是空的
    pub main: String,
    /// `main` 真的是來源資料夾裡的檔案
    pub main_ok: bool,
    /// 要加進 PATH 的執行檔，相對來源資料夾、用 `/` 分隔（ADR-0017）。
    path_exe: Option<String>,
    /// `path_exe` 是空的，或是掃描結果中的執行檔。
    path_ok: bool,
    /// 安裝時要不要建立桌面捷徑（ADR-0020）。
    desktop_shortcut: bool,
    /// 「可開啟的檔案類型」輸入框中的文字，照使用者輸入的樣子保存。
    file_types_text: String,
    /// 開啟設定檔時的檔案類型，只用來查詢類型名稱，開啟之後不再修改。
    file_type_names: Vec<FileType>,
    pub icon: IconSource,
    pub round_icon: bool,
    /// 安裝畫面的視窗比例（ADR-0023）。
    aspect: Aspect,
    /// 安裝畫面的背景圖。
    background: Option<PathBuf>,
    /// 深色模式使用的背景圖。
    background_dark: Option<PathBuf>,
    /// 解除安裝畫面的背景圖從哪裡來。
    uninstall_background: UninstallBackground,
    /// 圖示之間的箭頭從哪裡來。
    arrow: ArrowSource,
    /// 預設的安裝範圍（ADR-0015）。
    scope_default: InstallScope,
    /// 是否鎖定範圍。
    scope_locked: bool,
    source: PathBuf,
    /// 設定檔裡的著作權，畫面上不能改，存設定檔時原樣寫回；空的就是自動
    copyright: String,
    /// 撞名時的名稱，照打的字存；用的時候去掉頭尾空白
    conflict_folder_name: String,
    /// 使用者（或舊設定檔）自己指定的安裝資料夾名；沒有就一直跟著名稱和可讀 ID 算
    folder_custom: Option<String>,
    /// 名稱是設定檔的或使用者打的，換主程式時就不重猜
    name_touched: bool,
}

/// 安裝畫面的設定。
#[derive(Clone, Debug, PartialEq)]
pub struct StageSettings {
    pub aspect: Aspect,
    pub background: Option<PathBuf>,
    pub background_dark: Option<PathBuf>,
    pub uninstall_background: UninstallBackground,
    pub arrow: ArrowSource,
}

impl Form {
    /// 掃描結果加上（有的話）設定檔，算出每個欄位的預設值。版本一律從主程式讀。
    pub fn new(scan: &Scan, config: Option<&BuildConfig>) -> Self {
        let main = match config {
            Some(c) => c.main_exe.clone(),
            None => scan.guess_main().unwrap_or_default().to_string(),
        };
        let main_ok = scan.files.iter().any(|f| f.path == main);
        let name = match config {
            Some(c) => c.name.clone(),
            None => guess_name(scan, &main),
        };
        let publisher = config.map(|c| c.publisher.clone()).unwrap_or_default();
        let id = match config {
            Some(c) => IdField {
                text: c.readable_id.clone(),
                touched: true,
            },
            None => IdField {
                text: suggest_readable_id(&publisher, &name).unwrap_or_default(),
                touched: false,
            },
        };
        let path_exe = config.and_then(|c| c.path_exe.clone());
        let path_ok = path_exe.as_ref().is_none_or(|p| scan.exes.contains(p));
        let file_type_names = config.map(|c| c.file_types.clone()).unwrap_or_default();
        let file_types_text = file_type_names
            .iter()
            .map(|ft| format!(".{}", ft.ext))
            .collect::<Vec<_>>()
            .join(", ");
        Self {
            version: guess_version(scan, &main, main_ok),
            name,
            publisher,
            id,
            main,
            main_ok,
            path_exe,
            path_ok,
            desktop_shortcut: config.is_none_or(|c| c.desktop_shortcut),
            file_types_text,
            file_type_names,
            icon: config.map_or(IconSource::FromMainExe, |c| c.icon.clone()),
            round_icon: config.is_some_and(|c| c.round_icon),
            aspect: config.map_or(Aspect::Standard, |c| c.aspect),
            background: config.and_then(|c| c.background.clone()),
            background_dark: config.and_then(|c| c.background_dark.clone()),
            uninstall_background: config
                .map_or_else(Default::default, |c| c.uninstall_background.clone()),
            arrow: config.map_or(ArrowSource::Builtin, |c| c.arrow.clone()),
            scope_default: config.map_or(InstallScope::User, |c| c.scope_default),
            scope_locked: config.is_some_and(|c| c.scope_locked),
            source: scan.source.clone(),
            copyright: config.map(|c| c.copyright.clone()).unwrap_or_default(),
            conflict_folder_name: config
                .and_then(|c| c.conflict_folder_name.clone())
                .unwrap_or_default(),
            // 設定檔的資料夾名剛好是當初從名稱自動算的，就當作「跟著名稱」
            folder_custom: config
                .filter(|c| c.folder_name != auto_folder(&c.name, &c.readable_id))
                .map(|c| c.folder_name.clone()),
            name_touched: config.is_some(),
        }
    }

    pub fn source_dir(&self) -> &Path {
        &self.source
    }

    /// 安裝畫面目前的設定。
    pub fn stage(&self) -> StageSettings {
        StageSettings {
            aspect: self.aspect,
            background: self.background.clone(),
            background_dark: self.background_dark.clone(),
            uninstall_background: self.uninstall_background.clone(),
            arrow: self.arrow.clone(),
        }
    }

    /// 寫入安裝畫面的設定。沒有背景圖時不保留深色背景圖、解除安裝畫面的設定和比例，因為
    /// 設定檔不接受這種組合。
    pub fn set_stage(&mut self, s: StageSettings) {
        let has_background = s.background.is_some();
        self.aspect = if has_background {
            s.aspect
        } else {
            Aspect::Standard
        };
        self.background_dark = s.background_dark.filter(|_| has_background);
        self.uninstall_background = if has_background {
            s.uninstall_background
        } else {
            UninstallBackground::Same
        };
        self.background = s.background;
        self.arrow = s.arrow;
    }

    pub fn set_name(&mut self, s: &str) {
        self.name = s.to_string();
        self.name_touched = true;
        self.id.follow(&self.publisher, &self.name);
    }

    pub fn set_publisher(&mut self, s: &str) {
        self.publisher = s.to_string();
        self.id.follow(&self.publisher, &self.name);
    }

    pub fn set_conflict(&mut self, s: &str) {
        self.conflict_folder_name = s.to_string();
    }

    pub fn conflict_text(&self) -> &str {
        &self.conflict_folder_name
    }

    pub fn file_types_text(&self) -> &str {
        &self.file_types_text
    }

    pub fn set_file_types(&mut self, s: &str) {
        self.file_types_text = s.to_string();
    }

    /// 把輸入框的文字整理成檔案類型的清單。
    fn parse_file_types(&self) -> Result<Vec<FileType>, FileTypesError> {
        let mut list: Vec<FileType> = Vec::new();
        let parts = self
            .file_types_text
            .split(|c: char| c.is_whitespace() || matches!(c, ',' | '，' | '、' | ';' | '；'));
        for part in parts {
            if part.is_empty() || part == "." {
                continue;
            }
            let ext = normalize_ext(part).map_err(|_| FileTypesError::Bad(part.to_string()))?;
            let name = self
                .file_type_names
                .iter()
                .find(|ft| ft.ext == ext)
                .and_then(|ft| ft.name.clone());
            list.push(FileType { ext, name });
            match check_file_types(&list) {
                Ok(()) => {}
                Err(FileTypeError::TooMany) => return Err(FileTypesError::TooMany),
                Err(FileTypeError::BlockedExt(e)) => return Err(FileTypesError::Blocked(e)),
                Err(FileTypeError::DuplicateExt(e)) => return Err(FileTypesError::Duplicate(e)),
                Err(
                    FileTypeError::EmptyExt
                    | FileTypeError::ExtTooLong(_)
                    | FileTypeError::BadExt(_)
                    | FileTypeError::BadName(_),
                ) => return Err(FileTypesError::Bad(part.to_string())),
            }
        }
        Ok(list)
    }

    /// 「可開啟的檔案類型」不能使用的原因。
    pub fn file_types_error(&self) -> Option<FileTypesError> {
        self.parse_file_types().err()
    }

    /// 沒填撞名時的名稱時預設用什麼：「`<安裝資料夾名> 2`」。
    pub fn conflict_default(&self) -> String {
        format!("{} 2", self.folder_name())
    }

    /// 換主程式：版本重讀；名稱沒被動過就重猜，可讀 ID 沒動過就跟著重算。
    pub fn set_main(&mut self, scan: &Scan, main: &str) {
        self.main = main.to_string();
        self.main_ok = scan.files.iter().any(|f| f.path == self.main);
        self.version = guess_version(scan, &self.main, self.main_ok);
        if !self.name_touched {
            self.name = guess_name(scan, &self.main);
        }
        self.id.follow(&self.publisher, &self.name);
    }

    /// 把要打包的資料夾換成 `scan` 掃描的那一個，使用者填寫的資料保留。
    /// 找不到原本的主程式時不自動選擇其他檔案，也不重新推測名稱。
    pub fn change_source(&mut self, scan: &Scan) {
        self.source = scan.source.clone();
        self.main_ok = scan.files.iter().any(|f| f.path == self.main);
        self.version = guess_version(scan, &self.main, self.main_ok);
        if !self.name_touched && self.main_ok {
            self.name = guess_name(scan, &self.main);
            self.id.follow(&self.publisher, &self.name);
        }
        self.path_ok = self.path_exe.as_ref().is_none_or(|p| scan.exes.contains(p));
    }

    /// 實際會用的安裝資料夾名：自己指定過的照留，不然跟著現在的名稱和可讀 ID 算。
    pub fn folder_name(&self) -> String {
        self.folder_custom
            .clone()
            .unwrap_or_else(|| auto_folder(self.name.trim(), &self.id.text))
    }

    /// 可讀 ID 不合格的原因。沒動過又是空的（還沒輪到使用者填）不算，免得一打開就一片紅。
    pub fn id_error(&self) -> Option<IdError> {
        if !self.id.touched && self.id.text.trim().is_empty() {
            return None;
        }
        normalize_readable_id(&self.id.text).err()
    }

    /// 撞名時的名稱不合格的原因；沒填（或只有空白）不算錯。
    pub fn conflict_error(&self) -> Option<ConflictError> {
        let s = self.conflict_folder_name.trim();
        if s.is_empty() {
            return None;
        }
        if let Err(e) = builder::check_folder_name(s) {
            return Some(match e {
                NameError::NonAscii => ConflictError::NonAscii,
                NameError::Control | NameError::BadChar => ConflictError::BadChar,
                NameError::Empty | NameError::DotOrDotDot | NameError::Trailing => {
                    ConflictError::Trailing
                }
                NameError::Reserved => ConflictError::Reserved,
                NameError::TooLong => ConflictError::TooLong,
            });
        }
        let folder = self.folder_name();
        if s.eq_ignore_ascii_case(&folder) {
            return Some(ConflictError::SameAsFolder(folder));
        }
        None
    }

    /// 要加進 PATH 的執行檔；沒有就是不加。
    pub fn path_exe(&self) -> Option<&str> {
        self.path_exe.as_deref()
    }

    /// 選擇要加進 PATH 的執行檔。`exe` 必須來自掃描結果。
    pub fn set_path_exe(&mut self, exe: Option<&str>) {
        self.path_exe = exe.map(str::to_string);
        self.path_ok = true;
    }

    /// 「加入 PATH 的執行檔」不能使用的原因；沒有選擇檔案時不算錯。
    pub fn path_error(&self) -> Option<PathError> {
        let exe = self.path_exe.as_deref()?;
        if !self.path_ok {
            return Some(PathError::Missing);
        }
        let dir = exe.rsplit_once('/').map_or("", |(dir, _)| dir);
        let folder = self.folder_name();
        let safe = [dir, folder.as_str(), self.conflict_folder_name.trim()]
            .into_iter()
            .all(payload::path_dir_is_safe);
        (!safe).then_some(PathError::Unsafe)
    }

    /// 版本號比不出新舊時的提示。不影響「製作安裝檔」能不能按。
    pub fn version_warning(&self) -> bool {
        !builder::version_is_comparable(&self.version)
    }

    /// 「製作安裝檔」能不能按。
    pub fn can_make(&self) -> bool {
        !self.name.trim().is_empty()
            && !self.version.trim().is_empty()
            && normalize_readable_id(&self.id.text).is_ok()
            && self.main_ok
            && self.conflict_error().is_none()
            && self.path_error().is_none()
            && self.file_types_error().is_none()
    }

    /// 把目前的值組成打包設定和版本字串。欄位不合格回 `None`。
    pub fn build_config(&self) -> Option<(BuildConfig, String)> {
        if !self.can_make() {
            return None;
        }
        let name = self.name.trim().to_string();
        let folder_name = self.folder_name();
        let conflict = match self.conflict_folder_name.trim() {
            "" => None,
            s => Some(s.to_string()),
        };
        let config = BuildConfig {
            readable_id: normalize_readable_id(&self.id.text).ok()?,
            name,
            publisher: self.publisher.trim().to_string(),
            copyright: self.copyright.clone(),
            folder_name,
            conflict_folder_name: conflict,
            main_exe: self.main.clone(),
            path_exe: self.path_exe.clone(),
            desktop_shortcut: self.desktop_shortcut,
            file_types: self.parse_file_types().ok()?,
            icon: self.icon.clone(),
            round_icon: self.round_icon,
            aspect: self.aspect,
            background: self.background.clone(),
            background_dark: self.background_dark.clone(),
            uninstall_background: self.uninstall_background.clone(),
            arrow: self.arrow.clone(),
            scope_default: self.scope_default,
            scope_locked: self.scope_locked,
            source: self.source.clone(),
        };
        Some((config, self.version.trim().to_string()))
    }

    /// 預設的安裝範圍。
    pub fn scope_default(&self) -> InstallScope {
        self.scope_default
    }

    /// 是否鎖定範圍。
    pub fn scope_locked(&self) -> bool {
        self.scope_locked
    }

    /// 切換預設範圍：User ↔ Machine。
    pub fn toggle_scope_machine(&mut self) {
        self.scope_default = match self.scope_default {
            InstallScope::User => InstallScope::Machine,
            InstallScope::Machine => InstallScope::User,
        };
    }

    /// 切換是否鎖定。
    pub fn toggle_scope_locked(&mut self) {
        self.scope_locked = !self.scope_locked;
    }

    /// 是否建立桌面捷徑。
    pub fn desktop_shortcut(&self) -> bool {
        self.desktop_shortcut
    }

    /// 切換是否建立桌面捷徑。
    pub fn toggle_desktop_shortcut(&mut self) {
        self.desktop_shortcut = !self.desktop_shortcut;
    }
}

/// 從名稱自動算的安裝資料夾名，取不出來改用可讀 ID 的最後一段，再取不出來用 `App`。
fn auto_folder(name: &str, readable_id: &str) -> String {
    default_folder_name(name, readable_id)
}

fn guess_name(scan: &Scan, main: &str) -> String {
    if main.is_empty() {
        // 資料夾裡沒有 exe：用資料夾名
        return scan
            .source
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
    }
    scan.guess_name(main)
}

fn guess_version(scan: &Scan, main: &str, main_ok: bool) -> String {
    if !main_ok {
        return String::new();
    }
    scan.guess_version(main).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use builder::ScanFile;

    /// 假的掃描結果：檔案不存在，所以名稱從檔名猜、版本讀不到。
    fn scan(exes: &[&str]) -> Scan {
        Scan {
            source: PathBuf::from("Nope").join("my-folder"),
            files: exes
                .iter()
                .map(|p| ScanFile {
                    path: (*p).to_string(),
                    size: 10,
                })
                .collect(),
            total_bytes: 10 * exes.len() as u64,
            exes: exes.iter().map(|p| (*p).to_string()).collect(),
        }
    }

    #[test]
    fn 開啟有背景和箭頭的設定檔再產生設定時值不改變() {
        let mut cfg = config("com.lai.haze");
        cfg.aspect = Aspect::Wide;
        cfg.background = Some(PathBuf::from("bg.jpg"));
        cfg.background_dark = Some(PathBuf::from("dark.jpg"));
        cfg.arrow = ArrowSource::Png(PathBuf::from("arrow.png"));
        for arrow in [cfg.arrow.clone(), ArrowSource::Hidden] {
            cfg.arrow = arrow;
            let mut form = Form::new(&scan(&["Haze.exe"]), Some(&cfg));
            form.version = "1.0".into();
            let (saved, _) = form.build_config().expect("欄位都合格");
            assert_eq!(saved.aspect, cfg.aspect);
            assert_eq!(saved.background, cfg.background);
            assert_eq!(saved.background_dark, cfg.background_dark);
            assert_eq!(saved.arrow, cfg.arrow);
        }
    }

    #[test]
    fn 解除安裝畫面的三種設定從設定檔讀出再寫回時不改變() {
        for want in [
            UninstallBackground::Same,
            UninstallBackground::Plain,
            UninstallBackground::Image(PathBuf::from("uninstall.jpg")),
        ] {
            let mut cfg = config("com.lai.haze");
            cfg.background = Some(PathBuf::from("bg.jpg"));
            cfg.uninstall_background = want.clone();
            let mut form = Form::new(&scan(&["Haze.exe"]), Some(&cfg));
            form.version = "1.0".into();
            assert_eq!(form.stage().uninstall_background, want);
            let (saved, _) = form.build_config().expect("欄位都合格");
            assert_eq!(saved.uninstall_background, want);
        }
    }

    #[test]
    fn 移除背景圖時解除安裝畫面恢復為與安裝畫面相同() {
        let mut cfg = config("com.lai.haze");
        cfg.background = Some(PathBuf::from("bg.jpg"));
        cfg.uninstall_background = UninstallBackground::Plain;
        let mut form = Form::new(&scan(&["Haze.exe"]), Some(&cfg));
        let mut settings = form.stage();
        settings.background = None;
        form.set_stage(settings);
        assert_eq!(form.stage().uninstall_background, UninstallBackground::Same);
    }

    fn config(id: &str) -> BuildConfig {
        BuildConfig {
            readable_id: id.to_string(),
            name: "Haze".into(),
            publisher: "Lai".into(),
            copyright: "© 2024 Lai".into(),
            folder_name: "HazeDir".into(),
            conflict_folder_name: None,
            main_exe: "Haze.exe".into(),
            path_exe: None,
            desktop_shortcut: false,
            file_types: Vec::new(),
            icon: IconSource::None,
            round_icon: true,
            aspect: Aspect::Standard,
            background: None,
            background_dark: None,
            uninstall_background: Default::default(),
            arrow: ArrowSource::Builtin,
            scope_default: InstallScope::User,
            scope_locked: false,
            source: PathBuf::from("Nope"),
        }
    }

    /// 另一個資料夾的掃描結果。
    fn other_scan(exes: &[&str]) -> Scan {
        Scan {
            source: PathBuf::from("Nope").join("other-folder"),
            ..scan(exes)
        }
    }

    #[test]
    fn 換到有相同主程式的資料夾只改來源和版本() {
        let mut f = Form::new(&scan(&["Haze.exe"]), Some(&config("com.lai.haze")));
        f.version = "1.2.3".into();
        let before = f.clone();
        let next = other_scan(&["Haze.exe"]);
        f.change_source(&next);
        assert_eq!(f.source_dir(), next.source);
        assert_eq!(f.version, "", "版本重新讀取，假的檔案讀不到");
        assert!(f.main_ok);
        let want = Form {
            source: next.source.clone(),
            version: String::new(),
            ..before
        };
        assert_eq!(format!("{f:?}"), format!("{want:?}"));
    }

    #[test]
    fn 換到沒有主程式的資料夾不改主程式() {
        let mut f = Form::new(&scan(&["Haze.exe"]), None);
        f.set_publisher("Lai");
        f.version = "1.0.0".into();
        assert!(f.can_make());
        f.change_source(&other_scan(&["Other.exe"]));
        assert_eq!(f.main, "Haze.exe");
        assert!(!f.main_ok);
        assert_eq!(f.name, "Haze", "找不到主程式時不重新推測名稱");
        f.version = "1.0.0".into();
        assert!(!f.can_make());
    }

    #[test]
    fn 換資料夾後重新檢查加入_path_的執行檔() {
        let first = scan(&["Haze.exe", "tool.exe"]);
        let mut f = Form::new(&first, None);
        f.set_path_exe(Some("tool.exe"));
        f.change_source(&other_scan(&["Haze.exe"]));
        assert_eq!(f.path_exe(), Some("tool.exe"));
        assert_eq!(f.path_error(), Some(PathError::Missing));
        f.change_source(&first);
        assert_eq!(f.path_error(), None);
    }

    #[test]
    fn 換資料夾後只有沒改過的名稱會重新推測() {
        let mut f = Form::new(&scan(&["Haze.exe"]), None);
        f.name = "舊的推測".into();
        f.change_source(&other_scan(&["Haze.exe"]));
        assert_eq!(f.name, "Haze");

        f.set_name("My App");
        f.change_source(&other_scan(&["Haze.exe"]));
        assert_eq!(f.name, "My App");
    }

    #[test]
    fn 沒有設定檔時從主程式猜預設值() {
        let f = Form::new(&scan(&["Haze.exe"]), None);
        assert_eq!(f.name, "Haze");
        assert_eq!(f.main, "Haze.exe");
        assert!(f.main_ok);
        assert_eq!(f.version, "");
        assert_eq!(f.publisher, "");
        // 發行者是空的，想不出可讀 ID
        assert_eq!(f.id.text, "");
        assert!(!f.id.touched);
        assert_eq!(f.icon, IconSource::FromMainExe);
        assert!(!f.round_icon);
    }

    #[test]
    fn 可讀_id_沒動過就跟著名稱和發行者重算() {
        let mut f = Form::new(&scan(&["Haze.exe"]), None);
        f.set_publisher("Lai");
        assert_eq!(f.id.text, "com.lai.haze");
        f.set_name("Cloud Nine");
        assert_eq!(f.id.text, "com.lai.cloud-nine");
        f.set_name("");
        assert_eq!(f.id.text, "", "想不出來就清空");
    }

    #[test]
    fn 可讀_id_使用者改過就不再動() {
        let mut f = Form::new(&scan(&["Haze.exe"]), None);
        f.set_publisher("Lai");
        f.id.user_edit("org.mine.haze");
        assert!(f.id.touched);
        f.set_name("Other");
        f.set_publisher("Someone");
        assert_eq!(f.id.text, "org.mine.haze");
        // 改成空的也算改過
        f.id.user_edit("");
        f.set_name("Again");
        assert_eq!(f.id.text, "");
    }

    #[test]
    fn 設定檔的欄位照填且可讀_id_不重算() {
        let cfg = config("com.lai.haze");
        let mut f = Form::new(&scan(&["Haze.exe"]), Some(&cfg));
        assert_eq!(f.name, "Haze");
        assert_eq!(f.publisher, "Lai");
        assert_eq!(f.id.text, "com.lai.haze");
        assert!(f.id.touched);
        assert_eq!(f.icon, IconSource::None);
        assert!(f.round_icon);
        f.set_name("Renamed");
        assert_eq!(f.id.text, "com.lai.haze");
        // 著作權畫面上沒有欄位，存回設定檔時要原樣帶著
        f.version = "1.0".into();
        let (out, _) = f.build_config().unwrap();
        assert_eq!(out.copyright, "© 2024 Lai");
    }

    #[test]
    fn 設定檔的_path_exe_原樣寫回() {
        let mut cfg = config("com.lai.haze");
        cfg.path_exe = Some("Haze.exe".into());
        let mut f = Form::new(&scan(&["Haze.exe"]), Some(&cfg));
        f.version = "1.0".into();
        let (out, _) = f.build_config().unwrap();
        assert_eq!(out.path_exe.as_deref(), Some("Haze.exe"));
        let mut f = Form::new(&scan(&["Haze.exe"]), None);
        f.version = "1.0".into();
        f.id.user_edit("com.lai.haze");
        assert_eq!(f.build_config().unwrap().0.path_exe, None);
    }

    #[test]
    fn 設定檔的_file_types_原樣寫回() {
        let mut cfg = config("com.lai.haze");
        cfg.file_types = vec![
            payload::FileType {
                ext: "haze".into(),
                name: Some("Haze 專案".into()),
            },
            payload::FileType {
                ext: "hzt".into(),
                name: None,
            },
        ];
        let mut f = Form::new(&scan(&["Haze.exe"]), Some(&cfg));
        f.version = "1.0".into();
        let (out, _) = f.build_config().unwrap();
        assert_eq!(out.file_types, cfg.file_types);
        let mut f = Form::new(&scan(&["Haze.exe"]), None);
        f.version = "1.0".into();
        f.id.user_edit("com.lai.haze");
        assert!(f.build_config().unwrap().0.file_types.is_empty());
    }

    #[test]
    fn 檔案類型_分隔的寫法() {
        for input in [
            ".haze, .hzt",
            "haze，hzt",
            ".haze、.hzt",
            ".haze;.hzt",
            "HAZE　.Hzt",
        ] {
            let mut f = ready_form();
            f.set_file_types(input);
            assert_eq!(f.file_types_error(), None, "{input}");
            let (cfg, _) = f.build_config().unwrap();
            let exts: Vec<&str> = cfg.file_types.iter().map(|t| t.ext.as_str()).collect();
            assert_eq!(exts, vec!["haze", "hzt"], "{input}");
        }
    }

    #[test]
    fn 檔案類型_空白和還沒輸入完的點不算錯() {
        for input in ["", " , ", ".", ".haze, ."] {
            let mut f = ready_form();
            f.set_file_types(input);
            assert_eq!(f.file_types_error(), None, "{input:?}");
        }
        for input in ["", " , ", "."] {
            let mut f = ready_form();
            f.set_file_types(input);
            let (cfg, _) = f.build_config().unwrap();
            assert!(cfg.file_types.is_empty(), "{input:?}");
        }
    }

    #[test]
    fn 檔案類型_錯誤依照輸入的順序() {
        let err = |s: &str| {
            let mut f = ready_form();
            f.set_file_types(s);
            f.file_types_error()
        };
        assert_eq!(
            err(".haze, a*b, .exe"),
            Some(FileTypesError::Bad("a*b".into()))
        );
        assert_eq!(
            err(".exe, a*b"),
            Some(FileTypesError::Blocked("exe".into()))
        );
        assert_eq!(
            err(".haze, HAZE"),
            Some(FileTypesError::Duplicate("haze".into()))
        );
        let long = format!(".{}", "a".repeat(33));
        assert_eq!(err(&long), Some(FileTypesError::Bad(long.clone())));
        let many: Vec<String> = (0..33).map(|i| format!(".e{i}")).collect();
        assert_eq!(err(&many.join(", ")), Some(FileTypesError::TooMany));
        let ok: Vec<String> = (0..32).map(|i| format!(".e{i}")).collect();
        assert_eq!(err(&ok.join(", ")), None);
    }

    #[test]
    fn 檔案類型_有錯誤時不能製作() {
        let mut f = ready_form();
        assert!(f.can_make());
        f.set_file_types(".exe");
        assert!(!f.can_make());
        assert!(f.build_config().is_none());
        f.set_file_types(".haze");
        assert!(f.can_make());
        assert_eq!(
            f.build_config().unwrap().0.file_types,
            vec![FileType {
                ext: "haze".into(),
                name: None,
            }]
        );
    }

    #[test]
    fn 檔案類型_錯誤訊息包含完整的副檔名() {
        for lang in Lang::ALL {
            assert!(
                FileTypesError::Blocked("exe".into())
                    .text(lang)
                    .contains(".exe"),
                "{lang:?}"
            );
            assert!(
                FileTypesError::Duplicate("exe".into())
                    .text(lang)
                    .contains(".exe"),
                "{lang:?}"
            );
            assert!(
                FileTypesError::Bad("a*b".into()).text(lang).contains("a*b"),
                "{lang:?}"
            );
            assert!(
                FileTypesError::TooMany.text(lang).contains("32"),
                "{lang:?}"
            );
        }
    }

    #[test]
    fn 檔案類型_名稱依照副檔名保留() {
        let mut cfg = config("com.lai.haze");
        cfg.file_types = vec![
            FileType {
                ext: "haze".into(),
                name: Some("Haze 專案".into()),
            },
            FileType {
                ext: "hzt".into(),
                name: None,
            },
        ];
        let mut f = Form::new(&scan(&["Haze.exe"]), Some(&cfg));
        f.version = "1.0".into();
        f.set_file_types(".new, .haze");
        let (out, _) = f.build_config().unwrap();
        assert_eq!(
            out.file_types,
            vec![
                FileType {
                    ext: "new".into(),
                    name: None,
                },
                FileType {
                    ext: "haze".into(),
                    name: Some("Haze 專案".into()),
                },
            ]
        );
        f.set_file_types("");
        f.set_file_types(".haze");
        let (out, _) = f.build_config().unwrap();
        assert_eq!(
            out.file_types,
            vec![FileType {
                ext: "haze".into(),
                name: Some("Haze 專案".into()),
            }]
        );
    }

    #[test]
    fn path_exe_不存在時不能製作_清除後可以() {
        let mut cfg = config("com.lai.haze");
        cfg.path_exe = Some("tools/gone.exe".into());
        let mut f = Form::new(&scan(&["Haze.exe"]), Some(&cfg));
        f.version = "1.0".into();
        assert_eq!(f.path_error(), Some(PathError::Missing));
        assert!(!f.can_make());
        assert_eq!(f.path_exe(), Some("tools/gone.exe"));
        f.set_path_exe(None);
        assert_eq!(f.path_error(), None);
        assert!(f.can_make());
        assert_eq!(f.build_config().unwrap().0.path_exe, None);
    }

    #[test]
    fn 資料夾名稱不能加進_path_時不能製作() {
        for bad in ["a;b", "100%"] {
            let exe = format!("{bad}/Tool.exe");
            let s = scan(&["Haze.exe", "bin/Tool.exe", &exe]);
            // 依序是安裝資料夾名稱、備用資料夾名稱、執行檔所在的資料夾。
            for case in 0..3 {
                let mut cfg = config("com.lai.haze");
                cfg.path_exe = Some("bin/Tool.exe".into());
                match case {
                    0 => cfg.folder_name = bad.into(),
                    1 => cfg.conflict_folder_name = Some(bad.into()),
                    _ => cfg.path_exe = Some(exe.clone()),
                }
                let mut f = Form::new(&s, Some(&cfg));
                f.version = "1.0".into();
                assert_eq!(f.path_error(), Some(PathError::Unsafe), "{bad} {case}");
                assert!(!f.can_make(), "{bad} {case}");
                f.set_path_exe(None);
                assert_eq!(f.path_error(), None, "{bad} {case}");
                assert!(f.can_make(), "{bad} {case}");
            }
        }
    }

    #[test]
    fn 換主程式不改變_path_exe() {
        let s = scan(&["Haze.exe", "Tool.exe"]);
        let mut f = Form::new(&s, None);
        f.set_path_exe(Some("Tool.exe"));
        f.set_main(&s, "Tool.exe");
        assert_eq!(f.path_exe(), Some("Tool.exe"));
        f.set_main(&s, "Haze.exe");
        assert_eq!(f.path_exe(), Some("Tool.exe"));
    }

    #[test]
    fn 換主程式時沒動過的名稱會重猜_動過的不會() {
        let s = scan(&["Haze.exe", "Tool.exe"]);
        let mut f = Form::new(&s, None);
        f.set_main(&s, "Tool.exe");
        assert_eq!(f.name, "Tool");
        f.set_name("Mine");
        f.set_main(&s, "Haze.exe");
        assert_eq!(f.name, "Mine");
        assert_eq!(f.main, "Haze.exe");
    }

    #[test]
    fn 能不能製作的條件() {
        let mut f = Form::new(&scan(&["Haze.exe"]), None);
        f.version = "1.0".into();
        f.id.user_edit("com.lai.haze");
        assert!(f.can_make());
        f.version = "  ".into();
        assert!(!f.can_make(), "版本空白");
        f.version = "1.0".into();
        f.name = " ".into();
        assert!(!f.can_make(), "名稱空白");
        f.name = "Haze".into();
        f.id.user_edit("Bad ID");
        assert!(!f.can_make(), "可讀 ID 不合格");
        f.id.user_edit("com.lai.haze");
        f.main_ok = false;
        assert!(!f.can_make(), "主程式不在資料夾裡");
    }

    #[test]
    fn 版本號比不出新舊_有提示但能製作() {
        let mut f = Form::new(&scan(&["Haze.exe"]), None);
        f.version = "v1.2".into();
        f.id.user_edit("com.lai.haze");
        assert!(f.version_warning());
        assert!(f.can_make());
    }

    #[test]
    fn 版本號比得出新舊_沒有提示() {
        let mut f = Form::new(&scan(&["Haze.exe"]), None);
        f.version = "1.2.0".into();
        f.id.user_edit("com.lai.haze");
        assert!(!f.version_warning());
    }

    #[test]
    fn 可讀_id_的錯誤只在填了字或動過之後才顯示() {
        let mut f = Form::new(&scan(&["Haze.exe"]), None);
        assert_eq!(f.id_error(), None, "沒動過又是空的");
        f.id.user_edit("");
        assert_eq!(f.id_error(), Some(IdError::Empty));
        f.id.user_edit("Bad ID");
        assert!(matches!(f.id_error(), Some(IdError::BadChar(' '))));
        f.id.user_edit("com.lai.haze");
        assert_eq!(f.id_error(), None);
    }

    #[test]
    fn 組出打包設定和版本() {
        let mut f = Form::new(&scan(&["Haze.exe"]), None);
        assert!(f.build_config().is_none(), "版本和可讀 ID 都還空著");
        f.version = " 0.2.0 ".into();
        f.set_publisher("Lai");
        let (cfg, version) = f.build_config().unwrap();
        assert_eq!(version, "0.2.0");
        assert_eq!(cfg.readable_id, "com.lai.haze");
        assert_eq!(cfg.name, "Haze");
        assert_eq!(cfg.publisher, "Lai");
        assert_eq!(cfg.copyright, "", "沒有設定檔就是自動");
        assert_eq!(cfg.folder_name, "Haze");
        assert_eq!(cfg.main_exe, "Haze.exe");
        assert_eq!(cfg.source, PathBuf::from("Nope").join("my-folder"));

        // 名稱取不出資料夾名就用可讀 ID 的最後一段；設定檔的資料夾名優先
        f.set_name("霧");
        f.id.user_edit("com.lai.fog");
        assert_eq!(f.build_config().unwrap().0.folder_name, "fog");
        let cfg = config("com.lai.haze");
        let mut g = Form::new(&scan(&["Haze.exe"]), Some(&cfg));
        g.version = "1".into();
        assert_eq!(g.build_config().unwrap().0.folder_name, "HazeDir");
    }

    #[test]
    fn 資料夾名_設定檔的是自動算的就跟著名稱改() {
        let mut cfg = config("com.lai.haze");
        cfg.folder_name = "Haze".into();
        let mut f = Form::new(&scan(&["Haze.exe"]), Some(&cfg));
        f.version = "1".into();
        assert_eq!(f.folder_name(), "Haze");
        f.set_name("DewTest Renamed");
        assert_eq!(f.build_config().unwrap().0.folder_name, "DewTest Renamed");
        // 名稱取不出資料夾名就用可讀 ID 的最後一段
        f.set_name("霧");
        assert_eq!(f.folder_name(), "haze");
    }

    #[test]
    fn 資料夾名_名稱全是中文_用可讀_id_的最後一段() {
        let mut f = Form::new(&scan(&["Haze.exe"]), None);
        f.set_name("霧");
        assert_eq!(f.folder_name(), "App", "可讀 ID 還是空的");
        f.id.user_edit("com.lai.wu");
        assert_eq!(f.folder_name(), "wu");
        f.version = "1".into();
        assert_eq!(f.build_config().unwrap().0.folder_name, "wu");
    }

    #[test]
    fn 資料夾名_舊設定檔存的_app_照留() {
        let mut cfg = config("com.lai.wu");
        cfg.name = "霧".into();
        cfg.folder_name = "App".into();
        let f = Form::new(&scan(&["Haze.exe"]), Some(&cfg));
        assert_eq!(f.folder_name(), "App");
    }

    #[test]
    fn 資料夾名_使用者自己指定過的照留() {
        let cfg = config("com.lai.haze");
        let mut f = Form::new(&scan(&["Haze.exe"]), Some(&cfg));
        f.version = "1".into();
        f.set_name("Renamed");
        assert_eq!(f.folder_name(), "HazeDir");
        assert_eq!(f.build_config().unwrap().0.folder_name, "HazeDir");
    }

    #[test]
    fn 資料夾名_沒有設定檔時跟著名稱() {
        let mut f = Form::new(&scan(&["Haze.exe"]), None);
        assert_eq!(f.folder_name(), "Haze");
        f.set_name("Cloud Nine");
        assert_eq!(f.folder_name(), "Cloud Nine");
        f.set_name("  Padded  ");
        assert_eq!(f.folder_name(), "Padded");
    }

    #[test]
    fn 資料夾裡沒有_exe_時用資料夾名且不能製作() {
        let f = Form::new(&scan(&[]), None);
        assert_eq!(f.main, "");
        assert!(!f.main_ok);
        assert_eq!(f.name, "my-folder");
        assert!(!f.can_make());
    }

    /// 填好其他必要欄位，方便測撞名時的名稱。
    fn ready_form() -> Form {
        let mut f = Form::new(&scan(&["Haze.exe"]), None);
        f.version = "1.0".into();
        f.id.user_edit("com.lai.haze");
        f
    }

    #[test]
    fn 撞名時的名稱_空白等於沒填() {
        let mut f = ready_form();
        assert_eq!(f.conflict_error(), None);
        assert!(f.can_make());
        assert_eq!(f.build_config().unwrap().0.conflict_folder_name, None);
        f.set_conflict("  \t ");
        assert_eq!(f.conflict_error(), None);
        assert!(f.can_make());
        assert_eq!(f.build_config().unwrap().0.conflict_folder_name, None);
    }

    #[test]
    fn 撞名時的名稱_合格和去頭尾空白() {
        let mut f = ready_form();
        f.set_conflict("Haze 2");
        assert_eq!(f.conflict_error(), None);
        assert!(f.can_make());
        assert_eq!(
            f.build_config().unwrap().0.conflict_folder_name.as_deref(),
            Some("Haze 2")
        );
        f.set_conflict("  Haze 2  ");
        assert_eq!(f.conflict_text(), "  Haze 2  ");
        assert_eq!(f.conflict_error(), None);
        assert_eq!(
            f.build_config().unwrap().0.conflict_folder_name.as_deref(),
            Some("Haze 2")
        );
    }

    #[test]
    fn 撞名時的名稱_不合格的原因和能力() {
        let mut f = ready_form();
        for (name, want, msg) in [
            (
                "中文",
                ConflictError::NonAscii,
                "只能使用英文字母、數字和符號。",
            ),
            (
                "a/b",
                ConflictError::BadChar,
                r#"不能包含下列字元：\ / : * ? " < > |"#,
            ),
            ("Haze.", ConflictError::Trailing, "結尾不能是空格或句點。"),
            ("CON", ConflictError::Reserved, "這是 Windows 保留的名稱。"),
        ] {
            f.set_conflict(name);
            assert_eq!(f.conflict_error(), Some(want), "{name:?}");
            assert_eq!(
                f.conflict_error().unwrap().text(Lang::ZhTw),
                msg,
                "{name:?}"
            );
            assert!(!f.can_make(), "{name:?}");
        }
    }

    #[test]
    fn 撞名時的名稱_不能跟安裝資料夾名一樣() {
        let mut f = ready_form();
        f.set_conflict("haze");
        assert_eq!(
            f.conflict_error(),
            Some(ConflictError::SameAsFolder("Haze".into()))
        );
        assert_eq!(
            f.conflict_error().unwrap().text(Lang::ZhTw),
            "不能與安裝資料夾「Haze」相同。"
        );
        assert!(!f.can_make());
    }

    #[test]
    fn 撞名時的名稱_改程式名稱造成撞名() {
        let mut f = ready_form();
        f.set_conflict("Foo");
        assert_eq!(f.conflict_error(), None);
        f.set_name("Foo");
        assert_eq!(
            f.conflict_error(),
            Some(ConflictError::SameAsFolder("Foo".into()))
        );
        assert!(!f.can_make());
    }

    #[test]
    fn 撞名時的名稱_從設定檔來再存回去一樣() {
        let mut cfg = config("com.lai.haze");
        cfg.conflict_folder_name = Some("Haze Copy".into());
        let mut f = Form::new(&scan(&["Haze.exe"]), Some(&cfg));
        assert_eq!(f.conflict_text(), "Haze Copy");
        f.version = "1.0".into();
        assert_eq!(
            f.build_config().unwrap().0.conflict_folder_name.as_deref(),
            Some("Haze Copy")
        );
        let none = Form::new(&scan(&["Haze.exe"]), Some(&config("com.lai.haze")));
        assert_eq!(none.conflict_text(), "");
    }

    #[test]
    fn 撞名時的名稱_預設值跟著名稱變() {
        let mut f = Form::new(&scan(&["Haze.exe"]), None);
        assert_eq!(f.conflict_default(), "Haze 2");
        f.set_name("Other");
        assert_eq!(f.conflict_default(), "Other 2");
    }

    #[test]
    fn 撞名時的名稱_跟負載的檢查一致() {
        let folder = Form::new(&scan(&["Haze.exe"]), None).folder_name();
        let mut names: Vec<String> = [
            "Haze 2",
            "Haze Copy",
            "Haze",
            "Haze.",
            "中文",
            "a/b",
            "a:b",
            "CON",
            "CON.txt",
            "COM1",
            "CONIN$",
            "..",
            ".",
            "foo\x01bar",
            "LPT9",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        names.push("A".repeat(255));
        names.push("A".repeat(256));
        for name in &names {
            let mut f = Form::new(&scan(&["Haze.exe"]), None);
            f.set_conflict(name);
            let form_ok = f.conflict_error().is_none();
            let payload_ok =
                builder::check_folder_name(name).is_ok() && !name.eq_ignore_ascii_case(&folder);
            assert_eq!(form_ok, payload_ok, "{name:?}");
        }
    }
    #[test]
    fn 撞名時的名稱_del_允許() {
        let mut f = ready_form();
        f.set_conflict("Haze\u{7f}");
        assert_eq!(f.conflict_error(), None);
    }

    #[test]
    fn 撞名時的名稱_點點() {
        let mut f = ready_form();
        f.set_conflict("..");
        assert_eq!(f.conflict_error(), Some(ConflictError::Trailing));
    }

    #[test]
    fn 撞名時的名稱_太長() {
        let mut f = ready_form();
        f.set_conflict(&"a".repeat(256));
        assert_eq!(f.conflict_error(), Some(ConflictError::TooLong));
    }

    #[test]
    fn 沒有設定檔時預設建立桌面捷徑() {
        let mut f = Form::new(&scan(&["Haze.exe"]), None);
        assert!(f.desktop_shortcut());
        f.version = "1.0".into();
        f.id.user_edit("com.lai.haze");
        assert!(f.build_config().unwrap().0.desktop_shortcut);
    }

    #[test]
    fn 讀設定檔再存回保留桌面捷徑的設定() {
        let mut cfg = config("com.lai.haze");
        let mut f = Form::new(&scan(&["Haze.exe"]), Some(&cfg));
        f.version = "1.0".into();
        assert!(!f.desktop_shortcut());
        assert!(!f.build_config().unwrap().0.desktop_shortcut);

        cfg.desktop_shortcut = true;
        let mut f = Form::new(&scan(&["Haze.exe"]), Some(&cfg));
        f.version = "1.0".into();
        assert!(f.desktop_shortcut());
        assert!(f.build_config().unwrap().0.desktop_shortcut);
    }

    #[test]
    fn 讀設定檔再存回保留範圍() {
        let mut cfg = config("com.lai.haze");
        cfg.scope_default = InstallScope::Machine;
        cfg.scope_locked = true;
        let mut f = Form::new(&scan(&["Haze.exe"]), Some(&cfg));
        f.version = "1.0".into();
        let (out, _) = f.build_config().unwrap();
        assert_eq!(out.scope_default, InstallScope::Machine);
        assert!(out.scope_locked);
    }

    #[test]
    fn 切換範圍() {
        let mut f = ready_form();
        assert_eq!(f.scope_default(), InstallScope::User);
        assert_eq!(
            f.build_config().unwrap().0.scope_default,
            InstallScope::User
        );
        f.toggle_scope_machine();
        assert_eq!(f.scope_default(), InstallScope::Machine);
        assert_eq!(
            f.build_config().unwrap().0.scope_default,
            InstallScope::Machine
        );
        f.toggle_scope_machine();
        assert_eq!(f.scope_default(), InstallScope::User);
        assert_eq!(
            f.build_config().unwrap().0.scope_default,
            InstallScope::User
        );
    }

    #[test]
    fn 切換鎖定() {
        let mut f = ready_form();
        assert!(!f.scope_locked());
        assert!(!f.build_config().unwrap().0.scope_locked);
        f.toggle_scope_locked();
        assert!(f.scope_locked());
        assert!(f.build_config().unwrap().0.scope_locked);
        f.toggle_scope_locked();
        assert!(!f.scope_locked());
        assert!(!f.build_config().unwrap().0.scope_locked);
    }

    #[test]
    fn 切換桌面捷徑() {
        let mut f = ready_form();
        assert!(f.desktop_shortcut());
        assert!(f.build_config().unwrap().0.desktop_shortcut);
        f.toggle_desktop_shortcut();
        assert!(!f.desktop_shortcut());
        assert!(!f.build_config().unwrap().0.desktop_shortcut);
        f.toggle_desktop_shortcut();
        assert!(f.desktop_shortcut());
        assert!(f.build_config().unwrap().0.desktop_shortcut);
    }

    #[test]
    fn 兩個開關互不影響() {
        let mut f = ready_form();
        f.toggle_scope_locked();
        f.toggle_scope_machine();
        assert!(f.scope_locked());
        assert_eq!(f.scope_default(), InstallScope::Machine);
        f.toggle_scope_machine();
        assert!(f.scope_locked());
        assert_eq!(f.scope_default(), InstallScope::User);
        f.toggle_scope_locked();
        assert!(!f.scope_locked());
        assert_eq!(f.scope_default(), InstallScope::User);
    }
}
