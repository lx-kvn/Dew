//! 只對 stub 的執行檔加連結參數，防 DLL 劫持，並把授權文字放進資源（任務單 142）。
//!
//! - `/DEPENDENTLOADFLAG:0x800`（`LOAD_LIBRARY_SEARCH_SYSTEM32`）寫進 exe 檔頭，
//!   讓匯入表裡的 DLL 在 `main` 之前（系統載入階段）也只從 System32 找，
//!   不會先去 exe 所在的資料夾（例如「下載」）找。Windows 10 1607 以後才認，舊系統會直接忽略。
//!   **它只管 exe 自己的匯入**：系統 DLL 再往下載的東西照預設順序找，第一個就是 exe 旁邊。
//! - 所以依賴裡有不受保護 DLL 的系統 DLL 要改成延遲載入（`/DELAYLOAD`），第一次呼叫才載。
//!   那時 `main` 已經跑過 `SetDefaultDllDirectories`，它和它的依賴都只從 System32 找。
//!   - `rstrtmgr.dll`（任務單 024 的正在使用檢查）：依賴 `ncrypt.dll`，
//!     `ncrypt.dll` 再載 `ntasn1.dll`，兩個都不在 KnownDLLs（任務單 022 實測被劫持、028 修）。
//!
//! 新增直接匯入時 `tests/imports.rs` 會擋下來，要先用實驗 03 的假 DLL 測過才能加進允許清單。

use std::path::PathBuf;

const RT_RCDATA: u16 = 10;
const LICENSE: &str = "../../LICENSE";
const THIRD_PARTY: &str = "../../THIRD-PARTY-LICENSES.txt";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={LICENSE}");
    println!("cargo:rerun-if-changed={THIRD_PARTY}");
    let license = read(LICENSE);
    let third_party = read(THIRD_PARTY);

    // 這些旗標和 `.res` 檔只有 MSVC 連結器（link.exe）認得。
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
        println!("cargo:rustc-link-arg-bins=/DELAYLOAD:rstrtmgr.dll");
        println!("cargo:rustc-link-arg-bins=delayimp.lib");

        // 兩份文字之間固定空一行。
        let text = format!("{}\n\n{third_party}", license.trim_end_matches('\n'));
        let out =
            PathBuf::from(std::env::var_os("OUT_DIR").expect("沒有 OUT_DIR")).join("licenses.res");
        let mut res = Vec::new();
        // 32 位元的 .res 開頭固定是一筆空資料。
        entry(&mut res, 0, 0, &[]);
        entry(&mut res, RT_RCDATA, 1, text.as_bytes());
        std::fs::write(&out, res).expect("寫不出 licenses.res");
        println!("cargo:rustc-link-arg-bins={}", out.display());
    }
}

/// 讀取文字檔，換行一律換成 LF。讀不到時編譯失敗。
fn read(path: &str) -> String {
    std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("讀不到 {path}：{e}"))
        .replace("\r\n", "\n")
}

/// 在 `.res` 的結尾加上一筆資源。型別和編號都是整數。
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
