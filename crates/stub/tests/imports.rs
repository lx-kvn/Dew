//! 空殼執行檔的匯入表：防 DLL 劫持的最後一道檢查（任務單 028）。
//!
//! 直接匯入的 DLL 在 `main` 之前就載入，那時 `SetDefaultDllDirectories` 還沒跑。
//! 它們自己有 `/DEPENDENTLOADFLAG` 保護，但它們**再往下**載的 DLL 沒有，
//! 會先找 exe 旁邊（任務單 022 抓到 `rstrtmgr.dll` → `ncrypt.dll` → `ntasn1.dll` 被劫持）。
//!
//! 所以直接匯入只准下面這張清單：每一個都用實驗 03 的假 DLL 實測過沒被劫持。
//! 要加新的，先把假 DLL 放在新的空殼旁邊跑一次，沒中招再加進來；
//! 中招的話改成延遲載入（`build.rs` 的 `/DELAYLOAD`）。

use std::fs;

/// 用實驗 03 的 62 個假 DLL 實測過（2026-12-13，任務單 022、028）。
const ALLOWED_DIRECT: &[&str] = &[
    "advapi32.dll",
    "bcrypt.dll",
    "bcryptprimitives.dll",
    "combase.dll",
    "d2d1.dll",
    "dwmapi.dll",
    "dwrite.dll",
    // Windows 的 KnownDLLs，一律從 System32 載入。
    "imm32.dll",
    "kernel32.dll",
    "ntdll.dll",
    "ole32.dll",
    "oleaut32.dll",
    "shell32.dll",
    "user32.dll",
    "vcruntime140.dll",
];

/// 一定要延遲載入的：直接匯入會被劫持。
const MUST_DELAY: &[&str] = &["rstrtmgr.dll"];

fn u16at(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes(b[o..o + 2].try_into().unwrap())
}
fn u32at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}

/// 回傳（直接匯入, 延遲載入），名稱都轉小寫。只認 64 位元（PE32+）。
fn imports(b: &[u8]) -> (Vec<String>, Vec<String>) {
    let pe = u32at(b, 0x3c) as usize;
    assert_eq!(&b[pe..pe + 4], b"PE\0\0", "不是 PE 檔");
    let nsec = u16at(b, pe + 6) as usize;
    let opt = pe + 24;
    assert_eq!(u16at(b, opt), 0x20b, "不是 64 位元執行檔");
    let dd = opt + 112;
    let sec0 = opt + u16at(b, pe + 20) as usize;
    let secs: Vec<(u32, u32, u32)> = (0..nsec)
        .map(|i| {
            let s = sec0 + i * 40;
            (u32at(b, s + 12), u32at(b, s + 8), u32at(b, s + 20))
        })
        .collect();
    let off = |rva: u32| -> usize {
        let (va, _, raw) = secs
            .iter()
            .find(|(va, size, _)| rva >= *va && rva < va + size)
            .expect("位址不在任何區段裡");
        (rva - va + raw) as usize
    };
    let name = |rva: u32| -> String {
        let o = off(rva);
        let end = b[o..].iter().position(|&c| c == 0).unwrap();
        String::from_utf8_lossy(&b[o..o + end]).to_lowercase()
    };
    // 每筆描述的大小、名稱欄的位置。
    let list = |dir: usize, size: usize, name_at: usize| -> Vec<String> {
        let rva = u32at(b, dd + dir * 8);
        let mut out = Vec::new();
        if rva == 0 {
            return out;
        }
        let mut o = off(rva);
        loop {
            let n = u32at(b, o + name_at);
            if n == 0 {
                return out;
            }
            out.push(name(n));
            o += size;
        }
    };
    (list(1, 20, 12), list(13, 32, 4))
}

#[test]
fn 空殼只直接匯入測過的_dll_rstrtmgr_延遲載入() {
    let b = fs::read(env!("CARGO_BIN_EXE_stub")).unwrap();
    let (direct, delay) = imports(&b);
    // `api-ms-win-*` 是系統的轉址名稱，由載入器直接對到系統 DLL，不會去資料夾找檔案。
    let unknown: Vec<&String> = direct
        .iter()
        .filter(|d| !d.starts_with("api-ms-win-") && !ALLOWED_DIRECT.contains(&d.as_str()))
        .collect();
    assert!(
        unknown.is_empty(),
        "多了沒測過的直接匯入：{unknown:?}。先用實驗 03 的假 DLL 測，見本檔開頭"
    );
    for m in MUST_DELAY {
        assert!(!direct.iter().any(|d| d == m), "{m} 不能直接匯入");
        assert!(
            delay.iter().any(|d| d == m),
            "{m} 要延遲載入，現在是：{delay:?}"
        );
    }
}
