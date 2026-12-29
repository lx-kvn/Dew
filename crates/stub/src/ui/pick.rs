//! Windows 的選擇資料夾視窗（ADR-0025、任務單 194）。

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IBindCtx,
};
use windows::Win32::UI::Shell::{
    FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog,
    IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
};
use windows::core::HSTRING;

use super::{Lang, texts};

/// 選擇資料夾視窗一開始顯示的位置：安裝位置最近的一個已經存在的上層資料夾。
pub(super) fn start_folder(current: &Path) -> PathBuf {
    current
        .ancestors()
        .skip(1)
        .find(|p| p.is_dir())
        .unwrap_or(current)
        .to_path_buf()
}

/// 開啟選擇資料夾的視窗。取消或失敗時傳回 `None`。呼叫的執行緒要先初始化 COM。
///
/// 這個函式在視窗關閉之前不返回，期間會處理視窗訊息，所以呼叫的人不可以持有畫面狀態的借用。
pub(super) fn pick_folder(owner: HWND, lang: Lang, start: &Path) -> Option<PathBuf> {
    // SAFETY: 一般 COM 呼叫。傳回的字串由呼叫端用 CoTaskMemFree 釋放
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let options = dialog.GetOptions().ok()?;
        dialog
            .SetOptions(options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST)
            .ok()?;
        let _ = dialog.SetTitle(&HSTRING::from(texts::PICK_TITLE.get(lang)));
        let folder: Option<IShellItem> =
            SHCreateItemFromParsingName(&HSTRING::from(start.as_os_str()), None::<&IBindCtx>).ok();
        if let Some(folder) = folder {
            let _ = dialog.SetFolder(&folder);
        }
        dialog.Show(Some(owner)).ok()?;
        let item = dialog.GetResult().ok()?;
        let name = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = PathBuf::from(OsString::from_wide(name.as_wide()));
        CoTaskMemFree(Some(name.0 as *const _));
        Some(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 開始位置是最近的已經存在的上層資料夾() {
        let here = std::env::temp_dir();
        assert_eq!(start_folder(&here.join("不存在甲").join("App")), here);
        assert_eq!(start_folder(&here.join("App")), here);
    }
}
