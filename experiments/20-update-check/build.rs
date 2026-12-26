//! 和空殼相同的保護：靜態匯入只從 System32 載入，WinHTTP 延遲到第一次呼叫時才載入。
fn main() {
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    println!("cargo:rustc-link-arg-bins=/DELAYLOAD:winhttp.dll");
    println!("cargo:rustc-link-lib=delayimp");
}
