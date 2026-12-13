//! 只對 stub 的執行檔加連結參數，防 DLL 劫持。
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

fn main() {
    // 這些旗標只有 MSVC 連結器（link.exe）認得。
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
        println!("cargo:rustc-link-arg-bins=/DELAYLOAD:rstrtmgr.dll");
        println!("cargo:rustc-link-arg-bins=delayimp.lib");
    }
}
