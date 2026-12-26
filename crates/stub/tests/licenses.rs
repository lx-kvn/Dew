//! 空殼帶著 Dew 的授權條款和第三方套件的授權聲明（任務單 142）。

use std::fs;

use windows::Win32::Foundation::FreeLibrary;
use windows::Win32::System::LibraryLoader::{
    FindResourceW, LOAD_LIBRARY_AS_DATAFILE, LOAD_LIBRARY_AS_IMAGE_RESOURCE, LoadLibraryExW,
    LoadResource, LockResource, SizeofResource,
};
use windows::core::{HSTRING, PCWSTR};

/// 讀 repo 根目錄的文字檔，換行一律換成 LF。
fn read(name: &str) -> String {
    let path = format!("{}/../../{name}", env!("CARGO_MANIFEST_DIR"));
    fs::read_to_string(path).unwrap().replace("\r\n", "\n")
}

#[test]
fn 空殼帶著第三方授權聲明() {
    let path = HSTRING::from(env!("CARGO_BIN_EXE_stub"));
    // SAFETY: 只當資料檔載入，不執行任何程式碼。資源的指標和長度都由系統回報，
    // 內容在 FreeLibrary 之前複製出來。
    let data = unsafe {
        let module = LoadLibraryExW(
            &path,
            None,
            LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE,
        )
        .unwrap();
        // 10 = RT_RCDATA，1 是資源編號（整數資源的寫法）。
        let found = FindResourceW(
            Some(module),
            PCWSTR(std::ptr::without_provenance(1)),
            PCWSTR(std::ptr::without_provenance(10)),
        );
        assert!(!found.is_invalid(), "空殼沒有授權聲明的資源");
        let size = SizeofResource(Some(module), found) as usize;
        let loaded = LoadResource(Some(module), found).unwrap();
        let data = std::slice::from_raw_parts(LockResource(loaded).cast::<u8>(), size).to_vec();
        FreeLibrary(module).unwrap();
        data
    };

    let expected = format!(
        "{}\n\n{}",
        read("LICENSE").trim_end_matches('\n'),
        read("THIRD-PARTY-LICENSES.txt")
    );
    // 不用 `assert_eq!`，失敗時才不會把整份聲明印出來。
    assert!(data == expected.as_bytes(), "資源的內容和檔案不同");
}
