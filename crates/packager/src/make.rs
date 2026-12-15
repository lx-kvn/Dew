//! 製作安裝檔的背景工作：打包、再把設定檔存在安裝檔旁邊。不碰視窗，所以不用開視窗就能測。

use std::path::{Path, PathBuf};

use builder::{BuildConfig, Progress};

/// 做好了：輸出的路徑、大小，加上要提醒使用者的一行（設定檔沒存成之類的）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Built {
    pub out: PathBuf,
    pub size: u64,
    pub note: Option<String>,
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

/// 空殼放在 `Dew.exe` 旁邊（跟 `dew-builder` 一樣；正式怎麼帶進來還沒定，見路線圖）。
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

/// 給畫面看的錯誤訊息。會帶長路徑的 `OutputInsideSource` 只留資料夾名，其他照 builder 的原樣
/// （builder 的字也會出現在命令列，這裡不改）。
pub fn friendly(e: &builder::BuildError) -> String {
    match e {
        builder::BuildError::OutputInsideSource { source, .. } => format!(
            "安裝檔不能存在來源資料夾「{}」裡面，請換一個位置。",
            last_part(source)
        ),
        other => other.to_string(),
    }
}

/// 打包，成功再存設定檔。錯誤回要給使用者看的訊息。
pub fn run(
    cfg: &BuildConfig,
    version: &str,
    out: &Path,
    stub: &Path,
    progress: &mut dyn FnMut(Progress),
) -> Result<Built, String> {
    let plan = cfg.to_plan(version).map_err(|e| e.to_string())?;
    let summary = builder::build(&plan, stub, out, progress).map_err(|e| friendly(&e))?;

    let cfg_path = sidecar_path(out, &cfg.folder_name);
    let shown = cfg_path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let note = match sidecar_action(&cfg_path, &cfg.readable_id) {
        Sidecar::Save => cfg
            .save(&cfg_path)
            .err()
            .map(|e| format!("無法儲存設定檔：{e}")),
        Sidecar::KeepOther => Some(format!(
            "未儲存設定檔：同一個位置已有其他 App 的「{shown}」。"
        )),
    };
    Ok(Built {
        out: out.to_path_buf(),
        size: summary.output_size,
        note,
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
        let out = Path::new("Out").join("X 1.0 安裝檔.exe");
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
        let built = run(&cfg, "1.0", &out, &stub, &mut |_| {}).unwrap();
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
        let again = run(&renamed, "1.1", &out, &stub, &mut |_| {}).unwrap();
        assert_eq!(again.note, None);
        assert_eq!(BuildConfig::load(&side).unwrap().publisher, "Someone");

        // 別的程式用同一個資料夾名：不蓋，提醒一行
        let other = config("com.x.other", &src);
        let kept = run(&other, "1.0", &out, &stub, &mut |_| {}).unwrap();
        assert!(
            kept.note
                .as_deref()
                .unwrap()
                .contains("DewTestApp.dew.json")
        );
        assert_eq!(BuildConfig::load(&side).unwrap().readable_id, "com.x.a");
    }

    #[test]
    fn 長路徑只留資料夾名() {
        let e = builder::BuildError::OutputInsideSource {
            out: "C:\\a\\b\\haze-0.2.0\\x.exe".into(),
            source: "C:\\a\\b\\haze-0.2.0".into(),
        };
        assert_eq!(
            friendly(&e),
            "安裝檔不能存在來源資料夾「haze-0.2.0」裡面，請換一個位置。"
        );
        assert_eq!(last_part("D:/x/y/"), "y");
        assert_eq!(last_part("solo"), "solo");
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
        )
        .unwrap_err();
        assert!(err.contains("裡面") && !err.contains('\\'), "{err}");
        assert!(!src.join("x.exe").exists());
    }
}
