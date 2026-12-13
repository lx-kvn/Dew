//! 系統的「選取資料夾」對話框。

use std::path::PathBuf;

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, IShellItem,
    SIGDN_FILESYSPATH,
};
use windows::core::w;

/// 讓使用者選一個資料夾。取消或失敗回 `None`。
/// 對話框開著時會處理訊息，所以呼叫時不能借著視窗的狀態。
pub fn pick_folder(owner: HWND) -> Option<PathBuf> {
    // SAFETY: 一般 COM 呼叫；標題字串是靜態的
    unsafe {
        let d: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        d.SetOptions(d.GetOptions().ok()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)
            .ok()?;
        d.SetTitle(w!("選擇要打包的資料夾")).ok()?;
        d.Show(Some(owner)).ok()?;
        result_path(&d.GetResult().ok()?)
    }
}

/// 讓使用者選一張 PNG 當圖示。取消或失敗回 `None`。
/// 對話框開著時會處理訊息，所以呼叫時不能借著視窗的狀態。
pub fn pick_png(owner: HWND) -> Option<PathBuf> {
    let filter = [COMDLG_FILTERSPEC {
        pszName: w!("PNG 圖片"),
        pszSpec: w!("*.png"),
    }];
    // SAFETY: 一般 COM 呼叫；篩選條件和標題字串都是靜態的
    unsafe {
        let d: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        d.SetOptions(d.GetOptions().ok()? | FOS_FORCEFILESYSTEM)
            .ok()?;
        d.SetFileTypes(&filter).ok()?;
        d.SetTitle(w!("選擇圖示")).ok()?;
        d.Show(Some(owner)).ok()?;
        result_path(&d.GetResult().ok()?)
    }
}

fn result_path(item: &IShellItem) -> Option<PathBuf> {
    // SAFETY: GetDisplayName 回傳的字串用 CoTaskMemFree 釋放
    unsafe {
        let p = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s.map(PathBuf::from)
    }
}
