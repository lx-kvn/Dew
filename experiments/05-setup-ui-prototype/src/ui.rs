//! 畫面：拖曳頁（安裝／解除安裝）和結果頁（完成、失敗、擋下來、留下的檔案）。
//! 版面照舊專案（600×420、圖示 90、三欄），所有座標都是邏輯單位（DIP）。

use std::time::Instant;

use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows_numerics::{Matrix3x2, Vector2};

use crate::gfx::*;
use crate::spring::Spring;

pub const W: f32 = 600.0;
pub const H: f32 = 420.0;
pub const ICON: f32 = 90.0;
const HOME: (f32, f32) = (170.0, 190.0);
const TARGET: (f32, f32) = (430.0, 190.0);
const CLOSE: (f32, f32) = (28.0, 28.0);
/// 命中判定往外撐幾 px（舊專案的值）。
const HIT_TOLERANCE: f32 = 25.0;
/// 靠近目的地時被拉過去（舊專案的值）。
const MAGNET_RANGE: f32 = 150.0;
const MAGNET_STRENGTH: f32 = 0.20;
const PICKUP: f32 = 1.06;
const HOVER: f32 = 1.08;
const ABSORB: f32 = 0.34;
const BOX_W: f32 = 400.0;
const LINE_H: f32 = 18.0;
const BOX_PAD: f32 = 10.0;
const BOX_MAX_LINES: f32 = 5.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Install,
    Uninstall,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fail {
    None,
    RolledBack,
    Incomplete,
}

impl Fail {
    fn name(self) -> &'static str {
        match self {
            Fail::None => "成功",
            Fail::RolledBack => "失敗、已經收乾淨",
            Fail::Incomplete => "失敗、沒收乾淨",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    None,
    Close,
    AppIcon,
    Button(usize),
    Link,
    Box,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    Idle,
    Dragging,
    Returning,
    Absorbing,
    Working,
}

pub struct Drag {
    mode: Mode,
    phase: Phase,
    /// 跟原位的距離
    x: Spring,
    y: Spring,
    scale: Spring,
    /// 目的地圖示的大小
    tgt: Spring,
    /// 原位殘影的透明度
    ghost: Spring,
    bar_vis: Spring,
    bar: Spring,
    grab: (f32, f32),
    samples: Vec<(Instant, f32, f32)>,
    hovering: bool,
    absorbed: bool,
    absorb_d0: f32,
    done: Option<Fail>,
    done_at: Option<Instant>,
}

impl Drag {
    fn new(mode: Mode) -> Self {
        Self {
            mode,
            phase: Phase::Idle,
            x: Spring::new(0.0, 0.3, 0.72),
            y: Spring::new(0.0, 0.3, 0.72),
            scale: Spring::new(1.0, 0.2, 1.0),
            tgt: Spring::new(1.0, 0.25, 1.0),
            ghost: Spring::new(0.0, 0.2, 1.0),
            bar_vis: Spring::new(0.0, 0.25, 1.0),
            bar: Spring::new(0.0, 0.25, 1.0),
            grab: (0.0, 0.0),
            samples: Vec::new(),
            hovering: false,
            absorbed: false,
            absorb_d0: 1.0,
            done: None,
            done_at: None,
        }
    }

    fn pos(&self) -> (f32, f32) {
        (HOME.0 + self.x.x, HOME.1 + self.y.x)
    }

    fn icon_alpha(&self) -> f32 {
        match self.phase {
            Phase::Absorbing => {
                let (px, py) = self.pos();
                let d = ((TARGET.0 - px).powi(2) + (TARGET.1 - py).powi(2)).sqrt();
                let t = (d / self.absorb_d0).clamp(0.0, 1.0);
                t * t * (3.0 - 2.0 * t)
            }
            Phase::Working => 0.0,
            _ => 1.0,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Glyph {
    Check,
    Cross,
    Bang,
    Info,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Act {
    Done,
    OpenApp,
    OpenFolder,
}

struct Btn {
    label: String,
    act: Act,
    primary: bool,
}

pub struct Info {
    glyph: Glyph,
    title: String,
    msg: String,
    lines: Vec<String>,
    /// false：清單要按「詳細資訊」才打開
    box_always: bool,
    open: bool,
    buttons: Vec<Btn>,
    box_h: Spring,
    scroll: Spring,
}

impl Info {
    fn new(
        glyph: Glyph,
        title: String,
        msg: String,
        lines: Vec<String>,
        box_always: bool,
        buttons: Vec<Btn>,
    ) -> Self {
        let mut i = Self {
            glyph,
            title,
            msg,
            lines,
            box_always,
            open: false,
            buttons,
            box_h: Spring::new(0.0, 0.3, 1.0),
            scroll: Spring::new(0.0, 0.2, 1.0),
        };
        i.box_h.target = i.box_target();
        i.box_h.settle();
        i
    }

    fn content_h(&self) -> f32 {
        self.lines.len() as f32 * LINE_H + BOX_PAD * 2.0
    }

    fn box_target(&self) -> f32 {
        if self.lines.is_empty() || !(self.box_always || self.open) {
            0.0
        } else {
            self.content_h().min(BOX_MAX_LINES * LINE_H + BOX_PAD * 2.0)
        }
    }

    fn has_link(&self) -> bool {
        !self.box_always && !self.lines.is_empty()
    }

    fn max_scroll(&self) -> f32 {
        (self.content_h() - self.box_target()).max(0.0)
    }
}

pub enum Page {
    Drag(Drag),
    Info(Info),
}

struct InfoLayout {
    top: f32,
    title_y: f32,
    msg_y: f32,
    msg_h: f32,
    box_r: Option<D2D_RECT_F>,
    buttons: Vec<D2D_RECT_F>,
    link: Option<D2D_RECT_F>,
}

fn btn(label: &str, act: Act, primary: bool) -> Btn {
    Btn {
        label: label.to_string(),
        act,
        primary,
    }
}

/// 雛形用的假資料（文字集中在這裡，之後換成翻譯查表）。
pub struct Strings {
    pub name: String,
    pub version: String,
}

pub struct App {
    pub dpi: f32,
    pub dw: IDWriteFactory,
    pub fonts: Fonts,
    pub dark: bool,
    pub reduced: bool,
    pub slow: bool,
    pub page: Page,
    prev: Option<Page>,
    fade: Spring,
    pub mode: Mode,
    pub fail: Fail,
    pub kept: bool,
    pub work_ms: u32,
    pub hover: Hit,
    pub pressed: Option<Hit>,
    pub tracking: bool,
    toast: Option<(String, Instant)>,
    toast_a: Spring,
    last_tick: Instant,
    pub s: Strings,
    /// 動作要做的事（開執行緒假裝安裝等），交給 main 處理。
    pub start_work: Option<(Mode, Fail, u32)>,
    pub quit: bool,
}

impl App {
    pub fn new(
        dpi: f32,
        dw: IDWriteFactory,
        fonts: Fonts,
        s: Strings,
        mode: Mode,
        dark: bool,
        reduced: bool,
    ) -> Self {
        Self {
            dpi,
            dw,
            fonts,
            dark,
            reduced,
            slow: false,
            page: Page::Drag(Drag::new(mode)),
            prev: None,
            fade: Spring::new(1.0, 0.32, 1.0),
            mode,
            fail: Fail::None,
            kept: true,
            work_ms: 1500,
            hover: Hit::None,
            pressed: None,
            tracking: false,
            toast: None,
            toast_a: Spring::new(0.0, 0.2, 1.0),
            last_tick: Instant::now(),
            s,
            start_work: None,
            quit: false,
        }
    }

    pub fn theme(&self) -> Theme {
        if self.dark { DARK } else { LIGHT }
    }

    // ---------- 狀態切換 ----------

    fn go_to(&mut self, page: Page) {
        let old = std::mem::replace(&mut self.page, page);
        self.prev = Some(old);
        self.fade.x = 0.0;
        self.fade.v = 0.0;
        self.fade.target = 1.0;
        self.hover = Hit::None;
        self.pressed = None;
    }

    pub fn show_toast(&mut self, s: &str) {
        self.toast = Some((s.to_string(), Instant::now()));
        self.toast_a.target = 1.0;
    }

    fn info_for(&self, mode: Mode, fail: Fail) -> Info {
        let n = &self.s.name;
        match (mode, fail) {
            (Mode::Install, Fail::None) => Info::new(
                Glyph::Check,
                format!("{n} 裝好了"),
                "之後可以從開始功能表打開它。".into(),
                vec![],
                true,
                vec![
                    btn("完成", Act::Done, false),
                    btn(&format!("打開 {n}"), Act::OpenApp, true),
                ],
            ),
            (Mode::Install, Fail::RolledBack) => Info::new(
                Glyph::Cross,
                "沒有裝成".into(),
                "安裝到一半出了問題。已經全部收回來，電腦跟安裝前一樣。".into(),
                vec!["寫入 Haze.exe 失敗：磁碟空間不足。（os error 112）".into()],
                false,
                vec![btn("完成", Act::Done, true)],
            ),
            (Mode::Install, Fail::Incomplete) => Info::new(
                Glyph::Bang,
                "沒有裝成，也沒收乾淨".into(),
                "下面這些刪不掉，下次打開這個安裝檔會再試一次。".into(),
                vec![
                    "Haze.exe（被別的程式佔用）".into(),
                    "開始功能表的捷徑".into(),
                ],
                true,
                vec![btn("完成", Act::Done, true)],
            ),
            (Mode::Uninstall, Fail::None) if self.kept => Info::new(
                Glyph::Check,
                format!("{n} 移除了"),
                "下面這些是你改過的檔案，所以留著沒刪：".into(),
                [
                    "config\\settings.json",
                    "config\\keymap.json",
                    "logs\\2026-12-10.log",
                    "logs\\2026-12-11.log",
                    "logs\\2026-12-12.log",
                    "themes\\我的主題.toml",
                    "notes.txt",
                ]
                .iter()
                .map(|s| s.to_string())
                .collect(),
                true,
                vec![
                    btn("打開資料夾", Act::OpenFolder, false),
                    btn("完成", Act::Done, true),
                ],
            ),
            (Mode::Uninstall, Fail::None) => Info::new(
                Glyph::Check,
                format!("{n} 移除了"),
                "檔案、捷徑和登錄資料都清掉了。".into(),
                vec![],
                true,
                vec![btn("完成", Act::Done, true)],
            ),
            (Mode::Uninstall, _) => Info::new(
                Glyph::Bang,
                "沒有移除乾淨".into(),
                "下面這些刪不掉，可能還有程式在用它們。關掉之後再解除安裝一次就好。".into(),
                vec!["Haze.exe（被別的程式佔用）".into()],
                true,
                vec![btn("完成", Act::Done, true)],
            ),
        }
    }

    fn blocked_info(&self) -> Info {
        let n = &self.s.name;
        Info::new(
            Glyph::Info,
            format!("{n} 已經裝好了"),
            format!(
                "這台電腦已經有 {n} {}。要重新安裝的話，請先把它解除安裝。",
                self.s.version
            ),
            vec![],
            true,
            vec![btn("完成", Act::Done, true)],
        )
    }

    /// 數字鍵和截圖模式用：直接跳到某個畫面。
    pub fn scenario(&mut self, n: u32) {
        self.prev = None;
        self.fade.settle();
        self.hover = Hit::None;
        self.pressed = None;
        self.page = match n {
            1 => {
                self.mode = Mode::Install;
                Page::Drag(Drag::new(Mode::Install))
            }
            2 => Page::Info(self.blocked_info()),
            3 => {
                self.mode = Mode::Uninstall;
                Page::Drag(Drag::new(Mode::Uninstall))
            }
            4 => Page::Info(self.info_for(Mode::Install, Fail::None)),
            5 => Page::Info(self.info_for(Mode::Install, Fail::RolledBack)),
            6 => Page::Info(self.info_for(Mode::Install, Fail::Incomplete)),
            7 => {
                let k = self.kept;
                self.kept = true;
                let i = self.info_for(Mode::Uninstall, Fail::None);
                self.kept = k;
                Page::Info(i)
            }
            8 => {
                let k = self.kept;
                self.kept = false;
                let i = self.info_for(Mode::Uninstall, Fail::None);
                self.kept = k;
                Page::Info(i)
            }
            9 => Page::Info(self.info_for(Mode::Uninstall, Fail::Incomplete)),
            _ => return,
        };
    }

    /// 截圖模式：拖曳到一半、已經在目的地上面。
    pub fn shot_dragging(&mut self, mode: Mode) {
        let mut d = Drag::new(mode);
        d.phase = Phase::Dragging;
        d.x.x = TARGET.0 - HOME.0 - 38.0;
        d.y.x = 14.0;
        d.scale.x = PICKUP;
        d.tgt.x = HOVER;
        d.ghost.x = 0.16;
        d.hovering = true;
        self.page = Page::Drag(d);
    }

    /// 截圖模式：安裝中、進度 40%。
    pub fn shot_working(&mut self, mode: Mode) {
        let mut d = Drag::new(mode);
        d.phase = Phase::Working;
        d.absorbed = true;
        d.ghost.x = 0.16;
        d.bar_vis.x = 1.0;
        d.bar.x = 0.4;
        self.page = Page::Drag(d);
    }

    /// 截圖模式：打開詳細資訊。
    pub fn shot_open_details(&mut self) {
        if let Page::Info(i) = &mut self.page {
            i.open = true;
            i.box_h.target = i.box_target();
            i.box_h.settle();
        }
    }

    // ---------- 動畫 ----------

    pub fn animating(&self) -> bool {
        if self.prev.is_some() || self.toast.is_some() {
            return true;
        }
        match &self.page {
            Page::Drag(d) => {
                let moving = match d.phase {
                    Phase::Idle => false,
                    Phase::Dragging | Phase::Returning | Phase::Absorbing => true,
                    // 等假安裝回報時睡著；有進度更新或做完了才動
                    Phase::Working => {
                        d.done.is_some() || !d.bar_vis.at_rest(0.002) || !d.bar.at_rest(0.002)
                    }
                };
                moving
                    || !d.tgt.at_rest(0.002)
                    || !d.ghost.at_rest(0.002)
                    || !d.scale.at_rest(0.002)
            }
            Page::Info(i) => !i.box_h.at_rest(0.3) || !i.scroll.at_rest(0.3),
        }
    }

    pub fn tick(&mut self) {
        let now = Instant::now();
        let mut dt = (now - self.last_tick).as_secs_f32().min(1.0 / 30.0);
        self.last_tick = now;
        if self.slow {
            dt *= 0.2;
        }
        let instant = self.reduced;

        if self.prev.is_some() {
            // 換頁一律淡入淡出（減少動態時也保留，透明度變化不會讓人暈）
            if !self.fade.run(dt, 0.004, false) {
                self.prev = None;
            }
        }
        if let Some((_, t)) = &self.toast {
            if t.elapsed().as_secs_f32() > 1.4 {
                self.toast_a.target = 0.0;
            }
            if !self.toast_a.run(dt, 0.004, false) && self.toast_a.target == 0.0 {
                self.toast = None;
            }
        }

        let mut finish: Option<(Mode, Fail)> = None;
        match &mut self.page {
            Page::Info(i) => {
                i.box_h.run(dt, 0.3, instant);
                i.scroll.run(dt, 0.3, instant);
            }
            Page::Drag(d) => {
                d.tgt.run(dt, 0.002, instant);
                d.ghost.run(dt, 0.002, instant);
                d.scale.run(dt, 0.002, instant);
                d.bar_vis.run(dt, 0.002, instant);
                d.bar.run(dt, 0.002, instant);
                match d.phase {
                    Phase::Returning => {
                        let a = d.x.run(dt, 0.3, instant);
                        let b = d.y.run(dt, 0.3, instant);
                        if !a && !b {
                            d.phase = Phase::Idle;
                            d.ghost.target = 0.0;
                        }
                    }
                    Phase::Absorbing => {
                        let a = d.x.run(dt, 0.3, instant);
                        let b = d.y.run(dt, 0.3, instant);
                        if !d.absorbed && (d.icon_alpha() < 0.35 || instant) {
                            // 目的地「收下」：彈一下
                            d.absorbed = true;
                            d.tgt.target = 1.0;
                            if !instant {
                                d.tgt.v += 1.4;
                            }
                        }
                        if !a && !b {
                            d.phase = Phase::Working;
                            if d.done.is_none() {
                                d.bar_vis.target = 1.0;
                            }
                        }
                    }
                    Phase::Working => {
                        if let Some(f) = d.done {
                            if d.bar_vis.target == 0.0 {
                                // 動畫做完之前就裝好了：不閃進度條
                                finish = Some((d.mode, f));
                            } else {
                                d.bar.target = 1.0;
                                if d.bar.x > 0.995 || instant {
                                    let t = *d.done_at.get_or_insert(now);
                                    if t.elapsed().as_millis() > 180 || instant {
                                        finish = Some((d.mode, f));
                                    }
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        if let Some((m, f)) = finish {
            let info = self.info_for(m, f);
            self.go_to(Page::Info(info));
        }
    }

    pub fn work_progress(&mut self, p: f32) {
        if let Page::Drag(d) = &mut self.page {
            d.bar.target = p.max(d.bar.target);
        }
    }

    pub fn work_done(&mut self, f: Fail) {
        if let Page::Drag(d) = &mut self.page {
            d.done = Some(f);
        }
        self.last_tick = Instant::now();
    }

    fn start_absorb(&mut self, v: (f32, f32)) {
        let (mode, fail, ms) = (self.mode, self.fail, self.work_ms);
        let Page::Drag(d) = &mut self.page else {
            return;
        };
        d.phase = Phase::Absorbing;
        d.hovering = false;
        let (px, py) = d.pos();
        d.absorb_d0 = ((TARGET.0 - px).powi(2) + (TARGET.1 - py).powi(2))
            .sqrt()
            .max(1.0);
        for (s, t, v) in [
            (&mut d.x, TARGET.0 - HOME.0, v.0),
            (&mut d.y, TARGET.1 - HOME.1, v.1),
        ] {
            s.target = t;
            s.v = v;
            s.response = 0.3;
            s.damping = 1.0;
        }
        d.scale.target = ABSORB;
        d.scale.response = 0.3;
        d.ghost.target = 0.16;
        self.start_work = Some((mode, fail, ms));
        self.last_tick = Instant::now();
    }

    // ---------- 輸入 ----------

    pub fn hit(&self, x: f32, y: f32) -> Hit {
        if self.prev.is_some() {
            return if (x - CLOSE.0).hypot(y - CLOSE.1) < 14.0 {
                Hit::Close
            } else {
                Hit::None
            };
        }
        if (x - CLOSE.0).hypot(y - CLOSE.1) < 14.0 {
            return Hit::Close;
        }
        match &self.page {
            Page::Drag(d) => {
                if matches!(d.phase, Phase::Idle | Phase::Returning | Phase::Dragging) {
                    let (px, py) = d.pos();
                    let half = ICON * d.scale.x / 2.0;
                    if (x - px).abs() < half && (y - py).abs() < half {
                        return Hit::AppIcon;
                    }
                }
                Hit::None
            }
            Page::Info(i) => {
                let l = self.info_layout(i);
                for (n, r) in l.buttons.iter().enumerate() {
                    if inside(r, x, y) {
                        return Hit::Button(n);
                    }
                }
                if let Some(r) = &l.link
                    && inside(r, x, y)
                {
                    return Hit::Link;
                }
                if let Some(r) = &l.box_r
                    && inside(r, x, y)
                {
                    return Hit::Box;
                }
                Hit::None
            }
        }
    }

    pub fn mouse_down(&mut self, x: f32, y: f32) -> bool {
        let h = self.hit(x, y);
        self.pressed = Some(h);
        if h == Hit::AppIcon
            && let Page::Drag(d) = &mut self.page
        {
            let (px, py) = d.pos();
            d.phase = Phase::Dragging;
            d.grab = (x - px, y - py);
            d.samples.clear();
            d.scale.target = PICKUP;
            d.scale.response = 0.2;
            d.ghost.target = 0.16;
            d.x.v = 0.0;
            d.y.v = 0.0;
            self.last_tick = Instant::now();
            return true;
        }
        false
    }

    pub fn mouse_move(&mut self, x: f32, y: f32) {
        let dragging = matches!(&self.page, Page::Drag(d) if d.phase == Phase::Dragging);
        if !dragging {
            self.hover = self.hit(x, y);
            return;
        }
        let Page::Drag(d) = &mut self.page else {
            return;
        };
        let raw = (x - d.grab.0, y - d.grab.1);
        let now = Instant::now();
        d.samples.push((now, raw.0, raw.1));
        d.samples.retain(|(t, _, _)| (now - *t).as_millis() < 80);
        let dist = (TARGET.0 - raw.0).hypot(TARGET.1 - raw.1);
        let k = if dist < MAGNET_RANGE {
            MAGNET_STRENGTH * (1.0 - dist / MAGNET_RANGE)
        } else {
            0.0
        };
        let disp = (
            raw.0 + (TARGET.0 - raw.0) * k,
            raw.1 + (TARGET.1 - raw.1) * k,
        );
        d.x.x = disp.0 - HOME.0;
        d.y.x = disp.1 - HOME.1;
        d.x.target = d.x.x;
        d.y.target = d.y.x;
        // 重疊就算命中（目的地往外撐 HIT_TOLERANCE）
        let half = ICON * d.scale.x / 2.0;
        let reach = ICON / 2.0 + HIT_TOLERANCE + half;
        d.hovering = (disp.0 - TARGET.0).abs() < reach && (disp.1 - TARGET.1).abs() < reach;
        d.tgt.target = if d.hovering { HOVER } else { 1.0 };
    }

    /// 放開滑鼠（或滑鼠被搶走）。
    pub fn mouse_up(&mut self, x: f32, y: f32, cancelled: bool) {
        let pressed = self.pressed.take();
        let mut absorb = None;
        if let Page::Drag(d) = &mut self.page
            && d.phase == Phase::Dragging
        {
            let mut v = (0.0, 0.0);
            if let (Some(f), Some(l)) = (d.samples.first(), d.samples.last()) {
                let dt = (l.0 - f.0).as_secs_f32();
                if dt > 0.005 {
                    v = ((l.1 - f.1) / dt, (l.2 - f.2) / dt);
                }
            }
            if d.hovering && !cancelled {
                absorb = Some(v);
            } else {
                // 彈回原位，手上的速度交給彈簧（拖曳和動畫之間沒有接縫）
                d.phase = Phase::Returning;
                for (s, v) in [(&mut d.x, v.0), (&mut d.y, v.1)] {
                    s.target = 0.0;
                    s.v = v;
                    s.response = 0.3;
                    s.damping = 0.72;
                }
                d.scale.target = 1.0;
                d.tgt.target = 1.0;
                d.hovering = false;
            }
            self.last_tick = Instant::now();
        }
        if let Some(v) = absorb {
            self.start_absorb(v);
            return;
        }
        if cancelled {
            return;
        }
        // 按鈕：按下和放開都在同一個上面才算
        let h = self.hit(x, y);
        if pressed == Some(h) {
            self.activate(h);
        }
    }

    fn activate(&mut self, h: Hit) {
        match h {
            Hit::Close => self.quit = true,
            Hit::Link => {
                if let Page::Info(i) = &mut self.page {
                    i.open = !i.open;
                    i.box_h.target = i.box_target();
                    i.scroll.target = 0.0;
                    self.last_tick = Instant::now();
                }
            }
            Hit::Button(n) => {
                let act = match &self.page {
                    Page::Info(i) => i.buttons.get(n).map(|b| b.act),
                    _ => None,
                };
                match act {
                    Some(Act::Done) => {
                        self.show_toast("雛形：正式版按「完成」會關掉視窗");
                        self.go_to(Page::Drag(Drag::new(self.mode)));
                    }
                    Some(Act::OpenApp) => self.show_toast("雛形：正式版這裡會打開程式並關掉視窗"),
                    Some(Act::OpenFolder) => self.show_toast("雛形：正式版這裡會打開安裝資料夾"),
                    None => {}
                }
            }
            _ => {}
        }
    }

    pub fn wheel(&mut self, x: f32, y: f32, delta: f32) {
        if self.hit(x, y) != Hit::Box {
            return;
        }
        if let Page::Info(i) = &mut self.page {
            let max = i.max_scroll();
            i.scroll.target = (i.scroll.target - delta / 120.0 * LINE_H * 2.0).clamp(0.0, max);
            self.last_tick = Instant::now();
        }
    }

    /// Enter：拖曳頁等於拖進去；結果頁等於主要按鈕。
    pub fn enter(&mut self) {
        match &self.page {
            Page::Drag(d) if d.phase == Phase::Idle => self.start_absorb((0.0, 0.0)),
            Page::Info(i) => {
                if let Some(n) = i.buttons.iter().position(|b| b.primary) {
                    self.activate(Hit::Button(n));
                }
            }
            _ => {}
        }
    }

    pub fn cursor_hand(&self) -> bool {
        let dragging = matches!(&self.page, Page::Drag(d) if d.phase == Phase::Dragging);
        dragging
            || matches!(
                self.hover,
                Hit::AppIcon | Hit::Button(_) | Hit::Link | Hit::Close
            )
    }

    // ---------- 版面 ----------

    fn info_layout(&self, i: &Info) -> InfoLayout {
        let (_, msg_h) = measure(&self.dw, &i.msg, &self.fonts.msg, BOX_W);
        let title_h = 24.0;
        let bh = i.box_h.x.max(0.0);
        let mut h = 44.0 + 12.0 + title_h + 6.0 + msg_h + 20.0 + 32.0;
        if bh > 0.5 {
            h += bh + 16.0;
        }
        if i.has_link() {
            h += 10.0 + 18.0;
        }
        // 視覺重心微微偏上
        let top = ((H - h) / 2.0 - 6.0).round();
        let title_y = top + 44.0 + 12.0;
        let msg_y = title_y + title_h + 6.0;
        let mut y = msg_y + msg_h + 20.0;
        let box_r = if bh > 0.5 {
            let r = rect((W - BOX_W) / 2.0, y, (W + BOX_W) / 2.0, y + bh);
            y += bh + 16.0;
            Some(r)
        } else {
            None
        };
        let widths: Vec<f32> = i
            .buttons
            .iter()
            .map(|b| {
                (measure(&self.dw, &b.label, &self.fonts.button, 300.0).0 + 48.0)
                    .max(88.0)
                    .round()
            })
            .collect();
        let gap = 12.0;
        let total: f32 = widths.iter().sum::<f32>() + gap * (widths.len().saturating_sub(1)) as f32;
        let mut x = ((W - total) / 2.0).round();
        let mut buttons = Vec::new();
        for w in widths {
            buttons.push(rect(x, y, x + w, y + 32.0));
            x += w + gap;
        }
        y += 32.0;
        let link = i.has_link().then(|| {
            let label = if i.open {
                "隱藏詳細資訊"
            } else {
                "顯示詳細資訊"
            };
            let lw = measure(&self.dw, label, &self.fonts.link, 300.0).0 + 16.0;
            rect((W - lw) / 2.0, y + 10.0, (W + lw) / 2.0, y + 28.0)
        });
        InfoLayout {
            top,
            title_y,
            msg_y,
            msg_h,
            box_r,
            buttons,
            link,
        }
    }

    // ---------- 畫 ----------

    pub fn draw(&self, g: &Gfx) {
        let t = self.theme();
        let rt = &g.rt;
        // SAFETY: 一般 Direct2D 呼叫，PushLayer/PopLayer 成對
        unsafe {
            rt.SetTransform(&Matrix3x2::identity());
            rt.Clear(Some(&t.bg));
            let f = self.fade.x.clamp(0.0, 1.0);
            if let Some(prev) = &self.prev {
                self.with_layer(g, 1.0 - f, Matrix3x2::identity(), |a| {
                    self.draw_page(g, &t, prev, a)
                });
                // 新的一頁從 98% 長到 100%（減少動態時不縮放）
                let s = if self.reduced { 1.0 } else { 0.98 + 0.02 * f };
                let m = Matrix3x2::scale_around(
                    s,
                    s,
                    Vector2 {
                        X: W / 2.0,
                        Y: H / 2.0,
                    },
                );
                self.with_layer(g, f, m, |a| self.draw_page(g, &t, &self.page, a));
            } else {
                self.draw_page(g, &t, &self.page, 1.0);
            }
            rt.SetTransform(&Matrix3x2::identity());
            self.draw_close(g, &t);
            self.draw_toast(g, &t);
        }
    }

    fn with_layer(&self, g: &Gfx, opacity: f32, m: Matrix3x2, f: impl FnOnce(f32)) {
        if opacity <= 0.001 {
            return;
        }
        // SAFETY: PushLayer/PopLayer 成對；參數裡的 COM 指標都是 None
        unsafe {
            g.rt.SetTransform(&m);
            let p = D2D1_LAYER_PARAMETERS {
                contentBounds: rect(-1e6, -1e6, 1e6, 1e6),
                geometricMask: std::mem::ManuallyDrop::new(None),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2::identity(),
                opacity,
                opacityBrush: std::mem::ManuallyDrop::new(None),
                layerOptions: D2D1_LAYER_OPTIONS_NONE,
            };
            g.rt.PushLayer(&p, &g.layer);
            f(1.0);
            g.rt.PopLayer();
            g.rt.SetTransform(&Matrix3x2::identity());
        }
    }

    fn text(
        &self,
        g: &Gfx,
        s: &str,
        f: &IDWriteTextFormat,
        r: D2D_RECT_F,
        c: D2D1_COLOR_F,
        a: f32,
    ) {
        // SAFETY: 一般 Direct2D 呼叫
        unsafe {
            g.rt.DrawText(
                &wide(s),
                f,
                &r,
                g.color(c, a),
                D2D1_DRAW_TEXT_OPTIONS_NONE,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    fn draw_page(&self, g: &Gfx, t: &Theme, p: &Page, a: f32) {
        match p {
            Page::Drag(d) => self.draw_drag(g, t, d, a),
            Page::Info(i) => self.draw_info(g, t, i, a),
        }
    }

    /// 圖示畫在中心 (cx, cy)，大小 ICON × s。靜止時對齊像素才不會糊。
    fn icon(&self, g: &Gfx, bmp: Option<&ID2D1Bitmap>, cx: f32, cy: f32, s: f32, alpha: f32) {
        let Some(b) = bmp else { return };
        let half = ICON * s / 2.0;
        let (mut l, mut tp) = (cx - half, cy - half);
        if (s - 1.0).abs() < 0.0005 {
            let k = self.dpi / 96.0;
            l = (l * k).round() / k;
            tp = (tp * k).round() / k;
        }
        let r = rect(l, tp, l + ICON * s, tp + ICON * s);
        // SAFETY: 一般 Direct2D 呼叫
        unsafe {
            g.rt.DrawBitmap(
                b,
                Some(&r),
                alpha,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
        }
    }

    /// 原位殘影：只留形狀的剪影（舊專案的做法），讓人知道「這裡原本有東西」。
    fn silhouette(
        &self,
        g: &Gfx,
        t: &Theme,
        bmp: Option<&ID2D1Bitmap>,
        cx: f32,
        cy: f32,
        alpha: f32,
    ) {
        let Some(b) = bmp else { return };
        if alpha < 0.002 {
            return;
        }
        let k = self.dpi / 96.0;
        let l = ((cx - ICON / 2.0) * k).round() / k;
        let tp = ((cy - ICON / 2.0) * k).round() / k;
        // SAFETY: FillOpacityMask 要求不反鋸齒模式，畫完改回來
        unsafe {
            g.rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
            g.rt.FillOpacityMask(
                b,
                g.color(t.text, alpha),
                D2D1_OPACITY_MASK_CONTENT_GRAPHICS,
                Some(&rect(l, tp, l + ICON, tp + ICON)),
                None,
            );
            g.rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
    }

    fn draw_drag(&self, g: &Gfx, t: &Theme, d: &Drag, a: f32) {
        let n = &self.s.name;
        let install = d.mode == Mode::Install;
        // 目的地
        let tb = if install {
            g.folder.as_ref()
        } else if d.absorbed {
            g.trash_full.as_ref()
        } else {
            g.trash.as_ref()
        };
        self.icon(g, tb, TARGET.0, TARGET.1, d.tgt.x, a);
        let ly = TARGET.1 + ICON / 2.0 + 12.0;
        let col = |cx: f32, y: f32, h: f32| rect(cx - 80.0, y, cx + 80.0, y + h);
        let (tl, ts) = if install {
            (
                "安裝位置",
                "C:\\Users\\x\\AppData\\Local\\Programs\\Haze".to_string(),
            )
        } else {
            ("資源回收筒", String::new())
        };
        self.text(g, tl, &self.fonts.label, col(TARGET.0, ly, 20.0), t.text, a);
        if !ts.is_empty() {
            self.text(
                g,
                &ts,
                &self.fonts.sub,
                col(TARGET.0, ly + 22.0, 16.0),
                t.sub,
                a,
            );
        }

        // 箭頭
        let (ax, ay) = ((HOME.0 + TARGET.0) / 2.0, HOME.1);
        // SAFETY: 一般 Direct2D 呼叫
        unsafe {
            let b = g.color(t.arrow, a);
            let p = |x: f32, y: f32| Vector2 {
                X: ax + x,
                Y: ay + y,
            };
            g.rt.DrawLine(p(-9.0, 0.0), p(9.0, 0.0), b, 2.0, &g.round);
            g.rt.DrawLine(p(1.5, -7.5), p(9.0, 0.0), b, 2.0, &g.round);
            g.rt.DrawLine(p(1.5, 7.5), p(9.0, 0.0), b, 2.0, &g.round);
        }

        // 左欄：殘影、名稱、版本
        self.silhouette(g, t, g.app.as_ref(), HOME.0, HOME.1, d.ghost.x * a);
        self.text(g, n, &self.fonts.label, col(HOME.0, ly, 20.0), t.text, a);
        self.text(
            g,
            &self.s.version,
            &self.fonts.sub,
            col(HOME.0, ly + 22.0, 16.0),
            t.sub,
            a,
        );

        // 進度
        let bv = d.bar_vis.x.clamp(0.0, 1.0) * a;
        if bv > 0.002 {
            let y = 306.0;
            let s = if install {
                format!("正在安裝 {n}…")
            } else {
                format!("正在移除 {n}…")
            };
            self.text(
                g,
                &s,
                &self.fonts.sub,
                rect(140.0, y, 460.0, y + 16.0),
                t.sub,
                bv,
            );
            let ty = y + 22.0;
            let fill = 320.0 * d.bar.x.clamp(0.0, 1.0);
            // SAFETY: 一般 Direct2D 呼叫
            unsafe {
                let rr = |r: f32| D2D1_ROUNDED_RECT {
                    rect: rect(140.0, ty, 140.0 + r, ty + 4.0),
                    radiusX: 2.0,
                    radiusY: 2.0,
                };
                g.rt.FillRoundedRectangle(&rr(320.0), g.color(t.track, bv));
                if fill > 0.5 {
                    g.rt.FillRoundedRectangle(&rr(fill.max(4.0)), g.color(t.accent, bv));
                }
            }
        }

        // 底下一行提示（取代舊專案的「建立桌面捷徑」勾選框）
        let hint_a = a
            * (1.0 - d.bar_vis.x.clamp(0.0, 1.0))
            * if matches!(d.phase, Phase::Absorbing | Phase::Working) {
                0.0
            } else {
                1.0
            };
        if hint_a > 0.002 {
            let s = if install {
                format!("把 {n} 拖進資料夾就會開始安裝")
            } else {
                format!("把 {n} 拖到資源回收筒就會解除安裝")
            };
            self.text(
                g,
                &s,
                &self.fonts.sub,
                rect(0.0, H - 40.0, W, H - 22.0),
                t.sub,
                hint_a,
            );
        }

        // 拖著的圖示畫在最上面
        let ia = d.icon_alpha() * a;
        if ia > 0.002 {
            let (px, py) = d.pos();
            self.icon(g, g.app.as_ref(), px, py, d.scale.x, ia);
        }
    }

    fn draw_info(&self, g: &Gfx, t: &Theme, i: &Info, a: f32) {
        let l = self.info_layout(i);
        let (cx, cy) = (W / 2.0, l.top + 22.0);
        let color = match i.glyph {
            Glyph::Check => t.green,
            Glyph::Cross => t.red,
            Glyph::Bang => t.orange,
            Glyph::Info => t.accent,
        };
        // SAFETY: 一般 Direct2D 呼叫
        unsafe {
            g.rt.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 { X: cx, Y: cy },
                    radiusX: 22.0,
                    radiusY: 22.0,
                },
                g.color(color, a),
            );
            let w = g.color(rgba(0xffffff, 1.0), a);
            let p = |x: f32, y: f32| Vector2 {
                X: cx + x,
                Y: cy + y,
            };
            match i.glyph {
                Glyph::Check => {
                    g.rt.DrawLine(p(-8.0, 0.5), p(-3.0, 5.5), w, 2.5, &g.round);
                    g.rt.DrawLine(p(-3.0, 5.5), p(8.0, -5.5), w, 2.5, &g.round);
                }
                Glyph::Cross => {
                    g.rt.DrawLine(p(-6.0, -6.0), p(6.0, 6.0), w, 2.5, &g.round);
                    g.rt.DrawLine(p(-6.0, 6.0), p(6.0, -6.0), w, 2.5, &g.round);
                }
                Glyph::Bang => {
                    g.rt.DrawLine(p(0.0, -8.0), p(0.0, 2.0), w, 2.5, &g.round);
                    g.rt.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: p(0.0, 7.5),
                            radiusX: 1.6,
                            radiusY: 1.6,
                        },
                        w,
                    );
                }
                Glyph::Info => {
                    g.rt.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: p(0.0, -7.5),
                            radiusX: 1.6,
                            radiusY: 1.6,
                        },
                        w,
                    );
                    g.rt.DrawLine(p(0.0, -2.0), p(0.0, 8.0), w, 2.5, &g.round);
                }
            }
        }
        self.text(
            g,
            &i.title,
            &self.fonts.title,
            rect(40.0, l.title_y, W - 40.0, l.title_y + 24.0),
            t.text,
            a,
        );
        self.text(
            g,
            &i.msg,
            &self.fonts.msg,
            rect(
                (W - BOX_W) / 2.0,
                l.msg_y,
                (W + BOX_W) / 2.0,
                l.msg_y + l.msg_h + 4.0,
            ),
            t.sub,
            a,
        );

        if let Some(r) = l.box_r {
            // SAFETY: 一般 Direct2D 呼叫，PushAxisAlignedClip/Pop 成對
            unsafe {
                let rr = D2D1_ROUNDED_RECT {
                    rect: r,
                    radiusX: 10.0,
                    radiusY: 10.0,
                };
                g.rt.FillRoundedRectangle(&rr, g.color(t.box_bg, a));
                g.rt.DrawRoundedRectangle(&rr, g.color(t.box_border, a), 1.0, None);
                g.rt.PushAxisAlignedClip(
                    &rect(r.left, r.top + 1.0, r.right, r.bottom - 1.0),
                    D2D1_ANTIALIAS_MODE_ALIASED,
                );
                let mut y = r.top + BOX_PAD - i.scroll.x;
                for line in &i.lines {
                    self.text(
                        g,
                        line,
                        &self.fonts.list,
                        rect(r.left + 14.0, y, r.right - 14.0, y + LINE_H),
                        t.text,
                        a,
                    );
                    y += LINE_H;
                }
                g.rt.PopAxisAlignedClip();
                // 捲動條：內容放不下才出現
                let content = i.content_h();
                let vis = r.bottom - r.top;
                if content > vis + 0.5 {
                    let bar_h = (vis - 8.0) * vis / content;
                    let top = r.top
                        + 4.0
                        + (vis - 8.0 - bar_h) * (i.scroll.x / (content - vis)).clamp(0.0, 1.0);
                    let rr = D2D1_ROUNDED_RECT {
                        rect: rect(r.right - 7.0, top, r.right - 4.0, top + bar_h),
                        radiusX: 1.5,
                        radiusY: 1.5,
                    };
                    g.rt.FillRoundedRectangle(&rr, g.color(t.sub, a * 0.5));
                }
            }
        }

        for (n, (b, r)) in i.buttons.iter().zip(&l.buttons).enumerate() {
            let hot = self.prev.is_none() && self.hover == Hit::Button(n);
            let down = hot && self.pressed == Some(Hit::Button(n));
            let fill = match (b.primary, hot) {
                (true, false) => t.accent,
                (true, true) => t.accent_hover,
                (false, false) => t.btn2,
                (false, true) => t.btn2_hover,
            };
            let fg = if b.primary {
                rgba(0xffffff, 1.0)
            } else {
                t.text
            };
            // 按下去的當下就縮一點（回饋在按下時，不是放開時）
            let s = if down { 0.97 } else { 1.0 };
            let (cx, cy) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
            // SAFETY: 一般 Direct2D 呼叫
            unsafe {
                let mut old = Matrix3x2::identity();
                g.rt.GetTransform(&mut old);
                g.rt.SetTransform(&(Matrix3x2::scale_around(s, s, Vector2 { X: cx, Y: cy }) * old));
                let rr = D2D1_ROUNDED_RECT {
                    rect: *r,
                    radiusX: 16.0,
                    radiusY: 16.0,
                };
                g.rt.FillRoundedRectangle(&rr, g.color(fill, a));
                // 中文字型上下不對稱，往下補 1 px（舊專案量過偏上約 3 px）
                self.text(
                    g,
                    &b.label,
                    &self.fonts.button,
                    rect(r.left, r.top + 7.0, r.right, r.bottom),
                    fg,
                    a,
                );
                g.rt.SetTransform(&old);
            }
        }

        if let Some(r) = l.link {
            let hot = self.prev.is_none() && self.hover == Hit::Link;
            let label = if i.open {
                "隱藏詳細資訊"
            } else {
                "顯示詳細資訊"
            };
            self.text(
                g,
                label,
                &self.fonts.link,
                r,
                if hot { t.text } else { t.sub },
                a,
            );
        }
    }

    fn draw_close(&self, g: &Gfx, t: &Theme) {
        let hot = self.hover == Hit::Close;
        // SAFETY: 一般 Direct2D 呼叫
        unsafe {
            if hot {
                g.rt.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 {
                            X: CLOSE.0,
                            Y: CLOSE.1,
                        },
                        radiusX: 12.0,
                        radiusY: 12.0,
                    },
                    g.color(t.hover, 1.0),
                );
            }
            let b = g.color(if hot { t.text } else { t.close }, 1.0);
            let p = |x: f32, y: f32| Vector2 {
                X: CLOSE.0 + x,
                Y: CLOSE.1 + y,
            };
            g.rt.DrawLine(p(-4.5, -4.5), p(4.5, 4.5), b, 1.5, &g.round);
            g.rt.DrawLine(p(-4.5, 4.5), p(4.5, -4.5), b, 1.5, &g.round);
        }
    }

    fn draw_toast(&self, g: &Gfx, t: &Theme) {
        let Some((s, _)) = &self.toast else { return };
        let a = self.toast_a.x.clamp(0.0, 1.0);
        if a < 0.002 {
            return;
        }
        let w = measure(&self.dw, s, &self.fonts.toast, 560.0).0 + 28.0;
        let r = rect((W - w) / 2.0, 14.0, (W + w) / 2.0, 42.0);
        // SAFETY: 一般 Direct2D 呼叫
        unsafe {
            let rr = D2D1_ROUNDED_RECT {
                rect: r,
                radiusX: 14.0,
                radiusY: 14.0,
            };
            g.rt.FillRoundedRectangle(&rr, g.color(t.text, a * 0.85));
        }
        self.text(
            g,
            s,
            &self.fonts.toast,
            rect(r.left, r.top + 6.0, r.right, r.bottom),
            t.bg,
            a,
        );
    }

    // ---------- 開發用的鍵 ----------

    pub fn dev_key(&mut self, ch: char) {
        match ch {
            '1'..='9' => self.scenario(ch as u32 - '0' as u32),
            'Q' => self.set_work(250),
            'W' => self.set_work(1500),
            'E' => self.set_work(5000),
            'F' => {
                self.fail = match self.fail {
                    Fail::None => Fail::RolledBack,
                    Fail::RolledBack => Fail::Incomplete,
                    Fail::Incomplete => Fail::None,
                };
                self.show_toast(&format!("下一次假裝{}", self.fail.name()));
            }
            'K' => {
                self.kept = !self.kept;
                self.show_toast(if self.kept {
                    "解除安裝會留下改過的檔案"
                } else {
                    "解除安裝不留東西"
                });
            }
            'D' => {
                self.dark = !self.dark;
                self.show_toast(if self.dark { "深色" } else { "淺色" });
            }
            'M' => {
                self.reduced = !self.reduced;
                self.show_toast(if self.reduced {
                    "減少動態：開"
                } else {
                    "減少動態：關"
                });
            }
            'S' => {
                self.slow = !self.slow;
                self.show_toast(if self.slow {
                    "慢動作 ×5"
                } else {
                    "正常速度"
                });
            }
            _ => {}
        }
        self.last_tick = Instant::now();
    }

    fn set_work(&mut self, ms: u32) {
        self.work_ms = ms;
        self.show_toast(&format!("假裝安裝要 {:.2} 秒", ms as f32 / 1000.0));
    }
}

fn inside(r: &D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}
