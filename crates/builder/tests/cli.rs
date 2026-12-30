//! `dew-builder` 命令列的整合測試（任務單 034）。空殼用測試程式自己（真的 exe、沒有負載）。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU32, Ordering};

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "DewBuilderCliTest-{}-{}",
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

/// 以繁體中文執行命令列。執行環境的顯示語言不一定是繁體中文。
fn cli(args: &[&dyn AsRef<std::ffi::OsStr>]) -> Output {
    let mut all: Vec<&dyn AsRef<std::ffi::OsStr>> = vec![&"--lang", &"zh-TW"];
    all.extend_from_slice(args);
    cli_raw(&all)
}

/// 照傳入的引數執行命令列，不加 `--lang`。
fn cli_raw(args: &[&dyn AsRef<std::ffi::OsStr>]) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_dew-builder"));
    for a in args {
        c.arg(a.as_ref());
    }
    c.output().unwrap()
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

fn make_source(root: &Path) -> PathBuf {
    let src = root.join("MyApp");
    fs::create_dir_all(src.join("data")).unwrap();
    fs::write(src.join("myapp.exe"), b"fake exe bytes").unwrap();
    fs::write(src.join("data/a.txt"), b"hello").unwrap();
    src
}

fn stub() -> PathBuf {
    std::env::current_exe().unwrap()
}

#[test]
fn init_再_build_產出讀得回來的安裝檔() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let cfg = t.0.join("app.dew.json");

    let o = cli(&[
        &"init",
        &src,
        &"-o",
        &cfg,
        &"--id",
        &"com.dewtest.myapp",
        &"--name",
        &"DewTest MyApp",
    ]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    assert!(text(&o.stdout).contains("com.dewtest.myapp"));
    assert!(cfg.is_file());

    let out = t.0.join("setup.exe");
    let o = cli(&[
        &"build",
        &cfg,
        &"--version",
        &"1.2.3",
        &"-o",
        &out,
        &"--stub",
        &stub(),
    ]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));

    let p = payload::open(&out).unwrap().expect("要有負載");
    let m = p.manifest();
    assert_eq!(m.app_id, builder::app_id_from("com.dewtest.myapp"));
    assert_eq!(m.app_name, "DewTest MyApp");
    assert_eq!(m.app_version, "1.2.3");
    assert_eq!(m.main_exe, "myapp.exe");
    assert_eq!(m.files.len(), 2);

    // 同一個設定檔再 build 一次，App ID 一樣。
    let out2 = t.0.join("setup2.exe");
    let o = cli(&[
        &"build",
        &cfg,
        &"--version",
        &"1.2.4",
        &"-o",
        &out2,
        &"--stub",
        &stub(),
    ]);
    assert_eq!(o.status.code(), Some(0));
    let p2 = payload::open(&out2).unwrap().unwrap();
    assert_eq!(p2.manifest().app_id, m.app_id);
}

#[test]
fn build_沒給輸出就放在設定檔旁邊_source_可以換() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let cfg = t.0.join("app.dew.json");
    cli(&[&"init", &src, &"-o", &cfg, &"--id", &"com.dewtest.myapp"]);

    let src2 = t.0.join("MyApp2");
    fs::create_dir_all(&src2).unwrap();
    fs::write(src2.join("myapp.exe"), b"fake exe bytes 2").unwrap();
    let o = cli(&[
        &"build",
        &cfg,
        &"--source",
        &src2,
        &"--version",
        &"2.0",
        &"--stub",
        &stub(),
    ]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    let out = t.0.join(builder::default_output_name("myapp", "2.0"));
    let p = payload::open(&out).unwrap().expect("輸出要在設定檔旁邊");
    assert_eq!(p.manifest().files.len(), 1);
}

#[test]
fn init_中文名稱用可讀_id_當資料夾名() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let cfg = t.0.join("app.dew.json");
    let o = cli(&[
        &"init",
        &src,
        &"-o",
        &cfg,
        &"--name",
        &"霧",
        &"--id",
        &"com.dewtest.wu",
    ]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    assert!(
        text(&o.stderr).contains("已改用「wu」"),
        "{}",
        text(&o.stderr)
    );
    let loaded = builder::BuildConfig::load(&cfg).unwrap();
    assert_eq!(loaded.folder_name, "wu");
}

#[test]
fn init_設定檔已存在就失敗且不覆蓋() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let cfg = t.0.join("app.dew.json");
    fs::write(&cfg, b"keep me").unwrap();
    let o = cli(&[&"init", &src, &"-o", &cfg, &"--id", &"com.dewtest.myapp"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(text(&o.stderr).contains("已存在，未覆寫"));
    assert_eq!(fs::read(&cfg).unwrap(), b"keep me");
}

#[test]
fn init_建議不出可讀_id_就失敗並提示用_id() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let cfg = t.0.join("app.dew.json");
    let o = cli(&[&"init", &src, &"-o", &cfg]);
    assert_eq!(o.status.code(), Some(1));
    assert!(text(&o.stderr).contains("--id"));
    assert!(!cfg.exists());
}

#[test]
fn init_找不到主程式就失敗() {
    let t = TempDir::new();
    let src = t.0.join("Empty");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("readme.txt"), b"x").unwrap();
    let cfg = t.0.join("app.dew.json");
    let o = cli(&[&"init", &src, &"-o", &cfg, &"--id", &"com.dewtest.empty"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(text(&o.stderr).contains("--main"));
}

#[test]
fn build_讀不出版本就失敗並提示用_version() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let cfg = t.0.join("app.dew.json");
    cli(&[&"init", &src, &"-o", &cfg, &"--id", &"com.dewtest.myapp"]);
    let o = cli(&[&"build", &cfg, &"--stub", &stub()]);
    assert_eq!(o.status.code(), Some(1));
    assert!(text(&o.stderr).contains("--version"));
}

#[test]
fn 找不到空殼就失敗() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let cfg = t.0.join("app.dew.json");
    cli(&[&"init", &src, &"-o", &cfg, &"--id", &"com.dewtest.myapp"]);
    let o = cli(&[
        &"build",
        &cfg,
        &"--version",
        &"1",
        &"--stub",
        &t.0.join("nope.exe"),
    ]);
    assert_eq!(o.status.code(), Some(1));
}

#[test]
fn 使用錯誤結束代碼是_2() {
    let t = TempDir::new();
    assert_eq!(cli(&[]).status.code(), Some(2));
    assert_eq!(cli(&[&"frobnicate"]).status.code(), Some(2));
    assert_eq!(cli(&[&"init", &t.0]).status.code(), Some(2), "缺 -o");
    assert_eq!(
        cli(&[&"build", &t.0, &"--bogus"]).status.code(),
        Some(2),
        "不認得的選項"
    );
    assert_eq!(cli(&[&"build", &t.0, &"--version"]).status.code(), Some(2));
}

#[test]
fn help_印用法並成功() {
    let o = cli(&[&"--help"]);
    assert_eq!(o.status.code(), Some(0));
    let out = text(&o.stdout);
    assert!(out.contains("dew init"), "{out}");
    assert!(!out.contains("dew-builder"), "{out}");
    assert!(out.contains("--no-desktop-shortcut"), "{out}");
}

// 這個測試假設編譯時沒有設定 `DEW_STUB`，也就是命令列沒有內嵌空殼。
#[test]
fn 沒有內嵌時用旁邊的空殼() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let cfg = t.0.join("app.dew.json");
    let o = cli(&[&"init", &src, &"-o", &cfg, &"--id", &"com.dewtest.myapp"]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));

    let dew = t.0.join("dew.exe");
    fs::copy(env!("CARGO_BIN_EXE_dew-builder"), &dew).unwrap();
    fs::copy(stub(), t.0.join("stub.exe")).unwrap();

    let out = t.0.join("setup.exe");
    let o = Command::new(&dew)
        .args(["--lang", "zh-TW", "build"])
        .arg(&cfg)
        .args(["--version", "1.0", "-o"])
        .arg(&out)
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    assert!(out.is_file());
}

// 這個測試假設編譯時沒有設定 `DEW_STUB`，也就是命令列沒有內嵌空殼。
#[test]
fn 沒有空殼時提示用_stub_指定() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let cfg = t.0.join("app.dew.json");
    let o = cli(&[&"init", &src, &"-o", &cfg, &"--id", &"com.dewtest.myapp"]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));

    let dew = t.0.join("dew.exe");
    fs::copy(env!("CARGO_BIN_EXE_dew-builder"), &dew).unwrap();

    let out = t.0.join("setup.exe");
    let o = Command::new(&dew)
        .args(["--lang", "zh-TW", "build"])
        .arg(&cfg)
        .args(["--version", "1.0", "-o"])
        .arg(&out)
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1), "{}", text(&o.stderr));
    assert!(text(&o.stderr).contains("--stub"), "{}", text(&o.stderr));
    assert!(!out.exists());
}

/// 1×1 的 PNG（RGBA 一個藍點）。
const TINY_PNG: [u8; 70] = [
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xe0, 0x6a, 0xf9, 0xff,
    0x1f, 0x00, 0x04, 0xb6, 0x02, 0x8d, 0x93, 0x50, 0xa5, 0x09, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

#[test]
fn build_版本號比不出新舊_警告但照樣打包() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let cfg = t.0.join("app.dew.json");
    cli(&[&"init", &src, &"-o", &cfg, &"--id", &"com.dewtest.myapp"]);

    let out = t.0.join("setup.exe");
    let o = cli(&[
        &"build",
        &cfg,
        &"--version",
        &"v1.2",
        &"-o",
        &out,
        &"--stub",
        &stub(),
    ]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    assert!(out.is_file());
    assert!(
        text(&o.stderr).contains("無法比較版本號 v1.2 的新舊"),
        "{}",
        text(&o.stderr)
    );
}

#[test]
fn build_版本號正常_沒有警告() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let cfg = t.0.join("app.dew.json");
    cli(&[&"init", &src, &"-o", &cfg, &"--id", &"com.dewtest.myapp"]);

    let out = t.0.join("setup.exe");
    let o = cli(&[
        &"build",
        &cfg,
        &"--version",
        &"1.2.0",
        &"-o",
        &out,
        &"--stub",
        &stub(),
    ]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    assert!(
        !text(&o.stderr).contains("無法比較版本號"),
        "{}",
        text(&o.stderr)
    );
}

#[test]
fn init_round_icon_打包出_256_的圓角圖示() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let cfg = t.0.join("app.dew.json");
    let icon = t.0.join("icon.png");
    fs::write(&icon, TINY_PNG).unwrap();
    let o = cli(&[
        &"init",
        &src,
        &"-o",
        &cfg,
        &"--id",
        &"com.dewtest.myapp",
        &"--icon",
        &icon,
        &"--round-icon",
    ]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    assert!(text(&o.stdout).contains("圓角"));
    assert!(
        fs::read_to_string(&cfg)
            .unwrap()
            .contains("\"round_icon\": true")
    );

    let out = t.0.join("setup.exe");
    let o = cli(&[
        &"build",
        &cfg,
        &"--version",
        &"1.0",
        &"-o",
        &out,
        &"--stub",
        &stub(),
    ]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    let p = payload::open(&out).unwrap().unwrap();
    let png = p.manifest().icon_png.clone().unwrap();
    // PNG 檔頭後面的 IHDR：寬、高在第 16～23 位元組
    assert_eq!(&png[16..24], &[0, 0, 1, 0, 0, 0, 1, 0], "切完是 256×256");
}

#[test]
fn init_沒有給_scope_是目前使用者且不鎖定() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let cfg = t.0.join("app.dew.json");
    let o = cli(&[&"init", &src, &"-o", &cfg, &"--id", &"com.dewtest.myapp"]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    assert!(
        text(&o.stdout).contains("安裝範圍：目前使用者"),
        "{}",
        text(&o.stdout)
    );
    let loaded = builder::BuildConfig::load(&cfg).unwrap();
    assert_eq!(loaded.scope_default, payload::InstallScope::User);
    assert!(!loaded.scope_locked);
    let body = fs::read_to_string(&cfg).unwrap();
    assert!(!body.contains("scope_default"), "{body}");
    assert!(!body.contains("scope_locked"), "{body}");
}

#[test]
fn init_scope_machine_和_lock_scope_寫進設定檔() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let cfg = t.0.join("app.dew.json");
    let o = cli(&[
        &"init",
        &src,
        &"-o",
        &cfg,
        &"--id",
        &"com.dewtest.myapp",
        &"--scope",
        &"machine",
        &"--lock-scope",
    ]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    assert!(
        text(&o.stdout).contains("安裝範圍：此電腦的所有使用者（安裝時無法變更）"),
        "{}",
        text(&o.stdout)
    );
    let loaded = builder::BuildConfig::load(&cfg).unwrap();
    assert_eq!(loaded.scope_default, payload::InstallScope::Machine);
    assert!(loaded.scope_locked);
}

#[test]
fn init_scope_user_寫成目前使用者() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let cfg = t.0.join("app.dew.json");
    let o = cli(&[
        &"init",
        &src,
        &"-o",
        &cfg,
        &"--id",
        &"com.dewtest.myapp",
        &"--scope",
        &"user",
    ]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    let loaded = builder::BuildConfig::load(&cfg).unwrap();
    assert_eq!(loaded.scope_default, payload::InstallScope::User);
    assert!(!loaded.scope_locked);
}

#[test]
fn init_scope_寫錯是使用錯誤() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    for (i, bad) in ["Machine", "all", ""].into_iter().enumerate() {
        let cfg = t.0.join(format!("bad-{i}.dew.json"));
        let o = cli(&[
            &"init",
            &src,
            &"-o",
            &cfg,
            &"--id",
            &"com.dewtest.myapp",
            &"--scope",
            &bad,
        ]);
        assert_eq!(o.status.code(), Some(2), "{bad:?}：{}", text(&o.stderr));
        assert!(
            text(&o.stderr).contains("--scope 只能是 user 或 machine"),
            "{bad:?}：{}",
            text(&o.stderr)
        );
        assert!(!cfg.exists(), "{bad:?}");
    }
}

#[test]
fn init_scope_重複給是使用錯誤() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let cfg = t.0.join("app.dew.json");
    let o = cli(&[
        &"init",
        &src,
        &"-o",
        &cfg,
        &"--id",
        &"com.dewtest.myapp",
        &"--scope",
        &"user",
        &"--scope",
        &"machine",
    ]);
    assert_eq!(o.status.code(), Some(2), "{}", text(&o.stderr));
    assert!(!cfg.exists());
}

#[test]
fn build_不接受範圍的選項() {
    let t = TempDir::new();
    let cfg = t.0.join("app.dew.json");
    let o = cli(&[&"build", &cfg, &"--scope", &"user"]);
    assert_eq!(o.status.code(), Some(2), "{}", text(&o.stderr));
    let o = cli(&[&"build", &cfg, &"--lock-scope"]);
    assert_eq!(o.status.code(), Some(2), "{}", text(&o.stderr));
}

/// 四種語言的 `--lang` 值和該語言的 `H_INIT`。
const LANGS: [(&str, &str); 4] = [
    ("zh-TW", "從來源資料夾建立設定檔。不會覆寫已存在的檔案。"),
    ("zh-CN", "从源文件夹创建配置文件。不会覆盖已存在的文件。"),
    (
        "en",
        "Create a configuration file from a source folder. Existing files aren't overwritten.",
    ),
    (
        "ja",
        "ソースフォルダーから設定ファイルを作成します。既存のファイルは上書きしません。",
    ),
];

fn help_of(lang: &str) -> String {
    let o = cli_raw(&[&"--lang", &lang, &"--help"]);
    assert_eq!(o.status.code(), Some(0), "{lang}：{}", text(&o.stderr));
    text(&o.stdout)
}

#[test]
fn 四種語言的說明() {
    for (lang, h_init) in LANGS {
        let out = help_of(lang);
        assert!(out.contains(h_init), "{lang}：{out}");
        let options = match lang {
            "zh-TW" => "[選項]",
            "zh-CN" => "[选项]",
            "en" => "[options]",
            _ => "[オプション]",
        };
        assert!(out.contains(options), "{lang}：{out}");
        assert!(out.contains("dew init"), "{lang}：{out}");
        assert!(out.contains("--conflict-folder-name"), "{lang}：{out}");
    }
}

#[test]
fn 說明的選項對齊() {
    for (lang, _) in LANGS {
        let out = help_of(lang);
        let rows: Vec<&str> = out.lines().filter(|l| l.starts_with("    -")).collect();
        assert_eq!(rows.len(), 27, "{lang}：{out}");
        for row in rows {
            // 前 36 個字元是縮排和選項，都是 ASCII，所以位元組數就是欄數。
            let (option, description) = row.split_at_checked(36).expect(row);
            assert!(option.is_ascii() && option.ends_with(' '), "{lang}：{row}");
            assert!(!description.starts_with(' '), "{lang}：{row}");
        }
    }
}

#[test]
fn 英文的輸出只有_ascii() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let cfg = t.0.join("app.dew.json");
    let out = t.0.join("setup.exe");
    // 暫存資料夾的路徑可能含有其他字元，先移除再檢查。
    let temp = t.0.display().to_string();
    let check = |o: &Output, code: i32| {
        let all = format!("{}{}", text(&o.stdout), text(&o.stderr)).replace(&temp, "");
        assert_eq!(o.status.code(), Some(code), "{all}");
        assert!(!all.is_empty() && all.is_ascii(), "{all}");
    };

    check(&cli_raw(&[&"--lang", &"en", &"--help"]), 0);
    check(&cli_raw(&[&"--lang", &"en", &"frobnicate"]), 2);
    check(
        &cli_raw(&[
            &"--lang",
            &"en",
            &"init",
            &src,
            &"-o",
            &cfg,
            &"--id",
            &"com.dewtest.myapp",
            &"--name",
            &"DewTest MyApp",
        ]),
        0,
    );
    check(
        &cli_raw(&[
            &"--lang",
            &"en",
            &"build",
            &cfg,
            &"--version",
            &"v1.2",
            &"-o",
            &out,
            &"--stub",
            &stub(),
        ]),
        0,
    );

    // `builder` 的訊息含有彎引號和彎撇號，英文時要換成 ASCII。詳細資料是系統的文字，不檢查。
    let o = cli_raw(&[&"--lang", &"en", &"build", &t.0.join("nope.dew.json")]);
    let stderr = text(&o.stderr);
    let first = stderr.lines().next().unwrap();
    assert!(first.is_ascii(), "{first}");
    assert!(first.contains("\"nope.dew.json\" couldn't"), "{first}");
}

#[test]
fn lang_可以放在命令前後() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let first = t.0.join("first.dew.json");
    let last = t.0.join("last.dew.json");
    let id = "com.dewtest.myapp";
    let before = cli_raw(&[&"--lang", &"ja", &"init", &src, &"-o", &first, &"--id", &id]);
    let after = cli_raw(&[&"init", &src, &"-o", &last, &"--id", &id, &"--lang", &"JA"]);
    for o in [before, after] {
        assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
        assert!(
            text(&o.stdout).contains("を保存しました。"),
            "{}",
            text(&o.stdout)
        );
    }
}

#[test]
fn lang_寫錯是使用錯誤() {
    let cases: [&[&dyn AsRef<std::ffi::OsStr>]; 3] = [
        &[&"--lang", &"fr", &"--help"],
        &[&"--help", &"--lang"],
        &[&"--lang", &"ja", &"--lang", &"en", &"--help"],
    ];
    for args in cases {
        let o = cli_raw(args);
        assert_eq!(o.status.code(), Some(2), "{}", text(&o.stderr));
        assert_eq!(text(&o.stderr).lines().count(), 2, "{}", text(&o.stderr));
        assert!(text(&o.stderr).contains("--lang"), "{}", text(&o.stderr));
        assert!(o.stdout.is_empty(), "{}", text(&o.stdout));
    }
}

#[test]
fn 錯誤附上完整路徑和系統錯誤() {
    let t = TempDir::new();
    let cfg = t.0.join("app.dew.json");
    let o = cli(&[&"build", &cfg]);
    assert_eq!(o.status.code(), Some(1));
    let stderr = text(&o.stderr);
    let lines: Vec<&str> = stderr.lines().collect();
    assert_eq!(lines.len(), 2, "{stderr}");
    let temp = t.0.display().to_string();
    assert!(lines[0].contains("app.dew.json"), "{stderr}");
    assert!(!lines[0].contains(&temp), "{stderr}");
    assert!(lines[1].starts_with("詳細資料："), "{stderr}");
    assert!(lines[1].contains(&cfg.display().to_string()), "{stderr}");
}

#[test]
fn 指定的空殼讀不到時說明是_stub() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let cfg = t.0.join("app.dew.json");
    cli(&[&"init", &src, &"-o", &cfg, &"--id", &"com.dewtest.myapp"]);
    let o = cli(&[
        &"build",
        &cfg,
        &"--version",
        &"1",
        &"--stub",
        &t.0.join("nope.exe"),
    ]);
    assert_eq!(o.status.code(), Some(1));
    let stderr = text(&o.stderr);
    assert!(stderr.contains("--stub"), "{stderr}");
    assert!(stderr.contains("nope.exe"), "{stderr}");
}

#[test]
fn init_path_exe_寫進設定檔和負載() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    fs::create_dir_all(src.join("tools")).unwrap();
    fs::write(src.join("tools/cli.exe"), b"fake cli").unwrap();
    let cfg = t.0.join("app.dew.json");
    let o = cli(&[
        &"init",
        &src,
        &"-o",
        &cfg,
        &"--id",
        &"com.dewtest.myapp",
        &"--main",
        &"myapp.exe",
        &"--path-exe",
        &"tools\\cli.exe",
    ]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    assert!(
        text(&o.stdout).contains("加入 PATH 的執行檔：tools/cli.exe"),
        "{}",
        text(&o.stdout)
    );
    let loaded = builder::BuildConfig::load(&cfg).unwrap();
    assert_eq!(loaded.path_exe.as_deref(), Some("tools/cli.exe"));

    let out = t.0.join("setup.exe");
    let o = cli(&[
        &"build",
        &cfg,
        &"--version",
        &"1.0",
        &"-o",
        &out,
        &"--stub",
        &stub(),
    ]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    let p = payload::open(&out).unwrap().expect("要有負載");
    assert_eq!(p.manifest().path_exe.as_deref(), Some("tools/cli.exe"));
}

#[test]
fn init_path_exe_找不到就失敗而且不寫設定檔() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let cfg = t.0.join("app.dew.json");
    let o = cli(&[
        &"init",
        &src,
        &"-o",
        &cfg,
        &"--id",
        &"com.dewtest.myapp",
        &"--path-exe",
        &"tools\\cli.exe",
    ]);
    assert_eq!(o.status.code(), Some(1), "{}", text(&o.stderr));
    assert!(
        text(&o.stderr).contains("找不到要加入 PATH 的執行檔「tools/cli.exe」"),
        "{}",
        text(&o.stderr)
    );
    assert!(!cfg.exists());
}

#[test]
fn init_沒有給_path_exe_設定檔不含這個欄位() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let cfg = t.0.join("app.dew.json");
    let o = cli(&[&"init", &src, &"-o", &cfg, &"--id", &"com.dewtest.myapp"]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    assert!(!text(&o.stdout).contains("PATH"), "{}", text(&o.stdout));
    let body = fs::read_to_string(&cfg).unwrap();
    assert!(!body.contains("path_exe"), "{body}");
}

#[test]
fn init_預設建立桌面捷徑() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let cfg = t.0.join("app.dew.json");
    let o = cli(&[&"init", &src, &"-o", &cfg, &"--id", &"com.dewtest.myapp"]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    let out = text(&o.stdout);
    assert!(out.contains("桌面捷徑：開啟"), "{out}");
    let body = fs::read_to_string(&cfg).unwrap();
    assert!(body.contains("\"desktop_shortcut\": true"), "{body}");
    let loaded = builder::BuildConfig::load(&cfg).unwrap();
    assert!(loaded.desktop_shortcut);

    let out_path = t.0.join("setup.exe");
    let o = cli(&[
        &"build",
        &cfg,
        &"--version",
        &"1.0",
        &"-o",
        &out_path,
        &"--stub",
        &stub(),
    ]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    let p = payload::open(&out_path).unwrap().expect("要有負載");
    assert!(p.manifest().desktop_shortcut);
}

#[test]
fn init_no_desktop_shortcut_不建立桌面捷徑() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let cfg = t.0.join("app.dew.json");
    let o = cli(&[
        &"init",
        &src,
        &"-o",
        &cfg,
        &"--id",
        &"com.dewtest.myapp",
        &"--no-desktop-shortcut",
    ]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    assert!(!text(&o.stdout).contains("桌面捷徑"), "{}", text(&o.stdout));
    let body = fs::read_to_string(&cfg).unwrap();
    assert!(!body.contains("desktop_shortcut"), "{body}");
    let loaded = builder::BuildConfig::load(&cfg).unwrap();
    assert!(!loaded.desktop_shortcut);
}

#[test]
fn init_desktop_shortcut_和其他不認得的選項相同() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let old_cfg = t.0.join("old.dew.json");
    let bogus_cfg = t.0.join("bogus.dew.json");
    let old = cli(&[
        &"init",
        &src,
        &"-o",
        &old_cfg,
        &"--id",
        &"com.dewtest.myapp",
        &"--desktop-shortcut",
    ]);
    let bogus = cli(&[
        &"init",
        &src,
        &"-o",
        &bogus_cfg,
        &"--id",
        &"com.dewtest.myapp",
        &"--bogus",
    ]);
    assert_eq!(old.status.code(), Some(2), "{}", text(&old.stderr));
    assert_eq!(bogus.status.code(), Some(2), "{}", text(&bogus.stderr));
    assert_eq!(text(&old.stdout), text(&bogus.stdout));
    assert_eq!(
        text(&old.stderr),
        text(&bogus.stderr).replace("--bogus", "--desktop-shortcut")
    );
    assert!(text(&old.stderr).contains("無法辨識選項「--desktop-shortcut」"));
    assert!(!old_cfg.exists());
    assert!(!bogus_cfg.exists());
}

#[test]
fn init_file_type_寫進設定檔和負載() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let cfg = t.0.join("app.dew.json");
    let o = cli(&[
        &"init",
        &src,
        &"-o",
        &cfg,
        &"--id",
        &"com.dewtest.myapp",
        &"--file-type",
        &".Haze=Haze 專案",
        &"--file-type",
        &"hzt",
    ]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    let out = text(&o.stdout);
    assert!(out.contains("檔案類型：.haze、.hzt"), "{out}");

    let loaded = builder::BuildConfig::load(&cfg).unwrap();
    assert_eq!(loaded.file_types.len(), 2);
    assert_eq!(loaded.file_types[0].ext, "haze");
    assert_eq!(loaded.file_types[0].name.as_deref(), Some("Haze 專案"));
    assert_eq!(loaded.file_types[1].ext, "hzt");
    assert_eq!(loaded.file_types[1].name, None);

    let exe = t.0.join("setup.exe");
    let o = cli(&[
        &"build",
        &cfg,
        &"--version",
        &"1.0",
        &"-o",
        &exe,
        &"--stub",
        &stub(),
    ]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    let p = payload::open(&exe).unwrap().expect("要有負載");
    assert_eq!(p.manifest().file_types, loaded.file_types);

    // 英文的摘要用逗號分隔。
    let cfg_en = t.0.join("en.dew.json");
    let o = cli_raw(&[
        &"--lang",
        &"en",
        &"init",
        &src,
        &"-o",
        &cfg_en,
        &"--id",
        &"com.dewtest.myapp",
        &"--file-type",
        &"haze",
        &"--file-type",
        &"hzt",
    ]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    assert!(
        text(&o.stdout).contains("File types: .haze, .hzt"),
        "{}",
        text(&o.stdout)
    );
}

#[test]
fn init_file_type_不合格就失敗而且不寫設定檔() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    for (arg, message) in [
        ("exe", "副檔名「.exe」不能設定為檔案類型"),
        ("haze=", "副檔名「.haze」的類型名稱不正確"),
    ] {
        let cfg = t.0.join("app.dew.json");
        let o = cli(&[
            &"init",
            &src,
            &"-o",
            &cfg,
            &"--id",
            &"com.dewtest.myapp",
            &"--file-type",
            &arg,
        ]);
        assert_eq!(o.status.code(), Some(1), "{}", text(&o.stderr));
        assert!(
            text(&o.stderr).contains(message),
            "{arg}：{}",
            text(&o.stderr)
        );
        assert!(!cfg.exists(), "{arg}");
    }
}

#[test]
fn init_沒有給_file_type_設定檔不含這個欄位() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let cfg = t.0.join("app.dew.json");
    let o = cli(&[&"init", &src, &"-o", &cfg, &"--id", &"com.dewtest.myapp"]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    assert!(!text(&o.stdout).contains("檔案類型"), "{}", text(&o.stdout));
    let body = fs::read_to_string(&cfg).unwrap();
    assert!(!body.contains("file_types"), "{body}");
}

/// 建好來源資料夾、背景圖和箭頭圖，傳回這三者和設定檔的路徑。
fn picture_fixture(t: &TempDir) -> (PathBuf, PathBuf, PathBuf, PathBuf) {
    let src = make_source(&t.0);
    let (bg, arrow) = (t.0.join("bg.png"), t.0.join("arrow.png"));
    fs::write(&bg, TINY_PNG).unwrap();
    fs::write(&arrow, TINY_PNG).unwrap();
    (src, bg, arrow, t.0.join("app.dew.json"))
}

/// 以 `lang` 執行 `init`，在固定引數後面加上 `extra`。
fn init_with(lang: &str, src: &Path, cfg: &Path, extra: &[&dyn AsRef<std::ffi::OsStr>]) -> Output {
    let mut args: Vec<&dyn AsRef<std::ffi::OsStr>> = vec![
        &"--lang",
        &lang,
        &"init",
        &src,
        &"-o",
        &cfg,
        &"--id",
        &"com.dewtest.myapp",
    ];
    args.extend_from_slice(extra);
    cli_raw(&args)
}

#[test]
fn init_背景和箭頭寫進設定檔和負載() {
    let t = TempDir::new();
    let (src, bg, arrow, cfg) = picture_fixture(&t);
    let o = init_with(
        "zh-TW",
        &src,
        &cfg,
        &[
            &"--background",
            &bg,
            &"--background-dark",
            &bg,
            &"--arrow",
            &arrow,
        ],
    );
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    let out = text(&o.stdout);
    for line in [
        format!("背景圖：{}", bg.display()),
        format!("深色模式的背景圖：{}", bg.display()),
        "視窗比例：1:1".to_string(),
        format!("箭頭：{}", arrow.display()),
    ] {
        assert!(out.contains(&line), "{line}: {out}");
    }
    let loaded = builder::BuildConfig::load(&cfg).unwrap();
    assert_eq!(loaded.aspect, builder::Aspect::Square);
    assert_eq!(loaded.background.as_deref(), Some(bg.as_path()));
    assert_eq!(loaded.background_dark.as_deref(), Some(bg.as_path()));
    assert_eq!(loaded.arrow, builder::ArrowSource::Png(arrow));

    let exe = t.0.join("setup.exe");
    let o = cli(&[
        &"build",
        &cfg,
        &"--version",
        &"1.0",
        &"-o",
        &exe,
        &"--stub",
        &stub(),
    ]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    let p = payload::open(&exe).unwrap().expect("要有負載");
    let m = p.manifest();
    assert_eq!(m.aspect, builder::Aspect::Square);
    assert!(m.background.is_some() && m.background_dark.is_some() && m.arrow_png.is_some());
}

#[test]
fn init_指定比例和不顯示箭頭() {
    let t = TempDir::new();
    let (src, bg, _, cfg) = picture_fixture(&t);
    for (i, (ratio, want)) in [
        ("10:7", builder::Aspect::Standard),
        ("16:9", builder::Aspect::Wide),
        ("4:3", builder::Aspect::Classic),
        ("1:1", builder::Aspect::Square),
        ("3:4", builder::Aspect::Portrait),
    ]
    .into_iter()
    .enumerate()
    {
        let cfg = t.0.join(format!("{i}.dew.json"));
        let o = init_with(
            "zh-TW",
            &src,
            &cfg,
            &[&"--background", &bg, &"--aspect", &ratio, &"--no-arrow"],
        );
        assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
        let out = text(&o.stdout);
        assert!(out.contains(&format!("視窗比例：{ratio}")), "{out}");
        assert!(out.contains("箭頭：不顯示"), "{out}");
        assert!(!out.contains("深色模式"), "{out}");
        let loaded = builder::BuildConfig::load(&cfg).unwrap();
        assert_eq!(loaded.aspect, want);
        assert_eq!(loaded.arrow, builder::ArrowSource::Hidden);
    }
    // 沒有背景圖時可以只設定箭頭。沒有設定時不顯示任何相關欄位。
    let o = init_with("zh-TW", &src, &cfg, &[]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    let out = text(&o.stdout);
    for word in ["背景", "視窗比例", "箭頭"] {
        assert!(!out.contains(word), "{out}");
    }
}

#[test]
fn init_背景和箭頭的使用錯誤() {
    let t = TempDir::new();
    let (src, bg, arrow, cfg) = picture_fixture(&t);
    let check = |extra: &[&dyn AsRef<std::ffi::OsStr>], message: &str| {
        let o = init_with("zh-TW", &src, &cfg, extra);
        assert_eq!(o.status.code(), Some(2), "{message}: {}", text(&o.stderr));
        assert!(text(&o.stderr).contains(message), "{}", text(&o.stderr));
        assert!(!cfg.exists());
    };
    check(
        &[&"--background-dark", &bg],
        "--background-dark 必須和 --background 一起使用。",
    );
    check(
        &[&"--aspect", &"16:9"],
        "--aspect 必須和 --background 一起使用。",
    );
    check(
        &[&"--arrow", &arrow, &"--no-arrow"],
        "--arrow 和 --no-arrow 不能同時使用。",
    );
    for bad in ["2:1", "16x9", ""] {
        check(
            &[&"--background", &bg, &"--aspect", &bad],
            "--aspect 只能是 10:7、16:9、4:3、1:1 或 3:4。",
        );
    }
    for option in ["--background", "--background-dark", "--aspect", "--arrow"] {
        check(&[&option], option);
    }
}

#[test]
fn init_圖片無法使用就失敗而且不寫設定檔() {
    let t = TempDir::new();
    let (src, bg, _, cfg) = picture_fixture(&t);
    let bad = t.0.join("bad.png");
    fs::write(&bad, b"hello").unwrap();
    let missing = t.0.join("missing.png");
    let check = |extra: &[&dyn AsRef<std::ffi::OsStr>], message: &str| {
        let o = init_with("zh-TW", &src, &cfg, extra);
        assert_eq!(o.status.code(), Some(1), "{message}: {}", text(&o.stderr));
        assert!(text(&o.stderr).contains(message), "{}", text(&o.stderr));
        assert!(!cfg.exists());
    };
    check(&[&"--background", &bad], "無法使用圖片「bad.png」");
    check(
        &[&"--background", &bad, &"--aspect", &"4:3"],
        "無法使用圖片「bad.png」",
    );
    check(&[&"--background", &missing], "無法讀取圖片「missing.png」");
    check(
        &[&"--background", &bg, &"--background-dark", &bad],
        "無法使用圖片「bad.png」",
    );
    check(&[&"--arrow", &bad], "無法使用箭頭圖片「bad.png」");
    check(
        &[&"--background", &bg, &"--uninstall-background", &bad],
        "無法使用圖片「bad.png」",
    );
    check(
        &[&"--background", &bg, &"--uninstall-background", &missing],
        "無法讀取圖片「missing.png」",
    );
}

#[test]
fn init_解除安裝的背景寫進設定檔和負載() {
    let t = TempDir::new();
    let (src, bg, _, _) = picture_fixture(&t);
    let other = t.0.join("uninstall.png");
    fs::write(&other, TINY_PNG).unwrap();
    let cases: [(&str, Vec<&dyn AsRef<std::ffi::OsStr>>, _, _); 3] = [
        (
            "image",
            vec![&"--uninstall-background", &other],
            builder::UninstallBackground::Image(other.clone()),
            Some(format!("解除安裝畫面的背景圖：{}", other.display())),
        ),
        (
            "plain",
            vec![&"--no-uninstall-background"],
            builder::UninstallBackground::Plain,
            Some("解除安裝畫面的背景圖：無".to_string()),
        ),
        ("same", vec![], builder::UninstallBackground::Same, None),
    ];
    for (name, extra, want, line) in cases {
        let cfg = t.0.join(format!("{name}.dew.json"));
        let mut args: Vec<&dyn AsRef<std::ffi::OsStr>> = vec![&"--background", &bg];
        args.extend(extra);
        let o = init_with("zh-TW", &src, &cfg, &args);
        assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
        let out = text(&o.stdout);
        match line {
            Some(line) => assert!(out.contains(&line), "{line}: {out}"),
            None => assert!(!out.contains("解除安裝畫面"), "{out}"),
        }
        let loaded = builder::BuildConfig::load(&cfg).unwrap();
        assert_eq!(loaded.uninstall_background, want);

        let exe = t.0.join(format!("{name}.exe"));
        let o = cli(&[
            &"build",
            &cfg,
            &"--version",
            &"1.0",
            &"-o",
            &exe,
            &"--stub",
            &stub(),
        ]);
        assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
        let p = payload::open(&exe).unwrap().expect("要有負載");
        let m = p.manifest();
        assert_eq!(m.uninstall_background.is_some(), name == "image");
        assert_eq!(m.uninstall_plain, name == "plain");
    }
}

#[test]
fn init_解除安裝背景的使用錯誤() {
    let t = TempDir::new();
    let (src, bg, _, cfg) = picture_fixture(&t);
    let check = |extra: &[&dyn AsRef<std::ffi::OsStr>], message: &str| {
        let o = init_with("zh-TW", &src, &cfg, extra);
        assert_eq!(o.status.code(), Some(2), "{message}: {}", text(&o.stderr));
        assert!(text(&o.stderr).contains(message), "{}", text(&o.stderr));
        assert!(!cfg.exists());
    };
    check(
        &[&"--uninstall-background", &bg],
        "--uninstall-background 必須和 --background 一起使用。",
    );
    check(
        &[&"--no-uninstall-background"],
        "--no-uninstall-background 必須和 --background 一起使用。",
    );
    let conflict = "--uninstall-background 和 --no-uninstall-background 不能同時使用。";
    check(
        &[
            &"--background",
            &bg,
            &"--uninstall-background",
            &bg,
            &"--no-uninstall-background",
        ],
        conflict,
    );
    // 兩個選項同時使用而且缺少背景圖時，先顯示同時使用的錯誤。
    check(
        &[&"--uninstall-background", &bg, &"--no-uninstall-background"],
        conflict,
    );
    check(&[&"--uninstall-background"], "--uninstall-background");
}

#[test]
fn 解除安裝背景的四種語言() {
    let t = TempDir::new();
    let (src, bg, _, _) = picture_fixture(&t);
    for (lang, help, no_help, line) in [
        (
            "zh-TW",
            "解除安裝畫面的背景圖。未指定時與安裝畫面相同",
            "解除安裝畫面不使用背景圖",
            "解除安裝畫面的背景圖：無",
        ),
        (
            "zh-CN",
            "卸载界面的背景图片。未指定时与安装界面相同",
            "卸载界面不使用背景图片",
            "卸载界面的背景图片：无",
        ),
        (
            "en",
            "Background image for the uninstaller window. Defaults to the installer background",
            "Don't use a background image in the uninstaller window",
            "Uninstaller background image: None",
        ),
        (
            "ja",
            "アンインストール画面の背景画像。省略するとインストール画面と同じ画像を使用",
            "アンインストール画面で背景画像を使用しない",
            "アンインストール画面の背景画像: なし",
        ),
    ] {
        let out = help_of(lang);
        assert!(out.contains(help), "{lang}: {out}");
        assert!(out.contains(no_help), "{lang}: {out}");
        let cfg = t.0.join(format!("{lang}.dew.json"));
        let o = init_with(
            lang,
            &src,
            &cfg,
            &[&"--background", &bg, &"--no-uninstall-background"],
        );
        assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
        let out = text(&o.stdout);
        assert!(out.contains(line), "{lang} {line}: {out}");
    }
}

#[test]
fn 背景和箭頭的四種語言() {
    let t = TempDir::new();
    let (src, bg, _, _) = picture_fixture(&t);
    for (lang, help, labels, hidden) in [
        (
            "zh-TW",
            "安裝畫面的背景圖（PNG 或 JPEG）",
            ["背景圖：", "深色模式的背景圖：", "視窗比例：", "箭頭："],
            "不顯示",
        ),
        (
            "zh-CN",
            "安装界面的背景图片（PNG 或 JPEG）",
            ["背景图片：", "深色模式的背景图片：", "窗口比例：", "箭头："],
            "不显示",
        ),
        (
            "en",
            "Background image for the installer window (PNG or JPEG)",
            [
                "Background image: ",
                "Background image for dark mode: ",
                "Window aspect ratio: ",
                "Arrow: ",
            ],
            "Hidden",
        ),
        (
            "ja",
            "インストール画面の背景画像（PNG または JPEG）",
            [
                "背景画像: ",
                "ダークモードの背景画像: ",
                "ウィンドウの縦横比: ",
                "矢印: ",
            ],
            "非表示",
        ),
    ] {
        assert!(help_of(lang).contains(help), "{lang}");
        let cfg = t.0.join(format!("{lang}.dew.json"));
        let o = init_with(
            lang,
            &src,
            &cfg,
            &[
                &"--background",
                &bg,
                &"--background-dark",
                &bg,
                &"--no-arrow",
            ],
        );
        assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
        let out = text(&o.stdout);
        for label in labels {
            assert!(out.contains(label), "{lang} {label}: {out}");
        }
        assert!(out.contains(hidden), "{lang}: {out}");
    }
}
