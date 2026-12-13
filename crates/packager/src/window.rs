//! 視窗和訊息迴圈：建視窗、每個螢幕各自的 DPI、深淺色、拖放、背景掃描的通知。

use std::cell::RefCell;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, Interface, PCWSTR, Result};

use crate::dialog;
use crate::view::{App, Fonts, Gfx, H, Hit, Loaded, W};
use ui::product::PRODUCT_NAME;
use ui::system::system_dark;

/// 背景掃描做完，結果放在 [`INBOX`]。
const WM_LOADED: u32 = WM_APP + 1;

/// 背景執行緒把結果放這裡，再用 `PostMessageW` 叫視窗來拿。
/// 讀取中不收新的東西，所以同時最多只有一份。
static INBOX: Mutex<Option<Loaded>> = Mutex::new(None);

// ---------- 共用資源 ----------

struct Res {
    d2d: ID2D1Factory,
    fonts: Fonts,
    dash: ID2D1StrokeStyle,
    gfx: Option<Gfx>,
    first_frame: bool,
    /// 命令列強制了深淺色就不跟系統
    forced_dark: Option<bool>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static RES: RefCell<Option<Res>> = const { RefCell::new(None) };
}

/// 借一下狀態。**裡面不能開對話框或送會回到 wndproc 的訊息**，不然會重複借用。
fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

fn with_res<R>(f: impl FnOnce(&mut Res) -> R) -> Option<R> {
    RES.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

/// 沒有主控台可以印，嚴重的錯只能跳訊息框。
pub fn fatal(msg: &str) {
    // SAFETY: 兩個字串在呼叫期間都活著
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(msg),
            &HSTRING::from(PRODUCT_NAME),
            MB_OK | MB_ICONERROR,
        );
    }
}

// ---------- 拖放和掃描 ----------

/// 拖進來或選到的東西是哪一種。
#[derive(Debug, PartialEq, Eq)]
enum Dropped {
    Folder(PathBuf),
    Config(PathBuf),
    Other,
}

fn classify(path: &Path) -> Dropped {
    if path.is_dir() {
        Dropped::Folder(path.to_path_buf())
    } else if path.is_file()
        && path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("json"))
    {
        Dropped::Config(path.to_path_buf())
    } else {
        Dropped::Other
    }
}

/// 在背景執行緒跑的事：掃資料夾，或先讀設定檔再掃它指的資料夾。
fn load(target: Dropped) -> Loaded {
    let result = match target {
        Dropped::Folder(p) => builder::scan(&p)
            .map(|s| (s, None))
            .map_err(|e| e.to_string()),
        Dropped::Config(p) => builder::BuildConfig::load(&p)
            .map_err(|e| e.to_string())
            .and_then(|cfg| {
                let scan = builder::scan(&cfg.source).map_err(|e| e.to_string())?;
                Ok((scan, Some((p, cfg))))
            }),
        Dropped::Other => Err("只能拖資料夾或 .dew.json".to_string()),
    };
    Loaded { result }
}

/// 收下一個路徑：能用就開始背景掃描，不能用就顯示紅字。
fn begin(hwnd: HWND, path: PathBuf) {
    let target = classify(&path);
    if target == Dropped::Other {
        with_app(|a| a.reject("只能拖資料夾或 .dew.json"));
        invalidate(hwnd);
        return;
    }
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    if with_app(|a| a.start_loading(name)).is_none() {
        return;
    }
    invalidate(hwnd);
    let hwnd_raw = hwnd.0 as usize;
    std::thread::spawn(move || {
        let loaded = load(target);
        if let Ok(mut slot) = INBOX.lock() {
            *slot = Some(loaded);
        }
        // SAFETY: 視窗已經關掉的話 PostMessage 只會失敗，不會出事
        unsafe {
            let _ = PostMessageW(Some(HWND(hwnd_raw as _)), WM_LOADED, WPARAM(0), LPARAM(0));
        }
    });
}

/// 取出拖進來的第一個項目。
fn first_dropped(drop: HDROP) -> Option<PathBuf> {
    // SAFETY: drop 是 WM_DROPFILES 給的代碼，處理完用 DragFinish 還給系統；
    // 長度先問再配緩衝區，多留一格放結尾的 0
    unsafe {
        let n = DragQueryFileW(drop, 0, None);
        let path = if n == 0 {
            None
        } else {
            let mut buf = vec![0u16; n as usize + 1];
            let got = DragQueryFileW(drop, 0, Some(&mut buf));
            Some(PathBuf::from(std::ffi::OsString::from_wide(
                &buf[..got as usize],
            )))
        };
        DragFinish(drop);
        path
    }
}

// ---------- 畫 ----------

fn render(hwnd: HWND) {
    let dpi = with_app(|a| a.dpi).unwrap_or(96.0);
    with_res(|r| {
        if r.gfx.is_none() {
            let mut rc = RECT::default();
            // SAFETY: hwnd 是本程式建立、還活著的視窗
            unsafe {
                let _ = GetClientRect(hwnd, &mut rc);
            }
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                // 用 CPU 畫（ADR-0005）
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                ..Default::default()
            };
            let hprops = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd,
                pixelSize: D2D_SIZE_U {
                    width: rc.right as u32,
                    height: rc.bottom as u32,
                },
                presentOptions: D2D1_PRESENT_OPTIONS_NONE,
            };
            // SAFETY: 一般 COM 呼叫
            let made = unsafe {
                r.d2d
                    .CreateHwndRenderTarget(&props, &hprops)
                    .and_then(|rt| {
                        // 之後畫的座標都是 DIP，由 Direct2D 縮放
                        rt.SetDpi(dpi, dpi);
                        let rt2: ID2D1RenderTarget = rt.cast()?;
                        let brush = rt2.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?;
                        Ok(Gfx {
                            rt,
                            brush,
                            dash: r.dash.clone(),
                        })
                    })
            };
            match made {
                Ok(g) => r.gfx = Some(g),
                Err(_) => return,
            }
        }
        let g = r.gfx.as_ref().unwrap();
        // SAFETY: BeginDraw/EndDraw 成對
        let res = unsafe {
            g.rt.BeginDraw();
            with_app(|a| a.draw(g, &r.fonts));
            g.rt.EndDraw(None, None)
        };
        if res.is_err() {
            // 裝置遺失之類：丟掉，下次重畫會重建
            r.gfx = None;
        }
        if r.first_frame {
            r.first_frame = false;
            // 第一格畫好才露臉，不會先閃一個空白框
            let off = BOOL(0);
            // SAFETY: hwnd 是本程式的視窗，參數大小正確
            unsafe {
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_CLOAK,
                    &off as *const BOOL as _,
                    size_of::<BOOL>() as u32,
                );
            }
        }
    });
}

fn invalidate(hwnd: HWND) {
    // SAFETY: 本視窗
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

/// 標題列跟著深淺色。
fn set_dark_titlebar(hwnd: HWND, dark: bool) {
    let v = BOOL(dark as i32);
    // SAFETY: hwnd 是本程式的視窗，參數大小正確
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &v as *const BOOL as _,
            size_of::<BOOL>() as u32,
        );
    }
}

/// 把視窗訊息裡的座標（像素）換成 DIP。
fn dip(lp: LPARAM, dpi: f32) -> (f32, f32) {
    let x = (lp.0 & 0xffff) as i16 as f32;
    let y = ((lp.0 >> 16) & 0xffff) as i16 as f32;
    (x * 96.0 / dpi, y * 96.0 / dpi)
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        // 整個內容區都是自己畫的，不要讓系統先刷一層底色
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            // SAFETY: 標準的 WM_PAINT 處理
            unsafe { BeginPaint(hwnd, &mut ps) };
            render(hwnd);
            // SAFETY: 跟 BeginPaint 成對
            unsafe {
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let grab = with_app(|a| {
                let (x, y) = dip(lp, a.dpi);
                a.mouse_down(x, y);
            })
            .is_some();
            if grab {
                // SAFETY: 本視窗
                unsafe { SetCapture(hwnd) };
            }
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let need_track = with_app(|a| {
                let (x, y) = dip(lp, a.dpi);
                a.mouse_move(x, y);
                let t = !a.tracking;
                a.tracking = true;
                t
            })
            .unwrap_or(false);
            if need_track {
                let mut t = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                // SAFETY: t 是本函式擁有的
                unsafe {
                    let _ = TrackMouseEvent(&mut t);
                }
            }
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            with_app(|a| a.mouse_leave());
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let clicked = with_app(|a| {
                let (x, y) = dip(lp, a.dpi);
                a.mouse_up(x, y)
            })
            .flatten();
            // 放掉滑鼠要在 with_app 外面：它會同步送 WM_CAPTURECHANGED 進來
            // SAFETY: 放掉本視窗抓著的滑鼠
            unsafe {
                let _ = ReleaseCapture();
            }
            invalidate(hwnd);
            if clicked == Some(Hit::PickFolder) {
                // 對話框開著時會處理訊息，所以一定要在 with_app 外面
                if let Some(path) = dialog::pick_folder(hwnd) {
                    begin(hwnd, path);
                }
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            // 滑鼠被搶走（例如跳出別的視窗）：當作取消，不算點下去
            with_app(|a| a.mouse_cancel());
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_DROPFILES => {
            let first = first_dropped(HDROP(wp.0 as _));
            // 讀取中不收新的
            if with_app(|a| a.accepts_input()).unwrap_or(false)
                && let Some(path) = first
            {
                begin(hwnd, path);
            }
            LRESULT(0)
        }
        WM_LOADED => {
            let loaded = INBOX.lock().ok().and_then(|mut slot| slot.take());
            if let Some(l) = loaded {
                with_app(|a| a.finish_loading(l));
            }
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            // 使用者切了系統的深淺色。命令列強制的就不理
            if with_res(|r| r.forced_dark).flatten().is_none() {
                let dark = system_dark();
                with_app(|a| a.dark = dark);
                set_dark_titlebar(hwnd, dark);
                invalidate(hwnd);
            }
            // SAFETY: 其他處理交給系統
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        WM_DPICHANGED => {
            // 搬到不同 DPI 的螢幕：照系統建議的位置和大小重設，畫圖資源重建
            let dpi = (wp.0 & 0xffff) as f32;
            // SAFETY: lParam 指向系統建議的新視窗位置
            let r = unsafe { *(lp.0 as *const RECT) };
            with_app(|a| a.dpi = dpi);
            with_res(|r| r.gfx = None);
            // SAFETY: 本視窗
            unsafe {
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            LRESULT(0)
        }
        WM_SIZE => {
            with_res(|r| r.gfx = None);
            LRESULT(0)
        }
        WM_DESTROY => {
            // SAFETY: 結束訊息迴圈
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        // SAFETY: 其他訊息交給系統預設處理
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

/// 開視窗、跑到使用者關掉為止。`dark` 是命令列強制的深淺色，`None` 就跟系統；
/// `open` 是手測用的，開起來就當作這個路徑被拖進來。
pub fn run(dark: Option<bool>, open: Option<PathBuf>) -> Result<()> {
    // SAFETY: 一般的行程設定和 COM 初始化
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
    }
    let ran = run_inner(dark, open);
    // 先放掉所有 COM 物件，再收掉 COM
    APP.with(|a| a.borrow_mut().take());
    RES.with(|r| r.borrow_mut().take());
    // SAFETY: 跟上面成功的 CoInitializeEx 成對，畫面用的 COM 物件都已放掉
    unsafe { CoUninitialize() };
    ran
}

fn run_inner(forced_dark: Option<bool>, open: Option<PathBuf>) -> Result<()> {
    // SAFETY: 以下都是建立視窗、COM 物件的一般呼叫
    unsafe {
        let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let fonts = Fonts::new(&dw)?;
        let dash = d2d.CreateStrokeStyle(
            &D2D1_STROKE_STYLE_PROPERTIES {
                dashStyle: D2D1_DASH_STYLE_DASH,
                dashCap: D2D1_CAP_STYLE_ROUND,
                ..Default::default()
            },
            None,
        )?;
        let dark = forced_dark.unwrap_or_else(system_dark);

        let instance = GetModuleHandleW(None)?;
        let class_name = HSTRING::from(format!("{PRODUCT_NAME}Packager"));
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: PCWSTR(class_name.as_ptr()),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        });
        // 不能拉大小、不能最大化
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let dpi = GetDpiForSystem();
        let (w, h) = outer_size(style, dpi);
        let mut area = RECT::default();
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut area as *mut RECT as _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        let (x, y) = (
            area.left + (area.right - area.left - w) / 2,
            area.top + (area.bottom - area.top - h) / 2,
        );
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(class_name.as_ptr()),
            &HSTRING::from(PRODUCT_NAME),
            style,
            x,
            y,
            w,
            h,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        let real_dpi = GetDpiForWindow(hwnd);
        set_dark_titlebar(hwnd, dark);
        // 第一格畫好前先藏著
        let cloak = BOOL(1);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_CLOAK,
            &cloak as *const BOOL as _,
            size_of::<BOOL>() as u32,
        );
        APP.with(|a| *a.borrow_mut() = Some(App::new(real_dpi as f32, dark)));
        RES.with(|r| {
            *r.borrow_mut() = Some(Res {
                d2d,
                fonts,
                dash,
                gfx: None,
                first_frame: true,
                forced_dark,
            })
        });
        if real_dpi != dpi {
            // 視窗出生的螢幕跟系統的主螢幕 DPI 不同：照實際的重算大小
            let (w, h) = outer_size(style, real_dpi);
            let _ = SetWindowPos(hwnd, None, 0, 0, w, h, SWP_NOMOVE | SWP_NOZORDER);
        }
        DragAcceptFiles(hwnd, true);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = UpdateWindow(hwnd);
        if let Some(path) = open {
            begin(hwnd, path);
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}

/// 內容區是 `W`×`H` DIP 時，整個視窗（含標題列和邊框）在這個 DPI 下的像素大小。
fn outer_size(style: WINDOW_STYLE, dpi: u32) -> (i32, i32) {
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: (W * dpi as f32 / 96.0).round() as i32,
        bottom: (H * dpi as f32 / 96.0).round() as i32,
    };
    // SAFETY: rc 是本函式擁有的
    unsafe {
        let _ = AdjustWindowRectExForDpi(&mut rc, style, false, WINDOW_EX_STYLE(0), dpi);
    }
    (rc.right - rc.left, rc.bottom - rc.top)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 每個測試自己的暫存資料夾，測完刪掉。
    struct Tmp(PathBuf);
    impl Tmp {
        fn new(name: &str) -> Self {
            let p = std::env::temp_dir()
                .join(format!("DewTest-packager-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Tmp(p)
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn 分辨資料夾_設定檔_其他() {
        let t = Tmp::new("classify");
        let dir = t.0.join("app");
        std::fs::create_dir(&dir).unwrap();
        let cfg = t.0.join("a.dew.JSON");
        let txt = t.0.join("a.txt");
        std::fs::write(&cfg, "{}").unwrap();
        std::fs::write(&txt, "x").unwrap();
        assert_eq!(classify(&dir), Dropped::Folder(dir.clone()));
        assert_eq!(classify(&cfg), Dropped::Config(cfg.clone()));
        assert_eq!(classify(&txt), Dropped::Other);
        assert_eq!(classify(&t.0.join("沒有這個")), Dropped::Other);
    }

    #[test]
    fn 掃描資料夾和壞設定檔() {
        let t = Tmp::new("load");
        let dir = t.0.join("app");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("App.exe"), "MZ").unwrap();
        let ok = load(Dropped::Folder(dir)).result.unwrap();
        assert_eq!(ok.0.files.len(), 1);
        assert!(ok.1.is_none());

        let bad = t.0.join("bad.json");
        std::fs::write(&bad, "不是 json").unwrap();
        let err = load(Dropped::Config(bad)).result.unwrap_err();
        assert!(err.contains("bad.json"), "{err}");
    }
}
