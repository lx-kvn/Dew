//! 打包工具自己的設定：介面語言和最近使用的設定檔。存在 `%LOCALAPPDATA%` 底下的
//! `settings.json`，因為清單裡是這台電腦的路徑，不放在會漫遊的 `%APPDATA%`。

use std::io;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use ui::i18n::Lang;
use ui::product::PRODUCT_NAME;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{FOLDERID_LocalAppData, KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath};

/// 本版本讀寫的檔案格式。
const FORMAT: u64 = 1;
/// 超過這個大小的檔案不讀取內容。
const MAX_SIZE: u64 = 1024 * 1024;
/// 最近使用的清單筆數。歡迎視窗不需要捲動就能全部顯示。
const MAX_RECENT: usize = 6;

/// 介面語言的選擇。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LangChoice {
    #[default]
    System,
    Fixed(Lang),
}

impl LangChoice {
    /// 實際使用的語言。
    pub fn lang(self) -> Lang {
        match self {
            LangChoice::System => Lang::system(),
            LangChoice::Fixed(lang) => lang,
        }
    }

    /// 檔案裡的值。
    fn value(self) -> &'static str {
        match self {
            LangChoice::System => "system",
            LangChoice::Fixed(Lang::ZhTw) => "zh-TW",
            LangChoice::Fixed(Lang::ZhCn) => "zh-CN",
            LangChoice::Fixed(Lang::En) => "en",
            LangChoice::Fixed(Lang::Ja) => "ja",
        }
    }

    /// 不認得的值跟隨系統。
    fn from_value(value: &str) -> Self {
        match value {
            "zh-TW" => LangChoice::Fixed(Lang::ZhTw),
            "zh-CN" => LangChoice::Fixed(Lang::ZhCn),
            "en" => LangChoice::Fixed(Lang::En),
            "ja" => LangChoice::Fixed(Lang::Ja),
            _ => LangChoice::System,
        }
    }
}

/// 最近使用的一個設定檔。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recent {
    pub path: PathBuf,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    pub language: LangChoice,
    pub recent: Vec<Recent>,
}

impl Settings {
    /// 把設定檔移到清單的最前面。
    pub fn remember(&mut self, path: &Path, name: &str) {
        let key = path_key(path);
        self.recent.retain(|r| path_key(&r.path) != key);
        self.recent.insert(
            0,
            Recent {
                path: path.to_path_buf(),
                name: display_name(path, name),
            },
        );
        self.recent.truncate(MAX_RECENT);
    }

    /// 把設定檔從清單移除。比較路徑的方式和 [`Settings::remember`] 相同。
    pub fn forget(&mut self, path: &Path) {
        let key = path_key(path);
        self.recent.retain(|r| path_key(&r.path) != key);
    }

    /// 無法辨識的內容回傳預設值。清單中不正確的項目只略過那一筆。
    fn parse(bytes: &[u8]) -> Self {
        if bytes.len() as u64 > MAX_SIZE {
            return Self::default();
        }
        let Ok(value) = serde_json::from_slice::<Value>(bytes) else {
            return Self::default();
        };
        if value["format"].as_u64() != Some(FORMAT) {
            return Self::default();
        }
        let language = value["language"]
            .as_str()
            .map(LangChoice::from_value)
            .unwrap_or_default();
        let recent = value["recent"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|item| {
                let path = Path::new(item["path"].as_str()?);
                let name = item["name"].as_str()?;
                path.is_absolute().then(|| Recent {
                    path: path.to_path_buf(),
                    name: display_name(path, name),
                })
            })
            .take(MAX_RECENT)
            .collect();
        Settings { language, recent }
    }

    fn to_json(&self) -> String {
        let recent: Vec<Value> = self
            .recent
            .iter()
            // 無法以 Unicode 表示的路徑寫進檔案後會指向別的地方，所以不寫
            .filter_map(|r| Some(json!({ "path": r.path.to_str()?, "name": r.name })))
            .collect();
        json!({ "format": FORMAT, "language": self.language.value(), "recent": recent }).to_string()
    }
}

/// 比較兩個路徑是不是同一個檔案用的字串：不分大小寫，`/` 視為 `\`。
fn path_key(path: &Path) -> String {
    path.to_string_lossy().replace('/', "\\").to_lowercase()
}

/// 清單顯示的名稱。空的時候使用檔名。
fn display_name(path: &Path, name: &str) -> String {
    match name.trim() {
        "" => path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default(),
        name => name.to_string(),
    }
}

/// 設定檔的位置。
#[derive(Clone, Debug)]
pub struct Store {
    path: PathBuf,
}

impl Store {
    /// 使用者的設定檔。取不到系統資料夾時是 `None`。
    pub fn for_user() -> Option<Self> {
        // SAFETY: 回傳的字串由系統配置，讀完立刻用 CoTaskMemFree 釋放。
        let local = unsafe {
            let pwstr =
                SHGetKnownFolderPath(&FOLDERID_LocalAppData, KF_FLAG_DONT_VERIFY, None).ok()?;
            let local = std::ffi::OsString::from_wide(pwstr.as_wide());
            CoTaskMemFree(Some(pwstr.0 as *const _));
            PathBuf::from(local)
        };
        Some(Self::at(local.join(PRODUCT_NAME).join("settings.json")))
    }

    pub fn at(path: PathBuf) -> Self {
        Self { path }
    }

    /// 讀取設定。檔案不存在或無法辨識時是預設值。
    pub fn load(&self) -> Settings {
        let small = std::fs::metadata(&self.path).is_ok_and(|m| m.len() <= MAX_SIZE);
        if !small {
            return Settings::default();
        }
        std::fs::read(&self.path)
            .map(|bytes| Settings::parse(&bytes))
            .unwrap_or_default()
    }

    /// 重新讀取，套用修改，再寫回。
    ///
    /// 檔案存在但讀不到，或是較新版本的格式時不寫入，回傳錯誤。
    pub fn update(&self, change: impl FnOnce(&mut Settings)) -> io::Result<Settings> {
        let mut settings = match std::fs::read(&self.path) {
            Ok(bytes) => {
                let newer = serde_json::from_slice::<Value>(&bytes)
                    .is_ok_and(|v| v["format"].as_f64().is_some_and(|f| f > FORMAT as f64));
                if newer {
                    return Err(io::Error::new(
                        io::ErrorKind::Unsupported,
                        "設定檔由較新的版本建立",
                    ));
                }
                Settings::parse(&bytes)
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Settings::default(),
            Err(e) => return Err(e),
        };
        change(&mut settings);
        self.write(&settings)?;
        Ok(settings)
    }

    /// 先寫到同一個資料夾的暫存檔，再改名取代，讀的人不會看到寫到一半的內容。
    fn write(&self, settings: &Settings) -> io::Result<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut temp = self.path.clone().into_os_string();
        temp.push(format!(".{}.tmp", std::process::id()));
        let temp = PathBuf::from(temp);
        let written = std::fs::write(&temp, settings.to_json())
            .and_then(|()| std::fs::rename(&temp, &self.path));
        if written.is_err() {
            let _ = std::fs::remove_file(&temp);
        }
        written
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 每個測試自己的暫存資料夾，測完刪掉。
    struct Tmp(PathBuf);
    impl Tmp {
        fn new(name: &str) -> Self {
            let p = std::env::temp_dir()
                .join(format!("DewTest-settings-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Tmp(p)
        }

        fn store(&self) -> Store {
            Store::at(self.0.join("settings.json"))
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn paths(s: &Settings) -> Vec<&Path> {
        s.recent.iter().map(|r| r.path.as_path()).collect()
    }

    #[test]
    fn 沒有檔案時使用預設值() {
        let t = Tmp::new("none");
        let s = t.store().load();
        assert_eq!(s.language, LangChoice::System);
        assert!(s.recent.is_empty());
    }

    #[test]
    fn 寫入後讀回相同() {
        let t = Tmp::new("round");
        // 資料夾還不存在時也要寫得進去
        let store = Store::at(t.0.join("新資料夾").join("settings.json"));
        let choices =
            std::iter::once(LangChoice::System).chain(Lang::ALL.into_iter().map(LangChoice::Fixed));
        for language in choices {
            let written = store
                .update(|s| {
                    s.language = language;
                    s.remember(Path::new("C:\\測試\\甲.dew.json"), "甲");
                    s.remember(Path::new("C:\\測試\\乙.dew.json"), "乙");
                })
                .unwrap();
            assert_eq!(written.language, language);
            assert_eq!(written.recent.len(), 2);
            assert_eq!(store.load(), written);
        }
    }

    #[test]
    fn 壞掉的檔案使用預設值() {
        let t = Tmp::new("bad");
        let store = t.store();
        let newer = r#"{"format":2,"language":"en","recent":[]}"#;
        for content in ["", "不是 json", newer] {
            std::fs::write(&store.path, content).unwrap();
            assert_eq!(store.load(), Settings::default(), "{content}");
        }
        let big = format!(
            r#"{{"format":1,"language":"en"{}}}"#,
            " ".repeat(MAX_SIZE as usize)
        );
        std::fs::write(&store.path, big).unwrap();
        assert_eq!(store.load(), Settings::default());
    }

    #[test]
    fn 較新格式不會被覆蓋() {
        let t = Tmp::new("newer");
        let store = t.store();
        let newer = r#"{"format":2,"language":"en","extra":true}"#;
        std::fs::write(&store.path, newer).unwrap();
        assert!(
            store
                .update(|s| s.language = LangChoice::Fixed(Lang::Ja))
                .is_err()
        );
        assert_eq!(std::fs::read_to_string(&store.path).unwrap(), newer);
    }

    #[test]
    fn 一筆不正確時保留其他項目() {
        let t = Tmp::new("partial");
        let store = t.store();
        std::fs::write(
            &store.path,
            r#"{"format":1,"language":"en","recent":[
                {"name":"沒有路徑"},
                {"path":"relative\\a.dew.json","name":"相對路徑"},
                {"path":5,"name":"型別錯誤"},
                {"path":"C:\\x\\good.dew.json","name":"Haze"}
            ]}"#,
        )
        .unwrap();
        let s = store.load();
        assert_eq!(s.language, LangChoice::Fixed(Lang::En));
        assert_eq!(paths(&s), [Path::new("C:\\x\\good.dew.json")]);
        assert_eq!(s.recent[0].name, "Haze");
    }

    #[test]
    fn 不認得的語言跟隨系統() {
        let t = Tmp::new("lang");
        let store = t.store();
        std::fs::write(
            &store.path,
            r#"{"format":1,"language":"fr","recent":[{"path":"C:\\x\\a.dew.json","name":"A"}]}"#,
        )
        .unwrap();
        let s = store.load();
        assert_eq!(s.language, LangChoice::System);
        assert_eq!(s.recent.len(), 1);
    }

    #[test]
    fn 同一個檔案只有一筆() {
        let mut s = Settings::default();
        s.remember(Path::new("C:\\Work\\Haze.dew.json"), "舊名稱");
        s.remember(Path::new("c:/work/HAZE.dew.json"), "  新名稱  ");
        assert_eq!(s.recent.len(), 1);
        assert_eq!(s.recent[0].name, "新名稱");
        // 名稱空白時使用檔名
        s.remember(Path::new("C:\\Work\\Other.dew.json"), "   ");
        assert_eq!(s.recent[0].name, "Other.dew.json");
    }

    #[test]
    fn 從清單移除指定的設定檔() {
        let mut s = Settings::default();
        s.remember(Path::new("C:\\Work\\Haze.dew.json"), "Haze");
        s.remember(Path::new("C:\\Work\\Other.dew.json"), "Other");
        s.forget(Path::new("c:/work/HAZE.dew.json"));
        assert_eq!(paths(&s), [Path::new("C:\\Work\\Other.dew.json")]);
        // 清單裡沒有的路徑不影響其他項目
        s.forget(Path::new("C:\\Work\\None.dew.json"));
        assert_eq!(s.recent.len(), 1);
    }

    #[test]
    fn 最多六筆_最新的在前面() {
        let mut s = Settings::default();
        for i in 1..=7 {
            s.remember(&PathBuf::from(format!("C:\\x\\{i}.dew.json")), "A");
        }
        let want: Vec<PathBuf> = (2..=7)
            .rev()
            .map(|i| PathBuf::from(format!("C:\\x\\{i}.dew.json")))
            .collect();
        assert_eq!(paths(&s), want);
    }

    #[test]
    fn 更新時保留另一個視窗的修改() {
        let t = Tmp::new("two");
        let (a, b) = (t.store(), t.store());
        a.update(|s| s.language = LangChoice::Fixed(Lang::Ja))
            .unwrap();
        b.update(|s| s.remember(Path::new("C:\\x\\a.dew.json"), "A"))
            .unwrap();
        let s = a.load();
        assert_eq!(s.language, LangChoice::Fixed(Lang::Ja));
        assert_eq!(s.recent.len(), 1);
    }

    #[test]
    fn 寫入後沒有留下暫存檔() {
        let t = Tmp::new("temp");
        let store = t.store();
        store.update(|_| {}).unwrap();
        store
            .update(|s| s.language = LangChoice::Fixed(Lang::En))
            .unwrap();
        let names: Vec<_> = std::fs::read_dir(&t.0)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["settings.json"]);
    }
}
