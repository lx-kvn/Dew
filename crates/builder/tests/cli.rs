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

fn cli(args: &[&dyn AsRef<std::ffi::OsStr>]) -> Output {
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
        text(&o.stdout).contains("改用可讀 ID 的最後一段「wu」"),
        "{}",
        text(&o.stdout)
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
    assert!(text(&o.stderr).contains("已經存在"));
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
        .arg("build")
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
        .arg("build")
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
        text(&o.stderr).contains("無法以此版本號比較新舊"),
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
    assert!(!text(&o.stderr).contains("警告"), "{}", text(&o.stderr));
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
    assert!(text(&o.stdout).contains("套了圓角"), "{}", text(&o.stdout));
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
        text(&o.stdout).contains("範圍       ：目前使用者"),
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
        text(&o.stdout).contains("範圍       ：整台電腦（鎖定）"),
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
