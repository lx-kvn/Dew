//! 視窗和訊息迴圈：建視窗、每個螢幕各自的 DPI、深淺色、拖放、背景掃描的通知。

use std::cell::{Cell, RefCell};
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::{CLSID_WICImagingFactory, IWICImagingFactory};
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{EM_GETRECT, EM_SETSEL, WM_MOUSELEAVE};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::Ime::{
    CPS_COMPLETE, ImmGetContext, ImmNotifyIME, ImmReleaseContext, NI_COMPOSITIONSTR,
};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    DefSubclassProc, DragAcceptFiles, DragFinish, DragQueryFileW, HDROP, ILFree,
    RemoveWindowSubclass, SHOpenFolderAndSelectItems, SHParseDisplayName, SIID_APPLICATION,
    SetWindowSubclass, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, Interface, PCWSTR, Result, w};

use builder::Scan;

use crate::dialog;
use crate::discard::Leave;
use crate::make;
use crate::settings::{LangChoice, Store};
use crate::stage::{Stage, StageDone, StageError};
use crate::stage_page::{self, MenuAction};
use crate::texts;
use crate::update::{self, CheckError, Checked};
use crate::update_panel::{self, Start};
use crate::view::{
    App, EDITS, FailScroll, Fonts, Gfx, H, Hit, Loaded, MAIN_Y, MakeResult, Page, PreviewSource,
    Stop, UpdateState, W, field_box, is_required, page_height, path_box,
};
use crate::welcome;
use ui::color::{DARK, LIGHT};
use ui::i18n::Lang;
use ui::image;
use ui::product::PRODUCT_NAME;
use ui::system::{disable_ime, ms_since_process_start, system_dark};

/// 背景掃描做完，結果放在 [`INBOX`]。
const WM_LOADED: u32 = WM_APP + 1;
/// 背景算好圖示預覽，結果放在 [`ICON_INBOX`]。
const WM_ICON: u32 = WM_APP + 2;
/// 背景回報製作進度，數字放在 [`PROG_DONE`]、[`PROG_TOTAL`]。
const WM_PROGRESS: u32 = WM_APP + 3;
/// 背景做完了，結果放在 [`BUILT_INBOX`]。
const WM_BUILT: u32 = WM_APP + 4;
/// 背景讀好了最近使用清單的一個圖示，結果放在 [`RECENT_INBOX`]。
const WM_RECENT_ICON: u32 = WM_APP + 5;
/// 背景查完有沒有新版本，結果放在 [`UPDATE_INBOX`]。
const WM_UPDATE: u32 = WM_APP + 6;
/// 設定檔記錄的資料夾不存在，畫面更新之後開啟選擇資料夾的對話框。設定檔放在 [`MISSING_SOURCE`]。
const WM_PICK_SOURCE: u32 = WM_APP + 7;
/// 背景掃描完要換上的資料夾，結果放在 [`CHANGE_INBOX`]。
const WM_CHANGED: u32 = WM_APP + 8;
/// 更新的背景工作有新的事件，放在 [`JOB_INBOX`]。
const WM_JOB: u32 = WM_APP + 9;
/// 背景畫好了安裝畫面的預覽，結果放在 [`STAGE_INBOX`]。
const WM_STAGE: u32 = WM_APP + 10;
/// 動畫中一格從開始算起，最多花多久處理訊息（ms）。照空殼的做法：剩下的留到下一格。
const MSG_BUDGET_MS: f64 = 2.5;
/// 打字欄位的控制項 ID 從這個開始（名稱、版本、發行者、可讀 ID、撞名時的名稱、可開啟的檔案類型）。
const EDIT_ID: usize = 100;
/// 滾輪設定是「一次一個畫面」時，`SPI_GETWHEELSCROLLLINES` 的值。
const WHEEL_PAGESCROLL: u32 = u32::MAX;
const EDIT_COUNT: usize = EDITS;

/// 背景執行緒把結果放這裡，再用 `PostMessageW` 叫視窗來拿。
/// 讀取中不收新的東西，所以同時最多只有一份。
static INBOX: Mutex<Option<LoadResult>> = Mutex::new(None);
/// 更換資料夾的掃描結果。和 [`INBOX`] 分開，才不會被當成開啟新的資料夾。
static CHANGE_INBOX: Mutex<Option<std::result::Result<Scan, String>>> = Mutex::new(None);
/// 來源資料夾不存在的那一個設定檔，等 `WM_PICK_SOURCE` 處理。
static MISSING_SOURCE: Mutex<Option<PathBuf>> = Mutex::new(None);

/// 預覽算好的結果：第幾次要的，加上 PNG（沒圖示是 `None`）或錯誤訊息。
type IconResult = (u64, std::result::Result<Option<Vec<u8>>, String>);
/// 只留最新一次要的；舊的比較慢算完也不會蓋掉新的。
static ICON_INBOX: Mutex<Option<IconResult>> = Mutex::new(None);

/// 畫好的預覽：第幾次要的，加上結果。
type StageResult = (u64, std::result::Result<StageDone, StageError>);
/// 只留最新一次要的。
static STAGE_INBOX: Mutex<Option<StageResult>> = Mutex::new(None);

/// 製作進度（已處理和全部的位元組）。回報的訊息只負責叫醒視窗，數字從這裡讀。
static PROG_DONE: AtomicU64 = AtomicU64::new(0);
static PROG_TOTAL: AtomicU64 = AtomicU64::new(0);
/// 製作的結果。一次只會有一個製作，所以最多一份。
static BUILT_INBOX: Mutex<Option<MakeResult>> = Mutex::new(None);
/// 最近使用清單的圖示：第幾次讀的、設定檔、PNG（讀不到是 `None`）。
type RecentIcon = (u64, PathBuf, Option<Vec<u8>>);
static RECENT_INBOX: Mutex<Vec<RecentIcon>> = Mutex::new(Vec::new());
/// 清單每重新讀一次圖示就加一，舊的比較慢回來時丟掉。
static RECENT_GEN: AtomicU64 = AtomicU64::new(0);
/// 檢查更新的結果。查詢中不會開始另一次，所以同時最多只有一份。
static UPDATE_INBOX: Mutex<Option<std::result::Result<Checked, CheckError>>> = Mutex::new(None);

/// 更新的背景工作的事件，依照發生的順序，附上工作的編號。
static JOB_INBOX: Mutex<Vec<(u64, update::Event)>> = Mutex::new(Vec::new());

// ---------- 共用資源 ----------

struct Res {
    /// 現在這一次製作的取消旗標，每次製作換一個新的
    cancel: Arc<AtomicBool>,
    d2d: ID2D1Factory,
    fonts: Fonts,
    /// 換語言時重建字型用
    dw: IDWriteFactory,
    round: ID2D1StrokeStyle,
    gfx: Option<Gfx>,
    wic: IWICImagingFactory,
    /// 在背景畫安裝畫面的預覽。釋放時不等待背景執行緒
    stage: Stage,
    /// 系統輸入框（名稱、版本、發行者、可讀 ID）和它們現在用的字型
    edits: [HWND; EDIT_COUNT],
    font: HFONT,
    font_dpi: f32,
    first_frame: bool,
    /// 命令列強制了深淺色就不跟系統
    forced_dark: Option<bool>,
    /// 手測用：按下製作時不問、直接存在這個路徑
    test_out: Option<PathBuf>,
    /// 打包工具的設定檔；取不到系統資料夾時是 `None`
    store: Option<Store>,
    /// 截圖和手測用：檢查更新時讀這個檔案，不連線
    update_json: Option<PathBuf>,
    /// 開啟視窗時的自動檢查還沒執行，因為更新面板開著
    check_deferred: bool,
    /// 手測用：填資料頁的內容高度上限（DIP）
    max_height: Option<f32>,
    /// 各個輸入框目前的位置和裁切範圍。`None` 表示要重新設定
    placed: [Option<Place>; EDIT_COUNT],
    /// 捲動中：輸入框的區域是空的，文字用圖片畫
    imaging: bool,
    /// 視窗最小化時沒有調整大小，還原之後要補做
    refit_pending: bool,
}

/// 一個輸入框的位置（像素）和可見的部分。
#[derive(Clone, Copy, PartialEq)]
struct Place {
    show: bool,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    /// 可見部分的上緣和下緣（相對於輸入框）。`None` 是全部可見
    clip: Option<(i32, i32)>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static RES: RefCell<Option<Res>> = const { RefCell::new(None) };
    /// 輸入框的顏色：(背景刷子, 字色, 底色)。`WM_CTLCOLOREDIT` 隨時會來，所以不放在要借用的狀態裡
    static EDIT_STYLE: Cell<(isize, u32, u32)> = const { Cell::new((0, 0, 0)) };
    /// 編號 5 輸入框的範例文字顏色（`t.sub`）和目前的介面語言。`WM_PAINT` 隨時會來，所以不放在要借用的狀態裡
    static CUE_STYLE: Cell<(u32, Lang)> = const { Cell::new((0, Lang::ZhTw)) };
    /// 編號 5 輸入框替換前的視窗程序
    static FILE_TYPES_OLD_PROC: Cell<WNDPROC> = const { Cell::new(None) };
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

/// 把設定檔記到最近使用的清單。寫入失敗不影響打包，所以不顯示錯誤。
fn remember(store: Option<&Store>, path: &Path, name: &str) {
    let Some(store) = store else {
        return;
    };
    // 手測參數可能給相對路徑，清單只收絕對路徑
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let _ = store.update(|s| s.remember(&path, name));
}

// ---------- 最近使用 ----------

/// 重新讀取最近使用的清單，圖示在背景讀。
fn refresh_recent(hwnd: HWND) {
    let Some(store) = with_res(|r| r.store.clone()).flatten() else {
        return;
    };
    let list = store.load().recent;
    let paths: Vec<PathBuf> = list.iter().map(|r| r.path.clone()).collect();
    with_app(|a| a.set_recent(list));
    let generation = RECENT_GEN.fetch_add(1, Ordering::Relaxed) + 1;
    let hwnd_raw = hwnd.0 as usize;
    for path in paths {
        // 一個一個執行緒，讀得慢的位置不會擋住其他項目
        std::thread::spawn(move || {
            let icon = recent_icon(&path);
            if let Ok(mut slot) = RECENT_INBOX.lock() {
                slot.push((generation, path, icon));
            }
            // SAFETY: 視窗已經關掉的話 PostMessage 只會失敗，不會出事
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(hwnd_raw as _)),
                    WM_RECENT_ICON,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        });
    }
}

/// 這個設定檔做出來的安裝檔會用的圖示。
fn recent_icon(config: &Path) -> Option<Vec<u8>> {
    let cfg = builder::BuildConfig::load(config).ok()?;
    builder::icon_png(&cfg.source, &cfg.main_exe, &cfg.icon, cfg.round_icon)
        .ok()
        .flatten()
}

/// 設定檔是不是已經不存在。磁碟機或網路位置連不上時不算，因為可能只是暫時無法存取。
fn is_gone(path: &Path) -> bool {
    let Err(e) = std::fs::metadata(path) else {
        return false;
    };
    // 2 是找不到檔案，3 是找不到路徑
    matches!(e.raw_os_error(), Some(2 | 3))
        && path
            .ancestors()
            .last()
            .is_some_and(|root| std::fs::metadata(root).is_ok())
}

/// 點了清單的第 `i` 個項目。
fn open_recent(hwnd: HWND, i: usize) {
    let Some(Some((path, lang))) = with_app(|a| a.recent.get(i).map(|r| (r.path.clone(), a.lang)))
    else {
        return;
    };
    if is_gone(&path) {
        if let Some(store) = with_res(|r| r.store.clone()).flatten() {
            // 寫入失敗時下次啟動還會看到這一筆，再點一次會再移除
            let _ = store.update(|s| s.forget(&path));
        }
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        with_app(|a| {
            a.forget_recent(&path);
            a.reject(&texts::RECENT_MISSING.fill(lang, &[("p", &name)]));
        });
        return;
    }
    // 不經過 `classify`：讀不到的檔案要顯示讀取錯誤，不是「請拖入資料夾或設定檔」
    start(hwnd, Dropped::Config(path));
}

// ---------- 設定 ----------

/// 語言下拉：用系統選單列出選項，選了馬上套用並儲存。
fn pick_language(hwnd: HWND) {
    let Some((cur, lang, dpi)) = with_app(|a| (a.lang_choice, a.lang, a.dpi)) else {
        return;
    };
    let labels = welcome::LANG_CHOICES.map(|c| welcome::choice_label(c, lang));
    let Some(picked) = popup_menu(
        hwnd,
        welcome::language_rect(),
        dpi,
        &labels,
        welcome::LANG_CHOICES.iter().position(|c| *c == cur),
    ) else {
        return;
    };
    set_language(hwnd, welcome::LANG_CHOICES[picked]);
}

fn set_language(hwnd: HWND, choice: LangChoice) {
    with_app(|a| a.set_language(choice));
    CUE_STYLE.with(|c| {
        let (color, _) = c.get();
        c.set((color, choice.lang()));
    });
    let saved = with_res(|r| r.store.clone())
        .flatten()
        .is_some_and(|s| s.update(|s| s.language = choice).is_ok());
    with_app(|a| a.save_failed = !saved);
    with_res(|r| {
        // 建不出來就沿用舊的字型
        if let Ok(fonts) = Fonts::new(&r.dw, choice.lang()) {
            r.fonts = fonts;
        }
        // 讓 `place_edits` 重建輸入框的字型
        r.font_dpi = 0.0;
    });
    measure_fail();
    place_edits(hwnd);
    invalidate_cue_edits();
}

/// 用現在的字型量失敗訊息的行數。
fn measure_fail() {
    with_res(|r| with_app(|a| a.measure_fail(&r.fonts)));
}

// ---------- 檢查更新 ----------

/// 在背景查詢有沒有新版本，查完用 `WM_UPDATE` 通知。視窗關閉時不等這條執行緒。
fn start_update_check(hwnd: HWND, manual: bool) {
    if !with_app(|a| a.begin_update_check(manual)).unwrap_or(false) {
        return;
    }
    let file = with_res(|r| r.update_json.clone()).flatten();
    let hwnd_raw = hwnd.0 as usize;
    let spawned = std::thread::Builder::new().spawn(move || {
        let current = env!("CARGO_PKG_VERSION");
        let result = match file {
            Some(path) => update::check_file(&path, current),
            None => update::check(current),
        };
        if let Ok(mut slot) = UPDATE_INBOX.lock() {
            *slot = Some(result);
        }
        // SAFETY: 視窗已經關掉的話 PostMessage 只會失敗，不會出事
        unsafe {
            let _ = PostMessageW(Some(HWND(hwnd_raw as _)), WM_UPDATE, WPARAM(0), LPARAM(0));
        }
    });
    if spawned.is_err() {
        with_app(|a| a.finish_update_check(Err(CheckError::Network(0))));
    }
    invalidate(hwnd);
}

/// 現在要自動檢查時，先把這次的時間寫入設定檔。傳回有沒有寫入成功。
fn claim_auto_check(store: &Store, now: u64) -> bool {
    store.load().update_check_due(now) && store.update(|s| s.last_update_check = Some(now)).is_ok()
}

/// 視窗顯示之後的自動檢查。
fn auto_check(hwnd: HWND) {
    let Some(store) = with_res(|r| r.store.clone()).flatten() else {
        return;
    };
    let Ok(now) = SystemTime::now().duration_since(UNIX_EPOCH) else {
        return;
    };
    if claim_auto_check(&store, now.as_secs()) {
        // 更新面板剛查到已是最新版本時，這次的檢查仍然要顯示結果
        let manual = with_app(|a| a.update == UpdateState::Latest).unwrap_or(false);
        start_update_check(hwnd, manual);
    }
}

/// 更新面板關閉之後，執行延後的自動檢查。
fn run_deferred_check(hwnd: HWND) {
    if with_app(|a| a.update_panel.is_some()).unwrap_or(true) {
        return;
    }
    let deferred = with_res(|r| std::mem::take(&mut r.check_deferred)).unwrap_or(false);
    if deferred {
        auto_check(hwnd);
    }
}

/// 儲存自動檢查的開關。沒有設定檔時視為失敗。
fn save_auto_update(store: Option<&Store>, on: bool) -> bool {
    store.is_some_and(|s| s.update(|s| s.auto_update = on).is_ok())
}

/// 切換「自動檢查更新」並儲存。儲存失敗時恢復原本的狀態。打開時不立即檢查。
fn toggle_auto_update() {
    let Some(on) = with_app(|a| {
        let on = !a.auto_update;
        a.set_auto_update(on);
        on
    }) else {
        return;
    };
    let store = with_res(|r| r.store.clone()).flatten();
    let saved = save_auto_update(store.as_ref(), on);
    with_app(|a| {
        if !saved {
            a.set_auto_update(!on);
        }
        a.save_failed = !saved;
        a.open_failed = false;
    });
}

/// 用瀏覽器開啟新版本的下載頁。網址只使用 [`update::download_url`] 傳回的值。
fn open_download(hwnd: HWND) {
    let url = with_app(|a| {
        a.open_failed = false;
        match &a.update {
            UpdateState::Newer(v) => update::download_url(v),
            _ => None,
        }
    })
    .flatten();
    open_page(hwnd, url);
}

/// 用瀏覽器開啟下載頁。沒有網址時不處理。
fn open_page(hwnd: HWND, url: Option<String>) {
    let Some(url) = url else {
        return;
    };
    // SAFETY: 兩個字串在呼叫期間都有效
    let result = unsafe {
        ShellExecuteW(
            Some(hwnd),
            w!("open"),
            &HSTRING::from(url),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    // 傳回值小於或等於 32 代表失敗
    if result.0 as usize <= 32 {
        with_app(|a| a.open_download_failed());
    }
}

// ---------- 安裝更新 ----------

/// 按下「更新」或「再試一次」：重新確認可以安裝，再開始背景工作。
fn start_update_job(hwnd: HWND) {
    let scope = update::can_install();
    let Some(job) = with_app(|a| a.start_update(scope)).flatten() else {
        return;
    };
    let file = with_res(|r| r.update_json.clone()).flatten();
    let hwnd_raw = hwnd.0 as usize;
    let id = job.id;
    let spawned = update::start(job.control, job.version, job.scope, file, move |event| {
        if let Ok(mut slot) = JOB_INBOX.lock() {
            slot.push((id, event));
        }
        // SAFETY: 視窗已經關掉的話 PostMessage 只會失敗，不會出事
        unsafe {
            let _ = PostMessageW(Some(HWND(hwnd_raw as _)), WM_JOB, WPARAM(0), LPARAM(0));
        }
    });
    if spawned.is_err() {
        with_app(|a| a.update_event(id, update::Event::Failed(update::Failure::Install)));
    }
}

/// 處理背景工作的事件。更新程式啟動之後關閉視窗。
fn handle_job_events(hwnd: HWND) {
    let events = JOB_INBOX
        .lock()
        .map(|mut slot| std::mem::take(&mut *slot))
        .unwrap_or_default();
    for (id, event) in events {
        if with_app(|a| a.update_event(id, event)).unwrap_or(false) {
            // 不經過 `WM_CLOSE`，因為「正在啟動」時它會被忽略
            // SAFETY: hwnd 是本程式的視窗；這裡沒有借用狀態
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            return;
        }
    }
    invalidate(hwnd);
    run_deferred_check(hwnd);
}

// ---------- 拖放和掃描 ----------

/// 拖進來或選到的東西是哪一種。
#[derive(Debug, PartialEq, Eq)]
enum Dropped {
    Folder(PathBuf),
    Config(PathBuf),
    /// 設定檔，來源資料夾改用使用者選擇的位置
    ConfigAt {
        config: PathBuf,
        source: PathBuf,
    },
    Other,
}

/// 背景讀取的結果。
enum LoadResult {
    /// 裝箱是因為它比另一個變體大很多
    Done(Box<Loaded>),
    /// 設定檔讀取成功，但是它記錄的來源資料夾不存在
    SourceMissing { config: PathBuf, source: PathBuf },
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
fn load(target: Dropped, lang: Lang) -> LoadResult {
    let result = match target {
        Dropped::Folder(p) => builder::scan(&p)
            .map(|s| (s, None))
            .map_err(|e| builder::build_message(&e, lang)),
        Dropped::Config(p) => return load_config(p, None, lang),
        Dropped::ConfigAt { config, source } => return load_config(config, Some(source), lang),
        Dropped::Other => Err(texts::DROP_REJECTED.get(lang).to_string()),
    };
    LoadResult::Done(Box::new(Loaded { result }))
}

/// 讀設定檔再掃描來源資料夾。`source` 有值時用它取代設定檔記錄的資料夾。
/// 這裡不寫入設定檔，新的位置在製作安裝檔時才會儲存。
fn load_config(path: PathBuf, source: Option<PathBuf>, lang: Lang) -> LoadResult {
    let mut cfg = match builder::BuildConfig::load(&path) {
        Ok(cfg) => cfg,
        Err(e) => {
            return LoadResult::Done(Box::new(Loaded {
                result: Err(builder::config_message(&e, lang)),
            }));
        }
    };
    match source {
        Some(source) => cfg.source = source,
        None => {
            let missing = std::fs::metadata(&cfg.source)
                .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
            if missing {
                return LoadResult::SourceMissing {
                    config: path,
                    source: cfg.source,
                };
            }
        }
    }
    let result = builder::scan(&cfg.source)
        .map(|scan| (scan, Some((path, cfg))))
        .map_err(|e| builder::build_message(&e, lang));
    LoadResult::Done(Box::new(Loaded { result }))
}

/// 收下一個路徑：能用就開始背景掃描，不能用就顯示紅字。
fn begin(hwnd: HWND, path: PathBuf) {
    // 更新面板開著時不能換頁
    if with_app(|a| a.update_panel.is_some()).unwrap_or(false) {
        return;
    }
    let target = classify(&path);
    let Some(lang) = with_app(|a| a.lang) else {
        return;
    };
    if target == Dropped::Other {
        with_app(|a| a.reject(texts::DROP_REJECTED.get(lang)));
        invalidate(hwnd);
        return;
    }
    if ask_leave(hwnd, Leave::Open(path)) {
        return;
    }
    start(hwnd, target);
}

/// 換到讀取中頁，在背景讀取和掃描。
fn start(hwnd: HWND, target: Dropped) {
    let Some(lang) = with_app(|a| a.lang) else {
        return;
    };
    let name = match &target {
        Dropped::Folder(path) | Dropped::Config(path) | Dropped::ConfigAt { config: path, .. } => {
            last_name(path)
        }
        Dropped::Other => return,
    };
    if with_app(|a| a.start_loading(name)).is_none() {
        return;
    }
    fit_window(hwnd);
    place_edits(hwnd);
    invalidate(hwnd);
    let hwnd_raw = hwnd.0 as usize;
    std::thread::spawn(move || {
        let loaded = load(target, lang);
        if let Ok(mut slot) = INBOX.lock() {
            *slot = Some(loaded);
        }
        // SAFETY: 視窗已經關掉的話 PostMessage 只會失敗，不會出事
        unsafe {
            let _ = PostMessageW(Some(HWND(hwnd_raw as _)), WM_LOADED, WPARAM(0), LPARAM(0));
        }
    });
}

/// 路徑的最後一段名稱。沒有名稱時（例如磁碟機根目錄）用整個路徑。
fn last_name(path: &Path) -> String {
    path.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// 「變更資料夾」：選一個資料夾，在背景掃描，填寫的資料保留。取消時什麼都不變。
fn change_folder(hwnd: HWND, lang: Lang) {
    let Some(current) = with_app(|a| a.source.as_ref().map(|s| s.source.clone())).flatten() else {
        return;
    };
    let Some(path) = dialog::pick_folder(hwnd, lang, current.parent()) else {
        return;
    };
    // 對話框開著時會處理訊息，所以要重新確認畫面還是原本那一個資料夾的填資料頁
    let unchanged = with_app(|a| {
        a.page == Page::Form
            && a.discard.is_none()
            && a.source.as_ref().is_some_and(|s| s.source == current)
    })
    .unwrap_or(false);
    if !unchanged || with_app(|a| a.begin_change(last_name(&path))).is_none() {
        return;
    }
    fit_window(hwnd);
    place_edits(hwnd);
    invalidate(hwnd);
    let hwnd_raw = hwnd.0 as usize;
    std::thread::spawn(move || {
        let result = builder::scan(&path).map_err(|e| builder::build_message(&e, lang));
        if let Ok(mut slot) = CHANGE_INBOX.lock() {
            *slot = Some(result);
        }
        // SAFETY: 視窗已經關掉的話 PostMessage 只會失敗，不會出事
        unsafe {
            let _ = PostMessageW(Some(HWND(hwnd_raw as _)), WM_CHANGED, WPARAM(0), LPARAM(0));
        }
    });
}

/// 設定檔記錄的資料夾不存在：讓使用者選 App 目前所在的資料夾，再重新開啟設定檔。
/// 取消時停在歡迎頁，錯誤訊息保留。
fn pick_missing_source(hwnd: HWND) {
    let Some(config) = MISSING_SOURCE.lock().ok().and_then(|mut slot| slot.take()) else {
        return;
    };
    let on_welcome = || {
        with_app(|a| a.page == Page::Empty && !a.settings_open && a.update_panel.is_none())
            .unwrap_or(false)
    };
    let Some(lang) = with_app(|a| a.lang).filter(|_| on_welcome()) else {
        return;
    };
    let Some(source) = dialog::pick_folder(hwnd, lang, config.parent()) else {
        return;
    };
    // 對話框開著時會處理訊息，畫面可能已經換頁
    if on_welcome() {
        start(hwnd, Dropped::ConfigAt { config, source });
    }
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

/// 建立跟視窗大小和 DPI 綁在一起的畫圖資源。圖片之後需要時才建立。
pub(crate) fn make_gfx(
    d2d: &ID2D1Factory,
    hwnd: HWND,
    dpi: f32,
    round: &ID2D1StrokeStyle,
) -> Result<Gfx> {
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
    unsafe {
        d2d.CreateHwndRenderTarget(&props, &hprops).and_then(|rt| {
            // 之後畫的座標都是 DIP，由 Direct2D 縮放
            rt.SetDpi(dpi, dpi);
            let rt2: ID2D1RenderTarget = rt.cast()?;
            let brush = rt2.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?;
            Ok(Gfx {
                rt,
                brush,
                round: round.clone(),
                icon: None,
                icon_ver: None,
                stage: None,
                stage_ver: None,
                logo: None,
                logo_small: None,
                stock: None,
                recent: Vec::new(),
                recent_ver: None,
                edit_images: Default::default(),
            })
        })
    }
}

/// 完成頁的勾使用的線：兩端和轉角都是圓的。
pub(crate) fn make_round(d2d: &ID2D1Factory) -> Result<ID2D1StrokeStyle> {
    // SAFETY: 一般 COM 呼叫
    unsafe {
        d2d.CreateStrokeStyle(
            &D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                ..Default::default()
            },
            None,
        )
    }
}

fn render(hwnd: HWND) {
    let Some((dpi, scrolling, imaged, on_form)) = with_app(|a| {
        // 紅字出現或消失會改變捲動區的高度
        a.clamp_scroll();
        (a.dpi, a.scrolling(), a.edits_imaged(), a.page == Page::Form)
    }) else {
        return;
    };
    // 所有會改變預覽的操作都會重畫，所以只在這裡判斷要不要新的預覽
    with_res(|r| {
        if let Some(req) = with_app(|a| a.stage_request()).flatten() {
            r.stage.request(req);
        }
    });
    let ready = with_res(|r| {
        if r.gfx.is_none() {
            r.gfx = make_gfx(&r.d2d, hwnd, dpi, &r.round).ok();
        }
        r.gfx.is_some()
    })
    .unwrap_or(false);
    if !ready {
        return;
    }
    let imaging = with_res(|r| r.imaging).unwrap_or(false);
    // 停下來的這一格仍然用圖片畫好，之後才放回系統的輸入框
    let stopping = imaging && !imaged && on_form;
    let images = (imaged || stopping).then(|| capture_edits(dpi)).flatten();
    if !stopping {
        // 警示顯示時不可以放回輸入框，擷取失敗就直接隱藏。只是在捲動時改用移動輸入框
        if imaged && (images.is_some() || !scrolling) {
            if !imaging {
                hide_edit_text();
            }
        } else {
            // 包含擷取失敗時改用移動輸入框的方式
            with_res(|r| r.imaging = false);
            place_edits(hwnd);
        }
    }
    with_res(|r| {
        let Some(g) = r.gfx.as_mut() else {
            return;
        };
        g.edit_images = Default::default();
        if let Some(images) = &images {
            for (slot, image) in g.edit_images.iter_mut().zip(images) {
                *slot = image.as_ref().and_then(|i| i.to_d2d(&g.rt, dpi));
            }
        }
    });
    with_res(|r| {
        if r.gfx.is_none() {
            return;
        }
        let g = r.gfx.as_mut().unwrap();
        // 預覽內容換了就重做圖（跟 DPI 有關，所以放在畫圖資源裡）
        let ver = with_app(|a| (a.preview_version, a.icon_side())).unwrap_or((0, 0));
        if g.icon_ver != Some(ver) {
            let src = with_app(|a| a.preview_source()).unwrap_or(PreviewSource::Nothing);
            g.icon = icon_bitmap(&r.wic, g, dpi, ver.1, src);
            g.icon_ver = Some(ver);
        }
        let ver = with_app(|a| a.stage.version).unwrap_or(0);
        if g.stage_ver != Some(ver) {
            g.stage = with_app(|a| {
                let shot = a.stage.shot.as_ref()?;
                stage_page::bitmap(&g.rt, shot, dpi)
            })
            .flatten();
            g.stage_ver = Some(ver);
        }
        if with_app(|a| a.page == Page::Empty).unwrap_or(false) {
            welcome_bitmaps(&r.wic, g, dpi);
        }
        let g = &*g;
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
    if stopping {
        with_res(|r| r.imaging = false);
        place_edits(hwnd);
    }
}

/// 擷取到的一個輸入框的內容。
struct Capture {
    w: i32,
    h: i32,
    pixels: Vec<u32>,
}

impl Capture {
    fn to_d2d(&self, rt: &ID2D1HwndRenderTarget, dpi: f32) -> Option<ID2D1Bitmap> {
        let size = D2D_SIZE_U {
            width: self.w as u32,
            height: self.h as u32,
        };
        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                // GDI 不寫透明度
                alphaMode: D2D1_ALPHA_MODE_IGNORE,
            },
            dpiX: dpi,
            dpiY: dpi,
        };
        // SAFETY: pixels 有 w*h 個像素，一列 w*4 位元組，呼叫期間有效
        unsafe {
            rt.CreateBitmap(
                size,
                Some(self.pixels.as_ptr().cast()),
                self.w as u32 * 4,
                &props,
            )
        }
        .ok()
    }
}

/// 請輸入框把完整的內容畫到記憶體。任何一個失敗就回傳 `None`。
/// 輸入框會回頭問顏色和字型，呼叫時不能借著狀態。
fn capture_edits(dpi: f32) -> Option<[Option<Capture>; EDIT_COUNT]> {
    let boxes = with_app(|a| a.edit_boxes())?;
    let edits = with_res(|r| r.edits)?;
    let px = |v: f32| (v * dpi / 96.0).round() as i32;
    let mut out: [Option<Capture>; EDIT_COUNT] = Default::default();
    for ((e, r), slot) in edits.iter().zip(boxes).zip(&mut out) {
        if let Some(r) = r {
            *slot = Some(capture(*e, px(r.right - r.left), px(r.bottom - r.top))?);
        }
    }
    Some(out)
}

fn capture(e: HWND, w: i32, h: i32) -> Option<Capture> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            // 負值是由上往下排
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: DC 和點陣圖由本函式建立，用完刪除；bits 指向 w*h 個像素，刪除前複製出來
    unsafe {
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return None;
        }
        let mut bits = std::ptr::null_mut();
        let Ok(bmp) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(dc);
            return None;
        };
        let old = SelectObject(dc, bmp.into());
        SendMessageW(
            e,
            WM_PRINTCLIENT,
            Some(WPARAM(dc.0 as usize)),
            Some(LPARAM((PRF_CLIENT | PRF_ERASEBKGND) as isize)),
        );
        let _ = GdiFlush();
        let pixels = std::slice::from_raw_parts(bits as *const u32, (w * h) as usize).to_vec();
        SelectObject(dc, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(dc);
        Some(Capture { w, h, pixels })
    }
}

/// 開始用圖片畫：輸入框的區域設為空的，位置和焦點都不變。不要求重畫，畫面由接下來的一格蓋掉。
fn hide_edit_text() {
    let Some(edits) = with_res(|r| {
        r.imaging = true;
        r.placed = [None; EDIT_COUNT];
        r.edits
    }) else {
        return;
    };
    for e in edits {
        set_clip(e, 0, Some((0, 0)), false);
    }
}

/// 把預覽的 PNG（或 Windows 一般的程式圖示）縮成剛好邊長 `side` DIP 的圖。
fn icon_bitmap(
    wic: &IWICImagingFactory,
    g: &Gfx,
    dpi: f32,
    side: u32,
    src: PreviewSource,
) -> Option<ID2D1Bitmap> {
    let rt: ID2D1RenderTarget = g.rt.cast().ok()?;
    let bmp = match src {
        PreviewSource::Nothing => return None,
        PreviewSource::Png(bytes) => image::png(wic, &bytes),
        PreviewSource::Stock => None,
    }
    .or_else(|| image::stock_icon(wic, SIID_APPLICATION))?;
    // 換成螢幕上的像素，從原圖直接縮到剛好的大小才銳利
    let px = (side as f32 * dpi / 96.0).round() as u32;
    image::to_d2d(wic, &rt, &bmp, px, dpi).ok()
}

/// 歡迎頁用的圖：Dew 的圖示做一次，清單的圖示在內容換了才重做。
fn welcome_bitmaps(wic: &IWICImagingFactory, g: &mut Gfx, dpi: f32) {
    let Ok(rt) = g.rt.cast::<ID2D1RenderTarget>() else {
        return;
    };
    let scaled = |src, side| welcome::scaled(wic, &rt, &src, side, dpi).ok();
    if g.logo.is_none() {
        g.logo = welcome::logo(wic).and_then(|b| scaled(b, welcome::LOGO_D));
    }
    if g.logo_small.is_none() {
        g.logo_small = welcome::logo(wic).and_then(|b| scaled(b, update_panel::LOGO_D));
    }
    if g.stock.is_none() {
        g.stock = image::stock_icon(wic, SIID_APPLICATION).and_then(|b| scaled(b, welcome::ICON_D));
    }
    let ver = with_app(|a| a.recent_version).unwrap_or(0);
    if g.recent_ver != Some(ver) {
        let icons = with_app(|a| a.recent.iter().map(|r| r.icon.clone()).collect::<Vec<_>>())
            .unwrap_or_default();
        g.recent = icons
            .into_iter()
            .map(|png| {
                png.and_then(|p| image::png(wic, &p))
                    .and_then(|b| scaled(b, welcome::ICON_D))
            })
            .collect();
        g.recent_ver = Some(ver);
    }
}

fn invalidate(hwnd: HWND) {
    // SAFETY: 本視窗
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

/// 標題列跟著深淺色。
pub(crate) fn set_dark_titlebar(hwnd: HWND, dark: bool) {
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

// ---------- 系統輸入框 ----------

fn colorref(c: D2D1_COLOR_F) -> COLORREF {
    let ch = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    COLORREF(ch(c.r) | (ch(c.g) << 8) | (ch(c.b) << 16))
}

/// 輸入框的顏色跟著深淺色走。
fn apply_theme(dark: bool) {
    let t = if dark { DARK } else { LIGHT };
    // SAFETY: 一般 GDI 呼叫；舊的刷子換掉後才刪
    unsafe {
        let brush = CreateSolidBrush(colorref(t.box_bg));
        let old = EDIT_STYLE
            .with(|s| s.replace((brush.0 as isize, colorref(t.text).0, colorref(t.box_bg).0)));
        if old.0 != 0 {
            let _ = DeleteObject(HGDIOBJ(old.0 as _));
        }
    }
    let sub = colorref(t.sub).0;
    let lang = with_app(|a| a.lang);
    CUE_STYLE.with(|c| {
        let old = c.get();
        c.set((sub, lang.unwrap_or(old.1)));
    });
    let edits = with_res(|r| r.edits).unwrap_or_default();
    for e in edits.into_iter().filter(|e| !e.0.is_null()) {
        // SAFETY: e 是本視窗的子視窗
        unsafe {
            let _ = InvalidateRect(Some(e), None, true);
        }
    }
}

/// 輸入框用的字型，大小跟著 DPI。
fn make_font(family: &str, dpi: f32) -> HFONT {
    let mut lf = LOGFONTW {
        lfHeight: -((13.0 * dpi / 96.0).round() as i32),
        lfWeight: 400,
        lfQuality: CLEARTYPE_QUALITY,
        ..Default::default()
    };
    for (d, c) in lf.lfFaceName.iter_mut().zip(family.encode_utf16()) {
        *d = c;
    }
    // SAFETY: lf 是本函式擁有的、已填好
    unsafe { CreateFontIndirectW(&lf) }
}

fn edit_text(e: HWND) -> String {
    // SAFETY: e 是本視窗的子視窗；buf 的長度就是傳進去的長度，多留一格放結尾的 0
    unsafe {
        let n = GetWindowTextLengthW(e);
        let mut buf = vec![0u16; n.max(0) as usize + 1];
        let got = GetWindowTextW(e, &mut buf);
        String::from_utf16_lossy(&buf[..got.max(0) as usize])
    }
}

/// 必填欄位的輸入框使用的子類別編號。
const REQUIRED_SUBCLASS: usize = 1;

/// 必填欄位的輸入框：沒有內容時，在系統畫完之後畫出「必填」（任務單 218）。
///
/// 這裡不借用狀態。輸入框有沒有內容直接問系統原本的程序，顏色和語言放在 [`CUE_STYLE`]。
unsafe extern "system" fn required_wndproc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    // SAFETY: hwnd 是本程式的輸入框，訊息原樣轉交
    unsafe {
        if msg == WM_NCDESTROY {
            let _ = RemoveWindowSubclass(hwnd, Some(required_wndproc), REQUIRED_SUBCLASS);
            return DefSubclassProc(hwnd, msg, wp, lp);
        }
        let result = DefSubclassProc(hwnd, msg, wp, lp);
        // 用 `DefSubclassProc` 問長度。`GetWindowTextLengthW` 會再進到這個程序
        let empty = || DefSubclassProc(hwnd, WM_GETTEXTLENGTH, WPARAM(0), LPARAM(0)).0 == 0;
        if msg == WM_PAINT && empty() {
            let _ = HideCaret(Some(hwnd));
            let hdc = GetDC(Some(hwnd));
            if !hdc.is_invalid() {
                draw_required_cue(hwnd, hdc);
                let _ = ReleaseDC(Some(hwnd), hdc);
            }
            let _ = ShowCaret(Some(hwnd));
        }
        // 捲動和警示開著時擷取圖片，文字畫在指定的 DC
        if msg == WM_PRINTCLIENT && empty() {
            draw_required_cue(hwnd, HDC(wp.0 as _));
        }
        result
    }
}

/// 在必填欄位的輸入框中畫「必填」，起點和輸入的文字相同。呼叫端確認輸入框是空的。
fn draw_required_cue(hwnd: HWND, hdc: HDC) {
    let (_, lang) = CUE_STYLE.with(Cell::get);
    draw_cue(
        hwnd,
        hdc,
        texts::REQUIRED.get(lang),
        DT_LEFT | DT_TOP | DT_SINGLELINE | DT_NOPREFIX,
    );
}

/// 編號 5（可開啟的檔案類型）輸入框的視窗程序：空的時候在系統畫完之後補上範例文字。
extern "system" fn file_types_wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let old = FILE_TYPES_OLD_PROC.with(Cell::get);
    // SAFETY: old 是替換前系統給的視窗程序，訊息原樣轉交
    let result = unsafe { CallWindowProcW(old, hwnd, msg, wp, lp) };
    if msg == WM_PAINT {
        // SAFETY: hwnd 是本程式的輸入框；繪製前後都成對還原 caret 和 DC
        unsafe {
            if GetWindowTextLengthW(hwnd) == 0 {
                let _ = HideCaret(Some(hwnd));
                let hdc = GetDC(Some(hwnd));
                if !hdc.is_invalid() {
                    draw_file_types_cue(hwnd, hdc);
                    let _ = ReleaseDC(Some(hwnd), hdc);
                }
                let _ = ShowCaret(Some(hwnd));
            }
        }
    }
    // 捲動中擷取圖片時，範例文字畫在指定的 DC
    // SAFETY: hwnd 是本程式的輸入框
    if msg == WM_PRINTCLIENT && unsafe { GetWindowTextLengthW(hwnd) } == 0 {
        draw_file_types_cue(hwnd, HDC(wp.0 as _));
    }
    result
}

/// 在編號 5 輸入框的格式矩形內畫範例文字。呼叫端確認輸入框是空的。
fn draw_file_types_cue(hwnd: HWND, hdc: HDC) {
    let (_, lang) = CUE_STYLE.with(Cell::get);
    draw_cue(
        hwnd,
        hdc,
        texts::FILE_TYPES_EXAMPLE.get(lang),
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
}

/// 在輸入框的格式矩形內，用輸入框的字型和次要文字的顏色畫一行字。
fn draw_cue(hwnd: HWND, hdc: HDC, text: &str, format: DRAW_TEXT_FORMAT) {
    let (color, _) = CUE_STYLE.with(Cell::get);
    // SAFETY: hwnd 是本程式的輸入框；選入的字型用完都還原
    unsafe {
        let font = HFONT(SendMessageW(hwnd, WM_GETFONT, None, None).0 as _);
        let old_font = if font.is_invalid() {
            None
        } else {
            Some(SelectObject(hdc, HGDIOBJ(font.0)))
        };
        let _ = SetBkMode(hdc, TRANSPARENT);
        SetTextColor(hdc, COLORREF(color));
        let mut rc = RECT::default();
        let _ = SendMessageW(
            hwnd,
            EM_GETRECT,
            None,
            Some(LPARAM(&mut rc as *mut RECT as isize)),
        );
        let mut text: Vec<u16> = text.encode_utf16().collect();
        DrawTextW(hdc, &mut text, &mut rc, format);
        if let Some(old) = old_font {
            SelectObject(hdc, old);
        }
    }
}

/// 換語言時重畫輸入框，自己畫的範例文字和「必填」才會跟著換。
fn invalidate_cue_edits() {
    let edits = with_res(|r| r.edits).unwrap_or_default();
    for edit in edits.into_iter().filter(|e| !e.0.is_null()) {
        // SAFETY: edit 是本視窗的子視窗
        unsafe {
            let _ = InvalidateRect(Some(edit), None, true);
        }
    }
}

/// 輸入框只在填資料頁出現，位置對齊自己畫的框；前 4 個在「程式」分頁，第 5 個和第 6 個在
/// 「進階」分頁。
/// DPI 變了字型也跟著換。藏起有焦點的輸入框之前先把焦點移走，不然會留著焦點框。
fn place_edits(hwnd: HWND) {
    let Some((dpi, scrolling, imaged, boxes, scroll, area)) = with_app(|a| {
        (
            a.dpi,
            a.scrolling(),
            a.edits_imaged(),
            a.edit_boxes(),
            a.scroll_x(),
            a.scroll_area_h(),
        )
    }) else {
        return;
    };
    let Some((edits, family, font_dpi)) = with_res(|r| (r.edits, r.fonts.family, r.font_dpi))
    else {
        return;
    };
    if (font_dpi - dpi).abs() > f32::EPSILON {
        let new = make_font(family, dpi);
        for e in edits {
            // SAFETY: e 是本視窗的子視窗；字型在換掉之前都不會刪
            unsafe {
                SendMessageW(e, WM_SETFONT, Some(WPARAM(new.0 as usize)), Some(LPARAM(1)));
            }
        }
        if let Some(old) = with_res(|r| {
            r.font_dpi = dpi;
            std::mem::replace(&mut r.font, new)
        }) {
            // SAFETY: 輸入框已經改用新字型
            unsafe {
                let _ = DeleteObject(old.into());
            }
        }
    }
    // 用圖片畫的期間，輸入框的區域是空的。捲動中輸入框留在原位，停下來之後才移動。警示
    // 顯示時視窗大小和 DPI 可能改變，擷取的圖片需要新的大小，所以仍然要移動，區域維持空的
    if imaged && with_res(|r| r.imaging).unwrap_or(false) {
        if !scrolling {
            let px = |v: f32| (v * dpi / 96.0).round() as i32;
            let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS;
            for (e, r) in edits.iter().zip(boxes) {
                if let Some(r) = r {
                    let (w, h) = (px(r.right - r.left), px(r.bottom - r.top));
                    // SAFETY: e 是本視窗的子視窗
                    let _ = unsafe {
                        SetWindowPos(*e, None, px(r.left), px(r.top) - px(scroll), w, h, flags)
                    };
                }
            }
        }
        return;
    }
    let Some(old) = with_res(|r| {
        r.imaging = false;
        r.placed
    }) else {
        return;
    };
    let px = |v: f32| (v * dpi / 96.0).round() as i32;
    let (scroll_px, area_px) = (px(scroll), px(area));
    let places: [Place; EDIT_COUNT] = std::array::from_fn(|i| {
        let show = boxes[i].is_some();
        let r = boxes[i].unwrap_or_default();
        let (y, h) = (px(r.top) - scroll_px, px(r.bottom - r.top));
        let top = (-y).clamp(0, h);
        let bottom = (area_px - y).clamp(top, h);
        // 只有一部分在捲動區內時裁切成可見的部分。不可以隱藏，隱藏會失去焦點
        let scrollable = scroll_px > 0 || y + h > area_px;
        Place {
            show,
            x: px(r.left),
            y,
            w: px(r.right - r.left),
            h,
            clip: (show && scrollable && (top, bottom) != (0, h)).then_some((top, bottom)),
        }
    });
    let moved = |i: usize| {
        old[i].is_none_or(|o| {
            let n = places[i];
            (o.x, o.y, o.w, o.h) != (n.x, n.y, n.w, n.h)
        })
    };
    // 位置不明（`None`）的輸入框區域已經是空的，或還沒有顯示過
    // SAFETY: edits 都是本視窗的子視窗；先移走焦點再藏起來
    unsafe {
        for (i, e) in edits.iter().enumerate() {
            if !places[i].show && GetFocus() == *e {
                let _ = SetFocus(Some(hwnd));
            }
            // 移動之前區域是空的，才不會看到沒有裁切的文字
            if moved(i) && old[i].is_some() {
                set_clip(*e, places[i].w, Some((0, 0)), false);
            }
        }
        // 一次移動全部的輸入框
        let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS;
        let mut batch = BeginDeferWindowPos(EDIT_COUNT as i32).ok();
        for (i, e) in edits.iter().enumerate() {
            let p = places[i];
            let Some(current) = batch.filter(|_| moved(i)) else {
                continue;
            };
            batch = DeferWindowPos(current, *e, None, p.x, p.y, p.w, p.h, flags).ok();
        }
        if batch.is_none_or(|b| EndDeferWindowPos(b).is_err()) {
            for (i, e) in edits.iter().enumerate() {
                let p = places[i];
                if moved(i) {
                    let _ = SetWindowPos(*e, None, p.x, p.y, p.w, p.h, flags);
                }
            }
        }
        for (i, e) in edits.iter().enumerate() {
            let p = places[i];
            if old[i] == Some(p) {
                continue;
            }
            set_clip(*e, p.w, p.clip, true);
            let _ = ShowWindow(*e, if p.show { SW_SHOW } else { SW_HIDE });
            // 和視窗內容在同一格畫好
            let _ = RedrawWindow(
                Some(*e),
                None,
                None,
                RDW_INVALIDATE | RDW_ERASE | RDW_UPDATENOW,
            );
        }
    }
    with_res(|r| r.placed = places.map(Some));
}

/// 設定輸入框可見的部分，`None` 是全部可見。
fn set_clip(e: HWND, w: i32, clip: Option<(i32, i32)>, redraw: bool) {
    // SAFETY: e 是本視窗的子視窗；區域設定成功之後由系統管理，失敗時自己刪除
    unsafe {
        let region = clip.map(|(top, bottom)| CreateRectRgn(0, top, w, bottom));
        if SetWindowRgn(e, region, redraw) == 0
            && let Some(region) = region
        {
            let _ = DeleteObject(region.into());
        }
    }
}

/// 捲動位置改變之後立刻重畫，輸入框在畫的時候一起處理。
fn redraw_scroll(hwnd: HWND) {
    invalidate(hwnd);
    // SAFETY: 本視窗
    unsafe {
        let _ = UpdateWindow(hwnd);
    }
}

/// 系統設定的滾輪每格距離。一行是 32 DIP。
fn wheel_notch() -> f32 {
    let mut lines: u32 = 3;
    // SAFETY: 這個參數寫入一個 u32
    let read = unsafe {
        SystemParametersInfoW(
            SPI_GETWHEELSCROLLLINES,
            0,
            Some(&mut lines as *mut u32 as _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    match read {
        Err(_) => 3.0 * 32.0,
        // 一次一頁。`App::wheel` 限制在一頁以內
        Ok(()) if lines == WHEEL_PAGESCROLL => f32::MAX,
        Ok(()) => lines as f32 * 32.0,
    }
}

/// 滑鼠滾輪。按住 Ctrl 時不處理。回傳有沒有處理。
fn on_wheel(hwnd: HWND, wp: WPARAM) -> bool {
    // MK_CONTROL
    if wp.0 & 0x0008 != 0 {
        return false;
    }
    let delta = ((wp.0 >> 16) & 0xffff) as u16 as i16 as f32;
    let notch = wheel_notch();
    if !with_app(|a| a.wheel(delta, notch)).unwrap_or(false) {
        return false;
    }
    // 減少動態時位置已經改變
    redraw_scroll(hwnd);
    true
}

/// 把狀態裡的字填進輸入框（字一樣的不碰，免得游標跳走）。
/// 填的時候輸入框會回頭通知，所以不能在借著狀態時做。
fn sync_edits(hwnd: HWND) {
    let Some(texts) = with_app(|a| std::array::from_fn::<_, EDIT_COUNT, _>(|i| a.field_text(i)))
    else {
        return;
    };
    let Some(edits) = with_res(|r| r.edits) else {
        return;
    };
    for (e, text) in edits.iter().zip(texts) {
        if edit_text(*e) != text {
            // SAFETY: e 是本視窗的子視窗；字串活到呼叫結束
            unsafe {
                let _ = SetWindowTextW(*e, &HSTRING::from(text));
            }
        }
    }
    invalidate(hwnd);
}

// ---------- 動作 ----------

/// 製作安裝檔：問存在哪裡（手測可以用 `--out` 跳過），換到製作中頁，開背景執行緒做。
fn make_installer(hwnd: HWND) {
    let Some((Some(req), lang)) = with_app(|a| (a.prepare_make(), a.lang)) else {
        return;
    };
    let test_out = with_res(|r| r.test_out.clone()).flatten();
    let Some(out) = test_out.or_else(|| dialog::pick_save(hwnd, &req.file_name, &req.dir, lang))
    else {
        return;
    };
    if discard_open() {
        return;
    }
    let out = std::path::absolute(&out).unwrap_or(out);
    with_app(|a| a.begin_build(req.config.clone(), req.version.clone()));
    let cancel = Arc::new(AtomicBool::new(false));
    with_res(|r| r.cancel = cancel.clone());
    fit_window(hwnd);
    // 輸入框要藏起來（有焦點的先移走）
    place_edits(hwnd);
    invalidate(hwnd);

    PROG_DONE.store(0, Ordering::Relaxed);
    PROG_TOTAL.store(0, Ordering::Relaxed);
    let store = with_res(|r| r.store.clone()).flatten();
    let hwnd_raw = hwnd.0 as usize;
    std::thread::spawn(move || {
        let post = |msg: u32| {
            // SAFETY: 視窗已經關掉的話 PostMessage 只會失敗，不會出事
            unsafe {
                let _ = PostMessageW(Some(HWND(hwnd_raw as _)), msg, WPARAM(0), LPARAM(0));
            }
        };
        // 跟上次送的差不到 0.5% 就不送，免得訊息塞滿
        let mut last_sent = -1.0f64;
        let result = make::run(
            &req.config,
            &req.version,
            &out,
            &make::stub(),
            &mut |p| {
                PROG_DONE.store(p.done_bytes, Ordering::Relaxed);
                PROG_TOTAL.store(p.total_bytes, Ordering::Relaxed);
                let frac = if p.total_bytes == 0 {
                    0.0
                } else {
                    p.done_bytes as f64 / p.total_bytes as f64
                };
                if frac - last_sent >= 0.005 || (frac >= 1.0 && last_sent < 1.0) {
                    last_sent = frac;
                    post(WM_PROGRESS);
                }
            },
            lang,
            &cancel,
        );
        if let Ok(built) = &result
            && let Some(config) = &built.config
        {
            remember(store.as_ref(), config, &req.config.name);
        }
        if let Ok(mut slot) = BUILT_INBOX.lock() {
            *slot = Some(result);
        }
        post(WM_BUILT);
    });
}

/// 在檔案總管打開資料夾並選取這個檔案。
fn reveal(path: &Path) {
    let wide = HSTRING::from(path.as_os_str());
    let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
    // SAFETY: wide 活到呼叫結束；pidl 是系統配的，用完 ILFree
    unsafe {
        if SHParseDisplayName(PCWSTR(wide.as_ptr()), None, &mut pidl, 0, None).is_ok()
            && !pidl.is_null()
        {
            let _ = SHOpenFolderAndSelectItems(pidl, None, 0);
            ILFree(Some(pidl));
        }
    }
}

/// 點到或按鍵觸發的動作。對話框和選單開著時會處理訊息，所以呼叫時不能借著狀態。
fn do_action(hwnd: HWND, hit: Hit) {
    let Some(lang) = with_app(|a| a.lang) else {
        return;
    };
    match hit {
        Hit::PickFolder => {
            if let Some(path) = dialog::pick_folder(hwnd, lang, None) {
                begin(hwnd, path);
            }
        }
        Hit::ChangeFolder => change_folder(hwnd, lang),
        Hit::PickConfig => {
            if let Some(path) = dialog::pick_config(hwnd, lang) {
                begin(hwnd, path);
            }
        }
        Hit::Round => {
            with_app(|a| a.toggle_round());
            request_preview(hwnd);
        }
        Hit::Desktop => {
            with_app(|a| a.toggle_desktop());
        }
        Hit::ScopeMachine => {
            with_app(|a| a.toggle_scope_machine());
        }
        Hit::ScopeChangeable => {
            with_app(|a| a.toggle_scope_changeable());
        }
        Hit::IconPng => {
            if let Some(path) = dialog::pick_png(hwnd, lang)
                && !discard_open()
            {
                with_app(|a| a.set_png_icon(&path));
                request_preview(hwnd);
            }
        }
        Hit::IconExe => {
            with_app(|a| a.use_exe_icon());
            request_preview(hwnd);
        }
        Hit::MainExe => pick_main(hwnd),
        Hit::PathExe => pick_path(hwnd),
        Hit::Tab(tab) => {
            with_app(|a| a.set_tab(tab, false));
            show_tab(hwnd);
        }
        Hit::Make => make_installer(hwnd),
        Hit::Reset => {
            if !ask_leave(hwnd, Leave::Back) {
                leave_now(hwnd, Leave::Back);
            }
        }
        // 製作完成時設定檔已經儲存，所以不詢問
        Hit::Again => leave_now(hwnd, Leave::Back),
        Hit::DiscardCancel => cancel_discard(hwnd),
        Hit::Discard => {
            if let Some(leave) = with_app(|a| a.confirm_discard()).flatten() {
                leave_now(hwnd, leave);
                // 視窗可能已經銷毀
                // SAFETY: 只查詢視窗是否存在
                if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
                    return;
                }
            }
        }
        Hit::Settings => {
            with_app(|a| a.open_settings());
        }
        Hit::Done | Hit::Backdrop => {
            with_app(|a| a.close_settings(false));
        }
        Hit::Language => pick_language(hwnd),
        Hit::AutoUpdate => toggle_auto_update(),
        Hit::CheckUpdate => start_update_check(hwnd, true),
        Hit::Download => {
            // 只有歡迎頁會在可以直接安裝時出現這個項目
            if with_app(|a| a.can_install.is_some()).unwrap_or(false) {
                with_app(|a| a.open_settings_for_update());
            } else {
                open_download(hwnd);
            }
        }
        Hit::UpdateNow | Hit::UpdateRetry => start_update_job(hwnd),
        Hit::UpdateCancel => {
            with_app(|a| a.cancel_update(false));
        }
        Hit::UpdateClose => {
            with_app(|a| a.close_update(false));
        }
        Hit::UpdatePage => open_page(hwnd, update::download_url(env!("CARGO_PKG_VERSION"))),
        Hit::Recent(i) => open_recent(hwnd, i),
        Hit::Reveal => {
            if let Some(path) = with_app(|a| a.built_path()).flatten() {
                reveal(&path);
            }
        }
        Hit::StageBackground
        | Hit::StageDark
        | Hit::StageUninstall
        | Hit::StageAspect
        | Hit::StageArrow => pick_stage(hwnd, hit, lang),
        Hit::StageInstallView | Hit::StageUninstallView => {
            with_app(|a| a.set_uninstall_view(hit == Hit::StageUninstallView));
        }
        Hit::StageLightView | Hit::StageDarkView => {
            with_app(|a| a.set_dark_view(hit == Hit::StageDarkView));
        }
        Hit::CopyError => {
            // 剪貼簿確實寫入成功才顯示「已複製」。失敗時不顯示任何畫面
            if let Some(text) = with_app(|a| a.copy_text()).flatten()
                && ui::clipboard::set_text(hwnd, &text).is_ok()
            {
                with_app(|a| a.copied());
                invalidate(hwnd);
            }
        }
        Hit::BuildCancel => {
            if with_app(|a| a.request_cancel()) == Some(true) {
                with_res(|r| r.cancel.store(true, Ordering::Relaxed));
            }
            invalidate(hwnd);
        }
        Hit::Back => {
            with_app(|a| a.back());
            fit_window(hwnd);
            place_edits(hwnd);
        }
    }
    invalidate(hwnd);
    run_deferred_check(hwnd);
}

/// 警示是否開著。系統的對話框和選單開著時仍然可以要求關閉視窗，所以它們關閉之後要先
/// 檢查，不可以在警示後面套用選擇。
fn discard_open() -> bool {
    with_app(|a| a.discard.is_some()).unwrap_or(false)
}

/// 讓有焦點的輸入框完成輸入法的組字，組字中的文字才會算在變更裡，也不會遺失。
fn finish_composition() {
    let Some(edits) = with_res(|r| r.edits) else {
        return;
    };
    // SAFETY: 取得目前焦點
    let focus = unsafe { GetFocus() };
    if !edits.contains(&focus) {
        return;
    }
    // 完成組字會同步通知主視窗，所以呼叫時不能借著狀態
    // SAFETY: focus 是本視窗的輸入框；取得的輸入法內容用完就釋放
    unsafe {
        let context = ImmGetContext(focus);
        if !context.is_invalid() {
            let _ = ImmNotifyIME(context, NI_COMPOSITIONSTR, CPS_COMPLETE, 0);
            let _ = ImmReleaseContext(focus, context);
        }
    }
}

/// 要執行會清除資料的動作。需要先詢問時開啟警示並傳回 `true`。
fn ask_leave(hwnd: HWND, leave: Leave) -> bool {
    finish_composition();
    let edits = with_res(|r| r.edits).unwrap_or_default();
    // SAFETY: 取得目前焦點
    let focus = unsafe { GetFocus() };
    let stop = match edits.iter().position(|e| !e.0.is_null() && *e == focus) {
        Some(i) => Some(Stop::Edit(i)),
        None => with_app(|a| a.kfocus).flatten().map(Stop::Btn),
    };
    if !with_app(|a| a.ask_discard(leave, stop)).unwrap_or(false) {
        return false;
    }
    // SAFETY: hwnd 是本程式的視窗。這些呼叫會同步送訊息回來，這裡沒有借用狀態
    unsafe {
        // 最小化時看不到警示
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        // 拖曳捲動條時滑鼠仍然被抓著
        if GetCapture() == hwnd {
            let _ = ReleaseCapture();
        }
        let _ = SetFocus(Some(hwnd));
    }
    invalidate(hwnd);
    true
}

/// 按「取消」或 Esc：關閉警示，焦點回到開啟之前的位置。
fn cancel_discard(hwnd: HWND) {
    if let Some(Stop::Edit(i)) = with_app(|a| a.cancel_discard()).flatten()
        && let Some(edit) = with_res(|r| r.edits[i])
    {
        // SAFETY: edit 是本視窗的輸入框。不重新選取，原本的選取範圍保留
        unsafe {
            let _ = SetFocus(Some(edit));
        }
    }
    invalidate(hwnd);
}

/// 執行會清除資料的動作。呼叫端已經確認不需要詢問，或使用者已經確認。
fn leave_now(hwnd: HWND, leave: Leave) {
    match leave {
        Leave::Back => {
            with_app(|a| a.reset());
            // 剛才開啟或製作的設定檔要出現在清單裡
            refresh_recent(hwnd);
            fit_window(hwnd);
            place_edits(hwnd);
        }
        Leave::Close => {
            if with_app(|a| a.block_close()).unwrap_or(false) {
                invalidate(hwnd);
                return;
            }
            // SAFETY: hwnd 是本程式的視窗
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
        }
        Leave::Open(path) => {
            // 等待確認期間檔案可能已經改變，所以重新判斷
            let target = classify(&path);
            if target == Dropped::Other {
                with_app(|a| a.reject(texts::DROP_REJECTED.get(a.lang)));
                invalidate(hwnd);
            } else {
                start(hwnd, target);
            }
        }
    }
}

/// 切換分頁之後重新擺放輸入框並立刻重畫，輸入框和畫面才會在同一格更換。藏起有焦點的
/// 輸入框時，`place_edits` 把焦點交回主視窗。
fn show_tab(hwnd: HWND) {
    place_edits(hwnd);
    redraw_scroll(hwnd);
}

/// 是不是停在填資料頁的「安裝畫面」分頁，而且沒有警示蓋在上面。
fn on_stage_tab() -> bool {
    with_app(|a| a.takes_stage_drop()).unwrap_or(false)
}

/// 「安裝畫面」的五個下拉選單。選單和對話方塊開著時會處理訊息，所以呼叫時不能借著狀態，
/// 關閉之後要重新確認仍然在這個分頁。
fn pick_stage(hwnd: HWND, hit: Hit, lang: Lang) {
    let Some(Some((menu, dpi))) = with_app(|a| Some((a.stage_menu(hit)?, a.dpi))) else {
        return;
    };
    let Some((_, field)) = stage_page::layout().into_iter().find(|(h, _)| *h == hit) else {
        return;
    };
    let anchor = menu_anchor(hwnd, hit, field);
    let labels: Vec<&str> = menu.items.iter().map(|(label, _)| label.as_str()).collect();
    let Some(picked) = popup_menu(hwnd, anchor, dpi, &labels, Some(menu.checked)) else {
        return;
    };
    if !on_stage_tab() {
        return;
    }
    match menu.items.get(picked).map(|(_, action)| action.clone()) {
        Some(MenuAction::Set(choice)) => {
            with_app(|a| a.choose_stage(choice, false));
        }
        Some(MenuAction::Pick(target)) => {
            if let Some(path) = dialog::pick_picture(hwnd, lang, target.png_only())
                && on_stage_tab()
            {
                with_app(|a| a.choose_stage(target.choice(path), true));
            }
        }
        None => {}
    }
}

/// 鍵盤：Tab／Shift+Tab 依序走過輸入框和自己畫的元件；空白鍵按下有焦點的元件；
/// Enter 按有焦點的按鈕（下拉也是），其他情況等於按主要按鈕；Alt+↓ 打開下拉；
/// Esc 在完成頁等於「製作另一個」。填資料頁的左右方向鍵在分頁列上切換分頁，Ctrl+Tab 和
/// Ctrl+Shift+Tab 在任何焦點上都切換分頁。
/// 輸入框會自己吃掉這些鍵，所以在訊息送出去之前先看。回傳 `true` 就是處理掉了。
fn handle_key(hwnd: HWND, msg: &MSG) -> bool {
    // 滾輪訊息會傳給輸入框，所以也要在送出去之前先看
    if msg.message == WM_MOUSEWHEEL {
        let ours = msg.hwnd == hwnd || with_res(|r| r.edits.contains(&msg.hwnd)).unwrap_or(false);
        return ours && on_wheel(hwnd, msg.wParam);
    }
    if msg.message != WM_KEYDOWN && msg.message != WM_SYSKEYDOWN {
        return false;
    }
    let key = VIRTUAL_KEY(msg.wParam.0 as u16);
    if !matches!(
        key,
        VK_TAB
            | VK_RETURN
            | VK_ESCAPE
            | VK_SPACE
            | VK_LEFT
            | VK_RIGHT
            | VK_UP
            | VK_DOWN
            | VK_A
            | VK_PRIOR
            | VK_NEXT
            | VK_HOME
            | VK_END
            | VK_C
    ) {
        return false;
    }
    let Some(edits) = with_res(|r| r.edits) else {
        return false;
    };
    // 只管自己的視窗和上面的輸入框
    if msg.hwnd != hwnd && !edits.contains(&msg.hwnd) {
        return false;
    }
    // SAFETY: 讀按鍵狀態
    let down = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) < 0 };
    let alt = down(VK_MENU);
    // 系統的單行輸入框不認 Ctrl+A：自己全選。這裡回 true 就不會送 TranslateMessage，
    // 所以不會產生 WM_CHAR 0x01，也就不會叮一聲
    // Esc 等於警示的「取消」
    if key == VK_ESCAPE && discard_open() {
        cancel_discard(hwnd);
        return true;
    }
    if key == VK_A {
        if !discard_open() && down(VK_CONTROL) && !alt && edits.contains(&msg.hwnd) {
            // SAFETY: msg.hwnd 是本視窗的輸入框（上面檢查過）
            unsafe {
                SendMessageW(msg.hwnd, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
            }
            return true;
        }
        return false;
    }
    if key == VK_TAB && down(VK_CONTROL) && !alt {
        let handled = with_app(|a| a.cycle_tab(down(VK_SHIFT))).unwrap_or(false);
        if handled {
            show_tab(hwnd);
        }
        return handled;
    }
    // 失敗頁的 Ctrl+C 和「複製」相同
    if key == VK_C {
        let failed = with_app(|a| a.page == Page::Failed).unwrap_or(false);
        if failed && !discard_open() && down(VK_CONTROL) && !alt {
            do_action(hwnd, Hit::CopyError);
            return true;
        }
        return false;
    }
    // Alt 只有 Alt+↓ 要管；其他 Ctrl 的組合鍵都不碰
    if down(VK_CONTROL) || (alt && key != VK_DOWN) {
        return false;
    }
    let in_edit = edits.contains(&msg.hwnd);
    let Some((page, kfocus)) = with_app(|a| (a.page, a.kfocus)) else {
        return false;
    };
    match key {
        VK_TAB => {
            // SAFETY: 取得目前焦點
            let focus = unsafe { GetFocus() };
            let cur = match edits.iter().position(|e| *e == focus) {
                Some(i) => Some(Stop::Edit(i)),
                None => kfocus.map(Stop::Btn),
            };
            let shift = down(VK_SHIFT);
            let Some(next) = with_app(|a| a.next_stop(cur, shift)).flatten() else {
                return false;
            };
            with_app(|a| a.reveal_stop(next));
            redraw_scroll(hwnd);
            match next {
                Stop::Edit(i) => {
                    with_app(|a| a.kfocus = None);
                    // SAFETY: 都是本視窗的輸入框；換過去順便全選，打字會直接蓋掉
                    unsafe {
                        let _ = SetFocus(Some(edits[i]));
                        SendMessageW(edits[i], EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
                    }
                }
                Stop::Btn(h) => {
                    with_app(|a| a.kfocus = Some(h));
                    // SAFETY: 本視窗；焦點交回視窗本身，輸入框會收到失去焦點
                    unsafe {
                        let _ = SetFocus(Some(hwnd));
                    }
                }
            }
            invalidate(hwnd);
            true
        }
        VK_HOME | VK_END => {
            // 輸入框裡的 Home、End 是移動游標。失敗頁沒有輸入框
            let how = if key == VK_HOME {
                FailScroll::Top
            } else {
                FailScroll::Bottom
            };
            let handled = page == Page::Failed && with_app(|a| a.scroll_fail(how)).unwrap_or(false);
            if handled {
                invalidate(hwnd);
            }
            handled
        }
        VK_PRIOR | VK_NEXT if page == Page::Failed => {
            let how = if key == VK_PRIOR {
                FailScroll::PageUp
            } else {
                FailScroll::PageDown
            };
            let handled = with_app(|a| a.scroll_fail(how)).unwrap_or(false);
            if handled {
                invalidate(hwnd);
            }
            handled
        }
        VK_PRIOR | VK_NEXT => {
            let handled = with_app(|a| a.page_scroll(key == VK_PRIOR)).unwrap_or(false);
            redraw_scroll(hwnd);
            handled
        }
        VK_SPACE => {
            // 輸入框裡的空白是打字
            let Some(h) = kfocus.filter(|_| !in_edit) else {
                return false;
            };
            if h == Hit::Done {
                with_app(|a| a.close_settings(true));
                invalidate(hwnd);
            } else if with_app(|a| a.enabled(h)).unwrap_or(false) {
                do_action(hwnd, h);
            }
            true
        }
        VK_LEFT | VK_RIGHT => {
            // 輸入框裡的左右方向鍵是移動游標
            let handled = !in_edit && with_app(|a| a.arrow_tab(key == VK_LEFT)).unwrap_or(false);
            if handled {
                show_tab(hwnd);
            }
            handled
        }
        VK_UP | VK_DOWN => {
            let how = if key == VK_UP {
                FailScroll::Up
            } else {
                FailScroll::Down
            };
            if !alt && page == Page::Failed && with_app(|a| a.scroll_fail(how)).unwrap_or(false) {
                invalidate(hwnd);
                return true;
            }
            if !alt && !in_edit && with_app(|a| a.arrow(key == VK_UP)).unwrap_or(false) {
                invalidate(hwnd);
                return true;
            }
            match kfocus {
                Some(
                    h @ (Hit::MainExe
                    | Hit::PathExe
                    | Hit::Language
                    | Hit::StageBackground
                    | Hit::StageDark
                    | Hit::StageUninstall
                    | Hit::StageAspect
                    | Hit::StageArrow),
                ) if alt && key == VK_DOWN && !in_edit => {
                    do_action(hwnd, h);
                    true
                }
                _ => false,
            }
        }
        VK_RETURN => {
            // 焦點在下拉或一般按鈕上，Enter 就是按它；在開關上或沒有焦點，按主要按鈕
            let hit = with_app(|a| match a.kfocus {
                Some(h) if !h.is_switch() && !in_edit && a.enabled(h) => Some(h),
                _ => a.primary().filter(|h| a.enabled(*h)),
            })
            .flatten();
            if hit == Some(Hit::Done) {
                with_app(|a| a.close_settings(true));
                invalidate(hwnd);
            } else if let Some(h) = hit {
                do_action(hwnd, h);
            }
            // 輸入框裡按 Enter 沒事做也不要讓它嗶一聲
            hit.is_some() || in_edit
        }
        _ => {
            if with_app(|a| a.escape_update()).unwrap_or(false) {
                invalidate(hwnd);
                run_deferred_check(hwnd);
                true
            } else if with_app(|a| a.settings_open).unwrap_or(false) {
                with_app(|a| a.close_settings(true));
                invalidate(hwnd);
                true
            } else if page == Page::Working {
                do_action(hwnd, Hit::BuildCancel);
                true
            } else if page == Page::Done {
                do_action(hwnd, Hit::Again);
                true
            } else {
                false
            }
        }
    }
}

/// 在背景算預覽（套圓角要一點時間），算好用 `WM_ICON` 通知。
fn request_preview(hwnd: HWND) {
    let Some((Some(req), lang)) = with_app(|a| (a.preview_request(), a.lang)) else {
        invalidate(hwnd);
        return;
    };
    let hwnd_raw = hwnd.0 as usize;
    std::thread::spawn(move || {
        let result = builder::icon_png(&req.source, &req.main, &req.icon, req.round)
            .map_err(|e| builder::build_message(&e, lang));
        if let Ok(mut slot) = ICON_INBOX.lock() {
            // 只收比手上的新（或一樣新）的
            if slot.as_ref().is_none_or(|(g, _)| *g <= req.gen_id) {
                *slot = Some((req.gen_id, result));
            }
        }
        // SAFETY: 視窗已經關掉的話 PostMessage 只會失敗，不會出事
        unsafe {
            let _ = PostMessageW(Some(HWND(hwnd_raw as _)), WM_ICON, WPARAM(0), LPARAM(0));
        }
    });
}

/// 點主程式的框：用系統選單列出所有 exe。
fn pick_main(hwnd: HWND) {
    let Some((exes, cur, dpi)) = with_app(|a| {
        let exes = a
            .source
            .as_ref()
            .map(|s| s.exes.clone())
            .unwrap_or_default();
        let cur = a
            .form
            .as_ref()
            .and_then(|f| exes.iter().position(|e| *e == f.main));
        (exes, cur, a.dpi)
    }) else {
        return;
    };
    if exes.is_empty() {
        return;
    }
    let labels: Vec<&str> = exes.iter().map(String::as_str).collect();
    let anchor = menu_anchor(hwnd, Hit::MainExe, field_box(MAIN_Y));
    if let Some(picked) = popup_menu(hwnd, anchor, dpi, &labels, cur)
        && !discard_open()
    {
        with_app(|a| a.choose_main(picked));
        sync_edits(hwnd);
        request_preview(hwnd);
    }
}

/// 點「加入 PATH 的執行檔」的框：用系統選單列出「無」和所有 exe。
fn pick_path(hwnd: HWND) {
    let Some((exes, chosen, lang, dpi)) = with_app(|a| {
        let exes = a
            .source
            .as_ref()
            .map(|s| s.exes.clone())
            .unwrap_or_default();
        let chosen = a
            .form
            .as_ref()
            .and_then(|f| f.path_exe().map(str::to_string));
        (exes, chosen, a.lang, a.dpi)
    }) else {
        return;
    };
    if exes.is_empty() && chosen.is_none() {
        return;
    }
    // 目前的值不在清單裡時不勾選任何項目
    let cur = match &chosen {
        None => Some(0),
        Some(c) => exes.iter().position(|e| e == c).map(|i| i + 1),
    };
    let labels: Vec<&str> = std::iter::once(texts::PATH_NONE.get(lang))
        .chain(exes.iter().map(String::as_str))
        .collect();
    let anchor = menu_anchor(hwnd, Hit::PathExe, path_box());
    if let Some(picked) = popup_menu(hwnd, anchor, dpi, &labels, cur)
        && !discard_open()
    {
        with_app(|a| a.choose_path(picked));
    }
}

/// 開啟選單之前讓欄位完整可見，回傳欄位在視窗裡目前的位置。`r` 是未捲動的位置。
fn menu_anchor(hwnd: HWND, hit: Hit, r: D2D_RECT_F) -> D2D_RECT_F {
    let scroll = with_app(|a| {
        a.reveal_now(Stop::Btn(hit));
        a.scroll_x()
    })
    .unwrap_or(0.0);
    redraw_scroll(hwnd);
    D2D_RECT_F {
        top: r.top - scroll,
        bottom: r.bottom - scroll,
        ..r
    }
}

/// 在欄位 `anchor` 下面開系統選單，`cur` 那一項打勾。回傳選了第幾個。
/// 選單開著時會處理訊息，所以呼叫的人不能借著狀態。
fn popup_menu(
    hwnd: HWND,
    anchor: D2D_RECT_F,
    dpi: f32,
    labels: &[&str],
    cur: Option<usize>,
) -> Option<usize> {
    // SAFETY: 選單是本函式建立、用完就刪；字串活到 AppendMenuW 結束
    let picked = unsafe {
        let menu = CreatePopupMenu().ok()?;
        for (i, label) in labels.iter().enumerate() {
            let flags = if Some(i) == cur {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING
            };
            // 系統選單把單一個 `&` 當成快速鍵標記，寫兩個才會顯示出來
            let label = HSTRING::from(label.replace('&', "&&"));
            let _ = AppendMenuW(menu, flags, i + 1, &label);
        }
        let mut pt = POINT {
            x: (anchor.left * dpi / 96.0).round() as i32,
            y: (anchor.bottom * dpi / 96.0).round() as i32 + 2,
        };
        let _ = ClientToScreen(hwnd, &mut pt);
        let id = TrackPopupMenuEx(
            menu,
            (TPM_RETURNCMD | TPM_LEFTALIGN).0,
            pt.x,
            pt.y,
            hwnd,
            None,
        );
        let _ = DestroyMenu(menu);
        id.0 as usize
    };
    picked.checked_sub(1)
}

/// 捲動中按下滑鼠：停在目前的位置並放回輸入框。按在輸入框上時把這次按下轉交給它，
/// 回傳 `true`。
fn press_on_scrolling(hwnd: HWND, wp: WPARAM, lp: LPARAM) -> bool {
    let halted = with_app(|a| {
        let (x, y) = dip(lp, a.dpi);
        a.halt_scroll(x, y)
    })
    .unwrap_or(false);
    if !halted {
        return false;
    }
    redraw_scroll(hwnd);
    let Some(i) = with_app(|a| {
        let (x, y) = dip(lp, a.dpi);
        a.edit_at(x, y)
    })
    .flatten() else {
        return false;
    };
    let Some(edit) = with_res(|r| r.edits[i]) else {
        return false;
    };
    let mut pt = [POINT {
        x: (lp.0 & 0xffff) as i16 as i32,
        y: ((lp.0 >> 16) & 0xffff) as i16 as i32,
    }];
    // SAFETY: 兩個都是本程式的視窗；pt 是本函式擁有的
    unsafe {
        MapWindowPoints(Some(hwnd), Some(edit), &mut pt);
        let at = ((pt[0].y as u16 as u32) << 16) | pt[0].x as u16 as u32;
        SendMessageW(edit, WM_LBUTTONDOWN, Some(wp), Some(LPARAM(at as isize)));
    }
    true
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
            if press_on_scrolling(hwnd, wp, lp) {
                return LRESULT(0);
            }
            let grab = with_app(|a| {
                let (x, y) = dip(lp, a.dpi);
                a.mouse_down(x, y);
                a.dragging_bar()
            });
            if let Some(on_bar) = grab {
                // SAFETY: 本視窗；點到空白處就把焦點從輸入框拿回來，拖曳捲動條時保留焦點
                unsafe {
                    SetCapture(hwnd);
                    if !on_bar {
                        let _ = SetFocus(Some(hwnd));
                    }
                }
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
        WM_MOUSEWHEEL => {
            on_wheel(hwnd, wp);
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
            // 對話框和選單開著時會處理訊息，所以要在 with_app 外面做
            if let Some(hit) = clicked {
                do_action(hwnd, hit);
            }
            invalidate(hwnd);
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
            // 「安裝畫面」分頁把資料夾和設定檔以外的項目當作背景圖或解除安裝畫面的背景圖。
            // 不能使用時由預覽的結果顯示錯誤
            if on_stage_tab()
                && let Some(path) = &first
                && classify(path) == Dropped::Other
            {
                with_app(|a| a.drop_on_stage(path.clone()));
                invalidate(hwnd);
            }
            // 讀取中不收新的
            else if with_app(|a| a.accepts_input()).unwrap_or(false)
                && let Some(path) = first
            {
                begin(hwnd, path);
            }
            LRESULT(0)
        }
        WM_LOADED => {
            let loaded = INBOX.lock().ok().and_then(|mut slot| slot.take());
            let mut missing = None;
            let loaded = loaded.map(|result| match result {
                LoadResult::Done(l) => *l,
                LoadResult::SourceMissing { config, source } => {
                    missing = Some(config);
                    let lang = with_app(|a| a.lang).unwrap_or(Lang::En);
                    let name = last_name(&source);
                    Loaded {
                        result: Err(texts::SOURCE_MISSING.fill(lang, &[("p", &name)])),
                    }
                }
            });
            if let Some(l) = loaded {
                // 從設定檔開啟成功的才記到最近使用的清單
                if let Ok((_, Some((path, cfg)))) = &l.result {
                    let store = with_res(|r| r.store.clone()).flatten();
                    remember(store.as_ref(), path, &cfg.name);
                }
                with_app(|a| a.finish_loading(l));
                fit_window(hwnd);
                sync_edits(hwnd);
                place_edits(hwnd);
                request_preview(hwnd);
            }
            invalidate(hwnd);
            if let Some(config) = missing
                && let Ok(mut slot) = MISSING_SOURCE.lock()
            {
                *slot = Some(config);
                drop(slot);
                // 先把歡迎頁和錯誤訊息畫出來，再開對話框
                // SAFETY: 本視窗；這裡沒有借用狀態
                unsafe {
                    let _ = UpdateWindow(hwnd);
                    let _ = PostMessageW(Some(hwnd), WM_PICK_SOURCE, WPARAM(0), LPARAM(0));
                }
            }
            LRESULT(0)
        }
        WM_PICK_SOURCE => {
            pick_missing_source(hwnd);
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_CHANGED => {
            let done = CHANGE_INBOX.lock().ok().and_then(|mut slot| slot.take());
            if let Some(result) = done {
                with_app(|a| a.finish_change(result));
                fit_window(hwnd);
                sync_edits(hwnd);
                place_edits(hwnd);
                request_preview(hwnd);
            }
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_ICON => {
            let done = ICON_INBOX.lock().ok().and_then(|mut slot| slot.take());
            if let Some((gen_id, result)) = done {
                with_app(|a| a.finish_preview(gen_id, result));
            }
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_STAGE => {
            let done = STAGE_INBOX.lock().ok().and_then(|mut slot| slot.take());
            if let Some((gen_id, result)) = done {
                with_app(|a| a.finish_stage(gen_id, result));
            }
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_PROGRESS => {
            let (done, total) = (
                PROG_DONE.load(Ordering::Relaxed),
                PROG_TOTAL.load(Ordering::Relaxed),
            );
            with_app(|a| a.progress(done, total));
            LRESULT(0)
        }
        WM_BUILT => {
            let result = BUILT_INBOX.lock().ok().and_then(|mut slot| slot.take());
            if let Some(r) = result {
                let page = with_app(|a| {
                    a.build_finished(r);
                    a.page
                });
                if page == Some(Page::Failed) {
                    measure_fail();
                }
                // 取消之後回到填資料頁，視窗高度和輸入框要跟著換回來
                if page == Some(Page::Form) {
                    fit_window(hwnd);
                    place_edits(hwnd);
                }
            }
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_RECENT_ICON => {
            let done = RECENT_INBOX
                .lock()
                .map(|mut slot| std::mem::take(&mut *slot))
                .unwrap_or_default();
            let current = RECENT_GEN.load(Ordering::Relaxed);
            for (generation, path, icon) in done {
                if generation == current {
                    with_app(|a| a.set_recent_icon(&path, icon));
                }
            }
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_UPDATE => {
            let done = UPDATE_INBOX.lock().ok().and_then(|mut slot| slot.take());
            if let Some(result) = done {
                with_app(|a| a.finish_update_check(result));
            }
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_JOB => {
            handle_job_events(hwnd);
            LRESULT(0)
        }
        // 製作中不能關：硬關會留下沒做完的暫存檔
        WM_CLOSE => {
            if with_app(|a| a.block_close()).unwrap_or(false) {
                invalidate(hwnd);
                return LRESULT(0);
            }
            // 有變更時先詢問。關機和登出使用 `WM_QUERYENDSESSION`，不受影響
            if ask_leave(hwnd, Leave::Close) {
                return LRESULT(0);
            }
            // SAFETY: 其他處理交給系統
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        WM_COMMAND => {
            let id = wp.0 & 0xffff;
            let code = ((wp.0 >> 16) & 0xffff) as u32;
            if (EDIT_ID..EDIT_ID + EDIT_COUNT).contains(&id) {
                let i = id - EDIT_ID;
                // 輸入框改字、失去焦點都會馬上回頭通知；這時狀態可能正被借著，借不到就略過
                match code {
                    EN_SETFOCUS => {
                        with_app(|a| {
                            a.focus_field = Some(i);
                            a.kfocus = None;
                        });
                    }
                    EN_KILLFOCUS => {
                        with_app(|a| {
                            if a.focus_field == Some(i) {
                                a.focus_field = None;
                            }
                        });
                    }
                    EN_CHANGE => {
                        let edit = with_res(|r| r.edits[i]);
                        if let Some(edit) = edit {
                            let text = edit_text(edit);
                            // 程式填入的文字和狀態相同，只有使用者輸入的才需要捲動到可見
                            let typed = with_app(|a| a.field_text(i) != text).unwrap_or(false);
                            // SAFETY: 取得目前焦點
                            if typed && unsafe { GetFocus() } == edit {
                                with_app(|a| a.reveal_stop(Stop::Edit(i)));
                                redraw_scroll(hwnd);
                            }
                            // 打字的欄位只能是名稱、發行者、可讀 ID 會牽動別的欄位
                            let (refill, cue_changed) = with_app(|a| {
                                let was = a.required_empty(i);
                                let refill = a.user_typed(i, &text);
                                (refill, was != a.required_empty(i))
                            })
                            .unwrap_or_default();
                            if refill {
                                sync_edits(hwnd);
                            }
                            // 輸入框打字和刪字時直接畫上去，不重畫整個範圍，「必填」或舊的字會留下來
                            if cue_changed || i == EDIT_COUNT - 1 {
                                // SAFETY: edit 是本視窗的子視窗；清掉舊字才不會留著系統直接畫上去的內容
                                unsafe {
                                    let _ = InvalidateRect(Some(edit), None, true);
                                }
                            }
                        }
                    }
                    _ => {}
                }
                invalidate(hwnd);
            }
            LRESULT(0)
        }
        WM_CTLCOLOREDIT => {
            let (brush, text, bg) = EDIT_STYLE.with(Cell::get);
            if brush == 0 {
                // SAFETY: 其他處理交給系統
                return unsafe { DefWindowProcW(hwnd, msg, wp, lp) };
            }
            let hdc = HDC(wp.0 as _);
            // SAFETY: hdc 是系統給的
            unsafe {
                SetTextColor(hdc, COLORREF(text));
                SetBkColor(hdc, COLORREF(bg));
            }
            LRESULT(brush)
        }
        WM_SETTINGCHANGE => {
            // 使用者切了系統的深淺色。命令列強制的就不理
            if with_res(|r| r.forced_dark).flatten().is_none() {
                let dark = system_dark();
                with_app(|a| a.set_system_dark(dark));
                set_dark_titlebar(hwnd, dark);
                apply_theme(dark);
                invalidate(hwnd);
            }
            if wp.0 == SPI_SETWORKAREA.0 as usize {
                fit_window(hwnd);
                place_edits(hwnd);
                invalidate(hwnd);
            }
            // SAFETY: 其他處理交給系統
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        WM_DISPLAYCHANGE => {
            fit_window(hwnd);
            place_edits(hwnd);
            invalidate(hwnd);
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
            // 新螢幕的工作區可能不同
            fit_window(hwnd);
            // 輸入框跟著重新擺位置、換字型
            place_edits(hwnd);
            LRESULT(0)
        }
        WM_SIZE => {
            with_res(|r| r.gfx = None);
            // 最小化時傳來的高度是 0，忽略
            let height = ((lp.0 >> 16) & 0xffff) as i32;
            if wp.0 != SIZE_MINIMIZED as usize && height > 0 {
                with_app(|a| a.set_client_height(height));
                if with_res(|r| std::mem::take(&mut r.refit_pending)).unwrap_or(false) {
                    fit_window(hwnd);
                }
                place_edits(hwnd);
                invalidate(hwnd);
            }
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

/// 命令列傳給視窗的東西。
pub struct Options {
    /// 強制深色或淺色，`None` 就跟系統
    pub dark: Option<bool>,
    /// 手測用：開起來就當作這個路徑被拖進來
    pub open: Option<PathBuf>,
    /// 手測用：按下製作時不跳存檔對話框，直接存在這裡
    pub out: Option<PathBuf>,
    /// 介面語言的選擇
    pub choice: LangChoice,
    /// 打包工具的設定檔
    pub store: Option<Store>,
    /// 截圖和手測用：檢查更新時讀這個檔案
    pub update_json: Option<PathBuf>,
    /// 開啟視窗時要顯示的更新面板
    pub start: Option<Start>,
    /// 手測用：限制填資料頁的內容高度，大螢幕也能測試捲動
    pub max_height: Option<f32>,
}

/// 開視窗、跑到使用者關掉為止。
pub fn run(options: Options) -> Result<()> {
    // SAFETY: 一般的行程設定和 COM 初始化
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
    }
    let ran = run_inner(options);
    // 先放掉所有 COM 物件，再收掉 COM
    APP.with(|a| a.borrow_mut().take());
    if let Some(r) = RES.with(|r| r.borrow_mut().take()) {
        // SAFETY: 視窗已經關了，輸入框不會再用這個字型
        unsafe {
            let _ = DeleteObject(r.font.into());
        }
    }
    let (brush, _, _) = EDIT_STYLE.with(|s| s.replace((0, 0, 0)));
    if brush != 0 {
        // SAFETY: 視窗已經關了
        unsafe {
            let _ = DeleteObject(HGDIOBJ(brush as _));
        }
    }
    // SAFETY: 跟上面成功的 CoInitializeEx 成對，畫面用的 COM 物件都已放掉
    unsafe { CoUninitialize() };
    ran
}

fn run_inner(options: Options) -> Result<()> {
    let Options {
        dark: forced_dark,
        open,
        out: test_out,
        choice,
        store,
        update_json,
        start,
        max_height,
    } = options;
    let lang = choice.lang();
    // SAFETY: 以下都是建立視窗、COM 物件的一般呼叫
    unsafe {
        let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let fonts = Fonts::new(&dw, lang)?;
        let round = make_round(&d2d)?;
        let dark = forced_dark.unwrap_or_else(system_dark);

        let instance = GetModuleHandleW(None)?;
        let class_name = HSTRING::from(format!("{PRODUCT_NAME}Packager"));
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: PCWSTR(class_name.as_ptr()),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            // 1 是 build.rs 放進 exe 的圖示群組；拿不到就用系統預設的，不影響使用
            hIcon: LoadIconW(
                Some(instance.into()),
                PCWSTR(std::ptr::without_provenance(1)),
            )
            .unwrap_or_default(),
            ..Default::default()
        });
        // 不能拉大小、不能最大化。WS_CLIPCHILDREN：自己畫的時候不要蓋掉上面的輸入框
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        let dpi = GetDpiForSystem();
        let (w, h) = outer_size(style, dpi, H);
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
        disable_ime(hwnd);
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
        // 系統輸入框：沒有框，背景和字色在 WM_CTLCOLOREDIT 照主題給
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let font = make_font(fonts.family, real_dpi as f32);
        let mut edits = [HWND::default(); EDIT_COUNT];
        for (i, e) in edits.iter_mut().enumerate() {
            *e = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("EDIT"),
                None,
                WS_CHILD | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
                0,
                0,
                10,
                10,
                Some(hwnd),
                Some(HMENU((EDIT_ID + i) as _)),
                Some(instance.into()),
                None,
            )?;
            SendMessageW(
                *e,
                WM_SETFONT,
                Some(WPARAM(font.0 as usize)),
                Some(LPARAM(1)),
            );
            if is_required(i) {
                let _ = SetWindowSubclass(*e, Some(required_wndproc), REQUIRED_SUBCLASS, 0);
            }
            if i == EDIT_COUNT - 1 {
                // SAFETY: *e 是本程式的輸入框；替換視窗程序並保存系統原本的程序
                let prev =
                    SetWindowLongPtrW(*e, GWLP_WNDPROC, file_types_wndproc as *const () as isize);
                // SAFETY: SetWindowLongPtrW 回傳的就是原本的視窗程序
                FILE_TYPES_OLD_PROC.with(|p| p.set(std::mem::transmute::<isize, WNDPROC>(prev)));
            }
        }
        let hwnd_raw = hwnd.0 as usize;
        let stage = Stage::spawn(move |gen_id, result| {
            if let Ok(mut slot) = STAGE_INBOX.lock()
                && slot.as_ref().is_none_or(|(g, _)| *g <= gen_id)
            {
                *slot = Some((gen_id, result));
            }
            // 視窗已經關掉的話 PostMessage 只會失敗，不會出事。這裡已經在外層的 unsafe 區塊中
            let _ = PostMessageW(Some(HWND(hwnd_raw as _)), WM_STAGE, WPARAM(0), LPARAM(0));
        });
        let mut app = App::new(real_dpi as f32, dark, lang);
        app.lang_choice = choice;
        app.init_auto_update(
            store
                .as_ref()
                .map(Store::load)
                .unwrap_or_default()
                .auto_update,
        );
        app.can_install = update::can_install();
        let update_result = matches!(start, Some(Start::Result(_)));
        match start {
            Some(Start::Result(outcome)) => app.show_result(outcome),
            #[cfg(update_test)]
            Some(Start::Downloading) => app.show_downloading(),
            None => {}
        }
        APP.with(|a| *a.borrow_mut() = Some(app));
        RES.with(|r| {
            *r.borrow_mut() = Some(Res {
                d2d,
                fonts,
                dw,
                round,
                gfx: None,
                wic,
                stage,
                edits,
                font,
                font_dpi: real_dpi as f32,
                first_frame: true,
                forced_dark,
                test_out,
                cancel: Arc::default(),
                store,
                update_json,
                check_deferred: false,
                max_height,
                placed: [None; EDIT_COUNT],
                imaging: false,
                refit_pending: false,
            })
        });
        apply_theme(dark);
        place_edits(hwnd);
        refresh_recent(hwnd);
        if real_dpi != dpi {
            // 視窗出生的螢幕跟系統的主螢幕 DPI 不同：照實際的重算大小
            let (w, h) = outer_size(style, real_dpi, H);
            let _ = SetWindowPos(hwnd, None, 0, 0, w, h, SWP_NOMOVE | SWP_NOZORDER);
        }
        DragAcceptFiles(hwnd, true);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = UpdateWindow(hwnd);
        if update_result {
            // SAFETY: hwnd 是本程式的視窗
            let _ = SetForegroundWindow(hwnd);
        }
        if let Some(path) = open {
            begin(hwnd, path);
        }
        // 第一格已經畫好才檢查，不延後畫面。更新面板開著時，等它關閉之後才檢查
        with_res(|r| r.check_deferred = true);
        run_deferred_check(hwnd);

        let mut msg = MSG::default();
        loop {
            if with_app(|a| a.animating()).unwrap_or(false) {
                // 有動畫時一格一格推：螢幕剛更新完就算、就畫，再用等下一次更新的空檔處理訊息
                // （做法照空殼 window.rs；不用計時器，不然會跟螢幕更新對不齊而卡）
                let tf = ms_since_process_start();
                with_app(|a| a.step());
                render(hwnd);
                // 自己畫完了，不用再叫系統送一次 WM_PAINT
                let _ = ValidateRect(Some(hwnd), None);
                let mut n = 0;
                while (n == 0 || ms_since_process_start() - tf < MSG_BUDGET_MS)
                    && PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool()
                {
                    if msg.message == WM_QUIT {
                        return Ok(());
                    }
                    if !handle_key(hwnd, &msg) {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    n += 1;
                }
                // 用 CPU 畫時 EndDraw 不等螢幕更新，自己等，一格對齊一次
                let _ = DwmFlush();
            } else {
                if !GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    break;
                }
                if !handle_key(hwnd, &msg) {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
    }
    Ok(())
}

/// 內容區是 `W`×`height` DIP 時，整個視窗（含標題列和邊框）在這個 DPI 下的像素大小。
fn outer_size(style: WINDOW_STYLE, dpi: u32, height: f32) -> (i32, i32) {
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: (W * dpi as f32 / 96.0).round() as i32,
        bottom: (height * dpi as f32 / 96.0).round() as i32,
    };
    // SAFETY: rc 是本函式擁有的
    unsafe {
        let _ = AdjustWindowRectExForDpi(&mut rc, style, false, WINDOW_EX_STYLE(0), dpi);
    }
    (rc.right - rc.left, rc.bottom - rc.top)
}

/// 外框高度跟著現在這一頁（`page_height`）。填資料頁不超過螢幕工作區能容納的高度。
/// 左上角不動。長高後底邊超出螢幕工作區時，整個視窗往上移。結束時更新 `view_h`。
fn fit_window(hwnd: HWND) {
    // SAFETY: hwnd 是本程式的視窗
    if unsafe { IsIconic(hwnd) }.as_bool() {
        with_res(|r| r.refit_pending = true);
        return;
    }
    resize_window(hwnd);
    let mut client = RECT::default();
    // SAFETY: hwnd 是本程式的視窗，client 是本函式擁有的
    if unsafe { GetClientRect(hwnd, &mut client) }.is_ok() && client.bottom > 0 {
        with_app(|a| a.set_client_height(client.bottom));
    }
}

fn resize_window(hwnd: HWND) {
    let Some(page) = with_app(|a| a.page) else {
        return;
    };
    let max_height = with_res(|r| r.max_height).flatten();
    // SAFETY: hwnd 是本程式的視窗
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    // SAFETY: hwnd 是本程式的視窗；拿目前的外框樣式算標題列和邊框佔多少
    let style = WINDOW_STYLE(unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) } as u32);
    let mut rc = RECT::default();
    // SAFETY: hwnd 是本程式的視窗，rc 是本函式擁有的
    if unsafe { GetWindowRect(hwnd, &mut rc) }.is_err() {
        return;
    }
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: 拿本視窗所在螢幕的工作區
    let work = unsafe {
        let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(mon, &mut mi).as_bool().then_some(mi.rcWork)
    };
    let mut height = page_height(page);
    if page == Page::Form {
        if let Some(work) = work {
            let frame = outer_size(style, dpi, 0.0).1;
            let room = (work.bottom - work.top - frame) as f32 * 96.0 / dpi as f32;
            height = height.min(room);
        }
        height = height.min(max_height.unwrap_or(f32::MAX));
    }
    let (w, h) = outer_size(style, dpi, height);
    let (x, mut y) = (rc.left, rc.top);
    // 取不到工作區就不動位置
    if let Some(work) = work
        && y + h > work.bottom
    {
        y = (work.bottom - h).max(work.top);
    }
    if rc.left == x && rc.top == y && rc.right - rc.left == w && rc.bottom - rc.top == h {
        return;
    }
    // SAFETY: hwnd 是本程式的視窗，大小和位置都算好了
    unsafe {
        let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
    }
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
    fn 只有確定不存在的設定檔才移除() {
        let t = Tmp::new("gone");
        let file = t.0.join("a.dew.json");
        std::fs::write(&file, "不是 json").unwrap();
        assert!(!is_gone(&file), "讀不懂但是還在");
        assert!(is_gone(&t.0.join("沒有這個.dew.json")));
        assert!(is_gone(&t.0.join("沒有這個資料夾").join("a.dew.json")));
        // 不存在的磁碟機可能只是還沒接上
        let drive = (b'D'..=b'Z')
            .map(|c| format!("{}:\\", c as char))
            .find(|d| !Path::new(d).exists());
        if let Some(d) = drive {
            assert!(!is_gone(&Path::new(&d).join("a.dew.json")));
        }
    }

    /// 讀取的結果，不是「來源資料夾不存在」。
    fn loaded(target: Dropped) -> Loaded {
        match load(target, Lang::ZhTw) {
            LoadResult::Done(l) => *l,
            LoadResult::SourceMissing { .. } => panic!("來源資料夾不存在"),
        }
    }

    #[test]
    fn 設定檔的來源資料夾存在_不存在_指定新的位置() {
        let t = Tmp::new("source-missing");
        let old = t.0.join("app");
        std::fs::create_dir(&old).unwrap();
        std::fs::write(old.join("App.exe"), "MZ").unwrap();
        let path = t.0.join("a.dew.json");
        let cfg = builder::BuildConfig {
            readable_id: "com.example.app".into(),
            name: "App".into(),
            publisher: String::new(),
            copyright: String::new(),
            folder_name: "App".into(),
            conflict_folder_name: None,
            main_exe: "App.exe".into(),
            path_exe: None,
            desktop_shortcut: true,
            file_types: Vec::new(),
            icon: builder::IconSource::None,
            round_icon: false,
            aspect: builder::Aspect::Standard,
            background: None,
            background_dark: None,
            uninstall_background: Default::default(),
            arrow: builder::ArrowSource::Builtin,
            scope_default: payload::InstallScope::User,
            scope_locked: false,
            source: old.clone(),
        };
        cfg.save(&path).unwrap();
        let ok = loaded(Dropped::Config(path.clone())).result.unwrap();
        assert_eq!(ok.0.files.len(), 1);

        let new = t.0.join("moved");
        std::fs::rename(&old, &new).unwrap();
        let before = std::fs::read(&path).unwrap();
        let LoadResult::SourceMissing { config, source } =
            load(Dropped::Config(path.clone()), Lang::ZhTw)
        else {
            panic!("來源資料夾應該不存在");
        };
        assert_eq!(config, path);
        assert_eq!(source.file_name(), old.file_name());

        let (scan, config) = loaded(Dropped::ConfigAt {
            config: path.clone(),
            source: new.clone(),
        })
        .result
        .unwrap();
        assert_eq!(scan.source, new);
        assert_eq!(config.unwrap().1.source, new);
        assert_eq!(std::fs::read(&path).unwrap(), before, "不修改設定檔");
    }

    #[test]
    fn 掃描資料夾和壞設定檔() {
        let t = Tmp::new("load");
        let dir = t.0.join("app");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("App.exe"), "MZ").unwrap();
        let ok = loaded(Dropped::Folder(dir)).result.unwrap();
        assert_eq!(ok.0.files.len(), 1);
        assert!(ok.1.is_none());

        let bad = t.0.join("bad.json");
        std::fs::write(&bad, "不是 json").unwrap();
        let err = loaded(Dropped::Config(bad)).result.unwrap_err();
        assert!(err.contains("bad.json"), "{err}");
    }

    #[test]
    fn 自動檢查之前先寫入時間() {
        let t = Tmp::new("auto-check");
        let store = Store::at(t.0.join("settings.json"));
        assert!(!claim_auto_check(&store, 1_000_000), "預設關閉");
        assert_eq!(store.load().last_update_check, None);
        assert!(save_auto_update(Some(&store), true));
        assert!(claim_auto_check(&store, 1_000_000));
        assert_eq!(store.load().last_update_check, Some(1_000_000));
        assert!(!claim_auto_check(&store, 1_000_001), "一天內不重複");
    }

    #[test]
    fn 寫不進設定檔時不檢查也不儲存開關() {
        let t = Tmp::new("auto-check-newer");
        let store = Store::at(t.0.join("settings.json"));
        // 較新版本的格式讀得到內容但不寫入
        std::fs::write(
            t.0.join("settings.json"),
            r#"{"format":2,"auto_update":true}"#,
        )
        .unwrap();
        assert!(!claim_auto_check(&store, 1_000_000));
        assert!(!save_auto_update(Some(&store), true));
        assert!(!save_auto_update(None, true), "沒有設定檔時視為失敗");
    }
}
