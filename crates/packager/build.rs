//! 把 `assets/dew.ico` 放進 `Dew.exe` 的資源。
//!
//! MSVC 的 `link.exe` 直接吃 `.res` 檔，格式很簡單，所以自己寫，不用多一個相依套件，
//! 也不用找 `rc.exe`。換圖示只要換掉 `dew.ico`。

use std::path::PathBuf;

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;

fn main() {
    println!("cargo:rerun-if-changed=assets/dew.ico");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    let ico = std::fs::read("assets/dew.ico").expect("讀不到 assets/dew.ico");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("沒有 OUT_DIR")).join("dew.res");
    std::fs::write(&out, res(&ico)).expect("寫不出 dew.res");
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
