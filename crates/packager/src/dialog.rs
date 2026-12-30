//! 系統的檔案對話框（選資料夾、選設定檔、選圖示、存安裝檔）。

use std::path::{Path, PathBuf};

use ui::i18n::Lang;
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

use crate::texts;

/// 讓使用者選一個資料夾。預設開啟 `start`，沒有指定或找不到時使用系統的預設位置。
/// 取消或失敗回 `None`。
/// 對話框開著時會處理訊息，所以呼叫時不能借著視窗的狀態。
pub fn pick_folder(owner: HWND, lang: Lang, start: Option<&Path>) -> Option<PathBuf> {
    let title = HSTRING::from(texts::DLG_FOLDER.get(lang));
    let start = start.map(|p| HSTRING::from(p.as_os_str()));
    // SAFETY: 一般 COM 呼叫；title 和 start 活到對話方塊關閉之後
    unsafe {
        let d: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        d.SetOptions(d.GetOptions().ok()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)
            .ok()?;
        d.SetTitle(&title).ok()?;
        // 預設資料夾找不到就算了，交給系統
        if let Some(start) = &start
            && let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(
                PCWSTR(start.as_ptr()),
                None::<&IBindCtx>,
            )
        {
            let _ = d.SetFolder(&item);
        }
        d.Show(Some(owner)).ok()?;
        result_path(&d.GetResult().ok()?)
    }
}

/// 讓使用者選之前存的設定檔（`*.dew.json`，也可以改選所有 `*.json`）。取消或失敗回 `None`。
/// 對話框開著時會處理訊息，所以呼叫時不能借著視窗的狀態。
pub fn pick_config(owner: HWND, lang: Lang) -> Option<PathBuf> {
    let title = HSTRING::from(texts::DLG_CONFIG.get(lang));
    let type_config = HSTRING::from(texts::TYPE_CONFIG.get(lang));
    let type_json = HSTRING::from(texts::TYPE_JSON.get(lang));
    let filter = [
        COMDLG_FILTERSPEC {
            pszName: PCWSTR(type_config.as_ptr()),
            pszSpec: w!("*.dew.json"),
        },
        COMDLG_FILTERSPEC {
            pszName: PCWSTR(type_json.as_ptr()),
            pszSpec: w!("*.json"),
        },
    ];
    // SAFETY: 一般 COM 呼叫；副檔名是靜態的，title 和檔案類型名稱活到對話方塊關閉之後
    unsafe {
        let d: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        d.SetOptions(d.GetOptions().ok()? | FOS_FORCEFILESYSTEM)
            .ok()?;
        d.SetFileTypes(&filter).ok()?;
        d.SetTitle(&title).ok()?;
        d.Show(Some(owner)).ok()?;
        result_path(&d.GetResult().ok()?)
    }
}

/// 讓使用者選一張 PNG 當圖示。取消或失敗回 `None`。
/// 對話框開著時會處理訊息，所以呼叫時不能借著視窗的狀態。
pub fn pick_png(owner: HWND, lang: Lang) -> Option<PathBuf> {
    let title = HSTRING::from(texts::DLG_ICON.get(lang));
    let type_png = HSTRING::from(texts::TYPE_PNG.get(lang));
    let filter = [COMDLG_FILTERSPEC {
        pszName: PCWSTR(type_png.as_ptr()),
        pszSpec: w!("*.png"),
    }];
    // SAFETY: 一般 COM 呼叫；副檔名是靜態的，title 和檔案類型名稱活到對話方塊關閉之後
    unsafe {
        let d: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        d.SetOptions(d.GetOptions().ok()? | FOS_FORCEFILESYSTEM)
            .ok()?;
        d.SetFileTypes(&filter).ok()?;
        d.SetTitle(&title).ok()?;
        d.Show(Some(owner)).ok()?;
        result_path(&d.GetResult().ok()?)
    }
}

/// 讓使用者選安裝畫面使用的圖片。`png_only` 為假時也可以選 JPEG。取消或失敗回 `None`。
/// 對話框開著時會處理訊息，所以呼叫時不能借著視窗的狀態。
pub fn pick_picture(owner: HWND, lang: Lang, png_only: bool) -> Option<PathBuf> {
    let title = HSTRING::from(texts::DLG_PICTURE.get(lang));
    let (name, spec) = if png_only {
        (texts::TYPE_PNG, w!("*.png"))
    } else {
        (texts::TYPE_PICTURE, w!("*.png;*.jpg;*.jpeg"))
    };
    let name = HSTRING::from(name.get(lang));
    let filter = [COMDLG_FILTERSPEC {
        pszName: PCWSTR(name.as_ptr()),
        pszSpec: spec,
    }];
    // SAFETY: 一般 COM 呼叫；副檔名是靜態的，title 和檔案類型名稱活到對話方塊關閉之後
    unsafe {
        let d: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        d.SetOptions(d.GetOptions().ok()? | FOS_FORCEFILESYSTEM)
            .ok()?;
        d.SetFileTypes(&filter).ok()?;
        d.SetTitle(&title).ok()?;
        d.Show(Some(owner)).ok()?;
        result_path(&d.GetResult().ok()?)
    }
}

/// 讓使用者選安裝檔存在哪裡。預設檔名是 `name`，預設資料夾是 `dir`（不存在就用系統預設的）。
/// 取消或失敗回 `None`。覆蓋同名檔案前系統對話框會自己問。
/// 對話框開著時會處理訊息，所以呼叫時不能借著視窗的狀態。
pub fn pick_save(owner: HWND, name: &str, dir: &Path, lang: Lang) -> Option<PathBuf> {
    let title = HSTRING::from(texts::DLG_SAVE.get(lang));
    let type_exe = HSTRING::from(texts::TYPE_EXE.get(lang));
    let filter = [COMDLG_FILTERSPEC {
        pszName: PCWSTR(type_exe.as_ptr()),
        pszSpec: w!("*.exe"),
    }];
    let name = HSTRING::from(name);
    let dir = HSTRING::from(dir.as_os_str());
    // SAFETY: 一般 COM 呼叫；副檔名是靜態的，title、檔案類型名稱、name、dir 活到函式結束
    unsafe {
        let d: IFileSaveDialog =
            CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        d.SetOptions(d.GetOptions().ok()? | FOS_FORCEFILESYSTEM)
            .ok()?;
        d.SetFileTypes(&filter).ok()?;
        d.SetDefaultExtension(w!("exe")).ok()?;
        d.SetFileName(PCWSTR(name.as_ptr())).ok()?;
        d.SetTitle(&title).ok()?;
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
