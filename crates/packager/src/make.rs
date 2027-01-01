//! 製作安裝檔的背景工作：打包、再把設定檔存在安裝檔旁邊。不碰視窗，所以不用開視窗就能測。

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use builder::{BuildConfig, BuildError, Progress, Stub, build_message, config_message};
use ui::i18n::Lang;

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

/// 沒有做出安裝檔的原因。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MakeError {
    /// 使用者取消。
    Cancelled,
    /// 其他失敗，內容是給使用者看的訊息。
    Failed(String),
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

/// 打包用的空殼。成品使用內嵌的空殼，開發時使用 `Dew.exe` 旁邊的 `stub.exe`（任務單 127）。
pub fn stub() -> Stub {
    std::env::current_exe().map_or_else(|_| Stub::File("stub.exe".into()), |p| Stub::for_exe(&p))
}

/// 打包，成功再存設定檔。失敗時回要給使用者看的訊息。
///
/// `cancel` 變成真之後停止打包，不寫入設定檔。安裝檔已經完成之後的取消沒有作用。
pub fn run(
    cfg: &BuildConfig,
    version: &str,
    out: &Path,
    stub: &Stub,
    progress: &mut dyn FnMut(Progress),
    lang: Lang,
    cancel: &AtomicBool,
) -> Result<Built, MakeError> {
    let plan = cfg
        .to_plan(version)
        .map_err(|e| MakeError::Failed(config_message(&e, lang)))?;
    let summary =
        builder::build_cancellable(&plan, stub, out, progress, cancel).map_err(|e| match e {
            BuildError::Cancelled => MakeError::Cancelled,
            e => MakeError::Failed(build_message(&e, lang)),
        })?;

    let cfg_path = sidecar_path(out, &cfg.folder_name);
    let shown = cfg_path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (note, config) = match sidecar_action(&cfg_path, &cfg.readable_id) {
        Sidecar::Save => match cfg.save(&cfg_path) {
            Ok(()) => (None, Some(cfg_path)),
            Err(e) => (Some(config_message(&e, lang)), None),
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
            path_exe: None,
            desktop_shortcut: false,
            file_types: Vec::new(),
            icon: IconSource::None,
            round_icon: false,
            aspect: builder::Aspect::Standard,
            background: None,
            background_dark: None,
            uninstall_background: Default::default(),
            arrow: builder::ArrowSource::Builtin,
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
        let stub = Stub::File(std::env::current_exe().unwrap());

        let cfg = config("com.x.a", &src);
        let built = run(
            &cfg,
            "1.0",
            &out,
            &stub,
            &mut |_| {},
            Lang::ZhTw,
            &AtomicBool::new(false),
        )
        .unwrap();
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
        let again = run(
            &renamed,
            "1.1",
            &out,
            &stub,
            &mut |_| {},
            Lang::ZhTw,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(again.note, None);
        assert_eq!(BuildConfig::load(&side).unwrap().publisher, "Someone");

        // 別的程式用同一個資料夾名：不蓋，提醒一行
        let other = config("com.x.other", &src);
        let kept = run(
            &other,
            "1.0",
            &out,
            &stub,
            &mut |_| {},
            Lang::ZhTw,
            &AtomicBool::new(false),
        )
        .unwrap();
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
        let stub = Stub::File(std::env::current_exe().unwrap());
        let make = |id: &str| {
            run(
                &config(id, &src),
                "1.0",
                &out,
                &stub,
                &mut |_| {},
                Lang::ZhTw,
                &AtomicBool::new(false),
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
    fn 輸出在來源裡面會失敗() {
        let t = Tmp::new("inside");
        let src = t.0.join("src");
        std::fs::create_dir(&src).unwrap();
        std::fs::write(src.join("App.exe"), b"MZ fake").unwrap();
        let stub = Stub::File(std::env::current_exe().unwrap());
        let err = run(
            &config("com.x.a", &src),
            "1.0",
            &src.join("x.exe"),
            &stub,
            &mut |_| {},
            Lang::ZhTw,
            &AtomicBool::new(false),
        )
        .unwrap_err();
        let MakeError::Failed(err) = err else {
            panic!("{err:?}");
        };
        assert!(
            err.contains("來源資料夾「src」中") && !err.contains('\\'),
            "{err}"
        );
        assert!(!src.join("x.exe").exists());
    }

    #[test]
    fn 取消之後不寫入設定檔() {
        let t = Tmp::new("cancel");
        let src = t.0.join("src");
        let dir = t.0.join("out");
        std::fs::create_dir(&src).unwrap();
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(src.join("App.exe"), b"MZ fake").unwrap();
        let stub = Stub::File(std::env::current_exe().unwrap());
        let cancel = AtomicBool::new(false);
        let result = run(
            &config("com.x.a", &src),
            "1.0",
            &dir.join("x.exe"),
            &stub,
            &mut |_| cancel.store(true, std::sync::atomic::Ordering::Relaxed),
            Lang::ZhTw,
            &cancel,
        );
        assert_eq!(result, Err(MakeError::Cancelled));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    }

    #[test]
    fn 名稱限制的錯誤在四種語言都沒有留下占位符() {
        use crate::form::ConflictError;
        for lang in Lang::ALL {
            let shown: Vec<String> = [
                ConflictError::NonAscii,
                ConflictError::BadChar,
                ConflictError::Trailing,
                ConflictError::Reserved,
                ConflictError::TooLong,
                ConflictError::SameAsFolder("Haze".into()),
            ]
            .iter()
            .map(|e| e.text(lang))
            .collect();
            for text in shown {
                assert!(
                    !text.is_empty() && !text.contains(['{', '}']),
                    "{lang:?}：{text}"
                );
            }
        }
    }
}
