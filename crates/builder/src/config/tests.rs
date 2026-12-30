use std::sync::atomic::{AtomicU32, Ordering};

use super::*;

/// 測試自己的暫存資料夾，結束時刪掉。
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "DewConfigTest-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn sample(root: &Path) -> BuildConfig {
    BuildConfig {
        readable_id: "com.lai.haze".into(),
        name: "Haze".into(),
        publisher: "Lai".into(),
        copyright: String::new(),
        folder_name: "Haze".into(),
        conflict_folder_name: None,
        main_exe: "Haze.exe".into(),
        path_exe: None,
        desktop_shortcut: false,
        file_types: Vec::new(),
        icon: IconSource::Png(root.join("assets").join("icon.png")),
        round_icon: true,
        aspect: Aspect::Standard,
        background: None,
        background_dark: None,
        uninstall_background: UninstallBackground::Same,
        arrow: ArrowSource::Builtin,
        scope_default: InstallScope::User,
        scope_locked: false,
        source: root.join("dist").join("haze-0.2.0"),
    }
}

#[test]
fn 存了再讀回來一樣() {
    let t = TempDir::new();
    let root = std::path::absolute(&t.0).unwrap();
    for icon in [
        IconSource::None,
        IconSource::FromMainExe,
        IconSource::Png(root.join("assets").join("icon.png")),
    ] {
        let mut c = sample(&root);
        c.icon = icon;
        let file = root.join("Haze.dew.json");
        c.save(&file).unwrap();
        assert_eq!(BuildConfig::load(&file).unwrap(), c);
        assert!(!temp_path(&file).exists(), "暫存檔要清掉");
    }
}

#[test]
fn 有寫著作權才存進檔案() {
    let t = TempDir::new();
    let root = std::path::absolute(&t.0).unwrap();
    let mut c = sample(&root);
    c.copyright = "© 2024–2026 Lai".into();
    let file = root.join("Haze.dew.json");
    c.save(&file).unwrap();
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.contains("  \"publisher\": \"Lai\",\n  \"copyright\": \"© 2024–2026 Lai\",\n"));
    assert_eq!(BuildConfig::load(&file).unwrap(), c);
    assert_eq!(c.to_plan("1.0").unwrap().copyright, "© 2024–2026 Lai");
}

#[test]
fn 存檔格式和欄位順序() {
    let t = TempDir::new();
    let root = std::path::absolute(&t.0).unwrap();
    let mut c = sample(&root);
    c.round_icon = false;
    c.icon = IconSource::FromMainExe;
    let file = root.join("Haze.dew.json");
    c.save(&file).unwrap();
    let text = fs::read_to_string(&file).unwrap();
    let expect = "{\n  \"format\": 1,\n  \"readable_id\": \"com.lai.haze\",\n  \"name\": \"Haze\",\n  \"publisher\": \"Lai\",\n  \"folder_name\": \"Haze\",\n  \"main_exe\": \"Haze.exe\",\n  \"icon\": {\n    \"kind\": \"from_main_exe\"\n  },\n  \"round_icon\": false,\n  \"source\": \"dist/haze-0.2.0\"\n}\n";
    assert_eq!(text, expect);
}

#[test]
fn 相對路徑存成斜線分隔() {
    let t = TempDir::new();
    let root = std::path::absolute(&t.0).unwrap();
    let file = root.join("Haze.dew.json");
    sample(&root).save(&file).unwrap();
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.contains("\"source\": \"dist/haze-0.2.0\""), "{text}");
    assert!(text.contains("\"path\": \"assets/icon.png\""), "{text}");
}

#[test]
fn 設定檔連同來源搬家後路徑還對() {
    let t = TempDir::new();
    let root = std::path::absolute(&t.0).unwrap();
    let a = root.join("a");
    fs::create_dir_all(a.join("dist/haze-0.2.0")).unwrap();
    fs::create_dir_all(a.join("assets")).unwrap();
    sample(&a).save(&a.join("Haze.dew.json")).unwrap();
    // 整個資料夾搬到別處。
    let b = root.join("b").join("deeper");
    fs::create_dir_all(b.parent().unwrap()).unwrap();
    fs::rename(&a, &b).unwrap();
    let loaded = BuildConfig::load(&b.join("Haze.dew.json")).unwrap();
    assert_eq!(loaded, sample(&b));
    assert!(loaded.source.is_dir());
}

#[test]
fn 來源在設定檔外面時用兩個點() {
    let t = TempDir::new();
    let root = std::path::absolute(&t.0).unwrap();
    let cfg_dir = root.join("proj").join("cfg");
    fs::create_dir_all(&cfg_dir).unwrap();
    let mut c = sample(&root);
    c.icon = IconSource::None;
    c.source = root.join("other").join("src");
    let file = cfg_dir.join("x.dew.json");
    c.save(&file).unwrap();
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.contains("\"source\": \"../../other/src\""), "{text}");
    assert_eq!(BuildConfig::load(&file).unwrap(), c);
}

#[test]
fn 不同磁碟算不出相對路徑就存絕對路徑() {
    assert_eq!(relative(Path::new("C:\\a\\b"), Path::new("D:\\x\\y")), None);
    assert_eq!(
        relative(Path::new("C:\\a\\b"), Path::new("c:\\A\\b\\c\\d")).as_deref(),
        Some("c/d")
    );
    assert_eq!(
        relative(Path::new("C:\\a\\b"), Path::new("C:\\a\\b")).as_deref(),
        Some(".")
    );
    assert_eq!(
        relative(Path::new("C:\\a\\b"), Path::new("C:\\a\\x")).as_deref(),
        Some("../x")
    );
    // 讀進來的絕對路徑照用。
    let t = TempDir::new();
    let dir = std::path::absolute(&t.0).unwrap();
    let file = dir.join("x.dew.json");
    fs::write(
        &file,
        "{\"format\":1,\"readable_id\":\"a.b\",\"name\":\"N\",\"folder_name\":\"N\",\
         \"main_exe\":\"n.exe\",\"icon\":{\"kind\":\"none\"},\"source\":\"D:\\\\elsewhere\\\\src\"}",
    )
    .unwrap();
    let c = BuildConfig::load(&file).unwrap();
    assert_eq!(c.source, PathBuf::from("D:\\elsewhere\\src"));
}

#[test]
fn 格式不是_1_被拒絕() {
    let t = TempDir::new();
    let file = t.0.join("x.dew.json");
    // 新版的檔案欄位可能完全不同，也要報「比較新」而不是欄位錯誤。
    fs::write(&file, "{\"format\": 2, \"something\": 1}").unwrap();
    let e = BuildConfig::load(&file).unwrap_err();
    assert!(matches!(e, ConfigError::NewerFormat(2)), "{e}");
    assert!(e.to_string().contains("比較新的 Dew"), "{e}");
    fs::write(&file, "{\"format\": 0}").unwrap();
    assert!(matches!(
        BuildConfig::load(&file).unwrap_err(),
        ConfigError::BadFormat(0)
    ));
}

#[test]
fn 壞掉的_json_講得出行號() {
    let t = TempDir::new();
    let file = t.0.join("x.dew.json");
    fs::write(&file, "{\n  \"format\": 1,\n  \"name\": ,\n}\n").unwrap();
    let e = BuildConfig::load(&file).unwrap_err();
    assert!(matches!(e, ConfigError::Parse { .. }), "{e}");
    let msg = e.to_string();
    assert!(msg.contains("第 3 行"), "{msg}");
    assert!(msg.contains("x.dew.json"), "{msg}");
}

#[test]
fn 缺欄位講得出缺哪個() {
    let t = TempDir::new();
    let file = t.0.join("x.dew.json");
    fs::write(&file, "{\"format\": 1, \"readable_id\": \"a.b\"}").unwrap();
    let msg = BuildConfig::load(&file).unwrap_err().to_string();
    assert!(msg.contains("name"), "{msg}");
}

#[test]
fn 讀不到檔案() {
    let t = TempDir::new();
    let e = BuildConfig::load(&t.0.join("nope.dew.json")).unwrap_err();
    assert!(matches!(e, ConfigError::Read { .. }), "{e}");
}

#[test]
fn 可讀_id_讀進來會整理也會檢查() {
    let t = TempDir::new();
    let file = t.0.join("x.dew.json");
    let body = |id: &str| {
        format!(
            "{{\"format\":1,\"readable_id\":\"{id}\",\"name\":\"N\",\"folder_name\":\"N\",\
             \"main_exe\":\"n.exe\",\"icon\":{{\"kind\":\"none\"}},\"source\":\"s\"}}"
        )
    };
    fs::write(&file, body(" Com.Lai.Haze ")).unwrap();
    assert_eq!(
        BuildConfig::load(&file).unwrap().readable_id,
        "com.lai.haze"
    );
    fs::write(&file, body("haze")).unwrap();
    assert!(matches!(
        BuildConfig::load(&file).unwrap_err(),
        ConfigError::BadId(IdError::NoDot)
    ));
}

#[test]
fn 不認得的欄位讀時忽略存時不保留() {
    let t = TempDir::new();
    let file = t.0.join("x.dew.json");
    fs::write(
        &file,
        "{\"format\":1,\"readable_id\":\"a.b\",\"name\":\"N\",\"folder_name\":\"N\",\
         \"main_exe\":\"n.exe\",\"icon\":{\"kind\":\"none\",\"extra\":1},\"source\":\"s\",\
         \"future_field\":true}",
    )
    .unwrap();
    let c = BuildConfig::load(&file).unwrap();
    assert_eq!(c.publisher, "");
    assert!(!c.round_icon);
    c.save(&file).unwrap();
    let text = fs::read_to_string(&file).unwrap();
    assert!(!text.contains("future_field") && !text.contains("extra"));
}

#[test]
fn 存檔拒絕不合格的可讀_id且不動原檔() {
    let t = TempDir::new();
    let root = std::path::absolute(&t.0).unwrap();
    let file = root.join("x.dew.json");
    fs::write(&file, "舊內容").unwrap();
    let mut c = sample(&root);
    c.readable_id = "haze".into();
    assert!(matches!(c.save(&file), Err(ConfigError::BadId(_))));
    assert_eq!(fs::read_to_string(&file).unwrap(), "舊內容");
    assert!(!temp_path(&file).exists());
}

#[test]
fn 存檔失敗不留暫存檔() {
    let t = TempDir::new();
    let root = std::path::absolute(&t.0).unwrap();
    // 目標是個資料夾，改名會失敗。
    let file = root.join("x.dew.json");
    fs::create_dir(&file).unwrap();
    assert!(matches!(
        sample(&root).save(&file),
        Err(ConfigError::Write { .. })
    ));
    assert!(!temp_path(&file).exists());
}

#[test]
fn 撞名時的名稱_存了再讀回來_沒填不寫() {
    let t = TempDir::new();
    let root = std::path::absolute(&t.0).unwrap();
    let file = root.join("Haze.dew.json");
    let mut c = sample(&root);
    c.save(&file).unwrap();
    let text = fs::read_to_string(&file).unwrap();
    assert!(!text.contains("conflict_folder_name"), "{text}");
    assert_eq!(BuildConfig::load(&file).unwrap().conflict_folder_name, None);

    c.conflict_folder_name = Some("Haze Alternative".into());
    c.save(&file).unwrap();
    let text = fs::read_to_string(&file).unwrap();
    assert!(
        text.contains("\"conflict_folder_name\": \"Haze Alternative\""),
        "{text}"
    );
    assert_eq!(BuildConfig::load(&file).unwrap(), c);
}

#[test]
fn 撞名時的名稱_舊設定檔沒有這個欄位照樣讀得懂() {
    let t = TempDir::new();
    let root = std::path::absolute(&t.0).unwrap();
    let file = root.join("Haze.dew.json");
    fs::write(
        &file,
        "{\"format\":1,\"readable_id\":\"com.lai.haze\",\"name\":\"Haze\",\
         \"folder_name\":\"Haze\",\"main_exe\":\"Haze.exe\",\
         \"icon\":{\"kind\":\"none\"},\"source\":\"dist/haze-0.2.0\"}",
    )
    .unwrap();
    let c = BuildConfig::load(&file).unwrap();
    assert_eq!(c.conflict_folder_name, None);
    c.save(&file).unwrap();
    let text = fs::read_to_string(&file).unwrap();
    assert!(!text.contains("conflict_folder_name"), "{text}");
}

#[test]
fn 撞名時的名稱_不合格或跟安裝資料夾名一樣就拒絕() {
    let t = TempDir::new();
    let root = std::path::absolute(&t.0).unwrap();
    let file = root.join("Haze.dew.json");
    let body = |name: &str| {
        format!(
            "{{\"format\":1,\"readable_id\":\"com.lai.haze\",\"name\":\"Haze\",\
             \"folder_name\":\"Haze\",\"conflict_folder_name\":{},\"main_exe\":\"Haze.exe\",\
             \"icon\":{{\"kind\":\"none\"}},\"source\":\"s\"}}",
            serde_json::to_string(name).unwrap()
        )
    };

    // 跟安裝資料夾名一樣，不分大小寫
    for same in ["Haze", "haze", "HAZE"] {
        let mut c = sample(&root);
        c.conflict_folder_name = Some(same.into());
        for r in [
            c.save(&file).map_err(|e| e.to_string()),
            c.to_plan("1.0").map(|_| ()).map_err(|e| e.to_string()),
        ] {
            let msg = r.unwrap_err();
            assert!(msg.contains("撞名時的名稱"), "{msg}");
            assert!(msg.contains("安裝資料夾名"), "{msg}");
        }
        fs::write(&file, body(same)).unwrap();
        let e = BuildConfig::load(&file).unwrap_err();
        assert!(
            matches!(e, ConfigError::BadConflictFolderName(_)),
            "{same:?}：{e}"
        );
        assert!(e.to_string().contains("安裝資料夾名"), "{e}");
    }

    // 不合規則的名字
    for bad in ["測試", "a/b", "..", "CON", "nul.txt", "x ", "a:b", ""] {
        let mut c = sample(&root);
        c.conflict_folder_name = Some(bad.into());
        assert!(
            matches!(c.save(&file), Err(ConfigError::BadConflictFolderName(_))),
            "{bad:?}"
        );
        assert!(
            matches!(c.to_plan("1.0"), Err(ConfigError::BadConflictFolderName(_))),
            "{bad:?}"
        );
        fs::write(&file, body(bad)).unwrap();
        let e = BuildConfig::load(&file).unwrap_err();
        assert!(
            matches!(e, ConfigError::BadConflictFolderName(_)),
            "{bad:?}：{e}"
        );
        assert!(e.to_string().contains("撞名時的名稱"), "{bad:?}：{e}");
    }
}

#[test]
fn to_plan_帶著撞名時的名稱() {
    let t = TempDir::new();
    let root = std::path::absolute(&t.0).unwrap();
    let mut c = sample(&root);
    c.conflict_folder_name = Some("Haze Alternative".into());
    let p = c.to_plan("0.2.0").unwrap();
    assert_eq!(p.conflict_folder_name.as_deref(), Some("Haze Alternative"));
}

#[test]
fn to_plan_照搬並算出_app_id() {
    let t = TempDir::new();
    let root = std::path::absolute(&t.0).unwrap();
    let c = sample(&root);
    let p = c.to_plan("0.2.0").unwrap();
    assert_eq!(p.app_id, "9744fed1a04543de324ad9d3a7a36899");
    assert_eq!(p.app_version, "0.2.0");
    assert_eq!(p.app_name, "Haze");
    assert_eq!(p.publisher, "Lai");
    assert_eq!(p.folder_name, "Haze");
    assert_eq!(p.main_exe, "Haze.exe");
    assert_eq!(p.source, c.source);
    assert!(matches!(p.icon, IconSource::Png(ref x) if *x == root.join("assets").join("icon.png")));
    let mut bad = c;
    bad.readable_id = "x".into();
    assert!(matches!(bad.to_plan("1"), Err(ConfigError::BadId(_))));
}

#[test]
fn 安裝資料夾名稱不合格_讀檔失敗() {
    let t = TempDir::new();
    let root = std::path::absolute(&t.0).unwrap();
    let file = root.join("good.dew.json");
    sample(&root).save(&file).unwrap();
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.contains(r#""folder_name": "Haze""#), "{text}");
    fs::write(
        &file,
        text.replace(r#""folder_name": "Haze""#, r#""folder_name": "CON""#),
    )
    .unwrap();
    let e = BuildConfig::load(&file).unwrap_err();
    assert!(matches!(e, ConfigError::BadFolderName(_)), "{e}");
}

#[test]
fn 安裝資料夾名稱不合格_存檔失敗() {
    let t = TempDir::new();
    let root = std::path::absolute(&t.0).unwrap();
    let file = root.join("bad.dew.json");
    let mut c = sample(&root);
    c.folder_name = "a:b".into();
    let e = c.save(&file).unwrap_err();
    assert!(matches!(e, ConfigError::BadFolderName(_)), "{e}");
    assert!(!file.exists());
}

#[test]
fn 安裝資料夾名稱不合格_to_plan_失敗() {
    let t = TempDir::new();
    let root = std::path::absolute(&t.0).unwrap();
    let mut c = sample(&root);
    c.folder_name = "a:b".into();
    let e = c.to_plan("1.0").unwrap_err();
    assert!(matches!(e, ConfigError::BadFolderName(_)), "{e}");
}

#[test]
fn 範圍存檔再讀回不變() {
    let t = TempDir::new();
    let root = std::path::absolute(&t.0).unwrap();
    let mut c = sample(&root);
    c.scope_default = InstallScope::Machine;
    c.scope_locked = true;
    let file = root.join("Haze.dew.json");
    c.save(&file).unwrap();
    let loaded = BuildConfig::load(&file).unwrap();
    assert_eq!(loaded.scope_default, InstallScope::Machine);
    assert!(loaded.scope_locked);
    assert_eq!(loaded, c);
}

#[test]
fn 沒有設定範圍的設定檔存出來不含範圍欄位() {
    let t = TempDir::new();
    let root = std::path::absolute(&t.0).unwrap();
    let file = root.join("Haze.dew.json");
    sample(&root).save(&file).unwrap();
    let text = fs::read_to_string(&file).unwrap();
    assert!(!text.contains("scope_default"), "{text}");
    assert!(!text.contains("scope_locked"), "{text}");
}

#[test]
fn 舊的設定檔讀成目前使用者而且不鎖定() {
    let t = TempDir::new();
    let file = t.0.join("Haze.dew.json");
    fs::write(
        &file,
        "{\"format\":1,\"readable_id\":\"com.lai.haze\",\"name\":\"Haze\",\
         \"folder_name\":\"Haze\",\"main_exe\":\"Haze.exe\",\
         \"icon\":{\"kind\":\"none\"},\"source\":\"dist/haze-0.2.0\"}",
    )
    .unwrap();
    let c = BuildConfig::load(&file).unwrap();
    assert_eq!(c.scope_default, InstallScope::User);
    assert!(!c.scope_locked);
    assert_eq!(c.path_exe, None);
}

#[test]
fn 設定檔的範圍寫錯是讀取錯誤() {
    let t = TempDir::new();
    let file = t.0.join("Haze.dew.json");
    fs::write(
        &file,
        "{\"format\":1,\"readable_id\":\"com.lai.haze\",\"name\":\"Haze\",\
         \"folder_name\":\"Haze\",\"main_exe\":\"Haze.exe\",\
         \"icon\":{\"kind\":\"none\"},\"scope_default\":\"all\",\"source\":\"s\"}",
    )
    .unwrap();
    let e = BuildConfig::load(&file).unwrap_err();
    assert!(matches!(e, ConfigError::Parse { .. }), "{e}");
}

#[test]
fn path_exe_存了再讀回來_沒填不寫() {
    let t = TempDir::new();
    let root = std::path::absolute(&t.0).unwrap();
    let file = root.join("Haze.dew.json");
    let mut c = sample(&root);
    c.save(&file).unwrap();
    let text = fs::read_to_string(&file).unwrap();
    assert!(!text.contains("path_exe"), "{text}");

    c.path_exe = Some("tools/cli.EXE".into());
    c.save(&file).unwrap();
    let text = fs::read_to_string(&file).unwrap();
    assert!(
        text.contains("\"main_exe\": \"Haze.exe\",\n  \"path_exe\": \"tools/cli.EXE\","),
        "{text}"
    );
    assert_eq!(BuildConfig::load(&file).unwrap(), c);
    assert_eq!(
        c.to_plan("1.0").unwrap().path_exe.as_deref(),
        Some("tools/cli.EXE")
    );
}

#[test]
fn path_exe_不合格時讀檔_存檔和_to_plan_都失敗() {
    let t = TempDir::new();
    let root = std::path::absolute(&t.0).unwrap();
    let file = root.join("Haze.dew.json");
    // 每一項是安裝資料夾名稱、撞名時的名稱、`path_exe`。
    for (folder, conflict, path_exe) in [
        ("Haze", None, ""),
        ("Haze", None, "tools/readme.txt"),
        ("Haze", None, "a;b/cli.exe"),
        ("Haze", None, "100%/cli.exe"),
        ("Haze", None, "a\"b/cli.exe"),
        ("100%", None, "cli.exe"),
        ("a;b", None, "cli.exe"),
        ("Haze", Some("100%"), "cli.exe"),
        ("Haze", Some("a;b"), "cli.exe"),
    ] {
        let what = format!("{folder} {conflict:?} {path_exe:?}");
        let mut c = sample(&root);
        c.folder_name = folder.into();
        c.conflict_folder_name = conflict.map(str::to_string);
        c.path_exe = Some(path_exe.into());

        let _ = fs::remove_file(&file);
        let e = c.save(&file).unwrap_err();
        assert!(
            matches!(&e, ConfigError::BadPathExe(p) if p == path_exe),
            "{what}：{e}"
        );
        assert!(!file.exists() && !temp_path(&file).exists(), "{what}");
        fs::write(&file, "舊內容").unwrap();
        c.save(&file).unwrap_err();
        assert_eq!(fs::read_to_string(&file).unwrap(), "舊內容", "{what}");

        let e = c.to_plan("1.0").unwrap_err();
        assert!(matches!(e, ConfigError::BadPathExe(_)), "{what}：{e}");

        let json = serde_json::json!({
            "format": 1,
            "readable_id": "com.lai.haze",
            "name": "Haze",
            "folder_name": folder,
            "conflict_folder_name": conflict,
            "main_exe": "Haze.exe",
            "path_exe": path_exe,
            "icon": { "kind": "none" },
            "source": "s",
        });
        fs::write(&file, json.to_string()).unwrap();
        let e = BuildConfig::load(&file).unwrap_err();
        assert!(matches!(e, ConfigError::BadPathExe(_)), "{what}：{e}");
    }
}

#[test]
fn 沒有_path_exe_時資料夾名稱可以含有分號和百分號() {
    let t = TempDir::new();
    let root = std::path::absolute(&t.0).unwrap();
    let file = root.join("Haze.dew.json");
    let mut c = sample(&root);
    c.folder_name = "100%;".into();
    c.save(&file).unwrap();
    assert_eq!(BuildConfig::load(&file).unwrap(), c);
    c.to_plan("1.0").unwrap();
}

#[test]
fn desktop_shortcut_存檔再讀回不變() {
    let t = TempDir::new();
    let root = std::path::absolute(&t.0).unwrap();
    let file = root.join("Haze.dew.json");
    let mut c = sample(&root);
    c.desktop_shortcut = true;
    c.save(&file).unwrap();
    let loaded = BuildConfig::load(&file).unwrap();
    assert!(loaded.desktop_shortcut);
    assert_eq!(loaded, c);
    assert!(c.to_plan("1.0").unwrap().desktop_shortcut);
}

#[test]
fn 舊的設定檔讀成不建立桌面捷徑() {
    let t = TempDir::new();
    let file = t.0.join("Haze.dew.json");
    fs::write(
        &file,
        "{\"format\":1,\"readable_id\":\"com.lai.haze\",\"name\":\"Haze\",\
         \"folder_name\":\"Haze\",\"main_exe\":\"Haze.exe\",\
         \"icon\":{\"kind\":\"none\"},\"source\":\"dist/haze-0.2.0\"}",
    )
    .unwrap();
    assert!(!BuildConfig::load(&file).unwrap().desktop_shortcut);
}

#[test]
fn 沒有_desktop_shortcut_時設定檔不含這個欄位() {
    let t = TempDir::new();
    let root = std::path::absolute(&t.0).unwrap();
    let file = root.join("Haze.dew.json");
    sample(&root).save(&file).unwrap();
    let text = fs::read_to_string(&file).unwrap();
    assert!(!text.contains("desktop_shortcut"), "{text}");
}

#[test]
fn 檔案類型_存了再讀回來一樣() {
    let t = TempDir::new();
    let root = std::path::absolute(&t.0).unwrap();
    let file = root.join("Haze.dew.json");
    let mut c = sample(&root);
    c.file_types = vec![
        FileType {
            ext: "haze".into(),
            name: Some("Haze 專案".into()),
        },
        FileType {
            ext: "hzt".into(),
            name: None,
        },
    ];
    c.save(&file).unwrap();
    let text = fs::read_to_string(&file).unwrap();
    assert!(
        text.contains(
            "\"file_types\": [\n    {\n      \"ext\": \"haze\",\n      \"name\": \"Haze 專案\"\n    },\n    {\n      \"ext\": \"hzt\"\n    }\n  ]"
        ),
        "{text}"
    );
    assert_eq!(BuildConfig::load(&file).unwrap(), c);
    let p = c.to_plan("1.0").unwrap();
    assert_eq!(p.file_types, c.file_types);
}

#[test]
fn 檔案類型_大寫和開頭的點讀成小寫() {
    let t = TempDir::new();
    let root = std::path::absolute(&t.0).unwrap();
    let file = root.join("Haze.dew.json");
    fs::write(
        &file,
        "{\"format\":1,\"readable_id\":\"com.lai.haze\",\"name\":\"Haze\",\
         \"folder_name\":\"Haze\",\"main_exe\":\"Haze.exe\",\
         \"icon\":{\"kind\":\"none\"},\"source\":\"s\",\
         \"file_types\":[{\"ext\":\".Haze\",\"name\":\"Haze 專案\"}]}",
    )
    .unwrap();
    let c = BuildConfig::load(&file).unwrap();
    assert_eq!(c.file_types.len(), 1);
    assert_eq!(c.file_types[0].ext, "haze");
    assert_eq!(c.file_types[0].name.as_deref(), Some("Haze 專案"));
}

#[test]
fn 檔案類型_不合格時讀檔存檔和_to_plan_都失敗而且原檔不變() {
    let t = TempDir::new();
    let root = std::path::absolute(&t.0).unwrap();
    let file = root.join("Haze.dew.json");
    let bad = FileType {
        ext: "exe".into(),
        name: None,
    };
    let mut c = sample(&root);
    c.file_types = vec![bad.clone()];
    fs::write(&file, "舊內容").unwrap();
    let e = c.save(&file).unwrap_err();
    assert!(matches!(e, ConfigError::BadFileType(_)), "{e}");
    assert_eq!(fs::read_to_string(&file).unwrap(), "舊內容");
    assert!(!temp_path(&file).exists());
    assert!(matches!(
        c.to_plan("1.0"),
        Err(ConfigError::BadFileType(FileTypeError::BlockedExt(_)))
    ));

    fs::write(
        &file,
        "{\"format\":1,\"readable_id\":\"com.lai.haze\",\"name\":\"Haze\",\
         \"folder_name\":\"Haze\",\"main_exe\":\"Haze.exe\",\
         \"icon\":{\"kind\":\"none\"},\"source\":\"s\",\
         \"file_types\":[{\"ext\":\"exe\"}]}",
    )
    .unwrap();
    let e = BuildConfig::load(&file).unwrap_err();
    assert!(
        matches!(e, ConfigError::BadFileType(FileTypeError::BlockedExt(_))),
        "{e}"
    );
    assert!(e.to_string().starts_with("檔案類型不合格："), "{e}");
}

#[test]
fn 沒有檔案類型時設定檔不含這個欄位() {
    let t = TempDir::new();
    let root = std::path::absolute(&t.0).unwrap();
    let file = root.join("Haze.dew.json");
    sample(&root).save(&file).unwrap();
    let text = fs::read_to_string(&file).unwrap();
    assert!(!text.contains("file_types"), "{text}");
}

/// 有背景、深色背景、比例和自訂箭頭的設定。圖片檔案不存在也可以存取設定檔。
fn with_pictures(root: &Path) -> BuildConfig {
    let mut c = sample(root);
    c.aspect = Aspect::Wide;
    c.background = Some(root.join("assets").join("bg.jpg"));
    c.background_dark = Some(root.join("assets").join("bg-dark.jpg"));
    c.arrow = ArrowSource::Png(root.join("assets").join("arrow.png"));
    c
}

#[test]
fn 背景和箭頭存了再讀回來一樣而且是相對路徑() {
    let t = TempDir::new();
    let root = std::path::absolute(&t.0).unwrap();
    let file = root.join("Haze.dew.json");
    let c = with_pictures(&root);
    c.save(&file).unwrap();
    let text = fs::read_to_string(&file).unwrap();
    assert!(
        text.contains(
            "  \"round_icon\": true,\n  \"aspect\": \"16:9\",\n  \"background\": \"assets/bg.jpg\",\n  \"background_dark\": \"assets/bg-dark.jpg\",\n  \"arrow\": {\n    \"kind\": \"png\",\n    \"path\": \"assets/arrow.png\"\n  },\n"
        ),
        "{text}"
    );
    assert_eq!(BuildConfig::load(&file).unwrap(), c);
    let plan = c.to_plan("1.0").unwrap();
    assert_eq!(plan.aspect, c.aspect);
    assert_eq!(plan.background, c.background);
    assert_eq!(plan.background_dark, c.background_dark);
    assert_eq!(plan.arrow, c.arrow);

    let mut hidden = sample(&root);
    hidden.arrow = ArrowSource::Hidden;
    hidden.save(&file).unwrap();
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.contains("\"kind\": \"hidden\""), "{text}");
    assert_eq!(BuildConfig::load(&file).unwrap(), hidden);
}

#[test]
fn 沒有設定背景和箭頭時不寫入() {
    let t = TempDir::new();
    let root = std::path::absolute(&t.0).unwrap();
    let file = root.join("Haze.dew.json");
    sample(&root).save(&file).unwrap();
    let text = fs::read_to_string(&file).unwrap();
    for key in ["aspect", "background", "arrow"] {
        assert!(!text.contains(key), "{key}: {text}");
    }
}

/// 在最小的舊版設定檔後面加上 `extra`。
fn load_with(extra: &str) -> Result<BuildConfig, ConfigError> {
    let t = TempDir::new();
    let file = t.0.join("x.dew.json");
    let body = format!(
        "{{\"format\":1,\"readable_id\":\"a.b\",\"name\":\"N\",\"folder_name\":\"N\",\
         \"main_exe\":\"n.exe\",\"icon\":{{\"kind\":\"none\"}},\"source\":\"src\"{extra}}}"
    );
    fs::write(&file, body).unwrap();
    BuildConfig::load(&file)
}

#[test]
fn 舊的設定檔和內建箭頭可以讀取() {
    for extra in ["", ",\"arrow\":{\"kind\":\"builtin\"}"] {
        let c = load_with(extra).unwrap();
        assert_eq!(c.aspect, Aspect::Standard);
        assert_eq!(c.background, None);
        assert_eq!(c.background_dark, None);
        assert_eq!(c.arrow, ArrowSource::Builtin);
    }
}

#[test]
fn 解除安裝的背景存了再讀回來一樣() {
    let t = TempDir::new();
    let root = std::path::absolute(&t.0).unwrap();
    let file = root.join("Haze.dew.json");
    for (setting, stored) in [
        (UninstallBackground::Same, None),
        (
            UninstallBackground::Plain,
            Some("\"uninstall_background\": {\n    \"kind\": \"none\"\n  }"),
        ),
        (
            UninstallBackground::Image(root.join("assets").join("uninstall.jpg")),
            Some(
                "\"uninstall_background\": {\n    \"kind\": \"image\",\n    \"path\": \"assets/uninstall.jpg\"\n  }",
            ),
        ),
    ] {
        let mut c = with_pictures(&root);
        c.uninstall_background = setting;
        c.save(&file).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        match stored {
            Some(stored) => assert!(text.contains(stored), "{text}"),
            None => assert!(!text.contains("uninstall_background"), "{text}"),
        }
        assert_eq!(BuildConfig::load(&file).unwrap(), c);
        let plan = c.to_plan("1.0").unwrap();
        assert_eq!(plan.uninstall_background, c.uninstall_background);
    }
    let same = load_with(",\"uninstall_background\":{\"kind\":\"same\"}").unwrap();
    assert_eq!(same.uninstall_background, UninstallBackground::Same);
}

#[test]
fn 缺少背景時不能設定解除安裝的背景() {
    for extra in [
        ",\"uninstall_background\":{\"kind\":\"none\"}",
        ",\"uninstall_background\":{\"kind\":\"image\",\"path\":\"u.jpg\"}",
    ] {
        assert!(
            matches!(load_with(extra), Err(ConfigError::NeedsBackground)),
            "{extra}"
        );
    }
    let t = TempDir::new();
    let root = std::path::absolute(&t.0).unwrap();
    let file = root.join("Haze.dew.json");
    for setting in [
        UninstallBackground::Plain,
        UninstallBackground::Image(root.join("u.jpg")),
    ] {
        let mut c = sample(&root);
        c.uninstall_background = setting;
        assert!(matches!(c.save(&file), Err(ConfigError::NeedsBackground)));
        assert!(!file.exists());
        assert!(matches!(
            c.to_plan("1.0"),
            Err(ConfigError::NeedsBackground)
        ));
    }
}

#[test]
fn 解除安裝的背景寫法錯誤() {
    for value in ["{\"kind\":\"other\"}", "{\"kind\":\"image\"}", "{}", "null"] {
        let extra = format!(",\"background\":\"b.jpg\",\"uninstall_background\":{value}");
        assert!(
            matches!(load_with(&extra), Err(ConfigError::Parse { .. })),
            "{value}"
        );
    }
}

#[test]
fn 缺少背景和不認得的比例() {
    for extra in [",\"background_dark\":\"d.jpg\"", ",\"aspect\":\"16:9\""] {
        assert!(
            matches!(load_with(extra), Err(ConfigError::NeedsBackground)),
            "{extra}"
        );
    }
    assert!(load_with(",\"aspect\":\"10:7\"").is_ok());
    assert!(matches!(
        load_with(",\"aspect\":\"2:1\",\"background\":\"b.jpg\""),
        Err(ConfigError::Parse { .. })
    ));

    let t = TempDir::new();
    let root = std::path::absolute(&t.0).unwrap();
    let file = root.join("Haze.dew.json");
    let mut dark = sample(&root);
    dark.background_dark = Some(root.join("d.jpg"));
    let mut wide = sample(&root);
    wide.aspect = Aspect::Wide;
    for c in [dark, wide] {
        assert!(matches!(c.save(&file), Err(ConfigError::NeedsBackground)));
        assert!(!file.exists());
        assert!(matches!(
            c.to_plan("1.0"),
            Err(ConfigError::NeedsBackground)
        ));
    }
}
