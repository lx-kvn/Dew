//! 只對 stub 的執行檔加連結參數。
//!
//! `/DEPENDENTLOADFLAG:0x800`（`LOAD_LIBRARY_SEARCH_SYSTEM32`）寫進 exe 檔頭，
//! 讓匯入表裡的 DLL 在 `main` 之前（系統載入階段）也只從 System32 找，
//! 不會先去 exe 所在的資料夾（例如「下載」）找，防 DLL 劫持。Windows 10 1607 以後才認，
//! 舊系統會直接忽略這個旗標。

fn main() {
    // 這個旗標只有 MSVC 連結器（link.exe）認得。
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    }
}
