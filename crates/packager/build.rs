//! 把 `assets/dew.ico` 和版本資訊放進 `Dew.exe` 的資源。
//!
//! MSVC 的 `link.exe` 直接吃 `.res` 檔，格式很簡單，所以自己寫，不用多一個相依套件，
//! 也不用找 `rc.exe`。換圖示只要換掉 `dew.ico`。

use std::env::{self, VarError};
use std::fs;
use std::path::PathBuf;

const KEYS_VAR: &str = "DEW_UPDATE_TEST_KEYS";
const PORT_VAR: &str = "DEW_UPDATE_TEST_PORT";
const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const RT_VERSION: u16 = 16;

fn main() {
    println!("cargo:rerun-if-changed=assets/dew.ico");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=CARGO_PKG_VERSION");
    println!("cargo:rerun-if-env-changed={KEYS_VAR}");
    println!("cargo:rerun-if-env-changed={PORT_VAR}");
    println!("cargo:rustc-check-cfg=cfg(update_test)");

    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("沒有 OUT_DIR"));
    let test_path = match env::var(KEYS_VAR) {
        Ok(v) => v,
        Err(VarError::NotPresent) => String::new(),
        Err(e) => panic!("無法讀取環境變數 {KEYS_VAR}：{e}"),
    };
    let test_port = match env::var(PORT_VAR) {
        Ok(v) => v,
        Err(VarError::NotPresent) => String::new(),
        Err(e) => panic!("無法讀取環境變數 {PORT_VAR}：{e}"),
    };
    match (test_path.is_empty(), test_port.is_empty()) {
        (true, false) => panic!("設定了 {PORT_VAR}，但是缺少 {KEYS_VAR}"),
        (false, true) => panic!("設定了 {KEYS_VAR}，但是缺少 {PORT_VAR}"),
        _ => {}
    }
    let keys_path = if test_path.is_empty() {
        println!("cargo:rerun-if-changed=update-keys.txt");
        "update-keys.txt".to_string()
    } else {
        if test_port.is_empty() || !test_port.bytes().all(|b| b.is_ascii_digit()) {
            panic!("{PORT_VAR} 要是 1 到 65535 的十進位整數：{test_port:?}");
        }
        let port: u16 = test_port
            .parse()
            .unwrap_or_else(|_| panic!("{PORT_VAR} 要是 1 到 65535 的十進位整數：{test_port:?}"));
        if port == 0 {
            panic!("{PORT_VAR} 要是 1 到 65535 的十進位整數：{test_port:?}");
        }
        println!("cargo:rerun-if-changed={test_path}");
        println!("cargo:rustc-cfg=update_test");
        println!("cargo:rustc-env=DEW_UPDATE_TEST_PORT_VALUE={port}");
        test_path
    };
    let keys = fs::read(&keys_path).unwrap_or_else(|e| panic!("讀不到公鑰清單 {keys_path}：{e}"));
    fs::write(out_dir.join("update-keys.txt"), keys)
        .unwrap_or_else(|e| panic!("寫不出 update-keys.txt：{e}"));

    if env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    // 匯入表中的 DLL 只從 System32 載入。這個旗標只有 MSVC 連結器認得。
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    // WinHTTP 會再載入其他系統 DLL，所以要等到 main 限制載入位置之後才載入。
    println!("cargo:rustc-link-arg-bins=/DELAYLOAD:winhttp.dll");
    // 驗證更新的 CNG 也一樣要延後載入，等 main 限制載入位置之後才載入。
    println!("cargo:rustc-link-arg-bins=/DELAYLOAD:bcrypt.dll");
    println!("cargo:rustc-link-arg-bins=delayimp.lib");
    let ico = fs::read("assets/dew.ico").expect("讀不到 assets/dew.ico");
    let out = out_dir.join("dew.res");
    let version = env::var("CARGO_PKG_VERSION").expect("沒有 CARGO_PKG_VERSION");
    let mut data = res(&ico);
    entry(&mut data, RT_VERSION, 1, &version_info(&version));
    fs::write(&out, data).expect("寫不出 dew.res");
    println!("cargo:rustc-link-arg-bins={}", out.display());
}

/// `.ico` → `.res`：每張圖一個 `RT_ICON`，再加一個指到它們的 `RT_GROUP_ICON` 1。
fn res(ico: &[u8]) -> Vec<u8> {
    let u16at = |i: usize| u16::from_le_bytes([ico[i], ico[i + 1]]);
    let u32at = |i: usize| u32::from(u16at(i)) | (u32::from(u16at(i + 2)) << 16);
    let count = u16at(4);

    let mut out = Vec::new();
    // 32 bit 的 .res 開頭固定是一筆空資料
    entry(&mut out, 0, 0, &[]);
    let mut group = ico[..6].to_vec();
    for n in 0..count {
        let at = 6 + usize::from(n) * 16;
        let (len, offset) = (u32at(at + 8) as usize, u32at(at + 12) as usize);
        entry(&mut out, RT_ICON, n + 1, &ico[offset..offset + len]);
        // GRPICONDIRENTRY 跟 ICONDIRENTRY 前 12 bytes 一樣，最後的位移換成資源編號
        group.extend_from_slice(&ico[at..at + 12]);
        group.extend((n + 1).to_le_bytes());
    }
    entry(&mut out, RT_GROUP_ICON, 1, &group);
    out
}

fn entry(out: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(32u32.to_le_bytes()); // 檔頭長度
    for v in [0xFFFF, kind, 0xFFFF, id] {
        out.extend(v.to_le_bytes());
    }
    out.extend(0u32.to_le_bytes()); // DataVersion
    out.extend(0x1030u16.to_le_bytes()); // MemoryFlags
    out.extend(0u16.to_le_bytes()); // 語言中立
    out.extend([0u8; 8]); // Version、Characteristics
    out.extend(data);
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
}

/// `RT_VERSION` 的內容。版面和 `crates/builder/src/res.rs` 相同，兩個建置腳本和程式庫不共用程式碼。
fn version_info(version: &str) -> Vec<u8> {
    // 數字版本只取主版本、次版本和修訂號，第四段固定是 0。
    let core = version.split(['-', '+']).next().unwrap_or_default();
    let mut n = core
        .split('.')
        .map(|x| x.parse::<u16>().expect("版本號的每一段要是 0 到 65535"));
    let mut next = || u32::from(n.next().expect("版本號要有三段"));
    let ms = (next() << 16) | next();
    let ls = next() << 16;
    // VS_FIXEDFILEINFO 依序是簽名、結構版本、檔案版本、產品版本、旗標遮罩、旗標、
    // VOS_NT_WINDOWS32、VFT_APP，其餘是 0。
    let fixed: Vec<u8> = [
        0xFEEF04BDu32,
        0x0001_0000,
        ms,
        ls,
        ms,
        ls,
        0x3F,
        0,
        0x0004_0004,
        1,
        0,
        0,
        0,
    ]
    .iter()
    .flat_map(|x| x.to_le_bytes())
    .collect();

    let strings = [
        string("FileDescription", "Dew"),
        string("FileVersion", version),
        string("LegalCopyright", "Copyright (c) 2026 lx-kvn"),
        string("OriginalFilename", "Dew.exe"),
        string("ProductName", "Dew"),
        string("ProductVersion", version),
    ];
    // 000004B0 代表語言中立和 Unicode。
    let table = block("000004B0", &[], 0, true, &strings);
    let sfi = block("StringFileInfo", &[], 0, true, &[table]);
    let translation: Vec<u8> = [0u16, 0x04B0]
        .iter()
        .flat_map(|x| x.to_le_bytes())
        .collect();
    let var = block("Translation", &translation, 4, false, &[]);
    let vfi = block("VarFileInfo", &[], 0, true, &[var]);
    block(
        "VS_VERSION_INFO",
        &fixed,
        fixed.len() as u16,
        false,
        &[sfi, vfi],
    )
}

/// 版本資訊裡的一個區塊，依序是長度、值的長度、型別、名稱、值和子區塊。
fn block(key: &str, value: &[u8], value_len: u16, text: bool, children: &[Vec<u8>]) -> Vec<u8> {
    let mut v = vec![0u8; 6];
    v.extend(utf16z(key));
    pad4(&mut v);
    v.extend(value);
    for c in children {
        pad4(&mut v);
        v.extend(c);
    }
    let len = v.len() as u16;
    v[0..2].copy_from_slice(&len.to_le_bytes());
    v[2..4].copy_from_slice(&value_len.to_le_bytes());
    v[4..6].copy_from_slice(&u16::from(text).to_le_bytes());
    v
}

/// 一個字串區塊。值的長度以 UTF-16 字元計算，包含結尾的 0。
fn string(key: &str, value: &str) -> Vec<u8> {
    let w = utf16z(value);
    block(key, &w, (w.len() / 2) as u16, true, &[])
}

fn utf16z(s: &str) -> Vec<u8> {
    s.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}

fn pad4(v: &mut Vec<u8>) {
    while !v.len().is_multiple_of(4) {
        v.push(0);
    }
}
