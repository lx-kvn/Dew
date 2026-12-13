//! 打包工具的狀態、版面和畫畫。這裡不碰 Win32 視窗，視窗的事在 `window.rs`。
//!
//! 座標一律是 DIP（96 dpi 下的像素）。畫的時候用 `SetDpi` 讓 Direct2D 自己縮放，
//! 點擊判斷用的也是同一份 [`layout`]，不會兩邊各算一次。

use std::path::{Path, PathBuf};
use std::time::Instant;

use builder::{BuildConfig, IconSource, Scan};
use ui::color::{DARK, LIGHT, Theme};
use ui::geom::{inside, rect, wide};
use ui::spring::Spring;
use ui::system::system_reduced_motion;
use ui::text::{self, Align};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::core::Result;

use crate::form::Form;
use crate::make::Built;

/// 視窗內容的大小（DIP），照實驗 07。
pub const W: f32 = 560.0;
pub const H: f32 = 460.0;

/// 可以點的東西。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    PickFolder,
    /// 「套用圓角」開關
    Round,
    /// 換圖示…（選 PNG）
    IconPng,
    /// 用主程式的
    IconExe,
    /// 主程式下拉
    MainExe,
    Make,
    Reset,
    /// 在檔案總管中顯示做好的安裝檔
    Reveal,
    /// 再做一個（回空白頁）
    Again,
    /// 失敗頁的返回（回填資料頁）
    Back,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    /// 還沒選東西，等使用者拖進來
    Empty,
    /// 背景在掃描
    Loading,
    /// 填資料
    Form,
    /// 製作中
    Working,
    /// 做好了
    Done,
    /// 沒做成
    Failed,
}

/// 按「製作安裝檔」之後要問使用者存在哪裡所需要的東西。
pub struct MakeRequest {
    pub config: BuildConfig,
    pub version: String,
    /// 存檔對話框的預設檔名
    pub file_name: String,
    /// 存檔對話框的預設資料夾
    pub dir: PathBuf,
}

/// 背景製作的結果：做好了，或要給使用者看的錯誤訊息。
pub type MakeResult = std::result::Result<Built, String>;

/// 圖示預覽現在是什麼。算新的預覽時舊的留著，算好才換掉。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Preview {
    /// 第一次還沒算好
    Pending,
    /// 會放進安裝檔的那張 PNG
    Png(Vec<u8>),
    /// 沒有圖示
    NoIcon,
    /// 讀不了，附原因
    Failed(String),
}

/// 要背景算預覽時需要的東西。
pub struct PreviewReq {
    pub gen_id: u64,
    pub source: PathBuf,
    pub main: String,
    pub icon: IconSource,
    pub round: bool,
}

/// 畫預覽用的來源。
pub enum PreviewSource {
    Nothing,
    Png(Vec<u8>),
    /// Windows 一般的程式圖示
    Stock,
}

/// 背景掃描的結果，用信箱交給視窗。
pub struct Loaded {
    /// 成功：掃描結果，加上（從設定檔來的話）設定檔路徑和內容。失敗：要給使用者看的訊息。
    pub result: std::result::Result<(Scan, Option<(PathBuf, BuildConfig)>), String>,
}

// ---------- 版面 ----------

/// 虛線框（也是整個內容區）。
pub fn zone() -> D2D_RECT_F {
    rect(32.0, 32.0, W - 32.0, H - 56.0)
}

pub fn title_rect() -> D2D_RECT_F {
    rect(48.0, 160.0, W - 48.0, 186.0)
}

pub fn sub_rect() -> D2D_RECT_F {
    rect(48.0, 192.0, W - 48.0, 212.0)
}

/// 錯誤訊息，在虛線框下面，最多兩行。
pub fn error_rect() -> D2D_RECT_F {
    rect(32.0, 412.0, W - 32.0, 452.0)
}

/// 四個打字欄位：標籤和標籤的 y（框在標籤下面 20 DIP）。順序是名稱、版本、發行者、可讀 ID。
pub const FIELDS: [(&str, f32); 4] = [
    ("名稱", 24.0),
    ("版本", 84.0),
    ("發行者（可以不填）", 144.0),
    ("可讀 ID", 204.0),
];
pub const FIELD_X: f32 = 192.0;
pub const FIELD_R: f32 = W - 32.0;
pub const MAIN_Y: f32 = 300.0;

pub fn field_box(y: f32) -> D2D_RECT_F {
    rect(FIELD_X, y + 20.0, FIELD_R, y + 50.0)
}

/// 第 `i` 個打字欄位的系統輸入框要放的位置（DIP）：在自己畫的框裡面。
pub fn edit_rect(i: usize) -> D2D_RECT_F {
    let b = field_box(FIELDS[i].1);
    rect(b.left + 10.0, b.top + 6.0, b.right - 10.0, b.top + 24.0)
}

/// 可讀 ID 欄位下面的提示或錯誤，最多兩行。
pub fn hint_rect() -> D2D_RECT_F {
    rect(FIELD_X, 258.0, FIELD_R, 290.0)
}

pub fn preview_rect() -> D2D_RECT_F {
    rect(48.0, 32.0, 144.0, 128.0)
}

pub fn note_rect() -> D2D_RECT_F {
    rect(32.0, 132.0, 160.0, 150.0)
}

/// 開關那一整列（點哪裡都算）。
pub fn switch_row() -> D2D_RECT_F {
    rect(32.0, 160.0, 160.0, 184.0)
}

pub fn switch_track() -> D2D_RECT_F {
    rect(32.0, 160.0, 72.0, 184.0)
}

/// 填資料頁底下顯示資料夾名稱和檔案數的地方。
pub fn info_rect() -> D2D_RECT_F {
    rect(124.0, 396.0, 400.0, 432.0)
}

/// 填資料頁的紅字（預覽失敗、拖進不能用的東西），在按鈕下面。
pub fn form_error_rect() -> D2D_RECT_F {
    rect(32.0, 434.0, W - 32.0, 456.0)
}

/// 製作中、做好了兩頁共用的圖示位置。
pub fn work_icon_rect() -> D2D_RECT_F {
    rect(W / 2.0 - 48.0, 88.0, W / 2.0 + 48.0, 184.0)
}

pub fn work_title_rect() -> D2D_RECT_F {
    rect(32.0, 204.0, W - 32.0, 230.0)
}

pub fn bar_rect() -> D2D_RECT_F {
    rect(140.0, 248.0, W - 140.0, 254.0)
}

pub fn bytes_rect() -> D2D_RECT_F {
    rect(32.0, 264.0, W - 32.0, 284.0)
}

/// 製作中按關閉時顯示「做完才能關閉」的地方。
pub fn close_hint_rect() -> D2D_RECT_F {
    rect(32.0, 292.0, W - 32.0, 312.0)
}

pub fn done_file_rect() -> D2D_RECT_F {
    rect(32.0, 240.0, W - 32.0, 260.0)
}

pub fn done_size_rect() -> D2D_RECT_F {
    rect(32.0, 262.0, W - 32.0, 282.0)
}

/// 做好了之後的提醒（設定檔沒存之類），最多兩行。
pub fn done_note_rect() -> D2D_RECT_F {
    rect(48.0, 290.0, W - 48.0, 328.0)
}

/// 失敗頁的原因，最多幾行。
pub fn fail_msg_rect() -> D2D_RECT_F {
    rect(48.0, 200.0, W - 48.0, 320.0)
}

/// 這一頁上所有可以點的東西。
pub fn layout(page: Page) -> Vec<(Hit, D2D_RECT_F)> {
    match page {
        Page::Empty => vec![(
            Hit::PickFolder,
            rect(W / 2.0 - 64.0, 240.0, W / 2.0 + 64.0, 272.0),
        )],
        Page::Loading => Vec::new(),
        Page::Form => vec![
            (Hit::Round, switch_row()),
            (Hit::IconPng, rect(32.0, 196.0, 160.0, 224.0)),
            (Hit::IconExe, rect(32.0, 230.0, 160.0, 258.0)),
            (Hit::MainExe, field_box(MAIN_Y)),
            (Hit::Reset, rect(32.0, 398.0, 112.0, 430.0)),
            (Hit::Make, rect(412.0, 398.0, W - 32.0, 430.0)),
        ],
        Page::Working => Vec::new(),
        Page::Done => vec![
            (
                Hit::Again,
                rect(W / 2.0 - 128.0, 340.0, W / 2.0 - 28.0, 372.0),
            ),
            (
                Hit::Reveal,
                rect(W / 2.0 - 16.0, 340.0, W / 2.0 + 128.0, 372.0),
            ),
        ],
        Page::Failed => vec![(
            Hit::Back,
            rect(W / 2.0 - 48.0, 340.0, W / 2.0 + 48.0, 372.0),
        )],
    }
}

/// 檔案大小轉成人看的字（1024 進位）。
pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut v = bytes as f64 / 1024.0;
    let mut unit = 0;
    while v >= 1024.0 && unit < UNITS.len() - 1 {
        v /= 1024.0;
        unit += 1;
    }
    format!("{v:.1} {}", UNITS[unit])
}

// ---------- 狀態 ----------

pub struct App {
    pub dpi: f32,
    pub dark: bool,
    pub page: Page,
    /// 滑鼠停在哪個按鈕上、按下去的是哪個
    hover: Option<Hit>,
    pressed: Option<Hit>,
    /// 已經叫系統在滑鼠離開時通知
    pub tracking: bool,
    /// 紅字訊息；換頁或掃描成功就清掉
    pub error: Option<String>,
    /// 讀取中顯示的名字
    pub loading_name: String,
    /// 掃描結果
    pub source: Option<Scan>,
    /// 從設定檔來的才有
    pub config: Option<(PathBuf, BuildConfig)>,
    /// 填資料頁的欄位，掃描成功才有
    pub form: Option<Form>,
    /// 哪個打字欄位有焦點（畫藍框用）
    pub focus_field: Option<usize>,
    /// 開關的圓鈕位置（0～1）
    knob: Spring,
    last_tick: Option<Instant>,
    preview: Preview,
    /// 每次要重算預覽就加一；舊的結果回來時對不上就丟掉
    preview_gen: u64,
    /// 預覽內容換了就加一，畫圖的人看這個決定要不要重做圖
    pub preview_version: u64,
    /// 製作中這一份的設定和版本（製作中頁的標題用）
    pub pending: Option<(BuildConfig, String)>,
    /// 進度條畫的位置（0～1），追著實際進度走
    bar: Spring,
    /// 已處理和全部的位元組（製作中頁的小字）
    bytes: (u64, u64),
    /// 還有動畫在跑（開關、進度條、關閉提示）；視窗迴圈看這個決定要不要一格一格推
    moving: bool,
    /// 系統要求減少動態：動畫直接到位
    reduced: bool,
    /// 「做完才能關閉」顯示到什麼時候
    hint_until: Option<Instant>,
    /// 背景做完了，等進度條跑到底再換頁
    finishing: Option<Built>,
    built: Option<Built>,
    /// 失敗頁的訊息
    fail: Option<String>,
}

impl App {
    pub fn new(dpi: f32, dark: bool) -> Self {
        Self {
            dpi,
            dark,
            page: Page::Empty,
            hover: None,
            pressed: None,
            tracking: false,
            error: None,
            loading_name: String::new(),
            source: None,
            config: None,
            form: None,
            focus_field: None,
            knob: Spring::new(0.0, 0.25, 1.0),
            last_tick: None,
            preview: Preview::Pending,
            preview_gen: 0,
            preview_version: 0,
            pending: None,
            bar: Spring::new(0.0, 0.3, 1.0),
            bytes: (0, 0),
            moving: false,
            reduced: false,
            hint_until: None,
            finishing: None,
            built: None,
            fail: None,
        }
    }

    /// 可不可以接新的拖放或選資料夾（只有空白頁和填資料頁收）。
    pub fn accepts_input(&self) -> bool {
        matches!(self.page, Page::Empty | Page::Form)
    }

    /// 這個按鈕現在能不能按。
    pub fn enabled(&self, hit: Hit) -> bool {
        match hit {
            Hit::Make => self.form.as_ref().is_some_and(Form::can_make),
            Hit::IconExe => self
                .form
                .as_ref()
                .is_some_and(|f| f.icon != IconSource::FromMainExe),
            _ => true,
        }
    }

    pub fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        layout(self.page)
            .into_iter()
            .find(|(h, r)| self.enabled(*h) && inside(r, x, y))
            .map(|(h, _)| h)
    }

    /// 回傳畫面要不要重畫。
    pub fn mouse_move(&mut self, x: f32, y: f32) -> bool {
        let h = self.hit(x, y);
        let changed = h != self.hover;
        self.hover = h;
        changed
    }

    pub fn mouse_leave(&mut self) {
        self.hover = None;
        self.tracking = false;
    }

    /// 按下：按在按鈕上才記住，按下去的當下就會變色。
    pub fn mouse_down(&mut self, x: f32, y: f32) {
        self.pressed = self.hit(x, y);
        self.hover = self.pressed;
    }

    /// 放開：還在同一個按鈕上才算點下去。
    pub fn mouse_up(&mut self, x: f32, y: f32) -> Option<Hit> {
        let down = self.pressed.take();
        let up = self.hit(x, y);
        self.hover = up;
        if down.is_some() && down == up {
            down
        } else {
            None
        }
    }

    /// 滑鼠被搶走（跳出別的視窗）：當作取消。
    pub fn mouse_cancel(&mut self) {
        self.pressed = None;
    }

    /// 開始背景掃描，畫面換成「正在讀取…」。
    pub fn start_loading(&mut self, name: String) {
        self.page = Page::Loading;
        self.loading_name = name;
        self.error = None;
        self.hover = None;
        self.pressed = None;
        self.focus_field = None;
    }

    /// 背景掃描做完了。失敗回空白頁、顯示錯誤；成功進填資料頁。
    pub fn finish_loading(&mut self, loaded: Loaded) {
        match loaded.result {
            Ok((scan, config)) => {
                let form = Form::new(&scan, config.as_ref().map(|(_, c)| c));
                let on = if form.round_icon { 1.0 } else { 0.0 };
                self.knob = Spring::new(on, 0.25, 1.0);
                self.form = Some(form);
                self.source = Some(scan);
                self.config = config;
                self.page = Page::Form;
                self.error = None;
                self.pending = None;
                // 舊的預覽不能留到新的資料夾上
                self.preview = Preview::Pending;
                self.preview_version += 1;
            }
            Err(msg) => {
                self.clear_data();
                self.page = Page::Empty;
                self.error = Some(msg);
            }
        }
    }

    fn clear_data(&mut self) {
        self.source = None;
        self.config = None;
        self.form = None;
        self.pending = None;
        self.finishing = None;
        self.built = None;
        self.fail = None;
        self.focus_field = None;
        // 讓還在算的預覽回來時被丟掉
        self.preview_gen += 1;
    }

    /// 「重選」：回空白頁。
    pub fn reset(&mut self) {
        self.clear_data();
        self.page = Page::Empty;
        self.error = None;
        self.hover = None;
        self.pressed = None;
    }

    /// 拖進來的東西不能用：不換頁，只顯示紅字。
    pub fn reject(&mut self, msg: &str) {
        self.error = Some(msg.to_string());
    }

    // ---------- 欄位 ----------

    /// 第 `i` 個打字欄位現在該顯示的字。
    pub fn field_text(&self, i: usize) -> String {
        let Some(f) = &self.form else {
            return String::new();
        };
        match i {
            0 => f.name.clone(),
            1 => f.version.clone(),
            2 => f.publisher.clone(),
            _ => f.id.text.clone(),
        }
    }

    /// 輸入框的字變了。跟狀態裡一樣的（程式自己填的、沒真的改）直接略過。
    /// 回傳要不要把別的輸入框重填（改名稱或發行者時可讀 ID 會跟著變）。
    pub fn user_typed(&mut self, i: usize, text: &str) -> bool {
        if self.field_text(i) == text {
            return false;
        }
        let Some(f) = self.form.as_mut() else {
            return false;
        };
        let before = f.id.text.clone();
        match i {
            0 => f.set_name(text),
            1 => f.version = text.to_string(),
            2 => f.set_publisher(text),
            _ => f.id.user_edit(text),
        }
        f.id.text != before && i != 3
    }

    // ---------- 圖示 ----------

    /// 要重算預覽了：回傳背景執行緒需要的資料。主程式不在資料夾裡時不用算，直接顯示沒有圖示。
    pub fn preview_request(&mut self) -> Option<PreviewReq> {
        let f = self.form.as_ref()?;
        if f.icon == IconSource::FromMainExe && !f.main_ok {
            self.set_preview(Preview::NoIcon);
            return None;
        }
        let req = PreviewReq {
            gen_id: self.preview_gen + 1,
            source: f.source_dir().to_path_buf(),
            main: f.main.clone(),
            icon: f.icon.clone(),
            round: f.round_icon,
        };
        self.preview_gen += 1;
        Some(req)
    }

    /// 背景算好了。不是最新一次要的就丟掉。
    pub fn finish_preview(
        &mut self,
        gen_id: u64,
        result: std::result::Result<Option<Vec<u8>>, String>,
    ) {
        if gen_id != self.preview_gen || self.form.is_none() {
            return;
        }
        self.set_preview(match result {
            Ok(Some(png)) => Preview::Png(png),
            Ok(None) => Preview::NoIcon,
            Err(e) => Preview::Failed(e),
        });
    }

    fn set_preview(&mut self, p: Preview) {
        self.preview = p;
        self.preview_version += 1;
    }

    /// 畫預覽要用哪張圖。
    pub fn preview_source(&self) -> PreviewSource {
        match &self.preview {
            Preview::Pending => PreviewSource::Nothing,
            Preview::Png(b) => PreviewSource::Png(b.clone()),
            Preview::NoIcon | Preview::Failed(_) => PreviewSource::Stock,
        }
    }

    /// 開關按下去：換圓角，圓鈕開始動。
    pub fn toggle_round(&mut self) {
        let Some(f) = self.form.as_mut() else { return };
        f.round_icon = !f.round_icon;
        self.knob.target = if f.round_icon { 1.0 } else { 0.0 };
        self.kick();
        if self.reduced {
            self.knob.settle();
        }
    }

    /// 有動畫要開始跑了：從靜止開始的第一格不要把閒置的時間算進去。
    fn kick(&mut self) {
        self.reduced = system_reduced_motion();
        if !self.moving {
            self.last_tick = None;
            self.moving = true;
        }
    }

    /// 要不要一格一格推動畫。
    pub fn animating(&self) -> bool {
        self.moving
    }

    pub fn use_exe_icon(&mut self) {
        if let Some(f) = self.form.as_mut() {
            f.icon = IconSource::FromMainExe;
        }
    }

    pub fn set_png_icon(&mut self, path: &Path) {
        if let Some(f) = self.form.as_mut() {
            f.icon = IconSource::Png(path.to_path_buf());
        }
    }

    /// 在主程式下拉選了第 `i` 個。
    pub fn choose_main(&mut self, i: usize) {
        let (Some(scan), Some(f)) = (self.source.as_ref(), self.form.as_mut()) else {
            return;
        };
        if let Some(m) = scan.exes.get(i) {
            f.set_main(scan, m);
        }
    }

    /// 動畫一格（用真的經過的時間）。
    pub fn step(&mut self) {
        let now = Instant::now();
        // 掉幀時別一次積太大的步
        let dt = self
            .last_tick
            .map_or(1.0 / 60.0, |t| (now - t).as_secs_f32())
            .min(0.05);
        self.last_tick = Some(now);
        self.step_dt(dt, now);
    }

    /// 動畫一格，`dt` 秒。測試直接給時間。
    fn step_dt(&mut self, dt: f32, now: Instant) {
        let mut moving = self.knob.run(dt, 0.002, self.reduced);
        if self.page == Page::Working {
            moving |= self.bar.run(dt, 0.0005, self.reduced);
            // 背景已經做完：進度條跑到底才換頁，不然小資料夾一閃就過去
            if self.finishing.is_some() {
                if self.bar.x >= 0.995 {
                    if let Some(b) = self.finishing.take() {
                        self.finish_to_done(b);
                    }
                } else {
                    moving = true;
                }
            }
        }
        if let Some(t) = self.hint_until {
            if now >= t {
                self.hint_until = None;
            } else {
                moving = true;
            }
        }
        self.moving = moving;
        if !moving {
            self.last_tick = None;
        }
    }

    // ---------- 製作 ----------

    /// 按「製作安裝檔」：組出設定，再算存檔對話框的預設檔名和資料夾。欄位不合格回 `None`。
    /// 預設資料夾：設定檔來的用設定檔所在資料夾，不然用來源資料夾的上一層。
    pub fn prepare_make(&self) -> Option<MakeRequest> {
        let (config, version) = self.form.as_ref()?.build_config()?;
        let dir = match &self.config {
            Some((p, _)) => p.parent(),
            None => config.source.parent(),
        }
        .map(Path::to_path_buf)
        .unwrap_or_default();
        Some(MakeRequest {
            file_name: builder::default_output_name(&config.name, &version),
            config,
            version,
            dir,
        })
    }

    /// 選好存哪裡了：換到製作中頁。
    pub fn begin_build(&mut self, config: BuildConfig, version: String) {
        self.pending = Some((config, version));
        self.page = Page::Working;
        self.error = None;
        self.bar = Spring::new(0.0, 0.3, 1.0);
        self.bytes = (0, 0);
        self.hint_until = None;
        self.finishing = None;
        self.built = None;
        self.fail = None;
        self.hover = None;
        self.pressed = None;
        self.focus_field = None;
    }

    /// 背景回報進度。
    pub fn progress(&mut self, done: u64, total: u64) {
        if self.page != Page::Working {
            return;
        }
        self.bytes = (done, total);
        self.bar.target = if total == 0 {
            0.0
        } else {
            (done as f32 / total as f32).clamp(0.0, 1.0)
        };
        self.kick();
        if self.reduced {
            self.bar.settle();
        }
    }

    /// 背景做完了。失敗馬上換頁；成功等進度條跑到底再換。
    pub fn build_finished(&mut self, result: MakeResult) {
        if self.page != Page::Working {
            return;
        }
        match result {
            Err(msg) => {
                self.fail = Some(msg);
                self.page = Page::Failed;
                self.hover = None;
                self.pressed = None;
            }
            Ok(b) => {
                self.finishing = Some(b);
                self.bar.target = 1.0;
                self.kick();
            }
        }
    }

    fn finish_to_done(&mut self, b: Built) {
        self.built = Some(b);
        self.page = Page::Done;
        self.hover = None;
        self.pressed = None;
    }

    /// 製作中按了關閉：不關，顯示提示。回傳要不要擋掉這次關閉。
    pub fn block_close(&mut self) -> bool {
        if self.page != Page::Working {
            return false;
        }
        self.hint_until = Some(Instant::now() + std::time::Duration::from_secs(2));
        self.kick();
        true
    }

    /// 失敗頁按「返回」：回填資料頁，欄位都還在。
    pub fn back(&mut self) {
        self.page = Page::Form;
        self.fail = None;
        self.hover = None;
        self.pressed = None;
    }

    /// 做好的安裝檔路徑（完成頁的「在檔案總管中顯示」用）。
    pub fn built_path(&self) -> Option<PathBuf> {
        self.built.as_ref().map(|b| b.out.clone())
    }

    /// 現在這一頁的主要按鈕（按 Enter 等於按它）。
    pub fn primary(&self) -> Option<Hit> {
        match self.page {
            Page::Empty => Some(Hit::PickFolder),
            Page::Form => Some(Hit::Make),
            Page::Done => Some(Hit::Reveal),
            Page::Failed => Some(Hit::Back),
            Page::Loading | Page::Working => None,
        }
    }

    fn theme(&self) -> Theme {
        if self.dark { DARK } else { LIGHT }
    }

    /// 底下顯示的資料夾名稱和「N 個檔案，共 X」。
    fn source_lines(&self) -> (String, String) {
        let Some(scan) = &self.source else {
            return Default::default();
        };
        let folder = scan
            .source
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| scan.source.display().to_string());
        let stats = format!(
            "{} 個檔案，共 {}",
            scan.files.len(),
            format_size(scan.total_bytes)
        );
        (folder, stats)
    }

    // ---------- 畫 ----------

    pub fn draw(&self, g: &Gfx, fonts: &Fonts) {
        let t = self.theme();
        let rt = &g.rt;
        let brush = &g.brush;
        let color = |c: D2D1_COLOR_F| {
            // SAFETY: 一般 COM 呼叫
            unsafe { brush.SetColor(&c) };
            brush
        };
        let draw_text = |s: &str, f: &IDWriteTextFormat, r: D2D_RECT_F, c: D2D1_COLOR_F| {
            // SAFETY: 一般 COM 呼叫
            unsafe {
                rt.DrawText(
                    &wide(s),
                    f,
                    &r,
                    color(c),
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        };
        let rounded = |r: D2D_RECT_F, radius: f32| D2D1_ROUNDED_RECT {
            rect: r,
            radiusX: radius,
            radiusY: radius,
        };
        let alpha = |c: D2D1_COLOR_F, a: f32| D2D1_COLOR_F { a, ..c };
        let hits = layout(self.page);
        // 按鈕：按下去的當下就變色，不是放開才變。灰掉的不理滑鼠
        let button = |hit: Hit, label: &str, primary: bool| {
            let Some((_, r)) = hits.iter().find(|(h, _)| *h == hit) else {
                return;
            };
            let enabled = self.enabled(hit);
            let hot = enabled && self.hover == Some(hit);
            let down = hot && self.pressed == Some(hit);
            let (bg, fg) = if primary {
                (if hot { t.accent_hover } else { t.accent }, rgb_white())
            } else {
                (if hot { t.btn2_hover } else { t.btn2 }, t.text)
            };
            let a = if enabled { 1.0 } else { 0.4 };
            let r2 = if down {
                rect(r.left + 1.0, r.top + 0.5, r.right - 1.0, r.bottom - 0.5)
            } else {
                *r
            };
            // SAFETY: 一般 COM 呼叫
            unsafe {
                rt.FillRoundedRectangle(&rounded(r2, 8.0), color(alpha(bg, a)));
            }
            draw_text(label, &fonts.button, r2, alpha(fg, a));
        };

        // SAFETY: 以下都是一般 COM 呼叫（BeginDraw/EndDraw 由呼叫的人成對處理）
        unsafe {
            rt.Clear(Some(&t.bg));
            match self.page {
                Page::Empty => {
                    let z = rounded(zone(), 12.0);
                    rt.FillRoundedRectangle(&z, color(alpha(t.box_bg, 0.6)));
                    rt.DrawRoundedRectangle(&z, color(alpha(t.sub, 0.6)), 1.5, &g.dash);
                    draw_text("拖進程式的資料夾", &fonts.title, title_rect(), t.text);
                    draw_text("或之前存的 .dew.json", &fonts.body, sub_rect(), t.sub);
                    button(Hit::PickFolder, "選擇資料夾…", true);
                    if let Some(e) = &self.error {
                        draw_text(e, &fonts.error, error_rect(), t.red);
                    }
                }
                Page::Loading => {
                    let z = rounded(zone(), 12.0);
                    rt.FillRoundedRectangle(&z, color(alpha(t.box_bg, 0.6)));
                    rt.DrawRoundedRectangle(&z, color(t.box_border), 1.0, None);
                    draw_text("正在讀取…", &fonts.title, title_rect(), t.text);
                    draw_text(&self.loading_name, &fonts.body, sub_rect(), t.sub);
                }
                Page::Form => {
                    if let Some(form) = &self.form {
                        self.draw_form(g, fonts, form, &button);
                    }
                }
                Page::Working => {
                    self.draw_icon(g, work_icon_rect(), &t);
                    let title = self
                        .pending
                        .as_ref()
                        .map(|(c, v)| format!("正在製作 {} {}", c.name.trim(), v))
                        .unwrap_or_default();
                    draw_text(&title, &fonts.title, work_title_rect(), t.text);
                    let bar = bar_rect();
                    rt.FillRoundedRectangle(&rounded(bar, 3.0), color(t.track));
                    let w = (bar.right - bar.left) * self.bar.x.clamp(0.0, 1.0);
                    if w >= 1.0 {
                        let fill = rect(bar.left, bar.top, bar.left + w, bar.bottom);
                        rt.FillRoundedRectangle(
                            &rounded(fill, 3.0f32.min(w / 2.0)),
                            color(t.accent),
                        );
                    }
                    // builder 的總量是讀兩遍來源（算雜湊、再寫進去），直接顯示會是資料夾的兩倍，
                    // 使用者看不懂；照比例換回資料夾大小
                    let (done, total) = self.bytes;
                    let (done, total) = match &self.source {
                        Some(scan) if total > 0 => (
                            (done as u128 * scan.total_bytes as u128 / total as u128) as u64,
                            scan.total_bytes,
                        ),
                        _ => (done, total),
                    };
                    draw_text(
                        &format!("已處理 {}／{}", format_size(done), format_size(total)),
                        &fonts.body,
                        bytes_rect(),
                        t.sub,
                    );
                    if self.hint_until.is_some() {
                        draw_text("做完才能關閉", &fonts.body, close_hint_rect(), t.orange);
                    }
                }
                Page::Done => {
                    self.draw_icon(g, work_icon_rect(), &t);
                    draw_text("安裝檔做好了", &fonts.title, work_title_rect(), t.text);
                    if let Some(b) = &self.built {
                        let file = b
                            .out
                            .file_name()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        draw_text(&file, &fonts.body, done_file_rect(), t.text);
                        draw_text(&format_size(b.size), &fonts.body, done_size_rect(), t.sub);
                        if let Some(n) = &b.note {
                            draw_text(n, &fonts.error, done_note_rect(), t.orange);
                        }
                    }
                    button(Hit::Again, "再做一個", false);
                    button(Hit::Reveal, "在檔案總管中顯示", true);
                }
                Page::Failed => {
                    draw_text("沒有做出安裝檔", &fonts.title, title_rect(), t.text);
                    if let Some(m) = &self.fail {
                        draw_text(m, &fonts.error, fail_msg_rect(), t.text);
                    }
                    button(Hit::Back, "返回", true);
                }
            }
        }
    }

    /// 畫預覽的圖示（沒算好之前先留空）。
    fn draw_icon(&self, g: &Gfx, r: D2D_RECT_F, t: &Theme) {
        match &g.icon {
            // SAFETY: 一般 COM 呼叫
            Some(bmp) => unsafe {
                g.rt.DrawBitmap(
                    bmp,
                    Some(&r),
                    1.0,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
            },
            // SAFETY: 一般 COM 呼叫
            None => unsafe {
                g.brush.SetColor(&t.track);
                g.rt.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: r,
                        radiusX: 20.0,
                        radiusY: 20.0,
                    },
                    &g.brush,
                );
            },
        }
    }

    /// 填資料頁。
    fn draw_form(&self, g: &Gfx, fonts: &Fonts, form: &Form, button: &dyn Fn(Hit, &str, bool)) {
        let t = self.theme();
        let rt = &g.rt;
        let brush = &g.brush;
        let color = |c: D2D1_COLOR_F| {
            // SAFETY: 一般 COM 呼叫
            unsafe { brush.SetColor(&c) };
            brush
        };
        let draw_text = |s: &str, f: &IDWriteTextFormat, r: D2D_RECT_F, c: D2D1_COLOR_F| {
            // SAFETY: 一般 COM 呼叫
            unsafe {
                rt.DrawText(
                    &wide(s),
                    f,
                    &r,
                    color(c),
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        };
        let rounded = |r: D2D_RECT_F, radius: f32| D2D1_ROUNDED_RECT {
            rect: r,
            radiusX: radius,
            radiusY: radius,
        };

        // 圖示預覽（沒算好之前先留空）
        self.draw_icon(g, preview_rect(), &t);
        let note = match &self.preview {
            Preview::NoIcon => Some(if form.icon == IconSource::None {
                "沒有圖示"
            } else {
                "主程式沒有圖示"
            }),
            Preview::Failed(_) => Some("圖示讀不了"),
            _ => None,
        };
        if let Some(n) = note {
            draw_text(n, &fonts.note, note_rect(), t.sub);
        }

        // 開關
        let sw = switch_track();
        let on = self.knob.x.clamp(0.0, 1.0);
        let mix = |a: D2D1_COLOR_F, b: D2D1_COLOR_F| D2D1_COLOR_F {
            r: a.r + (b.r - a.r) * on,
            g: a.g + (b.g - a.g) * on,
            b: a.b + (b.b - a.b) * on,
            a: 1.0,
        };
        // SAFETY: 一般 COM 呼叫
        unsafe {
            rt.FillRoundedRectangle(&rounded(sw, 12.0), color(mix(t.track, t.accent)));
            // 圓鈕：20 DIP 見方、圓角半徑 10 就是正圓
            let kx = sw.left + 2.0 + on * 16.0;
            let ky = (sw.top + sw.bottom) / 2.0;
            rt.FillRoundedRectangle(
                &rounded(rect(kx, ky - 10.0, kx + 20.0, ky + 10.0), 10.0),
                color(rgb_white()),
            );
        }
        draw_text(
            "套用圓角",
            &fonts.field,
            rect(82.0, sw.top, 160.0, sw.bottom),
            t.text,
        );
        button(Hit::IconPng, "換圖示…", false);
        button(Hit::IconExe, "用主程式的", false);

        // 打字欄位：框自己畫，字由系統輸入框處理
        let id_error = form.id_error();
        for (i, (label, y)) in FIELDS.iter().enumerate() {
            draw_text(
                label,
                &fonts.label,
                rect(FIELD_X, *y, FIELD_R, y + 16.0),
                t.sub,
            );
            let bx = rounded(field_box(*y), 6.0);
            let focus = self.focus_field == Some(i);
            let bad = i == 3 && id_error.is_some();
            let (edge, width) = if bad {
                (t.red, 1.5)
            } else if focus {
                (t.accent, 2.0)
            } else {
                (t.box_border, 1.0)
            };
            // SAFETY: 一般 COM 呼叫
            unsafe {
                rt.FillRoundedRectangle(&bx, color(t.box_bg));
                rt.DrawRoundedRectangle(&bx, color(edge), width, None);
            }
        }
        match &id_error {
            Some(e) => draw_text(&e.to_string(), &fonts.hint, hint_rect(), t.red),
            None => {
                let hint = if form.id.text.trim().is_empty() {
                    "填一個，例如 com.你的名字.程式名。之後每一版都要用同一個"
                } else {
                    "之後每一版都要用同一個，改了會被當成另一個程式"
                };
                draw_text(hint, &fonts.hint, hint_rect(), t.sub);
            }
        }

        // 主程式（下拉）
        draw_text(
            "主程式",
            &fonts.label,
            rect(FIELD_X, MAIN_Y, FIELD_R, MAIN_Y + 16.0),
            t.sub,
        );
        let bx = field_box(MAIN_Y);
        let hot = self.hover == Some(Hit::MainExe);
        // SAFETY: 一般 COM 呼叫
        unsafe {
            rt.FillRoundedRectangle(
                &rounded(bx, 6.0),
                color(if hot { t.btn2 } else { t.box_bg }),
            );
            rt.DrawRoundedRectangle(&rounded(bx, 6.0), color(t.box_border), 1.0, None);
        }
        let (shown, shown_color) = if form.main.is_empty() {
            ("資料夾裡沒有 .exe", t.sub)
        } else if !form.main_ok {
            (form.main.as_str(), t.red)
        } else {
            (form.main.as_str(), t.text)
        };
        draw_text(
            shown,
            &fonts.field,
            rect(bx.left + 10.0, bx.top, bx.right - 32.0, bx.bottom),
            shown_color,
        );
        // 下拉箭頭
        draw_text(
            "▾",
            &fonts.arrow,
            rect(bx.right - 30.0, bx.top, bx.right - 6.0, bx.bottom),
            t.sub,
        );

        // 底下：重選、資料夾資訊、製作
        let (folder, stats) = self.source_lines();
        let info = info_rect();
        draw_text(
            &folder,
            &fonts.field,
            rect(info.left, info.top, info.right, info.top + 18.0),
            t.text,
        );
        draw_text(
            &stats,
            &fonts.label,
            rect(info.left, info.top + 18.0, info.right, info.bottom),
            t.sub,
        );
        button(Hit::Reset, "重選", false);
        button(Hit::Make, "製作安裝檔…", true);

        let error = self.error.clone().or(match &self.preview {
            Preview::Failed(e) => Some(e.clone()),
            _ => None,
        });
        if let Some(e) = error {
            draw_text(&e, &fonts.error, form_error_rect(), t.red);
        }
    }
}

fn rgb_white() -> D2D1_COLOR_F {
    ui::color::hex(0xffffff, 1.0)
}

// ---------- 畫圖資源 ----------

/// 跟視窗綁在一起的畫圖資源，視窗大小或 DPI 變了就整個重建。
pub struct Gfx {
    pub rt: ID2D1HwndRenderTarget,
    pub brush: ID2D1SolidColorBrush,
    pub dash: ID2D1StrokeStyle,
    /// 圖示預覽，跟著 `App::preview_version` 重做；`icon_ver` 是做這張時的版本
    pub icon: Option<ID2D1Bitmap>,
    pub icon_ver: Option<u64>,
}

pub struct Fonts {
    pub title: IDWriteTextFormat,
    pub body: IDWriteTextFormat,
    pub button: IDWriteTextFormat,
    pub error: IDWriteTextFormat,
    /// 欄位上面的小標籤（靠左）
    pub label: IDWriteTextFormat,
    /// 欄位裡的字、開關旁的字（靠左）
    pub field: IDWriteTextFormat,
    /// 預覽下面的小字（置中）
    pub note: IDWriteTextFormat,
    /// 可讀 ID 下面的提示（靠左、可以換行、從上面開始排）
    pub hint: IDWriteTextFormat,
    /// 主程式下拉右邊的小箭頭（置中）
    pub arrow: IDWriteTextFormat,
    /// 系統輸入框用的字型家族名，要跟 `field` 一致
    pub family: &'static str,
}

impl Fonts {
    pub fn new(dw: &IDWriteFactory) -> Result<Self> {
        let family = if text::has_family(dw, "Segoe UI Variable Text") {
            "Segoe UI Variable Text"
        } else {
            "Segoe UI"
        };
        let make = |size: f32, weight: DWRITE_FONT_WEIGHT, align: Align, wrap: bool| -> Result<_> {
            let f = text::format(dw, family, size, weight, align, wrap, None)?;
            // SAFETY: 一般 COM 呼叫
            unsafe { f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)? };
            Ok(f)
        };
        let hint = text::format(
            dw,
            family,
            12.0,
            DWRITE_FONT_WEIGHT_NORMAL,
            Align::Leading,
            true,
            None,
        )?;
        Ok(Self {
            title: make(20.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, Align::Center, false)?,
            body: make(13.0, DWRITE_FONT_WEIGHT_NORMAL, Align::Center, false)?,
            button: make(13.0, DWRITE_FONT_WEIGHT_MEDIUM, Align::Center, false)?,
            error: make(13.0, DWRITE_FONT_WEIGHT_NORMAL, Align::Center, true)?,
            label: make(12.0, DWRITE_FONT_WEIGHT_NORMAL, Align::Leading, false)?,
            field: make(13.0, DWRITE_FONT_WEIGHT_NORMAL, Align::Leading, false)?,
            note: make(12.0, DWRITE_FONT_WEIGHT_NORMAL, Align::Center, false)?,
            arrow: make(12.0, DWRITE_FONT_WEIGHT_NORMAL, Align::Center, false)?,
            hint,
            family,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn overlap(a: &D2D_RECT_F, b: &D2D_RECT_F) -> bool {
        a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
    }

    #[test]
    fn 空白頁的按鈕在視窗內且在框內() {
        let window = rect(0.0, 0.0, W, H);
        let btns = layout(Page::Empty);
        assert_eq!(btns.len(), 1);
        for (_, r) in &btns {
            assert!(r.left >= window.left && r.right <= window.right);
            assert!(r.top >= window.top && r.bottom <= window.bottom);
            let z = zone();
            assert!(r.left >= z.left && r.right <= z.right);
            assert!(r.top >= z.top && r.bottom <= z.bottom);
        }
    }

    #[test]
    fn 空白頁的按鈕不壓到字和錯誤訊息() {
        for (_, r) in layout(Page::Empty) {
            assert!(!overlap(&r, &title_rect()));
            assert!(!overlap(&r, &sub_rect()));
            assert!(!overlap(&r, &error_rect()));
        }
        // 錯誤訊息在框外面、視窗裡面
        assert!(!overlap(&error_rect(), &zone()));
        assert!(error_rect().bottom <= H);
    }

    #[test]
    fn 點擊判斷跟版面同一份() {
        let app = App::new(96.0, false);
        let (hit, r) = layout(Page::Empty)[0];
        assert_eq!(
            app.hit((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0),
            Some(hit)
        );
        assert_eq!(app.hit(1.0, 1.0), None);
    }

    #[test]
    fn 按下後在別處放開不算點擊() {
        let mut app = App::new(96.0, false);
        let (hit, r) = layout(Page::Empty)[0];
        let (cx, cy) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
        app.mouse_down(cx, cy);
        assert_eq!(app.mouse_up(1.0, 1.0), None);
        app.mouse_down(cx, cy);
        assert_eq!(app.mouse_up(cx, cy), Some(hit));
    }

    #[test]
    fn 檔案大小的字() {
        assert_eq!(format_size(0), "0 B");
        assert_eq!(format_size(1023), "1023 B");
        assert_eq!(format_size(1024), "1.0 KB");
        assert_eq!(format_size(1536 * 1024), "1.5 MB");
        assert_eq!(format_size(5 * 1024 * 1024 * 1024), "5.0 GB");
    }

    #[test]
    fn 失敗回空白頁並留下訊息() {
        let mut app = App::new(96.0, false);
        app.start_loading("x".into());
        assert_eq!(app.page, Page::Loading);
        assert!(!app.accepts_input());
        app.finish_loading(Loaded {
            result: Err("壞了".into()),
        });
        assert_eq!(app.page, Page::Empty);
        assert_eq!(app.error.as_deref(), Some("壞了"));
    }

    #[test]
    fn 填資料頁的版面都在視窗內且彼此不重疊() {
        let window = rect(0.0, 0.0, W, H);
        let mut all: Vec<(String, D2D_RECT_F)> = layout(Page::Form)
            .into_iter()
            .map(|(h, r)| (format!("{h:?}"), r))
            .collect();
        for (i, (_, y)) in FIELDS.iter().enumerate() {
            all.push((format!("欄位{i}"), field_box(*y)));
        }
        all.push(("預覽".into(), preview_rect()));
        all.push(("提示".into(), hint_rect()));
        all.push(("資料夾資訊".into(), info_rect()));
        all.push(("紅字".into(), form_error_rect()));
        for (name, r) in &all {
            assert!(
                r.left >= window.left
                    && r.right <= window.right
                    && r.top >= window.top
                    && r.bottom <= window.bottom,
                "{name} 超出視窗"
            );
        }
        for (i, (na, a)) in all.iter().enumerate() {
            for (nb, b) in &all[i + 1..] {
                // 開關那一列、資料夾資訊跟按鈕是同一排但不同位置；主程式框已經在 all 裡一次
                assert!(!overlap(a, b), "{na} 跟 {nb} 重疊");
            }
        }
    }

    #[test]
    fn 輸入框在自己畫的框裡面() {
        for (i, (_, y)) in FIELDS.iter().enumerate() {
            let (e, b) = (edit_rect(i), field_box(*y));
            assert!(e.left >= b.left && e.right <= b.right);
            assert!(e.top >= b.top && e.bottom <= b.bottom);
        }
    }

    #[test]
    fn 灰掉的按鈕點不到() {
        let mut app = App::new(96.0, false);
        app.page = Page::Form;
        // 還沒有表單：製作和「用主程式的」都不能按
        let center = |h: Hit| {
            let r = layout(Page::Form)
                .into_iter()
                .find(|(x, _)| *x == h)
                .unwrap()
                .1;
            ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0)
        };
        let (x, y) = center(Hit::Make);
        assert_eq!(app.hit(x, y), None);
        let (x, y) = center(Hit::Reset);
        assert_eq!(app.hit(x, y), Some(Hit::Reset));
    }

    #[test]
    fn 舊的預覽結果回來時丟掉() {
        use builder::ScanFile;
        let scan = builder::Scan {
            source: PathBuf::from("Nope").join("app"),
            files: vec![ScanFile {
                path: "App.exe".into(),
                size: 1,
            }],
            total_bytes: 1,
            exes: vec!["App.exe".into()],
        };
        let mut app = App::new(96.0, false);
        app.finish_loading(Loaded {
            result: Ok((scan, None)),
        });
        assert_eq!(app.page, Page::Form);
        let first = app.preview_request().unwrap();
        let second = app.preview_request().unwrap();
        assert!(second.gen_id > first.gen_id);
        app.finish_preview(first.gen_id, Ok(Some(vec![1])));
        assert_eq!(app.preview, Preview::Pending, "舊的不收");
        app.finish_preview(second.gen_id, Ok(None));
        assert_eq!(app.preview, Preview::NoIcon);
        // 重選之後，還在算的結果回來也不收
        let third = app.preview_request().unwrap();
        app.reset();
        app.finish_preview(third.gen_id, Ok(Some(vec![1])));
        assert_eq!(app.preview, Preview::NoIcon);
    }

    #[test]
    fn 輸入框的字沒變就略過() {
        use builder::ScanFile;
        let scan = builder::Scan {
            source: PathBuf::from("Nope").join("app"),
            files: vec![ScanFile {
                path: "App.exe".into(),
                size: 1,
            }],
            total_bytes: 1,
            exes: vec!["App.exe".into()],
        };
        let mut app = App::new(96.0, false);
        app.finish_loading(Loaded {
            result: Ok((scan, None)),
        });
        assert!(!app.user_typed(0, "App"), "跟狀態一樣就不算打字");
        assert!(!app.form.as_ref().unwrap().id.touched);
        // 改發行者，可讀 ID 跟著變，要叫視窗重填那一格
        assert!(app.user_typed(2, "Lai"));
        assert_eq!(app.field_text(3), "com.lai.app");
        // 使用者改可讀 ID
        assert!(!app.user_typed(3, "org.x.app"));
        assert!(app.form.as_ref().unwrap().id.touched);
        assert!(!app.user_typed(2, "Other"));
        assert_eq!(app.field_text(3), "org.x.app");
    }

    /// 一個有表單的 App（假的掃描結果）。
    fn app_with_form() -> App {
        use builder::ScanFile;
        let scan = builder::Scan {
            source: PathBuf::from("Nope").join("app"),
            files: vec![ScanFile {
                path: "App.exe".into(),
                size: 1,
            }],
            total_bytes: 1,
            exes: vec!["App.exe".into()],
        };
        let mut app = App::new(96.0, false);
        app.finish_loading(Loaded {
            result: Ok((scan, None)),
        });
        app
    }

    fn made(name: &str) -> Built {
        Built {
            out: PathBuf::from("Out").join(name),
            size: 5,
            note: None,
        }
    }

    #[test]
    fn 做好了和失敗頁的版面在視窗內且不壓到字() {
        let window = rect(0.0, 0.0, W, H);
        let texts = [
            ("標題", work_title_rect()),
            ("檔名", done_file_rect()),
            ("大小", done_size_rect()),
            ("提醒", done_note_rect()),
        ];
        for page in [Page::Done, Page::Failed] {
            for (hit, r) in layout(page) {
                assert!(
                    r.left >= window.left
                        && r.right <= window.right
                        && r.top >= window.top
                        && r.bottom <= window.bottom,
                    "{hit:?} 超出視窗"
                );
                if page == Page::Done {
                    for (n, t) in &texts {
                        assert!(!overlap(&r, t), "{hit:?} 壓到{n}");
                    }
                } else {
                    assert!(!overlap(&r, &fail_msg_rect()));
                    assert!(!overlap(&r, &title_rect()));
                }
            }
        }
        // 製作中頁的字不互相壓
        let work = [
            work_icon_rect(),
            work_title_rect(),
            bar_rect(),
            bytes_rect(),
            close_hint_rect(),
        ];
        for (i, a) in work.iter().enumerate() {
            assert!(a.bottom <= H);
            for b in &work[i + 1..] {
                assert!(!overlap(a, b));
            }
        }
        assert!(!overlap(&done_note_rect(), &layout(Page::Done)[0].1));
    }

    #[test]
    fn 預設存檔位置_設定檔來的用設定檔旁邊_不然用來源的上一層() {
        let mut app = app_with_form();
        let f = app.form.as_mut().unwrap();
        f.version = "1.2".into();
        f.id.user_edit("com.x.app");
        let req = app.prepare_make().unwrap();
        assert_eq!(req.file_name, "App 1.2 安裝檔.exe");
        assert_eq!(req.dir, PathBuf::from("Nope"));
        // 有設定檔：用設定檔所在的資料夾
        let cfg_path = PathBuf::from("Cfg").join("a.dew.json");
        app.config = Some((cfg_path, req.config.clone()));
        assert_eq!(app.prepare_make().unwrap().dir, PathBuf::from("Cfg"));
    }

    #[test]
    fn 製作中_進度條追上進度_做完等跑到底才換頁() {
        let mut app = app_with_form();
        app.form.as_mut().unwrap().version = "1.0".into();
        app.form.as_mut().unwrap().id.user_edit("com.x.app");
        let req = app.prepare_make().unwrap();
        app.begin_build(req.config, req.version);
        assert_eq!(app.page, Page::Working);
        assert!(app.hit(300.0, 300.0).is_none());
        let t0 = Instant::now();
        app.progress(50, 100);
        app.reduced = false;
        assert!(app.animating());
        // 進度條追到一半附近，還沒到
        for _ in 0..120 {
            app.step_dt(1.0 / 60.0, t0);
        }
        assert!((app.bar.x - 0.5).abs() < 0.01, "{}", app.bar.x);
        // 背景做完：不馬上換頁，進度條跑到底才換
        app.build_finished(Ok(made("x.exe")));
        assert_eq!(app.page, Page::Working);
        let mut frames = 0;
        while app.page == Page::Working && frames < 600 {
            app.step_dt(1.0 / 60.0, t0);
            frames += 1;
        }
        assert_eq!(app.page, Page::Done);
        assert!(app.built_path().is_some());
        app.step_dt(1.0 / 60.0, t0);
        assert!(!app.animating(), "換頁後動畫停下來");
    }

    #[test]
    fn 失敗馬上換頁_返回後欄位還在() {
        let mut app = app_with_form();
        app.form.as_mut().unwrap().version = "1.0".into();
        app.form.as_mut().unwrap().id.user_edit("com.x.app");
        app.form.as_mut().unwrap().set_name("My Name");
        let req = app.prepare_make().unwrap();
        app.begin_build(req.config, req.version);
        app.build_finished(Err("壞了".into()));
        assert_eq!(app.page, Page::Failed);
        assert_eq!(app.fail.as_deref(), Some("壞了"));
        app.back();
        assert_eq!(app.page, Page::Form);
        assert_eq!(app.field_text(0), "My Name");
        assert_eq!(app.field_text(3), "com.x.app");
        assert!(app.prepare_make().is_some());
    }

    #[test]
    fn 製作中按關閉會擋住並顯示提示兩秒() {
        let mut app = app_with_form();
        assert!(!app.block_close(), "不是製作中不擋");
        app.form.as_mut().unwrap().version = "1.0".into();
        app.form.as_mut().unwrap().id.user_edit("com.x.app");
        let req = app.prepare_make().unwrap();
        app.begin_build(req.config, req.version);
        assert!(app.block_close());
        assert!(app.hint_until.is_some());
        assert!(app.animating());
        // 兩秒後提示收掉、動畫停
        let later = Instant::now() + std::time::Duration::from_secs(3);
        app.step_dt(1.0 / 60.0, later);
        assert!(app.hint_until.is_none());
        assert!(!app.animating());
    }

    #[test]
    fn 主要按鈕和接不接拖放() {
        let mut app = app_with_form();
        assert_eq!(app.primary(), Some(Hit::Make));
        assert!(app.accepts_input());
        app.page = Page::Working;
        assert_eq!(app.primary(), None);
        assert!(!app.accepts_input());
        app.page = Page::Done;
        assert_eq!(app.primary(), Some(Hit::Reveal));
        app.page = Page::Failed;
        assert_eq!(app.primary(), Some(Hit::Back));
    }
}
