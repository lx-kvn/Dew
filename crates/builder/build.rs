//! 依環境變數 `DEW_STUB` 決定要不要把空殼放進程式（任務單 127）。
//!
//! 產生 `OUT_DIR/embedded_stub.rs`，內容是一個 `Option<&'static [u8]>` 的運算式。
//! 沒有設定 `DEW_STUB` 時是 `None`，平常開發因此不需要先編譯空殼。

use std::env::{self, VarError};
use std::fs;
use std::path::PathBuf;

const VAR: &str = "DEW_STUB";

fn main() {
    println!("cargo:rerun-if-env-changed={VAR}");
    // 有 `rerun-if` 之後 Cargo 不再監看其他檔案，所以要另外列出建置腳本。
    println!("cargo:rerun-if-changed=build.rs");

    // 匯入表中的 DLL 只從 System32 載入。這個旗標只有 MSVC 連結器認得。
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    }

    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo 一定會設定 OUT_DIR"));
    let path = match env::var(VAR) {
        Ok(v) => v,
        Err(VarError::NotPresent) => String::new(),
        Err(e) => panic!("無法讀取環境變數 {VAR}：{e}"),
    };

    let code = if path.is_empty() {
        "None"
    } else {
        println!("cargo:rerun-if-changed={path}");
        // 指定了空殼卻無法使用時讓編譯失敗，避免做出沒有內嵌空殼的成品。
        let bytes = fs::read(&path)
            .unwrap_or_else(|e| panic!("環境變數 {VAR} 指定的檔案 {path} 讀取失敗：{e}"));
        assert!(
            bytes.starts_with(b"MZ"),
            "環境變數 {VAR} 指定的檔案 {path} 不是 exe（開頭不是 MZ）"
        );
        fs::write(out_dir.join("stub.bin"), bytes)
            .unwrap_or_else(|e| panic!("無法寫出 {VAR} 指定的空殼複本：{e}"));
        r#"Some(include_bytes!(concat!(env!("OUT_DIR"), "/stub.bin")))"#
    };
    fs::write(out_dir.join("embedded_stub.rs"), code)
        .unwrap_or_else(|e| panic!("無法寫出 {VAR} 的處理結果：{e}"));
}
