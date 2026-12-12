use std::fs;

use super::*;
use crate::env::testing::{TestEnv, fake_exe, manifest_for, write_installer};

fn install_exe(path: &Path) {
    let files: [(&str, &[u8]); 1] = [("app.exe", b"exe")];
    let m = manifest_for(&files);
    write_installer(path, &fake_exe(), &m, &[b"exe"], payload::Codec::None);
}

#[test]
fn 有負載是安裝() {
    let t = TestEnv::new();
    let exe = t.root.join("setup.exe");
    install_exe(&exe);
    assert_eq!(detect(&exe).unwrap(), Role::Install);
}

#[test]
fn 空殼加旁邊有日誌是解除安裝() {
    let t = TestEnv::new();
    let exe = t.root.join("uninstall.exe");
    fs::write(&exe, fake_exe()).unwrap();
    fs::write(t.root.join(journal::FILE_NAME), b"").unwrap();
    match detect(&exe).unwrap() {
        Role::Uninstall { journal: j } => {
            assert_eq!(j, t.root.join(journal::FILE_NAME));
            assert!(j.is_absolute());
        }
        r => panic!("身分不對：{r:?}"),
    }
}

#[test]
fn 空殼旁邊沒日誌是錯誤() {
    let t = TestEnv::new();
    let exe = t.root.join("uninstall.exe");
    fs::write(&exe, fake_exe()).unwrap();
    let e = detect(&exe).unwrap_err();
    assert!(matches!(e, RoleError::Unknown), "{e}");
    assert!(!e.to_string().is_empty());
}

#[test]
fn 旁邊的日誌是資料夾是錯誤() {
    let t = TestEnv::new();
    let exe = t.root.join("uninstall.exe");
    fs::write(&exe, fake_exe()).unwrap();
    fs::create_dir(t.root.join(journal::FILE_NAME)).unwrap();
    assert!(matches!(detect(&exe), Err(RoleError::Unknown)));
}

#[test]
fn 有負載旁邊也有日誌還是安裝() {
    let t = TestEnv::new();
    let exe = t.root.join("setup.exe");
    install_exe(&exe);
    fs::write(t.root.join(journal::FILE_NAME), b"").unwrap();
    assert_eq!(detect(&exe).unwrap(), Role::Install);
}

#[test]
fn 負載標記在但內容壞掉是錯誤_不是解除安裝() {
    let t = TestEnv::new();
    fs::write(t.root.join(journal::FILE_NAME), b"").unwrap();

    // 空殼後面接亂資料：標記不對。
    let exe = t.root.join("a.exe");
    let mut bytes = fake_exe();
    bytes.extend_from_slice(&[0xAB; 64]);
    fs::write(&exe, bytes).unwrap();
    assert!(matches!(detect(&exe), Err(RoleError::Payload(_))));

    // 完整安裝檔被截掉一段：旁邊有日誌也不能變成解除安裝。
    let exe = t.root.join("b.exe");
    install_exe(&exe);
    let full = fs::read(&exe).unwrap();
    fs::write(&exe, &full[..full.len() - 8]).unwrap();
    let r = detect(&exe);
    assert!(matches!(r, Err(RoleError::Payload(_))), "{r:?}");
}
