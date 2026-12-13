//! 系統的檔案對話框（選資料夾、選設定檔、選圖示、存安裝檔）。

use std::path::{Path, PathBuf};

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IBindCtx,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, FileSaveDialog, IFileOpenDialog,
    IFileSaveDialog, IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
};
use windows::core::{HSTRING, PCWSTR, w};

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

/// 讓使用者選之前存的設定檔（`*.dew.json`，也可以改選所有 `*.json`）。取消或失敗回 `None`。
/// 對話框開著時會處理訊息，所以呼叫時不能借著視窗的狀態。
pub fn pick_config(owner: HWND) -> Option<PathBuf> {
    let filter = [
        COMDLG_FILTERSPEC {
            pszName: w!("打包設定檔 (*.dew.json)"),
            pszSpec: w!("*.dew.json"),
        },
        COMDLG_FILTERSPEC {
            pszName: w!("所有 JSON (*.json)"),
            pszSpec: w!("*.json"),
        },
    ];
    // SAFETY: 一般 COM 呼叫；篩選條件和標題字串都是靜態的
    unsafe {
        let d: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        d.SetOptions(d.GetOptions().ok()? | FOS_FORCEFILESYSTEM)
            .ok()?;
        d.SetFileTypes(&filter).ok()?;
        d.SetTitle(w!("選擇設定檔")).ok()?;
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

/// 讓使用者選安裝檔存在哪裡。預設檔名是 `name`，預設資料夾是 `dir`（不存在就用系統預設的）。
/// 取消或失敗回 `None`。覆蓋同名檔案前系統對話框會自己問。
/// 對話框開著時會處理訊息，所以呼叫時不能借著視窗的狀態。
pub fn pick_save(owner: HWND, name: &str, dir: &Path) -> Option<PathBuf> {
    let filter = [COMDLG_FILTERSPEC {
        pszName: w!("應用程式"),
        pszSpec: w!("*.exe"),
    }];
    let name = HSTRING::from(name);
    let dir = HSTRING::from(dir.as_os_str());
    // SAFETY: 一般 COM 呼叫；篩選條件和標題字串是靜態的，name、dir 活到函式結束
    unsafe {
        let d: IFileSaveDialog =
            CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        d.SetOptions(d.GetOptions().ok()? | FOS_FORCEFILESYSTEM)
            .ok()?;
        d.SetFileTypes(&filter).ok()?;
        d.SetDefaultExtension(w!("exe")).ok()?;
        d.SetFileName(PCWSTR(name.as_ptr())).ok()?;
        d.SetTitle(w!("儲存安裝檔")).ok()?;
        // 預設資料夾找不到就算了，交給系統
        if let Ok(item) =
            SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(dir.as_ptr()), None::<&IBindCtx>)
        {
            let _ = d.SetFolder(&item);
        }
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
