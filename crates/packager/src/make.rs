//! 製作安裝檔的背景工作：打包、再把設定檔存在安裝檔旁邊。不碰視窗，所以不用開視窗就能測。

use std::path::{Path, PathBuf};

use builder::{BuildConfig, Progress};
use ui::i18n::Lang;
use ui::product::PRODUCT_NAME;

use crate::texts;

/// 做好了：輸出的路徑、大小，加上要提醒使用者的一行（設定檔沒存成之類的）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Built {
    pub out: PathBuf,
    pub size: u64,
    pub note: Option<String>,
    /// 成功儲存的設定檔。沒有儲存時是 `None`。
    pub config: Option<PathBuf>,
}

/// 安裝檔旁邊那個設定檔要不要寫。
#[derive(Debug, PartialEq, Eq)]
pub enum Sidecar {
    /// 沒有檔案，或本來就是同一個程式的：寫（蓋掉舊的）
    Save,
    /// 已經有別的程式的設定檔（或讀不懂的檔案）：不碰
    KeepOther,
}

/// 看旁邊那個位置的檔案能不能蓋掉：沒有檔案、可讀 ID 一樣就能；可讀 ID 不一樣或讀不懂就不能。
pub fn sidecar_action(path: &Path, readable_id: &str) -> Sidecar {
    if let Err(e) = std::fs::symlink_metadata(path)
        && e.kind() == std::io::ErrorKind::NotFound
    {
        return Sidecar::Save;
    }
    match BuildConfig::load(path) {
        Ok(old) if old.readable_id == readable_id => Sidecar::Save,
        _ => Sidecar::KeepOther,
    }
}

/// 設定檔放在安裝檔旁邊，檔名是 `<安裝資料夾名>.dew.json`（每一版都同一個名字，下一版直接蓋掉）。
pub fn sidecar_path(out: &Path, folder_name: &str) -> PathBuf {
    out.with_file_name(format!("{folder_name}.dew.json"))
}

/// 空殼放在 `Dew.exe` 旁邊。命令列在 `bin` 資料夾裡，會從上一層找到同一個空殼（任務單 125）。
pub fn stub_path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("stub.exe")))
        .unwrap_or_else(|| PathBuf::from("stub.exe"))
}

/// 路徑最後一段（檔名或資料夾名）。分隔符號 `\` 和 `/` 都認。
fn last_part(path: &str) -> &str {
    path.trim_end_matches(['\\', '/'])
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(path)
}

/// 系統錯誤在畫面上的原因。認得的種類回傳一句話（以句號結尾），其他回傳空字串。
pub fn io_reason(e: &std::io::Error, lang: Lang) -> &'static str {
    match e.raw_os_error() {
        // 檔案共用衝突、鎖定衝突
        Some(32) | Some(33) => return texts::IO_IN_USE.get(lang),
        Some(112) => return texts::IO_DISK_FULL.get(lang),
        _ => {}
    }
    match e.kind() {
        std::io::ErrorKind::StorageFull => texts::IO_DISK_FULL.get(lang),
        std::io::ErrorKind::PermissionDenied => texts::IO_DENIED.get(lang),
        std::io::ErrorKind::NotFound => texts::IO_NOT_FOUND.get(lang),
        _ => "",
    }
}

/// 說明和系統原因是兩句話。英文在兩句之間加一個空格，其他語言直接相接。
/// 原因是空的時候只有說明。
fn with_reason(mut message: String, source: &std::io::Error, lang: Lang) -> String {
    let reason = io_reason(source, lang);
    if !reason.is_empty() {
        if lang == Lang::En {
            message.push(' ');
        }
        message.push_str(reason);
    }
    message
}

/// 給畫面看的製作錯誤。命令列的文字見 `BuildError` 的 `Display`，這裡不影響它。
pub fn friendly(e: &builder::BuildError, lang: Lang) -> String {
    use builder::BuildError as E;
    let plain = |text: ui::i18n::Text| text.get(lang).to_string();
    let with_path = |text: ui::i18n::Text, p: &str| text.fill(lang, &[("p", p)]);
    match e {
        E::OutputInsideSource { source, .. } => {
            with_path(texts::ERR_OUT_IN_SOURCE, last_part(source))
        }
        E::ReadSource { path, source } => {
            with_reason(with_path(texts::ERR_READ_SOURCE, path), source, lang)
        }
        E::Link { path } => with_path(texts::ERR_LINK, path),
        E::ReadIcon { path, source } => with_reason(
            with_path(texts::ERR_READ_ICON, last_part(path)),
            source,
            lang,
        ),
        E::ExtractIcon(_) => plain(texts::ERR_EXTRACT_ICON),
        E::RoundIcon(_) => plain(texts::ERR_BAD_PNG),
        E::StampResources(_) => plain(texts::ERR_STAMP),
        E::ReadStub { .. } => with_path(texts::ERR_STUB, &format!("{PRODUCT_NAME}.exe")),
        E::TooLarge => plain(texts::ERR_TOO_LARGE),
        E::Manifest(_) => plain(texts::ERR_MANIFEST),
        E::WriteOutput { path, source } => with_reason(
            with_path(texts::ERR_WRITE_OUT, last_part(path)),
            source,
            lang,
        ),
        E::Payload(payload::PayloadError::Io(e)) => with_reason(plain(texts::ERR_PAYLOAD), e, lang),
        E::Payload(_) => plain(texts::ERR_PAYLOAD),
    }
}

/// 給畫面看的設定檔錯誤。命令列的文字見 `ConfigError` 的 `Display`，這裡不影響它。
pub fn friendly_config(e: &builder::ConfigError, lang: Lang) -> String {
    use builder::ConfigError as C;
    let plain = |text: ui::i18n::Text| text.get(lang).to_string();
    let with_path = |text: ui::i18n::Text, p: &str| text.fill(lang, &[("p", last_part(p))]);
    match e {
        C::Read { path, source } => with_reason(with_path(texts::CFG_READ, path), source, lang),
        C::Write { path, source } => with_reason(with_path(texts::CFG_WRITE, path), source, lang),
        C::Parse { path, .. } => with_path(texts::CFG_PARSE, path),
        C::NewerFormat(_) => texts::CFG_NEWER.fill(lang, &[("app", PRODUCT_NAME)]),
        C::BadFormat(_) => plain(texts::CFG_FORMAT),
        C::BadId(_) => plain(texts::CFG_ID),
        C::BadFolderName(_) => plain(texts::CFG_FOLDER),
        C::BadConflictFolderName(_) => plain(texts::CFG_CONFLICT),
        C::BadPath { path, source } => with_reason(with_path(texts::CFG_PATH, path), source, lang),
    }
}

/// 打包，成功再存設定檔。錯誤回要給使用者看的訊息。
pub fn run(
    cfg: &BuildConfig,
    version: &str,
    out: &Path,
    stub: &Path,
    progress: &mut dyn FnMut(Progress),
    lang: Lang,
) -> Result<Built, String> {
    let plan = cfg
        .to_plan(version)
        .map_err(|e| friendly_config(&e, lang))?;
    let summary = builder::build(&plan, stub, out, progress).map_err(|e| friendly(&e, lang))?;

    let cfg_path = sidecar_path(out, &cfg.folder_name);
    let shown = cfg_path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (note, config) = match sidecar_action(&cfg_path, &cfg.readable_id) {
        Sidecar::Save => match cfg.save(&cfg_path) {
            Ok(()) => (None, Some(cfg_path)),
            Err(e) => (Some(friendly_config(&e, lang)), None),
        },
        Sidecar::KeepOther => (
            Some(texts::CFG_KEPT_OTHER.fill(lang, &[("p", &shown)])),
            None,
        ),
    };
    Ok(Built {
        out: out.to_path_buf(),
        size: summary.output_size,
        note,
        config,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use builder::IconSource;

    /// 每個測試自己的暫存資料夾，測完刪掉。
    struct Tmp(PathBuf);
    impl Tmp {
        fn new(name: &str) -> Self {
            let p =
                std::env::temp_dir().join(format!("DewTest-make-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Tmp(p)
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn config(id: &str, source: &Path) -> BuildConfig {
        BuildConfig {
            readable_id: id.to_string(),
            name: "DewTest App".into(),
            publisher: "Test".into(),
            copyright: String::new(),
            folder_name: "DewTestApp".into(),
            conflict_folder_name: None,
            main_exe: "App.exe".into(),
            icon: IconSource::None,
            round_icon: false,
            scope_default: payload::InstallScope::User,
            scope_locked: false,
            source: source.to_path_buf(),
        }
    }

    #[test]
    fn 旁邊沒有檔案就寫() {
        let t = Tmp::new("none");
        assert_eq!(
            sidecar_action(&t.0.join("A.dew.json"), "com.x.a"),
            Sidecar::Save
        );
    }

    #[test]
    fn 同一個可讀_id_就蓋掉() {
        let t = Tmp::new("same");
        let p = t.0.join("A.dew.json");
        config("com.x.a", &t.0).save(&p).unwrap();
        assert_eq!(sidecar_action(&p, "com.x.a"), Sidecar::Save);
    }

    #[test]
    fn 不同的可讀_id_不蓋() {
        let t = Tmp::new("other");
        let p = t.0.join("A.dew.json");
        config("com.x.other", &t.0).save(&p).unwrap();
        assert_eq!(sidecar_action(&p, "com.x.a"), Sidecar::KeepOther);
    }

    #[test]
    fn 讀不懂的舊檔當作不一樣() {
        let t = Tmp::new("bad");
        let p = t.0.join("A.dew.json");
        std::fs::write(&p, "不是 json").unwrap();
        assert_eq!(sidecar_action(&p, "com.x.a"), Sidecar::KeepOther);
        // 同名的是資料夾也不能蓋
        let d = t.0.join("B.dew.json");
        std::fs::create_dir(&d).unwrap();
        assert_eq!(sidecar_action(&d, "com.x.a"), Sidecar::KeepOther);
    }

    #[test]
    fn 設定檔放在安裝檔旁邊() {
        let out = Path::new("Out").join("X-1.0-setup.exe");
        assert_eq!(
            sidecar_path(&out, "Haze"),
            Path::new("Out").join("Haze.dew.json")
        );
    }

    #[test]
    fn 做完存設定檔_再做一次蓋掉_別的程式的不蓋() {
        let t = Tmp::new("run");
        let src = t.0.join("src");
        std::fs::create_dir(&src).unwrap();
        std::fs::write(src.join("App.exe"), b"MZ fake").unwrap();
        let out_dir = t.0.join("out");
        std::fs::create_dir(&out_dir).unwrap();
        let out = out_dir.join("x.exe");
        // 測試程式自己當空殼
        let stub = std::env::current_exe().unwrap();

        let cfg = config("com.x.a", &src);
        let built = run(&cfg, "1.0", &out, &stub, &mut |_| {}, Lang::ZhTw).unwrap();
        assert!(built.out.is_file());
        assert!(built.size > 0);
        assert_eq!(built.note, None);
        let side = out_dir.join("DewTestApp.dew.json");
        let saved = BuildConfig::load(&side).unwrap();
        assert_eq!(saved.readable_id, "com.x.a");
        assert_eq!(saved.name, "DewTest App");

        // 同一個程式：再做一次蓋掉
        let mut renamed = cfg.clone();
        renamed.publisher = "Someone".into();
        let again = run(&renamed, "1.1", &out, &stub, &mut |_| {}, Lang::ZhTw).unwrap();
        assert_eq!(again.note, None);
        assert_eq!(BuildConfig::load(&side).unwrap().publisher, "Someone");

        // 別的程式用同一個資料夾名：不蓋，提醒一行
        let other = config("com.x.other", &src);
        let kept = run(&other, "1.0", &out, &stub, &mut |_| {}, Lang::ZhTw).unwrap();
        assert!(
            kept.note
                .as_deref()
                .unwrap()
                .contains("DewTestApp.dew.json")
        );
        assert_eq!(BuildConfig::load(&side).unwrap().readable_id, "com.x.a");
    }

    #[test]
    fn 製作完成後記得設定檔() {
        let t = Tmp::new("remember");
        let src = t.0.join("src");
        std::fs::create_dir(&src).unwrap();
        std::fs::write(src.join("App.exe"), b"MZ fake").unwrap();
        let out = t.0.join("x.exe");
        let stub = std::env::current_exe().unwrap();
        let make = |id: &str| {
            run(
                &config(id, &src),
                "1.0",
                &out,
                &stub,
                &mut |_| {},
                Lang::ZhTw,
            )
            .unwrap()
        };

        assert_eq!(
            make("com.x.a").config,
            Some(t.0.join("DewTestApp.dew.json"))
        );
        // 旁邊是別的程式的設定檔（KeepOther）：沒有儲存
        assert_eq!(make("com.x.other").config, None);
    }

    #[test]
    fn 長路徑只留資料夾名() {
        let e = builder::BuildError::OutputInsideSource {
            out: "C:\\a\\b\\haze-0.2.0\\x.exe".into(),
            source: "C:\\a\\b\\haze-0.2.0".into(),
        };
        assert_eq!(
            friendly(&e, Lang::ZhTw),
            "安裝檔不能儲存在來源資料夾「haze-0.2.0」中。請選擇其他位置。"
        );
        assert_eq!(last_part("D:/x/y/"), "y");
        assert_eq!(last_part("solo"), "solo");
    }

    /// 沒有存取權限的系統錯誤，當作測試用的代表值。
    fn denied() -> std::io::Error {
        std::io::Error::from(std::io::ErrorKind::PermissionDenied)
    }

    /// 每一種製作錯誤，加上它應該顯示的文字。
    fn 製作錯誤的文字() -> Vec<(builder::BuildError, String)> {
        use builder::BuildError as E;
        use payload::PayloadError as P;
        vec![
            (
                E::OutputInsideSource {
                    out: "C:\\a\\b\\haze-0.2.0\\x.exe".into(),
                    source: "C:\\a\\b\\haze-0.2.0".into(),
                },
                "安裝檔不能儲存在來源資料夾「haze-0.2.0」中。請選擇其他位置。".to_string(),
            ),
            (
                E::ReadSource {
                    path: "sub/a.dll".into(),
                    source: denied(),
                },
                "無法讀取來源資料夾中的「sub/a.dll」。沒有存取權限。".to_string(),
            ),
            (
                E::Link {
                    path: "sub/link".into(),
                },
                "來源資料夾中的「sub/link」是符號連結或目錄連接，無法打包。請改用實際的檔案或資料夾。"
                    .to_string(),
            ),
            (
                E::ReadIcon {
                    path: "C:\\a\\b\\icon.png".into(),
                    source: denied(),
                },
                "無法讀取圖示「icon.png」。沒有存取權限。".to_string(),
            ),
            (
                E::ExtractIcon("沒有圖示".into()),
                "無法從主程式取得圖示。".to_string(),
            ),
            (
                E::RoundIcon("壞掉的 PNG".into()),
                "無法讀取圖示。檔案可能不是有效的 PNG 圖片。".to_string(),
            ),
            (
                E::StampResources("寫不進去".into()),
                "無法寫入安裝檔的圖示和版本資訊。".to_string(),
            ),
            (
                E::ReadStub {
                    path: "C:\\a\\b\\stub.exe".into(),
                    source: denied(),
                },
                format!("無法讀取「stub.exe」。請確認此檔案和「{PRODUCT_NAME}.exe」在同一個資料夾中。"),
            ),
            (E::TooLarge, "來源資料夾中的檔案總大小過大。".to_string()),
            (E::Manifest(P::NotExe), "打包設定不正確。".to_string()),
            (
                E::WriteOutput {
                    path: "C:\\a\\b\\out.exe".into(),
                    source: denied(),
                },
                "無法儲存安裝檔「out.exe」。沒有存取權限。".to_string(),
            ),
            (
                E::Payload(P::Io(denied())),
                "無法寫入安裝檔的內容。沒有存取權限。".to_string(),
            ),
            (E::Payload(P::NotExe), "無法寫入安裝檔的內容。".to_string()),
        ]
    }

    /// 每一種設定檔錯誤，加上它應該顯示的文字。
    fn 設定檔錯誤的文字() -> Vec<(builder::ConfigError, String)> {
        use builder::ConfigError as C;
        vec![
            (
                C::Read {
                    path: "C:\\a\\b\\app.dew.json".into(),
                    source: denied(),
                },
                "無法讀取設定檔「app.dew.json」。沒有存取權限。".to_string(),
            ),
            (
                C::Write {
                    path: "C:\\a\\b\\app.dew.json".into(),
                    source: denied(),
                },
                "無法儲存設定檔「app.dew.json」。沒有存取權限。".to_string(),
            ),
            (
                C::Parse {
                    path: "C:\\a\\b\\app.dew.json".into(),
                    detail: "第 1 行第 1 個字附近".into(),
                },
                "無法辨識設定檔「app.dew.json」的內容。".to_string(),
            ),
            (
                C::NewerFormat(2),
                format!(
                    "此設定檔由較新版本的 {PRODUCT_NAME} 建立。請更新 {PRODUCT_NAME} 後再開啟。"
                ),
            ),
            (C::BadFormat(0), "設定檔的格式版本不正確。".to_string()),
            (
                C::BadId(builder::IdError::Empty),
                "設定檔中的可讀 ID 不正確。".to_string(),
            ),
            (
                C::BadFolderName("太長".into()),
                "設定檔中的安裝資料夾名稱不正確。".to_string(),
            ),
            (
                C::BadConflictFolderName("太長".into()),
                "設定檔中的備用資料夾名稱不正確。".to_string(),
            ),
            (
                C::BadPath {
                    path: "C:\\a\\b\\x".into(),
                    source: denied(),
                },
                "無法使用路徑「x」。沒有存取權限。".to_string(),
            ),
        ]
    }

    #[test]
    fn 系統錯誤的原因() {
        let shared = "檔案正由其他程式使用中。";
        assert_eq!(
            io_reason(&std::io::Error::from_raw_os_error(32), Lang::ZhTw),
            shared
        );
        assert_eq!(
            io_reason(&std::io::Error::from_raw_os_error(33), Lang::ZhTw),
            shared
        );
        assert_eq!(
            io_reason(&std::io::Error::from_raw_os_error(112), Lang::ZhTw),
            "磁碟空間不足。"
        );
        assert_eq!(
            io_reason(
                &std::io::Error::from(std::io::ErrorKind::PermissionDenied),
                Lang::ZhTw
            ),
            "沒有存取權限。"
        );
        assert_eq!(
            io_reason(
                &std::io::Error::from(std::io::ErrorKind::NotFound),
                Lang::ZhTw
            ),
            "找不到此檔案或資料夾。"
        );
        assert_eq!(io_reason(&std::io::Error::other("x"), Lang::ZhTw), "");
    }

    #[test]
    fn 每種製作錯誤都有畫面文字() {
        for (e, want) in 製作錯誤的文字() {
            assert_eq!(friendly(&e, Lang::ZhTw), want, "{e}");
        }
    }

    #[test]
    fn 每種設定檔錯誤都有畫面文字() {
        for (e, want) in 設定檔錯誤的文字() {
            assert_eq!(friendly_config(&e, Lang::ZhTw), want, "{e}");
        }
    }

    #[test]
    fn 畫面文字不含命令列用語() {
        let banned = ["失敗", "symlink", "junction", "你", "(os error"];
        let mut texts: Vec<String> = 製作錯誤的文字()
            .iter()
            .map(|(e, _)| friendly(e, Lang::ZhTw))
            .collect();
        texts.extend(
            設定檔錯誤的文字()
                .iter()
                .map(|(e, _)| friendly_config(e, Lang::ZhTw)),
        );
        for text in texts {
            for b in banned {
                assert!(!text.contains(b), "{text}");
            }
        }
    }

    #[test]
    fn 原因空白時不多出空白() {
        let e = builder::BuildError::ReadSource {
            path: "a.dll".into(),
            source: std::io::Error::other("x"),
        };
        assert_eq!(
            friendly(&e, Lang::ZhTw),
            "無法讀取來源資料夾中的「a.dll」。"
        );
    }

    #[test]
    fn 輸出在來源裡面會失敗() {
        let t = Tmp::new("inside");
        let src = t.0.join("src");
        std::fs::create_dir(&src).unwrap();
        std::fs::write(src.join("App.exe"), b"MZ fake").unwrap();
        let stub = std::env::current_exe().unwrap();
        let err = run(
            &config("com.x.a", &src),
            "1.0",
            &src.join("x.exe"),
            &stub,
            &mut |_| {},
            Lang::ZhTw,
        )
        .unwrap_err();
        assert!(
            err.contains("來源資料夾「src」中") && !err.contains('\\'),
            "{err}"
        );
        assert!(!src.join("x.exe").exists());
    }

    #[test]
    fn 英文的錯誤和原因之間有空格() {
        let read = |source| builder::BuildError::ReadSource {
            path: "a.txt".into(),
            source,
        };
        assert_eq!(
            friendly(&read(denied()), Lang::En),
            "“a.txt” in the source folder couldn’t be read. Access was denied."
        );
        assert_eq!(
            friendly(&read(std::io::Error::other("x")), Lang::En),
            "“a.txt” in the source folder couldn’t be read."
        );
    }

    #[test]
    fn 每一種錯誤在四種語言都沒有留下占位符() {
        use crate::form::{ConflictError, id_error_text};
        use builder::IdError;
        for lang in Lang::ALL {
            let mut shown: Vec<String> = 製作錯誤的文字()
                .iter()
                .map(|(e, _)| friendly(e, lang))
                .collect();
            shown.extend(
                設定檔錯誤的文字()
                    .iter()
                    .map(|(e, _)| friendly_config(e, lang)),
            );
            shown.extend(
                [
                    ConflictError::NonAscii,
                    ConflictError::BadChar,
                    ConflictError::Trailing,
                    ConflictError::Reserved,
                    ConflictError::TooLong,
                    ConflictError::SameAsFolder("Haze".into()),
                ]
                .iter()
                .map(|e| e.text(lang)),
            );
            shown.extend(
                [
                    IdError::Empty,
                    IdError::TooShort,
                    IdError::TooLong,
                    IdError::BadChar('_'),
                    IdError::NoDot,
                    IdError::BadEdge,
                    IdError::DoubleDot,
                ]
                .iter()
                .map(|e| id_error_text(e, lang)),
            );
            for text in shown {
                assert!(
                    !text.is_empty() && !text.contains(['{', '}']),
                    "{lang:?}：{text}"
                );
            }
        }
    }
}
