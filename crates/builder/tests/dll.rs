//! `dew-builder.exe` 帶著防 DLL 劫持的連結參數（任務單 165）。

use std::fs;

fn u16at(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes(b[o..o + 2].try_into().unwrap())
}

fn u32at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}

/// 讀出 64 位元執行檔的 `DependentLoadFlags`。
fn dependent_load_flags(b: &[u8]) -> u16 {
    let pe = u32at(b, 0x3c) as usize;
    assert_eq!(&b[pe..pe + 4], b"PE\0\0", "不是 PE 檔");
    let nsec = u16at(b, pe + 6) as usize;
    let opt = pe + 24;
    assert_eq!(u16at(b, opt), 0x20b, "不是 64 位元執行檔");
    let dd = opt + 112;
    let rva = u32at(b, dd + 10 * 8);
    assert_ne!(rva, 0, "沒有載入設定目錄");
    let sec0 = opt + u16at(b, pe + 20) as usize;
    let (va, _, raw) = (0..nsec)
        .map(|i| {
            let s = sec0 + i * 40;
            (u32at(b, s + 12), u32at(b, s + 8), u32at(b, s + 20))
        })
        .find(|&(va, size, _)| rva >= va && rva < va + size)
        .expect("載入設定目錄不在任何區段裡");
    let offset = (rva - va + raw) as usize;
    u16at(b, offset + 78)
}

#[test]
fn 執行檔的_dll_只從_system32_載入() {
    let b = fs::read(env!("CARGO_BIN_EXE_dew-builder")).unwrap();
    assert_eq!(dependent_load_flags(&b), 0x800);
}
