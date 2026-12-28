use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::*;
use crate::env::testing::TestEnv;
use crate::journal::RegRoot;
use crate::journal::RegValue;

const LOCAL: &str = r"C:\Users\x\AppData\Local";
const PARENT: &str = r"Software\DewTest\none\Uninstall";
const APP: &str = "com.example.foo";
/// 日誌裡這一段的 id（`check_op` 用它找這一段的備份位置）。
const RUN: &str = "r1";

/// 假的環境：路徑都是假的，不會碰到真的資料夾（只查屬性，不存在就停）。
fn fake_env() -> Env {
    Env::for_test(Path::new(LOCAL), r"Software\DewTest\none")
}

fn install() -> PathBuf {
    PathBuf::from(format!(r"{LOCAL}\Programs\Foo"))
}

fn roots() -> AllowedRoots {
    AllowedRoots::for_run(&fake_env(), &install(), APP).expect("for_run 應該成功")
}

fn rule_of(r: Result<(), Reject>) -> Rule {
    r.expect_err("應該被擋").rule
}

#[test]
fn 安裝目錄底下放行() {
    let r = roots();
    let ok = [
        r"\Foo\bin\a.exe",
        r"\FOO\BIN\A.EXE",
        r"\Foo\a.exe",
        r"\Foo\\bin\\\a.exe",
        r"\Foo\bin\",
        r"\Foo\中文 資料夾\檔案.txt",
    ];
    for s in ok {
        let p = format!(r"{LOCAL}\Programs{s}");
        r.check_path(Path::new(&p))
            .unwrap_or_else(|e| panic!("{p}：{e}"));
    }
    // 小寫磁碟機代號、正斜線
    r.check_path(Path::new(r"c:\Users\x\AppData\Local\Programs\Foo\a.exe"))
        .unwrap();
    r.check_path(Path::new("C:/Users/x/AppData/Local/Programs/Foo/a.exe"))
        .unwrap();
}

#[test]
fn 怪寫法一律擋() {
    let r = roots();
    let cases: &[(&str, Rule)] = &[
        (
            r"C:\Users\x\AppData\Local\Programs\Foo\..\Bar\a.exe",
            Rule::DotComponent,
        ),
        (
            r"C:\Users\x\AppData\Local\Programs\Foo\.\a.exe",
            Rule::DotComponent,
        ),
        (
            r"C:\Users\x\AppData\Local\Programs\Foo\bin\..",
            Rule::DotComponent,
        ),
        (
            r"C:\Users\x\AppData\Local\Programs\Foo\a.exe.",
            Rule::DotComponent,
        ),
        (
            r"C:\Users\x\AppData\Local\Programs\Foo\a.exe ",
            Rule::DotComponent,
        ),
        (
            r"C:\Users\x\AppData\Local\Programs\Foo\bin \a.exe",
            Rule::DotComponent,
        ),
        (
            r"\\?\C:\Users\x\AppData\Local\Programs\Foo\a.exe",
            Rule::NotDrivePath,
        ),
        (
            r"\\.\C:\Users\x\AppData\Local\Programs\Foo\a.exe",
            Rule::NotDrivePath,
        ),
        (
            r"\??\C:\Users\x\AppData\Local\Programs\Foo\a.exe",
            Rule::NotDrivePath,
        ),
        (r"\\server\share\Foo\a.exe", Rule::NotDrivePath),
        (r"//server/share/Foo/a.exe", Rule::NotDrivePath),
        (r"Programs\Foo\a.exe", Rule::NotDrivePath),
        (r"C:Programs\Foo\a.exe", Rule::NotDrivePath),
        (
            r"\Users\x\AppData\Local\Programs\Foo\a.exe",
            Rule::NotDrivePath,
        ),
        ("", Rule::NotDrivePath),
        (
            r"C:\Users\x\AppData\Local\Programs\Foo\a.exe:evil",
            Rule::Colon,
        ),
        (
            r"C:\Users\x\AppData\Local\Programs\Foo\a.exe::$DATA",
            Rule::Colon,
        ),
        (
            r"C:\Users\x\AppData\Local\Programs\Foo\a*.exe",
            Rule::BadChar,
        ),
        (
            r"C:\Users\x\AppData\Local\Programs\Foo\a?.exe",
            Rule::BadChar,
        ),
        (
            "C:\\Users\\x\\AppData\\Local\\Programs\\Foo\\a\u{1}.exe",
            Rule::BadChar,
        ),
        (
            r"C:\Users\x\AppData\Local\Programs\FooBar\a.exe",
            Rule::OutsideRoots,
        ),
        (
            r"C:\Users\x\AppData\Local\Programs\Fo\a.exe",
            Rule::OutsideRoots,
        ),
        (
            r"C:\Users\x\AppData\Local\Programs\a.exe",
            Rule::OutsideRoots,
        ),
        (
            r"D:\Users\x\AppData\Local\Programs\Foo\a.exe",
            Rule::OutsideRoots,
        ),
        (r"C:\Windows\System32\kernel32.dll", Rule::OutsideRoots),
        (r"C:\Users\x\AppData\Local\Programs\Foo", Rule::IsRoot),
        (r"C:\Users\x\AppData\Local\Programs\foo\", Rule::IsRoot),
        (r"C:\Users\x\AppData\Local\StartMenu\Programs", Rule::IsRoot),
    ];
    for (p, want) in cases {
        let got = rule_of(r.check_path(Path::new(p)));
        assert_eq!(&got, want, "{p}");
    }
}

#[test]
fn 依動作種類檢查() {
    let r = roots();
    let file = |p: &str| Op::CreateFile {
        path: PathBuf::from(p),
        size: 0,
        crc32: 0,
    };
    let lnk = |p: &str| Op::CreateShortcut {
        path: PathBuf::from(p),
    };
    let start = format!(r"{LOCAL}\StartMenu\Programs");

    r.check_op(&file(&format!(r"{LOCAL}\Programs\Foo\a.exe")), RUN)
        .unwrap();
    r.check_op(
        &Op::CreateDir {
            path: PathBuf::from(format!(r"{LOCAL}\Programs\Foo\bin")),
        },
        RUN,
    )
    .unwrap();
    r.check_op(&lnk(&format!(r"{start}\Foo.lnk")), RUN).unwrap();
    r.check_op(&lnk(&format!(r"{start}\富士.LNK")), RUN)
        .unwrap();

    // 檔案不能動到捷徑資料夾；捷徑只能是直接一層的 .lnk、不能在安裝目錄
    let cases: &[(Op, Rule)] = &[
        (file(&format!(r"{start}\Foo.lnk")), Rule::OutsideRoots),
        (lnk(&format!(r"{start}\Sub\Foo.lnk")), Rule::NotShortcut),
        (lnk(&format!(r"{start}\Foo.exe")), Rule::NotShortcut),
        (lnk(&format!(r"{start}\Foo.lnk:x")), Rule::Colon),
        (
            lnk(&format!(r"{LOCAL}\Programs\Foo\Foo.lnk")),
            Rule::OutsideRoots,
        ),
        (
            Op::CreateDir {
                path: PathBuf::from(format!(r"{LOCAL}\Programs\Foo")),
            },
            Rule::IsRoot,
        ),
    ];
    for (op, want) in cases {
        assert_eq!(&rule_of(r.check_op(op, RUN)), want, "{op:?}");
    }

    let reg = |key: &str| Op::RegSetValue {
        root: RegRoot::Hkcu,
        key: key.to_string(),
        name: "x".into(),
        prev: Some(RegValue {
            kind: 1,
            data: vec![],
        }),
    };
    r.check_op(&reg(&format!(r"{PARENT}\{APP}")), RUN).unwrap();
    assert_eq!(
        rule_of(r.check_op(&reg(r"Software\Microsoft\Windows\CurrentVersion\Run"), RUN)),
        Rule::KeyOutsideRoots
    );
}

#[test]
fn 登錄表() {
    let r = roots();
    assert_eq!(r.uninstall_key(), format!(r"{PARENT}\{APP}"));
    for k in [
        format!(r"{PARENT}\{APP}"),
        format!(r"{PARENT}\{APP}\x"),
        format!(r"{PARENT}\{APP}\x\y"),
        format!(r"{}\{}", PARENT.to_uppercase(), APP.to_uppercase()),
    ] {
        r.check_key("HKCU", &k)
            .unwrap_or_else(|e| panic!("{k}：{e}"));
    }
    let cases: Vec<(&str, String, Rule)> = vec![
        ("HKCU", format!(r"{PARENT}\{APP}x"), Rule::KeyOutsideRoots),
        ("HKCU", PARENT.to_string(), Rule::KeyOutsideRoots),
        ("HKCU", format!(r"{PARENT}\other"), Rule::KeyOutsideRoots),
        (
            "HKCU",
            r"Software\Microsoft\Windows\CurrentVersion\Run".into(),
            Rule::KeyOutsideRoots,
        ),
        ("HKCU", format!(r"{PARENT}\\{APP}"), Rule::BadKey),
        ("HKCU", format!(r"\{PARENT}\{APP}"), Rule::BadKey),
        ("HKCU", format!(r"{PARENT}\{APP}\"), Rule::BadKey),
        ("HKCU", String::new(), Rule::BadKey),
        ("HKCU", format!("{PARENT}\\{APP}\0"), Rule::BadKey),
        ("HKLM", format!(r"{PARENT}\{APP}"), Rule::BadRegRoot),
        ("hkcu", format!(r"{PARENT}\{APP}"), Rule::BadRegRoot),
    ];
    for (root, key, want) in cases {
        assert_eq!(rule_of(r.check_key(root, &key)), want, "{root}\\{key}");
    }
}

#[test]
fn 不合規則的根_for_run_失敗() {
    let env = fake_env();
    let fail = |dir: &Path| {
        AllowedRoots::for_run(&env, dir, APP)
            .expect_err(&format!("{} 應該被擋", dir.display()))
            .rule
    };

    assert_eq!(fail(Path::new(r"C:\")), Rule::TooShallow);
    assert_eq!(fail(Path::new(r"D:\Foo")), Rule::TooShallow);
    assert!(matches!(fail(&env.programs_dir), Rule::ForbiddenRoot(_)));
    assert!(matches!(fail(Path::new(LOCAL)), Rule::ForbiddenRoot(_)));
    assert!(matches!(fail(&env.data_dir), Rule::ForbiddenRoot(_)));
    assert!(matches!(fail(&env.start_menu_dir), Rule::ForbiddenRoot(_)));
    assert!(matches!(
        fail(&env.start_menu_dir.join("Foo")),
        Rule::ForbiddenRoot(_)
    ));
    assert_eq!(fail(Path::new(r"C:\Users\x\..\x\Foo")), Rule::DotComponent);
    assert_eq!(fail(Path::new(r"\\server\share\a\b")), Rule::NotDrivePath);

    // 真的系統資料夾（從 Windows 拿，不寫死）
    let windows = known_folder(&FOLDERID_Windows).unwrap();
    assert!(matches!(
        fail(&windows),
        Rule::ForbiddenRoot(_) | Rule::TooShallow
    ));
    assert!(matches!(fail(&windows.join("Foo")), Rule::ForbiddenRoot(_)));
    assert!(matches!(
        fail(&windows.join("System32").join("Foo")),
        Rule::ForbiddenRoot(_)
    ));
    for id in [
        &FOLDERID_Profile,
        &FOLDERID_ProgramFiles,
        &FOLDERID_ProgramFilesX86,
        &FOLDERID_LocalAppData,
        &FOLDERID_UserProgramFiles,
    ] {
        let dir = known_folder(id).unwrap();
        assert!(
            matches!(fail(&dir), Rule::ForbiddenRoot(_) | Rule::TooShallow),
            "{}",
            dir.display()
        );
        if let Some(parent) = dir.parent().filter(|p| p.parent().is_some()) {
            assert!(
                matches!(fail(parent), Rule::ForbiddenRoot(_) | Rule::TooShallow),
                "{}",
                parent.display()
            );
        }
    }
    // Program Files 底下的子資料夾是可以的（之後「整台電腦」範圍會用到）
    let pf = known_folder(&FOLDERID_ProgramFiles).unwrap();
    AllowedRoots::for_run(&env, &pf.join("Foo"), APP).unwrap();

    // App ID 不能當機碼名稱
    for id in ["", ".", "..", r"a\b", "a/b", " a", "a\0"] {
        assert_eq!(
            AllowedRoots::for_run(&env, &install(), id)
                .unwrap_err()
                .rule,
            Rule::BadAppId,
            "{id:?}"
        );
    }

    // 捷徑資料夾本身也要檢查
    let mut bad = fake_env();
    bad.start_menu_dir = PathBuf::from(r"C:\Startmenu");
    assert_eq!(
        AllowedRoots::for_run(&bad, &install(), APP)
            .unwrap_err()
            .rule,
        Rule::TooShallow
    );
    bad.start_menu_dir = known_folder(&FOLDERID_Desktop).unwrap();
    assert!(matches!(
        AllowedRoots::for_run(&bad, &install(), APP)
            .unwrap_err()
            .rule,
        Rule::ForbiddenRoot(_)
    ));
}

/// 用 `mklink /J` 建 junction，只指向測試自己的暫存資料夾。
fn junction(link: &Path, target: &Path) {
    let out = Command::new("cmd")
        .arg("/C")
        .arg("mklink")
        .arg("/J")
        .arg(link)
        .arg(target)
        .output()
        .expect("執行 mklink 失敗");
    assert!(out.status.success(), "mklink 失敗：{out:?}");
}

#[test]
fn 重新導向點_擋() {
    let t = TestEnv::new();
    let dir = t.env.programs_dir.join("Foo");
    let outside = t.root.join("Outside");
    fs::create_dir_all(dir.join("bin")).unwrap();
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("victim.txt"), b"x").unwrap();
    junction(&dir.join("link"), &outside);

    let r = AllowedRoots::for_run(&t.env, &dir, APP).unwrap();
    r.check_path(&dir.join(r"bin\a.exe")).unwrap();
    assert_eq!(
        rule_of(r.check_path(&dir.join(r"link\victim.txt"))),
        Rule::ReparsePoint
    );
    assert_eq!(rule_of(r.check_path(&dir.join("link"))), Rule::ReparsePoint);
    // 不存在的檔案也一樣：上層是 junction 就擋
    assert_eq!(
        rule_of(r.check_path(&dir.join(r"link\nope\x.txt"))),
        Rule::ReparsePoint
    );
    assert!(outside.join("victim.txt").exists());

    // 安裝目錄本身是 junction
    let dir2 = t.env.programs_dir.join("Bar");
    junction(&dir2, &outside);
    let r2 = AllowedRoots::for_run(&t.env, &dir2, APP).unwrap();
    assert_eq!(
        rule_of(r2.check_path(&dir2.join("victim.txt"))),
        Rule::ReparsePoint
    );
    assert_eq!(rule_of(r2.check_is_install_dir(&dir2)), Rule::ReparsePoint);
    r.check_is_install_dir(&dir).unwrap();
    assert_eq!(rule_of(r.check_is_install_dir(&dir2)), Rule::OutsideRoots);
    assert_eq!(
        rule_of(r.check_is_install_dir(&dir.join("bin"))),
        Rule::OutsideRoots
    );
}

fn short_name(p: &Path) -> Option<PathBuf> {
    use windows::Win32::Storage::FileSystem::GetShortPathNameW;
    let mut w = wide(p);
    w.push(0);
    // SAFETY: w 以 0 結尾；緩衝區由 call_with_buf 配置。
    let s = call_with_buf(|buf| unsafe { GetShortPathNameW(PCWSTR(w.as_ptr()), buf) })?;
    let s = PathBuf::from(std::ffi::OsString::from_wide(&s));
    (s != p).then_some(s)
}

#[test]
fn 短檔名轉成長檔名再比() {
    let t = TestEnv::new();
    let dir = t.env.programs_dir.join("LongFolderName12345");
    let evil = t.env.programs_dir.join("LongFolderName12345Evil");
    fs::create_dir_all(dir.join("SubFolderWithLongName")).unwrap();
    fs::create_dir_all(&evil).unwrap();

    let (Some(short_dir), Some(short_evil)) = (short_name(&dir), short_name(&evil)) else {
        eprintln!("這個磁碟沒有開 8.3 短檔名，略過");
        return;
    };

    // 用短檔名給安裝目錄，結果一樣是長檔名
    let r = AllowedRoots::for_run(&t.env, &short_dir, APP).unwrap();
    assert_eq!(
        normalize(&r.install_dir()).unwrap(),
        normalize(&dir).unwrap()
    );
    r.check_path(&dir.join("a.exe")).unwrap();
    r.check_path(&short_dir.join("a.exe")).unwrap();
    if let Some(short_sub) = short_name(&dir.join("SubFolderWithLongName")) {
        r.check_path(&short_sub.join("a.exe")).unwrap();
    }
    // 另一個資料夾的短檔名：轉成長檔名後在根外面
    assert_eq!(
        rule_of(r.check_path(&short_evil.join("a.exe"))),
        Rule::OutsideRoots
    );
    assert_eq!(rule_of(r.check_path(&short_dir)), Rule::IsRoot);
}

#[test]
fn 長路徑也查得到重新導向點() {
    let t = TestEnv::new();
    let dir = t.env.programs_dir.join("Foo");
    let outside = t.root.join("Outside");
    // 超過 260 字元
    let mut deep = dir.clone();
    for i in 0..12 {
        deep.push(format!("level-{i:02}-abcdefghijklmnop"));
    }
    fs::create_dir_all(&deep).unwrap();
    fs::create_dir_all(&outside).unwrap();
    assert!(deep.as_os_str().len() > 260);
    let link = deep.join("link");
    // mklink 不吃長路徑，改用 \\?\ 前綴
    let mut long_link = std::ffi::OsString::from(r"\\?\");
    long_link.push(link.as_os_str());
    junction(Path::new(&long_link), &outside);

    let r = AllowedRoots::for_run(&t.env, &dir, APP).unwrap();
    r.check_path(&deep.join("a.exe")).unwrap();
    assert_eq!(
        rule_of(r.check_path(&link.join("a.exe"))),
        Rule::ReparsePoint
    );
}

#[test]
fn 解除安裝資料夾_只認直接底下的檔案() {
    let r = roots();
    let ud = format!(r"{LOCAL}\Data\Installer Cache\{APP}");
    assert_eq!(r.uninstall_dir(), PathBuf::from(&ud));
    assert_eq!(uninstall_dir(&fake_env(), APP), PathBuf::from(&ud));
    let file = |p: &str| Op::CreateFile {
        path: PathBuf::from(p),
        size: 0,
        crc32: 0,
    };

    // 直接底下的檔案可以（大小寫不同也一樣）。
    r.check_op(&file(&format!(r"{ud}\uninstall.exe")), RUN)
        .unwrap();
    r.check_op(
        &file(&format!(
            r"{LOCAL}\DATA\INSTALLER CACHE\{APP}\uninstall.exe"
        )),
        RUN,
    )
    .unwrap();
    r.check_in_uninstall_dir(Path::new(&format!(r"{ud}\uninstall-journal.jsonl")))
        .unwrap();
    r.check_is_uninstall_dir(Path::new(&ud)).unwrap();
    // 未完成標記是解除安裝資料夾直接底下的檔案，所以放行（ADR-0016）。
    r.check_op(&file(&format!(r"{ud}\pending.json")), RUN)
        .unwrap();

    let cases: &[(Op, Rule)] = &[
        // 子資料夾裡的檔案
        (file(&format!(r"{ud}\sub\a.exe")), Rule::OutsideRoots),
        // 解除安裝資料夾本身
        (file(&ud), Rule::IsRoot),
        // 上層、本程式自己的資料夾裡別的東西、別的程式的解除安裝資料夾
        (
            file(&format!(r"{LOCAL}\Data\Installer Cache\x.exe")),
            Rule::OutsideRoots,
        ),
        (
            file(&format!(
                r"{LOCAL}\Data\Installer Cache\other.app\uninstall.exe"
            )),
            Rule::OutsideRoots,
        ),
        // 資料夾一律不行
        (
            Op::CreateDir {
                path: PathBuf::from(format!(r"{ud}\sub")),
            },
            Rule::OutsideRoots,
        ),
        // 捷徑不行
        (
            Op::CreateShortcut {
                path: PathBuf::from(format!(r"{ud}\Foo.lnk")),
            },
            Rule::OutsideRoots,
        ),
    ];
    for (op, want) in cases {
        assert_eq!(&rule_of(r.check_op(op, RUN)), want, "{op:?}");
    }
    // 安裝目錄的檢查不放行解除安裝資料夾。
    assert_eq!(
        rule_of(r.check_in_install_dir(Path::new(&format!(r"{ud}\uninstall.exe")))),
        Rule::OutsideRoots
    );
    assert_eq!(
        rule_of(r.check_is_uninstall_dir(Path::new(&format!(r"{LOCAL}\Data\Installer Cache")))),
        Rule::OutsideRoots
    );
}

#[test]
fn 安裝目錄不能在本程式自己的資料夾裡() {
    let env = fake_env();
    for dir in [
        format!(r"{LOCAL}\Data\Installer Cache\{APP}"),
        format!(r"{LOCAL}\Data\Installer Cache\{APP}\Foo"),
        format!(r"{LOCAL}\Data\Installer Cache\Foo"),
        format!(r"{LOCAL}\Data\Installer Cache"),
        format!(r"{LOCAL}\Data"),
    ] {
        let err = AllowedRoots::for_run(&env, Path::new(&dir), APP).unwrap_err();
        assert!(matches!(err.rule, Rule::ForbiddenRoot(_)), "{dir}：{err:?}");
    }
}

#[test]
fn 解除安裝資料夾被換成_junction_擋() {
    let t = TestEnv::new();
    let ud = uninstall_dir(&t.env, APP);
    fs::create_dir_all(ud.parent().unwrap()).unwrap();
    let elsewhere = t.root.join("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    junction(&ud, &elsewhere);
    let r = AllowedRoots::for_run(&t.env, &t.env.programs_dir.join("Foo"), APP).unwrap();
    assert_eq!(rule_of(r.check_is_uninstall_dir(&ud)), Rule::ReparsePoint);
    assert_eq!(
        rule_of(r.check_in_uninstall_dir(&ud.join("uninstall.exe"))),
        Rule::ReparsePoint
    );
    fs::remove_dir(&ud).unwrap();

    // 上層（本程式自己的資料夾）是 junction 也一樣擋。
    let parent = ud.parent().unwrap().to_path_buf();
    fs::remove_dir(&parent).unwrap();
    junction(&parent, &elsewhere);
    assert_eq!(
        rule_of(r.check_in_uninstall_dir(&ud.join("uninstall.exe"))),
        Rule::ReparsePoint
    );
    fs::remove_dir(&parent).unwrap();
}

#[test]
fn 取代和移除檔案_備份只能在這一段自己的備份資料夾() {
    let r = roots();
    let foo = format!(r"{LOCAL}\Programs\Foo");
    let ud = format!(r"{LOCAL}\Data\Installer Cache\{APP}");
    let replace = |p: &str, b: &str| Op::ReplaceFile {
        path: PathBuf::from(p),
        backup: PathBuf::from(b),
        size: 0,
        crc32: 0,
    };
    let remove = |p: &str, b: &str| Op::RemoveFile {
        path: PathBuf::from(p),
        backup: PathBuf::from(b),
    };

    r.check_op(
        &replace(&format!(r"{foo}\a.exe"), &format!(r"{foo}\.dew-r1\1")),
        RUN,
    )
    .unwrap();
    r.check_op(
        &replace(&format!(r"{foo}\bin\a.exe"), &format!(r"{foo}\.DEW-R1\x\2")),
        RUN,
    )
    .unwrap();
    r.check_op(
        &remove(&format!(r"{foo}\old.dll"), &format!(r"{foo}\.dew-r1\3")),
        RUN,
    )
    .unwrap();
    // 解除安裝資料夾的檔案（uninstall.exe）可以取代，備份一樣放安裝目錄的備份資料夾
    r.check_op(
        &replace(
            &format!(r"{ud}\uninstall.exe"),
            &format!(r"{foo}\.dew-r1\4"),
        ),
        RUN,
    )
    .unwrap();

    let cases: &[(Op, Rule)] = &[
        // 備份資料夾本身、別段的備份資料夾、名字差一點的
        (
            replace(&format!(r"{foo}\a.exe"), &format!(r"{foo}\.dew-r1")),
            Rule::NotBackup,
        ),
        (
            replace(&format!(r"{foo}\a.exe"), &format!(r"{foo}\.dew-r2\1")),
            Rule::NotBackup,
        ),
        (
            replace(&format!(r"{foo}\a.exe"), &format!(r"{foo}\.dew-r10\1")),
            Rule::NotBackup,
        ),
        (
            replace(&format!(r"{foo}\a.exe"), &format!(r"{foo}\dew-r1\1")),
            Rule::NotBackup,
        ),
        // 安裝目錄底下但不在備份資料夾、不是第一層
        (
            replace(&format!(r"{foo}\a.exe"), &format!(r"{foo}\b.exe")),
            Rule::NotBackup,
        ),
        (
            replace(&format!(r"{foo}\a.exe"), &format!(r"{foo}\bin\.dew-r1\1")),
            Rule::NotBackup,
        ),
        // 安裝目錄外面
        (
            replace(
                &format!(r"{foo}\a.exe"),
                &format!(r"{LOCAL}\Programs\.dew-r1\1"),
            ),
            Rule::OutsideRoots,
        ),
        (
            replace(&format!(r"{foo}\a.exe"), &format!(r"{ud}\.dew-r1\1")),
            Rule::OutsideRoots,
        ),
        // 用 .. 繞出去
        (
            replace(&format!(r"{foo}\a.exe"), &format!(r"{foo}\.dew-r1\..\..\x")),
            Rule::DotComponent,
        ),
        // path 的規則：取代跟 create_file 一樣；移除只能在安裝目錄
        (
            replace(&format!(r"{LOCAL}\x.exe"), &format!(r"{foo}\.dew-r1\1")),
            Rule::OutsideRoots,
        ),
        (
            replace(&format!(r"{ud}\sub\x.exe"), &format!(r"{foo}\.dew-r1\1")),
            Rule::OutsideRoots,
        ),
        (
            remove(
                &format!(r"{ud}\uninstall.exe"),
                &format!(r"{foo}\.dew-r1\1"),
            ),
            Rule::OutsideRoots,
        ),
        (remove(&foo, &format!(r"{foo}\.dew-r1\1")), Rule::IsRoot),
    ];
    for (op, want) in cases {
        assert_eq!(&rule_of(r.check_op(op, RUN)), want, "{op:?}");
    }
    // 同一行換成別段來看就不行
    assert_eq!(
        rule_of(r.check_op(
            &remove(&format!(r"{foo}\old.dll"), &format!(r"{foo}\.dew-r1\3")),
            "r2"
        )),
        Rule::NotBackup
    );
}

// ---- 任務單 064：remove_file 可以搬移開始功能表的捷徑 ----

fn remove_op(p: &str, b: &str) -> Op {
    Op::RemoveFile {
        path: PathBuf::from(p),
        backup: PathBuf::from(b),
    }
}

#[test]
fn 允許的根_捷徑可以remove_file() {
    let r = roots();
    let start = format!(r"{LOCAL}\StartMenu\Programs");
    let foo = format!(r"{LOCAL}\Programs\Foo");
    r.check_op(
        &remove_op(&format!(r"{start}\a.lnk"), &format!(r"{foo}\.dew-r1\0")),
        RUN,
    )
    .unwrap();
}

#[test]
fn 允許的根_捷徑資料夾的子資料夾不能remove_file() {
    let r = roots();
    let start = format!(r"{LOCAL}\StartMenu\Programs");
    let foo = format!(r"{LOCAL}\Programs\Foo");
    let path = format!(r"{start}\sub\a.lnk");
    let want = r
        .check_in_install_dir(Path::new(&path))
        .expect_err("應該被擋")
        .rule;
    let got = rule_of(r.check_op(&remove_op(&path, &format!(r"{foo}\.dew-r1\0")), RUN));
    assert_eq!(got, want);
}

#[test]
fn 允許的根_捷徑資料夾的非lnk不能remove_file() {
    let r = roots();
    let start = format!(r"{LOCAL}\StartMenu\Programs");
    let foo = format!(r"{LOCAL}\Programs\Foo");
    assert!(
        r.check_op(
            &remove_op(&format!(r"{start}\a.txt"), &format!(r"{foo}\.dew-r1\0")),
            RUN
        )
        .is_err()
    );
}

#[test]
fn 允許的根_捷徑remove_file的備份不在暫存資料夾() {
    let r = roots();
    let start = format!(r"{LOCAL}\StartMenu\Programs");
    let foo = format!(r"{LOCAL}\Programs\Foo");
    // 備份在捷徑資料夾：不在安裝目錄底下，先被「根」的檢查擋下。
    let got = rule_of(r.check_op(
        &remove_op(&format!(r"{start}\a.lnk"), &format!(r"{start}\b.lnk")),
        RUN,
    ));
    assert_eq!(got, Rule::OutsideRoots);
    // 備份在安裝目錄底下、但不在這一段的暫存資料夾：NotBackup。
    let got = rule_of(r.check_op(
        &remove_op(&format!(r"{start}\a.lnk"), &format!(r"{foo}\b.lnk")),
        RUN,
    ));
    assert_eq!(got, Rule::NotBackup);
}

#[test]
fn 允許的根_check_shortcut與create_shortcut規則相同() {
    let r = roots();
    let start = format!(r"{LOCAL}\StartMenu\Programs");
    let paths = [
        format!(r"{start}\a.lnk"),
        format!(r"{start}\A.LNK"),
        format!(r"{start}\a.txt"),
        format!(r"{start}\sub\a.lnk"),
        format!(r"{LOCAL}\Programs\Foo\a.lnk"),
    ];
    for p in paths {
        let direct = r.check_shortcut(Path::new(&p));
        let via_op = r.check_op(
            &Op::CreateShortcut {
                path: PathBuf::from(&p),
            },
            RUN,
        );
        assert_eq!(direct.is_ok(), via_op.is_ok(), "{p}");
        assert_eq!(
            direct.err().map(|e| e.rule),
            via_op.err().map(|e| e.rule),
            "{p}"
        );
    }
}

#[test]
fn hkcu_的環境拒絕_hklm() {
    let r = roots();
    let key = format!(r"{PARENT}\{APP}");
    assert_eq!(rule_of(r.check_key("HKLM", &key)), Rule::BadRegRoot);
}

#[test]
fn hklm_的環境拒絕_hkcu() {
    let mut env = fake_env();
    env.reg_root = RegRoot::Hklm;
    let r = AllowedRoots::for_run(&env, &install(), APP).expect("for_run 應該成功");
    let key = format!(r"{PARENT}\{APP}");
    assert_eq!(rule_of(r.check_key("HKCU", &key)), Rule::BadRegRoot);
    r.check_key("HKLM", &key).unwrap();
}

#[test]
fn 整台電腦的測試環境建得出允許的根() {
    let t = TestEnv::new();
    let env = &t.env_all_users;
    let dir = env.programs_dir.join("TestApp");
    let r = AllowedRoots::for_run(env, &dir, APP).expect("for_run 應該成功");
    r.check_in_install_dir(&dir.join("a.exe")).unwrap();
    let own = format!(r"{}\{APP}", env.uninstall_key_parent);
    r.check_key("HKCU", &own).unwrap();
    let other = format!(r"{}\{APP}", t.env.uninstall_key_parent);
    assert_eq!(rule_of(r.check_key("HKCU", &other)), Rule::KeyOutsideRoots);
}

#[test]
fn 解除安裝資料夾_在本程式自己的資料夾直接底下() {
    let env = fake_env();
    assert_eq!(uninstall_dir(&env, APP), env.data_dir.join(APP));
}

// ---- 任務單 108：正式的整台電腦範圍可以使用所有人的程式集 ----
//
// 這些測試使用正式環境的路徑，只呼叫 `for_run` 和 `check_*`。這些函式只讀取，不會寫入。

fn machine_env() -> Env {
    Env::all_users().expect("取得系統資料夾失敗")
}

#[test]
fn 整台電腦的正式環境建得出允許的根() {
    let env = machine_env();
    let dir = env.programs_dir.join("DewTest-108");
    let r = AllowedRoots::for_run(&env, &dir, APP).unwrap_or_else(|e| panic!("{e}"));
    let start = &env.start_menu_dir;

    r.check_shortcut(&start.join("DewTest-108.lnk")).unwrap();
    assert_eq!(
        rule_of(r.check_shortcut(&start.join("DewTest-108").join("a.lnk"))),
        Rule::NotShortcut
    );
    assert_eq!(
        rule_of(r.check_shortcut(&start.join("DewTest-108.txt"))),
        Rule::NotShortcut
    );
    assert_eq!(rule_of(r.check_shortcut(start)), Rule::IsRoot);
    r.check_in_install_dir(&dir.join("a.exe")).unwrap();
    r.check_in_uninstall_dir(&uninstall_dir(&env, APP).join("uninstall.exe"))
        .unwrap();
    let key = format!(r"{}\{APP}", env.uninstall_key_parent);
    r.check_key("HKLM", &key).unwrap();
    assert_eq!(rule_of(r.check_key("HKCU", &key)), Rule::BadRegRoot);
}

#[test]
fn 只有正式的整台電腦範圍可以用所有人的程式集() {
    for (scope, reg_root) in [
        (Scope::AllUsers, RegRoot::Hkcu),
        (Scope::CurrentUser, RegRoot::Hklm),
        (Scope::CurrentUser, RegRoot::Hkcu),
    ] {
        let mut env = machine_env();
        env.scope = scope;
        env.reg_root = reg_root;
        let err = AllowedRoots::for_run(&env, &install(), APP).unwrap_err();
        assert_eq!(
            err.rule,
            Rule::ForbiddenRoot(COMMON_PROGRAMS),
            "{scope:?} {reg_root:?}"
        );
    }
}

#[test]
fn 整台電腦範圍的捷徑資料夾不能是其他系統資料夾() {
    for (id, shallow) in [
        (&FOLDERID_CommonStartMenu, false),
        (&FOLDERID_ProgramData, true),
        (&FOLDERID_Desktop, false),
        (&FOLDERID_ProgramFiles, true),
    ] {
        let mut env = machine_env();
        env.start_menu_dir = known_folder(id).unwrap();
        let err = AllowedRoots::for_run(&env, &install(), APP).unwrap_err();
        let ok = if shallow {
            err.rule == Rule::TooShallow
        } else {
            matches!(err.rule, Rule::ForbiddenRoot(_))
        };
        assert!(ok, "{}：{err:?}", env.start_menu_dir.display());
    }
}

#[test]
fn 整台電腦範圍的安裝目錄不能在所有人的程式集() {
    let env = machine_env();
    let start = env.start_menu_dir.clone();
    for dir in [
        start.clone(),
        start.join("Foo"),
        start.parent().unwrap().to_path_buf(),
    ] {
        let err = AllowedRoots::for_run(&env, &dir, APP).unwrap_err();
        assert!(
            matches!(err.rule, Rule::ForbiddenRoot(_)),
            "{}：{err:?}",
            dir.display()
        );
    }
}

fn path_ops(dir: &str) -> [Op; 2] {
    [
        Op::AddPathEntry {
            dir: PathBuf::from(dir),
            created_value: false,
        },
        Op::RemovePathEntry {
            dir: PathBuf::from(dir),
            index: 0,
        },
    ]
}

#[test]
fn path_項目_安裝目錄和子資料夾可以() {
    let r = roots();
    for s in [r"\Foo", r"\FOO\", r"\Foo\bin", r"\Foo\中文 資料夾\bin"] {
        for op in path_ops(&format!(r"{LOCAL}\Programs{s}")) {
            r.check_op(&op, RUN)
                .unwrap_or_else(|e| panic!("{op:?}：{e}"));
        }
    }
}

#[test]
fn path_項目_安裝目錄以外和不安全的文字都拒絕() {
    let r = roots();
    let cases = [
        (format!(r"{LOCAL}\Programs"), Rule::OutsideRoots),
        (format!(r"{LOCAL}\Programs\Foo2"), Rule::OutsideRoots),
        (
            r"D:\Users\x\AppData\Local\Programs\Foo".to_string(),
            Rule::OutsideRoots,
        ),
        (format!(r"{LOCAL}\Programs\Foo\..\Bar"), Rule::DotComponent),
        (format!(r"{LOCAL}\Programs\Foo\a;b"), Rule::BadChar),
        (format!(r"{LOCAL}\Programs\Foo\%TEMP%"), Rule::BadChar),
    ];
    for (dir, rule) in cases {
        for op in path_ops(&dir) {
            assert_eq!(rule_of(r.check_op(&op, RUN)), rule, "{dir}");
        }
    }
}

#[test]
fn path_項目的登錄表位置取自_env() {
    let env = fake_env();
    assert_eq!(
        roots().path_location(),
        (RegRoot::Hkcu, env.path_key.as_str())
    );
}

#[test]
fn 雲端檔案的重新導向點種類() {
    for tag in [0x9000_001A, 0x9000_101A, 0x9000_F01A] {
        assert!(is_cloud_tag(tag), "{tag:#x}");
    }
    for tag in [0xA000_0003, 0xA000_000C, 0] {
        assert!(!is_cloud_tag(tag), "{tag:#x}");
    }
}

#[test]
fn 不能使用的桌面_for_run_成功而且沒有路徑() {
    let windows = known_folder(&FOLDERID_Windows).unwrap();
    let base = fake_env();
    let cases = [
        None,
        Some(PathBuf::from(r"\\server\share\Desktop")),
        Some(PathBuf::from(r"C:\")),
        Some(windows.clone()),
        Some(windows.join("Desktop")),
        Some(install()),
        Some(install().join("Desktop")),
        Some(base.start_menu_dir.clone()),
        Some(base.start_menu_dir.join("Desktop")),
        Some(base.data_dir.clone()),
        Some(base.data_dir.join("Desktop")),
    ];
    for desktop in cases {
        let mut env = fake_env();
        env.desktop_dir = desktop.clone();
        let r = AllowedRoots::for_run(&env, &install(), APP).unwrap();
        assert_eq!(r.desktop_shortcut_path("a.lnk"), Ok(None), "{desktop:?}");
        // 沒有桌面時，日誌裡的桌面項目仍然放行。
        r.check_op(
            &Op::CreateDesktopShortcut {
                name: "a.lnk".into(),
                target: install().join("a.exe"),
            },
            RUN,
        )
        .unwrap();
    }
}

#[test]
fn 桌面捷徑的項目和路徑() {
    let r = roots();
    let desktop = fake_env().desktop_dir.unwrap();
    assert_eq!(
        r.desktop_shortcut_path("a.lnk"),
        Ok(Some(desktop.join("a.lnk")))
    );
    for name in [r"..\a.lnk", r"sub\a.lnk", "a.exe", ""] {
        assert_eq!(
            r.desktop_shortcut_path(name).unwrap_err().rule,
            Rule::NotShortcut,
            "{name:?}"
        );
    }

    let ops = |name: &str, target: PathBuf| {
        [
            Op::CreateDesktopShortcut {
                name: name.into(),
                target: target.clone(),
            },
            Op::RemoveDesktopShortcut {
                name: name.into(),
                target,
            },
        ]
    };
    for op in ops("a.lnk", install().join(r"bin\a.exe")) {
        r.check_op(&op, RUN).unwrap();
    }
    for (name, target, rule) in [
        (r"..\a.lnk", install().join("a.exe"), Rule::NotShortcut),
        ("a.lnk", install(), Rule::IsRoot),
        ("a.lnk", desktop.join("a.exe"), Rule::OutsideRoots),
        (
            "a.lnk",
            PathBuf::from(format!(r"{LOCAL}\Programs\Foobar\a.exe")),
            Rule::OutsideRoots,
        ),
        ("a.lnk", install().join(r"..\a.exe"), Rule::DotComponent),
    ] {
        for op in ops(name, target.clone()) {
            assert_eq!(rule_of(r.check_op(&op, RUN)), rule, "{name} {target:?}");
        }
    }

    // 其他項目的規則不能因此允許桌面。
    let on_desktop = desktop.join("a.lnk");
    assert_eq!(rule_of(r.check_path(&on_desktop)), Rule::OutsideRoots);
    let file = Op::CreateFile {
        path: on_desktop.clone(),
        size: 0,
        crc32: 0,
    };
    assert_eq!(rule_of(r.check_op(&file, RUN)), Rule::OutsideRoots);
    let shortcut = Op::CreateShortcut { path: on_desktop };
    assert_eq!(rule_of(r.check_op(&shortcut, RUN)), Rule::OutsideRoots);
}

// ---- 任務單 154：解除安裝資料夾裡的備份位置 ----

#[test]
fn 備份檔名() {
    assert_eq!(side_backup_name("r1", 0), ".dew-r1-0");
    assert_eq!(side_backup_name("r1", 12), ".dew-r1-12");
}

#[test]
fn 解除安裝資料夾裡的備份_可以使用的原本路徑和名稱() {
    let r = roots();
    let foo = format!(r"{LOCAL}\Programs\Foo");
    let ud = format!(r"{LOCAL}\Data\Installer Cache\{APP}");
    let start = format!(r"{LOCAL}\StartMenu\Programs");
    let check = |path: &str, backup: &str| {
        r.check_backup(Path::new(backup), Path::new(path), RUN)
            .map_err(|e| e.rule)
    };
    let exe = format!(r"{ud}\uninstall.exe");
    let lnk = format!(r"{start}\a.lnk");
    let side = format!(r"{ud}\.dew-r1-0");

    // path 在解除安裝資料夾，或捷徑資料夾直接一層的 .lnk：兩種位置都可以。
    for path in [&exe, &format!(r"{ud}\icon.png"), &lnk] {
        assert_eq!(check(path, &format!(r"{foo}\.dew-r1\0")), Ok(()), "{path}");
        assert_eq!(check(path, &side), Ok(()), "{path}");
    }
    assert_eq!(
        check(&exe, &format!(r"{ud}\.DEW-R1-12345678901234567890")),
        Ok(())
    );
    let replace = Op::ReplaceFile {
        path: PathBuf::from(&exe),
        backup: PathBuf::from(&side),
        size: 0,
        crc32: 0,
    };
    r.check_op(&replace, RUN).unwrap();
    r.check_op(&remove_op(&lnk, &side), RUN).unwrap();
    // run 必須是這個項目所在的段。
    assert_eq!(rule_of(r.check_op(&replace, "r2")), Rule::NotBackup);

    // path 在安裝目錄：只有備份暫存資料夾。
    let a = format!(r"{foo}\a.exe");
    assert_eq!(check(&a, &format!(r"{foo}\.dew-r1\0")), Ok(()));
    assert_eq!(check(&a, &side), Err(Rule::NotBackup));
    assert_eq!(
        rule_of(r.check_op(&remove_op(&a, &side), RUN)),
        Rule::NotBackup
    );

    // 名稱不對。
    for name in [
        ".dew-r2-0",
        ".dew-r10-0",
        ".dew-r1-",
        ".dew-r1",
        ".dew-r1-a",
        ".dew-r1-1a",
        ".dew-r1-123456789012345678901",
        "dew-r1-0",
        "uninstall.exe",
        "journal.jsonl",
    ] {
        assert_eq!(
            check(&exe, &format!(r"{ud}\{name}")),
            Err(Rule::NotBackup),
            "{name}"
        );
    }
    // `\` 使備份落在下一層。
    for backup in [r"\.dew-r1-\0", r"\.dew-r1-0\1", r"\sub\.dew-r1-0"] {
        assert_eq!(
            check(&exe, &format!("{ud}{backup}")),
            Err(Rule::OutsideRoots),
            "{backup}"
        );
    }

    // 不能當 path 的東西。
    for path in [
        format!(r"{ud}\{}", journal::FILE_NAME),
        format!(r"{ud}\{}", journal::FILE_NAME.to_uppercase()),
        format!(r"{ud}\{}", pending::FILE_NAME),
        format!(r"{ud}\.dew-r1-0"),
        format!(r"{ud}\.DEW-r1-1"),
        format!(r"{ud}\sub\a"),
        format!(r"{start}\a.txt"),
        format!(r"{start}\sub\a.lnk"),
        format!(r"{start}\.dew-r1-0.lnk"),
        format!(r"{LOCAL}\a.exe"),
    ] {
        assert_eq!(check(&path, &side), Err(Rule::NotBackup), "{path}");
    }
}

#[test]
fn 解除安裝資料夾裡的備份_重新導向點擋下來() {
    let t = TestEnv::new();
    let dir = t.env.programs_dir.join("Foo");
    let ud = uninstall_dir(&t.env, APP);
    let outside = t.root.join("outside");
    fs::create_dir_all(ud.parent().unwrap()).unwrap();
    fs::create_dir_all(&outside).unwrap();
    junction(&ud, &outside);
    let r = AllowedRoots::for_run(&t.env, &dir, APP).unwrap();
    assert_eq!(
        rule_of(r.check_backup(&ud.join(".dew-r1-0"), &ud.join("uninstall.exe"), RUN)),
        Rule::ReparsePoint
    );
    fs::remove_dir(&ud).unwrap();
}

// ---- 檔案關聯（ADR-0022） ----

fn file_type_ops(ext: &str, exe: PathBuf) -> Vec<Op> {
    vec![
        Op::AddFileType {
            ext: ext.into(),
            name: "n".into(),
            exe: exe.clone(),
            created_ext: true,
            created_list: true,
        },
        Op::RemoveFileType {
            ext: ext.into(),
            name: "n".into(),
            exe: exe.clone(),
            listed: true,
        },
        Op::AddSupportedType {
            ext: ext.into(),
            exe: exe.clone(),
        },
        Op::RemoveSupportedType {
            ext: ext.into(),
            exe,
        },
    ]
}

#[test]
fn 檔案關聯項目_安裝資料夾裡的主程式放行() {
    let r = roots();
    let exe = install().join("bin").join("a.exe");
    let mut ops = file_type_ops("foo", exe.clone());
    ops.push(Op::AddAppCommand { exe: exe.clone() });
    ops.push(Op::RemoveAppCommand { exe });
    for op in ops {
        r.check_op(&op, RUN).unwrap_or_else(|e| panic!("{e}"));
    }
}

#[test]
fn 檔案關聯項目_主程式在外面或是安裝資料夾本身時拒絕() {
    let r = roots();
    for (exe, rule) in [
        (
            PathBuf::from(format!(r"{LOCAL}\Programs\Other\a.exe")),
            Rule::OutsideRoots,
        ),
        (install(), Rule::IsRoot),
        (install().join("100%.exe"), Rule::BadChar),
        (install().join("a.dll"), Rule::BadChar),
    ] {
        let mut ops = file_type_ops("foo", exe.clone());
        ops.push(Op::AddAppCommand { exe: exe.clone() });
        ops.push(Op::RemoveAppCommand { exe });
        for op in ops {
            assert_eq!(rule_of(r.check_op(&op, RUN)), rule, "{op:?}");
        }
    }
}

#[test]
fn 檔案關聯項目_不正確的副檔名拒絕() {
    let r = roots();
    for ext in ["exe", r"a\b", "", "FOO", ".foo"] {
        for op in file_type_ops(ext, install().join("a.exe")) {
            assert_eq!(rule_of(r.check_op(&op, RUN)), Rule::BadExt, "{op:?}");
        }
    }
}

#[test]
fn 檔案關聯的位置和_prog_id_只取自環境() {
    let r = roots();
    let (root, key) = r.classes_location();
    assert_eq!(root, RegRoot::Hkcu);
    assert_eq!(key, fake_env().classes_key);
    assert_eq!(r.prog_id("foo"), "Dew.com.example.foo.foo");
}
