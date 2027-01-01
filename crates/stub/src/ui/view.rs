//! 畫面：拖曳頁（安裝／解除安裝）和結果頁（完成、失敗、擋下來、留下的檔案）。
//! 版面照舊專案（600×420、圖示 90、三欄），所有座標都是邏輯單位（DIP）。
//! 視窗有四種比例，隨大小改變的位置都由 [`Layout`] 提供（ADR-0023）。

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows_numerics::{Matrix3x2, Vector2};

use super::bar::{self, DragBar, DragInput, InfoBar, InfoInput, Note};
use super::gfx::*;
use super::texts;
use super::{
    Arrow, Aspect, Blocked, Cause, ConflictPrompt, InstallKind, Location, LocationReason, Mode,
    Outcome, Recycled, Screen,
};
use crate::busy::{BusyApp, BusyKind};
use crate::item::Item;
use ui::color::*;
use ui::geom::*;
use ui::i18n::Text;
use ui::shadow::*;
use ui::shape::smooth_rect;
use ui::spring::Spring;
use ui::text::measure;

pub const ICON: f32 = 128.0;
/// 只有最上面這一條可以拖動視窗，像標題列（2026-12-14 使用者要求；原本空白處都能拖）。
/// 高度跟關閉鈕對稱：關閉鈕中心離上緣 28，這條就是 56
const DRAG_BAR: f32 = 56.0;
/// 命中判定往外撐幾 px（舊專案的值）。
const HIT_TOLERANCE: f32 = 25.0;
/// 靠近目的地時被拉過去（舊專案的值）。
const MAGNET_RANGE: f32 = 150.0;
const MAGNET_STRENGTH: f32 = 0.20;
const PICKUP: f32 = 1.06;
const HOVER: f32 = 1.08;
const ABSORB: f32 = 0.34;
/// 復原時回收筒「吐出來」的彈跳：往外推的速度。約 75 ms 鼓到 1.08 倍（跟滑鼠移上去一樣大），
/// 彈回來時稍微縮過頭一點，半秒內停好
const SPIT_KICK: f32 = 2.6;
const BOX_W: f32 = 400.0;
/// 在標點後面換行時，說明文字為了配合標點最多可以增加到的行數。
const MSG_BREAK_MAX_LINES: usize = 4;
/// 不在句子結尾換行時增加的成本（DIP）。
const MID_SENTENCE_COST: f32 = 40.0;
const LINE_H: f32 = 18.0;
const BOX_PAD: f32 = 10.0;
const BOX_MAX_LINES: f32 = 5.0;
/// 結果符號放大：從 POP_FROM 倍長到原本大小，不過頭（2026-12-13 改）。
/// 原本從 0.5 倍彈出、過頭到 1.04 倍，使用者覺得「拖泥帶水」：結果是放手好幾秒之後才出來的，
/// 已經不是接續手勢的動量，照 Apple 的原則不該彈；NN/g 也說換頁 200–300 ms 就夠。
const POP_FROM: f32 = 0.85;
const POP_RESPONSE: f32 = 0.3;
const POP_DAMPING: f32 = 1.0;
/// 資訊區改變高度的速度。阻尼是 1，不會超過目標再回來。
const BAR_RESPONSE: f32 = 0.35;
/// 換頁的速度：臨界阻尼，大約 0.3 秒停穩（0.18 秒就到 95%）。
const FADE_RESPONSE: f32 = 0.24;
/// 換頁是「先淡出、再淡入」（Material 的 fade through）：舊的一頁在進度到這裡之前就消失……
const FADE_OUT_END: f32 = 0.35;
/// ……新的一頁從這裡才開始淡入。兩頁幾乎不會同時半透明疊在一起，那個重疊就是拖泥帶水的來源。
const FADE_IN_START: f32 = 0.25;
/// 解除安裝：圖示收進回收筒後先等這麼久，這段時間可以按「復原」（舊專案的做法，任務單 025）。
/// 沒有確認視窗：容易被盲目點過去，也跟「只留拖曳手勢」的方向矛盾。
const GRACE_SECS: f32 = 4.0;
/// 倒數結束時進度條到 25%，真正的進度接在 25%～100%。
const GRACE_BAR: f32 = 0.25;
/// 「正在結束」的畫面最少顯示的時間，避免結果很快回來時畫面閃爍。
const ENDING_MIN: Duration = Duration::from_millis(500);
/// 完成頁最多有三個按鈕，另外兩個加間距約 270，視窗寬 600、左右各留 32 後剩 536，所以主要按鈕最多約 240。
const OPEN_BTN_MAX_W: f32 = 240.0;
/// 進度文字和「安裝到」按鈕文字的寬度上限。名稱放不下時只縮短名稱。
const PROGRESS_W: f32 = 320.0;
const INSTALL_TO_W: f32 = 300.0;

/// 隨視窗比例改變的位置。圖示下方的內容和圖示保持固定的垂直距離。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub w: f32,
    pub h: f32,
    /// App 圖示原位的中心
    pub home: (f32, f32),
    /// 目的地圖示的中心
    pub target: (f32, f32),
    /// 圖示是不是上下排列（直式視窗）
    pub vertical: bool,
    /// 箭頭的中心
    pub arrow: (f32, f32),
    /// 關閉鈕的中心。放右上角：Windows 的使用者習慣在那裡找關閉（熟悉感優先於照搬 macOS）
    pub close: (f32, f32),
    /// 圖示下方的內容要往下移多少（相對於 10:7）
    pub dy: f32,
    /// 結果頁標題的寬度上限。名稱放不下時只縮短名稱。
    pub title_w: f32,
    /// 「復原」按鈕的上緣：進度條下方
    pub undo_top: f32,
    /// 拖曳頁下方範圍勾選框那一列的垂直中心
    pub opt_y: f32,
    /// 完成頁「開啟「名稱」」按鈕的寬度上限
    pub open_max: f32,
    /// 清單框最多顯示的行數
    pub box_lines: f32,
}

impl Layout {
    pub fn new(aspect: Aspect) -> Self {
        let (w, h) = aspect.size();
        let (w, h) = (w as f32, h as f32);
        let vertical = aspect == Aspect::Portrait;
        // `dx` 是圖示和水平中心的距離，兩個 y 是 App 圖示和目的地圖示的中心
        let (dx, home_y, y) = match aspect {
            Aspect::Standard => (150.0, 196.0, 196.0),
            Aspect::Wide => (180.0, 189.0, 189.0),
            Aspect::Classic => (150.0, 210.0, 210.0),
            Aspect::Square => (135.0, 252.0, 252.0),
            Aspect::Portrait => (0.0, 116.0, 372.0),
        };
        // 下方的內容跟著目的地走
        let dy = y - 196.0;
        Self {
            w,
            h,
            home: (w / 2.0 - dx, home_y),
            target: (w / 2.0 + dx, y),
            vertical,
            arrow: (w / 2.0, if vertical { 270.0 } else { y }),
            close: (w - 28.0, 28.0),
            dy,
            title_w: w - 80.0,
            undo_top: if vertical { 562.0 } else { 352.0 + dy },
            opt_y: 366.0 + dy,
            // 視窗比 600 窄時，三個按鈕要放得下
            // 直式視窗的三個按鈕放不下時分成兩列
            open_max: if vertical {
                OPEN_BTN_MAX_W
            } else {
                (w - 360.0).min(OPEN_BTN_MAX_W)
            },
            // 視窗比較矮時清單少顯示幾行
            box_lines: if h < 420.0 {
                BOX_MAX_LINES - 1.0
            } else {
                BOX_MAX_LINES
            },
        }
    }

    /// 有背景圖時的圖示位置。`bar_h` 是視窗開啟時資訊區的高度，上面的範圍是圖片區。
    /// 只改變三個垂直位置，水平位置和沒有背景圖時相同。
    pub fn staged(aspect: Aspect, bar_h: f32) -> Self {
        let mut l = Self::new(aspect);
        let stage = l.h - bar_h;
        if l.vertical {
            let top = ((stage - 396.0) / 2.0 + 2.0).round();
            l.home.1 = top + 64.0;
            l.arrow.1 = top + 206.0;
            l.target.1 = top + 300.0;
        } else {
            let y = ((stage - 158.0) / 2.0 + 4.0).round() + 64.0;
            l.home.1 = y;
            l.arrow.1 = y;
            l.target.1 = y;
        }
        l
    }

    /// 圖示名稱的筆畫中心。`target` 是真時取目的地的名稱。直式視窗的目的地名稱比較靠近
    /// 資料夾，因為資料夾圖片的下緣有比較多空白。
    fn name_center(&self, target: bool) -> (f32, f32) {
        let (x, y) = if target { self.target } else { self.home };
        (
            x,
            y + if target && self.vertical {
                70.0
            } else {
                NAME_BELOW
            },
        )
    }
}

/// 內建箭頭和圖片區關閉按鈕的線寬。
const ARROW_W: f32 = 2.0;
const CLOSE_W: f32 = 1.5;
/// 圖示靜止時陰影的拿起程度。資料夾一直是這個值。
const REST_LIFT: f32 = 0.0;
/// 解除安裝畫面 App 圖示的焦點框：往圖示外擴的距離、圓角、線寬，以及有背景圖時外側白線的寬度。
const ICON_RING_GROW: f32 = 5.0;
const ICON_RING_RADIUS: f32 = 34.0;
const ICON_RING_W: f32 = 2.5;
const ICON_RING_EDGE_W: f32 = 1.0;
/// 圖片上的名稱寬度上限。
const NAME_MAX_W: f32 = 160.0;
/// 資訊區以上至少要有這麼高，結果頁才顯示 App 圖示。
const STAGE_MIN_H: f32 = 196.0;
/// 圖片上的名稱和圖示中心的垂直距離。
const NAME_BELOW: f32 = 82.0;
/// 資訊區的進度文字、進度條和「復原」之間的間距。
const PROGRESS_GAP: f32 = 14.0;
/// 解除安裝可以復原時，進度條至少要有這麼寬。
const UNDO_BAR_MIN_W: f32 = 60.0;
/// 進度條緩慢前進的上限，是回報的進度到 [`CREEP_END`] 之間的這個比例。
const CREEP_SHARE: f32 = 0.3;
const CREEP_END: f32 = 0.99;
/// 緩慢前進的時間常數（秒）。
const CREEP_TAU: f32 = 15.0;
/// 回報進度之後等這麼久才開始緩慢前進（秒）。
const CREEP_DELAY: f32 = 0.5;
/// 停了這麼久才顯示拖曳以外操作的說明（秒）。
const HINT_DELAY: f32 = 4.0;
/// 游標移動達到這個距離才算拖曳。
const DRAG_SLOP: f32 = 4.0;

/// 兩次回報之間讓進度條緩慢前進需要的資料。
#[derive(Clone, Copy, Default)]
struct Creep {
    /// 最近一次回報的進度
    reported: f32,
    /// 最近一次回報之後經過的秒數
    idle: f32,
}

/// 文字連結的畫法。
struct LinkStyle<'a> {
    font: &'a IDWriteTextFormat,
    baseline: f32,
    hot: bool,
    down: bool,
    focused: bool,
}
/// 盾牌的大小，以及它和目的地名稱的間距。
const SHIELD_SIZE: f32 = 16.0;
const SHIELD_GAP: f32 = 6.0;
/// 名稱的實色底色比內容左右各寬這麼多。
const PLATE_PAD: f32 = 8.0;

/// 圖片上名稱的文字框。
fn name_rect((cx, cy): (f32, f32)) -> D2D_RECT_F {
    bar::line_rect(cx - NAME_MAX_W / 2.0, cx + NAME_MAX_W / 2.0, cy, 14.0)
}

/// 資訊區的細線和次要按鈕的邊框。
fn divider(dark: bool, light_alpha: f32, dark_alpha: f32) -> D2D1_COLOR_F {
    if dark {
        rgba(0xffffff, dark_alpha)
    } else {
        rgba(0x000000, light_alpha)
    }
}

/// 有背景圖時量好的文字寬度。這些文字在畫面執行期間不會改變。
struct Measured {
    /// 版本或降版警告
    note: Option<(String, Note)>,
    /// 兩個範圍的安裝路徑中較寬的那一個
    path_w: f32,
    /// 「變更…」的寬度
    change_w: f32,
    scope_w: Option<f32>,
    /// 拒絕說明的寬度
    denied_w: f32,
    /// 圖片上 App 名稱和目的地名稱的寬度
    name_w: [f32; 2],
    /// 進度文字和取消中的文字較寬的那一個，進度條的左緣由它決定
    progress_w: f32,
    /// 安裝中「取消」文字框的寬度
    cancel_w: f32,
    /// 拖曳以外操作的說明的寬度。解除安裝畫面是 0
    hint_w: f32,
}

/// 名稱放不下時保留哪一部分。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Keep {
    /// 保留開頭，例如「Northwind Photo…」。
    Start,
    /// 保留開頭和結尾，例如「企業級跨平台…專業版 2」。
    Ends,
}

/// 把名稱縮短到只保留 `k` 個字元叢集。`bounds` 是叢集邊界的位元組位置，包含 0 和名稱長度，
/// `k` 要小於叢集總數。
fn shorten(name: &str, bounds: &[usize], k: usize, keep: Keep) -> String {
    let tail = match keep {
        Keep::Ends if k > 0 => (k / 2).clamp(1, 6),
        Keep::Ends | Keep::Start => 0,
    };
    let head = &name[..bounds[k - tail]];
    let tail = &name[bounds[bounds.len() - 1 - tail]..];
    format!("{}…{}", head.trim_end(), tail.trim_start())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    None,
    Close,
    AppIcon,
    Button(usize),
    /// 拖曳頁的目的地（滑上去會顯示安裝路徑）
    Target,
    Box,
    /// 拖曳頁下方的範圍勾選框
    Scope,
    /// 完成畫面的「建立桌面捷徑」勾選框
    Desktop,
    /// 拖曳頁的「變更…」
    ChangeLocation,
    /// 安裝中的「取消」
    Cancel,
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
    /// 拿起來多高（0 = 放在原位，1 = 拿在手上），決定底下影子的深淺和距離
    lift: Spring,
    bar_vis: Spring,
    bar: Spring,
    /// 安裝路徑（滑到資料夾上、或拖曳中才出現）
    path: Spring,
    grab: (f32, f32),
    /// 按下圖示時游標的位置
    press: (f32, f32),
    /// 按下之後游標是否移動過 [`DRAG_SLOP`]
    moved: bool,
    samples: Vec<(Instant, f32, f32)>,
    hovering: bool,
    absorbed: bool,
    absorb_d0: f32,
    /// 收下的動畫結束後要換到撞名的頁面
    ask: bool,
    /// 解除安裝收下之後的倒數：已經過了幾秒。`None` ＝ 沒在倒數（還沒收下，或已經開始做）
    grace: Option<f32>,
    /// 「復原」按鈕的透明度
    undo: Spring,
    /// 復原時圖示從目的地淡入回來（1 ＝ 完全顯示）
    revive: Spring,
    /// 復原時回收筒「吐出來」的彈跳，乘在回收筒的縮放上（平常是 1）
    spit: Spring,
    done: Option<Outcome>,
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
            lift: Spring::new(0.0, 0.2, 1.0),
            bar_vis: Spring::new(0.0, 0.25, 1.0),
            bar: Spring::new(0.0, 0.25, 1.0),
            path: Spring::new(0.0, 0.2, 1.0),
            grab: (0.0, 0.0),
            press: (0.0, 0.0),
            moved: false,
            samples: Vec::new(),
            hovering: false,
            absorbed: false,
            absorb_d0: 1.0,
            ask: false,
            grace: None,
            undo: Spring::new(0.0, 0.2, 1.0),
            revive: Spring::new(1.0, 0.3, 1.0),
            // 阻尼小於 1：會稍微縮過頭再回來，才有彈一下的感覺
            spit: Spring::new(1.0, 0.4, 0.5),
            done: None,
            done_at: None,
        }
    }

    fn pos(&self, l: &Layout) -> (f32, f32) {
        (l.home.0 + self.x.x, l.home.1 + self.y.x)
    }

    fn icon_alpha(&self, l: &Layout) -> f32 {
        let base = match self.phase {
            Phase::Absorbing => {
                let (px, py) = self.pos(l);
                let d = ((l.target.0 - px).powi(2) + (l.target.1 - py).powi(2)).sqrt();
                let t = (d / self.absorb_d0).clamp(0.0, 1.0);
                t * t * (3.0 - 2.0 * t)
            }
            Phase::Working => 0.0,
            _ => 1.0,
        };
        base * self.revive.x.clamp(0.0, 1.0)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Glyph {
    Check,
    Cross,
    /// 使用者自己取消：灰色的叉（不是錯誤，不用紅色）
    Stopped,
    Bang,
    Info,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Act {
    Done,
    OpenApp,
    OpenFolder,
    /// 撞名的詢問頁按了「取消」：回到拖曳頁
    Back,
    /// 撞名的詢問頁按了「安裝到…」：改用改裝的位置開始
    UseProposed,
    /// 回到拖曳頁並開啟選擇資料夾的視窗
    PickAgain,
    /// 改用建議的安裝位置
    UseSuggested,
    /// 按了「結束並繼續」
    EndApps,
    /// 程式正在執行或使用中的頁面按了「再試一次」
    RetryEnd,
    /// 按了「強制結束」
    ForceEnd,
    /// 解除安裝完成畫面按了「移到資源回收筒」
    Recycle,
}

/// 程式正在使用檔案時，目前是哪一個階段。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stage {
    First,
    /// 要求結束之後仍有程式在執行
    Left,
    /// 強制結束之後仍有程式在執行
    ForceFailed,
}

/// 「正在結束」畫面的狀態。
struct Ending {
    /// 畫面開始顯示的時間
    started: Instant,
    /// 已經收到、還沒有處理的結果
    result: Option<Outcome>,
}

struct Btn {
    label: String,
    act: Act,
    primary: bool,
    /// 按下去會遺失資料的動作。次要按鈕的文字使用紅色。
    danger: bool,
}

pub struct Info {
    glyph: Glyph,
    title: String,
    msg: String,
    /// 繪製和量測高度用的說明文字，可能含有換行。
    msg_draw: String,
    /// 內文換行的寬度。建立頁面時算一次，繪製時直接使用。
    msg_w: f32,
    lines: Vec<String>,
    buttons: Vec<Btn>,
    box_h: Spring,
    /// 清單框最多顯示的行數
    box_lines: f32,
    scroll: Spring,
    /// 結果符號（打勾、叉叉…）的大小：做完時從小彈出來，稍微過頭再回到原大小
    pop: Spring,
    /// 這一次安裝建立了桌面捷徑的完成畫面才是 `Some`。
    desktop: Option<DesktopCheck>,
    /// 已經要求移到資源回收筒，還沒有收到結果。
    recycling: bool,
}

/// 完成畫面的「建立桌面捷徑」勾選框。
struct DesktopCheck {
    /// 畫面顯示的狀態。
    on: bool,
    /// 已經送出要求，還沒有收到結果。
    pending: bool,
    /// 還能不能操作。
    usable: bool,
}

impl Info {
    fn new(
        glyph: Glyph,
        title: String,
        msg: String,
        lines: Vec<String>,
        buttons: Vec<Btn>,
    ) -> Self {
        let mut i = Self {
            glyph,
            title,
            msg_draw: msg.clone(),
            msg,
            msg_w: BOX_W,
            lines,
            buttons,
            box_h: Spring::new(0.0, 0.3, 1.0),
            box_lines: BOX_MAX_LINES,
            scroll: Spring::new(0.0, 0.2, 1.0),
            pop: Spring::new(1.0, POP_RESPONSE, POP_DAMPING),
            desktop: None,
            recycling: false,
        };
        i.fit_box();
        i
    }

    /// 清單框的高度直接設成目標值。
    fn fit_box(&mut self) {
        self.box_h.target = self.box_target();
        self.box_h.settle();
    }

    fn content_h(&self) -> f32 {
        self.lines.len() as f32 * LINE_H + BOX_PAD * 2.0
    }

    fn box_target(&self) -> f32 {
        if self.lines.is_empty() {
            0.0
        } else {
            self.content_h()
                .min(self.box_lines * LINE_H + BOX_PAD * 2.0)
        }
    }

    fn max_scroll(&self) -> f32 {
        (self.content_h() - self.box_target()).max(0.0)
    }

    /// 第 `n` 個按鈕現在是不是不能按。
    fn disabled(&self, n: usize) -> bool {
        self.recycling && self.buttons.get(n).is_some_and(|b| b.act == Act::Recycle)
    }
}

/// 說明文字可以換行的位置（UTF-8 位元組索引），以及這個位置是否在句子的結尾。
/// 只列標點後面的位置，不包含開頭和結尾。
fn punctuation_breaks(msg: &str) -> Vec<(usize, bool)> {
    let mut found = Vec::new();
    // 引號裡面是程式或資料夾的名稱，其中的標點不算
    let mut depth = 0usize;
    let mut chars = msg.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        match c {
            '「' | '“' => depth += 1,
            '」' | '”' => depth = depth.saturating_sub(1),
            '。' | '、' | '，' | '：' | '；' if depth == 0 => {
                let mut at = i + c.len_utf8();
                // 結尾符號要和前面的標點留在同一行
                while let Some((j, close)) =
                    chars.next_if(|&(_, c)| matches!(c, '」' | '”' | '』' | '）'))
                {
                    at = j + close.len_utf8();
                }
                if at < msg.len() {
                    found.push((at, c == '。'));
                }
            }
            _ => {}
        }
    }
    found
}

/// 列舉分成 `lines` 行的所有組合，把成本最低的留在 `best`。`chosen` 是已經選定的行首，
/// `so_far` 是目前最寬一行的寬度和換行的成本。位置由前往後列舉，只有成本更低時才取代，
/// 所以成本相同時保留換行位置較前面的組合。
fn best_breaks(
    points: &[(usize, bool)],
    widths: &[Vec<f32>],
    lines: usize,
    chosen: &mut Vec<usize>,
    so_far: (f32, f32),
    best: &mut Option<(f32, Vec<usize>)>,
) {
    let from = chosen.last().copied().unwrap_or(0);
    let end = points.len() - 1;
    let (widest, penalty) = so_far;
    if chosen.len() == lines {
        let w = widths[from][end];
        let cost = widest.max(w) + penalty;
        if w <= BOX_W && best.as_ref().is_none_or(|(c, _)| cost < *c) {
            let mut all = chosen.clone();
            all.push(end);
            *best = Some((cost, all));
        }
        return;
    }
    for next in from + 1..end {
        let w = widths[from][next];
        if w > BOX_W {
            continue;
        }
        let extra = if points[next].1 {
            0.0
        } else {
            MID_SENTENCE_COST
        };
        chosen.push(next);
        best_breaks(
            points,
            widths,
            lines,
            chosen,
            (widest.max(w), penalty + extra),
            best,
        );
        chosen.pop();
    }
}

/// 使用拖曳頁位置的圖片區，會隨頁面改變的部分。
struct HomeStage<'a> {
    /// 原位淡影的不透明度
    ghost: f32,
    /// 目的地圖示的大小
    scale: f32,
    /// 資源回收筒裝滿的程度，0 是空的，1 是裝滿的。安裝畫面不使用
    full: f32,
    /// 畫在圖片區原位的 App 圖示的不透明度
    icon: f32,
    /// 畫在資訊區上面的拖曳中圖示，以及它的不透明度
    dragged: Option<(&'a Drag, f32)>,
}

/// 鍵盤焦點可以停留的項目。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stop {
    /// 結果頁的第幾個按鈕
    Button(usize),
    /// 完成畫面的桌面捷徑勾選框
    Desktop,
    /// 解除安裝倒數中的「復原」
    Undo,
    /// 拖曳頁的「變更…」
    Change,
    /// 拖曳頁的安裝範圍勾選框
    Scope,
    /// 解除安裝畫面的 App 圖示
    AppIcon,
    /// 安裝中的「取消」
    Cancel,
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
    /// 桌面捷徑勾選框的點擊範圍。
    desktop: Option<D2D_RECT_F>,
}

/// 畫一顆按鈕時的樣式和狀態。
#[derive(Clone, Copy)]
struct BtnStyle {
    primary: bool,
    hot: bool,
    down: bool,
    focused: bool,
    danger: bool,
}

fn btn(label: &str, act: Act, primary: bool) -> Btn {
    Btn {
        label: label.to_string(),
        act,
        primary,
        danger: false,
    }
}

/// 按鈕放不下一列時，移到上一列的是哪一個。「在檔案總管中顯示」優先，其次是「強制結束」，
/// 兩者都沒有時是第一個。
fn upper_button(buttons: &[Btn]) -> usize {
    let find = |act| buttons.iter().position(|b| b.act == act);
    find(Act::OpenFolder)
        .or_else(|| find(Act::ForceEnd))
        .unwrap_or(0)
}

/// 盾牌加文字置中在 `cx` 時，盾牌左緣和文字左緣的 x。`tw` 是文字寬度。
fn shield_label_x(cx: f32, tw: f32) -> (f32, f32) {
    let l = cx - (16.0 + 6.0 + tw) / 2.0;
    (l, l + 22.0)
}

/// 兩個顏色之間以 `t` 線性混合，`t` 先夾在 0 到 1 之間。
fn mix(a: D2D1_COLOR_F, b: D2D1_COLOR_F, t: f32) -> D2D1_COLOR_F {
    let t = t.clamp(0.0, 1.0);
    D2D1_COLOR_F {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

/// 倒數前檢查的結果放的地方：（第幾次倒數，開著檔案的程式）。檢查的執行緒放好才送訊息。
pub type InUseSlot = Arc<Mutex<Option<(u32, Vec<BusyApp>)>>>;

/// 移到資源回收筒的結果放的地方。裡面的 `None` 代表無法得知結果。
pub type RecycledSlot = Arc<Mutex<Option<Option<Recycled>>>>;

/// 畫面要請呼叫的人做的事（畫面自己不開東西、不動檔案）。
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Action {
    /// 圖示被收下了：開始安裝／解除安裝
    Start,
    /// 解除安裝的圖示被收下、倒數剛開始：先查有沒有程式開著要刪的檔案（帶這次倒數的編號）
    Check(u32),
    /// 安裝中按了關閉：取消並還原
    Cancel,
    /// 按了「開啟」
    OpenApp,
    /// 按了「在檔案總管中顯示」
    ShowFolder,
    /// 撞名時按了「安裝到…」：請改用改裝的位置，之後緊接著 `Start`
    UseProposed,
    /// 使用者切換了範圍（帶切換後的值）
    SetScope(bool),
    /// 要求結束（`force` 是假）或強制結束畫面上列出的程式
    EndApps { force: bool, shown: Vec<String> },
    /// 完成畫面的勾選框改變了（帶改變後的值）
    SetDesktopShortcut(bool),
    /// 按了「移到資源回收筒」
    RecycleKept,
    /// 開啟選擇資料夾的視窗
    PickLocation,
    /// 採用建議的安裝位置
    UseSuggested,
    /// 按了 Ctrl+C：內文是結果頁的標題、說明和清單
    Copy(String),
}

/// 鍵盤捲動清單的方式。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ScrollKey {
    LineUp,
    LineDown,
    PageUp,
    PageDown,
    Start,
    End,
}

pub struct App {
    pub dpi: f32,
    pub dw: IDWriteFactory,
    pub fonts: Fonts,
    /// 系統是不是深色模式。畫面實際使用的主題看 [`App::is_dark`]。
    pub dark: bool,
    pub reduced: bool,
    /// 隨視窗比例改變的位置
    pub layout: Layout,
    /// 這次要畫哪一種箭頭
    arrow: ArrowKind,
    /// 正在畫背景圖時是 `Some`，值是這張圖片是不是深色的。圖示陰影的深淺由它決定。
    backdrop: Option<bool>,
    /// 資訊區目前的高度。只有背景圖畫面使用。
    bar: Spring,
    /// 第一次畫背景圖時量好的文字寬度
    measured: Option<Measured>,
    pub page: Page,
    prev: Option<Page>,
    fade: Spring,
    pub mode: Mode,
    pub hover: Hit,
    pub pressed: Option<Hit>,
    /// 滑鼠在勾選框上的程度，0 是不在上面，1 是在上面。拖曳頁的範圍勾選框和完成畫面的
    /// 桌面捷徑勾選框不會同時出現，所以兩者共用。
    scope_hot: Spring,
    /// 勾選框被按住的程度，0 是沒按，1 是按住。和 `scope_hot` 一樣由兩個勾選框共用。
    scope_down: Spring,
    /// 用 Tab 或 Shift+Tab 移到的項目。用滑鼠就清掉（焦點框只在用鍵盤時出現）。
    focus: Option<Stop>,
    pub tracking: bool,
    last_tick: Instant,
    pub s: Screen,
    /// 等著交給 Worker 的事，訊息迴圈每處理完一則訊息就清空。
    pub actions: Vec<Action>,
    pub quit: bool,
    /// 已經開始做、還沒收到結果
    working: bool,
    /// 已經要求取消（只會要求一次）
    cancelling: bool,
    /// 安裝中最近一次回報的進度。還沒有回報時是 `None`。
    creep: Option<Creep>,
    /// 拖曳以外操作的說明，0 是不顯示，1 是完全顯示
    hint: Spring,
    /// 說明可以顯示之後已經等待的秒數
    hint_idle: f32,
    /// 進度文字（不含取消中）。`App::new` 算一次，繪製時只讀取，避免每一幀重新量測。
    /// 它只取決於程式名稱、安裝種類、模式和語言，這些在畫面執行期間不會改變。
    progress: String,
    /// 正在等待使用者回應權限確認視窗
    pub waiting: bool,
    /// 使用者上次在權限確認視窗按了「否」，勾選框下方顯示說明
    denied: bool,
    /// Worker 執行緒放結果的地方，放好才送 `WM_DONE`。
    pub inbox: Arc<Mutex<Option<Outcome>>>,
    /// 倒數前檢查的結果，放好才送 `WM_IN_USE`。
    pub busy: InUseSlot,
    /// 移到資源回收筒的結果，放好才送 `WM_RECYCLED`。
    pub recycled: RecycledSlot,
    /// 收到的結果，`run` 結束時傳回去。
    pub result: Option<Outcome>,
    /// 第幾次倒數。每次開始倒數、按復原都加一，舊的倒數查到的結果就認得出來、不理它
    check_gen: u32,
    /// 正在結束程式時是 `Some`
    ending: Option<Ending>,
    /// 目前頁面列出的程式
    shown_apps: Vec<BusyApp>,
    /// 選擇資料夾的視窗開著，或正在等建議位置的檢查結果。這段時間不能開始安裝
    picking: bool,
    /// 安裝位置已經更換時是 `Some`，值是更換之前的路徑和撞名資訊
    origin: Option<(String, Option<ConflictPrompt>)>,
}

impl App {
    pub fn new(
        dpi: f32,
        dw: IDWriteFactory,
        fonts: Fonts,
        s: Screen,
        dark: bool,
        reduced: bool,
    ) -> Self {
        let mode = s.mode;
        let mut app = Self {
            dpi,
            dw,
            fonts,
            dark,
            reduced,
            layout: Layout::new(s.aspect),
            arrow: match s.arrow {
                Arrow::Builtin => ArrowKind::Builtin,
                Arrow::Image(_) => ArrowKind::Image,
                Arrow::Hidden => ArrowKind::Hidden,
            },
            backdrop: None,
            bar: Spring::new(0.0, BAR_RESPONSE, 1.0),
            measured: None,
            page: Page::Drag(Drag::new(mode)),
            prev: None,
            fade: Spring::new(1.0, FADE_RESPONSE, 1.0),
            mode,
            hover: Hit::None,
            pressed: None,
            scope_hot: Spring::new(0.0, 0.15, 1.0),
            scope_down: Spring::new(0.0, 0.15, 1.0),
            focus: None,
            tracking: false,
            last_tick: Instant::now(),
            s,
            actions: Vec::new(),
            quit: false,
            working: false,
            cancelling: false,
            creep: None,
            hint: Spring::new(0.0, BAR_RESPONSE, 1.0),
            hint_idle: 0.0,
            progress: String::new(),
            waiting: false,
            denied: false,
            inbox: Arc::new(Mutex::new(None)),
            busy: Arc::new(Mutex::new(None)),
            recycled: Arc::new(Mutex::new(None)),
            result: None,
            check_gen: 0,
            ending: None,
            shown_apps: Vec::new(),
            picking: false,
            origin: None,
        };
        app.progress = app.fitted_progress();
        if mode == Mode::Install {
            if let Some(b) = app.s.blocked {
                app.page = Page::Info(app.scope_blocked_info(b));
            } else if app.s.already_installed {
                app.page = Page::Info(app.blocked_info());
            }
        }
        app
    }

    /// 有背景圖時的資訊區也跟隨系統的深淺色，和圖片的明暗無關。
    pub fn theme(&self) -> Theme {
        if self.dark { DARK } else { LIGHT }
    }

    /// 畫面是不是深色主題。
    pub fn is_dark(&self) -> bool {
        self.dark
    }

    /// 依照圖片解不解得開、高對比和背景圖決定的箭頭（[`arrow_kind`]）。
    pub(super) fn set_arrow(&mut self, kind: ArrowKind) {
        self.arrow = kind;
    }

    /// 設定背景圖的平均相對亮度。`None` 代表不畫背景圖（沒有圖片、解不開、高對比）。
    pub fn set_backdrop(&mut self, luminance: Option<f32>) {
        self.backdrop = luminance.map(|l| l < PHOTO_DARK_BELOW);
        self.progress = self.fitted_progress();
        let aspect = self.s.aspect;
        if self.backdrop.is_none() {
            self.layout = Layout::new(aspect);
            return;
        }
        if self.measured.is_none() {
            self.measured = Some(self.measure_bar());
        }
        // 圖示的位置不包含拒絕說明，之後也不跟著資訊區的高度改變
        let bar_h = self.drag_bar_with(false, false).height;
        self.layout = Layout::staged(aspect, bar_h);
        self.settle_bar();
    }

    // ---------- 更換安裝位置 ----------

    /// 這個畫面的拖曳頁有沒有「變更…」：只有第一次安裝可以更換位置（ADR-0025）。
    fn change_shown(&self) -> bool {
        self.mode == Mode::Install && self.s.kind == InstallKind::Fresh
    }

    /// 現在能不能按「變更…」和資料夾。已安裝和擋下的頁面不是拖曳頁，所以也不成立。
    fn location_ready(&self) -> bool {
        self.change_shown()
            && self.prev.is_none()
            && !self.waiting
            && !self.picking
            && matches!(&self.page, Page::Drag(d)
                if matches!(d.phase, Phase::Idle | Phase::Returning))
    }

    /// 送出開啟選擇資料夾視窗的要求。
    fn pick_location(&mut self) {
        if !self.location_ready() {
            return;
        }
        self.request_pick();
    }

    fn request_pick(&mut self) {
        self.picking = true;
        self.hover = Hit::None;
        self.pressed = None;
        if let Page::Drag(d) = &mut self.page {
            d.path.target = 0.0;
        }
        self.update_scope_targets();
        self.hide_hint();
        self.actions.push(Action::PickLocation);
    }

    /// 選擇資料夾的視窗取消或失敗：畫面不改變。
    pub fn location_cancelled(&mut self) {
        self.picking = false;
        self.last_tick = Instant::now();
    }

    /// 收到位置的檢查結果。可以使用時換成新的路徑，不能使用時顯示原因。
    pub fn location_result(&mut self, location: Location) {
        self.picking = false;
        match location {
            Location::Ready(path) => self.use_location(path),
            Location::Refused { reason, suggested } => {
                let info = self.location_info(&reason, suggested.as_deref());
                self.go_to(Page::Info(info));
            }
        }
        self.last_tick = Instant::now();
    }

    fn use_location(&mut self, path: String) {
        let (original, conflict) = self
            .origin
            .take()
            .unwrap_or_else(|| (self.s.install_path.clone(), self.s.conflict.clone()));
        if path == original {
            self.s.install_path = original;
            self.s.conflict = conflict;
        } else {
            self.origin = Some((original, conflict));
            self.s.install_path = path;
            self.s.conflict = None;
        }
        self.path_changed();
    }

    /// 安裝路徑改變之後重新量路徑的寬度。圖示的位置不跟著改變。
    fn path_changed(&mut self) {
        let width = self.bar_path_w();
        if let Some(m) = &mut self.measured {
            m.path_w = width;
        }
        self.retarget_bar();
    }

    /// 兩個範圍的安裝路徑中較寬的那一個。
    fn bar_path_w(&self) -> f32 {
        let other = self.s.scope.as_ref().and_then(|s| s.other.as_ref());
        std::iter::once(&self.s.install_path)
            .chain(other.map(|o| &o.install_path))
            .map(|p| {
                measure(&self.dw, p, &self.fonts.bar_path, 100_000.0)
                    .0
                    .ceil()
            })
            .fold(0.0, f32::max)
    }

    /// 放不下的路徑縮短成仍然看得到磁碟機和最後的資料夾名稱。
    fn fit_path(&self, path: &str, f: &IDWriteTextFormat, max_w: f32) -> String {
        let fits = |s: &str| measure(&self.dw, s, f, 100_000.0).0 <= max_w;
        if fits(path) {
            return path.to_string();
        }
        let parts: Vec<&str> = path.split('\\').filter(|p| !p.is_empty()).collect();
        let n = parts.len();
        let Some(&last) = parts.last() else {
            return path.to_string();
        };
        if n >= 3 {
            let join = |head: usize, tail: usize| {
                format!(
                    "{}\\…\\{}",
                    parts[..head].join("\\"),
                    parts[n - tail..].join("\\")
                )
            };
            let (mut head, mut tail) = (1, 1);
            if fits(&join(head, tail)) {
                // 前後輪流加回中間的資料夾，直到放不下
                loop {
                    let before = head + tail;
                    if head + tail + 1 < n && fits(&join(head, tail + 1)) {
                        tail += 1;
                    }
                    if head + tail + 1 < n && fits(&join(head + 1, tail)) {
                        head += 1;
                    }
                    if head + tail == before {
                        return join(head, tail);
                    }
                }
            }
        }
        // 最後一層的名稱本身太長：保留磁碟機，縮短名稱的中間
        let prefix = match n {
            0 | 1 => String::new(),
            2 => format!("{}\\", parts[0]),
            _ => format!("{}\\…\\", parts[0]),
        };
        let Some(bounds) = self.cluster_bounds(last, f) else {
            return path.to_string();
        };
        if bounds.len() < 2 {
            return path.to_string();
        }
        let with = |k: usize| format!("{prefix}{}", shorten(last, &bounds, k, Keep::Ends));
        let (mut lo, mut hi) = (0, bounds.len() - 2);
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            if fits(&with(mid)) {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        with(lo)
    }

    /// 資訊區的路徑一列：顯示的路徑、它的文字框和「變更…」的文字框。
    fn bar_path_parts(&self, row: D2D_RECT_F) -> (String, D2D_RECT_F, Option<D2D_RECT_F>) {
        let path = &self.s.install_path;
        // 解除安裝畫面只有路徑，放不下時縮短到資訊區左右留白以內
        if self.mode == Mode::Uninstall {
            let max = self.layout.w - bar::PAD * 2.0;
            let shown = self.fit_path(path, &self.fonts.bar_path, max);
            return (shown, row, None);
        }
        let Some(m) = self.measured.as_ref().filter(|_| self.change_shown()) else {
            return (path.clone(), row, None);
        };
        let max = row.right - row.left - bar::CHANGE_GAP - m.change_w;
        let shown = self.fit_path(path, &self.fonts.bar_path, max);
        let w = measure(&self.dw, &shown, &self.fonts.bar_path, 100_000.0)
            .0
            .ceil();
        let left = row.left + w + bar::CHANGE_GAP;
        let path_r = rect(row.left, row.top, row.left + w + 1.0, row.bottom);
        // 多留 1 DIP，量好的寬度不會因為捨入而換行
        let change = rect(left, row.top, left + m.change_w + 1.0, row.bottom);
        (shown, path_r, Some(change))
    }

    /// 「變更…」的文字框。畫面上沒有這個項目時是 `None`。
    fn change_rect(&self) -> Option<D2D_RECT_F> {
        if !self.change_shown() {
            return None;
        }
        if self.backdrop.is_some() {
            return self.bar_path_parts(self.drag_bar().path?).2;
        }
        let w = measure(&self.dw, self.tr(texts::CHANGE), &self.fonts.sub, 1000.0)
            .0
            .ceil()
            + 2.0;
        let (cx, _) = self.layout.target;
        let top = Self::label_y(self.layout.target.1) + 22.0;
        let left = (cx - w / 2.0).round();
        Some(rect(left, top, left + w, top + 16.0))
    }

    /// 「變更…」的點擊範圍：比文字大 6，但是不和勾選框的範圍重疊。
    fn change_hit_rect(&self) -> Option<D2D_RECT_F> {
        let r = self.change_rect()?;
        let mut hit = rect(r.left - 6.0, r.top - 6.0, r.right + 6.0, r.bottom + 6.0);
        if self.s.scope.is_some() {
            let s = self.scope_rect();
            if hit.left < s.right && s.left < hit.right && hit.top < s.bottom && s.top < hit.bottom
            {
                if s.top >= r.bottom - 1.0 {
                    hit.bottom = s.top;
                } else {
                    hit.right = s.left;
                }
            }
        }
        Some(hit)
    }

    /// 不能使用選擇的位置時的頁面。
    fn location_info(&self, reason: &LocationReason, suggested: Option<&str>) -> Info {
        let staged = self.backdrop.is_some();
        let (font, max) = if staged {
            (&self.fonts.bar_wrap, self.layout.w - bar::PAD * 2.0)
        } else {
            (&self.fonts.msg, BOX_W)
        };
        let buttons = if suggested.is_some() {
            vec![
                btn(self.tr(texts::CANCEL), Act::Back, false),
                btn(self.tr(texts::USE_SUGGESTED), Act::UseSuggested, true),
            ]
        } else {
            vec![
                btn(self.tr(texts::CANCEL), Act::Back, false),
                btn(self.tr(texts::CHOOSE_OTHER), Act::PickAgain, true),
            ]
        };
        let title = if suggested.is_some() {
            match reason {
                LocationReason::DriveRoot => self.tr(texts::TITLE_LOC_ROOT),
                LocationReason::Shared => self.tr(texts::TITLE_LOC_SHARED),
                _ => self.tr(texts::TITLE_BAD_LOCATION),
            }
        } else {
            self.tr(texts::TITLE_BAD_LOCATION)
        }
        .to_string();
        let why = match reason {
            LocationReason::DriveRoot => self.tr(texts::LOC_NO_ROOT).into(),
            LocationReason::Drive => self.tr(texts::LOC_DRIVE).into(),
            LocationReason::FileSystem => self.tr(texts::LOC_FILESYSTEM).into(),
            LocationReason::Occupied(existing) => self.trf_fit(
                texts::LOC_OCCUPIED,
                &[("existing", existing)],
                "existing",
                Keep::Ends,
                font,
                max,
            ),
            LocationReason::Shared => self.tr(texts::LOC_SHARED).into(),
            LocationReason::Other => self.tr(texts::LOC_OTHER).into(),
        };
        let mut paragraphs: Vec<String> = Vec::new();
        let suggested_only = matches!(reason, LocationReason::DriveRoot | LocationReason::Shared);
        if suggested.is_none() || !suggested_only {
            paragraphs.push(why);
        }
        if let Some(path) = suggested {
            // 扣掉句子其他部分的寬度，剩下的給路徑
            let empty = self.trf(texts::LOC_SUGGEST, &[("path", "")]);
            let empty_w = measure(&self.dw, &empty, font, 100_000.0).0;
            let rest = if staged {
                let row: f32 = buttons
                    .iter()
                    .map(|b| self.button_width(&b.label))
                    .sum::<f32>()
                    + bar::BUTTON_GAP * buttons.len().saturating_sub(1) as f32;
                let beside = self.layout.w - bar::PAD * 2.0 - bar::PATH_GAP - row;
                let title_w = measure(&self.dw, &title, &self.fonts.bar_title, 100_000.0)
                    .0
                    .ceil();
                let beside_rest = beside - empty_w - 2.0;
                if title_w <= beside && beside_rest >= 100.0 {
                    beside_rest
                } else {
                    max - empty_w - 2.0
                }
            } else {
                max - empty_w - 2.0
            };
            let shown = self.fit_path(path, font, rest);
            paragraphs.push(self.trf(texts::LOC_SUGGEST, &[("path", &shown)]));
        }
        let mut info = self.info(Glyph::Info, title, paragraphs.join("\n"), vec![], buttons);
        // 原因和建議各自成段，各段分別在標點後面換行
        info.msg_draw = paragraphs
            .iter()
            .map(|p| self.break_at_punctuation(p).unwrap_or_else(|| p.clone()))
            .collect::<Vec<_>>()
            .join("\n");
        info.msg_w = BOX_W;
        info
    }

    /// 畫「變更…」。`r` 是文字框。
    fn draw_change(
        &self,
        g: &Gfx,
        t: &Theme,
        r: D2D_RECT_F,
        f: &IDWriteTextFormat,
        baseline: f32,
        a: f32,
    ) {
        let hot = self.location_ready() && matches!(self.hover, Hit::ChangeLocation | Hit::Target);
        let style = LinkStyle {
            font: f,
            baseline,
            hot,
            down: hot && self.pressed == Some(self.hover),
            focused: self.focus == Some(Stop::Change) && self.location_ready(),
        };
        self.draw_link(g, t, self.tr(texts::CHANGE), r, style, a);
    }

    /// 畫安裝中的「取消」。`r` 是文字框。
    fn draw_cancel(
        &self,
        g: &Gfx,
        t: &Theme,
        r: D2D_RECT_F,
        f: &IDWriteTextFormat,
        baseline: f32,
        a: f32,
    ) {
        let hot = self.cancel_ready() && self.hover == Hit::Cancel;
        let style = LinkStyle {
            font: f,
            baseline,
            hot,
            down: hot && self.pressed == Some(Hit::Cancel),
            focused: self.cancel_ready() && self.focus == Some(Stop::Cancel),
        };
        self.draw_link(g, t, self.tr(texts::CANCEL), r, style, a);
    }

    /// 畫文字連結：滑過時有底線，按下時顏色較深，鍵盤焦點有外框。
    fn draw_link(&self, g: &Gfx, t: &Theme, label: &str, r: D2D_RECT_F, style: LinkStyle, a: f32) {
        let color = if style.down {
            mix(t.accent_text, rgba(0x000000, 1.0), 0.18)
        } else {
            t.accent_text
        };
        self.text(g, label, style.font, r, color, a);
        if style.hot {
            let y = r.top + style.baseline + 2.0;
            let (from, to) = (r.left + 1.0, r.right - 1.0);
            self.lines(g, &[[(from, y), (to, y)]], g.color(color, a), 1.0);
        }
        if style.focused {
            let ring = D2D1_ROUNDED_RECT {
                rect: rect(r.left - 3.0, r.top - 1.0, r.right + 3.0, r.bottom + 1.0),
                radiusX: 6.0,
                radiusY: 6.0,
            };
            // SAFETY: 一般 Direct2D 呼叫
            unsafe {
                g.rt.DrawRoundedRectangle(&ring, g.color(t.accent, a * 0.6), 2.0, None);
            }
        }
    }

    /// 安裝中的「取消」現在能不能按。
    fn cancel_ready(&self) -> bool {
        self.mode == Mode::Install
            && self.working
            && !self.waiting
            && !self.cancelling
            && self.prev.is_none()
            && matches!(&self.page, Page::Drag(d)
                if d.phase == Phase::Working && d.done.is_none() && d.bar_vis.x > 0.3)
    }

    /// 「取消」要不要畫出來。
    fn cancel_shown(&self, d: &Drag) -> bool {
        self.mode == Mode::Install && !self.waiting && !self.cancelling && d.done.is_none()
    }

    /// 「取消」文字框的寬度。
    fn cancel_width(&self, f: &IDWriteTextFormat) -> f32 {
        measure(&self.dw, self.tr(texts::CANCEL), f, 1000.0)
            .0
            .ceil()
            + 2.0
    }

    /// 「取消」的文字框。
    fn cancel_rect(&self) -> D2D_RECT_F {
        if self.backdrop.is_some() {
            let layout = self.drag_bar();
            let right = self.layout.w - bar::PAD;
            let w = self.measured.as_ref().map_or(0.0, |m| m.cancel_w);
            let cy = layout.top + layout.height / 2.0;
            return bar::line_rect(right - w, right, cy, 11.0);
        }
        let w = self.cancel_width(&self.fonts.sub);
        let left = (self.layout.w / 2.0 - w / 2.0).round();
        let top = self.progress_y() + 40.0;
        rect(left, top, left + w, top + 16.0)
    }

    /// 有背景圖時，安裝畫面進度條的右端。「取消」消失之後右端不移動。
    fn install_bar_end(&self, cancel_w: f32) -> f32 {
        self.layout.w - bar::PAD - cancel_w - PROGRESS_GAP
    }

    /// 焦點在「取消」時清除焦點。「取消」不能再使用時呼叫。
    fn drop_cancel_focus(&mut self) {
        if self.focus == Some(Stop::Cancel) {
            self.focus = None;
        }
    }

    /// 目前語言的文字。
    fn tr(&self, t: Text) -> &'static str {
        t.get(self.s.lang)
    }

    /// 目前語言的文字，並代入占位符。
    fn trf(&self, t: Text, args: &[(&str, &str)]) -> String {
        t.fill(self.s.lang, args)
    }

    /// 目前語言的文字。整句超出 `max_w` 時，只縮短 `key` 代入的名稱。
    fn trf_fit(
        &self,
        t: Text,
        args: &[(&str, &str)],
        key: &str,
        keep: Keep,
        f: &IDWriteTextFormat,
        max_w: f32,
    ) -> String {
        let fits = |s: &str| measure(&self.dw, s, f, 10_000.0).0 <= max_w;
        let full = self.trf(t, args);
        if fits(&full) {
            return full;
        }
        let Some(&(_, name)) = args.iter().find(|(k, _)| *k == key) else {
            return full;
        };
        // 量不到叢集時保留整句，由文字格式在結尾裁切
        let Some(bounds) = self.cluster_bounds(name, f) else {
            return full;
        };
        let with = |k: usize| {
            let short = shorten(name, &bounds, k, keep);
            let mut args = args.to_vec();
            for a in &mut args {
                if a.0 == key {
                    a.1 = &short;
                }
            }
            self.trf(t, &args)
        };
        // 二分搜尋放得下的最大 k。全部保留就是原本的整句，所以 k 最大是叢集數減一
        let (mut lo, mut hi) = (0, bounds.len().saturating_sub(2));
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            if fits(&with(mid)) {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        if bounds.len() < 2 {
            return full;
        }
        with(lo)
    }

    /// DirectWrite 字元叢集邊界的位元組位置，包含 0 和 `s` 的長度。
    fn cluster_bounds(&self, s: &str, f: &IDWriteTextFormat) -> Option<Vec<usize>> {
        let text = wide(s);
        let mut clusters = vec![DWRITE_CLUSTER_METRICS::default(); text.len()];
        let mut count = 0;
        // SAFETY: 一般 COM 呼叫；叢集數不會超過 UTF-16 單位數，緩衝區足夠
        unsafe {
            self.dw
                .CreateTextLayout(&text, f, 100_000.0, 10_000.0)
                .and_then(|l| l.GetClusterMetrics(Some(&mut clusters), &mut count))
                .ok()?;
        }
        let mut bounds = vec![0];
        let mut chars = s.char_indices().peekable();
        let (mut units, mut end) = (0usize, 0usize);
        for c in clusters.iter().take(count as usize) {
            end += usize::from(c.length);
            while units < end {
                let Some((_, ch)) = chars.next() else { break };
                units += ch.len_utf16();
            }
            let at = chars.peek().map_or(s.len(), |&(i, _)| i);
            if bounds.last() != Some(&at) {
                bounds.push(at);
            }
        }
        Some(bounds)
    }

    /// 結果頁標題的寬度上限。
    fn content_max_w(&self) -> f32 {
        if self.backdrop.is_some() {
            self.layout.w - bar::PAD * 2.0
        } else {
            self.layout.title_w
        }
    }

    fn title_font(&self) -> &IDWriteTextFormat {
        if self.backdrop.is_some() {
            &self.fonts.bar_title
        } else {
            &self.fonts.title
        }
    }

    /// 結果頁的標題。放不下時保留名稱的開頭。
    fn title(&self, t: Text, args: &[(&str, &str)], key: &str) -> String {
        self.trf_fit(
            t,
            args,
            key,
            Keep::Start,
            self.title_font(),
            self.content_max_w(),
        )
    }

    /// 含程式名稱的進度文字。放不下時保留名稱的開頭。
    fn progress_named(&self, t: Text) -> String {
        let args = [("n", self.s.name.as_str())];
        let (font, max) = if self.backdrop.is_some() {
            (&self.fonts.bar, self.progress_max_w())
        } else {
            (&self.fonts.sub, PROGRESS_W)
        };
        self.trf_fit(t, &args, "n", Keep::Start, font, max)
    }

    /// 內文換行的寬度：在行數和 `BOX_W` 相同的前提下取最小值，讓各行的寬度接近。
    fn balanced_width(&self, msg: &str) -> f32 {
        // SAFETY: 一般 COM 呼叫，輸出參數是本函式擁有的
        unsafe {
            let Ok(layout) = self
                .dw
                .CreateTextLayout(&wide(msg), &self.fonts.msg, BOX_W, 10_000.0)
            else {
                return BOX_W;
            };
            let lines = |w: f32| {
                let mut m = DWRITE_TEXT_METRICS::default();
                if layout.SetMaxWidth(w).is_err() || layout.GetMetrics(&mut m).is_err() {
                    return u32::MAX;
                }
                m.lineCount
            };
            let full = lines(BOX_W);
            if full <= 1 || full == u32::MAX {
                return BOX_W;
            }
            // 下限是最長的不可分割單位，避免在單字中間斷行
            let Ok(min) = layout.DetermineMinWidth() else {
                return BOX_W;
            };
            let (mut lo, mut hi) = (min.ceil() as u32, BOX_W as u32);
            while lo < hi {
                let mid = (lo + hi) / 2;
                if lines(mid as f32) == full {
                    hi = mid;
                } else {
                    lo = mid + 1;
                }
            }
            (hi as f32).min(BOX_W)
        }
    }

    /// 繪製用的說明文字。需要多行時，在標點後面加入換行。沒有合適的位置時回傳 `None`。
    fn break_at_punctuation(&self, msg: &str) -> Option<String> {
        if self.s.lang == ui::i18n::Lang::En {
            return None;
        }
        // SAFETY: 一般 COM 呼叫，輸出參數是本函式擁有的
        let full = unsafe {
            let layout = self
                .dw
                .CreateTextLayout(&wide(msg), &self.fonts.msg, BOX_W, 10_000.0)
                .ok()?;
            let mut m = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut m).ok()?;
            m.lineCount as usize
        };
        if full <= 1 {
            return None;
        }
        let breaks = punctuation_breaks(msg);
        // 可以當作行首或行尾的位置：開頭、每個可以換行的位置、結尾
        let mut points = vec![(0, true)];
        points.extend_from_slice(&breaks);
        points.push((msg.len(), true));
        // `widths[a][b]` 是從第 a 個位置到第 b 個位置這一段排成一行的寬度
        let widths: Vec<Vec<f32>> = (0..points.len())
            .map(|a| {
                (0..points.len())
                    .map(|b| {
                        if b <= a {
                            return f32::INFINITY;
                        }
                        let part = &msg[points[a].0..points[b].0];
                        measure(&self.dw, part, &self.fonts.msg, 100_000.0).0
                    })
                    .collect()
            })
            .collect();
        let max_lines = (full + 1).min(MSG_BREAK_MAX_LINES).max(full);
        (full..=max_lines).find_map(|lines| {
            let mut best = None;
            best_breaks(&points, &widths, lines, &mut vec![0], (0.0, 0.0), &mut best);
            let (_, chosen) = best?;
            let parts: Vec<&str> = chosen
                .windows(2)
                .map(|w| &msg[points[w[0]].0..points[w[1]].0])
                .collect();
            Some(parts.join("\n"))
        })
    }

    /// 建立結果頁。
    fn info(
        &self,
        glyph: Glyph,
        title: String,
        msg: String,
        lines: Vec<String>,
        buttons: Vec<Btn>,
    ) -> Info {
        let broken = self.break_at_punctuation(&msg);
        let msg_w = match broken {
            Some(_) => BOX_W,
            None => self.balanced_width(&msg),
        };
        let mut info = Info::new(glyph, title, msg, lines, buttons);
        info.box_lines = self.layout.box_lines;
        info.fit_box();
        info.msg_w = msg_w;
        if let Some(broken) = broken {
            info.msg_draw = broken;
        }
        info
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
        self.hide_hint();
        self.retarget_bar();
        self.update_scope_targets();
        self.focus = None;
        // 完成畫面的勾選框和拖曳頁的勾選框共用彈簧，換頁時不可以帶著拖曳頁留下的顏色。
        if matches!(&self.page, Page::Info(i) if i.desktop.is_some()) {
            self.scope_hot.settle();
            self.scope_down.settle();
        }
    }

    /// 按鈕的寬度。
    fn button_width(&self, label: &str) -> f32 {
        if self.backdrop.is_some() {
            let w = measure(&self.dw, label, &self.fonts.button, 300.0).0;
            return (w.ceil() + 28.0).max(76.0);
        }
        (measure(&self.dw, label, &self.fonts.button, 300.0).0 + 48.0)
            .max(88.0)
            .round()
    }

    /// 完成頁主要按鈕的文字。程式名稱放得下時寫「開啟「名稱」」，否則寫「開啟應用程式」。
    /// `others` 是同一列的其他按鈕。
    fn open_label(&self, others: &[Btn]) -> String {
        let label = self.trf(texts::OPEN_NAMED, &[("n", &self.s.name)]);
        let vertical = self.layout.vertical;
        // 直式視窗放不下時，「在檔案總管中顯示」移到上一列，所以不算在同一列裡
        let row = others
            .iter()
            .filter(|b| !(vertical && b.act == Act::OpenFolder));
        let (w, max) = if self.backdrop.is_some() {
            let used: f32 = row
                .map(|b| self.button_width(&b.label) + bar::BUTTON_GAP)
                .sum();
            let avail = self.layout.w - bar::PAD * 2.0 - used;
            (self.button_width(&label), avail.min(OPEN_BTN_MAX_W))
        } else {
            let w = measure(&self.dw, &label, &self.fonts.button, 300.0).0 + 48.0;
            let mut max = self.layout.open_max;
            if vertical {
                let used: f32 = row.map(|b| self.button_width(&b.label) + 12.0).sum();
                max = max.min(self.layout.w - 64.0 - used);
            }
            (w, max)
        };
        if w <= max {
            label
        } else {
            self.tr(texts::OPEN_APP).to_string()
        }
    }

    /// 清單項目在目前語言的文字。
    fn item_lines(&self, items: &[Item]) -> Vec<String> {
        items
            .iter()
            .map(|item| match item {
                Item::Path(path) => path.clone(),
                Item::InstallDir => self.tr(texts::ITEM_INSTALL_DIR).to_string(),
                Item::StartMenuShortcut => self.tr(texts::ITEM_SHORTCUT).to_string(),
                Item::DesktopShortcut => self.tr(texts::ITEM_DESKTOP).to_string(),
                Item::Registry => self.tr(texts::ITEM_REGISTRY).to_string(),
                Item::Unknown => self.tr(texts::ITEM_UNKNOWN).to_string(),
            })
            .collect()
    }

    fn info_for(&self, outcome: &Outcome) -> Info {
        let n = &self.s.name;
        // 文字原則：標題只講結果，內文只放能幫上忙的資訊；按鈕用動詞；
        // 用詞跟 Windows 繁中一致（開啟、關閉、解除安裝、檔案總管），程式名稱用「」。
        match outcome {
            // 解除安裝畫面不能出現安裝的文字。這時什麼都還沒有移除。
            Outcome::ElevationDenied if self.mode == Mode::Uninstall => {
                self.info_for(&Outcome::UninstallFailed { removed: false })
            }
            Outcome::Installed {
                kept,
                left_behind,
                desktop_shortcut,
            } => {
                let title = match &self.s.kind {
                    InstallKind::Fresh => self.title(texts::DONE_INSTALL, &[("n", n)], "n"),
                    InstallKind::Upgrade { .. } => self.title(texts::DONE_UPDATE, &[("n", n)], "n"),
                    InstallKind::Reinstall { .. } => {
                        self.title(texts::DONE_REINSTALL, &[("n", n)], "n")
                    }
                    InstallKind::Downgrade { .. } | InstallKind::Unordered { .. } => self.title(
                        texts::DONE_INSTALL_VERSION,
                        &[("n", n), ("v", &self.s.new_version)],
                        "n",
                    ),
                };
                let msg = match (*left_behind, kept.is_empty()) {
                    (false, true) => String::new(),
                    (true, true) => self.tr(texts::MSG_TEMP_LEFT).to_string(),
                    (false, false) => self.tr(texts::MSG_KEPT_INSTALL).to_string(),
                    (true, false) => self.tr(texts::MSG_TEMP_LEFT_KEPT).to_string(),
                };
                let mut buttons = Vec::new();
                if !kept.is_empty() {
                    buttons.push(btn(
                        self.tr(texts::SHOW_IN_EXPLORER),
                        Act::OpenFolder,
                        false,
                    ));
                }
                buttons.push(btn(self.tr(texts::CLOSE), Act::Done, false));
                let open = self.open_label(&buttons);
                buttons.push(btn(&open, Act::OpenApp, true));
                let mut info = self.info(Glyph::Check, title, msg, self.item_lines(kept), buttons);
                info.desktop = desktop_shortcut.then_some(DesktopCheck {
                    on: true,
                    pending: false,
                    usable: true,
                });
                info
            }
            Outcome::InstallRolledBack(cause) => self.info(
                Glyph::Cross,
                self.fail_title(),
                match cause {
                    Cause::DiskFull => self.tr(texts::MSG_DISK_FULL).to_string(),
                    Cause::Blocked => self.tr(texts::MSG_BLOCKED).to_string(),
                    Cause::Other => self.tr(texts::MSG_ROLLED_BACK).to_string(),
                },
                vec![],
                vec![btn(self.tr(texts::CLOSE), Act::Done, true)],
            ),
            Outcome::InstallIncomplete(left) => self.info(
                Glyph::Bang,
                self.fail_title(),
                self.trf(texts::MSG_INSTALL_INCOMPLETE, &[]),
                self.item_lines(left),
                vec![btn(self.tr(texts::CLOSE), Act::Done, true)],
            ),
            Outcome::AlreadyInstalled => self.blocked_info(),
            // 取消並收乾淨：一定要講清楚什麼都沒裝。視窗直接消失的話，
            // 使用者可能以為已經裝好了（2026-12-13 使用者決定）。
            Outcome::Cancelled => self.info(
                Glyph::Stopped,
                match &self.s.kind {
                    InstallKind::Upgrade { .. } => {
                        self.title(texts::CANCELLED_UPDATE, &[("n", n)], "n")
                    }
                    InstallKind::Reinstall { .. } => {
                        self.title(texts::CANCELLED_REINSTALL, &[("n", n)], "n")
                    }
                    InstallKind::Fresh
                    | InstallKind::Downgrade { .. }
                    | InstallKind::Unordered { .. } => {
                        self.title(texts::CANCELLED_INSTALL, &[("n", n)], "n")
                    }
                },
                if matches!(self.s.kind, InstallKind::Fresh) {
                    self.tr(texts::MSG_NOTHING_INSTALLED).to_string()
                } else {
                    self.tr(texts::MSG_NOTHING_CHANGED).to_string()
                },
                vec![],
                vec![btn(self.tr(texts::CLOSE), Act::Done, true)],
            ),
            Outcome::Uninstalled {
                kept,
                more,
                can_recycle,
            } if !kept.is_empty() || *more > 0 => {
                let mut lines = self.item_lines(kept);
                lines.extend(self.more_line(*more));
                let mut buttons = Vec::new();
                if *can_recycle {
                    buttons.push(btn(self.tr(texts::MOVE_TO_BIN), Act::Recycle, false));
                }
                buttons.push(btn(
                    self.tr(texts::SHOW_IN_EXPLORER),
                    Act::OpenFolder,
                    false,
                ));
                buttons.push(btn(self.tr(texts::CLOSE), Act::Done, true));
                self.info(
                    Glyph::Check,
                    self.title(texts::DONE_UNINSTALL, &[("n", n)], "n"),
                    self.tr(texts::MSG_UNINSTALL_KEPT).to_string(),
                    lines,
                    buttons,
                )
            }
            Outcome::Uninstalled { .. } => self.info(
                Glyph::Check,
                self.title(texts::DONE_UNINSTALL, &[("n", n)], "n"),
                String::new(),
                vec![],
                vec![btn(self.tr(texts::CLOSE), Act::Done, true)],
            ),
            // 拆之前已經檢查過有沒有程式開著，會到這裡的是檢查完才被開起來，或權限之類的問題。
            // 「設定 → 應用程式」的項目和 uninstall.exe 最後才拆，這時候都還在（任務單 024），
            // 所以「再解除安裝一次」做得到。
            Outcome::UninstallIncomplete(left) => self.info(
                Glyph::Bang,
                self.title(texts::FAIL_UNINSTALL_PARTIAL, &[("n", n)], "n"),
                self.trf(texts::MSG_UNINSTALL_INCOMPLETE, &[("n", n)]),
                self.item_lines(left),
                vec![btn(self.tr(texts::CLOSE), Act::Done, true)],
            ),
            // 什麼都沒動，只是要等使用者先結束程式：不是錯誤，用「資訊」的符號。
            Outcome::UninstallInUse(apps) | Outcome::InstallInUse(apps) => {
                self.busy_page(apps, Stage::First).0
            }
            Outcome::AppsLeft { apps, forced } => {
                let stage = if *forced {
                    Stage::ForceFailed
                } else {
                    Stage::Left
                };
                self.busy_page(apps, stage).0
            }
            // 這個結果由 `finish_ending` 直接接著做事，不會顯示結果頁。
            Outcome::AppsEnded => self.ending_info(false),
            Outcome::InstallInterrupted => self.info(
                Glyph::Cross,
                self.fail_title(),
                self.tr(texts::MSG_INSTALL_INTERRUPTED).to_string(),
                vec![],
                vec![btn(self.tr(texts::CLOSE), Act::Done, true)],
            ),
            // ElevationDenied 正常不會走到結果頁（work_done 直接回到拖曳頁），
            // 若還是走到這裡，就和 InstallNotStarted 顯示相同的頁面。
            Outcome::ElevationDenied | Outcome::InstallNotStarted => self.info(
                Glyph::Cross,
                self.fail_title(),
                self.tr(texts::MSG_NO_FILE_CHANGED).to_string(),
                vec![],
                vec![btn(self.tr(texts::CLOSE), Act::Done, true)],
            ),
            Outcome::UninstallFailed { removed: false } => self.info(
                Glyph::Cross,
                self.title(texts::FAIL_UNINSTALL, &[("n", n)], "n"),
                self.tr(texts::MSG_NOTHING_REMOVED).to_string(),
                vec![],
                vec![btn(self.tr(texts::CLOSE), Act::Done, true)],
            ),
            Outcome::UninstallFailed { removed: true } => self.info(
                Glyph::Bang,
                self.title(texts::FAIL_UNINSTALL_PARTIAL, &[("n", n)], "n"),
                self.trf(texts::MSG_UNINSTALL_LEFTOVER, &[("n", n)]),
                vec![],
                vec![btn(self.tr(texts::CLOSE), Act::Done, true)],
            ),
            Outcome::UninstallInterrupted => self.info(
                Glyph::Bang,
                self.title(texts::FAIL_UNINSTALL_PARTIAL, &[("n", n)], "n"),
                self.tr(texts::MSG_UNINSTALL_INTERRUPTED).to_string(),
                vec![],
                vec![btn(self.tr(texts::CLOSE), Act::Done, true)],
            ),
        }
    }

    /// 清單省略了項目時，最後加上的那一行。
    fn more_line(&self, more: usize) -> Option<String> {
        (more > 0).then(|| self.trf(texts::MORE_ITEMS, &[("c", &more.to_string())]))
    }

    /// 移到資源回收筒之後的頁面。`before` 是按下之前的清單。
    fn recycled_info(&self, result: Option<Recycled>, before: Vec<String>) -> Info {
        let (msg, lines) = match result {
            None => (self.tr(texts::MSG_RECYCLE_UNKNOWN).to_string(), before),
            Some(r) => {
                let mut lines = self.item_lines(&r.files);
                lines.extend(self.item_lines(&r.dirs));
                lines.extend(self.more_line(r.more));
                let count = r.moved.to_string();
                let moved = |many: Text, one: Text| {
                    if r.moved == 1 {
                        self.tr(one).to_string()
                    } else {
                        self.trf(many, &[("c", &count)])
                    }
                };
                let msg = if r.moved == 0 {
                    if lines.is_empty() {
                        String::new()
                    } else {
                        self.tr(texts::MSG_RECYCLE_FAILED).to_string()
                    }
                } else if lines.is_empty() {
                    moved(texts::MSG_RECYCLED, texts::MSG_RECYCLED_ONE)
                } else if r.files.is_empty() && !r.dirs.is_empty() {
                    moved(texts::MSG_RECYCLED_DIRS, texts::MSG_RECYCLED_DIRS_ONE)
                } else {
                    moved(texts::MSG_RECYCLED_KEPT, texts::MSG_RECYCLED_KEPT_ONE)
                };
                (msg, lines)
            }
        };
        let mut buttons = Vec::new();
        if !lines.is_empty() {
            buttons.push(btn(
                self.tr(texts::SHOW_IN_EXPLORER),
                Act::OpenFolder,
                false,
            ));
        }
        buttons.push(btn(self.tr(texts::CLOSE), Act::Done, true));
        self.info(
            Glyph::Check,
            self.title(texts::DONE_UNINSTALL, &[("n", &self.s.name)], "n"),
            msg,
            lines,
            buttons,
        )
    }

    /// 按了「移到資源回收筒」。只送出一次要求。
    fn start_recycle(&mut self) {
        let Page::Info(i) = &mut self.page else {
            return;
        };
        if i.recycling {
            return;
        }
        i.recycling = true;
        if matches!(self.focus, Some(Stop::Button(n)) if i.disabled(n)) {
            self.focus = None;
        }
        self.actions.push(Action::RecycleKept);
    }

    /// 收到移到資源回收筒的結果。只有正在等待結果的頁面會換頁。`self.result` 不改變，
    /// 結束碼因此不變。
    pub fn recycle_done(&mut self, result: Option<Recycled>) {
        let before = match &self.page {
            Page::Info(i) if i.recycling => i.lines.clone(),
            _ => return,
        };
        let info = self.recycled_info(result, before);
        self.go_to(Page::Info(info));
        self.last_tick = Instant::now();
    }

    /// 程式正在執行或使用中的頁面，以及畫面列出的程式（ADR-0018 第 2 節）。
    fn busy_page(&self, apps: &[BusyApp], stage: Stage) -> (Info, Vec<BusyApp>) {
        let n = &self.s.name;
        let has = |kind| apps.iter().any(|a| a.kind == kind);
        let system = has(BusyKind::System);
        let explorer = !system && has(BusyKind::Explorer);
        let protected = !system && !explorer && has(BusyKind::Protected);
        let listed: Vec<BusyApp> = apps
            .iter()
            .filter(|a| {
                if system {
                    matches!(
                        a.kind,
                        BusyKind::System | BusyKind::Explorer | BusyKind::Protected
                    )
                } else if explorer {
                    a.kind == BusyKind::Explorer
                } else {
                    !protected || a.kind == BusyKind::Protected
                }
            })
            .cloned()
            .collect();
        let one = match listed.as_slice() {
            [app] => Some(app.name.as_str()),
            _ => None,
        };
        let p = one.unwrap_or_default();
        // 一個程式和多個程式使用不同的文字
        let pick = |single: Text, many: Text| {
            if one.is_some() {
                self.trf(single, &[("p", p)])
            } else {
                self.tr(many).to_string()
            }
        };
        let running_title = || match one {
            Some(p) => self.title(texts::TITLE_RUNNING, &[("p", p)], "p"),
            None => self.title(texts::TITLE_IN_USE, &[("n", n)], "n"),
        };
        let failed_title = || match one {
            Some(p) => self.title(texts::TITLE_END_FAILED, &[("p", p)], "p"),
            None => self.tr(texts::TITLE_END_FAILED_MANY).to_string(),
        };
        let retry = || btn(self.tr(texts::RETRY), Act::RetryEnd, true);
        let cancel = || btn(self.tr(texts::CANCEL), Act::Done, false);
        let force = || Btn {
            danger: true,
            ..btn(self.tr(texts::FORCE_END), Act::ForceEnd, false)
        };

        let (title, msg, buttons) = if system {
            (
                self.title(texts::TITLE_SYSTEM, &[("n", n)], "n"),
                pick(texts::MSG_SYSTEM, texts::MSG_SYSTEM_MANY),
                vec![cancel(), retry()],
            )
        } else if explorer {
            (
                self.title(texts::TITLE_EXPLORER, &[("n", n)], "n"),
                self.trf(texts::MSG_EXPLORER, &[("n", n)]),
                vec![cancel(), retry()],
            )
        } else if protected {
            (
                running_title(),
                pick(texts::MSG_FORCE_FAILED, texts::MSG_FORCE_FAILED_MANY),
                vec![cancel(), retry()],
            )
        } else if stage == Stage::ForceFailed {
            (
                failed_title(),
                pick(texts::MSG_FORCE_FAILED, texts::MSG_FORCE_FAILED_MANY),
                vec![cancel(), retry()],
            )
        } else if stage == Stage::Left {
            (
                failed_title(),
                pick(texts::MSG_END_FAILED, texts::MSG_END_FAILED_MANY),
                vec![cancel(), force(), retry()],
            )
        } else if apps.iter().all(|a| a.kind == BusyKind::NoWindow) {
            (
                running_title(),
                pick(texts::MSG_NO_WINDOW, texts::MSG_NO_WINDOW_MANY),
                vec![cancel(), force(), retry()],
            )
        } else {
            (
                running_title(),
                pick(texts::MSG_MUST_END, texts::MSG_MUST_END_MANY),
                vec![
                    cancel(),
                    btn(self.tr(texts::END_CONTINUE), Act::EndApps, true),
                ],
            )
        };
        let lines = if explorer || one.is_some() {
            Vec::new()
        } else {
            listed.iter().map(|a| a.name.clone()).collect()
        };
        let info = self.info(Glyph::Info, title, msg, lines, buttons);
        (info, listed)
    }

    /// 「正在結束」的頁面，沒有按鈕。強制結束時程式不會再詢問，所以不顯示說明。
    fn ending_info(&self, force: bool) -> Info {
        let (title, msg) = match self.shown_apps.as_slice() {
            [app] => {
                let args = [("p", app.name.as_str())];
                (
                    self.title(texts::TITLE_ENDING, &args, "p"),
                    self.trf(texts::MSG_ENDING, &args),
                )
            }
            _ => (
                self.tr(texts::TITLE_ENDING_MANY).to_string(),
                self.tr(texts::MSG_ENDING_MANY).to_string(),
            ),
        };
        let msg = if force { String::new() } else { msg };
        self.info(Glyph::Info, title, msg, Vec::new(), Vec::new())
    }

    /// 要顯示的結果頁。程式正在使用檔案的頁面同時記下列出的程式。
    fn result_page(&mut self, outcome: &Outcome) -> Info {
        let (info, listed) = match outcome {
            Outcome::UninstallInUse(apps) | Outcome::InstallInUse(apps) => {
                self.busy_page(apps, Stage::First)
            }
            Outcome::AppsLeft { apps, forced } => {
                let stage = if *forced {
                    Stage::ForceFailed
                } else {
                    Stage::Left
                };
                self.busy_page(apps, stage)
            }
            _ => return self.info_for(outcome),
        };
        self.shown_apps = listed;
        info
    }

    /// 送出結束程式的要求，並換到「正在結束」的頁面。
    fn begin_ending(&mut self, force: bool) {
        let shown = self.shown_apps.iter().map(|a| a.name.clone()).collect();
        self.actions.push(Action::EndApps { force, shown });
        self.ending = Some(Ending {
            started: Instant::now(),
            result: None,
        });
        let page = self.ending_info(force);
        self.go_to(Page::Info(page));
        self.last_tick = Instant::now();
    }

    /// 處理結束程式的結果。只有 `AppsEnded` 會接著更新或解除安裝。
    fn finish_ending(&mut self, outcome: Outcome) {
        if outcome == Outcome::AppsEnded {
            self.resume_work();
        } else {
            let page = self.result_page(&outcome);
            self.go_to(Page::Info(page));
        }
    }

    /// 不經過拖曳，直接開始做事並換到進行中的頁面。解除安裝不倒數。
    fn resume_work(&mut self) {
        self.working = true;
        self.push_start();
        let mut d = Drag::new(self.mode);
        d.phase = Phase::Working;
        d.absorbed = true;
        d.ghost.x = 0.16;
        d.ghost.target = 0.16;
        d.bar_vis.target = 1.0;
        // 解除安裝沒有逐項的進度。整台電腦範圍等取得權限之後由 `elevation_ready` 設定。
        if self.has_grace() {
            d.bar.target = GRACE_BAR;
        }
        self.go_to(Page::Drag(d));
    }

    fn blocked_info(&self) -> Info {
        let n = &self.s.name;
        self.info(
            Glyph::Info,
            self.title(
                texts::TITLE_ALREADY,
                &[("n", n), ("v", &self.s.version)],
                "n",
            ),
            self.tr(texts::MSG_ALREADY).to_string(),
            vec![],
            vec![btn(self.tr(texts::CLOSE), Act::Done, true)],
        )
    }

    /// 開啟時就不安裝的頁面（ADR-0015 第 5 節）。
    fn scope_blocked_info(&self, b: Blocked) -> Info {
        let n = &self.s.name;
        let msg = match b {
            Blocked::LockedToMachine => self.trf(texts::MSG_LOCKED_MACHINE, &[("n", n)]),
            Blocked::LockedToUser => self.trf(texts::MSG_LOCKED_USER, &[("n", n)]),
            Blocked::InstalledInBoth => self.trf(texts::MSG_BOTH, &[("n", n)]),
        };
        self.info(
            Glyph::Info,
            self.title(texts::CANNOT_INSTALL, &[("n", n)], "n"),
            msg,
            vec![],
            vec![btn(self.tr(texts::CLOSE), Act::Done, true)],
        )
    }

    /// 安裝失敗的標題：「無法安裝」「無法更新」「無法重新安裝」。
    fn fail_title(&self) -> String {
        let n = &self.s.name;
        match &self.s.kind {
            InstallKind::Fresh | InstallKind::Unordered { .. } | InstallKind::Downgrade { .. } => {
                self.title(texts::FAIL_INSTALL, &[("n", n)], "n")
            }
            InstallKind::Upgrade { .. } => self.title(texts::FAIL_UPDATE, &[("n", n)], "n"),
            InstallKind::Reinstall { .. } => self.title(texts::FAIL_REINSTALL, &[("n", n)], "n"),
        }
    }

    /// 拖曳頁兩欄名稱下方的版本：（左欄, 右欄）。第一次安裝和解除安裝是 `None`。
    fn version_labels(&self) -> Option<(String, String)> {
        match &self.s.kind {
            InstallKind::Fresh => None,
            InstallKind::Upgrade { from }
            | InstallKind::Unordered { from }
            | InstallKind::Reinstall { from }
            | InstallKind::Downgrade { from } => Some((
                self.s.new_version.clone(),
                self.trf(texts::INSTALLED_VERSION, &[("from", from)]),
            )),
        }
    }

    /// 進度文字的上緣。有版本文字時往下移，避免進度文字和版本文字太接近。
    fn progress_y(&self) -> f32 {
        // 直式視窗的進度放在路徑下方
        if self.layout.vertical {
            return 516.0;
        }
        let y = if self.version_labels().is_some() {
            322.0
        } else {
            306.0
        };
        y + self.layout.dy
    }

    /// 降版警告。不是降版時是 `None`。
    fn downgrade_warning(&self) -> Option<String> {
        match &self.s.kind {
            InstallKind::Downgrade { from } => Some(self.trf(
                texts::DOWNGRADE_WARNING,
                &[("v", &self.s.new_version), ("from", from)],
            )),
            _ => None,
        }
    }

    /// 降版警告在進度條明顯出現之前淡出完畢，這個值從 1 降到 0。
    fn warning_factor(d: &Drag) -> f32 {
        (1.0 - 2.0 * d.bar_vis.x.clamp(0.0, 1.0)).max(0.0)
    }

    /// 勾選框一列和拒絕說明的不透明度。
    fn group_alpha(&self, d: &Drag, a: f32) -> f32 {
        a * d.icon_alpha(&self.layout)
    }

    /// 進度文字和進度條的不透明度。
    fn progress_alpha(&self, d: &Drag, a: f32) -> f32 {
        if self.waiting {
            return 0.0;
        }
        d.bar_vis.x.clamp(0.0, 1.0) * a
    }

    /// 進度文字（含取消中、解除安裝）。只讀取算好的文字，不量測。
    fn progress_text(&self) -> &str {
        if self.cancelling {
            self.tr(texts::PROGRESS_CANCEL)
        } else {
            &self.progress
        }
    }

    /// 依模式和安裝種類組出進度文字，名稱放不下時縮短。要量測文字，只在 `App::new` 呼叫。
    fn fitted_progress(&self) -> String {
        if self.mode == Mode::Uninstall {
            self.progress_named(texts::PROGRESS_UNINSTALL)
        } else {
            match &self.s.kind {
                InstallKind::Upgrade { .. } => self.progress_named(texts::PROGRESS_UPDATE),
                InstallKind::Reinstall { .. } => self.progress_named(texts::PROGRESS_REINSTALL),
                InstallKind::Fresh
                | InstallKind::Unordered { .. }
                | InstallKind::Downgrade { .. } => self.progress_named(texts::PROGRESS_INSTALL),
            }
        }
    }

    /// 撞名時的頁面：詢問頁，或找不到可用名稱時無法安裝的頁面。
    /// 只會在 `self.s.conflict` 是 `Some` 時呼叫；是 `None` 時回傳無法安裝的頁面。
    fn conflict_info(&self) -> Info {
        let n = &self.s.name;
        let (existing, proposed) = match &self.s.conflict {
            Some(c) => (c.existing.clone(), c.proposed.clone()),
            None => (
                self.s
                    .install_path
                    .rsplit(['\\', '/'])
                    .next()
                    .unwrap_or("")
                    .to_string(),
                None,
            ),
        };
        match proposed {
            Some(p) => self.info(
                Glyph::Info,
                self.trf_fit(
                    texts::TITLE_CONFLICT,
                    &[("existing", &existing)],
                    "existing",
                    Keep::Ends,
                    self.title_font(),
                    self.content_max_w(),
                ),
                self.trf(texts::MSG_CONFLICT, &[("n", n)]),
                vec![],
                vec![
                    btn(self.tr(texts::CANCEL), Act::Back, false),
                    btn(
                        &self.trf_fit(
                            texts::INSTALL_TO,
                            &[("p", &p)],
                            "p",
                            Keep::Ends,
                            &self.fonts.button,
                            INSTALL_TO_W,
                        ),
                        Act::UseProposed,
                        true,
                    ),
                ],
            ),
            None => self.info(
                Glyph::Info,
                self.title(texts::CANNOT_INSTALL, &[("n", n)], "n"),
                self.trf(texts::MSG_CONFLICT_FULL, &[("existing", &existing)]),
                vec![],
                vec![btn(self.tr(texts::CLOSE), Act::Done, true)],
            ),
        }
    }

    /// 截圖用：直接顯示某個結果頁（不彈出、不淡入）。
    pub fn show_result(&mut self, outcome: &Outcome) {
        self.prev = None;
        self.focus = None;
        self.fade.settle();
        self.hover = Hit::None;
        self.pressed = None;
        self.update_scope_targets();
        let page = self.result_page(outcome);
        self.page = Page::Info(page);
        self.settle_bar();
    }

    /// 截圖用：「正在結束」的頁面。
    pub fn shot_ending(&mut self, apps: &[BusyApp]) {
        self.prev = None;
        self.focus = None;
        self.fade.settle();
        self.shown_apps = apps.to_vec();
        self.page = Page::Info(self.ending_info(false));
        self.settle_bar();
    }

    /// 截圖用：撞名的頁面（不彈出、不淡入）。
    pub fn shot_conflict(&mut self) {
        self.prev = None;
        self.focus = None;
        self.fade.settle();
        self.hover = Hit::None;
        self.pressed = None;
        self.update_scope_targets();
        self.page = Page::Info(self.conflict_info());
        self.settle_bar();
    }

    /// 截圖用：已經更換安裝位置。
    pub fn shot_moved(&mut self, path: &str) {
        self.location_result(Location::Ready(path.to_string()));
        self.settle_bar();
    }

    /// 截圖用：滑鼠移到「變更…」上。
    pub fn shot_change_hover(&mut self) {
        self.set_hover(Hit::ChangeLocation);
        if let Page::Drag(d) = &mut self.page {
            d.path.x = d.path.target;
        }
    }

    /// 截圖用：不能使用選擇的位置的頁面（不彈出、不淡入）。
    pub fn shot_unusable(&mut self, reason: &LocationReason, suggested: Option<&str>) {
        self.prev = None;
        self.focus = None;
        self.fade.settle();
        self.hover = Hit::None;
        self.pressed = None;
        self.update_scope_targets();
        self.page = Page::Info(self.location_info(reason, suggested));
        self.settle_bar();
    }

    /// 截圖用：拖曳到一半、已經在目的地上面。
    pub fn shot_dragging(&mut self) {
        let mut d = Drag::new(self.mode);
        d.phase = Phase::Dragging;
        let (home, target) = (self.layout.home, self.layout.target);
        // 停在目的地前面一點的位置
        (d.x.x, d.y.x) = if self.layout.vertical {
            (14.0, target.1 - home.1 - 38.0)
        } else {
            (target.0 - home.0 - 38.0, 14.0)
        };
        d.scale.x = PICKUP;
        d.tgt.x = HOVER;
        d.ghost.x = 0.16;
        d.lift.x = 1.0;
        d.path.x = 1.0;
        d.hovering = true;
        self.page = Page::Drag(d);
        self.settle_bar();
    }

    /// 截圖用：做事中、進度 40%。
    pub fn shot_working(&mut self) {
        let mut d = Drag::new(self.mode);
        d.phase = Phase::Working;
        d.absorbed = true;
        d.ghost.x = 0.16;
        d.bar_vis.x = 1.0;
        d.bar.x = 0.4;
        self.page = Page::Drag(d);
        self.settle_bar();
    }

    /// 截圖用：顯示拖曳以外操作的說明。
    pub fn shot_hint(&mut self) {
        self.hint.target = 1.0;
        self.hint.settle();
        self.settle_bar();
    }

    /// 截圖用：安裝中，滑鼠移到「取消」上。
    pub fn shot_cancel_hover(&mut self) {
        self.shot_working();
        self.working = true;
        self.hover = Hit::Cancel;
    }

    /// 截圖用：按下「取消」之後，正在還原。
    pub fn shot_cancelling(&mut self) {
        self.shot_working();
        self.working = true;
        self.cancelling = true;
        self.settle_bar();
    }

    /// 截圖用：解除安裝倒數中、進度條約 15%、看得到「復原」。
    pub fn shot_grace(&mut self) {
        let mut d = Drag::new(self.mode);
        d.phase = Phase::Working;
        d.absorbed = true;
        d.ghost.x = 0.16;
        d.bar_vis.x = 1.0;
        d.bar.x = 0.15;
        d.bar.target = 0.15;
        d.undo.x = 1.0;
        d.undo.target = 1.0;
        d.grace = Some(1.0);
        self.page = Page::Drag(d);
    }

    /// 截圖用：圖示已經放進資料夾，正在等待系統管理員權限。
    pub fn shot_waiting(&mut self) {
        let mut d = Drag::new(self.mode);
        d.phase = Phase::Working;
        d.absorbed = true;
        d.ghost.x = 0.16;
        d.bar_vis.x = 1.0;
        self.waiting = true;
        self.page = Page::Drag(d);
        self.settle_bar();
    }

    /// 截圖用：拖曳頁在原位，顯示上次沒有取得系統管理員權限的說明。
    pub fn shot_denied(&mut self) {
        self.denied = true;
        self.settle_bar();
    }

    /// 截圖用：用 Tab 把焦點移到第一個按鈕。
    pub fn shot_focus(&mut self) {
        self.tab(false);
    }

    /// 截圖用：鍵盤焦點在拖曳頁的安裝範圍勾選框。
    pub fn shot_scope_focus(&mut self) {
        self.focus = Some(Stop::Scope);
    }

    /// 截圖用：用 Tab 把焦點移到解除安裝畫面的 App 圖示。
    pub fn shot_icon_focus(&mut self) {
        self.tab(false);
    }

    /// 截圖用：完成畫面的桌面捷徑勾選框是未勾選。
    pub fn shot_desktop_off(&mut self) {
        self.toggle_desktop();
        self.desktop_shortcut_done(Some(false));
        self.actions.clear();
    }

    /// 截圖用：鍵盤焦點在完成畫面的桌面捷徑勾選框。
    pub fn shot_desktop_focus(&mut self) {
        if self.desktop_check().is_some() {
            self.focus = Some(Stop::Desktop);
        }
    }

    /// 截圖用：按過「移到資源回收筒」。`result` 是 `Some` 時接著收到結果，停在換頁完成的樣子。
    pub fn shot_recycle(&mut self, result: Option<Option<Recycled>>) {
        self.start_recycle();
        self.actions.clear();
        if let Some(result) = result {
            self.recycle_done(result);
            self.prev = None;
            self.fade.settle();
            self.settle_bar();
        }
    }

    /// 截圖用：滑鼠在勾選框上。
    pub fn shot_scope_hover(&mut self) {
        self.hover = Hit::Scope;
        self.update_scope_targets();
        self.scope_hot.settle();
        self.scope_down.settle();
    }

    /// 截圖用：滑鼠在勾選框上並按住。
    pub fn shot_scope_pressed(&mut self) {
        self.hover = Hit::Scope;
        self.pressed = Some(Hit::Scope);
        self.update_scope_targets();
        self.scope_hot.settle();
        self.scope_down.settle();
    }

    // ---------- 動畫 ----------

    pub fn animating(&self) -> bool {
        // 結果已經回來、還在等畫面顯示滿最短時間時，不能休眠
        if self.ending.as_ref().is_some_and(|e| e.result.is_some()) {
            return true;
        }
        if self.prev.is_some() {
            return true;
        }
        if !self.scope_hot.at_rest(0.002) || !self.scope_down.at_rest(0.002) {
            return true;
        }
        if !self.hint.at_rest(0.002) {
            return true;
        }
        if self.backdrop.is_some() && !self.bar.at_rest(0.3) {
            return true;
        }
        match &self.page {
            Page::Drag(d) => {
                let moving = match d.phase {
                    Phase::Idle => false,
                    Phase::Dragging | Phase::Returning | Phase::Absorbing => true,
                    // 等 Worker 回報時睡著；有進度更新或做完了才動
                    // 倒數中要一直算時間，不能睡著
                    Phase::Working => {
                        d.done.is_some()
                            || d.grace.is_some()
                            || !d.bar_vis.at_rest(0.002)
                            || !d.bar.at_rest(0.002)
                    }
                };
                moving
                    || !d.spit.at_rest(0.002)
                    || !d.undo.at_rest(0.002)
                    || !d.revive.at_rest(0.002)
                    || !d.path.at_rest(0.002)
                    || !d.tgt.at_rest(0.002)
                    || !d.ghost.at_rest(0.002)
                    || !d.lift.at_rest(0.002)
                    || !d.scale.at_rest(0.002)
            }
            Page::Info(i) => {
                !i.box_h.at_rest(0.3) || !i.scroll.at_rest(0.3) || !i.pop.at_rest(0.002)
            }
        }
    }

    pub fn tick(&mut self) {
        let now = Instant::now();
        let elapsed = (now - self.last_tick).as_secs_f32();
        self.last_tick = now;
        self.advance(elapsed);
    }

    /// 往前走 `elapsed` 秒。動畫一格最多算 1/30 秒（掉幀時不讓彈簧發散），
    /// 但倒數是給人反悔的真實時間，用沒截過的 `elapsed` 累加。
    fn advance(&mut self, elapsed: f32) {
        let now = Instant::now();
        let dt = elapsed.min(1.0 / 30.0);
        let instant = self.reduced;

        if self.prev.is_some() {
            // 換頁一律淡入淡出（減少動態時也保留，透明度變化不會讓人暈）
            if !self.fade.run(dt, 0.004, false) {
                self.prev = None;
            }
        }

        self.scope_hot.run(dt, 0.002, instant);
        self.scope_down.run(dt, 0.002, instant);
        self.bar.run(dt, 0.3, instant);
        self.hint.run(dt, 0.002, instant);

        let layout = self.layout;
        let mut finish: Option<Outcome> = None;
        let mut start = false;
        let mut ask = false;
        match &mut self.page {
            Page::Info(i) => {
                i.box_h.run(dt, 0.3, instant);
                i.scroll.run(dt, 0.3, instant);
                i.pop.run(dt, 0.002, instant);
            }
            Page::Drag(d) => {
                d.tgt.run(dt, 0.002, instant);
                d.path.run(dt, 0.002, instant);
                d.ghost.run(dt, 0.002, instant);
                d.lift.run(dt, 0.002, instant);
                d.scale.run(dt, 0.002, instant);
                d.bar_vis.run(dt, 0.002, instant);
                d.bar.run(dt, 0.002, instant);
                d.revive.run(dt, 0.002, instant);
                d.spit.run(dt, 0.002, instant);
                d.undo.target = if d.grace.is_some() && d.phase == Phase::Working {
                    1.0
                } else {
                    0.0
                };
                d.undo.run(dt, 0.002, instant);
                if let Some(t) = &mut d.grace {
                    *t += elapsed;
                    if *t >= GRACE_SECS {
                        // 倒數完：進度條校正成剛好 25%，真的開始做
                        d.grace = None;
                        d.bar.target = GRACE_BAR;
                        start = true;
                    } else if d.phase == Phase::Working {
                        // 進度條在倒數期間從 0 跑到 25%：差距決定速度，再加最低速度，
                        // 到位前不會停（舊專案的曲線）。減少動態時直接到位
                        let p = d.bar.target;
                        let np = if instant {
                            GRACE_BAR
                        } else {
                            (p + (GRACE_BAR - p).max(0.01) * elapsed).min(GRACE_BAR)
                        };
                        d.bar.x = np;
                        d.bar.target = np;
                        d.bar.v = 0.0;
                    }
                }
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
                        if !d.absorbed && (d.icon_alpha(&layout) < 0.35 || instant) {
                            // 目的地「收下」：彈一下
                            d.absorbed = true;
                            d.tgt.target = 1.0;
                            if !instant {
                                d.tgt.v += 1.4;
                            }
                        }
                        if !a && !b {
                            d.phase = Phase::Working;
                            if d.ask {
                                // 撞名：收下的動畫演完才問，先不顯示進度條
                                d.ask = false;
                                ask = true;
                            } else if d.done.is_none() {
                                d.bar_vis.target = 1.0;
                            }
                        }
                    }
                    Phase::Working => {
                        if let Some(f) = &d.done {
                            // 只有成功才把進度條補滿再換頁；取消、失敗補滿會像是裝好了，直接換頁
                            let ok = matches!(
                                f,
                                Outcome::Installed { .. } | Outcome::Uninstalled { .. }
                            );
                            if d.bar_vis.target == 0.0 || !ok {
                                // 動畫做完之前就裝好了：不閃進度條
                                finish = Some(f.clone());
                            } else {
                                d.bar.target = 1.0;
                                if d.bar.x > 0.995 || instant {
                                    let t = *d.done_at.get_or_insert(now);
                                    if t.elapsed().as_millis() > 180 || instant {
                                        finish = Some(f.clone());
                                    }
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        if start {
            self.working = true;
            self.focus = None;
            self.push_start();
        }
        let ready = self
            .ending
            .as_ref()
            .is_some_and(|e| e.result.is_some() && e.started.elapsed() >= ENDING_MIN);
        if ready && let Some(result) = self.ending.take().and_then(|e| e.result) {
            self.finish_ending(result);
        }
        if let Some(o) = finish {
            let mut info = self.result_page(&o);
            // 減少動態時不縮放，只留換頁的淡入
            if !self.reduced {
                info.pop.x = POP_FROM;
            }
            self.go_to(Page::Info(info));
        }
        if ask {
            self.go_to(Page::Info(self.conflict_info()));
        }
    }

    /// 目前的範圍是不是整台電腦。
    fn is_machine(&self) -> bool {
        self.s.scope.as_ref().is_some_and(|s| s.machine)
    }

    /// 解除安裝的「資源回收筒」前面要不要顯示盾牌。盾牌代表接下來會出現權限確認視窗，
    /// 所以畫面已經有系統管理員權限時不顯示。
    fn shows_uninstall_shield(&self) -> bool {
        self.mode == Mode::Uninstall && self.is_machine() && !self.s.elevated
    }

    /// 解除安裝要不要先倒數。整台電腦範圍不倒數，權限確認視窗就是反悔的機會。
    fn has_grace(&self) -> bool {
        self.mode == Mode::Uninstall && !self.is_machine()
    }

    /// 送出「開始」。範圍是整台電腦時，同時進入等待權限確認的狀態。
    fn push_start(&mut self) {
        self.waiting = self.is_machine();
        self.creep = None;
        self.drop_cancel_focus();
        self.actions.push(Action::Start);
    }

    /// 寫檔程式已經交還前景的權利（`Notifier::foreground`）：結束等待狀態。
    pub fn elevation_ready(&mut self) {
        self.waiting = false;
        // 解除安裝沒有逐項的進度，進度條會一直是空的，所以先填到和倒數結束時相同的位置。
        if self.mode == Mode::Uninstall
            && let Page::Drag(d) = &mut self.page
        {
            d.bar.target = GRACE_BAR;
        }
        self.last_tick = Instant::now();
    }

    pub fn work_progress(&mut self, p: f32) {
        self.waiting = false;
        if self.mode == Mode::Install {
            self.creep = Some(Creep {
                reported: p,
                idle: 0.0,
            });
        }
        // 有倒數的解除安裝：前 25% 是倒數用掉的，真正的進度接在後面
        let p = if self.has_grace() {
            GRACE_BAR + p.clamp(0.0, 1.0) * (1.0 - GRACE_BAR)
        } else {
            p
        };
        if let Page::Drag(d) = &mut self.page {
            d.bar.target = p.max(d.bar.target);
        }
    }

    /// 進度條現在要不要緩慢前進。只用在安裝畫面，系統要求減少動態時也要前進。
    pub fn creeping(&self) -> bool {
        self.mode == Mode::Install
            && self.working
            && !self.waiting
            && !self.cancelling
            && matches!(&self.page, Page::Drag(d)
                if d.phase == Phase::Working && d.done.is_none())
    }

    /// 過了 `elapsed` 秒沒有新的回報時，讓進度條往上限靠近。
    pub fn creep(&mut self, elapsed: f32) {
        if !self.creeping() {
            return;
        }
        // 電腦從睡眠恢復時不可以一次前進太多
        let elapsed = elapsed.min(1.0);
        let was_animating = self.animating();
        let c = self.creep.get_or_insert_default();
        c.idle += elapsed;
        if c.idle < CREEP_DELAY {
            return;
        }
        let cap = c.reported + (CREEP_END - c.reported).max(0.0) * CREEP_SHARE;
        if let Page::Drag(d) = &mut self.page
            && d.bar.target < cap
        {
            d.bar.target = cap - (cap - d.bar.target) * (-elapsed / CREEP_TAU).exp();
            // 正在動畫時不能重設，否則會少算一段時間
            if !was_animating {
                self.last_tick = Instant::now();
            }
        }
    }

    /// 說明可不可以顯示，不考慮圖示有沒有被按著。
    fn hint_context(&self) -> bool {
        self.mode == Mode::Install
            && self.prev.is_none()
            && !self.working
            && !self.waiting
            && !self.picking
            && !self.denied
            // 焦點在「變更…」時按 Enter 會開啟選擇資料夾的視窗
            && self.focus != Some(Stop::Change)
    }

    /// 現在可不可以開始顯示說明。
    fn hint_allowed(&self) -> bool {
        self.hint_context() && matches!(&self.page, Page::Drag(d) if d.phase == Phase::Idle)
    }

    /// 可以顯示說明、但是還沒有顯示，需要計時。
    pub fn hint_waiting(&self) -> bool {
        self.hint.target == 0.0 && self.hint_allowed()
    }

    /// 等待了 `elapsed` 秒。
    pub fn hint_tick(&mut self, elapsed: f32) {
        if !self.hint_waiting() {
            return;
        }
        self.hint_idle += elapsed.min(1.0);
        if self.hint_idle >= HINT_DELAY {
            self.set_hint(1.0);
        }
    }

    /// 使用者按下按鍵或滑鼠，重新計時。已經顯示的說明保持顯示。
    pub fn restart_hint_wait(&mut self) {
        self.hint_idle = 0.0;
    }

    /// 隱藏說明並重新計時。
    fn hide_hint(&mut self) {
        self.hint_idle = 0.0;
        self.set_hint(0.0);
    }

    fn set_hint(&mut self, target: f32) {
        if self.hint.target == target {
            return;
        }
        let was_animating = self.animating();
        self.hint.target = target;
        if self.reduced {
            self.hint.settle();
        }
        self.retarget_bar();
        if !was_animating {
            self.last_tick = Instant::now();
        }
    }

    /// 沒有背景圖時說明的文字框。
    fn hint_rect(&self) -> D2D_RECT_F {
        let top = if self.s.scope.is_some() {
            // 和拒絕說明相同的位置，兩者不會同時出現
            self.layout.opt_y + 17.0
        } else if self.downgrade_warning().is_some() {
            362.0 + self.layout.dy
        } else {
            342.0 + self.layout.dy
        };
        rect(0.0, top, self.layout.w, top + 16.0)
    }

    /// 倒數前的檢查查到有程式開著要刪的檔案。還在同一次倒數裡才算：停掉倒數、不開始拆，
    /// 圖示收完就換到「正在執行」頁。倒數已經結束（真的開始拆了，核心會自己再查）、
    /// 按過復原、或是舊的倒數查到的，都不理。
    pub fn in_use_found(&mut self, check: u32, apps: Vec<BusyApp>) {
        if check != self.check_gen || apps.is_empty() || self.working {
            return;
        }
        let Page::Drag(d) = &mut self.page else {
            return;
        };
        if d.grace.is_none() || d.done.is_some() {
            return;
        }
        d.grace = None;
        let o = Outcome::UninstallInUse(apps);
        self.result = Some(o.clone());
        d.done = Some(o);
        self.focus = None;
        self.last_tick = Instant::now();
    }

    pub fn work_done(&mut self, o: Outcome) {
        // 結束程式的結果只在「正在結束」的頁面有意義
        if self.ending.is_none() && matches!(o, Outcome::AppsEnded | Outcome::AppsLeft { .. }) {
            return;
        }
        self.working = false;
        self.waiting = false;
        self.drop_cancel_focus();
        if o == Outcome::ElevationDenied {
            // 按了「否」：不走交給拖曳頁的動畫，立刻回到圖示在原位的拖曳頁並顯示說明。
            self.cancelling = false;
            self.ending = None;
            self.result = Some(Outcome::ElevationDenied);
            self.denied = true;
            self.go_to(Page::Drag(Drag::new(self.mode)));
            self.last_tick = Instant::now();
            return;
        }
        self.result = Some(o.clone());
        if let Some(ending) = &mut self.ending {
            ending.result = Some(o);
        } else if let Page::Drag(d) = &mut self.page {
            d.done = Some(o);
        }
        self.last_tick = Instant::now();
    }

    /// 關閉鈕、系統的關閉（Alt+F4），以及沒有「取消」按鈕可退回的畫面的 Esc 都走這裡。
    /// 安裝中：要求取消並還原（只要求一次，之後按了沒反應）；解除安裝真的開始做之後：沒反應；
    /// 其他時候（包含解除安裝的倒數期間，核心還沒被叫到）：關視窗。
    pub fn request_close(&mut self) {
        if !self.working {
            self.quit = true;
        } else if self.mode == Mode::Install && !self.cancelling {
            self.cancelling = true;
            self.drop_cancel_focus();
            self.actions.push(Action::Cancel);
        }
    }

    /// Esc：有「取消」按鈕可以退回的頁面（撞名和無法使用安裝位置）按下那顆按鈕，
    /// 正在換頁時不做任何事；其他情況和關閉鈕相同。
    pub fn escape(&mut self) {
        if let Page::Info(i) = &self.page
            && let Some(n) = i.buttons.iter().position(|b| b.act == Act::Back)
        {
            if self.prev.is_none() {
                self.activate(Hit::Button(n));
            }
            return;
        }
        self.request_close();
    }

    /// 關閉鈕要不要變暗（解除安裝開始做之後不能關；倒數期間還能關，不變暗）。
    fn close_disabled(&self) -> bool {
        self.working && self.mode == Mode::Uninstall
    }

    fn start_absorb(&mut self, v: (f32, f32)) {
        // 目前使用者的解除安裝先倒數，倒數完才開始（任務單 025）；安裝和整台電腦的解除安裝馬上開始
        if self.picking {
            return;
        }
        let grace = self.has_grace();
        let layout = self.layout;
        let (home, target) = (layout.home, layout.target);
        let Page::Drag(d) = &mut self.page else {
            return;
        };
        // 開始之後不保留焦點，之後的畫面才不會誤用它
        self.focus = None;
        d.phase = Phase::Absorbing;
        d.hovering = false;
        let (px, py) = d.pos(&layout);
        d.absorb_d0 = ((target.0 - px).powi(2) + (target.1 - py).powi(2))
            .sqrt()
            .max(1.0);
        for (s, t, v) in [
            (&mut d.x, target.0 - home.0, v.0),
            (&mut d.y, target.1 - home.1, v.1),
        ] {
            s.target = t;
            s.v = v;
            s.response = 0.3;
            s.damping = 1.0;
        }
        d.scale.target = ABSORB;
        d.scale.response = 0.3;
        d.ghost.target = 0.16;
        // 放進去就是放下了，影子跟著收；圖示本身也在淡出
        d.lift.target = 0.0;
        d.path.target = 0.0;
        if grace {
            d.grace = Some(0.0);
            // 復原後再拖一次要從頭跑
            d.bar.x = 0.0;
            d.bar.v = 0.0;
            d.bar.target = 0.0;
            // 倒數的同時先查有沒有程式開著：開著就馬上講，不要讓人白等 4 秒（2026-12-14 使用者回報）
            self.check_gen = self.check_gen.wrapping_add(1);
            self.actions.push(Action::Check(self.check_gen));
        } else if self.s.conflict.is_some() {
            // 第一次安裝撞名：照常收下，但不開始，收下的動畫結束後再問
            d.ask = true;
        } else {
            self.working = true;
            self.push_start();
        }
        self.hide_hint();
        self.last_tick = Instant::now();
    }

    /// 倒數期間按了「復原」：不開始，圖示從回收筒彈回原位，回到可以再拖的拖曳頁。
    fn undo_grace(&mut self) {
        let layout = self.layout;
        let Page::Drag(d) = &mut self.page else {
            return;
        };
        if d.grace.is_none() {
            return;
        }
        d.grace = None;
        // 這次倒數查到的結果不要了
        self.check_gen = self.check_gen.wrapping_add(1);
        // 收下的反過來：從目的地出發、淡入、縮放回 1，彈簧跟放開滑鼠彈回原位同一套
        d.phase = Phase::Returning;
        d.absorbed = false;
        d.hovering = false;
        d.x.x = layout.target.0 - layout.home.0;
        d.y.x = layout.target.1 - layout.home.1;
        for s in [&mut d.x, &mut d.y] {
            s.v = 0.0;
            s.target = 0.0;
            s.response = 0.3;
            s.damping = 0.72;
        }
        d.scale.x = ABSORB;
        d.scale.v = 0.0;
        d.scale.target = 1.0;
        d.scale.response = 0.3;
        d.revive.x = 0.0;
        d.revive.v = 0.0;
        d.revive.target = 1.0;
        d.lift.target = 0.0;
        // 回收筒把它「吐出來」：很快鼓一下再彈回（使用者手測後要求，要靈動、不要停留）
        d.tgt.target = 1.0;
        if !self.reduced {
            d.spit.v += SPIT_KICK;
        }
        d.bar_vis.target = 0.0;
        d.bar.target = 0.0;
        self.focus = None;
        self.hover = Hit::None;
        self.pressed = None;
        self.update_scope_targets();
        self.last_tick = Instant::now();
    }

    /// 「復原」按鈕現在能不能按（倒數中、進度條已經出現）。
    fn undo_ready(&self) -> bool {
        self.prev.is_none()
            && matches!(&self.page, Page::Drag(d)
                if d.grace.is_some() && d.phase == Phase::Working && self.undo_alpha(d) > 0.3)
    }

    /// 資訊區的進度內容的不透明度。原本的各列淡出完畢之後才淡入。
    fn bar_content_alpha(d: &Drag) -> f32 {
        (2.0 * d.bar_vis.x.clamp(0.0, 1.0) - 1.0).max(0.0)
    }

    /// 「復原」實際畫出來的不透明度。有背景圖時按鈕在資訊區裡，和進度內容一起淡入。
    fn undo_alpha(&self, d: &Drag) -> f32 {
        let undo = d.undo.x.clamp(0.0, 1.0);
        if self.backdrop.is_some() {
            undo * Self::bar_content_alpha(d)
        } else {
            undo
        }
    }

    fn undo_rect(&self) -> D2D_RECT_F {
        // 有背景圖時「復原」在資訊區的右邊，垂直置中
        if self.backdrop.is_some() {
            let layout = self.drag_bar();
            let right = self.layout.w - bar::PAD;
            let left = right - self.button_width(self.tr(texts::UNDO));
            let cy = layout.top + layout.height / 2.0;
            return rect(
                left,
                cy - bar::BUTTON_H / 2.0,
                right,
                cy + bar::BUTTON_H / 2.0,
            );
        }
        let w = (measure(&self.dw, self.tr(texts::UNDO), &self.fonts.button, 300.0).0 + 48.0)
            .max(88.0)
            .round();
        let x = ((self.layout.w - w) / 2.0).round();
        let top = self.layout.undo_top;
        rect(x, top, x + w, top + 32.0)
    }

    /// 範圍勾選框那一列（含文字）的點擊範圍。
    fn scope_rect(&self) -> D2D_RECT_F {
        if self.backdrop.is_some() {
            return self.drag_bar().scope.unwrap_or_default();
        }
        let tw = measure(
            &self.dw,
            self.tr(texts::SCOPE_OPTION),
            &self.fonts.label,
            400.0,
        )
        .0;
        let total = 16.0 + 8.0 + 16.0 + 6.0 + tw;
        let l = ((self.layout.w - total) / 2.0).round();
        let y = self.layout.opt_y;
        rect(l - 6.0, y - 14.0, l + total + 6.0, y + 14.0)
    }

    /// 範圍勾選框現在能不能點。
    fn scope_ready(&self) -> bool {
        // 解除安裝畫面不畫勾選框，所以也不能有可以點的範圍。
        self.mode == Mode::Install
            && self.prev.is_none()
            && !self.waiting
            && matches!(&self.page, Page::Drag(d)
                if matches!(d.phase, Phase::Idle | Phase::Returning))
            && self.s.scope.as_ref().is_some_and(|s| s.enabled)
    }

    /// 切換範圍：勾選狀態反過來，安裝路徑和撞名資訊換成另一個範圍的。
    pub fn toggle_scope(&mut self) {
        if !self.scope_ready() {
            return;
        }
        self.denied = false;
        // 先恢復目前範圍的預設位置，再和另一個範圍交換
        if let Some((path, conflict)) = self.origin.take() {
            self.s.install_path = path;
            self.s.conflict = conflict;
        }
        let s = &mut self.s;
        let Some(scope) = s.scope.as_mut() else {
            return;
        };
        scope.machine = !scope.machine;
        let machine = scope.machine;
        if let Some(other) = scope.other.as_mut() {
            std::mem::swap(&mut s.install_path, &mut other.install_path);
            std::mem::swap(&mut s.conflict, &mut other.conflict);
        }
        self.actions.push(Action::SetScope(machine));
        self.path_changed();
        self.update_scope_targets();
    }

    /// 目前頁面的桌面捷徑勾選框。
    fn desktop_check(&self) -> Option<&DesktopCheck> {
        match &self.page {
            Page::Info(i) => i.desktop.as_ref(),
            Page::Drag(_) => None,
        }
    }

    /// 桌面捷徑的勾選框現在能不能操作。
    fn desktop_ready(&self) -> bool {
        self.prev.is_none() && self.desktop_check().is_some_and(|d| d.usable)
    }

    /// 切換桌面捷徑。畫面立即顯示新的狀態，結果由 [`Self::desktop_shortcut_done`] 修正。
    /// 前一次還沒有結果時不做任何事。
    pub fn toggle_desktop(&mut self) {
        if !self.desktop_ready() {
            return;
        }
        let Page::Info(i) = &mut self.page else {
            return;
        };
        let Some(d) = i.desktop.as_mut().filter(|d| !d.pending) else {
            return;
        };
        d.on = !d.on;
        d.pending = true;
        self.actions.push(Action::SetDesktopShortcut(d.on));
    }

    /// 收到桌面捷徑的操作結果。`None` 代表無法得知狀態，勾選框恢復原狀並停用。
    pub fn desktop_shortcut_done(&mut self, state: Option<bool>) {
        let focused = self.focus == Some(Stop::Desktop);
        let Page::Info(i) = &mut self.page else {
            return;
        };
        let Some(d) = i.desktop.as_mut().filter(|d| d.pending) else {
            return;
        };
        d.pending = false;
        match state {
            Some(now) => d.on = now,
            None => {
                // 要求只由 `toggle_desktop` 送出，所以要求之前的值是目前的相反。
                d.on = !d.on;
                d.usable = false;
                if focused {
                    self.focus = None;
                }
                self.update_scope_targets();
            }
        }
    }

    /// 依目前狀態設定勾選框兩個彈簧的目標值。
    fn update_scope_targets(&mut self) {
        let was_animating = self.animating();
        let hot = (self.scope_ready() && self.hover == Hit::Scope)
            || (self.desktop_ready() && self.hover == Hit::Desktop);
        // `hot` 是真時 `hover` 一定是其中一個勾選框。
        let down = hot && self.pressed == Some(self.hover);
        let hot_target = if hot { 1.0 } else { 0.0 };
        let down_target = if down { 1.0 } else { 0.0 };
        let changed = self.scope_hot.target != hot_target || self.scope_down.target != down_target;
        self.scope_hot.target = hot_target;
        self.scope_down.target = down_target;
        // 畫面睡著時 last_tick 是舊的，要把時間重設，避免第一格的時間太長。
        // 正在動畫時不能重設，否則會把經過的時間吃掉，進行中的動畫和解除安裝倒數會停住。
        if !was_animating && changed {
            self.last_tick = Instant::now();
        }
    }

    // ---------- 輸入 ----------

    pub fn hit(&self, x: f32, y: f32) -> Hit {
        let close = self.layout.close;
        let target = self.layout.target;
        if self.prev.is_some() {
            return if (x - close.0).hypot(y - close.1) < 14.0 {
                Hit::Close
            } else {
                Hit::None
            };
        }
        if (x - close.0).hypot(y - close.1) < 14.0 {
            return Hit::Close;
        }
        // 資訊區還在改變高度時，只有已經畫出來的部分點得到
        let in_bar = self.backdrop.is_none() || y >= self.layout.h - self.bar.x;
        match &self.page {
            Page::Drag(d) => {
                if self.undo_ready() && inside(&self.undo_rect(), x, y) {
                    return Hit::Button(0);
                }
                if self.cancel_ready() && in_bar {
                    let r = self.cancel_rect();
                    let area = rect(r.left - 6.0, r.top - 6.0, r.right + 6.0, r.bottom + 6.0);
                    if inside(&area, x, y) {
                        return Hit::Cancel;
                    }
                }
                if self.scope_ready() && in_bar && inside(&self.scope_rect(), x, y) {
                    return Hit::Scope;
                }
                if matches!(d.phase, Phase::Idle | Phase::Returning | Phase::Dragging) {
                    let (px, py) = d.pos(&self.layout);
                    let half = ICON * d.scale.x / 2.0;
                    if (x - px).abs() < half && (y - py).abs() < half {
                        return Hit::AppIcon;
                    }
                }
                if self.location_ready()
                    && in_bar
                    && self.change_hit_rect().is_some_and(|r| inside(&r, x, y))
                {
                    return Hit::ChangeLocation;
                }
                if matches!(d.phase, Phase::Idle | Phase::Returning)
                    && (x - target.0).abs() < ICON / 2.0
                    && (y - target.1).abs() < ICON / 2.0
                {
                    return Hit::Target;
                }
                Hit::None
            }
            Page::Info(i) => {
                if !in_bar {
                    return Hit::None;
                }
                let l = self.info_layout(i);
                for (n, r) in l.buttons.iter().enumerate() {
                    if !i.disabled(n) && inside(r, x, y) {
                        return Hit::Button(n);
                    }
                }
                if self.desktop_ready()
                    && let Some(r) = &l.desktop
                    && inside(r, x, y)
                {
                    return Hit::Desktop;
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

    /// 按在這裡要不要交給系統拖動視窗：最上面那一條、而且沒按在任何東西上。
    pub fn drags_window(&self, x: f32, y: f32) -> bool {
        y < DRAG_BAR && self.hit(x, y) == Hit::None
    }

    pub fn mouse_down(&mut self, x: f32, y: f32) -> bool {
        if self.picking {
            self.pressed = None;
            return false;
        }
        self.restart_hint_wait();
        let h = self.hit(x, y);
        self.pressed = Some(h);
        self.focus = None;
        let layout = self.layout;
        if h == Hit::AppIcon
            && let Page::Drag(d) = &mut self.page
        {
            self.denied = false;
            let (px, py) = d.pos(&layout);
            d.phase = Phase::Dragging;
            d.grab = (x - px, y - py);
            d.press = (x, y);
            d.moved = false;
            d.samples.clear();
            d.scale.target = PICKUP;
            d.scale.response = 0.2;
            d.ghost.target = 0.16;
            d.lift.target = 1.0;
            d.path.target = 1.0;
            d.x.v = 0.0;
            d.y.v = 0.0;
            self.last_tick = Instant::now();
            self.retarget_bar();
            return true;
        }
        self.update_scope_targets();
        false
    }

    pub fn mouse_move(&mut self, x: f32, y: f32) {
        let dragging = matches!(&self.page, Page::Drag(d) if d.phase == Phase::Dragging);
        if !dragging {
            self.set_hover(self.hit(x, y));
            return;
        }
        let layout = self.layout;
        let (home, target) = (layout.home, layout.target);
        let Page::Drag(d) = &mut self.page else {
            return;
        };
        let raw = (x - d.grab.0, y - d.grab.1);
        let now = Instant::now();
        d.samples.push((now, raw.0, raw.1));
        d.samples.retain(|(t, _, _)| (now - *t).as_millis() < 80);
        let dist = (target.0 - raw.0).hypot(target.1 - raw.1);
        let k = if dist < MAGNET_RANGE {
            MAGNET_STRENGTH * (1.0 - dist / MAGNET_RANGE)
        } else {
            0.0
        };
        // 拖到視窗邊緣不是硬停，而是越拉越緊（橡皮筋）
        let disp = (
            rubber(
                raw.0 + (target.0 - raw.0) * k,
                ICON / 2.0,
                layout.w - ICON / 2.0,
                layout.w,
            ),
            rubber(
                raw.1 + (target.1 - raw.1) * k,
                ICON / 2.0,
                layout.h - ICON / 2.0,
                layout.h,
            ),
        );
        d.x.x = disp.0 - home.0;
        d.y.x = disp.1 - home.1;
        d.x.target = d.x.x;
        d.y.target = d.y.x;
        // 重疊就算命中（目的地往外撐 HIT_TOLERANCE）
        let half = ICON * d.scale.x / 2.0;
        let reach = ICON / 2.0 + HIT_TOLERANCE + half;
        d.hovering = (disp.0 - target.0).abs() < reach && (disp.1 - target.1).abs() < reach;
        d.tgt.target = if d.hovering { HOVER } else { 1.0 };
        d.moved |= (x - d.press.0).hypot(y - d.press.1) >= DRAG_SLOP;
        if d.moved {
            self.hide_hint();
        }
    }

    /// 放開滑鼠（或滑鼠被搶走）。
    pub fn mouse_up(&mut self, x: f32, y: f32, cancelled: bool) {
        let pressed = self.pressed.take();
        self.update_scope_targets();
        let mut absorb = None;
        // 按下圖示之後沒有拖曳就放開
        let mut clicked = false;
        if let Page::Drag(d) = &mut self.page
            && d.phase == Phase::Dragging
        {
            d.moved |= (x - d.press.0).hypot(y - d.press.1) >= DRAG_SLOP;
            clicked = !d.moved && !cancelled;
            let mut v = (0.0, 0.0);
            if let (Some(f), Some(l)) = (d.samples.first(), d.samples.last()) {
                let dt = (l.0 - f.0).as_secs_f32();
                if dt > 0.005 {
                    v = ((l.1 - f.1) / dt, (l.2 - f.2) / dt);
                }
            }
            // 只看放手時有沒有在目的地上，不用速度推算落點：安裝會真的改動電腦，
            // 不該因為手一抖甩過去就觸發（舊專案 ADR-0002 決定三）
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
                d.lift.target = 0.0;
                d.tgt.target = 1.0;
                d.path.target = 0.0;
                d.hovering = false;
            }
            self.last_tick = Instant::now();
        }
        if let Some(v) = absorb {
            self.start_absorb(v);
            return;
        }
        if matches!(&self.page, Page::Drag(d) if d.moved && d.phase == Phase::Returning) {
            self.hide_hint();
        } else if clicked && self.hint_context() {
            self.set_hint(1.0);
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
            // 取消會還原，而且可以重新安裝，所以不另外詢問
            Hit::Close | Hit::Cancel => self.request_close(),
            Hit::Scope => self.toggle_scope(),
            Hit::Desktop => self.toggle_desktop(),
            Hit::ChangeLocation | Hit::Target => self.pick_location(),
            Hit::Button(_) if matches!(&self.page, Page::Drag(_)) => self.undo_grace(),
            Hit::Button(n) => {
                let act = match &self.page {
                    Page::Info(i) => i.buttons.get(n).map(|b| b.act),
                    _ => None,
                };
                match act {
                    Some(Act::Done) => self.quit = true,
                    // 開啟 App 後安裝程式的事就做完了，一起關掉
                    Some(Act::OpenApp) => {
                        self.actions.push(Action::OpenApp);
                        self.quit = true;
                    }
                    Some(Act::OpenFolder) => self.actions.push(Action::ShowFolder),
                    // 撞名的詢問頁按了取消：回到新的拖曳頁，可以再拖一次，什麼都不送
                    Some(Act::Back) => self.go_to(Page::Drag(Drag::new(self.mode))),
                    Some(Act::PickAgain) => {
                        self.go_to(Page::Drag(Drag::new(self.mode)));
                        // 視窗開啟期間畫面不會前進，所以直接換到拖曳頁
                        self.prev = None;
                        self.fade.settle();
                        self.settle_bar();
                        self.request_pick();
                    }
                    Some(Act::UseSuggested) => {
                        self.go_to(Page::Drag(Drag::new(self.mode)));
                        self.picking = true;
                        self.actions.push(Action::UseSuggested);
                    }
                    // 撞名的詢問頁按了「安裝到…」：換成改裝的位置再開始
                    Some(Act::UseProposed) => {
                        let Some(path) = self
                            .s
                            .conflict
                            .as_ref()
                            .and_then(|c| c.proposed_path.clone())
                        else {
                            return;
                        };
                        self.s.install_path = path;
                        self.actions.push(Action::UseProposed);
                        self.resume_work();
                    }
                    Some(Act::EndApps | Act::RetryEnd) => self.begin_ending(false),
                    Some(Act::ForceEnd) => self.begin_ending(true),
                    Some(Act::Recycle) => self.start_recycle(),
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
        let max = match &self.page {
            Page::Info(i) => self.max_scroll_of(i),
            _ => return,
        };
        if let Page::Info(i) = &mut self.page {
            i.scroll.target = (i.scroll.target - delta / 120.0 * LINE_H * 2.0).clamp(0.0, max);
            self.last_tick = Instant::now();
        }
    }

    /// 以鍵盤捲動結果頁的清單。清單不需要捲動、不在結果頁或正在換頁時沒有作用。
    pub fn scroll_key(&mut self, key: ScrollKey) {
        if self.prev.is_some() {
            return;
        }
        let was_animating = self.animating();
        let target = {
            let Page::Info(i) = &self.page else {
                return;
            };
            if i.lines.is_empty() {
                return;
            }
            let max = self.max_scroll_of(i);
            if max <= 0.0 {
                return;
            }
            let staged = self.backdrop.is_some();
            let line = if staged { bar::LINE } else { LINE_H };
            let visible = if staged {
                self.info_bar(i).list.map_or(0.0, |r| r.bottom - r.top) - bar::LIST_PAD_Y * 2.0
            } else {
                i.box_target() - BOX_PAD * 2.0
            };
            let step = (visible - line).max(line);
            let target = match key {
                ScrollKey::LineUp => i.scroll.target - line,
                ScrollKey::LineDown => i.scroll.target + line,
                ScrollKey::PageUp => i.scroll.target - step,
                ScrollKey::PageDown => i.scroll.target + step,
                ScrollKey::Start => 0.0,
                ScrollKey::End => max,
            };
            target.clamp(0.0, max)
        };
        let Page::Info(i) = &mut self.page else {
            return;
        };
        if i.scroll.target == target {
            return;
        }
        i.scroll.target = target;
        // 畫面睡著時 last_tick 是舊的，要把時間重設；正在動畫時不能重設，做法和
        // `update_scope_targets` 相同。
        if !was_animating {
            self.last_tick = Instant::now();
        }
    }

    /// Ctrl+C：把結果頁的內容放進 `Action::Copy`。不能複製時不送任何動作。
    pub fn copy(&mut self) {
        if let Some(text) = self.copy_text() {
            self.actions.push(Action::Copy(text));
        }
    }

    /// 結果頁可以複製的文字：標題、說明和清單的全部項目，以 `\r\n` 分隔。
    /// 不是結果頁或正在換頁時是 `None`。
    fn copy_text(&self) -> Option<String> {
        if self.prev.is_some() {
            return None;
        }
        let Page::Info(i) = &self.page else {
            return None;
        };
        let msg = i.msg.replace('\n', "\r\n");
        let mut parts: Vec<&str> = Vec::new();
        if !i.title.is_empty() {
            parts.push(&i.title);
        }
        if !msg.is_empty() {
            parts.push(&msg);
        }
        parts.extend(i.lines.iter().map(String::as_str).filter(|s| !s.is_empty()));
        Some(parts.join("\r\n"))
    }

    /// Enter：焦點在「變更…」、「復原」或結果頁的按鈕時按下它。焦點在勾選框或沒有焦點時
    /// 執行主要的動作，也就是安裝畫面開始安裝，結果頁按主要按鈕。焦點在勾選框時的做法和
    /// Windows 的對話框相同。解除安裝是破壞性動作，不可以是預設動作，所以解除安裝畫面
    /// 只有焦點在 App 圖示時才開始。
    pub fn enter(&mut self) {
        if self.picking {
            return;
        }
        if self.focus == Some(Stop::Change) && self.location_ready() {
            self.pick_location();
            return;
        }
        match &self.page {
            Page::Drag(d) if d.phase == Phase::Idle => {
                if self.mode == Mode::Install || self.focus == Some(Stop::AppIcon) {
                    self.start_absorb((0.0, 0.0));
                }
            }
            // 倒數中和安裝中：只有用 Tab 移到「復原」或「取消」才會被按下去
            Page::Drag(_) => {
                if self.focus == Some(Stop::Undo) {
                    self.undo_grace();
                } else if self.focus == Some(Stop::Cancel) && self.cancel_ready() {
                    self.activate(Hit::Cancel);
                }
            }
            Page::Info(i) => {
                let focused = match self.focus {
                    Some(Stop::Button(n)) => Some(n),
                    _ => None,
                };
                if let Some(n) = focused.or(i.buttons.iter().position(|b| b.primary)) {
                    self.activate(Hit::Button(n));
                }
            }
        }
    }

    /// 空白鍵：按有焦點的按鈕，切換有焦點的勾選框，或在焦點是 App 圖示時開始解除安裝。
    pub fn space(&mut self) {
        if self.picking {
            return;
        }
        match self.focus {
            Some(Stop::Button(n)) => self.activate(Hit::Button(n)),
            Some(Stop::Desktop) => self.toggle_desktop(),
            Some(Stop::Undo) => self.undo_grace(),
            Some(Stop::Change) => self.pick_location(),
            Some(Stop::Scope) => self.toggle_scope(),
            Some(Stop::Cancel) => {
                // 不能使用時不可以呼叫，否則沒有工作時會關閉視窗
                if self.cancel_ready() {
                    self.activate(Hit::Cancel);
                }
            }
            Some(Stop::AppIcon) => {
                if matches!(&self.page, Page::Drag(d) if d.phase == Phase::Idle) {
                    self.start_absorb((0.0, 0.0));
                }
            }
            None => {}
        }
    }

    /// 依照順序傳回目前可以停留的項目。
    fn focus_stops(&self) -> Vec<Stop> {
        if self.prev.is_some() || self.picking {
            return Vec::new();
        }
        match &self.page {
            Page::Drag(_) if self.undo_ready() => vec![Stop::Undo],
            Page::Drag(_) if self.cancel_ready() => vec![Stop::Cancel],
            // 圖示要停在原位而且還沒有開始，才可以停留
            Page::Drag(d) if self.mode == Mode::Uninstall => {
                let ready = d.phase == Phase::Idle && !self.working && !self.waiting;
                ready.then_some(Stop::AppIcon).into_iter().collect()
            }
            Page::Drag(_) => {
                let change = self.location_ready().then_some(Stop::Change);
                let scope = self.scope_ready().then_some(Stop::Scope);
                change.into_iter().chain(scope).collect()
            }
            Page::Info(i) => {
                let desktop = self.desktop_ready().then_some(Stop::Desktop);
                (0..i.buttons.len())
                    .filter(|&n| !i.disabled(n))
                    .map(Stop::Button)
                    .chain(desktop)
                    .collect()
            }
        }
    }

    /// Tab 移到下一個項目，`back` 是真時（Shift+Tab）移到上一個。
    pub fn tab(&mut self, back: bool) {
        let stops = self.focus_stops();
        let Some(last) = stops.len().checked_sub(1) else {
            return;
        };
        let (first, end) = if back { (last, 0) } else { (0, last) };
        // 拖曳頁的「變更…」和範圍勾選框走到盡頭時先清掉焦點，讓使用者可以用 Enter 開始安裝
        let leaves = matches!(stops[0], Stop::Change | Stop::Scope);
        let current = self.focus.and_then(|f| stops.iter().position(|&s| s == f));
        self.focus = match current {
            None => Some(stops[first]),
            Some(n) if n == end => (!leaves).then(|| stops[first]),
            Some(n) => Some(stops[if back { n - 1 } else { n + 1 }]),
        };
        if self.focus == Some(Stop::Change) {
            self.hide_hint();
        }
    }

    /// 清掉鍵盤焦點。用在不會走到 [`Self::mouse_down`] 的滑鼠按下訊息。
    pub fn clear_focus(&mut self) {
        self.focus = None;
        self.restart_hint_wait();
    }

    fn set_hover(&mut self, h: Hit) {
        self.hover = h;
        if let Page::Drag(d) = &mut self.page
            && matches!(d.phase, Phase::Idle | Phase::Returning)
        {
            let target = if matches!(h, Hit::Target | Hit::ChangeLocation) {
                1.0
            } else {
                0.0
            };
            if d.path.target != target {
                d.path.target = target;
                self.last_tick = Instant::now();
            }
        }
        self.update_scope_targets();
    }

    pub fn mouse_leave(&mut self) {
        self.tracking = false;
        self.set_hover(Hit::None);
    }

    // ---------- 版面 ----------

    fn info_layout(&self, i: &Info) -> InfoLayout {
        if self.backdrop.is_some() {
            let b = self.info_bar(i);
            return InfoLayout {
                top: b.top,
                title_y: b.title.top,
                msg_y: b.msg.map_or(b.title.bottom, |r| r.top),
                msg_h: b.msg.map_or(0.0, |r| r.bottom - r.top),
                box_r: b.list,
                buttons: b.buttons,
                desktop: b.desktop,
            };
        }
        let msg_h = if i.msg.is_empty() {
            -6.0
        } else {
            measure(&self.dw, &i.msg_draw, &self.fonts.msg, BOX_W).1
        };
        let title_h = 24.0;
        let bh = i.box_h.x.max(0.0);
        let mut h = 44.0 + 12.0 + title_h + 6.0 + msg_h + 20.0 + 32.0;
        if bh > 0.5 {
            h += bh + 16.0;
        }
        let widths: Vec<f32> = i
            .buttons
            .iter()
            .map(|b| self.button_width(&b.label))
            .collect();
        let gap = 12.0;
        let row_w = |ws: &[f32]| ws.iter().sum::<f32>() + gap * (ws.len().saturating_sub(1)) as f32;
        // 直式視窗放不下三個按鈕時，[`upper_button`] 選出的那一個獨自放在上一列
        let upper =
            (self.layout.vertical && widths.len() > 2 && row_w(&widths) > self.layout.w - 64.0)
                .then(|| upper_button(&i.buttons));
        if upper.is_some() {
            h += 32.0 + gap;
        }
        // 視覺重心微微偏上
        let (w_win, h_win) = (self.layout.w, self.layout.h);
        let mut top = ((h_win - h) / 2.0 - 6.0).round();
        // 勾選框在按鈕下方。`h` 的最後一項是按鈕，所以 `top + h` 是按鈕底部。
        // 有清單時版面比較高，間距改小。
        let below = if i.lines.is_empty() { 39.0 } else { 30.0 };
        if i.desktop.is_some() {
            // 勾選框超出下緣時整頁往上移。
            let over = (top + h + below) - (h_win - 28.0);
            if over > 0.0 {
                top -= over.ceil();
            }
        }
        let title_y = top + 44.0 + 12.0;
        let msg_y = title_y + title_h + 6.0;
        let mut y = msg_y + msg_h + 20.0;
        let box_r = if bh > 0.5 {
            let r = rect((w_win - BOX_W) / 2.0, y, (w_win + BOX_W) / 2.0, y + bh);
            y += bh + 16.0;
            Some(r)
        } else {
            None
        };
        let lower: Vec<f32> = widths
            .iter()
            .enumerate()
            .filter(|(n, _)| Some(*n) != upper)
            .map(|(_, w)| *w)
            .collect();
        let upper_y = y;
        if upper.is_some() {
            y += 32.0 + gap;
        }
        let mut x = ((w_win - row_w(&lower)) / 2.0).round();
        let mut buttons = Vec::new();
        for (n, w) in widths.into_iter().enumerate() {
            if Some(n) == upper {
                let l = ((w_win - w) / 2.0).round();
                buttons.push(rect(l, upper_y, l + w, upper_y + 32.0));
            } else {
                buttons.push(rect(x, y, x + w, y + 32.0));
                x += w + gap;
            }
        }
        let desktop = i.desktop.as_ref().map(|_| {
            let total = 16.0 + 8.0 + self.desktop_text_width();
            let l = ((w_win - total) / 2.0).round();
            let cy = (y + 32.0 + below).round();
            rect(l - 6.0, cy - 14.0, l + total + 6.0, cy + 14.0)
        });
        InfoLayout {
            top,
            title_y,
            msg_y,
            msg_h,
            box_r,
            buttons,
            desktop,
        }
    }

    fn desktop_text_width(&self) -> f32 {
        measure(
            &self.dw,
            self.tr(texts::DESKTOP_OPTION),
            &self.fonts.label,
            400.0,
        )
        .0
    }

    /// 中心在 `icon_y` 的圖示下方第一列文字的上緣。
    fn label_y(icon_y: f32) -> f32 {
        icon_y + ICON / 2.0 + 12.0
    }

    /// 文字排成一行的寬度，不超過 `max`。
    fn line_width(&self, s: &str, f: &IDWriteTextFormat, max: f32) -> f32 {
        measure(&self.dw, s, f, 10_000.0).0.min(max)
    }

    /// 路徑寬度上限的一半。
    fn path_half(&self, w: f32, cx: f32) -> f32 {
        if self.layout.vertical {
            (w - 48.0) / 2.0
        } else {
            // 不能貼到視窗右緣
            150.0_f32.min(w - 16.0 - cx)
        }
    }

    /// 路徑和名稱上緣的距離。有版本文字或「變更…」時路徑在它們的下面。
    fn path_offset(&self) -> f32 {
        if self.version_labels().is_some() || self.change_shown() {
            40.0
        } else {
            22.0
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
            // 背景圖和畫布的像素 1:1 對應，不淡出也不縮放
            if self.backdrop.is_some()
                && let Some(b) = &g.background
            {
                let size = b.GetSize();
                rt.DrawBitmap(
                    b,
                    Some(&rect(0.0, 0.0, size.width, size.height)),
                    1.0,
                    D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                    None,
                );
            }
            if self.backdrop.is_some()
                && let Some(stage) = &g.stage
            {
                self.draw_staged(g, &t, stage);
                return;
            }
            let f = self.fade.x.clamp(0.0, 1.0);
            if let Some(prev) = &self.prev {
                let out = (1.0 - f / FADE_OUT_END).max(0.0);
                self.with_layer(g, out, Matrix3x2::identity(), |a| {
                    self.draw_page(g, &t, prev, a)
                });
                let f = ((f - FADE_IN_START) / (1.0 - FADE_IN_START)).clamp(0.0, 1.0);
                // 新的一頁從 98% 長到 100%（減少動態時不縮放）
                let s = if self.reduced { 1.0 } else { 0.98 + 0.02 * f };
                let m = Matrix3x2::scale_around(
                    s,
                    s,
                    Vector2 {
                        X: self.layout.w / 2.0,
                        Y: self.layout.h / 2.0,
                    },
                );
                self.with_layer(g, f, m, |a| self.draw_page(g, &t, &self.page, a));
            } else {
                self.draw_page(g, &t, &self.page, 1.0);
            }
            rt.SetTransform(&Matrix3x2::identity());
            self.draw_close(g, &t);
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

    /// 圖示底下的影子：兩層照圖示形狀模糊的黑影。`lift`＝0 是平常放著的樣子，
    /// 1 是拿在手上；越拿高越往下、越散開、越深，中間連續變化。
    /// 光從正上方來（跟圖示本身的陰影一致），所以只往下偏、不往旁邊偏。
    fn icon_shadow(
        &self,
        g: &Gfx,
        sh: &IconShadows,
        lift: f32,
        (cx, cy): (f32, f32),
        s: f32,
        alpha: f32,
    ) {
        let k = self.shadow_strength();
        let [far, near] = shadow_layers(lift);
        for (sh, (dy, grow, op)) in [(&sh.far, far), (&sh.near, near)] {
            let Some(sh) = sh else { continue };
            let sz = (ICON + sh.pad * 2.0) * s * (1.0 + grow);
            let (x, y) = (cx, cy + dy);
            let r = rect(x - sz / 2.0, y - sz / 2.0, x + sz / 2.0, y + sz / 2.0);
            // SAFETY: 一般 Direct2D 呼叫
            unsafe {
                g.rt.DrawBitmap(
                    &sh.bmp,
                    Some(&r),
                    (op * k * alpha).min(1.0),
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
            }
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
        let Layout {
            w,
            home,
            target,
            dy,
            ..
        } = self.layout;
        // 目的地
        let tb = if install {
            g.folder.as_ref()
        } else if d.absorbed {
            g.trash_full.as_ref()
        } else {
            g.trash.as_ref()
        };
        if install {
            self.icon_shadow(g, &g.folder_shadow, 0.0, target, d.tgt.x * d.spit.x, a);
        }
        self.icon(g, tb, target.0, target.1, d.tgt.x * d.spit.x, a);
        let ly = Self::label_y(target.1);
        let left_y = Self::label_y(home.1);
        let col = |cx: f32, y: f32, h: f32| rect(cx - 80.0, y, cx + 80.0, y + h);
        let tl = if install {
            self.tr(texts::TARGET_INSTALL)
        } else {
            self.tr(texts::TARGET_TRASH)
        };
        let machine_uninstall = self.shows_uninstall_shield();
        if machine_uninstall && let Some(s) = &g.shield {
            let tw = measure(&self.dw, tl, &self.fonts.label, 400.0).0 + 2.0;
            let (sx, tx) = shield_label_x(target.0, tw);
            // SAFETY: 一般 Direct2D 呼叫
            unsafe {
                g.rt.DrawBitmap(
                    s,
                    Some(&rect(sx, ly, sx + 16.0, ly + 16.0)),
                    a,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
            }
            self.text(
                g,
                tl,
                &self.fonts.label,
                rect(tx, ly, tx + tw, ly + 20.0),
                t.text,
                a,
            );
        } else {
            self.text(g, tl, &self.fonts.label, col(target.0, ly, 20.0), t.text, a);
        }
        // 升級、重新安裝、降版、比不出新舊：兩欄名稱下方各寫版本
        let labels = self.version_labels();
        if let Some((left, right)) = &labels {
            self.text(
                g,
                left,
                &self.fonts.sub,
                col(home.0, left_y + 22.0, 16.0),
                t.sub,
                a,
            );
            // 等待權限時，右欄的這一列改放等待的說明
            if !self.waiting {
                self.text(
                    g,
                    right,
                    &self.fonts.sub,
                    col(target.0, ly + 22.0, 16.0),
                    t.sub,
                    a,
                );
            }
        }
        // 路徑平常收起來（畫面保持乾淨），滑到資料夾上或拖曳中才出現。
        // 範圍是整台電腦時，放進資料夾後改顯示正在等待權限，這時不畫路徑。
        let changed = self.origin.is_some();
        let pa = if changed {
            // 更換過位置時路徑一直顯示，圖示放進資料夾和進度條出現時淡出
            self.group_alpha(d, a) * Self::warning_factor(d)
        } else {
            a * d.path.x.clamp(0.0, 1.0)
        };
        if !self.waiting
            && let Some(r) = self.change_rect()
        {
            let ca = self.group_alpha(d, a) * Self::warning_factor(d);
            if ca > 0.002 {
                self.draw_change(g, t, r, &self.fonts.sub, 12.2, ca);
            }
        }
        if self.waiting {
            self.text(
                g,
                self.tr(texts::WAITING_ELEVATION),
                &self.fonts.sub,
                rect(target.0 - 150.0, ly + 22.0, target.0 + 150.0, ly + 38.0),
                t.sub,
                a,
            );
        } else if install && pa > 0.002 {
            // 置中在資料夾下面
            let half = self.path_half(w, target.0);
            let py = ly + self.path_offset();
            let r = rect(target.0 - half, py, target.0 + half, py + 16.0);
            if self.change_shown() {
                let shown = self.fit_path(&self.s.install_path, &self.fonts.sub, half * 2.0);
                self.text(g, &shown, &self.fonts.sub, r, t.sub, pa);
            } else {
                self.text(g, &self.s.install_path, &self.fonts.sub, r, t.sub, pa);
            }
        }
        // 降版警告：進度條往下移之後和它在同一個位置，所以在進度條明顯出現之前就淡出完畢
        if let Some(warning) = self.downgrade_warning() {
            let wa = a * Self::warning_factor(d);
            if wa > 0.002 {
                self.text(
                    g,
                    &warning,
                    &self.fonts.sub,
                    rect(w / 2.0 - 210.0, 340.0 + dy, w / 2.0 + 210.0, 358.0 + dy),
                    t.warning_text,
                    wa,
                );
            }
        }

        self.draw_arrow(g, t, a);

        let ha = self.hint.x.clamp(0.0, 1.0) * self.group_alpha(d, a);
        if install && ha > 0.002 {
            let r = self.hint_rect();
            self.text(g, self.tr(texts::HINT), &self.fonts.sub, r, t.sub, ha);
        }

        // 左欄：殘影、名稱
        self.silhouette(g, t, g.app.as_ref(), home.0, home.1, d.ghost.x * a);
        self.text(
            g,
            n,
            &self.fonts.label,
            col(home.0, left_y, 20.0),
            t.text,
            a,
        );

        // 進度（等待權限時不畫）
        let bv = self.progress_alpha(d, a);
        if bv > 0.002 {
            let y = self.progress_y();
            self.text(
                g,
                self.progress_text(),
                &self.fonts.sub,
                rect(w / 2.0 - 160.0, y, w / 2.0 + 160.0, y + 16.0),
                t.sub,
                bv,
            );
            let ty = y + 22.0;
            let fill = 320.0 * d.bar.x.clamp(0.0, 1.0);
            // SAFETY: 一般 Direct2D 呼叫
            unsafe {
                let rr = |r: f32| D2D1_ROUNDED_RECT {
                    rect: rect(w / 2.0 - 160.0, ty, w / 2.0 - 160.0 + r, ty + 4.0),
                    radiusX: 2.0,
                    radiusY: 2.0,
                };
                g.rt.FillRoundedRectangle(&rr(320.0), g.color(t.track, bv));
                if fill > 0.5 {
                    g.rt.FillRoundedRectangle(&rr(fill.max(4.0)), g.color(t.progress, bv));
                }
            }
            if self.cancel_shown(d) {
                self.draw_cancel(g, t, self.cancel_rect(), &self.fonts.sub, 12.2, bv);
            }
        }

        // 範圍的勾選框和被拒絕的說明。解除安裝畫面只有說明。
        if install {
            self.draw_scope(g, t, d, a);
        } else if self.denied {
            self.draw_denied(g, t, 340.0 + dy, self.group_alpha(d, a));
        }

        // 倒數期間的「復原」（倒數完淡出）
        let ua = d.undo.x.clamp(0.0, 1.0) * a;
        if ua > 0.002 {
            let live = self.undo_ready();
            let hot = live && self.hover == Hit::Button(0);
            let style = BtnStyle {
                primary: false,
                hot,
                down: hot && self.pressed == Some(Hit::Button(0)),
                focused: live && self.focus == Some(Stop::Undo),
                danger: false,
            };
            self.draw_button(g, t, self.tr(texts::UNDO), &self.undo_rect(), style, ua);
        }

        // 拖著的圖示畫在最上面
        let ia = d.icon_alpha(&self.layout) * a;
        if ia > 0.002 {
            let (px, py) = d.pos(&self.layout);
            self.icon_shadow(g, &g.app_shadow, d.lift.x, (px, py), d.scale.x, ia);
            self.icon(g, g.app.as_ref(), px, py, d.scale.x, ia);
        }
        self.draw_icon_focus(g, t);
    }

    /// 解除安裝畫面的 App 圖示焦點框。要在圖示畫完之後呼叫。
    fn draw_icon_focus(&self, g: &Gfx, t: &Theme) {
        if self.focus != Some(Stop::AppIcon)
            || self.prev.is_some()
            || !self.focus_stops().contains(&Stop::AppIcon)
        {
            return;
        }
        let (x, y) = self.layout.home;
        let around = |grow: f32| {
            let half = ICON / 2.0 + grow;
            rect(x - half, y - half, x + half, y + half)
        };
        let ring = around(ICON_RING_GROW);
        if self.backdrop.is_none() {
            let brush = g.color(t.accent, 0.6);
            self.stroke_smooth(g, ring, ICON_RING_RADIUS, brush, ICON_RING_W);
            return;
        }
        let brush = g.color(t.accent, 1.0);
        self.stroke_smooth(g, ring, ICON_RING_RADIUS, brush, ICON_RING_W);
        // 背景圖可能和強調色相近，所以在外側緊鄰處再加一條白線
        let outward = (ICON_RING_W + ICON_RING_EDGE_W) / 2.0;
        let white = D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 1.0,
        };
        self.stroke_smooth(
            g,
            around(ICON_RING_GROW + outward),
            ICON_RING_RADIUS + outward,
            g.color(white, 0.9),
            ICON_RING_EDGE_W,
        );
    }

    /// 圖示之間的箭頭。內建的箭頭左右排列時朝右，上下排列時朝下。
    fn draw_arrow(&self, g: &Gfx, t: &Theme, a: f32) {
        let (ax, ay) = self.layout.arrow;
        match (self.arrow, &g.arrow) {
            (ArrowKind::Hidden, _) => {}
            (ArrowKind::Image, Some((bmp, (w, h)))) => {
                // 對齊像素才不會糊
                let k = self.dpi / 96.0;
                let l = ((ax - w / 2.0) * k).round() / k;
                let top = ((ay - h / 2.0) * k).round() / k;
                // SAFETY: 一般 Direct2D 呼叫
                unsafe {
                    g.rt.DrawBitmap(
                        bmp,
                        Some(&rect(l, top, l + w, top + h)),
                        a,
                        D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                        None,
                    );
                }
            }
            _ => self.arrow_lines(g, g.color(t.tertiary, a), 2.0),
        }
    }

    fn arrow_lines(&self, g: &Gfx, b: &ID2D1SolidColorBrush, width: f32) {
        self.lines(g, &self.arrow_segments(), b, width);
    }

    fn lines(&self, g: &Gfx, lines: &[[(f32, f32); 2]], b: &ID2D1SolidColorBrush, width: f32) {
        let p = |(x, y): (f32, f32)| Vector2 { X: x, Y: y };
        for &[from, to] in lines {
            // SAFETY: 一般 Direct2D 呼叫
            unsafe { g.rt.DrawLine(p(from), p(to), b, width, &g.round) };
        }
    }

    /// 拖曳頁下方的「供此電腦的所有使用者使用」選項，以及被拒絕時的說明。
    fn draw_scope(&self, g: &Gfx, t: &Theme, d: &Drag, a: f32) {
        let Some(sc) = &self.s.scope else {
            return;
        };
        // 圖示放進資料夾後，選項跟著淡出
        let base = self.group_alpha(d, a);
        let opt_y = self.layout.opt_y;
        if base < 0.002 {
            return;
        }
        let dim = if sc.enabled { 1.0 } else { 0.45 };
        let a = base * dim;
        let l = self.scope_rect().left + 6.0;
        self.draw_check(g, t, l, opt_y, sc.machine, a);
        if self.focus == Some(Stop::Scope) && self.scope_ready() {
            let ring = D2D1_ROUNDED_RECT {
                rect: rect(l - 3.0, opt_y - 11.0, l + 19.0, opt_y + 11.0),
                radiusX: 7.0,
                radiusY: 7.0,
            };
            // SAFETY: 一般 Direct2D 呼叫
            unsafe {
                g.rt.DrawRoundedRectangle(&ring, g.color(t.accent, a * 0.6), 2.0, None);
            }
        }
        if let Some(s) = &g.shield {
            // SAFETY: 一般 Direct2D 呼叫
            unsafe {
                g.rt.DrawBitmap(
                    s,
                    Some(&rect(l + 24.0, opt_y - 8.0, l + 40.0, opt_y + 8.0)),
                    a,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
            }
        }
        let tw = measure(
            &self.dw,
            self.tr(texts::SCOPE_OPTION),
            &self.fonts.label,
            400.0,
        )
        .0 + 2.0;
        self.text(
            g,
            self.tr(texts::SCOPE_OPTION),
            &self.fonts.label,
            rect(l + 46.0, opt_y - 8.0, l + 46.0 + tw, opt_y + 12.0),
            t.text,
            a,
        );
        if self.denied {
            self.draw_denied(g, t, opt_y + 17.0, a);
        }
    }

    /// 畫 16×16 的勾選框：方塊的左緣是 `left`，垂直中心是 `y`。包含滑鼠移入和按住的顏色。
    fn draw_check(&self, g: &Gfx, t: &Theme, left: f32, y: f32, on: bool, a: f32) {
        let h = self.scope_hot.x.clamp(0.0, 1.0);
        let p = self.scope_down.x.clamp(0.0, 1.0);
        let rr = D2D1_ROUNDED_RECT {
            rect: rect(left, y - 8.0, left + 16.0, y + 8.0),
            radiusX: 4.0,
            radiusY: 4.0,
        };
        // 資訊區裡的方塊使用 Apple 範本的曲線
        let staged = self.backdrop.is_some();
        // SAFETY: 一般 Direct2D 呼叫
        unsafe {
            if on {
                // 深色模式的 accent 和 accent_hover 兩種藍色太接近，滑鼠移上去時看不出變化。
                // 因此深色模式改成往白色混合，讓滑鼠移上去時變亮，按住時再變暗。
                let hot_fill = if self.is_dark() {
                    mix(t.accent, rgba(0xffffff, 1.0), 0.20 * h)
                } else {
                    mix(t.accent, t.accent_hover, h)
                };
                let fill = mix(hot_fill, rgba(0x000000, 1.0), 0.18 * p);
                if staged {
                    self.fill_smooth(g, rr.rect, 3.6, g.color(fill, a));
                } else {
                    g.rt.FillRoundedRectangle(&rr, g.color(fill, a));
                }
                let w = g.color(rgba(0xffffff, 1.0), a);
                let pt = |dx: f32, dy: f32| Vector2 {
                    X: left + dx,
                    Y: y + dy,
                };
                g.rt.DrawLine(pt(4.0, 0.5), pt(7.0, 3.5), w, 2.0, &g.round);
                g.rt.DrawLine(pt(7.0, 3.5), pt(12.0, -3.5), w, 2.0, &g.round);
            } else {
                let fill = mix(t.box_bg, t.accent, 0.10 * h + 0.10 * p);
                if staged {
                    self.fill_smooth(g, rr.rect, 3.6, g.color(fill, a));
                } else {
                    g.rt.FillRoundedRectangle(&rr, g.color(fill, a));
                }
                let inset = D2D1_ROUNDED_RECT {
                    rect: rect(left + 0.5, y - 7.5, left + 15.5, y + 7.5),
                    radiusX: 3.5,
                    radiusY: 3.5,
                };
                let border = mix(t.tertiary, t.accent, h);
                if staged {
                    self.stroke_smooth(g, inset.rect, 3.4, g.color(border, a), 1.2);
                } else {
                    g.rt.DrawRoundedRectangle(&inset, g.color(border, a), 1.2, None);
                }
            }
        }
    }

    /// 沒有取得系統管理員權限的說明，置中畫在 `top` 開始的一列。
    fn draw_denied(&self, g: &Gfx, t: &Theme, top: f32, a: f32) {
        self.text(
            g,
            self.tr(texts::DENIED),
            &self.fonts.sub,
            rect(0.0, top, self.layout.w, top + 16.0),
            t.danger_text,
            a,
        );
    }

    fn draw_info(&self, g: &Gfx, t: &Theme, i: &Info, a: f32) {
        let l = self.info_layout(i);
        let w_win = self.layout.w;
        let (cx, cy) = (w_win / 2.0, l.top + 22.0);
        let color = match i.glyph {
            Glyph::Check => t.success,
            Glyph::Cross => t.danger,
            Glyph::Stopped => t.neutral,
            Glyph::Bang => t.warning,
            Glyph::Info => t.accent,
        };
        let ps = i.pop.x.max(0.0);
        let mut old = Matrix3x2::identity();
        // SAFETY: 一般 Direct2D 呼叫；符號畫完把轉換改回來
        unsafe {
            g.rt.GetTransform(&mut old);
            g.rt.SetTransform(&(Matrix3x2::scale_around(ps, ps, Vector2 { X: cx, Y: cy }) * old));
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
                Glyph::Cross | Glyph::Stopped => {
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
            g.rt.SetTransform(&old);
        }
        self.text(
            g,
            &i.title,
            &self.fonts.title,
            rect(40.0, l.title_y, w_win - 40.0, l.title_y + 24.0),
            t.text,
            a,
        );
        self.text(
            g,
            &i.msg_draw,
            &self.fonts.msg,
            rect(
                (w_win - i.msg_w) / 2.0,
                l.msg_y,
                (w_win + i.msg_w) / 2.0,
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
                // 捲動邊緣：還有內容的那一側淡出，不要把字硬切一半
                let max = i.max_scroll();
                if i.scroll.x > 0.5 {
                    self.edge_fade(
                        g,
                        t.box_bg,
                        a,
                        r.left + 12.0,
                        r.right - 12.0,
                        r.top + 1.0,
                        r.top + 1.0 + BOX_PAD + 8.0,
                    );
                }
                if i.scroll.x < max - 0.5 {
                    self.edge_fade(
                        g,
                        t.box_bg,
                        a,
                        r.left + 12.0,
                        r.right - 12.0,
                        r.bottom - 1.0,
                        r.bottom - 1.0 - BOX_PAD - 8.0,
                    );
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
            let disabled = i.disabled(n);
            let hot = !disabled && self.prev.is_none() && self.hover == Hit::Button(n);
            let style = BtnStyle {
                primary: b.primary,
                hot,
                down: hot && self.pressed == Some(Hit::Button(n)),
                focused: self.focus == Some(Stop::Button(n)),
                danger: b.danger,
            };
            let a = if disabled { a * 0.4 } else { a };
            self.draw_button(g, t, &b.label, r, style, a);
        }
        if let (Some(d), Some(r)) = (&i.desktop, &l.desktop) {
            let a = a * if d.usable { 1.0 } else { 0.45 };
            let (left, cy) = (r.left + 6.0, r.top + 14.0);
            self.draw_check(g, t, left, cy, d.on, a);
            if self.focus == Some(Stop::Desktop) {
                let ring = D2D1_ROUNDED_RECT {
                    rect: rect(left - 3.0, cy - 11.0, left + 19.0, cy + 11.0),
                    radiusX: 7.0,
                    radiusY: 7.0,
                };
                // SAFETY: 一般 Direct2D 呼叫
                unsafe {
                    g.rt.DrawRoundedRectangle(&ring, g.color(t.accent, a * 0.6), 2.0, None);
                }
            }
            let tw = self.desktop_text_width() + 2.0;
            self.text(
                g,
                self.tr(texts::DESKTOP_OPTION),
                &self.fonts.label,
                rect(left + 24.0, cy - 8.0, left + 24.0 + tw, cy + 12.0),
                t.text,
                a,
            );
        }
    }

    /// 一顆按鈕（結果頁和倒數時的「復原」共用）。
    fn draw_button(&self, g: &Gfx, t: &Theme, label: &str, r: &D2D_RECT_F, st: BtnStyle, a: f32) {
        let fill = match (st.primary, st.hot) {
            (true, false) => t.accent,
            (true, true) => t.accent_hover,
            (false, false) => t.btn2,
            (false, true) => t.btn2_hover,
        };
        let fg = if st.primary {
            rgba(0xffffff, 1.0)
        } else if st.danger {
            t.danger_button
        } else {
            t.text
        };
        // 按下去的當下就縮一點（回饋在按下時，不是放開時）
        let s = if st.down { 0.97 } else { 1.0 };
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
            // 鍵盤焦點：按鈕外面一圈強調色，跟 Windows／macOS 的焦點框一樣
            if st.focused {
                let ring = D2D1_ROUNDED_RECT {
                    rect: rect(r.left - 3.0, r.top - 3.0, r.right + 3.0, r.bottom + 3.0),
                    radiusX: 19.0,
                    radiusY: 19.0,
                };
                g.rt.DrawRoundedRectangle(&ring, g.color(t.accent, a * 0.6), 2.0, None);
            }
            // 上下位置由按鈕格式固定的基線決定（`Fonts::new`）
            self.text(g, label, &self.fonts.button, *r, fg, a);
            g.rt.SetTransform(&old);
        }
    }

    /// 從 y0（實色）到 y1（透明）的漸層，蓋在清單邊緣。
    #[allow(clippy::too_many_arguments)] // 只在清單捲動邊緣用兩次，拆成結構反而難讀
    fn edge_fade(&self, g: &Gfx, c: D2D1_COLOR_F, a: f32, l: f32, r: f32, y0: f32, y1: f32) {
        let stop = |position: f32, alpha: f32| D2D1_GRADIENT_STOP {
            position,
            color: D2D1_COLOR_F {
                a: c.a * alpha * a,
                ..c
            },
        };
        // SAFETY: 一般 Direct2D 呼叫
        unsafe {
            let Ok(stops) = g.rt.CreateGradientStopCollection(
                &[stop(0.0, 1.0), stop(1.0, 0.0)],
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            ) else {
                return;
            };
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: Vector2 { X: 0.0, Y: y0 },
                endPoint: Vector2 { X: 0.0, Y: y1 },
            };
            if let Ok(b) = g.rt.CreateLinearGradientBrush(&props, None, &stops) {
                g.rt.FillRectangle(&rect(l, y0.min(y1), r, y0.max(y1)), &b);
            }
        }
    }

    fn draw_close(&self, g: &Gfx, t: &Theme) {
        let disabled = self.close_disabled();
        let hot = self.hover == Hit::Close && !disabled;
        // 解除安裝進行中不能關，把關閉鈕調暗
        let dim = if disabled { 0.35 } else { 1.0 };
        let close = self.layout.close;
        // SAFETY: 一般 Direct2D 呼叫
        unsafe {
            if hot {
                g.rt.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 {
                            X: close.0,
                            Y: close.1,
                        },
                        radiusX: 12.0,
                        radiusY: 12.0,
                    },
                    g.color(t.hover, 1.0),
                );
            }
            let b = g.color(if hot { t.text } else { t.tertiary }, dim);
            let p = |x: f32, y: f32| Vector2 {
                X: close.0 + x,
                Y: close.1 + y,
            };
            g.rt.DrawLine(p(-4.5, -4.5), p(4.5, 4.5), b, 1.5, &g.round);
            g.rt.DrawLine(p(-4.5, 4.5), p(4.5, -4.5), b, 1.5, &g.round);
        }
    }

    // ---------- 背景圖畫面（任務單 192） ----------

    /// 深色背景上黑影看不太出來，加深一點。有背景圖時看圖片，沒有時看系統。
    /// App 圖示和資料夾使用同一個值。
    fn shadow_strength(&self) -> f32 {
        if self.backdrop.unwrap_or(self.dark) {
            1.6
        } else {
            1.0
        }
    }

    fn progress_max_w(&self) -> f32 {
        let avail = self.layout.w - bar::PAD * 2.0;
        let max = (avail * 0.6).floor();
        if self.mode != Mode::Uninstall {
            // 安裝中同一列還有進度條和「取消」，進度條至少要有 [`UNDO_BAR_MIN_W`]
            let cancel = self.cancel_width(&self.fonts.bar_path);
            return max.min(avail - cancel - UNDO_BAR_MIN_W - PROGRESS_GAP * 2.0);
        }
        // 解除安裝可以復原時，同一列還有進度條和「復原」，進度條至少要有 [`UNDO_BAR_MIN_W`]
        let button = self.button_width(self.tr(texts::UNDO));
        max.min(avail - button - UNDO_BAR_MIN_W - PROGRESS_GAP * 2.0)
    }

    /// 解除安裝進度條的右端。「復原」淡出時，右端跟著移到資訊區右邊的留白處。
    fn uninstall_bar_end(&self, undo: f32) -> f32 {
        let button = self.button_width(self.tr(texts::UNDO));
        self.layout.w - bar::PAD - (button + PROGRESS_GAP) * undo.clamp(0.0, 1.0)
    }

    /// 拖曳頁目的地的名稱。
    fn target_label(&self) -> &'static str {
        match self.mode {
            Mode::Install => self.tr(texts::TARGET_INSTALL),
            Mode::Uninstall => self.tr(texts::TARGET_TRASH),
        }
    }

    /// 有背景圖時目的地名稱的筆畫中心。資源回收筒圖片的下緣沒有資料夾那麼多空白，所以直式
    /// 視窗不把名稱往上移，和圖示的距離與左右排列相同。名稱前面有盾牌時，盾牌和名稱合起來對目的地置中，
    /// 所以名稱的中心往右移盾牌寬度和間距的一半。
    fn target_name_center(&self) -> (f32, f32) {
        let (x, mut y) = self.layout.name_center(true);
        if self.mode == Mode::Uninstall {
            y = self.layout.target.1 + NAME_BELOW;
        }
        let shift = if self.shows_uninstall_shield() {
            (SHIELD_SIZE + SHIELD_GAP) / 2.0
        } else {
            0.0
        };
        (x + shift, y)
    }

    /// 有背景圖時盾牌的範圍。不顯示盾牌時是 `None`。
    fn staged_shield_rect(&self) -> Option<D2D_RECT_F> {
        if !self.shows_uninstall_shield() {
            return None;
        }
        let (cx, cy) = self.target_name_center();
        let left = cx - self.name_width(1) / 2.0 - SHIELD_GAP - SHIELD_SIZE;
        let half = SHIELD_SIZE / 2.0;
        Some(rect(left, cy - half, left + SHIELD_SIZE, cy + half))
    }

    /// 量好資訊區裡不會改變的文字。
    fn measure_bar(&self) -> Measured {
        let width = |s: &str, f: &IDWriteTextFormat| measure(&self.dw, s, f, 100_000.0).0.ceil();
        let avail = self.layout.w - bar::PAD * 2.0;
        let version = self.s.new_version.as_str();
        let note = match &self.s.kind {
            InstallKind::Fresh => None,
            InstallKind::Upgrade { from } => Some((
                self.trf(texts::BAR_UPGRADE, &[("from", from), ("v", version)]),
                false,
            )),
            InstallKind::Reinstall { .. } => {
                Some((self.trf(texts::BAR_REINSTALL, &[("v", version)]), false))
            }
            InstallKind::Unordered { from } => Some((
                self.trf(texts::BAR_UNORDERED, &[("v", version), ("from", from)]),
                false,
            )),
            InstallKind::Downgrade { .. } => self.downgrade_warning().map(|s| (s, true)),
        };
        let note = note.map(|(text, icon)| {
            let w = avail - if icon { bar::NOTE_ICON } else { 0.0 };
            let h = measure(&self.dw, &text, &self.fonts.bar_wrap, w).1;
            let lines = (h / bar::LINE).round().max(1.0) as u32;
            let mut full = width(&text, &self.fonts.bar_wrap);
            if icon {
                full += bar::NOTE_ICON;
            }
            let note = Note {
                lines,
                icon,
                width: full,
            };
            (text, note)
        });
        let path_w = self.bar_path_w();
        let change_w = width(self.tr(texts::CHANGE), &self.fonts.bar_path);
        // 解除安裝畫面的 `scope` 只用來決定要不要等待權限，沒有勾選框
        let scope_w = self
            .s
            .scope
            .as_ref()
            .filter(|_| self.mode == Mode::Install)
            .map(|_| 46.0 + width(self.tr(texts::SCOPE_OPTION), &self.fonts.label));
        let mut progress_w = width(&self.fitted_progress(), &self.fonts.bar);
        // 解除安裝不能取消，沒有取消中的文字
        if self.mode == Mode::Install {
            progress_w = progress_w.max(width(self.tr(texts::PROGRESS_CANCEL), &self.fonts.bar));
        }
        let progress_w = progress_w.min(self.progress_max_w());
        let name_w = [self.s.name.as_str(), self.target_label()]
            .map(|s| self.line_width(s, &self.fonts.name, NAME_MAX_W));
        Measured {
            note,
            path_w,
            change_w,
            scope_w,
            denied_w: width(self.tr(texts::DENIED), &self.fonts.bar),
            name_w,
            progress_w,
            cancel_w: self.cancel_width(&self.fonts.bar_path),
            hint_w: if self.mode == Mode::Install {
                width(self.tr(texts::HINT), &self.fonts.bar_path)
            } else {
                0.0
            },
        }
    }

    fn drag_bar_with(&self, denied: bool, hint: bool) -> DragBar {
        let m = self.measured.as_ref();
        bar::drag_bar(DragInput {
            w: self.layout.w,
            h: self.layout.h,
            denied,
            denied_w: m.map_or(0.0, |m| m.denied_w),
            note: m.and_then(|m| m.note.as_ref()).map(|n| n.1),
            path_w: m.map_or(0.0, |m| m.path_w),
            change_w: m
                .filter(|_| self.change_shown())
                .map_or(0.0, |m| m.change_w),
            scope_w: m.and_then(|m| m.scope_w),
            hint,
            hint_w: m.map_or(0.0, |m| m.hint_w),
        })
    }

    /// 目前的拖曳頁版面。說明出現或消失的途中，位置在兩個版面之間內插。
    fn drag_bar(&self) -> DragBar {
        let x = self.hint.x.clamp(0.0, 1.0);
        if x <= 0.0 || x >= 1.0 {
            return self.drag_bar_with(self.denied, x >= 1.0);
        }
        let from = self.drag_bar_with(self.denied, false);
        let to = self.drag_bar_with(self.denied, true);
        let lerp = |a: f32, b: f32| a + (b - a) * x;
        let between = |a: Option<D2D_RECT_F>, b: Option<D2D_RECT_F>| {
            a.zip(b).map(|(a, b)| {
                rect(
                    lerp(a.left, b.left),
                    lerp(a.top, b.top),
                    lerp(a.right, b.right),
                    lerp(a.bottom, b.bottom),
                )
            })
        };
        let path = between(from.path, to.path);
        // 說明跟著路徑移動
        let hint = to.hint.zip(to.path).zip(path).map(|((h, end), now)| {
            let dy = now.top - end.top;
            rect(h.left, h.top + dy, h.right, h.bottom + dy)
        });
        DragBar {
            top: lerp(from.top, to.top),
            height: lerp(from.height, to.height),
            denied: between(from.denied, to.denied),
            note: between(from.note, to.note),
            path,
            hint,
            scope: between(from.scope, to.scope),
        }
    }

    fn info_bar(&self, i: &Info) -> InfoBar {
        let width = |s: &str, f: &IDWriteTextFormat| measure(&self.dw, s, f, 100_000.0).0.ceil();
        let msg_h = if i.msg.is_empty() {
            0.0
        } else {
            let w = self.layout.w - bar::PAD * 2.0;
            measure(&self.dw, &i.msg, &self.fonts.bar_wrap, w).1.ceil()
        };
        bar::info_bar(&InfoInput {
            w: self.layout.w,
            h: self.layout.h,
            title_w: width(&i.title, &self.fonts.bar_title),
            msg_h,
            msg_w: if i.msg.contains('\n') {
                f32::INFINITY
            } else {
                width(&i.msg, &self.fonts.bar_wrap)
            },
            lines: i.lines.len(),
            buttons: i
                .buttons
                .iter()
                .map(|b| self.button_width(&b.label))
                .collect(),
            upper: upper_button(&i.buttons),
            desktop_w: i
                .desktop
                .as_ref()
                .map(|_| 24.0 + self.desktop_text_width().ceil()),
        })
    }

    fn bar_max_scroll(&self, i: &Info) -> f32 {
        let shown = self.info_bar(i).list.map_or(0.0, |r| r.bottom - r.top);
        (i.lines.len() as f32 * bar::LINE + bar::LIST_PAD_Y * 2.0 - shown).max(0.0)
    }

    fn max_scroll_of(&self, i: &Info) -> f32 {
        if self.backdrop.is_some() {
            self.bar_max_scroll(i)
        } else {
            i.max_scroll()
        }
    }

    fn bar_height_of(&self, page: &Page) -> f32 {
        match page {
            Page::Drag(_) => {
                self.drag_bar_with(self.denied, self.hint.target > 0.0)
                    .height
            }
            Page::Info(i) => self.info_bar(i).height,
        }
    }

    /// 頁面或內容改變之後，讓資訊區移到新的高度。系統要求減少動態時直接換成新的高度。
    fn retarget_bar(&mut self) {
        if self.backdrop.is_none() {
            return;
        }
        self.bar.target = self.bar_height_of(&self.page);
        if self.reduced {
            self.bar.settle();
        }
    }

    fn settle_bar(&mut self) {
        self.retarget_bar();
        self.bar.settle();
    }

    /// 量好的名稱寬度。0 是 App 名稱，1 是目的地名稱。
    fn name_width(&self, index: usize) -> f32 {
        self.measured.as_ref().map_or(0.0, |m| m.name_w[index])
    }

    /// 決定圖片區怎麼畫需要的資料。沒有背景圖時是 `None`。
    pub(super) fn stage_sample(&self) -> Option<StageSample> {
        let dark = self.backdrop?;
        let l = self.layout;
        let name = |text: &str, center: (f32, f32)| StageName {
            text: text.to_string(),
            rect: name_rect(center),
            center,
        };
        Some(StageSample {
            font: self.fonts.name.clone(),
            names: [
                name(&self.s.name, l.name_center(false)),
                name(self.target_label(), self.target_name_center()),
            ],
            arrow: (self.arrow == ArrowKind::Builtin).then(|| StageMark {
                center: l.arrow,
                lines: self.arrow_segments().to_vec(),
                width: ARROW_W,
            }),
            close: StageMark {
                center: l.close,
                lines: self.close_segments().to_vec(),
                width: CLOSE_W,
            },
            trash: self.mode == Mode::Uninstall,
            dark_image: dark,
        })
    }

    /// 內建箭頭的三條線段。
    fn arrow_segments(&self) -> [[(f32, f32); 2]; 3] {
        let (ax, ay) = self.layout.arrow;
        let vertical = self.layout.vertical;
        // `along` 沿著箭頭的方向，`side` 和它垂直
        let p = |along: f32, side: f32| {
            let (x, y) = if vertical {
                (side, along)
            } else {
                (along, side)
            };
            (ax + x, ay + y)
        };
        [
            [p(-9.0, 0.0), p(9.0, 0.0)],
            [p(1.5, -7.5), p(9.0, 0.0)],
            [p(1.5, 7.5), p(9.0, 0.0)],
        ]
    }

    /// 圖片區關閉按鈕的兩條線段。
    fn close_segments(&self) -> [[(f32, f32); 2]; 2] {
        let (x, y) = self.layout.close;
        let p = |dx: f32, dy: f32| (x + dx, y + dy);
        [[p(-4.5, -4.5), p(4.5, 4.5)], [p(-4.5, 4.5), p(4.5, -4.5)]]
    }

    fn fill_smooth(&self, g: &Gfx, r: D2D_RECT_F, radius: f32, brush: &ID2D1SolidColorBrush) {
        if let Ok(shape) = smooth_rect(&g.d2d, r, radius) {
            // SAFETY: 一般 Direct2D 呼叫
            unsafe { g.rt.FillGeometry(&shape, brush, None) };
        }
    }

    fn stroke_smooth(
        &self,
        g: &Gfx,
        r: D2D_RECT_F,
        radius: f32,
        brush: &ID2D1SolidColorBrush,
        width: f32,
    ) {
        if let Ok(shape) = smooth_rect(&g.d2d, r, radius) {
            // SAFETY: 一般 Direct2D 呼叫
            unsafe { g.rt.DrawGeometry(&shape, brush, width, None) };
        }
    }

    fn fill_rect(&self, g: &Gfx, r: D2D_RECT_F, c: D2D1_COLOR_F, a: f32) {
        // SAFETY: 一般 Direct2D 呼叫
        unsafe { g.rt.FillRectangle(&r, g.color(c, a)) };
    }

    /// 整個畫面：圖片區、資訊區、拖著的圖示、關閉按鈕。換頁時只有內容淡入淡出，
    /// 資訊區的底色一直不透明。
    fn draw_staged(&self, g: &Gfx, t: &Theme, stage: &StageStyle) {
        let f = self.fade.x.clamp(0.0, 1.0);
        let out = (1.0 - f / FADE_OUT_END).max(0.0);
        let into = ((f - FADE_IN_START) / (1.0 - FADE_IN_START)).clamp(0.0, 1.0);
        let stage_out = self.stage_out(f);
        let pages = |out: f32, draw: &dyn Fn(&Page, f32)| match &self.prev {
            Some(prev) => {
                self.with_layer(g, out, Matrix3x2::identity(), |a| draw(prev, a));
                self.with_layer(g, into, Matrix3x2::identity(), |a| draw(&self.page, a));
            }
            None => draw(&self.page, 1.0),
        };
        let home = self.home_stage();
        let done = |p: &Page| self.uninstall_done(p);
        match &home {
            Some(h) => self.draw_home(g, t, stage, h),
            // 兩頁都是解除安裝的完成頁時，圖片區只有背景圖，不需要建立圖層
            None if done(&self.page) && self.prev.as_ref().is_some_and(done) => {}
            None => pages(stage_out, &|p, a| self.draw_stage_page(g, t, stage, p, a)),
        }

        let k = self.dpi / 96.0;
        let Layout { w, h, .. } = self.layout;
        let top = ((h - self.bar.x) * k).round() / k;
        let line = 1.0 / k;
        self.fill_rect(g, rect(0.0, top, w, h), t.bg, 1.0);
        let edge = divider(self.dark, 0.12, 0.10);
        self.fill_rect(g, rect(0.0, top, w, top + line), edge, 1.0);
        // SAFETY: PushAxisAlignedClip/Pop 成對
        unsafe {
            g.rt.PushAxisAlignedClip(&rect(0.0, top + line, w, h), D2D1_ANTIALIAS_MODE_ALIASED);
        }
        pages(out, &|p, a| self.draw_bar_page(g, t, p, a));
        // SAFETY: 和上面的 Push 成對
        unsafe { g.rt.PopAxisAlignedClip() };

        // 拖著的圖示畫在資訊區的上面
        match (home, &self.page, &self.prev) {
            (Some(h), _, _) => {
                if let Some((d, a)) = h.dragged {
                    self.draw_dragged(g, d, a);
                }
            }
            (None, Page::Drag(d), prev) => {
                self.draw_dragged(g, d, if prev.is_some() { into } else { 1.0 });
            }
            (None, Page::Info(_), Some(Page::Drag(d))) => self.draw_dragged(g, d, stage_out),
            _ => {}
        }
        self.draw_icon_focus(g, t);
        self.draw_staged_close(g, t, stage);
    }

    /// 換頁進度是 `f`（0 到 1）時，舊頁的圖片區和拖曳中圖示的不透明度。換到解除安裝的
    /// 完成頁時淡出整個換頁的時間，讓使用者看得出資源回收筒是淡出的。其他情況和資訊區一樣，
    /// 進度到 `FADE_OUT_END` 就消失。
    fn stage_out(&self, f: f32) -> f32 {
        if self.uninstall_done(&self.page) {
            1.0 - f
        } else {
            (1.0 - f / FADE_OUT_END).max(0.0)
        }
    }

    fn draw_dragged(&self, g: &Gfx, d: &Drag, a: f32) {
        let ia = d.icon_alpha(&self.layout) * a;
        if ia > 0.002 {
            let (px, py) = d.pos(&self.layout);
            self.icon_shadow(g, &g.app_shadow, d.lift.x, (px, py), d.scale.x, ia);
            self.icon(g, g.app.as_ref(), px, py, d.scale.x, ia);
        }
    }

    fn draw_halo(&self, g: &Gfx, halo: Option<&Halo>, center: (f32, f32), look: Look, a: f32) {
        let (Some(halo), Look::Halo(alpha)) = (halo, look) else {
            return;
        };
        if alpha <= 0.0 {
            return;
        }
        // SAFETY: 一般 Direct2D 呼叫
        unsafe {
            g.rt.DrawBitmap(
                &halo.bmp,
                Some(&halo.rect(center)),
                (alpha * a).min(1.0),
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
        }
    }

    /// 名稱的實色底色，左右各比內容寬 8。`lead` 是名稱前面的圖示的左緣。
    fn name_plate((cx, cy): (f32, f32), width: f32, lead: Option<f32>) -> D2D_RECT_F {
        let half = width / 2.0 + PLATE_PAD;
        let left = lead.map_or(cx - half, |l| l - PLATE_PAD);
        rect(left, cy - 11.0, cx + half, cy + 11.0)
    }

    /// 圖片上的名稱。`center` 是筆畫中心，`lead` 是名稱前面的圖示的左緣。
    fn draw_name(
        &self,
        g: &Gfx,
        (t, stage): (&Theme, &StageStyle),
        (s, width): (&str, f32),
        (center, look, lead): ((f32, f32), Look, Option<f32>),
        a: f32,
    ) {
        let color = match look {
            Look::Halo(_) => stage.text,
            Look::Solid => {
                let plate = Self::name_plate(center, width, lead);
                self.fill_smooth(g, plate, 5.0, g.color(t.bg, a));
                t.text
            }
        };
        self.text(g, s, &self.fonts.name, name_rect(center), color, a);
    }

    /// 這個頁面的圖片區是否使用拖曳頁的位置。拖曳頁本身，以及沒有安裝或還沒有安裝的結果頁
    /// 都使用。資訊區太高、會蓋到名稱的結果頁不使用。
    fn at_home(&self, p: &Page) -> bool {
        match p {
            Page::Drag(_) => true,
            Page::Info(i) => {
                let lowest = self.target_name_center().1;
                i.glyph != Glyph::Check && self.info_bar(i).top >= lowest + 16.0
            }
        }
    }

    /// App 圖示停在原位時的不透明度。圖示不在原位時是 `None`。
    fn resting_icon(&self, p: &Page) -> Option<f32> {
        match p {
            Page::Info(_) => Some(1.0),
            Page::Drag(d) => {
                let a = d.icon_alpha(&self.layout);
                let near = d.x.x.abs() < 0.5
                    && d.y.x.abs() < 0.5
                    && (d.scale.x - 1.0).abs() < 0.01
                    && d.lift.x.abs() < 0.01;
                (near || a <= 0.002).then_some(a)
            }
        }
    }

    /// 目前的頁面和換出的頁面都使用拖曳頁的位置時，圖片區要怎麼畫。這時資料夾、箭頭和
    /// 名稱直接畫在原位，只有淡影和 App 圖示交叉淡化，不經過換頁的淡出和淡入。
    fn home_stage(&self) -> Option<HomeStage<'_>> {
        if !self.at_home(&self.page) || self.prev.as_ref().is_some_and(|p| !self.at_home(p)) {
            return None;
        }
        let ghost = |p: &Page| match p {
            Page::Drag(d) => d.ghost.x,
            Page::Info(_) => 0.0,
        };
        let scale = |p: &Page| match p {
            Page::Drag(d) => d.tgt.x * d.spit.x,
            Page::Info(_) => 1.0,
        };
        let full = |p: &Page| match p {
            Page::Drag(d) => f32::from(u8::from(d.absorbed)),
            Page::Info(_) => 0.0,
        };
        let Some(prev) = &self.prev else {
            let dragged = match &self.page {
                Page::Drag(d) => Some((d, 1.0)),
                Page::Info(_) => None,
            };
            return Some(HomeStage {
                ghost: ghost(&self.page),
                scale: scale(&self.page),
                full: full(&self.page),
                icon: if dragged.is_some() { 0.0 } else { 1.0 },
                dragged,
            });
        };
        let f = self.fade.x.clamp(0.0, 1.0);
        let mix = |from: f32, to: f32| from + (to - from) * f;
        let (icon, dragged) = match (self.resting_icon(prev), self.resting_icon(&self.page)) {
            (Some(from), Some(to)) => (mix(from, to), None),
            _ => {
                // 圖示不在原位的拖曳頁照原本的位置畫，和原位的圖示交叉淡化
                let info = |p: &Page| f32::from(u8::from(matches!(p, Page::Info(_))));
                let dragged = match (&self.page, prev) {
                    (Page::Drag(d), _) => Some((d, f)),
                    (_, Page::Drag(d)) => Some((d, 1.0 - f)),
                    _ => None,
                };
                (mix(info(prev), info(&self.page)), dragged)
            }
        };
        Some(HomeStage {
            ghost: mix(ghost(prev), ghost(&self.page)),
            scale: mix(scale(prev), scale(&self.page)),
            full: mix(full(prev), full(&self.page)),
            icon,
            dragged,
        })
    }

    /// 這個頁面是不是解除安裝的完成頁。完成頁的圖片區只有背景圖。
    fn uninstall_done(&self, p: &Page) -> bool {
        self.mode == Mode::Uninstall && matches!(p, Page::Info(i) if i.glyph == Glyph::Check)
    }

    /// 資源回收筒的陰影，參數和靜止的 App 圖示、資料夾相同。
    fn draw_trash_shadow(&self, g: &Gfx, center: (f32, f32), s: f32, a: f32) {
        if let Some(shadow) = &g.trash_shadow {
            self.icon_shadow(g, shadow, REST_LIFT, center, s, a);
        }
    }

    /// 拖曳頁位置的圖片區。被拖曳的 App 圖示另外畫在資訊區的上面。
    fn draw_home(&self, g: &Gfx, t: &Theme, stage: &StageStyle, h: &HomeStage) {
        let l = self.layout;
        let labels = [self.s.name.as_str(), self.target_label()];
        let centers = [l.name_center(false), self.target_name_center()];
        // 光暈畫在圖示下面
        for (i, halo) in stage.name_halos.iter().enumerate() {
            self.draw_halo(g, halo.as_ref(), centers[i], stage.names[i], 1.0);
        }
        let (tx, ty) = l.target;
        if self.mode == Mode::Install {
            self.icon_shadow(g, &g.folder_shadow, REST_LIFT, l.target, h.scale, 1.0);
            self.icon(g, g.folder.as_ref(), tx, ty, h.scale, 1.0);
        } else {
            self.draw_trash_shadow(g, l.target, h.scale, 1.0);
            self.icon(g, g.trash.as_ref(), tx, ty, h.scale, 1.0);
            if h.full > 0.002 {
                self.icon(g, g.trash_full.as_ref(), tx, ty, h.scale, h.full);
            }
        }
        self.draw_staged_arrow(g, t, stage, 1.0);
        let ghost = Theme {
            text: stage.text,
            ..*t
        };
        let (hx, hy) = l.home;
        self.silhouette(g, &ghost, g.app.as_ref(), hx, hy, h.ghost);
        for (i, s) in labels.iter().enumerate() {
            let name = (*s, self.name_width(i));
            // 目的地名稱前面有盾牌時，實色底色把盾牌包含在內
            let lead = self.staged_shield_rect().filter(|_| i == 1).map(|r| r.left);
            let at = (centers[i], stage.names[i], lead);
            self.draw_name(g, (t, stage), name, at, 1.0);
        }
        if let Some((s, r)) = g.shield.as_ref().zip(self.staged_shield_rect()) {
            // SAFETY: 一般 Direct2D 呼叫
            unsafe {
                g.rt.DrawBitmap(
                    s,
                    Some(&r),
                    1.0,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
            }
        }
        if h.icon > 0.002 {
            self.icon_shadow(g, &g.app_shadow, REST_LIFT, l.home, 1.0, h.icon);
            self.icon(g, g.app.as_ref(), hx, hy, 1.0, h.icon);
        }
    }

    /// 不使用拖曳頁位置的結果頁：剩下的空間夠高時，只顯示置中的 App 圖示和名稱。
    /// 解除安裝的完成頁不畫任何東西。拖曳頁一律使用 `draw_home`。
    fn draw_stage_page(&self, g: &Gfx, t: &Theme, stage: &StageStyle, p: &Page, a: f32) {
        let n = &self.s.name;
        match p {
            Page::Drag(d) => {
                // 和另一個不使用原位的結果頁交換時，整個拖曳頁一起淡化
                let h = HomeStage {
                    ghost: d.ghost.x,
                    scale: d.tgt.x * d.spit.x,
                    full: f32::from(u8::from(d.absorbed)),
                    icon: 0.0,
                    dragged: None,
                };
                self.draw_home(g, t, stage, &h);
            }
            Page::Info(_) if self.at_home(p) => {
                let h = HomeStage {
                    ghost: 0.0,
                    scale: 1.0,
                    full: 0.0,
                    icon: 1.0,
                    dragged: None,
                };
                self.draw_home(g, t, stage, &h);
            }
            // 解除安裝完成時 App 已經移除，圖片區只有背景圖
            Page::Info(_) if self.uninstall_done(p) => {}
            Page::Info(i) => {
                let space = self.layout.h - self.info_bar(i).height;
                if space < STAGE_MIN_H {
                    return;
                }
                let (cx, cy) = (self.layout.w / 2.0, (space / 2.0 - 14.0).round());
                let center = (cx, cy + 82.0);
                let look = stage.info_name(center);
                self.draw_halo(g, stage.name_halos[0].as_ref(), center, look, a);
                self.icon_shadow(g, &g.app_shadow, REST_LIFT, (cx, cy), 1.0, a);
                self.icon(g, g.app.as_ref(), cx, cy, 1.0, a);
                let name = (n.as_str(), self.name_width(0));
                self.draw_name(g, (t, stage), name, (center, look, None), a);
            }
        }
    }

    fn draw_staged_arrow(&self, g: &Gfx, t: &Theme, stage: &StageStyle, a: f32) {
        if self.arrow != ArrowKind::Builtin {
            // 自訂的圖片和不顯示箭頭和沒有背景圖時相同
            self.draw_arrow(g, t, a);
            return;
        }
        let center = self.layout.arrow;
        self.draw_halo(g, stage.arrow_halo.as_ref(), center, stage.arrow, a);
        if stage.arrow == Look::Solid {
            self.arrow_lines(g, g.color(t.bg, a), ARROW_W + 5.0);
            self.arrow_lines(g, g.color(t.text, a), ARROW_W);
        } else {
            self.arrow_lines(g, g.color(stage.text, a), ARROW_W);
        }
    }

    fn draw_staged_close(&self, g: &Gfx, t: &Theme, stage: &StageStyle) {
        let (x, y) = self.layout.close;
        // 解除安裝進行中不能關，把關閉鈕調暗，和沒有背景圖的畫面相同
        let disabled = self.close_disabled();
        let dim = if disabled { 0.35 } else { 1.0 };
        self.draw_halo(g, stage.close_halo.as_ref(), (x, y), stage.close, dim);
        let glyph = match stage.close {
            Look::Halo(_) => stage.text,
            Look::Solid => t.text,
        };
        let segments = self.close_segments();
        let lines = |brush: &ID2D1SolidColorBrush, width: f32| {
            self.lines(g, &segments, brush, width);
        };
        if stage.close == Look::Solid {
            lines(g.color(t.bg, dim), CLOSE_W + 5.0);
        }
        if self.hover == Hit::Close && !disabled {
            // SAFETY: 一般 Direct2D 呼叫
            unsafe {
                g.rt.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 { X: x, Y: y },
                        radiusX: 14.0,
                        radiusY: 14.0,
                    },
                    g.color(glyph, 0.16),
                );
            }
        }
        lines(g.color(glyph, dim), CLOSE_W);
    }

    fn draw_bar_page(&self, g: &Gfx, t: &Theme, p: &Page, a: f32) {
        match p {
            Page::Drag(d) => self.draw_drag_bar(g, t, d, a),
            Page::Info(i) => self.draw_info_bar(g, t, i, a),
        }
    }

    fn draw_drag_bar(&self, g: &Gfx, t: &Theme, d: &Drag, a: f32) {
        let Some(m) = &self.measured else { return };
        let layout = self.drag_bar();
        let bv = d.bar_vis.x.clamp(0.0, 1.0);
        // 原本的各列淡出完畢之後，新的內容才淡入
        let rows = a * (1.0 - 2.0 * bv).max(0.0);
        let content = a * Self::bar_content_alpha(d);
        if rows > 0.002 {
            if let Some(r) = layout.denied {
                let text = self.tr(texts::DENIED);
                self.text(g, text, &self.fonts.bar, r, t.danger_text, rows);
            }
            if let (Some(r), Some((text, note))) = (layout.note, &m.note) {
                let mut left = r.left;
                if note.icon {
                    self.draw_warning_icon(g, t, left, r.top, rows);
                    left += bar::NOTE_ICON;
                }
                // 換行格式的基線在上緣下方 14，單行框在 13.2
                let top = r.top - 0.8;
                let area = rect(left, top, r.right, r.bottom + 2.0);
                self.draw_note(g, text, area, t.text, rows);
            }
            if let Some(row) = layout.path {
                let (shown, r, change) = self.bar_path_parts(row);
                self.text(g, &shown, &self.fonts.bar_path, r, t.sub, rows);
                if let Some(r) = change {
                    self.draw_change(g, t, r, &self.fonts.bar_path, 11.2, rows);
                }
            }
            if let Some(r) = layout.hint {
                let ha = rows * self.hint.x.clamp(0.0, 1.0);
                let text = self.tr(texts::HINT);
                self.text(g, text, &self.fonts.bar_path, r, t.sub, ha);
            }
            self.draw_bar_scope(g, t, &layout, rows);
        }
        if content > 0.002 {
            let (w, cy) = (self.layout.w, layout.top + layout.height / 2.0);
            if self.waiting {
                let r = bar::line_rect(bar::PAD, w - bar::PAD, cy, 13.0);
                let text = self.tr(texts::WAITING_ELEVATION);
                self.text(g, text, &self.fonts.bar, r, t.text, content);
                return;
            }
            let right = bar::PAD + m.progress_w;
            // 多留 1 DIP，量好的寬度不會因為捨入而被截斷
            let r = bar::line_rect(bar::PAD, right + 1.0, cy, 13.0);
            self.text(g, self.progress_text(), &self.fonts.bar, r, t.text, content);
            let to = if self.mode == Mode::Uninstall {
                self.uninstall_bar_end(d.undo.x)
            } else {
                self.install_bar_end(m.cancel_w)
            };
            let from = right + PROGRESS_GAP;
            let fill = (to - from) * d.bar.x.clamp(0.0, 1.0);
            let rr = |len: f32| D2D1_ROUNDED_RECT {
                rect: rect(from, cy - 2.0, from + len, cy + 2.0),
                radiusX: 2.0,
                radiusY: 2.0,
            };
            // SAFETY: 一般 Direct2D 呼叫
            unsafe {
                g.rt.FillRoundedRectangle(&rr(to - from), g.color(t.track, content));
                if fill > 0.5 {
                    g.rt.FillRoundedRectangle(&rr(fill.max(4.0)), g.color(t.progress, content));
                }
            }
            if self.cancel_shown(d) {
                let r = self.cancel_rect();
                self.draw_cancel(g, t, r, &self.fonts.bar_path, 11.2, content);
            }
            // 倒數期間的「復原」（倒數完淡出）
            let ua = self.undo_alpha(d) * a;
            if ua > 0.002 {
                let live = self.undo_ready();
                let hot = live && self.hover == Hit::Button(0);
                let style = BtnStyle {
                    primary: false,
                    hot,
                    down: hot && self.pressed == Some(Hit::Button(0)),
                    focused: live && self.focus == Some(Stop::Undo),
                    danger: false,
                };
                self.draw_bar_button(g, t, self.tr(texts::UNDO), &self.undo_rect(), style, ua);
            }
        }
    }

    /// 版本或降版警告。換行時行距和資訊區各列的間距相同。
    fn draw_note(&self, g: &Gfx, s: &str, r: D2D_RECT_F, c: D2D1_COLOR_F, a: f32) {
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        // SAFETY: 一般 DirectWrite 和 Direct2D 呼叫。文字版面只改自己的行距，不影響共用的格式
        unsafe {
            let Ok(layout) = self
                .dw
                .CreateTextLayout(&wide(s), &self.fonts.bar_wrap, w, h)
            else {
                return;
            };
            if layout
                .SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, bar::ROW, 14.0)
                .is_err()
            {
                return;
            }
            g.rt.DrawTextLayout(
                Vector2 {
                    X: r.left,
                    Y: r.top,
                },
                &layout,
                g.color(c, a),
                D2D1_DRAW_TEXT_OPTIONS_NONE,
            );
        }
    }

    /// 降版警告前面 14 DIP 的三角形驚嘆號。`top` 是第一行文字框的上緣。
    fn draw_warning_icon(&self, g: &Gfx, t: &Theme, left: f32, top: f32, a: f32) {
        // 文字框的筆畫中心在上緣下方 8.5
        let cy = top + 8.5;
        let p = |x: f32, y: f32| Vector2 {
            X: left + x,
            Y: cy + y,
        };
        let c = g.color(t.warning_text, a);
        // SAFETY: 一般 Direct2D 呼叫
        unsafe {
            g.rt.DrawLine(p(7.0, -6.0), p(13.5, 5.5), c, 1.5, &g.round);
            g.rt.DrawLine(p(13.5, 5.5), p(0.5, 5.5), c, 1.5, &g.round);
            g.rt.DrawLine(p(0.5, 5.5), p(7.0, -6.0), c, 1.5, &g.round);
            g.rt.DrawLine(p(7.0, -2.0), p(7.0, 1.0), c, 1.5, &g.round);
            g.rt.DrawLine(p(7.0, 3.2), p(7.0, 3.3), c, 1.5, &g.round);
        }
    }

    fn draw_bar_scope(&self, g: &Gfx, t: &Theme, layout: &DragBar, a: f32) {
        let (Some(sc), Some(r)) = (&self.s.scope, layout.scope) else {
            return;
        };
        let a = a * if sc.enabled { 1.0 } else { 0.45 };
        let (l, cy) = (r.left + 6.0, (r.top + r.bottom) / 2.0);
        self.draw_check(g, t, l, cy, sc.machine, a);
        if self.focus == Some(Stop::Scope) && self.scope_ready() {
            let ring = rect(l - 3.0, cy - 11.0, l + 19.0, cy + 11.0);
            self.stroke_smooth(g, ring, 5.0, g.color(t.accent, a * 0.6), 2.0);
        }
        if let Some(s) = &g.shield {
            // SAFETY: 一般 Direct2D 呼叫
            unsafe {
                g.rt.DrawBitmap(
                    s,
                    Some(&rect(l + 24.0, cy - 8.0, l + 40.0, cy + 8.0)),
                    a,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
            }
        }
        let label = bar::line_rect(l + 46.0, r.right - 5.0, cy, 13.0);
        let text = self.tr(texts::SCOPE_OPTION);
        // 勾選框的文字靠左，使用資訊區的字型
        self.text(g, text, &self.fonts.bar, label, t.text, a);
    }

    fn draw_info_bar(&self, g: &Gfx, t: &Theme, i: &Info, a: f32) {
        let l = self.info_bar(i);
        self.text(g, &i.title, &self.fonts.bar_title, l.title, t.text, a);
        if let Some(r) = l.msg {
            let area = rect(r.left, r.top, r.right, r.bottom + 4.0);
            self.text(g, &i.msg, &self.fonts.bar_wrap, area, t.sub, a);
        }
        if let Some(r) = l.list {
            self.draw_bar_list(g, t, i, r, a);
        }
        // 換頁中的舊頁面不顯示滑鼠移入的顏色
        let current = matches!(&self.page, Page::Info(p) if std::ptr::eq(p, i));
        for (n, (b, r)) in i.buttons.iter().zip(&l.buttons).enumerate() {
            let disabled = i.disabled(n);
            let hot = current && !disabled && self.prev.is_none() && self.hover == Hit::Button(n);
            let style = BtnStyle {
                primary: b.primary,
                hot,
                down: hot && self.pressed == Some(Hit::Button(n)),
                focused: current && self.focus == Some(Stop::Button(n)),
                danger: b.danger,
            };
            let a = if disabled { a * 0.4 } else { a };
            self.draw_bar_button(g, t, &b.label, r, style, a);
        }
        if let (Some(d), Some(r)) = (&i.desktop, l.desktop) {
            let a = a * if d.usable { 1.0 } else { 0.45 };
            let (left, cy) = (r.left + 6.0, r.top + 14.0);
            self.draw_check(g, t, left, cy, d.on, a);
            if current && self.focus == Some(Stop::Desktop) {
                let ring = rect(left - 3.0, cy - 11.0, left + 19.0, cy + 11.0);
                self.stroke_smooth(g, ring, 5.0, g.color(t.accent, a * 0.6), 2.0);
            }
            let label = bar::line_rect(left + 24.0, r.right - 5.0, cy, 13.0);
            let text = self.tr(texts::DESKTOP_OPTION);
            self.text(g, text, &self.fonts.bar, label, t.text, a);
        }
    }

    fn draw_bar_list(&self, g: &Gfx, t: &Theme, i: &Info, r: D2D_RECT_F, a: f32) {
        self.fill_smooth(g, r, 6.0, g.color(t.box_bg, a));
        let inset = rect(r.left + 0.5, r.top + 0.5, r.right - 0.5, r.bottom - 0.5);
        self.stroke_smooth(g, inset, 6.0, g.color(t.box_border, a), 1.0);
        let content = i.lines.len() as f32 * bar::LINE + bar::LIST_PAD_Y * 2.0;
        let vis = r.bottom - r.top;
        let max = (content - vis).max(0.0);
        let scroll = i.scroll.x.clamp(0.0, max);
        // SAFETY: PushAxisAlignedClip/Pop 成對
        unsafe {
            g.rt.PushAxisAlignedClip(
                &rect(r.left, r.top + 1.0, r.right, r.bottom - 1.0),
                D2D1_ANTIALIAS_MODE_ALIASED,
            );
        }
        let mut y = r.top + bar::LIST_PAD_Y - scroll;
        for line in &i.lines {
            let cy = y + bar::LINE / 2.0;
            let area = bar::line_rect(
                r.left + bar::LIST_PAD_X,
                r.right - bar::LIST_PAD_X,
                cy,
                12.0,
            );
            self.text(g, line, &self.fonts.list, area, t.text, a);
            y += bar::LINE;
        }
        // 還有內容的那一側淡出
        let (left, right) = (r.left + 8.0, r.right - 12.0);
        if scroll > 0.5 {
            self.edge_fade(g, t.box_bg, a, left, right, r.top + 1.0, r.top + 16.0);
        }
        if scroll < max - 0.5 {
            self.edge_fade(g, t.box_bg, a, left, right, r.bottom - 1.0, r.bottom - 16.0);
        }
        // SAFETY: 和上面的 Push 成對
        unsafe { g.rt.PopAxisAlignedClip() };
        if max > 0.5 {
            let bar_h = (vis - 8.0) * vis / content;
            let top = r.top + 4.0 + (vis - 8.0 - bar_h) * (scroll / max);
            let rr = D2D1_ROUNDED_RECT {
                rect: rect(r.right - 7.0, top, r.right - 4.0, top + bar_h),
                radiusX: 1.5,
                radiusY: 1.5,
            };
            // SAFETY: 一般 Direct2D 呼叫
            unsafe { g.rt.FillRoundedRectangle(&rr, g.color(t.sub, a * 0.5)) };
        }
    }

    fn draw_bar_button(
        &self,
        g: &Gfx,
        t: &Theme,
        label: &str,
        r: &D2D_RECT_F,
        st: BtnStyle,
        a: f32,
    ) {
        let fill = match (st.primary, st.hot) {
            (true, false) => t.accent,
            (true, true) => t.accent_hover,
            (false, false) => t.box_bg,
            // 次要按鈕的底色上疊一層滑過的顏色
            (false, true) => mix(t.box_bg, D2D1_COLOR_F { a: 1.0, ..t.hover }, t.hover.a),
        };
        let fg = if st.primary {
            rgba(0xffffff, 1.0)
        } else if st.danger {
            t.danger_button
        } else {
            t.text
        };
        let s = if st.down { 0.97 } else { 1.0 };
        let (cx, cy) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
        let mut old = Matrix3x2::identity();
        // SAFETY: 一般 Direct2D 呼叫，畫完把轉換改回來
        unsafe {
            g.rt.GetTransform(&mut old);
            g.rt.SetTransform(&(Matrix3x2::scale_around(s, s, Vector2 { X: cx, Y: cy }) * old));
        }
        self.fill_smooth(g, *r, 6.5, g.color(fill, a));
        if !st.primary {
            let inset = rect(r.left + 0.5, r.top + 0.5, r.right - 0.5, r.bottom - 0.5);
            let edge = divider(self.dark, 0.16, 0.08);
            self.stroke_smooth(g, inset, 6.0, g.color(edge, a), 1.0);
        }
        if st.focused {
            let ring = rect(r.left - 3.0, r.top - 3.0, r.right + 3.0, r.bottom + 3.0);
            self.stroke_smooth(g, ring, 9.5, g.color(t.accent, a * 0.6), 2.0);
        }
        // 按鈕格式的基線以 32 高的文字框為準，文字框和按鈕的中心相同
        let area = rect(r.left, cy - 16.0, r.right, cy + 16.0);
        self.text(g, label, &self.fonts.button, area, fg, a);
        // SAFETY: 一般 Direct2D 呼叫
        unsafe { g.rt.SetTransform(&old) };
    }
}

fn inside(r: &D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

/// 超出 [lo, hi] 的部分越拉越緊（Apple 的橡皮筋公式，係數 0.55）。
fn rubber(v: f32, lo: f32, hi: f32, dim: f32) -> f32 {
    let band = |o: f32| o * dim * 0.55 / (dim + 0.55 * o);
    if v < lo {
        lo - band(lo - v)
    } else if v > hi {
        hi + band(v - hi)
    } else {
        v
    }
}

/// 影子兩層（遠、近）在拿起程度 `lift` 時的（往下偏 DIP、放大比例、不透明度）。
/// 平常（0）到拿在手上（1）線性內插，所以拿起來的那一刻不會跳。
fn shadow_layers(lift: f32) -> [(f32, f32, f32); 2] {
    let l = lift.clamp(0.0, 1.0);
    let mix = |a: f32, b: f32| a + (b - a) * l;
    [
        (mix(2.0, 9.0), mix(0.0, 0.03), mix(0.10, 0.20)),
        (mix(1.0, 2.5), 0.0, mix(0.12, 0.16)),
    ]
}

#[cfg(test)]
mod shadow_tests {
    use super::shadow_layers;

    #[test]
    fn 影子兩端是平常和拿起的數值() {
        assert_eq!(shadow_layers(0.0), [(2.0, 0.0, 0.10), (1.0, 0.0, 0.12)]);
        assert_eq!(shadow_layers(1.0), [(9.0, 0.03, 0.20), (2.5, 0.0, 0.16)]);
    }

    #[test]
    fn 剛拿起來時影子沒有跳() {
        let (a, b) = (shadow_layers(0.0), shadow_layers(0.01));
        for (x, y) in a.iter().zip(b.iter()) {
            assert!((x.0 - y.0).abs() < 0.1, "偏移跳了");
            assert!((x.1 - y.1).abs() < 0.001, "放大跳了");
            assert!((x.2 - y.2).abs() < 0.002, "不透明度跳了");
        }
    }
}

#[cfg(test)]
mod grace_tests {
    use super::*;
    use crate::busy::BusyKind;
    use crate::ui::{AppIcon, Aspect, ConflictPrompt, Lang, ScopeOption, ScopeTarget};

    // 10:7 的位置。畫面實際使用的是 `Layout`。
    const W: f32 = 600.0;
    const H: f32 = 420.0;
    const HOME: (f32, f32) = (150.0, 196.0);
    const TARGET: (f32, f32) = (450.0, 196.0);
    const CLOSE: (f32, f32) = (W - 28.0, 28.0);
    const TITLE_W: f32 = W - 80.0;

    fn busy(names: &[&str]) -> Vec<BusyApp> {
        names
            .iter()
            .map(|&name| BusyApp {
                name: name.into(),
                kind: BusyKind::Window,
            })
            .collect()
    }

    fn app_lang(lang: Lang, mode: Mode, reduced: bool) -> App {
        // SAFETY: 一般 COM 呼叫；DirectWrite 的共用工廠不用先初始化 COM
        let dw: IDWriteFactory =
            unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }.expect("DirectWrite");
        let fonts = Fonts::new(&dw, lang).expect("字型");
        let screen = Screen {
            mode,
            lang,
            name: "Haze".into(),
            version: "0.2.0".into(),
            install_path: "C:\\Users\\x\\Haze".into(),
            icon: AppIcon::Stock,
            already_installed: false,
            kind: InstallKind::Fresh,
            new_version: "0.2.0".into(),
            conflict: None,
            scope: None,
            blocked: None,
            elevated: false,
            aspect: Aspect::Standard,
            background: None,
            arrow: Arrow::Builtin,
        };
        App::new(96.0, dw, fonts, screen, false, reduced)
    }

    fn app(mode: Mode, reduced: bool) -> App {
        app_lang(Lang::ZhTw, mode, reduced)
    }

    fn app_with_lang(
        lang: Lang,
        kind: InstallKind,
        new_version: &str,
        conflict: Option<ConflictPrompt>,
    ) -> App {
        // SAFETY: 一般 COM 呼叫；DirectWrite 的共用工廠不用先初始化 COM
        let dw: IDWriteFactory =
            unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }.expect("DirectWrite");
        let fonts = Fonts::new(&dw, lang).expect("字型");
        let screen = Screen {
            mode: Mode::Install,
            lang,
            name: "Haze".into(),
            version: "0.2.0".into(),
            install_path: "C:\\Users\\x\\Haze".into(),
            icon: AppIcon::Stock,
            already_installed: false,
            kind,
            new_version: new_version.into(),
            conflict,
            scope: None,
            blocked: None,
            elevated: false,
            aspect: Aspect::Standard,
            background: None,
            arrow: Arrow::Builtin,
        };
        App::new(96.0, dw, fonts, screen, false, false)
    }

    fn app_with(kind: InstallKind, new_version: &str, conflict: Option<ConflictPrompt>) -> App {
        app_with_lang(Lang::ZhTw, kind, new_version, conflict)
    }

    fn app_blocked_lang(lang: Lang, blocked: Option<Blocked>, already_installed: bool) -> App {
        // SAFETY: 一般 COM 呼叫；DirectWrite 的共用工廠不用先初始化 COM
        let dw: IDWriteFactory =
            unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }.expect("DirectWrite");
        let fonts = Fonts::new(&dw, lang).expect("字型");
        let screen = Screen {
            mode: Mode::Install,
            lang,
            name: "Haze".into(),
            version: "0.2.0".into(),
            install_path: "C:\\Users\\x\\Haze".into(),
            icon: AppIcon::Stock,
            already_installed,
            kind: InstallKind::Fresh,
            new_version: "0.2.0".into(),
            conflict: None,
            scope: None,
            blocked,
            elevated: false,
            aspect: Aspect::Standard,
            background: None,
            arrow: Arrow::Builtin,
        };
        App::new(96.0, dw, fonts, screen, false, false)
    }

    fn app_blocked(blocked: Option<Blocked>, already_installed: bool) -> App {
        app_blocked_lang(Lang::ZhTw, blocked, already_installed)
    }

    fn app_scope(scope: ScopeOption) -> App {
        let mut a = app(Mode::Install, false);
        a.s.scope = Some(scope);
        a
    }

    fn scope_center(a: &App) -> (f32, f32) {
        let r = a.scope_rect();
        ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0)
    }

    #[test]
    fn 安裝_一個程式開著_標題寫程式名稱() {
        let a = app(Mode::Install, false);
        let i = a.info_for(&Outcome::InstallInUse(busy(&["Haze"])));
        assert_eq!(i.title, "「Haze」正在執行");
        assert_eq!(i.msg, "必須結束「Haze」才能繼續。");
        assert!(i.lines.is_empty());
        assert_eq!(buttons(&i), [("取消", false), ("結束並繼續", true)]);
    }

    #[test]
    fn 安裝_兩個程式開著_列出程式() {
        let a = app(Mode::Install, false);
        let i = a.info_for(&Outcome::InstallInUse(busy(&["A", "B"])));
        assert_eq!(i.title, "有程式正在使用「Haze」");
        assert_eq!(i.msg, "必須結束下列程式才能繼續：");
        assert_eq!(i.lines, vec!["A".to_string(), "B".to_string()]);
        assert_eq!(buttons(&i), [("取消", false), ("結束並繼續", true)]);
    }

    fn kinds(apps: &[(&str, BusyKind)]) -> Vec<BusyApp> {
        apps.iter()
            .map(|&(name, kind)| BusyApp {
                name: name.into(),
                kind,
            })
            .collect()
    }

    fn buttons(i: &Info) -> Vec<(&str, bool)> {
        i.buttons
            .iter()
            .map(|b| (b.label.as_str(), b.primary))
            .collect()
    }

    fn assert_page(
        i: &Info,
        title: &str,
        msg: &str,
        lines: &[&str],
        want: &[(&str, bool)],
        context: &str,
    ) {
        assert!(i.glyph == Glyph::Info, "{context}");
        assert_eq!(i.title, title, "{context}");
        assert_eq!(i.msg, msg, "{context}");
        assert_eq!(i.lines, lines, "{context}");
        assert_eq!(buttons(i), want, "{context}");
    }

    #[test]
    fn 程式開著時的頁面() {
        use BusyKind::*;
        let a = app(Mode::Install, false);
        let end = [("取消", false), ("結束並繼續", true)];
        let force = [("取消", false), ("強制結束", false), ("再試一次", true)];
        let retry = [("取消", false), ("再試一次", true)];
        let one = kinds(&[("甲", Window)]);
        let two = kinds(&[("甲", Window), ("乙", NoWindow)]);
        for first in [
            Outcome::InstallInUse(one.clone()),
            Outcome::UninstallInUse(one.clone()),
        ] {
            assert_page(
                &a.info_for(&first),
                "「甲」正在執行",
                "必須結束「甲」才能繼續。",
                &[],
                &end,
                "第一次，一個",
            );
        }
        assert_page(
            &a.info_for(&Outcome::UninstallInUse(two.clone())),
            "有程式正在使用「Haze」",
            "必須結束下列程式才能繼續：",
            &["甲", "乙"],
            &end,
            "第一次，多個",
        );
        assert_page(
            &a.info_for(&Outcome::InstallInUse(kinds(&[("甲", NoWindow)]))),
            "「甲」正在執行",
            "請結束「甲」，然後再試一次。強制結束會遺失未儲存的變更。",
            &[],
            &force,
            "沒有視窗，一個",
        );
        assert_page(
            &a.info_for(&Outcome::InstallInUse(kinds(&[
                ("甲", NoWindow),
                ("乙", NoWindow),
            ]))),
            "有程式正在使用「Haze」",
            "請結束下列程式，然後再試一次。強制結束會遺失未儲存的變更。",
            &["甲", "乙"],
            &force,
            "沒有視窗，多個",
        );
        let left = |apps: &[BusyApp], forced| {
            a.info_for(&Outcome::AppsLeft {
                apps: apps.to_vec(),
                forced,
            })
        };
        assert_page(
            &left(&one, false),
            "無法結束「甲」",
            "請儲存變更並結束「甲」，然後再試一次。強制結束會遺失未儲存的變更。",
            &[],
            &force,
            "沒有結束，一個",
        );
        assert_page(
            &left(&two, false),
            "無法結束部分程式",
            "請儲存變更並結束下列程式，然後再試一次。強制結束會遺失未儲存的變更。",
            &["甲", "乙"],
            &force,
            "沒有結束，多個",
        );
        assert_page(
            &left(&one, true),
            "無法結束「甲」",
            "「甲」可能以系統管理員權限執行，或由其他使用者開啟。請結束「甲」，然後再試一次。",
            &[],
            &retry,
            "強制結束沒有成功，一個",
        );
        assert_page(
            &left(&two, true),
            "無法結束部分程式",
            "下列程式可能以系統管理員權限執行，或由其他使用者開啟。請結束這些程式，然後再試一次。",
            &["甲", "乙"],
            &retry,
            "強制結束沒有成功，多個",
        );
        assert_page(
            &a.info_for(&Outcome::InstallInUse(kinds(&[("檔案總管", Explorer)]))),
            "檔案總管正在使用「Haze」",
            "請關閉「Haze」的資料夾視窗，然後再試一次。如果仍然無法繼續，請重新啟動電腦。",
            &[],
            &retry,
            "檔案總管",
        );
        assert_page(
            &a.info_for(&Outcome::InstallInUse(kinds(&[("服務甲", System)]))),
            "系統服務正在使用「Haze」",
            "請停止「服務甲」，或重新啟動電腦，然後再試一次。",
            &[],
            &retry,
            "系統服務，一個",
        );
        assert_page(
            &left(&kinds(&[("服務甲", System), ("服務乙", System)]), true),
            "系統服務正在使用「Haze」",
            "請停止下列項目，或重新啟動電腦，然後再試一次。",
            &["服務甲", "服務乙"],
            &retry,
            "系統服務，多個",
        );
    }

    #[test]
    fn 檔案總管和系統服務沒有結束的按鈕() {
        use BusyKind::*;
        let retry = [("取消", false), ("再試一次", true)];
        let mut a = app(Mode::Install, false);
        a.show_result(&Outcome::InstallInUse(kinds(&[
            ("甲", Window),
            ("檔案總管", Explorer),
        ])));
        assert_eq!(a.shown_apps, kinds(&[("檔案總管", Explorer)]));
        let Page::Info(i) = &a.page else {
            panic!("應該是結果頁");
        };
        assert!(i.lines.is_empty());
        assert_eq!(buttons(i), retry);

        a.show_result(&Outcome::InstallInUse(kinds(&[
            ("甲", Window),
            ("檔案總管", Explorer),
            ("服務甲", System),
        ])));
        assert_eq!(
            a.shown_apps,
            kinds(&[("檔案總管", Explorer), ("服務甲", System)])
        );
        let Page::Info(i) = &a.page else {
            panic!("應該是結果頁");
        };
        assert_eq!(i.lines, ["檔案總管", "服務甲"]);
        assert_eq!(buttons(i), retry);
    }

    #[test]
    fn 權限不足的程式沒有結束的按鈕() {
        use BusyKind::*;
        let retry = [("取消", false), ("再試一次", true)];
        let stages = |apps: &[BusyApp]| {
            [
                Outcome::InstallInUse(apps.to_vec()),
                Outcome::UninstallInUse(apps.to_vec()),
                Outcome::AppsLeft {
                    apps: apps.to_vec(),
                    forced: false,
                },
                Outcome::AppsLeft {
                    apps: apps.to_vec(),
                    forced: true,
                },
            ]
        };
        let a = app(Mode::Install, false);
        for outcome in stages(&kinds(&[("甲", Protected)])) {
            assert_page(
                &a.info_for(&outcome),
                "「甲」正在執行",
                "「甲」可能以系統管理員權限執行，或由其他使用者開啟。請結束「甲」，然後再試一次。",
                &[],
                &retry,
                "一個",
            );
        }
        for outcome in stages(&kinds(&[("甲", Protected), ("乙", Protected)])) {
            assert_page(
                &a.info_for(&outcome),
                "有程式正在使用「Haze」",
                "下列程式可能以系統管理員權限執行，或由其他使用者開啟。請結束這些程式，然後再試一次。",
                &["甲", "乙"],
                &retry,
                "多個",
            );
        }
        let mixed = kinds(&[("甲", Window), ("乙", Protected), ("丙", Protected)]);
        for outcome in stages(&mixed) {
            let mut a = app(Mode::Install, false);
            a.show_result(&outcome);
            assert_eq!(a.shown_apps, kinds(&[("乙", Protected), ("丙", Protected)]));
            let Page::Info(i) = &a.page else {
                panic!("應該是結果頁");
            };
            assert_eq!(i.lines, ["乙", "丙"]);
            assert_eq!(buttons(i), retry);
        }
        let mut a = app(Mode::Install, false);
        a.show_result(&Outcome::InstallInUse(kinds(&[
            ("甲", Window),
            ("乙", Protected),
            ("服務甲", System),
        ])));
        assert_eq!(
            a.shown_apps,
            kinds(&[("乙", Protected), ("服務甲", System)])
        );
    }

    #[test]
    fn 英文版結束並繼續旁邊是取消() {
        let a = app_lang(Lang::En, Mode::Install, false);
        let first = a.info_for(&Outcome::InstallInUse(busy(&["Haze"])));
        assert_eq!(
            buttons(&first),
            [("Cancel", false), ("Close and continue", true)]
        );
        let protected = a.info_for(&Outcome::InstallInUse(kinds(&[(
            "Haze",
            BusyKind::Protected,
        )])));
        assert_eq!(buttons(&protected)[0], ("Cancel", false));
    }

    /// 顯示程式正在執行的頁面，按下第 `n` 顆按鈕。
    fn press_on(mut a: App, outcome: Outcome, n: usize) -> App {
        a.show_result(&outcome);
        click_button(&mut a, n);
        a
    }

    /// 停在「正在結束」頁面的安裝畫面。
    fn ending_app() -> App {
        press_on(
            app(Mode::Install, false),
            Outcome::InstallInUse(busy(&["Haze"])),
            1,
        )
    }

    /// 讓「正在結束」的頁面看起來已經顯示了 `millis` 毫秒，再往前走一小段。
    fn after(a: &mut App, millis: u64) {
        a.ending.as_mut().expect("正在結束").started =
            Instant::now() - Duration::from_millis(millis);
        run(a, 0.05);
    }

    fn title_of(a: &App) -> &str {
        let Page::Info(i) = &a.page else {
            panic!("應該是結果頁");
        };
        &i.title
    }

    #[test]
    fn 按結束並繼續_送出列出的程式() {
        let mut a = press_on(
            app(Mode::Install, false),
            Outcome::InstallInUse(busy(&["A", "B"])),
            1,
        );
        assert_eq!(
            a.actions,
            vec![Action::EndApps {
                force: false,
                shown: vec!["A".into(), "B".into()],
            }]
        );
        assert_eq!(title_of(&a), "正在結束程式");
        let Page::Info(i) = &a.page else {
            panic!("應該是結果頁");
        };
        assert_eq!(i.msg, "如果程式詢問是否儲存變更，請先回應。");
        assert!(i.buttons.is_empty() && i.lines.is_empty());
        // 沒有按鈕，按 Enter 不會再送一次
        run(&mut a, 1.0);
        a.enter();
        assert_eq!(a.actions.len(), 1);
        assert!(!a.working && !a.quit);

        let one = ending_app();
        let Page::Info(i) = &one.page else {
            panic!("應該是結果頁");
        };
        assert_eq!(i.title, "正在結束「Haze」");
        assert_eq!(i.msg, "如果「Haze」詢問是否儲存變更，請先回應。");
    }

    #[test]
    fn 按強制結束_送出強制() {
        let a = press_on(
            app(Mode::Install, false),
            Outcome::AppsLeft {
                apps: busy(&["Haze"]),
                forced: false,
            },
            1,
        );
        assert_eq!(
            a.actions,
            vec![Action::EndApps {
                force: true,
                shown: vec!["Haze".into()],
            }]
        );
        let Page::Info(i) = &a.page else {
            panic!("應該是結果頁");
        };
        assert_eq!(i.title, "正在結束「Haze」");
        assert!(i.msg.is_empty() && i.buttons.is_empty());
    }

    fn no_window(names: &[&str]) -> Vec<BusyApp> {
        let mut apps = busy(names);
        for app in &mut apps {
            app.kind = BusyKind::NoWindow;
        }
        apps
    }

    /// 有「強制結束」的兩種頁面，分別是一個程式和多個程式。
    fn force_outcomes() -> Vec<Outcome> {
        let mut all = Vec::new();
        for names in [&["甲"][..], &["甲", "乙"]] {
            all.push(Outcome::AppsLeft {
                apps: busy(names),
                forced: false,
            });
            all.push(Outcome::InstallInUse(no_window(names)));
            all.push(Outcome::UninstallInUse(no_window(names)));
        }
        all
    }

    #[test]
    fn 強制結束的頁面有取消() {
        for lang in Lang::ALL {
            let a = app_lang(lang, Mode::Install, false);
            for outcome in force_outcomes() {
                let info = a.info_for(&outcome);
                let got: Vec<(&str, Act, bool, bool)> = info
                    .buttons
                    .iter()
                    .map(|b| (b.label.as_str(), b.act, b.primary, b.danger))
                    .collect();
                assert!(
                    got == [
                        (texts::CANCEL.get(lang), Act::Done, false, false),
                        (texts::FORCE_END.get(lang), Act::ForceEnd, false, true),
                        (texts::RETRY.get(lang), Act::RetryEnd, true, false),
                    ],
                    "{lang:?} {outcome:?} {got:?}"
                );
            }
        }
    }

    #[test]
    fn 按取消_關閉而且不送出任何要求() {
        for mode in [Mode::Install, Mode::Uninstall] {
            for outcome in force_outcomes() {
                let a = press_on(app(mode, false), outcome, 0);
                assert!(a.quit);
                assert!(a.actions.is_empty(), "{:?}", a.actions);
            }
        }
    }

    #[test]
    fn 強制結束的頁面按_enter_是再試一次() {
        for outcome in force_outcomes() {
            let mut a = app(Mode::Install, false);
            a.show_result(&outcome);
            a.enter();
            assert!(!a.quit);
            assert!(
                matches!(a.actions.as_slice(), [Action::EndApps { force: false, .. }]),
                "{:?}",
                a.actions
            );
        }
    }

    #[test]
    fn 強制結束的頁面第一次按_tab_移到取消() {
        for outcome in force_outcomes() {
            let mut a = app(Mode::Install, false);
            a.show_result(&outcome);
            a.tab(false);
            assert_eq!(a.focus, Some(Stop::Button(0)));
            a.space();
            assert!(a.quit);
            assert!(a.actions.is_empty(), "{:?}", a.actions);
        }
    }

    #[test]
    fn 只有強制結束使用破壞性樣式() {
        let mut a = app(Mode::Install, false);
        let apps = |kind| kinds(&[("甲", kind)]);
        let mut outcomes = vec![
            Outcome::InstallInUse(apps(BusyKind::Window)),
            Outcome::InstallInUse(apps(BusyKind::Explorer)),
            Outcome::InstallInUse(apps(BusyKind::System)),
            Outcome::InstallInUse(apps(BusyKind::Protected)),
            Outcome::AppsLeft {
                apps: apps(BusyKind::Window),
                forced: true,
            },
            Outcome::Installed {
                kept: vec![Item::Path("a.txt".into())],
                left_behind: true,
                desktop_shortcut: true,
            },
            Outcome::InstallRolledBack(Cause::DiskFull),
            Outcome::InstallIncomplete(vec![Item::Registry]),
            Outcome::InstallInterrupted,
            Outcome::InstallNotStarted,
            Outcome::Cancelled,
            Outcome::Uninstalled {
                kept: vec![Item::Path("a.txt".into())],
                more: 0,
                can_recycle: true,
            },
            Outcome::UninstallIncomplete(vec![Item::Registry]),
            Outcome::UninstallInterrupted,
        ];
        outcomes.push(Outcome::UninstallFailed { removed: false });
        outcomes.push(Outcome::UninstallFailed { removed: true });
        for outcome in outcomes {
            a.show_result(&outcome);
            let Page::Info(i) = &a.page else {
                panic!("應該是結果頁");
            };
            assert!(!i.buttons.is_empty(), "{outcome:?}");
            assert!(i.buttons.iter().all(|b| !b.danger), "{outcome:?}");
        }
    }

    #[test]
    fn 結束後接著更新() {
        let mut a = ending_app();
        a.actions.clear();
        a.work_done(Outcome::AppsEnded);
        assert!(a.animating(), "等待處理時不能休眠");
        after(&mut a, 500);
        run(&mut a, 1.0);
        assert_eq!(a.actions, vec![Action::Start]);
        assert!(a.working && !a.waiting && a.ending.is_none());
        assert_eq!(drag(&a).bar_vis.target, 1.0);
        // 再次發現程式正在使用時，回到第一次的頁面
        a.work_done(Outcome::InstallInUse(busy(&["Haze"])));
        run(&mut a, 1.0);
        assert_eq!(title_of(&a), "「Haze」正在執行");
    }

    #[test]
    fn 結束後接著解除安裝_不倒數() {
        let mut a = press_on(
            app(Mode::Uninstall, false),
            Outcome::UninstallInUse(busy(&["Haze"])),
            1,
        );
        a.actions.clear();
        a.work_done(Outcome::AppsEnded);
        after(&mut a, 500);
        assert_eq!(a.actions, vec![Action::Start]);
        assert!(a.working && !a.waiting);
        assert!(drag(&a).grace.is_none());
        assert_eq!(drag(&a).bar.target, GRACE_BAR);
    }

    #[test]
    fn 結束後接著要求權限() {
        let mut a = press_on(
            app_uninstall_machine(),
            Outcome::UninstallInUse(busy(&["Haze"])),
            1,
        );
        a.actions.clear();
        a.work_done(Outcome::AppsEnded);
        after(&mut a, 500);
        assert_eq!(a.actions, vec![Action::Start]);
        assert!(a.working && a.waiting);
        assert_eq!(drag(&a).bar.target, 0.0);
    }

    #[test]
    fn 沒有結束時回到選擇的頁面() {
        let mut a = ending_app();
        a.actions.clear();
        a.work_done(Outcome::AppsLeft {
            apps: busy(&["Haze"]),
            forced: false,
        });
        after(&mut a, 500);
        assert_eq!(title_of(&a), "無法結束「Haze」");
        assert!(a.actions.is_empty() && a.ending.is_none() && !a.working);
    }

    #[test]
    fn 結果太快時先顯示正在結束() {
        let mut a = ending_app();
        a.actions.clear();
        a.work_done(Outcome::AppsEnded);
        after(&mut a, 300);
        assert_eq!(title_of(&a), "正在結束「Haze」");
        assert!(a.actions.is_empty() && a.animating());
    }

    #[test]
    fn 正在結束時可以關閉視窗() {
        let mut a = ending_app();
        a.actions.clear();
        a.request_close();
        assert!(a.quit);
        assert!(!a.actions.contains(&Action::Cancel));
    }

    #[test]
    fn 沒有在結束時不理會結果() {
        for o in [
            Outcome::AppsEnded,
            Outcome::AppsLeft {
                apps: busy(&["Haze"]),
                forced: false,
            },
        ] {
            let mut a = app(Mode::Install, false);
            a.work_done(o);
            run(&mut a, 1.0);
            assert!(a.actions.is_empty() && a.result.is_none());
            assert!(matches!(a.page, Page::Drag(_)));
        }
    }

    /// 把圖示拖進目的地放開。
    fn drop_in(a: &mut App) {
        a.mouse_down(HOME.0, HOME.1);
        a.mouse_move(TARGET.0, TARGET.1);
        a.mouse_up(TARGET.0, TARGET.1, false);
    }

    /// 安裝畫面放進資料夾，走到進度條出現。
    fn installing() -> App {
        let mut a = app(Mode::Install, false);
        drop_in(&mut a);
        run(&mut a, 1.5);
        a.actions.clear();
        assert!(a.cancel_ready(), "「取消」應該已經出現");
        a
    }

    fn cancel_center(a: &App) -> (f32, f32) {
        let r = a.cancel_rect();
        ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0)
    }

    fn click_cancel(a: &mut App) {
        let (x, y) = cancel_center(a);
        a.mouse_down(x, y);
        a.mouse_up(x, y, false);
    }

    /// 每 0.1 秒呼叫一次 `creep`，共 `secs` 秒。
    fn creep_for(a: &mut App, secs: u32) {
        for _ in 0..secs * 10 {
            a.creep(0.1);
        }
    }

    #[test]
    fn 安裝中按取消會要求還原() {
        let mut a = installing();
        let (x, y) = cancel_center(&a);
        assert_eq!(a.hit(x, y), Hit::Cancel);
        click_cancel(&mut a);
        assert_eq!(a.actions, vec![Action::Cancel]);
        assert!(!a.quit);
    }

    #[test]
    fn 取消只會要求一次() {
        let mut a = installing();
        click_cancel(&mut a);
        assert!(!a.cancel_ready());
        click_cancel(&mut a);
        assert_eq!(a.actions, vec![Action::Cancel]);
        assert!(!a.quit);
    }

    #[test]
    fn 等待權限時沒有取消() {
        let mut a = installing();
        a.tab(false);
        assert_eq!(a.focus, Some(Stop::Cancel));
        a.waiting = true;
        let (x, y) = cancel_center(&a);
        assert_ne!(a.hit(x, y), Hit::Cancel);
        assert!(a.focus_stops().is_empty());
        a.elevation_ready();
        assert_eq!(a.hit(x, y), Hit::Cancel);
        assert_eq!(a.focus_stops(), [Stop::Cancel]);
    }

    #[test]
    fn 解除安裝沒有取消() {
        let mut a = app(Mode::Uninstall, false);
        drop_in(&mut a);
        run(&mut a, 1.5);
        assert!(a.undo_ready(), "倒數中");
        assert!(!a.cancel_ready());
        run(&mut a, 4.0);
        assert!(a.working, "真正開始之後");
        assert!(!a.cancel_ready());
        assert!(!a.creeping());
    }

    #[test]
    fn 安裝中按_enter_要先移到取消才有作用() {
        for key in [App::enter as fn(&mut App), App::space] {
            let mut a = installing();
            key(&mut a);
            assert!(a.actions.is_empty() && !a.quit);
            a.tab(false);
            assert_eq!(a.focus, Some(Stop::Cancel));
            key(&mut a);
            assert_eq!(a.actions, vec![Action::Cancel]);
            assert_eq!(a.focus, None);
            assert!(!a.quit);
        }
    }

    #[test]
    fn 收到結果之後沒有取消() {
        let mut a = installing();
        a.tab(false);
        a.work_done(Outcome::Cancelled);
        assert!(!a.cancel_ready());
        assert_eq!(a.focus, None);
        assert!(!a.creeping());
    }

    #[test]
    fn 進度條等待時緩慢前進() {
        let mut a = installing();
        a.work_progress(0.4);
        for _ in 0..4 {
            a.creep(0.1);
        }
        assert_eq!(drag(&a).bar.target, 0.4);
        creep_for(&mut a, 10);
        assert!(drag(&a).bar.target > 0.4);
        creep_for(&mut a, 600);
        assert!(drag(&a).bar.target <= 0.4 + 0.59 * 0.3);
    }

    #[test]
    fn 進度條不會超過百分之九十九也不會後退() {
        let mut a = installing();
        a.work_progress(0.98);
        creep_for(&mut a, 600);
        assert!(drag(&a).bar.target < 0.99);

        let mut a = installing();
        a.work_progress(0.4);
        creep_for(&mut a, 20);
        let before = drag(&a).bar.target;
        assert!(before > 0.41);
        a.work_progress(0.41);
        assert_eq!(drag(&a).bar.target, before);
    }

    #[test]
    fn 取消之後進度條停住() {
        let mut a = installing();
        a.work_progress(0.4);
        click_cancel(&mut a);
        assert!(!a.creeping());
        creep_for(&mut a, 20);
        assert_eq!(drag(&a).bar.target, 0.4);
    }

    #[test]
    fn 等待期間畫面可以休眠() {
        let mut a = installing();
        run(&mut a, 3.0);
        assert!(!a.animating());
        assert!(a.creeping());
    }

    /// 以 0.1 秒為單位等待 `tenths` 次。
    fn idle(a: &mut App, tenths: u32) {
        for _ in 0..tenths {
            a.hint_tick(0.1);
        }
    }

    /// 四角附近沒有可以按的東西。
    const BLANK: (f32, f32) = (20.0, 200.0);

    #[test]
    fn 停了四秒才出現說明() {
        let mut a = app(Mode::Install, false);
        for step in [1.0, 1.0, 1.0, 0.9] {
            a.hint_tick(step);
        }
        assert_eq!(a.hint.target, 0.0);
        a.hint_tick(0.1);
        assert_eq!(a.hint.target, 1.0);
    }

    #[test]
    fn 按鍵和按下滑鼠會重新計時() {
        let mouse: fn(&mut App) = |a| {
            assert_eq!(a.hit(BLANK.0, BLANK.1), Hit::None);
            a.mouse_down(BLANK.0, BLANK.1);
            a.mouse_up(BLANK.0, BLANK.1, false);
        };
        for press in [mouse, App::restart_hint_wait] {
            let mut a = app(Mode::Install, false);
            a.hint_tick(1.0);
            a.hint_tick(1.0);
            a.hint_tick(1.0);
            press(&mut a);
            a.hint_tick(1.0);
            a.hint_tick(1.0);
            a.mouse_move(BLANK.0 + 30.0, BLANK.1);
            a.hint_tick(1.0);
            assert_eq!(a.hint.target, 0.0);
            a.hint_tick(1.0);
            assert_eq!(a.hint.target, 1.0);
        }
    }

    #[test]
    fn 按一下圖示立即出現說明() {
        let mut a = app(Mode::Install, false);
        a.mouse_down(HOME.0, HOME.1);
        a.mouse_up(HOME.0, HOME.1, false);
        assert_eq!(a.hint.target, 1.0);
        assert!(a.actions.is_empty());
        run(&mut a, 2.0);
        assert_eq!(a.hint.target, 1.0);
    }

    #[test]
    fn 開始拖曳時說明消失() {
        let mut a = app(Mode::Install, false);
        idle(&mut a, 41);
        a.mouse_down(HOME.0, HOME.1);
        assert_eq!(a.hint.target, 1.0);
        a.mouse_move(HOME.0 + 3.0, HOME.1);
        assert_eq!(a.hint.target, 1.0);
        a.mouse_move(HOME.0 + 5.0, HOME.1);
        assert_eq!(a.hint.target, 0.0);
        a.mouse_up(HOME.0 + 5.0, HOME.1, false);
        assert_eq!(a.hint.target, 0.0);
        run(&mut a, 2.0);
        idle(&mut a, 39);
        assert_eq!(a.hint.target, 0.0);
        idle(&mut a, 2);
        assert_eq!(a.hint.target, 1.0);
    }

    #[test]
    fn 不會顯示說明的情況() {
        let mut denied = app(Mode::Install, false);
        denied.shot_denied();
        let mut picking = app(Mode::Install, false);
        picking.request_pick();
        let mut working = app(Mode::Install, false);
        drop_in(&mut working);
        let mut result = app(Mode::Install, false);
        result.show_result(&Outcome::Cancelled);
        let mut change = app(Mode::Install, false);
        change.tab(false);
        assert_eq!(change.focus, Some(Stop::Change));
        let uninstall = app(Mode::Uninstall, false);
        for mut a in [uninstall, denied, picking, working, result, change] {
            assert!(!a.hint_waiting());
            idle(&mut a, 100);
            assert_eq!(a.hint.target, 0.0);
        }
    }

    #[test]
    fn 焦點移到變更時說明消失() {
        let mut a = app(Mode::Install, false);
        idle(&mut a, 41);
        a.tab(false);
        assert_eq!(a.focus, Some(Stop::Change));
        assert_eq!(a.hint.target, 0.0);
    }

    #[test]
    fn 顯示說明時按_enter_開始安裝() {
        let mut a = app(Mode::Install, false);
        idle(&mut a, 41);
        a.enter();
        assert_eq!(a.actions, vec![Action::Start]);
        assert_eq!(a.hint.target, 0.0);
    }

    #[test]
    fn 等待說明期間畫面可以休眠() {
        let mut a = app(Mode::Install, false);
        assert!(a.hint_waiting());
        assert!(!a.animating());
        idle(&mut a, 41);
        run(&mut a, 2.0);
        assert!(!a.hint_waiting());
        assert!(!a.animating());
    }

    /// 以 60 fps 往前走 `secs` 秒（不真的睡）。
    fn run(a: &mut App, secs: f32) {
        for _ in 0..(secs * 60.0).round() as u32 {
            a.advance(1.0 / 60.0);
        }
    }

    fn starts(a: &App) -> usize {
        a.actions.iter().filter(|x| **x == Action::Start).count()
    }

    fn drag(a: &App) -> &Drag {
        match &a.page {
            Page::Drag(d) => d,
            Page::Info(_) => panic!("不是拖曳頁"),
        }
    }

    /// 目前使用者、整台電腦、整台電腦而且畫面已經有系統管理員權限。
    fn uninstall_variants() -> [App; 3] {
        let mut elevated = app_uninstall_machine();
        elevated.s.elevated = true;
        [
            app(Mode::Uninstall, false),
            app_uninstall_machine(),
            elevated,
        ]
    }

    /// 移到圖示後以 `key` 開始解除安裝，目前使用者和整台電腦各驗證一次。
    fn start_from_icon(key: fn(&mut App)) {
        let mut a = app(Mode::Uninstall, false);
        a.tab(false);
        assert_eq!(a.focus, Some(Stop::AppIcon));
        key(&mut a);
        assert_eq!(a.actions, [Action::Check(a.check_gen)]);
        assert_eq!(a.focus, None);
        run(&mut a, 3.9);
        assert_eq!(starts(&a), 0, "不到 4 秒不能開始");
        run(&mut a, 0.3);
        assert_eq!(starts(&a), 1);

        for elevated in [false, true] {
            let mut a = app_uninstall_machine();
            a.s.elevated = elevated;
            a.tab(false);
            key(&mut a);
            assert_eq!(a.actions, [Action::Start], "{elevated}");
            assert!(a.waiting && drag(&a).grace.is_none(), "{elevated}");
            assert_eq!(a.focus, None);
        }
    }

    #[test]
    fn 解除安裝_沒有焦點時按_enter_和空白鍵都沒有作用() {
        for mut a in uninstall_variants() {
            for _ in 0..20 {
                a.enter();
                a.space();
            }
            run(&mut a, 5.0);
            assert_eq!(drag(&a).phase, Phase::Idle);
            assert!(a.actions.is_empty() && !a.working);
        }
    }

    #[test]
    fn 解除安裝_移到圖示後按_enter_開始() {
        start_from_icon(App::enter);
    }

    #[test]
    fn 解除安裝_移到圖示後按空白鍵開始() {
        start_from_icon(App::space);
    }

    #[test]
    fn 解除安裝_shift_tab_也移到圖示() {
        for mut a in uninstall_variants() {
            assert_eq!(a.focus_stops(), [Stop::AppIcon]);
            for back in [true, true, false, false, true] {
                a.tab(back);
                assert_eq!(a.focus, Some(Stop::AppIcon), "{back}");
            }
        }
    }

    #[test]
    fn 解除安裝_開始之後再按_enter_不會復原() {
        let mut a = app(Mode::Uninstall, false);
        a.tab(false);
        a.enter();
        run(&mut a, 1.0);
        assert!(a.undo_ready(), "「復原」應該已經出現");
        a.enter();
        a.space();
        assert_eq!(a.focus, None);
        assert!(drag(&a).grace.is_some());
        run(&mut a, 3.5);
        assert_eq!(starts(&a), 1);
    }

    #[test]
    fn 解除安裝_復原之後要重新移動焦點() {
        let mut a = app(Mode::Uninstall, false);
        a.tab(false);
        a.enter();
        run(&mut a, 1.0);
        a.tab(false);
        a.enter();
        assert!(drag(&a).grace.is_none());
        assert_eq!(a.focus, None);
        run(&mut a, 1.0);
        assert_eq!(drag(&a).phase, Phase::Idle);
        a.actions.clear();
        a.enter();
        a.space();
        assert!(a.actions.is_empty());
        assert_eq!(drag(&a).phase, Phase::Idle);
        a.tab(false);
        a.enter();
        assert_eq!(a.actions, [Action::Check(a.check_gen)]);
        assert!(drag(&a).grace.is_some());
    }

    #[test]
    fn 解除安裝_彈回原位的期間不能移到圖示() {
        let mut a = app(Mode::Uninstall, false);
        a.mouse_down(HOME.0, HOME.1);
        a.mouse_move(HOME.0 + 80.0, HOME.1);
        a.mouse_up(HOME.0 + 80.0, HOME.1, false);
        assert_eq!(drag(&a).phase, Phase::Returning);
        for back in [false, true] {
            a.tab(back);
            assert_eq!(a.focus, None, "{back}");
        }
        a.enter();
        a.space();
        assert!(a.actions.is_empty());
        run(&mut a, 2.0);
        assert_eq!(drag(&a).phase, Phase::Idle);
        a.tab(false);
        assert_eq!(a.focus, Some(Stop::AppIcon));
    }

    #[test]
    fn 解除安裝_按否之後按_enter_沒有作用() {
        let mut a = app_uninstall_machine();
        a.tab(false);
        a.enter();
        a.work_done(Outcome::ElevationDenied);
        a.actions.clear();
        // 換頁期間和換頁結束之後都不能開始
        for secs in [0.0, 1.0] {
            run(&mut a, secs);
            a.enter();
            a.space();
            assert_eq!(a.focus, None);
            assert!(a.actions.is_empty(), "{secs}");
        }
        assert_eq!(drag(&a).phase, Phase::Idle);
    }

    #[test]
    fn 滑鼠按下時清除圖示的焦點() {
        let blank = (20.0, 300.0);
        let mut a = app(Mode::Uninstall, false);
        assert_eq!(a.hit(blank.0, blank.1), Hit::None);
        a.tab(false);
        a.mouse_down(blank.0, blank.1);
        a.mouse_up(blank.0, blank.1, false);
        assert_eq!(a.focus, None);
        a.enter();
        a.space();
        assert!(a.actions.is_empty());

        a.tab(false);
        a.clear_focus();
        a.enter();
        a.space();
        assert!(a.actions.is_empty());
    }

    #[test]
    fn 安裝_沒有焦點時按_enter_仍然開始() {
        let mut a = app(Mode::Install, false);
        a.enter();
        assert_eq!(a.actions, [Action::Start]);
        assert_eq!(drag(&a).phase, Phase::Absorbing);
    }

    fn click_undo(a: &mut App) {
        let r = a.undo_rect();
        let (x, y) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
        assert_eq!(a.hit(x, y), Hit::Button(0), "按鈕應該點得到");
        a.mouse_down(x, y);
        a.mouse_up(x, y, false);
    }

    #[test]
    fn 解除安裝收下後要滿四秒才開始() {
        for reduced in [false, true] {
            let mut a = app(Mode::Uninstall, reduced);
            drop_in(&mut a);
            assert_eq!(starts(&a), 0, "收下的當下不能開始");
            run(&mut a, 3.9);
            assert_eq!(starts(&a), 0, "不到 4 秒不能開始（reduced={reduced}）");
            run(&mut a, 0.3);
            assert_eq!(starts(&a), 1, "過了 4 秒要剛好一個（reduced={reduced}）");
            run(&mut a, 3.0);
            assert_eq!(starts(&a), 1, "不能重複開始（reduced={reduced}）");
        }
    }

    #[test]
    fn 倒數中按復原不會開始而且能再拖一次() {
        let mut a = app(Mode::Uninstall, false);
        drop_in(&mut a);
        run(&mut a, 1.0);
        click_undo(&mut a);
        run(&mut a, 0.075);
        let peak = drag(&a).spit.x;
        assert!(
            peak > 1.06 && peak < 1.1,
            "回收筒很快鼓到跟滑鼠移上去差不多大：{peak}"
        );
        run(&mut a, 0.6);
        assert!(drag(&a).spit.at_rest(0.002), "半秒多就停好");
        run(&mut a, 6.0);
        assert_eq!(starts(&a), 0, "按了復原永遠不能開始");
        assert!(!a.working);
        assert_eq!(drag(&a).phase, Phase::Idle, "回到可以再拖的拖曳頁");
        assert_eq!(a.hit(HOME.0, HOME.1), Hit::AppIcon);
        assert!(!drag(&a).absorbed, "回收筒換回空的");

        // 再拖一次要從頭倒數
        drop_in(&mut a);
        run(&mut a, 3.9);
        assert_eq!(starts(&a), 0, "又要等滿 4 秒");
        run(&mut a, 0.3);
        assert_eq!(starts(&a), 1);
    }

    #[test]
    fn 用鍵盤也能按復原() {
        let mut a = app(Mode::Uninstall, false);
        drop_in(&mut a);
        run(&mut a, 1.0);
        a.enter();
        assert!(drag(&a).grace.is_some(), "沒移焦點時 Enter 不能按下復原");
        a.tab(false);
        a.space();
        assert!(drag(&a).grace.is_none());
        run(&mut a, 6.0);
        assert_eq!(starts(&a), 0);
        assert_eq!(drag(&a).phase, Phase::Idle);
    }

    #[test]
    fn 復原_兩個方向都停在復原() {
        for first in [false, true] {
            let mut a = app(Mode::Uninstall, false);
            drop_in(&mut a);
            run(&mut a, 1.0);
            for back in [first, false, false, true, true] {
                a.tab(back);
                assert_eq!(a.focus, Some(Stop::Undo), "{first} {back}");
            }
        }
    }

    #[test]
    fn 倒數中關閉直接關而且關閉鈕不變暗() {
        let mut a = app(Mode::Uninstall, false);
        drop_in(&mut a);
        run(&mut a, 1.0);
        assert!(!a.close_disabled());
        a.request_close();
        assert!(a.quit, "倒數中關閉要真的關");
        assert_eq!(starts(&a), 0);
    }

    #[test]
    fn 開始之後關閉鈕變暗而且關不掉() {
        let mut a = app(Mode::Uninstall, false);
        drop_in(&mut a);
        run(&mut a, 4.2);
        assert_eq!(starts(&a), 1);
        assert!(a.close_disabled());
        a.request_close();
        assert!(!a.quit);
    }

    fn checks(a: &App) -> Vec<u32> {
        a.actions
            .iter()
            .filter_map(|x| match x {
                Action::Check(g) => Some(*g),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn 倒數一開始就先查有沒有程式開著() {
        let mut a = app(Mode::Uninstall, false);
        drop_in(&mut a);
        assert_eq!(checks(&a).len(), 1, "收下的當下就要查");
        assert_eq!(starts(&a), 0);

        let mut i = app(Mode::Install, false);
        drop_in(&mut i);
        assert!(checks(&i).is_empty(), "安裝不用查");
    }

    #[test]
    fn 倒數中查到程式開著就不開始而且直接講() {
        for reduced in [false, true] {
            let mut a = app(Mode::Uninstall, reduced);
            drop_in(&mut a);
            let g = checks(&a)[0];
            run(&mut a, 0.1);
            a.in_use_found(g, busy(&["Haze"]));
            assert!(drag(&a).grace.is_none(), "倒數停掉");
            run(&mut a, 1.5);
            assert!(
                matches!(&a.page, Page::Info(_)),
                "不用等滿 4 秒就換頁（reduced={reduced}）"
            );
            assert_eq!(a.result, Some(Outcome::UninstallInUse(busy(&["Haze"]))));
            run(&mut a, 4.0);
            assert_eq!(starts(&a), 0, "永遠不能開始拆");
            assert!(!a.working);
        }
    }

    #[test]
    fn 查到沒有程式開著就照常倒數() {
        let mut a = app(Mode::Uninstall, false);
        drop_in(&mut a);
        let g = checks(&a)[0];
        a.in_use_found(g, Vec::new());
        run(&mut a, 4.2);
        assert_eq!(starts(&a), 1);
    }

    #[test]
    fn 復原之後或倒數完才回來的結果不理() {
        // 按了復原：舊的結果不能把再拖一次的倒數停掉
        let mut a = app(Mode::Uninstall, false);
        drop_in(&mut a);
        let old = checks(&a)[0];
        run(&mut a, 1.0);
        click_undo(&mut a);
        run(&mut a, 1.0);
        a.in_use_found(old, busy(&["Haze"]));
        assert_eq!(drag(&a).phase, Phase::Idle);
        assert!(drag(&a).done.is_none());
        drop_in(&mut a);
        a.in_use_found(old, busy(&["Haze"]));
        assert!(drag(&a).grace.is_some(), "上一次倒數的結果不算");
        run(&mut a, 4.2);
        assert_eq!(starts(&a), 1);

        // 倒數完已經開始拆：交給核心自己查，畫面不能改口
        let mut b = app(Mode::Uninstall, false);
        drop_in(&mut b);
        let g = checks(&b)[0];
        run(&mut b, 4.2);
        assert_eq!(starts(&b), 1);
        b.in_use_found(g, busy(&["Haze"]));
        assert!(b.result.is_none());
        assert!(drag(&b).done.is_none());
    }

    #[test]
    fn 只有最上面那條可以拖動視窗() {
        let a = app(Mode::Install, false);
        assert!(a.drags_window(W / 2.0, 10.0), "上面中間可以拖");
        assert!(a.drags_window(20.0, DRAG_BAR - 1.0));
        assert!(!a.drags_window(CLOSE.0, CLOSE.1), "關閉鈕不是拖動");
        assert!(
            !a.drags_window(W / 2.0, DRAG_BAR + 1.0),
            "下面的空白處不能拖"
        );
        assert!(!a.drags_window(W / 2.0, H - 10.0));
        assert!(!a.drags_window(HOME.0, HOME.1), "圖示是拖圖示，不是拖視窗");
    }

    #[test]
    fn 安裝收下後馬上開始() {
        let mut a = app(Mode::Install, false);
        drop_in(&mut a);
        assert_eq!(starts(&a), 1);
        assert!(a.working);
        assert!(drag(&a).grace.is_none());
    }

    #[test]
    fn 解除安裝的進度對到百分之二十五到一百() {
        let mut a = app(Mode::Uninstall, false);
        drop_in(&mut a);
        run(&mut a, 4.2);
        a.work_progress(0.0);
        assert!((drag(&a).bar.target - 0.25).abs() < 1e-6);
        a.work_progress(1.0);
        assert!((drag(&a).bar.target - 1.0).abs() < 1e-6);
    }

    #[test]
    fn 倒數時進度條從零跑到百分之二十五() {
        let mut a = app(Mode::Uninstall, false);
        drop_in(&mut a);
        run(&mut a, 2.0);
        let mid = drag(&a).bar.x;
        assert!(mid > 0.05 && mid < 0.25, "倒數中途在 0 和 25% 之間：{mid}");
        run(&mut a, 2.3);
        assert!((drag(&a).bar.target - 0.25).abs() < 1e-6);
    }

    // ---------- 062：升級、重新安裝、降版警告、撞名 ----------

    fn conflict(existing: &str, proposed: Option<&str>) -> Option<ConflictPrompt> {
        Some(ConflictPrompt {
            existing: existing.into(),
            proposed: proposed.map(str::to_string),
            proposed_path: proposed.map(|p| format!(r"C:\t\Programs\{p}")),
        })
    }

    fn click_button(a: &mut App, n: usize) {
        let r = {
            let Page::Info(i) = &a.page else {
                panic!("不是結果頁");
            };
            let l = a.info_layout(i);
            *l.buttons.get(n).expect("沒有這顆按鈕")
        };
        let (x, y) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
        assert_eq!(a.hit(x, y), Hit::Button(n), "按鈕應該點得到");
        a.mouse_down(x, y);
        a.mouse_up(x, y, false);
    }

    #[test]
    fn 第一次安裝_沒有版本標籤也沒有警告() {
        let a = app_with(InstallKind::Fresh, "0.2.0", None);
        assert_eq!(a.version_labels(), None);
        assert_eq!(a.downgrade_warning(), None);
    }

    #[test]
    fn 升級_兩欄寫版本() {
        let a = app_with(
            InstallKind::Upgrade {
                from: "0.2.0".into(),
            },
            "0.3.0",
            None,
        );
        assert_eq!(
            a.version_labels(),
            Some(("0.3.0".to_string(), "已安裝 0.2.0".to_string()))
        );
        assert_eq!(a.downgrade_warning(), None);
    }

    #[test]
    fn 有版本文字時進度往下移() {
        let a = app_with(
            InstallKind::Upgrade {
                from: "0.2.0".into(),
            },
            "0.3.0",
            None,
        );
        assert_eq!(a.progress_y(), 322.0);
        let a = app_with(InstallKind::Fresh, "0.2.0", None);
        assert_eq!(a.progress_y(), 306.0);
        let a = app(Mode::Uninstall, false);
        assert_eq!(a.progress_y(), 306.0);
    }

    #[test]
    fn 比不出新舊_兩欄寫版本不警告() {
        let a = app_with(
            InstallKind::Unordered {
                from: "0.2.0".into(),
            },
            "build 7",
            None,
        );
        assert_eq!(
            a.version_labels(),
            Some(("build 7".to_string(), "已安裝 0.2.0".to_string()))
        );
        assert_eq!(a.downgrade_warning(), None);
    }

    #[test]
    fn 重新安裝_兩欄同一版() {
        let a = app_with(
            InstallKind::Reinstall {
                from: "0.2.0".into(),
            },
            "0.2.0",
            None,
        );
        assert_eq!(
            a.version_labels(),
            Some(("0.2.0".to_string(), "已安裝 0.2.0".to_string()))
        );
        assert_eq!(a.downgrade_warning(), None);
    }

    #[test]
    fn 降版_有警告() {
        let a = app_with(
            InstallKind::Downgrade {
                from: "0.2.0".into(),
            },
            "0.1.0",
            None,
        );
        assert_eq!(
            a.downgrade_warning(),
            Some("安裝後會以 0.1.0 取代較新的版本 0.2.0。".to_string())
        );
    }

    #[test]
    fn 進度文字照種類換動詞() {
        let fresh = app_with(InstallKind::Fresh, "0.2.0", None);
        assert_eq!(fresh.progress_text(), "正在安裝「Haze」…");
        let up = app_with(
            InstallKind::Upgrade {
                from: "0.2.0".into(),
            },
            "0.3.0",
            None,
        );
        assert_eq!(up.progress_text(), "正在更新「Haze」…");
        let unordered = app_with(
            InstallKind::Unordered {
                from: "0.2.0".into(),
            },
            "build 7",
            None,
        );
        assert_eq!(unordered.progress_text(), "正在安裝「Haze」…");
        let reinstall = app_with(
            InstallKind::Reinstall {
                from: "0.2.0".into(),
            },
            "0.2.0",
            None,
        );
        assert_eq!(reinstall.progress_text(), "正在重新安裝「Haze」…");
        let downgrade = app_with(
            InstallKind::Downgrade {
                from: "0.2.0".into(),
            },
            "0.1.0",
            None,
        );
        assert_eq!(downgrade.progress_text(), "正在安裝「Haze」…");
        let uninstall = app(Mode::Uninstall, false);
        assert_eq!(uninstall.progress_text(), "正在解除安裝「Haze」…");
    }

    #[test]
    fn 取消中的進度文字() {
        let mut a = app_with(
            InstallKind::Upgrade {
                from: "0.2.0".into(),
            },
            "0.3.0",
            None,
        );
        drop_in(&mut a);
        a.request_close();
        assert_eq!(a.progress_text(), "正在取消…");
    }

    #[test]
    fn 完成頁標題照種類() {
        let cases = [
            (InstallKind::Fresh, "0.2.0", "已安裝「Haze」"),
            (
                InstallKind::Upgrade {
                    from: "0.2.0".into(),
                },
                "0.3.0",
                "已更新「Haze」",
            ),
            (
                InstallKind::Unordered {
                    from: "0.2.0".into(),
                },
                "build 7",
                "已安裝「Haze」build 7",
            ),
            (
                InstallKind::Reinstall {
                    from: "0.2.0".into(),
                },
                "0.2.0",
                "已重新安裝「Haze」",
            ),
            (
                InstallKind::Downgrade {
                    from: "0.2.0".into(),
                },
                "0.1.0",
                "已安裝「Haze」0.1.0",
            ),
        ];
        for (kind, new_version, title) in cases {
            let a = app_with(kind, new_version, None);
            let i = a.info_for(&Outcome::Installed {
                kept: vec![],
                left_behind: false,
                desktop_shortcut: false,
            });
            assert_eq!(i.title, title);
            assert_eq!(i.msg, "");
            assert!(i.lines.is_empty());
            let buttons: Vec<(&str, Act, bool)> = i
                .buttons
                .iter()
                .map(|b| (b.label.as_str(), b.act, b.primary))
                .collect();
            assert_eq!(
                buttons,
                vec![
                    ("關閉", Act::Done, false),
                    ("開啟「Haze」", Act::OpenApp, true),
                ]
            );
        }
    }

    #[test]
    fn 完成頁_只有暫存檔刪不掉() {
        let a = app_with(
            InstallKind::Upgrade {
                from: "0.2.0".into(),
            },
            "0.3.0",
            None,
        );
        let i = a.info_for(&Outcome::Installed {
            kept: vec![],
            left_behind: true,
            desktop_shortcut: false,
        });
        assert_eq!(
            i.msg,
            "部分暫存檔案無法刪除，下次執行安裝程式時會再試一次。"
        );
        assert!(i.lines.is_empty());
        assert_eq!(i.buttons.len(), 2);
        assert_eq!(i.buttons[0].label, "關閉");
        assert_eq!(i.buttons[1].label, "開啟「Haze」");
        assert!(i.buttons[1].primary);
    }

    #[test]
    fn 完成頁_有保留的檔案() {
        let a = app_with(
            InstallKind::Upgrade {
                from: "0.2.0".into(),
            },
            "0.3.0",
            None,
        );
        let kept = vec!["a.txt".to_string(), r"sub\b.txt".to_string()];
        let i = a.info_for(&Outcome::Installed {
            kept: kept.iter().cloned().map(Item::Path).collect(),
            left_behind: false,
            desktop_shortcut: false,
        });
        assert_eq!(i.msg, "下列檔案在安裝後有變更，已重新命名並保留：");
        assert_eq!(i.lines, kept);
        let buttons: Vec<(&str, Act, bool)> = i
            .buttons
            .iter()
            .map(|b| (b.label.as_str(), b.act, b.primary))
            .collect();
        assert_eq!(
            buttons,
            vec![
                ("在檔案總管中顯示", Act::OpenFolder, false),
                ("關閉", Act::Done, false),
                ("開啟「Haze」", Act::OpenApp, true),
            ]
        );
    }

    #[test]
    fn 開啟按鈕_名稱短時寫出名稱() {
        let a = app_with(InstallKind::Fresh, "0.2.0", None);
        assert_eq!(a.open_label(&[]), "開啟「Haze」");
    }

    #[test]
    fn 開啟按鈕_名稱太長時用固定文字() {
        let mut a = app_with(InstallKind::Fresh, "0.2.0", None);
        a.s.name = "Haze Professional Edition for Workgroups".into();
        assert_eq!(a.open_label(&[]), "開啟應用程式");
    }

    #[test]
    fn 開啟按鈕_三個按鈕都在視窗內() {
        let mut a = app_with(
            InstallKind::Upgrade {
                from: "0.2.0".into(),
            },
            "0.3.0",
            None,
        );
        a.s.name = "DewTest Upgrade".into();
        let i = a.info_for(&Outcome::Installed {
            kept: vec![Item::Path("a.txt".to_string())],
            left_behind: false,
            desktop_shortcut: false,
        });
        assert_eq!(i.buttons.len(), 3);
        let l = a.info_layout(&i);
        assert_eq!(l.buttons.len(), 3);
        let left = l.buttons.iter().map(|r| r.left).fold(f32::MAX, f32::min);
        let right = l.buttons.iter().map(|r| r.right).fold(f32::MIN, f32::max);
        assert!(left >= 32.0, "left = {left}");
        assert!(right <= W - 32.0, "right = {right}");
    }

    #[test]
    fn 完成頁_兩者都有() {
        let a = app_with(
            InstallKind::Upgrade {
                from: "0.2.0".into(),
            },
            "0.3.0",
            None,
        );
        let kept = vec!["a.txt".to_string()];
        let i = a.info_for(&Outcome::Installed {
            kept: kept.iter().cloned().map(Item::Path).collect(),
            left_behind: true,
            desktop_shortcut: false,
        });
        assert_eq!(
            i.msg,
            "部分暫存檔案無法刪除，下次執行安裝程式時會再試一次。下列檔案在安裝後有變更，已重新命名並保留："
        );
        assert_eq!(i.lines, kept);
        assert_eq!(i.buttons.len(), 3);
        assert_eq!(i.buttons[0].label, "在檔案總管中顯示");
        assert_eq!(i.buttons[1].label, "關閉");
        assert_eq!(i.buttons[2].label, "開啟「Haze」");
        assert!(i.buttons[2].primary);
    }

    #[test]
    fn 失敗和取消的標題照種類換動詞() {
        let cases = [
            (
                InstallKind::Upgrade {
                    from: "0.2.0".into(),
                },
                "0.3.0",
                "更新",
            ),
            (
                InstallKind::Reinstall {
                    from: "0.2.0".into(),
                },
                "0.2.0",
                "重新安裝",
            ),
        ];
        for (kind, new_version, verb) in cases {
            let a = app_with(kind, new_version, None);
            let i = a.info_for(&Outcome::InstallRolledBack(Cause::Other));
            assert_eq!(i.title, format!("無法{verb}「Haze」"));
            assert_eq!(i.msg, "所有變更都已還原。");
            let i = a.info_for(&Outcome::InstallIncomplete(vec![Item::Path("x".into())]));
            assert_eq!(i.title, format!("無法{verb}「Haze」"));
            assert_eq!(i.msg, "下列項目無法移除，下次執行安裝程式時會再試一次。");
            let i = a.info_for(&Outcome::Cancelled);
            assert_eq!(i.title, format!("已取消{verb}「Haze」"));
            assert_eq!(i.msg, "未變更任何項目。");
        }
    }

    #[test]
    fn 第一次安裝取消_說沒有安裝任何東西() {
        let a = app_with(InstallKind::Fresh, "0.2.0", None);
        let i = a.info_for(&Outcome::Cancelled);
        assert_eq!(i.title, "已取消安裝「Haze」");
        assert_eq!(i.msg, "未安裝任何項目。");
    }

    #[test]
    fn 撞名_放開後先問不開始() {
        let mut a = app_with(
            InstallKind::Fresh,
            "0.2.0",
            conflict("Haze", Some("Haze 2")),
        );
        drop_in(&mut a);
        run(&mut a, 1.0);
        let Page::Info(i) = &a.page else {
            panic!("應該換到詢問頁");
        };
        assert_eq!(i.title, "已有名為「Haze」的資料夾");
        assert_eq!(i.msg, "此資料夾不是由「Haze」安裝的，不會變更其中的檔案。");
        let buttons: Vec<(&str, bool)> = i
            .buttons
            .iter()
            .map(|b| (b.label.as_str(), b.primary))
            .collect();
        assert_eq!(buttons, vec![("取消", false), ("安裝到「Haze 2」", true)]);
        assert_eq!(starts(&a), 0);
        assert!(!a.working);
    }

    #[test]
    fn 撞名_按安裝到_先換位置再開始() {
        let mut a = app_with(
            InstallKind::Fresh,
            "0.2.0",
            conflict("Haze", Some("Haze 2")),
        );
        drop_in(&mut a);
        run(&mut a, 1.0);
        click_button(&mut a, 1);
        let up = a
            .actions
            .iter()
            .position(|x| *x == Action::UseProposed)
            .expect("要先送 UseProposed");
        let start = a
            .actions
            .iter()
            .position(|x| *x == Action::Start)
            .expect("要送 Start");
        assert!(up < start, "UseProposed 要在 Start 前面");
        assert_eq!(a.actions.iter().filter(|x| **x == Action::Start).count(), 1);
        assert_eq!(a.s.install_path, r"C:\t\Programs\Haze 2");
        assert!(a.working);
        let d = drag(&a);
        assert_eq!(d.phase, Phase::Working);
        assert!(d.absorbed);
        assert_eq!(d.ghost.x, 0.16);
        assert_eq!(d.ghost.target, 0.16);
        assert!((d.bar_vis.target - 1.0).abs() < 1e-6);
    }

    #[test]
    fn 撞名_按取消_回到拖曳頁再拖會再問() {
        let mut a = app_with(
            InstallKind::Fresh,
            "0.2.0",
            conflict("Haze", Some("Haze 2")),
        );
        drop_in(&mut a);
        run(&mut a, 1.0);
        click_button(&mut a, 0);
        assert_eq!(starts(&a), 0);
        assert!(!a.working);
        assert_eq!(drag(&a).phase, Phase::Idle);
        // 換頁淡完才能再拖
        run(&mut a, 1.0);
        drop_in(&mut a);
        run(&mut a, 1.0);
        let Page::Info(i) = &a.page else {
            panic!("應該再問一次");
        };
        assert_eq!(i.title, "已有名為「Haze」的資料夾");
        assert_eq!(starts(&a), 0);
    }

    #[test]
    fn 撞名_找不到名稱_說無法安裝() {
        let mut a = app_with(InstallKind::Fresh, "0.2.0", conflict("Haze", None));
        drop_in(&mut a);
        run(&mut a, 1.0);
        let Page::Info(i) = &a.page else {
            panic!("應該換到無法安裝的頁面");
        };
        assert_eq!(i.title, "無法安裝「Haze」");
        assert_eq!(
            i.msg,
            "安裝位置已有名為「Haze」的資料夾，替代的名稱也都已使用。未安裝任何項目。"
        );
        assert_eq!(i.buttons.len(), 1);
        assert_eq!(i.buttons[0].label, "關閉");
        assert!(i.buttons[0].primary);
        assert_eq!(starts(&a), 0);
    }

    #[test]
    fn 撞名_詢問頁按關閉鈕直接關() {
        let mut a = app_with(
            InstallKind::Fresh,
            "0.2.0",
            conflict("Haze", Some("Haze 2")),
        );
        drop_in(&mut a);
        run(&mut a, 1.0);
        a.request_close();
        assert!(a.quit);
        assert!(!a.actions.contains(&Action::Cancel));
    }

    #[test]
    fn 升級不問撞名_放開馬上開始() {
        let mut a = app_with(
            InstallKind::Upgrade {
                from: "0.2.0".into(),
            },
            "0.3.0",
            None,
        );
        drop_in(&mut a);
        assert_eq!(starts(&a), 1);
    }

    // ---------- 096：範圍的勾選框、等待權限、新的結果頁 ----------

    fn switchable(
        machine: bool,
        other_path: &str,
        other_conflict: Option<ConflictPrompt>,
    ) -> ScopeOption {
        ScopeOption {
            machine,
            enabled: true,
            other: Some(ScopeTarget {
                install_path: other_path.into(),
                conflict: other_conflict,
            }),
        }
    }

    #[test]
    fn 勾選框_沒有範圍時不畫也點不到() {
        let a = app(Mode::Install, false);
        assert!(a.s.scope.is_none());
        let (x, y) = scope_center(&a);
        assert_ne!(a.hit(x, y), Hit::Scope);
    }

    #[test]
    fn 勾選框_可以切換() {
        let mut a = app_scope(switchable(false, "C:\\Program Files\\Haze", None));
        let (x, y) = scope_center(&a);
        assert_eq!(a.hit(x, y), Hit::Scope);
        a.toggle_scope();
        assert!(a.s.scope.as_ref().expect("範圍").machine);
        assert!(a.actions.contains(&Action::SetScope(true)));
    }

    #[test]
    fn 勾選框_切換時換上另一個範圍的路徑() {
        let mut a = app_with(
            InstallKind::Fresh,
            "0.2.0",
            conflict("Haze", Some("Haze 2")),
        );
        let old_conflict = a.s.conflict.clone();
        let new_conflict = Some(ConflictPrompt {
            existing: "Haze".into(),
            proposed: Some("Haze 3".into()),
            proposed_path: Some("C:\\Program Files\\Haze 3".into()),
        });
        a.s.scope = Some(switchable(
            false,
            "C:\\Program Files\\Haze",
            new_conflict.clone(),
        ));
        let old_path = a.s.install_path.clone();
        a.toggle_scope();
        assert!(a.s.scope.as_ref().expect("範圍").machine);
        assert_eq!(a.s.install_path, "C:\\Program Files\\Haze");
        assert_eq!(a.s.conflict, new_conflict);
        let other =
            a.s.scope
                .as_ref()
                .expect("範圍")
                .other
                .clone()
                .expect("另一個範圍");
        assert_eq!(other.install_path, old_path);
        assert_eq!(other.conflict, old_conflict);
        assert!(a.actions.contains(&Action::SetScope(true)));

        a.toggle_scope();
        assert!(!a.s.scope.as_ref().expect("範圍").machine);
        assert_eq!(a.s.install_path, old_path);
        assert_eq!(a.s.conflict, old_conflict);
        let other =
            a.s.scope
                .as_ref()
                .expect("範圍")
                .other
                .clone()
                .expect("另一個範圍");
        assert_eq!(other.install_path, "C:\\Program Files\\Haze");
        assert_eq!(other.conflict, new_conflict);
        assert!(a.actions.contains(&Action::SetScope(false)));
    }

    #[test]
    fn 勾選框_灰色時點不到() {
        let mut a = app_scope(ScopeOption {
            machine: true,
            enabled: false,
            other: None,
        });
        let before_path = a.s.install_path.clone();
        let before_conflict = a.s.conflict.clone();
        let before_scope = a.s.scope.clone();
        let (x, y) = scope_center(&a);
        assert_ne!(a.hit(x, y), Hit::Scope);
        a.toggle_scope();
        assert_eq!(a.s.install_path, before_path);
        assert_eq!(a.s.conflict, before_conflict);
        assert_eq!(a.s.scope, before_scope);
        assert!(a.actions.is_empty());
    }

    #[test]
    fn 勾選框_拖曳中點不到() {
        let mut a = app_scope(switchable(false, "C:\\Program Files\\Haze", None));
        let (x, y) = scope_center(&a);
        assert_eq!(a.hit(HOME.0, HOME.1), Hit::AppIcon, "先確認圖示點得到");
        a.mouse_down(HOME.0, HOME.1);
        assert_eq!(drag(&a).phase, Phase::Dragging);
        assert_ne!(a.hit(x, y), Hit::Scope);
    }

    #[test]
    fn 勾選框_在圖示和底下文字之間() {
        let a = app(Mode::Install, false);
        let r = a.scope_rect();
        assert!(
            r.top > TARGET.1 + ICON / 2.0 + 12.0 + 38.0,
            "top = {}",
            r.top
        );
        assert!(r.bottom + 33.0 <= H, "bottom = {}", r.bottom);
    }

    #[test]
    fn 勾選框_滑鼠移上去時目標是一() {
        let mut a = app_scope(switchable(false, "C:\\Program Files\\Haze", None));
        let (x, y) = scope_center(&a);
        a.mouse_move(x, y);
        assert_eq!(a.scope_hot.target, 1.0);
        assert_eq!(a.scope_down.target, 0.0);
    }

    #[test]
    fn 勾選框_按住時兩個目標都是一() {
        let mut a = app_scope(switchable(false, "C:\\Program Files\\Haze", None));
        let (x, y) = scope_center(&a);
        a.mouse_move(x, y);
        a.mouse_down(x, y);
        assert_eq!(a.scope_hot.target, 1.0);
        assert_eq!(a.scope_down.target, 1.0);
    }

    #[test]
    fn 勾選框_移開後目標回到零() {
        let mut a = app_scope(switchable(false, "C:\\Program Files\\Haze", None));
        let (x, y) = scope_center(&a);
        a.mouse_move(x, y);
        a.mouse_leave();
        assert_eq!(a.scope_hot.target, 0.0);
        assert_eq!(a.scope_down.target, 0.0);
    }

    #[test]
    fn 勾選框_灰色時沒有變化() {
        let mut a = app_scope(ScopeOption {
            machine: true,
            enabled: false,
            other: None,
        });
        let (x, y) = scope_center(&a);
        a.mouse_move(x, y);
        a.mouse_down(x, y);
        assert_eq!(a.scope_hot.target, 0.0);
        assert_eq!(a.scope_down.target, 0.0);
    }

    #[test]
    fn 勾選框_滑鼠移上去時要畫動畫() {
        let mut a = app_scope(switchable(false, "C:\\Program Files\\Haze", None));
        let (x, y) = scope_center(&a);
        a.mouse_move(x, y);
        assert!(a.animating());
    }

    #[test]
    fn 勾選框_動畫中移動滑鼠不重設時間() {
        let mut a = app_scope(switchable(false, "C:\\Program Files\\Haze", None));
        a.last_tick = Instant::now() - std::time::Duration::from_millis(50);
        a.scope_hot.target = 1.0;
        a.scope_hot.x = 0.0;
        let before = a.last_tick;
        let (x, y) = scope_center(&a);
        a.mouse_move(x, y);
        assert_eq!(a.last_tick, before);
    }

    #[test]
    fn 顏色_mix_的兩端和中間() {
        let a = rgba(0x000000, 1.0);
        let b = rgba(0xffffff, 1.0);
        let close = |c: D2D1_COLOR_F, want: D2D1_COLOR_F| {
            (c.r - want.r).abs() < 1e-6
                && (c.g - want.g).abs() < 1e-6
                && (c.b - want.b).abs() < 1e-6
                && (c.a - want.a).abs() < 1e-6
        };
        assert!(close(mix(a, b, 0.0), a));
        assert!(close(mix(a, b, 1.0), b));
        let half = D2D1_COLOR_F {
            r: (a.r + b.r) / 2.0,
            g: (a.g + b.g) / 2.0,
            b: (a.b + b.b) / 2.0,
            a: (a.a + b.a) / 2.0,
        };
        assert!(close(mix(a, b, 0.5), half));
        assert!(close(mix(a, b, 2.0), b));
    }

    #[test]
    fn 整台電腦_放進資料夾後等待權限() {
        let mut a = app_scope(switchable(
            true,
            "C:\\Users\\x\\AppData\\Local\\Programs\\Haze",
            None,
        ));
        drop_in(&mut a);
        assert!(a.waiting);
        assert!(a.actions.contains(&Action::Start));
    }

    #[test]
    fn 目前使用者_放進資料夾後不等待() {
        let mut a = app_scope(switchable(false, "C:\\Program Files\\Haze", None));
        drop_in(&mut a);
        assert!(!a.waiting);
        assert!(a.actions.contains(&Action::Start));
    }

    #[test]
    fn 等待中_收到前景就結束等待() {
        let mut a = app(Mode::Install, false);
        a.waiting = true;
        a.elevation_ready();
        assert!(!a.waiting);
    }

    #[test]
    fn 等待中_收到進度就結束等待() {
        let mut a = app(Mode::Install, false);
        a.waiting = true;
        a.work_progress(0.1);
        assert!(!a.waiting);
    }

    #[test]
    fn 按否_回到拖曳頁並顯示說明() {
        let mut a = app_scope(switchable(
            true,
            "C:\\Users\\x\\AppData\\Local\\Programs\\Haze",
            None,
        ));
        drop_in(&mut a);
        assert!(a.working);
        a.work_done(Outcome::ElevationDenied);
        assert!(matches!(&a.page, Page::Drag(_)), "要回到拖曳頁");
        assert_eq!(drag(&a).phase, Phase::Idle);
        assert!(a.denied);
        assert!(!a.working);
        assert!(!a.waiting);
    }

    #[test]
    fn 按否後_切換範圍就清掉說明() {
        let mut a = app_scope(switchable(
            true,
            "C:\\Users\\x\\AppData\\Local\\Programs\\Haze",
            None,
        ));
        drop_in(&mut a);
        a.work_done(Outcome::ElevationDenied);
        assert!(a.denied);
        // 換回拖曳頁的淡入結束後才能再點勾選框
        run(&mut a, 1.0);
        a.toggle_scope();
        assert!(!a.denied);
        assert!(!a.s.scope.as_ref().expect("範圍").machine);
    }

    #[test]
    fn 中途結束_顯示會在下次還原() {
        let mut a = app(Mode::Install, false);
        a.show_result(&Outcome::InstallInterrupted);
        let Page::Info(i) = &a.page else {
            panic!("應該顯示結果頁");
        };
        assert_eq!(i.title, "無法安裝「Haze」");
        assert_eq!(
            i.msg,
            "安裝已中斷。下次執行安裝程式時，會還原未完成的變更。"
        );
        assert_eq!(i.buttons.len(), 1);
        assert_eq!(i.buttons[0].label, "關閉");
        assert!(i.buttons[0].primary);
    }

    #[test]
    fn 沒有啟動_顯示沒有變更() {
        let mut a = app(Mode::Install, false);
        a.show_result(&Outcome::InstallNotStarted);
        let Page::Info(i) = &a.page else {
            panic!("應該顯示結果頁");
        };
        assert_eq!(i.title, "無法安裝「Haze」");
        assert_eq!(i.msg, "未變更任何檔案。");
        assert_eq!(i.buttons.len(), 1);
        assert_eq!(i.buttons[0].label, "關閉");
        assert!(i.buttons[0].primary);
    }

    #[test]
    fn 不安裝_三種原因的文字() {
        let cases = [
            (
                Blocked::LockedToMachine,
                "已安裝的「Haze」僅供目前使用者使用，此版本僅供此電腦的所有使用者使用。請先解除安裝目前的版本，再安裝一次。",
            ),
            (
                Blocked::LockedToUser,
                "已安裝的「Haze」供此電腦的所有使用者使用，此版本僅供目前使用者使用。請先解除安裝目前的版本，再安裝一次。",
            ),
            (
                Blocked::InstalledInBoth,
                "已安裝兩個「Haze」，分別供目前使用者和此電腦的所有使用者使用。請先解除安裝其中一個，再安裝一次。",
            ),
        ];
        for (b, msg) in cases {
            let a = app_blocked(Some(b), false);
            let Page::Info(i) = &a.page else {
                panic!("應該顯示結果頁（{b:?}）");
            };
            assert_eq!(i.title, "無法安裝「Haze」");
            assert_eq!(i.msg, msg);
            assert!(i.lines.is_empty());
            assert_eq!(i.buttons.len(), 1);
            assert_eq!(i.buttons[0].label, "關閉");
            assert!(i.buttons[0].primary);
        }
    }

    // ---------- 106：整台電腦範圍的解除安裝 ----------

    fn app_uninstall_machine() -> App {
        let mut a = app(Mode::Uninstall, false);
        a.s.scope = Some(ScopeOption {
            machine: true,
            enabled: false,
            other: None,
        });
        a
    }

    #[test]
    fn 解除安裝整台電腦_放下就開始_不倒數() {
        let mut a = app_uninstall_machine();
        drop_in(&mut a);
        assert_eq!(a.actions, vec![Action::Start]);
        assert!(a.waiting);
        assert!(drag(&a).grace.is_none());
        run(&mut a, 5.0);
        assert_eq!(a.actions, vec![Action::Start]);
    }

    #[test]
    fn 解除安裝整台電腦_沒有復原按鈕() {
        let mut a = app_uninstall_machine();
        drop_in(&mut a);
        run(&mut a, 1.0);
        assert!(!a.undo_ready());
    }

    #[test]
    fn 解除安裝整台電腦_按否_回到拖曳頁可以再拖() {
        let mut a = app_uninstall_machine();
        drop_in(&mut a);
        a.work_done(Outcome::ElevationDenied);
        run(&mut a, 1.0);
        assert_eq!(drag(&a).phase, Phase::Idle);
        assert!(a.denied);
        drop_in(&mut a);
        assert!(!a.denied);
        assert_eq!(starts(&a), 2);
    }

    #[test]
    fn 解除安裝整台電腦_取得權限後進度條到四分之一() {
        let mut a = app_uninstall_machine();
        drop_in(&mut a);
        a.elevation_ready();
        assert!(!a.waiting);
        assert_eq!(drag(&a).bar.target, GRACE_BAR);
    }

    #[test]
    fn 解除安裝整台電腦_沒有可以點的勾選框() {
        let mut a = app_uninstall_machine();
        let (x, y) = scope_center(&a);
        assert_ne!(a.hit(x, y), Hit::Scope);
        // 即使範圍標成可以切換，解除安裝畫面也不能點。
        if let Some(s) = a.s.scope.as_mut() {
            s.enabled = true;
        }
        assert_ne!(a.hit(x, y), Hit::Scope);
    }

    #[test]
    fn 解除安裝整台電腦_開始後不能關閉() {
        let mut a = app_uninstall_machine();
        drop_in(&mut a);
        a.request_close();
        assert!(!a.quit);
        assert!(!a.actions.contains(&Action::Cancel));
    }

    // ---------- 109：畫面已經有系統管理員權限 ----------

    #[test]
    fn 解除安裝整台電腦_已有權限時不顯示盾牌() {
        let mut a = app_uninstall_machine();
        assert!(a.shows_uninstall_shield());
        a.s.elevated = true;
        assert!(!a.shows_uninstall_shield());
        assert!(!app(Mode::Uninstall, false).shows_uninstall_shield());
        let install = app_scope(ScopeOption {
            machine: true,
            enabled: false,
            other: None,
        });
        assert!(!install.shows_uninstall_shield());
    }

    #[test]
    fn 解除安裝整台電腦_已有權限時照樣不倒數() {
        let mut a = app_uninstall_machine();
        a.s.elevated = true;
        drop_in(&mut a);
        assert_eq!(a.actions, vec![Action::Start]);
        assert!(drag(&a).grace.is_none());
    }

    #[test]
    fn 解除安裝中斷_顯示再解除安裝一次() {
        let mut a = app_uninstall_machine();
        a.show_result(&Outcome::UninstallInterrupted);
        let Page::Info(i) = &a.page else {
            panic!("應該顯示結果頁");
        };
        assert!(i.glyph == Glyph::Bang);
        assert_eq!(i.title, "無法完整解除安裝「Haze」");
        assert_eq!(i.msg, "解除安裝已中斷。請再試一次，以移除其餘項目。");
        assert!(i.lines.is_empty());
        assert_eq!(i.buttons.len(), 1);
        assert_eq!(i.buttons[0].label, "關閉");
        assert!(i.buttons[0].primary);
    }

    #[test]
    fn 解除安裝_沒有取得權限的結果頁不寫安裝() {
        let a = app_uninstall_machine();
        let i = a.info_for(&Outcome::ElevationDenied);
        assert_eq!(i.title, "無法解除安裝「Haze」");
        assert_eq!(i.msg, "未移除任何項目。");
    }

    #[test]
    fn 解除安裝目前使用者_照舊倒數() {
        let mut a = app(Mode::Uninstall, false);
        assert!(a.s.scope.is_none());
        drop_in(&mut a);
        run(&mut a, 3.9);
        assert_eq!(starts(&a), 0);
        run(&mut a, 0.3);
        assert_eq!(starts(&a), 1);
        assert!(!a.waiting);
    }

    #[test]
    fn 盾牌和文字整組置中() {
        let cx = 450.0;
        let tw = 66.0;
        let (sx, tx) = shield_label_x(cx, tw);
        assert_eq!((sx, tx), (406.0, 428.0));
        let left = cx - sx;
        let right = (tx + tw) - cx;
        assert!(
            (left - right).abs() < 1e-6,
            "盾牌左緣到中心 {left} 和文字右緣到中心 {right} 要相同"
        );
    }

    #[test]
    fn 不安裝_優先於已安裝() {
        let a = app_blocked(Some(Blocked::LockedToMachine), true);
        let Page::Info(i) = &a.page else {
            panic!("應該顯示結果頁");
        };
        assert_eq!(i.title, "無法安裝「Haze」");
        assert_eq!(
            i.msg,
            "已安裝的「Haze」僅供目前使用者使用，此版本僅供此電腦的所有使用者使用。請先解除安裝目前的版本，再安裝一次。"
        );
    }

    fn assert_no_placeholder(info: &Info, context: &str) {
        assert!(!info.title.is_empty(), "{context}：標題是空的");
        for (name, text) in [("標題", info.title.as_str()), ("內文", info.msg.as_str())] {
            assert!(
                !text.contains('{') && !text.contains('}'),
                "{context}：{name}留下了占位符「{text}」"
            );
        }
        for button in &info.buttons {
            assert!(
                !button.label.contains('{') && !button.label.contains('}'),
                "{context}：按鈕留下了占位符「{}」",
                button.label
            );
        }
    }

    #[test]
    fn 每個結果頁_四種語言都沒有留下占位符() {
        let kinds = [
            InstallKind::Fresh,
            InstallKind::Upgrade {
                from: "0.2.0".into(),
            },
            InstallKind::Unordered {
                from: "0.2.0".into(),
            },
            InstallKind::Reinstall {
                from: "0.2.0".into(),
            },
            InstallKind::Downgrade {
                from: "0.2.0".into(),
            },
        ];
        let outcomes = [
            Outcome::Installed {
                kept: vec![],
                left_behind: false,
                desktop_shortcut: false,
            },
            Outcome::Installed {
                kept: vec![Item::Path("a.txt".into())],
                left_behind: false,
                desktop_shortcut: false,
            },
            Outcome::Installed {
                kept: vec![],
                left_behind: true,
                desktop_shortcut: false,
            },
            Outcome::Installed {
                kept: vec![Item::Path("a.txt".into())],
                left_behind: true,
                desktop_shortcut: false,
            },
            Outcome::InstallRolledBack(Cause::DiskFull),
            Outcome::InstallRolledBack(Cause::Blocked),
            Outcome::InstallRolledBack(Cause::Other),
            Outcome::InstallIncomplete(vec![Item::Path("a.txt".into())]),
            Outcome::AlreadyInstalled,
            Outcome::Cancelled,
            Outcome::Uninstalled {
                kept: vec![],
                more: 0,
                can_recycle: false,
            },
            Outcome::Uninstalled {
                kept: vec![Item::Path("a.txt".into())],
                more: 0,
                can_recycle: false,
            },
            Outcome::Uninstalled {
                kept: vec![Item::Path("a.txt".into())],
                more: 3,
                can_recycle: true,
            },
            Outcome::UninstallIncomplete(vec![Item::Path("a.txt".into())]),
            Outcome::UninstallInUse(busy(&["A"])),
            Outcome::UninstallInUse(busy(&["A", "B"])),
            Outcome::InstallInUse(busy(&["A"])),
            Outcome::InstallInUse(busy(&["A", "B"])),
            Outcome::ElevationDenied,
            Outcome::InstallInterrupted,
            Outcome::InstallNotStarted,
            Outcome::UninstallFailed { removed: false },
            Outcome::UninstallFailed { removed: true },
            Outcome::UninstallInterrupted,
            Outcome::AppsEnded,
            Outcome::AppsLeft {
                apps: busy(&["A"]),
                forced: false,
            },
            Outcome::AppsLeft {
                apps: busy(&["A", "B"]),
                forced: true,
            },
        ];
        for lang in Lang::ALL {
            for kind in &kinds {
                let a = app_with_lang(lang, kind.clone(), "0.2.0", None);
                for outcome in &outcomes {
                    let info = a.info_for(outcome);
                    assert_no_placeholder(&info, &format!("{lang:?} {kind:?} {outcome:?}"));
                }
            }
        }
    }

    fn uninstalled(kept: &[&str], more: usize, can_recycle: bool) -> Outcome {
        Outcome::Uninstalled {
            kept: kept.iter().map(|s| Item::Path(s.to_string())).collect(),
            more,
            can_recycle,
        }
    }

    /// 停在解除安裝完成畫面、有「移到資源回收筒」按鈕的 `App`。
    fn recycle_page(lang: Lang, more: usize) -> App {
        let mut a = app_lang(lang, Mode::Uninstall, false);
        a.show_result(&uninstalled(&["a.txt", "data\\b.txt"], more, true));
        run(&mut a, 2.0);
        a
    }

    /// 按下「移到資源回收筒」之後，收到 `result` 之後的 `App`。
    fn after_recycle(lang: Lang, result: Option<Recycled>) -> App {
        let mut a = recycle_page(lang, 2);
        click_button(&mut a, 0);
        a.recycle_done(result);
        run(&mut a, 2.0);
        a
    }

    fn recycled(moved: usize, files: &[&str], dirs: &[&str]) -> Recycled {
        let items = |v: &[&str]| v.iter().map(|s| Item::Path(s.to_string())).collect();
        Recycled {
            moved,
            files: items(files),
            dirs: items(dirs),
            more: 0,
        }
    }

    fn recycle_requests(a: &App) -> usize {
        a.actions
            .iter()
            .filter(|x| **x == Action::RecycleKept)
            .count()
    }

    /// 和 `assert_page` 相同，但是解除安裝完成頁的圖示是打勾。
    #[track_caller]
    fn assert_uninstalled(
        i: &Info,
        msg: &str,
        lines: &[&str],
        want: &[(&str, bool)],
        context: &str,
    ) {
        assert!(i.glyph == Glyph::Check, "{context}");
        assert_eq!(i.title, TITLE, "{context}");
        assert_eq!(i.msg, msg, "{context}");
        assert_eq!(i.lines, lines, "{context}");
        assert_eq!(buttons(i), want, "{context}");
    }

    const TITLE: &str = "已解除安裝「Haze」";
    const WITH_LIST: [(&str, bool); 2] = [("在檔案總管中顯示", false), ("關閉", true)];

    #[test]
    fn 可以移到資源回收筒時有三個按鈕_四種語言都在視窗裡() {
        for lang in Lang::ALL {
            let a = recycle_page(lang, 0);
            let i = done_info(&a);
            let acts: Vec<(Act, bool)> = i.buttons.iter().map(|b| (b.act, b.primary)).collect();
            assert_eq!(
                acts,
                [
                    (Act::Recycle, false),
                    (Act::OpenFolder, false),
                    (Act::Done, true)
                ],
                "{lang:?}"
            );
            let rects = a.info_layout(i).buttons;
            assert_eq!(rects.len(), 3);
            for r in &rects {
                assert!(r.left >= 0.0 && r.right <= W, "{lang:?}：{r:?}");
                assert!(r.top >= 0.0 && r.bottom <= H, "{lang:?}：{r:?}");
            }
            for pair in rects.windows(2) {
                assert!(pair[0].right <= pair[1].left, "{lang:?}：按鈕重疊 {pair:?}");
            }
        }
        let a = recycle_page(Lang::ZhTw, 0);
        assert_eq!(
            buttons(done_info(&a)),
            [
                ("移到資源回收筒", false),
                ("在檔案總管中顯示", false),
                ("關閉", true)
            ]
        );
    }

    #[test]
    fn 不能移到資源回收筒時畫面和原本相同() {
        let mut a = app(Mode::Uninstall, false);
        a.show_result(&uninstalled(&["a.txt"], 0, false));
        let i = done_info(&a);
        assert_uninstalled(
            i,
            a.tr(texts::MSG_UNINSTALL_KEPT),
            &["a.txt"],
            &WITH_LIST,
            "沒有按鈕",
        );
    }

    #[test]
    fn 按過之後只送出一次要求_按鈕不能再操作() {
        let mut a = recycle_page(Lang::ZhTw, 0);
        let before = a.info_layout(done_info(&a)).buttons;
        let center = rect_center(&before[0]);
        // 用鍵盤把焦點移到「移到資源回收筒」，再按下。
        a.tab(false);
        assert_eq!(a.focus, Some(Stop::Button(0)));
        a.enter();
        assert_eq!(recycle_requests(&a), 1);
        assert_eq!(a.focus, None);
        assert_eq!(a.info_layout(done_info(&a)).buttons, before, "位置不變");
        assert_eq!(a.hit(center.0, center.1), Hit::None);
        click(&mut a, center);
        let mut seen = Vec::new();
        for _ in 0..4 {
            a.tab(false);
            seen.push(a.focus.unwrap());
        }
        assert_eq!(seen, [1, 2, 1, 2].map(Stop::Button));
        // 沒有焦點時，Enter 執行主要按鈕，Space 不做任何事。兩者都不會再送出要求。
        a.focus = None;
        a.space();
        a.enter();
        assert_eq!(recycle_requests(&a), 1);
    }

    #[test]
    fn 反向移動時略過停用的按鈕() {
        let mut a = recycle_page(Lang::ZhTw, 0);
        a.tab(false);
        a.enter();
        assert_eq!(recycle_requests(&a), 1);
        for back in [false, true] {
            for _ in 0..4 {
                a.tab(back);
                let Some(Stop::Button(n)) = a.focus else {
                    panic!("焦點應該在按鈕上：{:?}", a.focus);
                };
                assert!(done_info(&a).buttons[n].act != Act::Recycle, "{back}");
            }
        }
    }

    #[test]
    fn 等待結果時可以關閉和在檔案總管中顯示() {
        let mut a = recycle_page(Lang::ZhTw, 0);
        click_button(&mut a, 0);
        click_button(&mut a, 1);
        assert!(a.actions.contains(&Action::ShowFolder));
        click_button(&mut a, 2);
        assert!(a.quit);

        let mut a = recycle_page(Lang::ZhTw, 0);
        click_button(&mut a, 0);
        a.request_close();
        assert!(a.quit);
    }

    #[track_caller]
    fn assert_recycled(result: Option<Recycled>, msg: &str, lines: &[&str], with_list: bool) {
        let a = after_recycle(Lang::ZhTw, result);
        let i = done_info(&a);
        let close: [(&str, bool); 1] = [("關閉", true)];
        let want: &[(&str, bool)] = if with_list { &WITH_LIST } else { &close };
        assert_uninstalled(i, msg, lines, want, msg);
        assert!(!i.recycling);
    }

    #[test]
    fn 全部移走時沒有清單() {
        assert_recycled(
            Some(recycled(2, &[], &[])),
            "已將 2 個檔案移到資源回收筒。",
            &[],
            false,
        );
    }

    #[test]
    fn 部分檔案沒有移走時先列檔案再列資料夾() {
        assert_recycled(
            Some(recycled(1, &["a.txt"], &["data"])),
            "已將 1 個檔案移到資源回收筒。下列項目無法移動，因此保留：",
            &["a.txt", "data"],
            true,
        );
    }

    #[test]
    fn 只剩資料夾時說明資料夾裡有其他檔案() {
        assert_recycled(
            Some(recycled(2, &[], &["data"])),
            "已將 2 個檔案移到資源回收筒。下列資料夾含有其他檔案，因此保留：",
            &["data"],
            true,
        );
    }

    #[test]
    fn 一個檔案都沒有移走時說明保留的項目() {
        assert_recycled(
            Some(recycled(0, &["a.txt"], &["data"])),
            "下列項目無法移到資源回收筒，因此保留：",
            &["a.txt", "data"],
            true,
        );
    }

    #[test]
    fn 沒有移走也沒有保留時沒有說明() {
        assert_recycled(Some(recycled(0, &[], &[])), "", &[], false);
    }

    #[test]
    fn 無法得知結果時列出原本的清單() {
        assert_recycled(
            None,
            "無法確認下列項目是否已移到資源回收筒：",
            &["a.txt", "data\\b.txt", "另外 2 個項目"],
            true,
        );
    }

    #[test]
    fn 英文移走一個檔案時用單數() {
        for (result, rest) in [
            (recycled(1, &[], &[]), ""),
            (recycled(1, &["a.txt"], &[]), "These items"),
            (recycled(1, &[], &["data"]), "These folders"),
        ] {
            let a = after_recycle(Lang::En, Some(result));
            let msg = &done_info(&a).msg;
            assert!(
                msg.starts_with("1 file was moved to the Recycle Bin."),
                "{msg}"
            );
            assert!(msg.contains(rest), "{msg}");
        }
    }

    #[test]
    fn 沒有在等待結果時收到結果不改變畫面() {
        let mut a = recycle_page(Lang::ZhTw, 0);
        a.recycle_done(Some(recycled(2, &[], &[])));
        let i = done_info(&a);
        assert_eq!(i.buttons.len(), 3);
        assert_eq!(i.msg, a.tr(texts::MSG_UNINSTALL_KEPT));
        assert!(a.prev.is_none());

        let mut a = app(Mode::Uninstall, false);
        drop_in(&mut a);
        a.recycle_done(None);
        assert!(matches!(a.page, Page::Drag(_)));
    }

    #[test]
    fn 省略了項目時清單最後一行說明數量() {
        let a = recycle_page(Lang::ZhTw, 7);
        assert_eq!(done_info(&a).lines.last().unwrap(), "另外 7 個項目");

        let a = after_recycle(
            Lang::ZhTw,
            Some(Recycled {
                more: 5,
                ..recycled(1, &["a.txt"], &[])
            }),
        );
        assert_eq!(done_info(&a).lines, ["a.txt", "另外 5 個項目"]);
    }

    #[test]
    fn 移到資源回收筒的每種結果_四種語言都沒有留下占位符() {
        let results = [
            Some(recycled(1, &[], &[])),
            Some(recycled(2, &[], &[])),
            Some(recycled(1, &["a.txt"], &["data"])),
            Some(recycled(2, &["a.txt"], &[])),
            Some(recycled(1, &[], &["data"])),
            Some(recycled(2, &[], &["data"])),
            Some(recycled(0, &["a.txt"], &[])),
            Some(recycled(0, &[], &[])),
            None,
        ];
        for lang in Lang::ALL {
            for result in &results {
                let a = after_recycle(lang, result.clone());
                assert_no_placeholder(done_info(&a), &format!("{lang:?} {result:?}"));
            }
        }
    }

    #[test]
    fn 收到結果之後記錄的解除安裝結果不變() {
        let outcome = uninstalled(&["a.txt"], 0, true);
        let mut a = app(Mode::Uninstall, false);
        a.show_result(&outcome);
        run(&mut a, 2.0);
        a.result = Some(outcome.clone());
        click_button(&mut a, 0);
        a.recycle_done(Some(recycled(1, &[], &[])));
        assert_eq!(a.result, Some(outcome));
    }

    #[test]
    fn 撞名和不能安裝的頁面_四種語言都沒有留下占位符() {
        for lang in Lang::ALL {
            let a = app_with_lang(
                lang,
                InstallKind::Fresh,
                "0.2.0",
                conflict("Haze", Some("Haze 2")),
            );
            assert_no_placeholder(&a.conflict_info(), &format!("{lang:?} 撞名詢問頁"));

            let a = app_with_lang(lang, InstallKind::Fresh, "0.2.0", conflict("Haze", None));
            assert_no_placeholder(&a.conflict_info(), &format!("{lang:?} 撞名找不到名稱"));

            let a = app_blocked_lang(lang, None, true);
            assert_no_placeholder(&a.blocked_info(), &format!("{lang:?} 已安裝"));

            for blocked in [
                Blocked::LockedToMachine,
                Blocked::LockedToUser,
                Blocked::InstalledInBoth,
            ] {
                let a = app_blocked_lang(lang, Some(blocked), false);
                assert_no_placeholder(
                    &a.scope_blocked_info(blocked),
                    &format!("{lang:?} {blocked:?}"),
                );
            }
        }
    }

    #[test]
    fn 進度文字_依安裝種類() {
        let cases = [
            (
                Lang::ZhTw,
                "正在安裝「Haze」…",
                "正在更新「Haze」…",
                "正在重新安裝「Haze」…",
                "正在解除安裝「Haze」…",
                "正在取消…",
            ),
            (
                Lang::En,
                "Installing “Haze”…",
                "Updating “Haze”…",
                "Reinstalling “Haze”…",
                "Uninstalling “Haze”…",
                "Canceling…",
            ),
        ];
        for (lang, install, update, reinstall, uninstall, cancel) in cases {
            let kinds = [
                (InstallKind::Fresh, install),
                (
                    InstallKind::Upgrade {
                        from: "0.2.0".into(),
                    },
                    update,
                ),
                (
                    InstallKind::Unordered {
                        from: "0.2.0".into(),
                    },
                    install,
                ),
                (
                    InstallKind::Reinstall {
                        from: "0.2.0".into(),
                    },
                    reinstall,
                ),
                (
                    InstallKind::Downgrade {
                        from: "0.2.0".into(),
                    },
                    install,
                ),
            ];
            for (kind, want) in kinds {
                let a = app_with_lang(lang, kind.clone(), "0.2.0", None);
                assert_eq!(a.progress_text(), want, "{lang:?} {kind:?}");
            }
            let uninstalling = app_lang(lang, Mode::Uninstall, false);
            assert_eq!(uninstalling.progress_text(), uninstall);
            let mut cancelling = app_with_lang(lang, InstallKind::Fresh, "0.2.0", None);
            drop_in(&mut cancelling);
            cancelling.request_close();
            assert_eq!(cancelling.progress_text(), cancel);
        }
    }

    #[test]
    fn 開啟時不能安裝和安裝失敗_英文標題不同() {
        let blocked = app_blocked_lang(Lang::En, Some(Blocked::LockedToMachine), false);
        let Page::Info(i) = &blocked.page else {
            panic!("應該顯示結果頁");
        };
        assert_eq!(i.title, "“Haze” can’t be installed");

        let a = app_lang(Lang::En, Mode::Install, false);
        let info = a.info_for(&Outcome::InstallNotStarted);
        assert_eq!(info.title, "“Haze” couldn’t be installed");
    }

    #[test]
    fn 清單的固定名稱使用畫面的語言() {
        let a = app_lang(Lang::En, Mode::Install, false);
        let info = a.info_for(&Outcome::InstallIncomplete(vec![
            Item::StartMenuShortcut,
            Item::Registry,
        ]));
        assert_eq!(info.lines, ["Start menu shortcut", "Registry entries"]);
    }

    #[test]
    fn 程式名稱含有大括號時原樣顯示() {
        let mut a = app_with(
            InstallKind::Downgrade {
                from: "0.2.0".into(),
            },
            "0.1.0",
            None,
        );
        a.s.name = "{v}".into();
        let info = a.info_for(&Outcome::Installed {
            kept: vec![],
            left_behind: false,
            desktop_shortcut: false,
        });
        assert_eq!(info.title, "已安裝「{v}」0.1.0");
    }

    /// 英文介面測試用的長名稱，40 個字元，寬到任何標題都放不下。
    const WIDE_NAME: &str = "WWWW MMMM WWWW MMMM WWWW MMMM WWWW MMMMM";

    fn width(a: &App, s: &str, f: &IDWriteTextFormat) -> f32 {
        measure(&a.dw, s, f, 10_000.0).0
    }

    const TITLES: [Text; 21] = [
        texts::DONE_INSTALL,
        texts::DONE_INSTALL_VERSION,
        texts::DONE_UPDATE,
        texts::DONE_REINSTALL,
        texts::DONE_UNINSTALL,
        texts::CANCELLED_INSTALL,
        texts::CANCELLED_UPDATE,
        texts::CANCELLED_REINSTALL,
        texts::CANNOT_INSTALL,
        texts::FAIL_INSTALL,
        texts::FAIL_UPDATE,
        texts::FAIL_REINSTALL,
        texts::FAIL_UNINSTALL,
        texts::FAIL_UNINSTALL_PARTIAL,
        texts::TITLE_IN_USE,
        texts::TITLE_ALREADY,
        texts::TITLE_RUNNING,
        texts::TITLE_ENDING,
        texts::TITLE_END_FAILED,
        texts::TITLE_EXPLORER,
        texts::TITLE_SYSTEM,
    ];

    #[test]
    fn 名稱放得下時不縮短() {
        for lang in Lang::ALL {
            let a = app_lang(lang, Mode::Install, false);
            let args = [("n", "Haze"), ("p", "Haze"), ("v", "0.2.0")];
            for t in TITLES {
                let key = if t.get(lang).contains("{p}") {
                    "p"
                } else {
                    "n"
                };
                assert_eq!(a.title(t, &args, key), a.trf(t, &args));
            }
            for (t, key) in [
                (texts::TITLE_CONFLICT, "existing"),
                (texts::INSTALL_TO, "p"),
            ] {
                let args = [(key, "Haze")];
                let got = a.trf_fit(t, &args, key, Keep::Ends, &a.fonts.button, INSTALL_TO_W);
                assert_eq!(got, a.trf(t, &args));
            }
        }
    }

    #[test]
    fn 長名稱的標題保留完整的結果() {
        assert_eq!(WIDE_NAME.chars().count(), 40);
        for lang in Lang::ALL {
            let a = app_lang(lang, Mode::Install, false);
            for t in TITLES {
                let key = if t.get(lang).contains("{p}") {
                    "p"
                } else {
                    "n"
                };
                let args = [(key, WIDE_NAME), ("v", "0.2.0")];
                let got = a.title(t, &args, key);
                assert!(got.contains('…'), "{got}");
                assert!(width(&a, &got, &a.fonts.title) <= TITLE_W, "{got}");
                let marked = t.fill(lang, &[(key, "\u{1}"), ("v", "0.2.0")]);
                let (before, after) = marked.split_once('\u{1}').expect("標題含有名稱");
                assert!(got.starts_with(before) && got.ends_with(after), "{got}");
            }
        }
    }

    #[test]
    fn 安裝到按鈕保留結尾的編號() {
        let name = "企業級跨平台檔案同步與備份管理工具專業版 2";
        assert_eq!(name.chars().count(), 22);
        for lang in Lang::ALL {
            let a = app_with_lang(
                lang,
                InstallKind::Fresh,
                "0.2.0",
                conflict("Haze", Some(name)),
            );
            let info = a.conflict_info();
            let label = &info.buttons[1].label;
            let marked = texts::INSTALL_TO.fill(lang, &[("p", "\u{1}")]);
            let (before, after) = marked.split_once('\u{1}').expect("按鈕含有名稱");
            let part = label
                .strip_prefix(before)
                .and_then(|s| s.strip_suffix(after))
                .expect("句子的其他部分完整");
            assert!(part.contains('…'), "{label}");
            assert!(part.ends_with(" 2"), "{label}");
            assert!(width(&a, label, &a.fonts.button) <= INSTALL_TO_W, "{label}");
        }
    }

    #[test]
    fn 縮短時不切開代理對() {
        let a = app_lang(Lang::En, Mode::Install, false);
        // 一般的代理對，以及用零寬連字組成的一個 emoji
        for unit in ["😀", "👨\u{200d}👩\u{200d}👧"] {
            let name = unit.repeat(60);
            for keep in [Keep::Start, Keep::Ends] {
                // 幾種寬度，讓切割位置落在不同的地方
                for max_w in [150.0, 163.0, 200.0, 217.0, 300.0] {
                    let args = [("p", name.as_str())];
                    let got =
                        a.trf_fit(texts::INSTALL_TO, &args, "p", keep, &a.fonts.button, max_w);
                    assert!(!got.contains('\u{fffd}'), "{got}");
                    let part = got
                        .strip_prefix("Install to “")
                        .and_then(|s| s.strip_suffix('”'))
                        .expect("句子的其他部分完整");
                    assert!(part.contains('…'), "{got}");
                    for piece in part.split('…') {
                        let count = piece.len() / unit.len();
                        assert_eq!(piece, unit.repeat(count), "{keep:?} {max_w}");
                    }
                }
            }
        }
    }

    #[test]
    fn 內文的寬度不增加行數() {
        let lines = |a: &App, msg: &str, w: f32| {
            // SAFETY: 一般 COM 呼叫，輸出參數是本函式擁有的
            unsafe {
                let layout =
                    a.dw.CreateTextLayout(&wide(msg), &a.fonts.msg, w, 10_000.0)
                        .expect("排版");
                let mut m = DWRITE_TEXT_METRICS::default();
                layout.GetMetrics(&mut m).expect("量測");
                m.lineCount
            }
        };
        for lang in Lang::ALL {
            let a = app_lang(lang, Mode::Install, false);
            let args = [("n", "Haze"), ("p", "Haze"), ("existing", "Haze")];
            for (name, t) in texts::ALL {
                if !name.starts_with("MSG_") {
                    continue;
                }
                let msg = t.fill(lang, &args);
                let w = a.balanced_width(&msg);
                assert!(w <= BOX_W, "{lang:?} {name}");
                assert_eq!(
                    lines(&a, &msg, w),
                    lines(&a, &msg, BOX_W),
                    "{lang:?} {name}"
                );
            }
        }
    }

    #[test]
    fn 標點後面可以換行() {
        // 回傳每個位置前面的文字，方便比對
        let cut = |msg: &str| -> Vec<(String, bool)> {
            punctuation_breaks(msg)
                .into_iter()
                .map(|(at, end)| (msg[..at].to_string(), end))
                .collect()
        };
        let want = |v: &[(&str, bool)]| -> Vec<(String, bool)> {
            v.iter().map(|&(s, e)| (s.to_string(), e)).collect()
        };
        assert_eq!(
            cut("甲。乙、丙：丁。"),
            want(&[("甲。", true), ("甲。乙、", false), ("甲。乙、丙：", false)])
        );
        assert_eq!(
            cut("甲，乙；丙"),
            want(&[("甲，", false), ("甲，乙；", false)])
        );
        assert_eq!(
            cut("（甲。）乙、』丙"),
            want(&[("（甲。）", true), ("（甲。）乙、』", false)])
        );
        assert_eq!(cut("「甲。乙、丙。」"), want(&[]));
        assert_eq!(cut("“甲。”乙。丙"), want(&[("“甲。”乙。", true)]));
        assert_eq!(cut("（甲。）"), want(&[]));
    }

    #[test]
    fn 名稱裡的標點不換行() {
        assert_eq!(punctuation_breaks("請結束「A、B。C」後再試一次。"), []);
    }

    #[test]
    fn 日文磁碟空間不足在句子後面換行() {
        let a = app_lang(Lang::Ja, Mode::Install, false);
        let msg = a.tr(texts::MSG_DISK_FULL);
        let got = a.break_at_punctuation(msg);
        // 電腦上沒有 BIZ UDPGothic 時，一行可能放得下
        if measure(&a.dw, msg, &a.fonts.msg, 100_000.0).0 <= BOX_W {
            assert_eq!(got, None);
        } else {
            assert_eq!(
                got.as_deref(),
                Some("ディスクの空き領域が不足しています。\nすべての変更を元に戻しました。")
            );
        }
    }

    #[test]
    fn 一行放得下時不換行() {
        let a = app_lang(Lang::ZhTw, Mode::Install, false);
        assert_eq!(a.break_at_punctuation(a.tr(texts::MSG_DISK_FULL)), None);
    }

    #[test]
    fn 英文不使用標點換行() {
        let a = app_lang(Lang::En, Mode::Install, false);
        let args = [("n", "Haze"), ("p", "Haze"), ("existing", "Haze")];
        for (name, t) in texts::ALL {
            if name.starts_with("MSG_") {
                let msg = t.fill(Lang::En, &args);
                assert_eq!(a.break_at_punctuation(&msg), None, "{name}");
            }
        }
    }

    #[test]
    fn 換行只加入換行字元() {
        for lang in [Lang::ZhTw, Lang::ZhCn, Lang::Ja] {
            let a = app_lang(lang, Mode::Install, false);
            let args = [("n", "Haze"), ("p", "Haze"), ("existing", "Haze")];
            for (name, t) in texts::ALL {
                if !name.starts_with("MSG_") {
                    continue;
                }
                let msg = t.fill(lang, &args);
                let Some(got) = a.break_at_punctuation(&msg) else {
                    continue;
                };
                assert_eq!(got.replace('\n', ""), msg, "{lang:?} {name}");
                let parts: Vec<&str> = got.split('\n').collect();
                assert!(parts.len() <= MSG_BREAK_MAX_LINES, "{lang:?} {name}");
                for part in &parts {
                    let w = measure(&a.dw, part, &a.fonts.msg, 100_000.0).0;
                    assert!(w <= BOX_W, "{lang:?} {name} {part}");
                }
                for part in &parts[..parts.len() - 1] {
                    let last = part
                        .trim_end_matches(['」', '”', '』', '）'])
                        .chars()
                        .last();
                    assert!(
                        matches!(last, Some('。' | '、' | '，' | '：' | '；'))
                            || part.ends_with(['」', '”', '』', '）']),
                        "{lang:?} {name} {part}"
                    );
                }
            }
        }
    }

    #[test]
    fn 按鈕的基線() {
        for lang in Lang::ALL {
            let a = app_lang(lang, Mode::Install, false);
            let mut m = [DWRITE_LINE_METRICS::default(); 1];
            let mut count = 0;
            // SAFETY: 一般 COM 呼叫，輸出參數是本函式擁有的
            unsafe {
                a.dw.CreateTextLayout(&wide("Close 關閉"), &a.fonts.button, 300.0, 100.0)
                    .and_then(|l| l.GetLineMetrics(Some(&mut m), &mut count))
                    .expect("量測");
            }
            let expected = if lang == Lang::En { 20.5 } else { 21.0 };
            assert_eq!(m[0].baseline, expected, "{lang:?}");
        }
    }

    #[test]
    fn 快取的進度文字和直接計算相同() {
        let from = || "0.2.0".to_string();
        let cases = [
            (Mode::Install, InstallKind::Fresh, texts::PROGRESS_INSTALL),
            (
                Mode::Install,
                InstallKind::Upgrade { from: from() },
                texts::PROGRESS_UPDATE,
            ),
            (
                Mode::Install,
                InstallKind::Unordered { from: from() },
                texts::PROGRESS_INSTALL,
            ),
            (
                Mode::Install,
                InstallKind::Reinstall { from: from() },
                texts::PROGRESS_REINSTALL,
            ),
            (
                Mode::Install,
                InstallKind::Downgrade { from: from() },
                texts::PROGRESS_INSTALL,
            ),
            (
                Mode::Uninstall,
                InstallKind::Fresh,
                texts::PROGRESS_UNINSTALL,
            ),
        ];
        let chinese = "企業級跨平台檔案同步與備份管理工具專業版".repeat(2);
        for lang in Lang::ALL {
            let base = app_lang(lang, Mode::Install, false);
            for (mode, kind, text) in &cases {
                for name in ["Haze", WIDE_NAME, &chinese] {
                    let mut screen = base.s.clone();
                    screen.mode = *mode;
                    screen.kind = kind.clone();
                    screen.name = name.to_string();
                    let a = App::new(
                        96.0,
                        base.dw.clone(),
                        base.fonts.clone(),
                        screen,
                        false,
                        false,
                    );
                    let args = [("n", name)];
                    let direct =
                        a.trf_fit(*text, &args, "n", Keep::Start, &a.fonts.sub, PROGRESS_W);
                    assert_eq!(a.progress_text(), direct, "{lang:?} {kind:?} {name}");
                    if name != "Haze" {
                        assert!(!direct.contains(name), "{direct}");
                        assert!(width(&a, &direct, &a.fonts.sub) <= PROGRESS_W, "{direct}");
                    } else {
                        assert_eq!(direct, a.trf(*text, &args));
                    }
                }
            }
        }
    }

    // ---------- 162：完成畫面的桌面捷徑勾選框 ----------

    fn installed(kept: usize, left_behind: bool, desktop_shortcut: bool) -> Outcome {
        Outcome::Installed {
            kept: (0..kept)
                .map(|n| Item::Path(format!("settings {n} (0.2.0).json")))
                .collect(),
            left_behind,
            desktop_shortcut,
        }
    }

    fn done_lang(lang: Lang, outcome: &Outcome) -> App {
        let mut a = app_lang(lang, Mode::Install, false);
        a.show_result(outcome);
        run(&mut a, 2.0);
        a
    }

    fn done(outcome: &Outcome) -> App {
        done_lang(Lang::ZhTw, outcome)
    }

    fn done_info(a: &App) -> &Info {
        match &a.page {
            Page::Info(i) => i,
            Page::Drag(_) => panic!("應該是結果頁"),
        }
    }

    fn rect_center(r: &D2D_RECT_F) -> (f32, f32) {
        ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0)
    }

    fn desktop_center(a: &App) -> (f32, f32) {
        rect_center(&a.info_layout(done_info(a)).desktop.unwrap())
    }

    /// 勾選框的狀態，依序是 `on`、`pending`、`usable`。
    fn check_state(a: &App) -> (bool, bool, bool) {
        let d = a.desktop_check().unwrap();
        (d.on, d.pending, d.usable)
    }

    fn click(a: &mut App, (x, y): (f32, f32)) {
        a.mouse_down(x, y);
        a.mouse_up(x, y, false);
    }

    /// 送出的桌面捷徑要求。
    fn requests(a: &App) -> Vec<bool> {
        a.actions
            .iter()
            .filter_map(|x| match x {
                Action::SetDesktopShortcut(v) => Some(*v),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn 沒有建立桌面捷徑時沒有勾選框() {
        let without = done(&installed(0, false, false));
        let with = done(&installed(0, false, true));
        let a = without.info_layout(done_info(&without));
        let b = with.info_layout(done_info(&with));
        assert!(a.desktop.is_none());
        assert!(b.desktop.is_some());
        assert_eq!(a.top, b.top);
        assert_eq!(a.buttons.len(), b.buttons.len());
        for (x, y) in a.buttons.iter().zip(&b.buttons) {
            assert_eq!(
                (x.left, x.top, x.right, x.bottom),
                (y.left, y.top, y.right, y.bottom)
            );
        }
    }

    #[test]
    fn 按勾選框送出一次要求_等待期間不再送() {
        let mut a = done(&installed(0, false, true));
        assert_eq!(check_state(&a), (true, false, true));
        let p = desktop_center(&a);
        click(&mut a, p);
        assert_eq!(check_state(&a), (false, true, true));
        click(&mut a, p);
        assert_eq!(requests(&a), [false]);
        // 捷徑實際上還在時，畫面回到勾選，而且可以再按。
        a.desktop_shortcut_done(Some(true));
        assert_eq!(check_state(&a), (true, false, true));
        click(&mut a, p);
        assert_eq!(requests(&a), [false, false]);
    }

    #[test]
    fn 無法得知狀態時恢復原狀並停用() {
        let mut a = done(&installed(0, false, true));
        let p = desktop_center(&a);
        click(&mut a, p);
        a.desktop_shortcut_done(None);
        assert_eq!(check_state(&a), (true, false, false));
        click(&mut a, p);
        assert_eq!(requests(&a), [false]);
        let n = done_info(&a).buttons.len();
        for _ in 0..=n {
            a.tab(false);
            assert_ne!(a.focus, Some(Stop::Desktop));
        }
    }

    #[test]
    fn 焦點在勾選框時停用會清掉焦點() {
        let mut a = done(&installed(0, false, true));
        let n = done_info(&a).buttons.len();
        for _ in 0..=n {
            a.tab(false);
        }
        assert_eq!(a.focus, Some(Stop::Desktop));
        a.space();
        a.desktop_shortcut_done(None);
        assert_eq!(a.focus, None);
    }

    #[test]
    fn 沒有要求時收到回報沒有任何改變() {
        let mut a = done(&installed(0, false, true));
        a.desktop_shortcut_done(Some(false));
        assert_eq!(check_state(&a), (true, false, true));
        a.desktop_shortcut_done(None);
        assert_eq!(check_state(&a), (true, false, true));
    }

    #[test]
    fn 換頁期間按勾選框沒有作用() {
        let mut a = app(Mode::Install, false);
        let page = a.result_page(&installed(0, false, true));
        a.go_to(Page::Info(page));
        let p = desktop_center(&a);
        click(&mut a, p);
        a.toggle_desktop();
        assert!(requests(&a).is_empty());
        assert_eq!(check_state(&a), (true, false, true));
    }

    #[test]
    fn 換到完成畫面時勾選框沒有滑鼠移入的顏色() {
        let mut a = app(Mode::Install, false);
        a.scope_hot.x = 1.0;
        a.scope_down.x = 1.0;
        let page = a.result_page(&installed(0, false, true));
        a.go_to(Page::Info(page));
        assert_eq!((a.scope_hot.x, a.scope_down.x), (0.0, 0.0));
    }

    #[test]
    fn 鍵盤在按鈕和勾選框之間循環() {
        let mut a = done(&installed(0, false, true));
        let n = done_info(&a).buttons.len();
        let order = (0..n).map(Stop::Button);
        for want in order.chain([Stop::Desktop, Stop::Button(0)]) {
            a.tab(false);
            assert_eq!(a.focus, Some(want));
        }
        for _ in 0..n {
            a.tab(false);
        }
        assert_eq!(a.focus, Some(Stop::Desktop));
        a.space();
        assert_eq!(requests(&a), [false]);
        assert_eq!(a.focus, Some(Stop::Desktop));
        a.enter();
        assert!(a.actions.iter().any(|x| matches!(x, Action::OpenApp)));
        assert_eq!(requests(&a), [false]);
    }

    #[test]
    fn 結果頁_shift_tab_反向移動() {
        let mut a = done(&installed(0, false, true));
        let n = done_info(&a).buttons.len();
        let order = (0..n).rev().map(Stop::Button);
        for want in [Stop::Desktop]
            .into_iter()
            .chain(order)
            .chain([Stop::Desktop])
        {
            a.tab(true);
            assert_eq!(a.focus, Some(want));
        }
    }

    #[test]
    fn 等待回報期間可以關閉() {
        let mut a = done(&installed(0, false, true));
        a.toggle_desktop();
        a.request_close();
        assert!(a.quit);
    }

    #[test]
    fn 版面最高時勾選框在視窗裡() {
        for lang in [Lang::ZhTw, Lang::ZhCn, Lang::En, Lang::Ja] {
            let a = done_lang(lang, &installed(7, true, true));
            let l = a.info_layout(done_info(&a));
            let d = l.desktop.unwrap();
            assert!(d.bottom <= H - 14.0, "{lang:?} {}", d.bottom);
            assert!(l.top >= 12.0, "{lang:?} {}", l.top);
            for b in &l.buttons {
                assert!(b.bottom <= d.top, "{lang:?} {} {}", b.bottom, d.top);
            }
        }
    }

    // ---------- 213：結果頁的「取消」、Esc、鍵盤捲動和複製 ----------

    #[test]
    fn 程式正在使用檔案的每一種頁面都使用取消() {
        use BusyKind::*;
        let window = kinds(&[("甲", Window)]);
        let cases: Vec<(&str, Vec<BusyApp>, Stage)> = vec![
            ("一般程式", window.clone(), Stage::First),
            ("沒有視窗的程式", kinds(&[("甲", NoWindow)]), Stage::First),
            ("檔案總管", kinds(&[("檔案總管", Explorer)]), Stage::First),
            ("系統服務", kinds(&[("服務甲", System)]), Stage::First),
            ("權限不足", kinds(&[("甲", Protected)]), Stage::First),
            ("結束後仍在執行", window.clone(), Stage::Left),
            ("強制結束後仍在執行", window, Stage::ForceFailed),
        ];
        for lang in Lang::ALL {
            let a = app_lang(lang, Mode::Install, false);
            for (name, apps, stage) in &cases {
                let (info, _) = a.busy_page(apps, *stage);
                let done: Vec<&Btn> = info.buttons.iter().filter(|b| b.act == Act::Done).collect();
                assert_eq!(done.len(), 1, "{lang:?} {name}");
                assert_eq!(
                    done[0].label.as_str(),
                    texts::CANCEL.get(lang),
                    "{lang:?} {name}"
                );
                assert!(!done[0].primary, "{lang:?} {name}");
            }
        }
    }

    fn conflict_page() -> App {
        let mut a = app_with(
            InstallKind::Fresh,
            "0.2.0",
            conflict("Haze", Some("Haze 2")),
        );
        drop_in(&mut a);
        run(&mut a, 1.0);
        a.actions.clear();
        a
    }

    #[test]
    fn 撞名的頁面按_esc_回到拖曳頁() {
        let mut a = conflict_page();
        assert!(matches!(a.page, Page::Info(_)), "應該顯示撞名的頁面");
        a.escape();
        assert!(matches!(a.page, Page::Drag(_)));
        assert!(!a.quit);
        assert!(a.actions.is_empty(), "{:?}", a.actions);
    }

    #[test]
    fn 無法使用安裝位置的頁面按_esc_回到拖曳頁() {
        for suggested in [None, Some("D:\\Program Files\\Haze")] {
            let mut a = app(Mode::Install, false);
            a.location_result(Location::Refused {
                reason: LocationReason::Shared,
                suggested: suggested.map(str::to_string),
            });
            run(&mut a, 1.0);
            a.actions.clear();
            a.escape();
            assert!(matches!(a.page, Page::Drag(_)), "{suggested:?}");
            assert!(!a.quit, "{suggested:?}");
            assert!(a.actions.is_empty(), "{suggested:?}: {:?}", a.actions);
        }
    }

    #[test]
    fn 撞名的頁面按關閉鈕仍然關閉視窗() {
        let mut a = conflict_page();
        a.request_close();
        assert!(a.quit);
        assert!(!a.actions.contains(&Action::Cancel));
    }

    #[test]
    fn 換頁期間按_esc_不關閉撞名的頁面() {
        let mut a = app_with(
            InstallKind::Fresh,
            "0.2.0",
            conflict("Haze", Some("Haze 2")),
        );
        let info = a.conflict_info();
        a.go_to(Page::Info(info));
        assert!(a.prev.is_some());
        let title = title_of(&a).to_string();
        let acts: Vec<Act> = match &a.page {
            Page::Info(i) => i.buttons.iter().map(|b| b.act).collect(),
            Page::Drag(_) => panic!("應該顯示撞名的頁面"),
        };
        a.actions.clear();
        a.escape();
        assert!(!a.quit);
        assert_eq!(title_of(&a), title);
        let Page::Info(i) = &a.page else {
            panic!("頁面不應該改變");
        };
        assert_eq!(i.buttons.iter().map(|b| b.act).collect::<Vec<_>>(), acts);
        assert!(a.prev.is_some());
        assert!(a.actions.is_empty());
    }

    #[test]
    fn 其他畫面按_esc_和關閉鈕相同() {
        let mut a = app(Mode::Install, false);
        a.escape();
        assert!(a.quit);
        assert!(a.actions.is_empty());

        let mut a = app(Mode::Install, false);
        drop_in(&mut a);
        assert!(a.working);
        a.actions.clear();
        a.escape();
        assert!(!a.quit);
        assert_eq!(a.actions, vec![Action::Cancel]);
        a.escape();
        assert!(!a.quit);
        assert_eq!(a.actions, vec![Action::Cancel], "只要求一次取消");
    }

    fn many_kept(n: usize) -> Outcome {
        Outcome::Installed {
            kept: (0..n)
                .map(|i| Item::Path(format!("item {i}.txt")))
                .collect(),
            left_behind: false,
            desktop_shortcut: false,
        }
    }

    const SCROLL_KEYS: [ScrollKey; 6] = [
        ScrollKey::LineUp,
        ScrollKey::LineDown,
        ScrollKey::PageUp,
        ScrollKey::PageDown,
        ScrollKey::Start,
        ScrollKey::End,
    ];

    #[test]
    fn 鍵盤可以捲動清單() {
        for backdrop in [None, Some(1.0)] {
            let mut a = app(Mode::Install, false);
            a.set_backdrop(backdrop);
            a.show_result(&many_kept(20));
            a.actions.clear();
            let Page::Info(i) = &a.page else {
                panic!("應該是結果頁");
            };
            let line = if backdrop.is_some() {
                bar::LINE
            } else {
                LINE_H
            };
            let max = if backdrop.is_some() {
                a.bar_max_scroll(i)
            } else {
                i.max_scroll()
            };
            let visible = if backdrop.is_some() {
                let list = a.info_bar(i).list.expect("清單");
                list.bottom - list.top - bar::LIST_PAD_Y * 2.0
            } else {
                i.box_target() - BOX_PAD * 2.0
            };
            assert_eq!(visible, 5.0 * line, "{backdrop:?}");
            assert!(max > 0.0, "{backdrop:?}");
            let step = (visible - line).max(line);
            let target = |a: &App| {
                let Page::Info(i) = &a.page else {
                    panic!("應該是結果頁");
                };
                i.scroll.target
            };
            assert_eq!(target(&a), 0.0, "{backdrop:?}");
            for key in [ScrollKey::Start, ScrollKey::LineUp, ScrollKey::PageUp] {
                a.scroll_key(key);
                assert_eq!(target(&a), 0.0, "{backdrop:?} {key:?}");
            }
            a.scroll_key(ScrollKey::LineDown);
            assert_eq!(target(&a), line, "{backdrop:?}");
            a.scroll_key(ScrollKey::LineDown);
            assert_eq!(target(&a), 2.0 * line, "{backdrop:?}");
            a.scroll_key(ScrollKey::LineUp);
            assert_eq!(target(&a), line, "{backdrop:?}");
            a.scroll_key(ScrollKey::PageDown);
            assert_eq!(target(&a), (line + step).min(max), "{backdrop:?}");
            a.scroll_key(ScrollKey::PageUp);
            assert_eq!(target(&a), line, "{backdrop:?}");
            a.scroll_key(ScrollKey::End);
            assert_eq!(target(&a), max, "{backdrop:?}");
            a.scroll_key(ScrollKey::LineDown);
            assert_eq!(target(&a), max, "{backdrop:?}");
            a.scroll_key(ScrollKey::PageDown);
            assert_eq!(target(&a), max, "{backdrop:?}");
            a.scroll_key(ScrollKey::LineUp);
            assert_eq!(target(&a), (max - line).max(0.0), "{backdrop:?}");
            a.scroll_key(ScrollKey::PageUp);
            assert_eq!(target(&a), (max - line - step).max(0.0), "{backdrop:?}");
            a.scroll_key(ScrollKey::Start);
            assert_eq!(target(&a), 0.0, "{backdrop:?}");
            a.scroll_key(ScrollKey::PageDown);
            assert_eq!(target(&a), step.min(max), "{backdrop:?}");
        }
    }

    #[test]
    fn 清單不需要捲動時按鍵沒有作用() {
        for backdrop in [None, Some(1.0)] {
            let mut one = app(Mode::Install, false);
            one.set_backdrop(backdrop);
            one.show_result(&many_kept(1));
            let mut none = app(Mode::Install, false);
            none.set_backdrop(backdrop);
            none.show_result(&Outcome::Cancelled);
            for a in [&mut one, &mut none] {
                a.actions.clear();
                let tick = a.last_tick;
                for key in SCROLL_KEYS {
                    a.scroll_key(key);
                    let Page::Info(i) = &a.page else {
                        panic!("應該是結果頁");
                    };
                    assert_eq!(i.scroll.target, 0.0, "{backdrop:?} {key:?}");
                }
                assert_eq!(a.last_tick, tick, "{backdrop:?}");
                assert!(a.actions.is_empty(), "{backdrop:?}");
            }
        }
        let mut a = app(Mode::Install, false);
        a.actions.clear();
        let tick = a.last_tick;
        for key in SCROLL_KEYS {
            a.scroll_key(key);
            assert!(matches!(&a.page, Page::Drag(d) if d.phase == Phase::Idle));
        }
        assert_eq!(a.last_tick, tick);
        assert!(a.actions.is_empty());
    }

    #[test]
    fn 複製的內容包含標題_說明和全部項目() {
        let mut a = app(Mode::Install, false);
        let mut info = a.info(
            Glyph::Info,
            "標題".into(),
            "第一行\n第二行。第三行。".into(),
            vec!["項目一".into(), "項目二".into(), "項目三".into()],
            Vec::new(),
        );
        info.msg_draw = "繪製用的換行\n不可以複製".into();
        a.page = Page::Info(info);
        a.prev = None;
        a.actions.clear();
        a.copy();
        assert_eq!(
            a.actions,
            vec![Action::Copy(
                "標題\r\n第一行\r\n第二行。第三行。\r\n項目一\r\n項目二\r\n項目三".into()
            )]
        );

        let info = a.info(
            Glyph::Info,
            "只有標題".into(),
            String::new(),
            Vec::new(),
            Vec::new(),
        );
        a.page = Page::Info(info);
        a.actions.clear();
        a.copy();
        assert_eq!(a.actions, vec![Action::Copy("只有標題".into())]);

        let mut a = conflict_page();
        let info = a.info_for(&Outcome::Cancelled);
        a.go_to(Page::Info(info));
        assert!(a.prev.is_some());
        a.actions.clear();
        a.copy();
        assert!(a.actions.is_empty(), "換頁期間不能複製");
    }

    #[test]
    fn 拖曳頁不能複製() {
        let mut a = app(Mode::Install, false);
        a.actions.clear();
        a.copy();
        assert!(a.actions.is_empty());
    }
}

#[cfg(test)]
mod background_tests {
    use super::*;
    use crate::busy::BusyKind;
    use crate::ui::{
        AppIcon, Background, ConflictPrompt, Lang, Scene, ScopeOption, ScopeTarget, Shooter,
    };

    const LANGS: [Lang; 4] = [Lang::ZhTw, Lang::ZhCn, Lang::En, Lang::Ja];

    const LONG_NAME: &str =
        "Northwind 企業級跨平台影像處理與資料同步工作室專業版 Ultimate Edition 2026";

    fn screen(lang: Lang, aspect: Aspect, name: &str) -> Screen {
        Screen {
            mode: Mode::Install,
            lang,
            name: name.into(),
            version: "0.2.0".into(),
            install_path: format!(
                "C:\\Users\\x\\AppData\\Local\\Programs\\{name}\\這是一個很長很長的資料夾名稱"
            ),
            icon: AppIcon::Stock,
            already_installed: false,
            kind: InstallKind::Fresh,
            new_version: "0.2.0".into(),
            conflict: None,
            scope: None,
            blocked: None,
            elevated: false,
            aspect,
            background: None,
            arrow: Arrow::Builtin,
        }
    }

    fn make(screen: Screen, backdrop: Option<f32>) -> App {
        // SAFETY: 一般 COM 呼叫；DirectWrite 的共用工廠不用先初始化 COM
        let dw: IDWriteFactory =
            unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }.expect("DirectWrite");
        let fonts = Fonts::new(&dw, screen.lang).expect("字型");
        let mut screen = screen;
        // 版面看有沒有設定背景圖，內容不會被解碼
        screen.background = backdrop.map(|_| Background {
            image: Vec::new(),
            dark: None,
        });
        let mut app = App::new(96.0, dw, fonts, screen, false, false);
        app.set_backdrop(backdrop);
        app
    }

    fn icon_rect((x, y): (f32, f32)) -> D2D_RECT_F {
        rect(x - 64.0, y - 64.0, x + 64.0, y + 64.0)
    }

    /// 資料夾圖片只有中間的部分看得到，下緣在中心下方 48。
    fn folder_rect((x, y): (f32, f32)) -> D2D_RECT_F {
        rect(x - 57.0, y - 48.0, x + 57.0, y + 48.0)
    }

    fn overlap(a: &D2D_RECT_F, b: &D2D_RECT_F) -> bool {
        a.left < b.right - 0.01
            && b.left < a.right - 0.01
            && a.top < b.bottom - 0.01
            && b.top < a.bottom - 0.01
    }

    fn assert_within(r: &D2D_RECT_F, area: &D2D_RECT_F, context: &str) {
        assert!(
            r.left >= area.left - 0.01
                && r.top >= area.top - 0.01
                && r.right <= area.right + 0.01
                && r.bottom <= area.bottom + 0.01,
            "{context}：{r:?} 超出 {area:?}"
        );
    }

    fn assert_apart(rects: &[D2D_RECT_F], context: &str) {
        for (i, x) in rects.iter().enumerate() {
            for y in &rects[i + 1..] {
                assert!(!overlap(x, y), "{context}：重疊 {x:?} {y:?}");
            }
        }
    }

    /// 名稱在圖片上占的範圍，以加上實色底色時的大小計算。
    fn plate_rect(a: &App, s: &str, (cx, cy): (f32, f32)) -> D2D_RECT_F {
        let half = measure(&a.dw, s, &a.fonts.name, 10_000.0).0.min(NAME_MAX_W) / 2.0 + 8.0;
        rect(cx - half, cy - 11.0, cx + half, cy + 11.0)
    }

    fn close_rect(a: &App) -> D2D_RECT_F {
        let (x, y) = a.layout.close;
        rect(x - 14.0, y - 14.0, x + 14.0, y + 14.0)
    }

    /// 資訊區佔的範圍（目標高度）。
    fn bar_area(a: &App) -> D2D_RECT_F {
        rect(0.0, a.layout.h - a.bar.target, a.layout.w, a.layout.h)
    }

    /// 拖曳頁：圖片區的元素彼此不重疊、不進入資訊區；資訊區的元素都在區內而且不重疊。
    fn check_drag(a: &App, context: &str) {
        let Page::Drag(_) = &a.page else {
            panic!("{context}：應該是拖曳頁");
        };
        let l = a.layout;
        let target = a.tr(texts::TARGET_INSTALL);
        let mut stage = vec![
            icon_rect(l.home),
            folder_rect(l.target),
            plate_rect(a, &a.s.name, l.name_center(false)),
            plate_rect(a, target, l.name_center(true)),
            close_rect(a),
        ];
        let sample = a.stage_sample().expect("背景圖畫面");
        stage.extend(sample.arrow.map(|m| {
            let (x, y) = m.center;
            let (hw, hh) = if l.vertical { (9.0, 11.0) } else { (11.0, 9.0) };
            rect(x - hw, y - hh, x + hw, y + hh)
        }));
        assert_apart(&stage, context);
        let bar = a.drag_bar();
        assert_eq!(a.bar.target, bar.height, "{context}");
        let above = rect(0.0, 0.0, l.w, bar.top);
        for r in &stage {
            assert_within(r, &above, context);
        }
        let area = bar_area(a);
        let mut rows: Vec<D2D_RECT_F> = bar.path.into_iter().collect();
        rows.extend(bar.denied);
        rows.extend(bar.note);
        rows.extend(bar.scope);
        assert_apart(&rows, context);
        for r in &rows {
            assert_within(r, &area, context);
        }
        let m = a.measured.as_ref().expect("量好的寬度");
        if let Some((text, note)) = &m.note {
            let w = l.w - 32.0 - if note.icon { bar::NOTE_ICON } else { 0.0 };
            let h = measure(&a.dw, text, &a.fonts.bar_wrap, w).1;
            assert!(
                h <= note.lines as f32 * bar::LINE + 0.5,
                "{context}：{text}"
            );
        }
        if a.s.scope.is_some() {
            let label = measure(&a.dw, a.tr(texts::SCOPE_OPTION), &a.fonts.bar, 10_000.0).0;
            let r = bar.scope.expect("勾選框");
            assert!(label <= r.right - r.left - 52.0 + 1.0, "{context}");
        }
        assert!(
            m.progress_w + 16.0 + 14.0 < l.w - 16.0 - 100.0,
            "{context}：進度條太短"
        );
    }

    /// 結果頁：標題、說明、清單、按鈕和勾選框都在資訊區內而且不重疊。
    fn check_info(a: &App, context: &str) {
        let Page::Info(i) = &a.page else {
            panic!("{context}：應該是結果頁");
        };
        let l = a.info_bar(i);
        assert_eq!(a.bar.target, l.height, "{context}");
        assert!(l.top >= 56.0 - 0.01, "{context}：上緣 {}", l.top);
        let area = bar_area(a);
        let mut all = vec![l.title];
        all.extend(l.msg);
        all.extend(l.list);
        all.extend(l.buttons.iter().copied());
        assert_apart(&all, context);
        if let Some(d) = &l.desktop {
            // 點擊範圍左右各多 6，和其他元素只檢查看得到的部分
            let ink = rect(d.left + 6.0, d.top + 6.0, d.right - 6.0, d.bottom - 6.0);
            all.push(ink);
            assert_apart(&all, context);
        }
        for r in &all {
            assert_within(r, &area, context);
            assert!(
                r.left >= 15.99 && r.right <= a.layout.w - 15.99,
                "{context}"
            );
        }
        for (b, r) in i.buttons.iter().zip(&l.buttons) {
            let w = measure(&a.dw, &b.label, &a.fonts.button, 10_000.0).0;
            assert!(w <= r.right - r.left, "{context}：{}", b.label);
        }
        let space = a.layout.h - l.height;
        if space >= STAGE_MIN_H {
            let (cx, cy) = (a.layout.w / 2.0, (space / 2.0 - 14.0).round());
            let stage = [
                icon_rect((cx, cy)),
                plate_rect(a, &a.s.name, (cx, cy + 82.0)),
                close_rect(a),
            ];
            assert_apart(&stage, context);
            for r in &stage {
                assert_within(r, &rect(0.0, 0.0, a.layout.w, l.top), context);
            }
        }
    }

    fn drag_states(lang: Lang, aspect: Aspect, name: &str) {
        let ctx = |s: &str| format!("{lang:?} {aspect:?} {name} {s}");
        let kinds = [
            InstallKind::Fresh,
            InstallKind::Upgrade {
                from: "0.2.0".into(),
            },
            InstallKind::Downgrade {
                from: "10.20.30-beta.4".into(),
            },
        ];
        let scope = |enabled| ScopeOption {
            machine: true,
            enabled,
            other: Some(ScopeTarget {
                install_path: "C:\\Program Files\\Haze".into(),
                conflict: None,
            }),
        };
        for kind in kinds {
            for scoped in [false, true] {
                let mut s = screen(lang, aspect, name);
                s.kind = kind.clone();
                s.scope = scoped.then(|| scope(true));
                let mut a = make(s.clone(), Some(1.0));
                check_drag(&a, &ctx("開始"));
                a.shot_denied();
                check_drag(&a, &ctx("拒絕"));
                let mut a = make(s.clone(), Some(0.0));
                a.shot_dragging();
                check_drag(&a, &ctx("拖曳中"));
                let mut a = make(s.clone(), Some(0.0));
                a.shot_working();
                check_drag(&a, &ctx("安裝中"));
                let mut a = make(s, Some(0.0));
                a.shot_waiting();
                check_drag(&a, &ctx("等待權限"));
            }
        }
        for kind in [
            InstallKind::Reinstall {
                from: "0.2.0".into(),
            },
            InstallKind::Unordered {
                from: "2026-測試版".into(),
            },
        ] {
            let mut s = screen(lang, aspect, name);
            s.kind = kind;
            s.scope = Some(scope(false));
            check_drag(&make(s, Some(1.0)), &ctx("重新安裝或比不出新舊"));
        }
    }

    fn result_states(lang: Lang, aspect: Aspect, name: &str) {
        let list: Vec<Item> = (0..8)
            .map(|n| Item::Path(format!("themes\\我的主題很長的名稱 {n} (0.2.0).toml")))
            .collect();
        let apps: Vec<BusyApp> = ["甲", name]
            .iter()
            .map(|n| BusyApp {
                name: n.to_string(),
                kind: BusyKind::Window,
            })
            .collect();
        let installed = |kept: Vec<Item>, left_behind, desktop_shortcut| Outcome::Installed {
            kept,
            left_behind,
            desktop_shortcut,
        };
        let outcomes = [
            installed(vec![], false, false),
            installed(vec![], false, true),
            installed(list.clone(), false, true),
            installed(list.clone(), true, true),
            installed(vec![], true, true),
            Outcome::InstallRolledBack(Cause::DiskFull),
            Outcome::InstallRolledBack(Cause::Blocked),
            Outcome::InstallIncomplete(list.clone()),
            Outcome::Cancelled,
            Outcome::AlreadyInstalled,
            Outcome::InstallInterrupted,
            Outcome::Uninstalled {
                kept: list.clone(),
                more: 3,
                can_recycle: true,
            },
            Outcome::UninstallIncomplete(list.clone()),
            Outcome::InstallInUse(apps.clone()),
            Outcome::AppsLeft {
                apps: apps.clone(),
                forced: false,
            },
            Outcome::AppsLeft {
                apps: apps.clone(),
                forced: true,
            },
            Outcome::UninstallFailed { removed: true },
        ];
        let upgrade = InstallKind::Upgrade {
            from: "0.2.0".into(),
        };
        for kind in [InstallKind::Fresh, upgrade] {
            let mut s = screen(lang, aspect, name);
            s.kind = kind;
            for (n, o) in outcomes.iter().enumerate() {
                let mut a = make(s.clone(), Some(1.0));
                a.show_result(o);
                check_info(&a, &format!("{lang:?} {aspect:?} {name} 結果 {n}"));
            }
        }
        let mut s = screen(lang, aspect, name);
        for blocked in [
            Blocked::LockedToMachine,
            Blocked::LockedToUser,
            Blocked::InstalledInBoth,
        ] {
            s.blocked = Some(blocked);
            check_info(
                &make(s.clone(), Some(1.0)),
                &format!("{lang:?} {aspect:?} {name} {blocked:?}"),
            );
        }
        s.blocked = None;
        for proposed in [None, Some(format!("{name} 2"))] {
            s.conflict = Some(ConflictPrompt {
                existing: name.into(),
                proposed: proposed.clone(),
                proposed_path: proposed,
            });
            let mut a = make(s.clone(), Some(1.0));
            a.shot_conflict();
            check_info(&a, &format!("{lang:?} {aspect:?} {name} 撞名"));
        }
        let mut a = make(screen(lang, aspect, name), Some(1.0));
        a.shot_ending(&apps);
        check_info(&a, &format!("{lang:?} {aspect:?} {name} 正在結束"));
    }

    #[test]
    fn 五種比例和四種語言的拖曳頁() {
        for lang in LANGS {
            for aspect in Aspect::ALL {
                for name in ["Haze", LONG_NAME] {
                    drag_states(lang, aspect, name);
                }
            }
        }
    }

    #[test]
    fn 五種比例和四種語言的結果頁() {
        for lang in LANGS {
            for aspect in Aspect::ALL {
                for name in ["Haze", LONG_NAME] {
                    result_states(lang, aspect, name);
                }
            }
        }
    }

    #[test]
    fn 建立之後才設定背景時_開啟就是結果頁() {
        for lang in LANGS {
            for aspect in Aspect::ALL {
                for blocked in [None, Some(Blocked::InstalledInBoth)] {
                    let mut s = screen(lang, aspect, LONG_NAME);
                    s.already_installed = true;
                    s.blocked = blocked;
                    // `make` 在 `App::new` 之後才呼叫 `set_backdrop`
                    check_info(
                        &make(s, Some(1.0)),
                        &format!("{lang:?} {aspect:?} {blocked:?}"),
                    );
                }
            }
        }
    }

    fn downgrade_screen(aspect: Aspect) -> Screen {
        let mut s = screen(Lang::En, aspect, "Haze");
        s.kind = InstallKind::Downgrade {
            from: "0.2.0".into(),
        };
        s.scope = Some(ScopeOption {
            machine: false,
            enabled: true,
            other: Some(ScopeTarget {
                install_path: "C:\\Haze".into(),
                conflict: None,
            }),
        });
        s
    }

    /// 使用一般長度的名稱和路徑，整台電腦的範圍可以選。
    fn usual(lang: Lang, aspect: Aspect, kind: InstallKind) -> Screen {
        let mut s = screen(lang, aspect, "Dew");
        s.install_path = "C:\\Users\\x\\AppData\\Local\\Programs\\Dew".into();
        s.kind = kind;
        s.new_version = "0.2.0".into();
        s.scope = Some(ScopeOption {
            machine: false,
            enabled: true,
            other: Some(ScopeTarget {
                install_path: "C:\\Program Files\\Dew".into(),
                conflict: None,
            }),
        });
        s
    }

    fn done_outcome() -> Outcome {
        Outcome::Installed {
            kept: vec![],
            left_behind: false,
            desktop_shortcut: true,
        }
    }

    #[test]
    fn 一般情況下資訊區高60() {
        let from = |v: &str| v.to_string();
        for lang in LANGS {
            for aspect in Aspect::ALL {
                for (label, kind) in [
                    ("第一次安裝", InstallKind::Fresh),
                    (
                        "升級",
                        InstallKind::Upgrade {
                            from: from("0.1.0"),
                        },
                    ),
                    (
                        "降版",
                        InstallKind::Downgrade {
                            from: from("0.3.0"),
                        },
                    ),
                ] {
                    let s = usual(lang, aspect, kind);
                    let open = make(s.clone(), Some(1.0));
                    let mut working = make(s.clone(), Some(1.0));
                    working.shot_working();
                    let mut done = make(s.clone(), Some(1.0));
                    done.show_result(&done_outcome());
                    let mut failed = make(s.clone(), Some(1.0));
                    failed.show_result(&Outcome::InstallRolledBack(Cause::DiskFull));
                    assert_eq!(working.bar.target, open.bar.target);
                    for (state, a) in [("開啟", &open), ("完成", &done), ("失敗", &failed)] {
                        let height = a.bar.target;
                        if lang == Lang::ZhTw {
                            assert_eq!(height, 60.0, "{aspect:?} {label} {state}");
                        } else if height != 60.0 {
                            println!("{lang:?} {aspect:?} {label} {state}：{height}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn 失敗頁使用拖曳頁的位置_成功頁置中() {
        for lang in LANGS {
            for aspect in Aspect::ALL {
                let s = usual(lang, aspect, InstallKind::Fresh);
                let mut a = make(s.clone(), Some(1.0));
                let before = a.layout;
                a.show_result(&Outcome::InstallRolledBack(Cause::DiskFull));
                let h = a.home_stage().expect("失敗頁使用原位");
                assert_eq!((h.icon, h.ghost, h.scale), (1.0, 0.0, 1.0));
                assert!(h.dragged.is_none());
                assert_eq!(
                    (a.layout.home, a.layout.target),
                    (before.home, before.target)
                );
                // 圖示不能拖曳
                assert_eq!(a.hit(before.home.0, before.home.1), Hit::None);
                assert_eq!(a.hit(before.target.0, before.target.1), Hit::None);
                let mut a = make(s, Some(1.0));
                a.show_result(&done_outcome());
                assert!(a.home_stage().is_none(), "{lang:?} {aspect:?}");
            }
        }
        // 資訊區太高時不使用原位
        let mut a = make(screen(Lang::ZhTw, Aspect::Wide, "Haze"), Some(1.0));
        a.show_result(&long_done());
        assert!(a.home_stage().is_none());
    }

    #[test]
    fn 安裝中換到失敗頁時圖片區不淡出() {
        for aspect in Aspect::ALL {
            let mut a = make(usual(Lang::ZhTw, aspect, InstallKind::Fresh), Some(1.0));
            a.shot_working();
            a.work_done(Outcome::InstallRolledBack(Cause::DiskFull));
            let mut icon = 0.0;
            let mut fading = 0;
            for _ in 0..360 {
                a.advance(1.0 / 120.0);
                // 原位的資料夾、箭頭和名稱一律以不透明繪製
                let h = a.home_stage().expect("兩個頁面都使用原位");
                assert_eq!(h.scale.round(), 1.0, "{aspect:?}");
                assert!(h.icon >= icon - 0.01, "{aspect:?} {} {icon}", h.icon);
                icon = h.icon;
                fading += u32::from(a.prev.is_some());
            }
            assert!(matches!(a.page, Page::Info(_)) && a.prev.is_none());
            assert!(fading > 0, "應該經過換頁");
            assert_eq!(icon, 1.0);
        }
    }

    #[test]
    fn 撞名詢問頁返回時圖示保持不透明() {
        let mut s = usual(Lang::ZhTw, Aspect::Standard, InstallKind::Fresh);
        s.conflict = Some(ConflictPrompt {
            existing: "Dew".into(),
            proposed: Some("Dew 2".into()),
            proposed_path: Some("C:\\Dew 2".into()),
        });
        let mut a = make(s, Some(1.0));
        a.shot_conflict();
        let Page::Info(i) = &a.page else {
            panic!("應該是詢問頁");
        };
        let back = center(&a.info_bar(i).buttons[0]);
        click(&mut a, back);
        assert!(matches!(a.page, Page::Drag(_)) && a.prev.is_some());
        for _ in 0..360 {
            let h = a.home_stage().expect("兩個頁面都使用原位");
            assert!(h.icon > 0.99 || h.dragged.is_some_and(|d| d.1 == 1.0));
            a.advance(1.0 / 120.0);
        }
    }

    #[test]
    fn 降版警告在資訊區最上面() {
        for aspect in Aspect::ALL {
            let mut a = make(downgrade_screen(aspect), Some(1.0));
            let bar = a.drag_bar();
            let note = bar.note.expect("警告");
            assert!(note.bottom <= bar.path.expect("路徑").top, "{aspect:?}");
            // 勾選框在右邊的正中間，或在警告下面的列
            let scope = bar.scope.expect("勾選框");
            assert!(
                note.bottom <= scope.top || note.right + 16.0 <= scope.left + 6.0,
                "{aspect:?}"
            );
            let before = (a.layout.home, a.layout.target, bar.height);
            a.shot_denied();
            let denied = a.drag_bar();
            assert!(denied.height > before.2, "{aspect:?}");
            assert_eq!((denied.height - before.2) % 20.0, 0.0, "{aspect:?}");
            assert!(
                denied.denied.expect("說明").bottom <= denied.note.expect("警告").top,
                "{aspect:?}"
            );
            // 拒絕說明不改變圖示的位置
            assert_eq!((a.layout.home, a.layout.target), (before.0, before.1));
        }
    }

    #[test]
    fn 切換範圍時資訊區的高度和圖示位置不改變() {
        let long = format!(r"C:\Program Files\{LONG_NAME}\{LONG_NAME}");
        for aspect in Aspect::ALL {
            for lang in LANGS {
                let mut s = screen(lang, aspect, "Haze");
                s.install_path = r"C:\Haze".into();
                s.scope = Some(ScopeOption {
                    machine: false,
                    enabled: true,
                    other: Some(ScopeTarget {
                        install_path: long.clone(),
                        conflict: None,
                    }),
                });
                let mut a = make(s, Some(1.0));
                let before = (a.drag_bar().height, a.drag_bar().scope, a.layout);
                let r = a.drag_bar().scope.expect("勾選框");
                click(&mut a, ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0));
                assert_eq!(a.actions, [Action::SetScope(true)], "{lang:?} {aspect:?}");
                assert_eq!(a.s.install_path, long);
                let after = (a.drag_bar().height, a.drag_bar().scope, a.layout);
                assert_eq!(before, after, "{lang:?} {aspect:?}");
                check_drag(&a, &format!("{lang:?} {aspect:?} 切換之後"));
            }
        }
    }

    fn click(a: &mut App, (x, y): (f32, f32)) {
        a.mouse_move(x, y);
        a.mouse_down(x, y);
        a.mouse_up(x, y, false);
    }

    fn center(r: &D2D_RECT_F) -> (f32, f32) {
        ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0)
    }

    fn settle(a: &mut App) {
        for _ in 0..240 {
            a.advance(1.0 / 120.0);
        }
    }

    #[test]
    fn 開始安裝到完成的每一格() {
        for aspect in Aspect::ALL {
            for scoped in [false, true] {
                let mut s = downgrade_screen(aspect);
                if !scoped {
                    s.scope = None;
                }
                let mut a = make(s, Some(1.0));
                let (home, target) = (a.layout.home, a.layout.target);
                a.mouse_down(home.0, home.1);
                a.mouse_move(target.0, target.1);
                a.mouse_up(target.0, target.1, false);
                let drag_h = a.drag_bar().height;
                for frame in 0..120 {
                    a.advance(1.0 / 120.0);
                    assert_eq!(a.bar.x, drag_h, "{aspect:?} 第 {frame} 格");
                    let Page::Drag(d) = &a.page else {
                        panic!("應該是拖曳頁");
                    };
                    let bv = d.bar_vis.x.clamp(0.0, 1.0);
                    // 原本的各列和進度不同時出現
                    assert!((1.0 - 2.0 * bv).max(0.0) * (2.0 * bv - 1.0).max(0.0) == 0.0);
                }
                a.work_progress(0.5);
                a.work_done(long_done());
                let mut last = drag_h;
                let mut grew = false;
                for frame in 0..360 {
                    // 進度條補滿之後停 180 ms 才換頁，這段時間以真實的時間計算
                    if frame == 180 {
                        std::thread::sleep(Duration::from_millis(200));
                    }
                    a.advance(1.0 / 120.0);
                    if matches!(a.page, Page::Info(_)) {
                        grew = true;
                        check_info(&a, &format!("{aspect:?} {scoped} 第 {frame} 格"));
                    }
                    // 高度只朝目標移動，不超過再回來
                    let (now, goal) = (a.bar.x, a.bar.target);
                    assert!(now >= last - 0.01, "{aspect:?} 第 {frame} 格 {now} {last}");
                    assert!(now <= goal + 0.31, "{aspect:?} 第 {frame} 格 {now} {goal}");
                    last = now;
                }
                assert!(grew, "應該換到完成頁");
                assert_eq!(a.bar.x, a.bar.target);
            }
        }
    }

    #[test]
    fn 高度還在改變時只點得到畫出來的部分() {
        let mut a = make(screen(Lang::ZhTw, Aspect::Portrait, "Haze"), Some(1.0));
        a.work_done(long_done());
        a.show_result(&long_done());
        a.bar.x = 60.0;
        let Page::Info(i) = &a.page else {
            panic!("應該是結果頁");
        };
        let l = a.info_bar(i);
        let (upper, lower) = (center(&l.list.expect("清單")), center(&l.buttons[2]));
        assert_eq!(a.hit(upper.0, upper.1), Hit::None);
        a.bar.x = a.bar.target;
        assert_eq!(a.hit(upper.0, upper.1), Hit::Box);
        assert_eq!(a.hit(lower.0, lower.1), Hit::Button(2));
    }

    #[test]
    fn 減少動態時高度直接換成新的值() {
        let mut a = make(screen(Lang::ZhTw, Aspect::Standard, "Haze"), Some(1.0));
        a.reduced = true;
        a.work_done(long_done());
        for _ in 0..3 {
            a.advance(1.0 / 30.0);
        }
        a.show_result(&Outcome::Cancelled);
        a.go_to(Page::Drag(Drag::new(Mode::Install)));
        assert_eq!(a.bar.x, a.drag_bar().height);
    }

    #[test]
    fn 滑鼠和鍵盤操作完成頁和清單() {
        for aspect in Aspect::ALL {
            let new = || {
                let mut a = make(screen(Lang::ZhTw, aspect, "Haze"), Some(1.0));
                a.show_result(&long_done());
                a
            };
            let layout = |a: &App| {
                let Page::Info(i) = &a.page else {
                    panic!("應該是結果頁");
                };
                a.info_bar(i)
            };
            let mut a = new();
            let l = layout(&a);
            click(&mut a, center(&l.desktop.expect("勾選框")));
            assert_eq!(a.actions, [Action::SetDesktopShortcut(false)], "{aspect:?}");
            click(&mut a, center(&l.buttons[0]));
            assert_eq!(a.actions.last(), Some(&Action::ShowFolder), "{aspect:?}");
            click(&mut a, center(&l.buttons[1]));
            assert!(a.quit, "{aspect:?}");
            let mut a = new();
            click(&mut a, center(&l.buttons[2]));
            assert_eq!(a.actions, [Action::OpenApp], "{aspect:?}");

            // 清單可以捲到最後一行
            let mut a = new();
            let (x, y) = center(&l.list.expect("清單"));
            for _ in 0..20 {
                a.wheel(x, y, -120.0);
            }
            settle(&mut a);
            let Page::Info(i) = &a.page else {
                panic!("應該是結果頁");
            };
            let list = l.list.expect("清單");
            let content = i.lines.len() as f32 * 18.0 + 16.0;
            assert!(content > list.bottom - list.top, "{aspect:?}");
            assert_eq!(i.scroll.target, content - (list.bottom - list.top));

            // Tab 走完三個按鈕和勾選框，空白鍵切換勾選框
            let mut a = new();
            for _ in 0..4 {
                a.tab(false);
            }
            a.space();
            assert_eq!(a.actions, [Action::SetDesktopShortcut(false)], "{aspect:?}");
            a.enter();
            assert_eq!(a.actions.last(), Some(&Action::OpenApp), "{aspect:?}");
        }
    }

    #[test]
    fn 沒有背景圖時不使用資訊區() {
        for aspect in Aspect::ALL {
            let mut s = screen(Lang::ZhTw, aspect, "Haze");
            s.scope = downgrade_screen(aspect).scope;
            let mut a = make(s, None);
            assert_eq!(a.layout, Layout::new(aspect), "{aspect:?}");
            assert!(a.stage_sample().is_none() && a.measured.is_none());
            let r = a.scope_rect();
            assert_eq!((r.top + r.bottom) / 2.0, a.layout.opt_y, "{aspect:?}");
            a.show_result(&long_done());
            let Page::Info(i) = &a.page else {
                panic!("應該是結果頁");
            };
            assert_eq!(
                a.info_layout(i).buttons[0].bottom - a.info_layout(i).buttons[0].top,
                32.0
            );
            assert_eq!(a.bar.x, 0.0);
        }
        // 解除安裝畫面沒有背景圖時也一樣
        let mut s = screen(Lang::ZhTw, Aspect::Standard, "Haze");
        s.mode = Mode::Uninstall;
        assert!(make(s, None).stage_sample().is_none());
    }

    // ---------- 解除安裝畫面的背景圖（任務單 201） ----------

    fn uninstall_screen(lang: Lang, aspect: Aspect, name: &str) -> Screen {
        let mut s = screen(lang, aspect, name);
        s.mode = Mode::Uninstall;
        s
    }

    /// 整台電腦範圍的解除安裝畫面，還沒有系統管理員權限。
    fn machine_uninstall_screen(lang: Lang, aspect: Aspect, name: &str) -> Screen {
        let mut s = uninstall_screen(lang, aspect, name);
        s.scope = Some(ScopeOption {
            machine: true,
            enabled: false,
            other: None,
        });
        s
    }

    /// 資源回收筒圖片看得到的範圍。
    fn trash_rect((x, y): (f32, f32)) -> D2D_RECT_F {
        // 依照圖片不透明的部分換算成 128 的大小
        rect(x - 46.0, y - 58.0, x + 46.0, y + 56.0)
    }

    fn check_uninstall_drag(a: &App, context: &str) {
        let Page::Drag(d) = &a.page else {
            panic!("{context}：應該是拖曳頁");
        };
        let l = a.layout;
        let sample = a.stage_sample().expect("背景圖畫面");
        assert_eq!(sample.names[1].text, a.tr(texts::TARGET_TRASH), "{context}");
        let mut stage = vec![
            icon_rect(l.home),
            trash_rect(l.target),
            plate_rect(a, &a.s.name, l.name_center(false)),
            close_rect(a),
        ];
        stage.extend(sample.arrow.as_ref().map(|m| {
            let (x, y) = m.center;
            let (hw, hh) = if l.vertical { (9.0, 11.0) } else { (11.0, 9.0) };
            rect(x - hw, y - hh, x + hw, y + hh)
        }));
        let target = a.tr(texts::TARGET_TRASH);
        let mut plate = plate_rect(a, target, a.target_name_center());
        // 有盾牌時實色底色向左延伸，延伸後仍然不能碰到其他元素
        if let Some(shield) = a.staged_shield_rect() {
            let text_left = a.target_name_center().0 - a.name_width(1) / 2.0;
            assert!(shield.right <= text_left, "{context}");
            plate = App::name_plate(a.target_name_center(), a.name_width(1), Some(shield.left));
            assert_within(&shield, &plate, context);
        }
        stage.push(plate);
        assert_apart(&stage, context);
        let bar = a.drag_bar();
        assert_eq!(a.bar.target, bar.height, "{context}");
        assert_eq!(bar.height, 60.0, "{context}");
        assert!(bar.scope.is_none() && bar.note.is_none(), "{context}");
        let above = rect(0.0, 0.0, l.w, bar.top);
        for r in &stage {
            assert_within(r, &above, context);
        }
        let area = bar_area(a);
        let mut rows: Vec<D2D_RECT_F> = bar.path.into_iter().collect();
        rows.extend(bar.denied);
        assert_apart(&rows, context);
        for r in &rows {
            assert_within(r, &area, context);
        }
        let (shown, _, change) = a.bar_path_parts(bar.path.expect("路徑"));
        assert!(change.is_none(), "{context}");
        let w = measure(&a.dw, &shown, &a.fonts.bar_path, 100_000.0).0;
        assert!(w <= l.w - 32.0, "{context}：{shown}");
        for text in [texts::DENIED, texts::WAITING_ELEVATION] {
            let w = measure(&a.dw, a.tr(text), &a.fonts.bar, 100_000.0).0;
            assert!(w <= l.w - 32.0, "{context}");
        }
        let m = a.measured.as_ref().expect("量好的寬度");
        let end = a.uninstall_bar_end(d.undo.x);
        assert!(
            end - (bar::PAD + m.progress_w + PROGRESS_GAP) >= UNDO_BAR_MIN_W,
            "{context}：進度條太短"
        );
    }

    #[test]
    fn 解除安裝_五種比例和四種語言的拖曳頁() {
        for lang in LANGS {
            for aspect in Aspect::ALL {
                for name in ["Haze", LONG_NAME] {
                    for machine in [false, true] {
                        let s = if machine {
                            machine_uninstall_screen(lang, aspect, name)
                        } else {
                            uninstall_screen(lang, aspect, name)
                        };
                        let ctx = |x: &str| format!("{lang:?} {aspect:?} {name} {machine} {x}");
                        let mut a = make(s.clone(), Some(1.0));
                        check_uninstall_drag(&a, &ctx("開始"));
                        a.shot_dragging();
                        check_uninstall_drag(&a, &ctx("拖曳中"));
                        a.shot_working();
                        check_uninstall_drag(&a, &ctx("解除安裝中"));
                        let mut a = make(s, Some(0.0));
                        if machine {
                            a.shot_waiting();
                            check_uninstall_drag(&a, &ctx("等待權限"));
                            let mut a = make(a.s.clone(), Some(0.0));
                            a.shot_denied();
                            check_uninstall_drag(&a, &ctx("沒有取得權限"));
                        } else {
                            a.shot_grace();
                            check_uninstall_drag(&a, &ctx("可以復原"));
                        }
                    }
                }
            }
        }
    }

    /// 全部的解除安裝結果。
    fn uninstall_outcomes(name: &str) -> Vec<Outcome> {
        let list: Vec<Item> = (0..8)
            .map(|n| Item::Path(format!("themes\\我的主題很長的名稱 {n} (0.2.0).toml")))
            .collect();
        let apps: Vec<BusyApp> = ["甲", name]
            .iter()
            .map(|n| BusyApp {
                name: n.to_string(),
                kind: BusyKind::Window,
            })
            .collect();
        let done = |kept: Vec<Item>, more, can_recycle| Outcome::Uninstalled {
            kept,
            more,
            can_recycle,
        };
        vec![
            done(vec![], 0, false),
            done(list.clone(), 3, true),
            done(list.clone(), 0, false),
            done(list[..4].to_vec(), 0, true),
            Outcome::UninstallIncomplete(list),
            Outcome::UninstallInUse(apps.clone()),
            Outcome::AppsLeft {
                apps: apps.clone(),
                forced: false,
            },
            Outcome::AppsLeft { apps, forced: true },
            Outcome::UninstallFailed { removed: false },
            Outcome::UninstallFailed { removed: true },
            Outcome::UninstallInterrupted,
            Outcome::ElevationDenied,
        ]
    }

    /// 有保留檔案的結果頁按下「移到資源回收筒」之後可能收到的結果。
    fn recycle_results() -> Vec<Option<Recycled>> {
        let items = |n: usize| {
            (0..n)
                .map(|i| Item::Path(format!("設定 {i}.json")))
                .collect::<Vec<_>>()
        };
        let result = |moved, files, dirs| {
            Some(Recycled {
                moved,
                files: items(files),
                dirs: items(dirs),
                more: 0,
            })
        };
        vec![None, result(8, 0, 0), result(2, 6, 1), result(1, 0, 3)]
    }

    fn check_uninstall_result(a: &App, context: &str) {
        check_info(a, context);
        let Page::Info(i) = &a.page else {
            panic!("{context}：應該是結果頁");
        };
        let top = a.info_bar(i).top;
        if i.glyph == Glyph::Check {
            assert!(!a.at_home(&a.page), "{context}");
        } else if a.at_home(&a.page) {
            let plate = plate_rect(a, a.tr(texts::TARGET_TRASH), a.target_name_center());
            assert!(plate.bottom <= top, "{context}");
        }
    }

    #[test]
    fn 解除安裝_五種比例和四種語言的結果頁() {
        for lang in LANGS {
            for aspect in Aspect::ALL {
                for name in ["Haze", LONG_NAME] {
                    let s = uninstall_screen(lang, aspect, name);
                    let ctx = |x: String| format!("{lang:?} {aspect:?} {name} {x}");
                    for (n, o) in uninstall_outcomes(name).iter().enumerate() {
                        let mut a = make(s.clone(), Some(1.0));
                        a.show_result(o);
                        check_uninstall_result(&a, &ctx(format!("結果 {n}")));
                    }
                    let kept = &uninstall_outcomes(name)[1];
                    let mut a = make(s.clone(), Some(1.0));
                    a.show_result(kept);
                    a.shot_recycle(None);
                    check_uninstall_result(&a, &ctx("等待資源回收筒".into()));
                    for (n, result) in recycle_results().into_iter().enumerate() {
                        let mut a = make(s.clone(), Some(1.0));
                        a.show_result(kept);
                        a.shot_recycle(Some(result));
                        check_uninstall_result(&a, &ctx(format!("移動結果 {n}")));
                    }
                    let mut a = make(s, Some(1.0));
                    a.shot_ending(&[]);
                    check_uninstall_result(&a, &ctx("正在結束".into()));
                }
            }
        }
    }

    #[test]
    fn 解除安裝_有背景圖時復原在資訊區的右邊() {
        for lang in LANGS {
            for aspect in Aspect::ALL {
                for name in ["Haze", LONG_NAME] {
                    let ctx = format!("{lang:?} {aspect:?} {name}");
                    let s = uninstall_screen(lang, aspect, name);
                    let mut a = make(s.clone(), Some(1.0));
                    a.shot_grace();
                    let r = a.undo_rect();
                    let top = a.drag_bar().top;
                    assert_eq!(r.right, a.layout.w - 16.0, "{ctx}");
                    assert_eq!((r.top, r.bottom), (top + 15.0, top + 45.0), "{ctx}");
                    assert_eq!(r.right - r.left, a.button_width(a.tr(texts::UNDO)), "{ctx}");
                    let m = a.measured.as_ref().expect("量好的寬度");
                    let text = measure(&a.dw, a.progress_text(), &a.fonts.bar, 100_000.0).0;
                    assert!(text <= m.progress_w + 1.0, "{ctx}：進度文字放不下");
                    let from = 16.0 + m.progress_w + 14.0;
                    let end = a.uninstall_bar_end(1.0);
                    assert_eq!(end, r.left - 14.0, "{ctx}");
                    assert!(end - from >= 60.0, "{ctx}：進度條 {}", end - from);

                    // 滑鼠
                    click_at(&mut a, center(&r));
                    let Page::Drag(d) = &a.page else {
                        panic!("{ctx}：應該是拖曳頁");
                    };
                    assert!(d.grace.is_none() && d.phase == Phase::Returning, "{ctx}");

                    // 鍵盤
                    let mut a = make(s, Some(1.0));
                    a.shot_grace();
                    a.tab(false);
                    a.space();
                    let Page::Drag(d) = &a.page else {
                        panic!("{ctx}：應該是拖曳頁");
                    };
                    assert!(d.grace.is_none(), "{ctx}");
                    assert!(!a.actions.contains(&Action::Start), "{ctx}");
                }
            }
        }
    }

    #[test]
    fn 解除安裝_復原看得到之後才能按() {
        for aspect in Aspect::ALL {
            let mut a = make(uninstall_screen(Lang::ZhTw, aspect, "Haze"), Some(1.0));
            a.shot_grace();
            let at = center(&a.undo_rect());
            // 不透明度是 `undo × (2 × bar_vis - 1)`
            for (undo, bar_vis, ready) in [
                (1.0, 0.5, false),
                (1.0, 0.6, false),
                (0.5, 0.75, false),
                (1.0, 0.7, true),
                (0.5, 1.0, true),
            ] {
                let Page::Drag(d) = &mut a.page else {
                    panic!("應該是拖曳頁");
                };
                d.undo.x = undo;
                d.bar_vis.x = bar_vis;
                assert_eq!(a.undo_ready(), ready, "{aspect:?} {undo} {bar_vis}");
                assert_eq!(a.hit(at.0, at.1) == Hit::Button(0), ready);
            }
        }
        // 沒有背景圖時按鈕不在資訊區裡，只看它自己的不透明度
        let mut a = make(uninstall_screen(Lang::ZhTw, Aspect::Standard, "Haze"), None);
        a.shot_grace();
        let Page::Drag(d) = &mut a.page else {
            panic!("應該是拖曳頁");
        };
        d.undo.x = 0.31;
        d.bar_vis.x = 0.0;
        assert!(a.undo_ready());
    }

    #[test]
    fn 解除安裝_實色底色把盾牌包含在內() {
        for lang in LANGS {
            for aspect in Aspect::ALL {
                let a = make(machine_uninstall_screen(lang, aspect, "Haze"), Some(1.0));
                let shield = a.staged_shield_rect().expect("盾牌");
                let (cx, cy) = a.target_name_center();
                let width = a.name_width(1);
                let plate = App::name_plate((cx, cy), width, Some(shield.left));
                assert_within(&shield, &plate, &format!("{lang:?} {aspect:?}"));
                let left = shield.left - plate.left;
                let right = plate.right - (cx + width / 2.0);
                assert!((left - 8.0).abs() < 0.01 && (right - 8.0).abs() < 0.01);
                assert!(((plate.left + plate.right) / 2.0 - a.layout.target.0).abs() < 0.01);
                // 沒有盾牌時底色以名稱為中心
                let plain = App::name_plate((cx, cy), width, None);
                assert!(((plain.left + plain.right) / 2.0 - cx).abs() < 0.01);
            }
        }
    }

    /// 按在指定的位置。按鈕應該點得到。
    fn click_at(a: &mut App, (x, y): (f32, f32)) {
        assert_eq!(a.hit(x, y), Hit::Button(0), "按鈕應該點得到");
        a.mouse_down(x, y);
        a.mouse_up(x, y, false);
    }

    #[test]
    fn 解除安裝_復原淡出時進度條變寬() {
        for aspect in Aspect::ALL {
            let a = make(uninstall_screen(Lang::ZhTw, aspect, "Haze"), Some(1.0));
            let full = a.layout.w - 16.0;
            let used = a.button_width(a.tr(texts::UNDO)) + 14.0;
            assert_eq!(a.uninstall_bar_end(1.0), full - used);
            assert_eq!(a.uninstall_bar_end(0.5), full - used * 0.5);
            assert_eq!(a.uninstall_bar_end(0.0), full);
            // 彈簧超出範圍時不跟著超出
            assert_eq!(a.uninstall_bar_end(1.2), full - used);
            assert_eq!(a.uninstall_bar_end(-0.2), full);
        }
    }

    #[test]
    fn 解除安裝_整台電腦沒有勾選框也沒有復原() {
        for aspect in Aspect::ALL {
            let mut a = make(
                machine_uninstall_screen(Lang::ZhTw, aspect, "Haze"),
                Some(1.0),
            );
            assert_eq!(a.drag_bar().height, 60.0);
            assert!(a.drag_bar().scope.is_none());
            assert!(a.measured.as_ref().expect("量好的寬度").scope_w.is_none());
            let mid = bar_area(&a).top + 30.0;
            for x in (20..a.layout.w as u32 - 20).step_by(20) {
                assert_eq!(a.hit(x as f32, mid), Hit::None, "{aspect:?}");
            }
            a.tab(false);
            a.enter();
            assert_eq!(a.actions, [Action::Start]);
            for _ in 0..120 {
                a.advance(1.0 / 60.0);
                assert!(!a.undo_ready());
            }
            let Page::Drag(d) = &a.page else {
                panic!("應該是拖曳頁");
            };
            assert_eq!(a.uninstall_bar_end(d.undo.x), a.layout.w - 16.0);
        }
    }

    #[test]
    fn 解除安裝_盾牌和名稱合起來置中() {
        for lang in LANGS {
            for aspect in Aspect::ALL {
                let a = make(machine_uninstall_screen(lang, aspect, "Haze"), Some(1.0));
                let (cx, cy) = a.target_name_center();
                let shield = a.staged_shield_rect().expect("盾牌");
                let half = a.name_width(1) / 2.0;
                let (x, y) = a.layout.target;
                assert_eq!(cx, x + 11.0, "{lang:?} {aspect:?}");
                assert_eq!(cy, y + 82.0);
                assert!(((shield.left + cx + half) / 2.0 - x).abs() < 0.01);
                assert!((cx - half - shield.right - 6.0).abs() < 0.01);
                assert_eq!(shield.right - shield.left, 16.0);
                assert!(((shield.top + shield.bottom) / 2.0 - cy).abs() < 0.01);
                let sample = a.stage_sample().expect("背景圖畫面");
                assert_eq!(sample.names[1].center, (cx, cy));
            }
        }
        // 目前使用者，以及已經有權限時沒有盾牌
        let mut elevated = machine_uninstall_screen(Lang::ZhTw, Aspect::Standard, "Haze");
        elevated.elevated = true;
        for s in [
            uninstall_screen(Lang::ZhTw, Aspect::Standard, "Haze"),
            elevated,
        ] {
            let a = make(s, Some(1.0));
            assert!(a.staged_shield_rect().is_none());
            let (x, y) = a.layout.target;
            assert_eq!(a.target_name_center(), (x, y + 82.0));
        }
    }

    #[test]
    fn 解除安裝_完成頁只留下背景圖() {
        for aspect in Aspect::ALL {
            let screen = || uninstall_screen(Lang::ZhTw, aspect, "Haze");
            let check = |a: &App, done: bool, context: &str| {
                assert_eq!(a.uninstall_done(&a.page), done, "{aspect:?} {context}");
                if done {
                    assert!(a.home_stage().is_none(), "{aspect:?} {context}");
                }
            };
            for (n, o) in uninstall_outcomes("Haze").iter().enumerate() {
                let mut a = make(screen(), Some(1.0));
                a.show_result(o);
                // 前四種是完成頁，其餘是未完成、失敗和使用中等結果頁
                check(
                    &a,
                    matches!(o, Outcome::Uninstalled { .. }),
                    &format!("結果 {n}"),
                );
            }
            for (n, result) in recycle_results().into_iter().enumerate() {
                let mut a = make(screen(), Some(1.0));
                a.show_result(&uninstall_outcomes("Haze")[1]);
                a.start_recycle();
                a.recycle_done(result);
                check(&a, true, &format!("移動結果 {n}"));
            }
        }
        // 拖曳頁的回收筒是空的，收下之後裝滿，失敗頁換回空的
        let mut a = make(
            uninstall_screen(Lang::ZhTw, Aspect::Standard, "Haze"),
            Some(1.0),
        );
        let full = |a: &App| a.home_stage().expect("使用原位").full;
        assert_eq!(full(&a), 0.0);
        a.shot_working();
        assert_eq!(full(&a), 1.0);
        a.work_done(Outcome::UninstallFailed { removed: false });
        settle(&mut a);
        assert_eq!(full(&a), 0.0);
    }

    #[test]
    fn 解除安裝_完成時圖片區的淡出比一般換頁慢() {
        let mut a = make(
            uninstall_screen(Lang::ZhTw, Aspect::Standard, "Haze"),
            Some(1.0),
        );
        let failed = Outcome::UninstallFailed { removed: false };
        for (outcome, expected) in [
            (uninstall_outcomes("Haze").remove(0), [1.0, 0.65, 0.0]),
            (failed, [1.0, 0.0, 0.0]),
        ] {
            a.show_result(&outcome);
            for (f, alpha) in [0.0, 0.35, 1.0].into_iter().zip(expected) {
                let got = a.stage_out(f);
                assert!((got - alpha).abs() < 0.001, "{outcome:?} {f} {got}");
            }
        }
    }

    #[test]
    fn 安裝_完成時圖片區的淡出不變() {
        let mut a = make(screen(Lang::ZhTw, Aspect::Standard, "Haze"), Some(1.0));
        a.show_result(&long_done());
        assert_eq!(a.stage_out(0.35), 0.0);
    }

    #[test]
    fn 解除安裝_完成頁的像素和背景圖相同() {
        /// `TINY_PNG` 唯一的像素，順序是 BGRA。
        const COLOR: [u8; 4] = [0x80, 0x40, 0x20, 0xff];
        let shooter = Shooter::new(Lang::ZhTw, 1.0).unwrap();
        for aspect in Aspect::ALL {
            let mut s = uninstall_screen(Lang::ZhTw, aspect, "Haze");
            s.background = Some(Background {
                image: TINY_PNG.to_vec(),
                dark: None,
            });
            let done = uninstall_outcomes("Haze").remove(0);
            let shot = shooter
                .render(&s, &Scene::Result(done.clone()), false)
                .unwrap();

            let mut a = make(s, Some(0.0));
            a.show_result(&done);
            let Page::Info(i) = &a.page else {
                panic!("應該是結果頁");
            };
            let top = a.info_bar(i).top.floor() as u32;
            let (cx, cy) = a.layout.close;
            assert!(top > 0 && top < shot.height, "{aspect:?}");
            for y in 0..top {
                for x in 0..shot.width {
                    // 關閉按鈕和它的光暈
                    if (x as f32 - cx).abs() <= 32.0 && (y as f32 - cy).abs() <= 32.0 {
                        continue;
                    }
                    let at = ((y * shot.width + x) * 4) as usize;
                    let pixel = &shot.pixels[at..at + 4];
                    assert!(
                        pixel.iter().zip(COLOR).all(|(&p, c)| p.abs_diff(c) <= 1),
                        "{aspect:?} ({x}, {y}) {pixel:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn 解除安裝_沒有背景圖時和以前相同() {
        for lang in LANGS {
            for aspect in Aspect::ALL {
                let plain = uninstall_screen(lang, aspect, "Haze");
                // 有設定背景但是畫不出來（解不開或高對比）
                let mut unusable = make(plain.clone(), Some(1.0));
                unusable.set_backdrop(None);
                let mut a = make(plain.clone(), None);
                assert_eq!(a.layout, Layout::new(aspect));
                assert_eq!(unusable.layout, a.layout);
                assert!(unusable.stage_sample().is_none());
                assert_eq!(unusable.progress, a.progress);
                let w = (measure(&a.dw, a.tr(texts::UNDO), &a.fonts.button, 300.0).0 + 48.0)
                    .max(88.0)
                    .round();
                let x = ((a.layout.w - w) / 2.0).round();
                let top = a.layout.undo_top;
                let expected = rect(x, top, x + w, top + 32.0);
                assert_eq!(a.undo_rect(), expected);
                assert_eq!(unusable.undo_rect(), expected);

                // 每一種比例的內容都在視窗內
                let window = rect(0.0, 0.0, a.layout.w, a.layout.h);
                let l = a.layout;
                let label_y = App::label_y(l.target.1);
                for r in [
                    icon_rect(l.home),
                    trash_rect(l.target),
                    rect(0.0, label_y, 1.0, label_y + 38.0),
                    rect(0.0, a.progress_y(), 1.0, a.progress_y() + 26.0),
                    rect(0.0, 340.0 + l.dy, 1.0, 356.0 + l.dy),
                    expected,
                ] {
                    assert_within(&r, &window, &format!("{lang:?} {aspect:?}"));
                }
                for o in uninstall_outcomes("Haze") {
                    a.show_result(&o);
                    unusable.show_result(&o);
                    let (Page::Info(i), Page::Info(j)) = (&a.page, &unusable.page) else {
                        panic!("應該是結果頁");
                    };
                    let (x, y) = (a.info_layout(i), unusable.info_layout(j));
                    assert_eq!(x.buttons, y.buttons);
                    assert_eq!(x.box_r, y.box_r);
                    let rects = x.buttons.iter().chain(&x.box_r);
                    for r in rects {
                        assert_within(r, &window, &format!("{lang:?} {aspect:?} {o:?}"));
                    }
                }
            }
        }
    }

    #[test]
    fn 圖片的明暗和資訊區的主題互不影響() {
        for dark_system in [false, true] {
            for luminance in [0.0, 0.1799, 0.18, 1.0] {
                let mut a = make(screen(Lang::ZhTw, Aspect::Standard, "Haze"), Some(1.0));
                a.dark = dark_system;
                a.set_backdrop(Some(luminance));
                let theme = if dark_system { DARK } else { LIGHT };
                assert_eq!(a.theme().bg, theme.bg);
                assert_eq!(a.theme().text, theme.text);
                assert_eq!(a.is_dark(), dark_system);
                let sample = a.stage_sample().expect("背景圖畫面");
                assert_eq!(sample.dark_image, luminance < 0.18);
                // 陰影的深淺看圖片
                let k = if luminance < 0.18 { 1.6 } else { 1.0 };
                assert_eq!(a.shadow_strength(), k);
            }
        }
    }

    #[test]
    fn 靜止時兩個圖示使用相同的陰影() {
        for aspect in Aspect::ALL {
            let mut a = make(screen(Lang::ZhTw, aspect, "Haze"), Some(0.0));
            let lift = |a: &App| {
                let Page::Drag(d) = &a.page else {
                    panic!("應該是拖曳頁");
                };
                d.lift.x
            };
            assert_eq!(shadow_layers(lift(&a)), shadow_layers(REST_LIFT));
            // 拿起來之後只有 App 圖示改變，放開彈回原位之後相同
            let home = a.layout.home;
            a.mouse_down(home.0, home.1);
            settle(&mut a);
            assert!(lift(&a) > 0.9);
            a.mouse_up(home.0, home.1, false);
            settle(&mut a);
            assert_eq!(shadow_layers(lift(&a)), shadow_layers(REST_LIFT));
        }
    }

    #[test]
    fn 路徑固定顯示在資訊區() {
        // 路徑不需要滑鼠移上去
        let a = make(screen(Lang::ZhTw, Aspect::Standard, "Haze"), Some(1.0));
        let bar = a.drag_bar();
        assert_eq!(bar.height, 60.0);
        let path = bar.path.expect("路徑");
        let path_w = a.measured.as_ref().expect("量好的寬度").path_w;
        assert!(path.right - path.left >= path_w.min(500.0));
        assert!(path.top >= bar.top);
    }

    #[test]
    fn 五種比例都能用滑鼠和鍵盤完成拖曳() {
        for aspect in Aspect::ALL {
            let mut a = make(screen(Lang::ZhTw, aspect, "Haze"), Some(1.0));
            let l = a.layout;
            assert_eq!(a.hit(l.home.0, l.home.1), Hit::AppIcon, "{aspect:?}");
            assert_eq!(a.hit(l.target.0, l.target.1), Hit::Target, "{aspect:?}");
            assert_eq!(a.hit(l.close.0, l.close.1), Hit::Close, "{aspect:?}");
            assert!(a.drags_window(l.w / 2.0, 10.0), "{aspect:?}");
            a.mouse_down(l.home.0, l.home.1);
            a.mouse_move(l.target.0, l.target.1);
            a.mouse_up(l.target.0, l.target.1, false);
            assert_eq!(a.actions, [Action::Start], "{aspect:?}");

            let mut a = make(screen(Lang::ZhTw, aspect, "Haze"), Some(1.0));
            a.enter();
            assert_eq!(a.actions, [Action::Start], "{aspect:?}");

            // 結果頁的按鈕畫在哪裡就點在哪裡
            a.show_result(&Outcome::Cancelled);
            let Page::Info(i) = &a.page else {
                panic!("應該是結果頁");
            };
            let r = a.info_layout(i).buttons[0];
            let at = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
            assert_eq!(a.hit(at.0, at.1), Hit::Button(0), "{aspect:?}");
        }
    }

    /// 1×1 的 PNG。
    const TINY_PNG: [u8; 69] = [
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90,
        0x77, 0x53, 0xde, 0x00, 0x00, 0x00, 0x0c, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x50,
        0x70, 0x68, 0x00, 0x00, 0x01, 0x64, 0x00, 0xe1, 0xc7, 0x13, 0xc9, 0xf6, 0x00, 0x00, 0x00,
        0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];

    #[test]
    fn 損壞的圖片和空的內容和很小的圖片都不會當掉() {
        let dir = std::env::temp_dir().join(format!("dew-bg-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let shooter = Shooter::new(Lang::ZhTw, 1.0).unwrap();
        let cases: [(&str, Vec<u8>, bool); 4] = [
            ("empty", Vec::new(), false),
            ("garbage", b"not an image".to_vec(), false),
            ("truncated", TINY_PNG[..40].to_vec(), false),
            ("tiny", TINY_PNG.to_vec(), true),
        ];
        // SAFETY: `Shooter::new` 已經初始化 COM
        let wic: windows::Win32::Graphics::Imaging::IWICImagingFactory = unsafe {
            windows::Win32::System::Com::CoCreateInstance(
                &windows::Win32::Graphics::Imaging::CLSID_WICImagingFactory,
                None,
                windows::Win32::System::Com::CLSCTX_INPROC_SERVER,
            )
        }
        .unwrap();
        for (name, image, decodes) in cases {
            let background = Background {
                image: image.clone(),
                dark: Some(image),
            };
            let sources = BackgroundSources::load(&wic, Some(&background));
            assert_eq!(sources.pick(false).is_some(), decodes, "{name}");
            assert_eq!(sources.pick(true).is_some(), decodes, "{name}");
            let mut s = screen(Lang::ZhTw, Aspect::Wide, "Haze");
            s.background = Some(background);
            let path = dir.join(format!("{name}.png"));
            shooter.shoot(&s, &Scene::Initial, true, &path).unwrap();
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn 直式視窗上下拖曳_彈回和鍵盤安裝() {
        let new = || make(screen(Lang::ZhTw, Aspect::Portrait, "Haze"), Some(1.0));
        let l = new().layout;
        assert!(l.vertical);
        assert_eq!((l.home.0, l.target.0), (240.0, 240.0));
        assert!(l.target.1 - l.home.1 > MAGNET_RANGE);

        // 在原位附近移動時不會被目的地吸走
        let mut a = new();
        a.mouse_down(l.home.0, l.home.1);
        a.mouse_move(l.home.0, l.home.1 + 10.0);
        let Page::Drag(d) = &a.page else {
            panic!("應該是拖曳頁");
        };
        assert_eq!(d.y.x, 10.0);
        // 半路放開彈回原位
        a.mouse_move(l.home.0, l.home.1 + 60.0);
        a.mouse_up(l.home.0, l.home.1 + 60.0, false);
        assert!(a.actions.is_empty());
        for _ in 0..240 {
            a.advance(1.0 / 120.0);
        }
        let Page::Drag(d) = &a.page else {
            panic!("應該是拖曳頁");
        };
        let (x, y) = d.pos(&a.layout);
        assert!((x - l.home.0).abs() < 1.0 && (y - l.home.1).abs() < 1.0);
        // 圖示上緣伸進上方的拖動範圍，按在圖示上仍然是拖圖示
        assert_eq!(a.hit(l.home.0, l.home.1 - 62.0), Hit::AppIcon);
        assert!(!a.drags_window(l.home.0, l.home.1 - 62.0));
        assert!(a.drags_window(20.0, 20.0));

        let mut a = new();
        a.mouse_down(l.home.0, l.home.1);
        a.mouse_move(l.target.0, l.target.1);
        a.mouse_up(l.target.0, l.target.1, false);
        assert_eq!(a.actions, [Action::Start]);

        let mut a = new();
        a.enter();
        assert_eq!(a.actions, [Action::Start]);
    }

    #[test]
    fn 自訂和隱藏的箭頭不參與圖片區的顏色() {
        for aspect in Aspect::ALL {
            let mut a = make(screen(Lang::ZhTw, aspect, "Haze"), Some(1.0));
            assert!(a.stage_sample().expect("背景圖畫面").arrow.is_some());
            for kind in [ArrowKind::Image, ArrowKind::Hidden] {
                a.set_arrow(kind);
                assert!(a.stage_sample().expect("背景圖畫面").arrow.is_none());
            }
        }
    }

    fn long_done() -> Outcome {
        Outcome::Installed {
            kept: (0..7)
                .map(|n| Item::Path(format!("settings {n} (0.2.0).json")))
                .collect(),
            left_behind: true,
            desktop_shortcut: true,
        }
    }

    #[test]
    fn 三個按鈕彼此不重疊() {
        for lang in LANGS {
            for aspect in Aspect::ALL {
                for name in ["Haze", LONG_NAME] {
                    for backdrop in [None, Some(1.0)] {
                        let context = format!("{lang:?} {aspect:?} {name} {backdrop:?}");
                        let mut a = make(screen(lang, aspect, name), backdrop);
                        a.show_result(&long_done());
                        let Page::Info(i) = &a.page else {
                            panic!("{context}：應該是結果頁");
                        };
                        let b = a.info_layout(i).buttons;
                        assert_eq!(b.len(), 3, "{context}");
                        for (n, x) in b.iter().enumerate() {
                            assert_within(x, &rect(0.0, 0.0, a.layout.w, a.layout.h), &context);
                            for y in &b[n + 1..] {
                                assert!(
                                    x.right <= y.left
                                        || y.right <= x.left
                                        || x.bottom <= y.top
                                        || y.bottom <= x.top,
                                    "{context}：{x:?} {y:?}"
                                );
                            }
                        }
                        // 只有直式視窗會分成兩列；「關閉」和「開啟」一定在同一列
                        assert_eq!(b[1].top, b[2].top, "{context}");
                        if aspect != Aspect::Portrait {
                            assert_eq!(b[0].top, b[1].top, "{context}");
                        }
                    }
                }
            }
        }
    }

    /// 有「強制結束」的頁面。多個程式時清單框讓版面最高。
    fn force_pages() -> [Outcome; 2] {
        let apps = |names: &[&str]| {
            names
                .iter()
                .map(|name| BusyApp {
                    name: name.to_string(),
                    kind: BusyKind::NoWindow,
                })
                .collect::<Vec<_>>()
        };
        [
            Outcome::InstallInUse(apps(&["Haze"])),
            Outcome::AppsLeft {
                apps: apps(&["甲", "乙", "丙", "丁", "戊", "己", "庚"]),
                forced: false,
            },
        ]
    }

    #[test]
    fn 強制結束的三個按鈕放得下() {
        for lang in LANGS {
            for aspect in Aspect::ALL {
                for backdrop in [None, Some(1.0)] {
                    for outcome in force_pages() {
                        let context = format!("{lang:?} {aspect:?} {backdrop:?} {outcome:?}");
                        let mut a = make(screen(lang, aspect, "Haze"), backdrop);
                        a.show_result(&outcome);
                        a.settle_bar();
                        let Page::Info(i) = &a.page else {
                            panic!("{context}：應該是結果頁");
                        };
                        let b = a.info_layout(i).buttons;
                        assert_eq!(b.len(), 3, "{context}");
                        for (n, x) in b.iter().enumerate() {
                            assert_within(x, &rect(0.0, 0.0, a.layout.w, a.layout.h), &context);
                            for y in &b[n + 1..] {
                                assert!(!overlap(x, y), "{context}：{x:?} {y:?}");
                            }
                        }
                        // 「取消」和「再試一次」一定在同一列
                        assert_eq!(b[0].top, b[2].top, "{context}");
                        if aspect != Aspect::Portrait {
                            assert_eq!(b[0].top, b[1].top, "{context}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn 直式視窗分成兩列時強制結束在上一列() {
        let mut split = Vec::new();
        for lang in LANGS {
            for backdrop in [None, Some(1.0)] {
                for outcome in force_pages() {
                    let context = format!("{lang:?} {backdrop:?} {outcome:?}");
                    let mut a = make(screen(lang, Aspect::Portrait, "Haze"), backdrop);
                    a.show_result(&outcome);
                    a.settle_bar();
                    let Page::Info(i) = &a.page else {
                        panic!("{context}：應該是結果頁");
                    };
                    assert_eq!(upper_button(&i.buttons), 1, "{context}");
                    let b = a.info_layout(i).buttons;
                    if b[1].top != b[2].top {
                        assert!(b[1].bottom <= b[2].top, "{context}：{b:?}");
                        assert_eq!(b[0].top, b[2].top, "{context}");
                        split.push(context);
                    }
                }
            }
        }
        // 沒有任何語言分成兩列時，以較長的按鈕文字檢查兩種排列
        for backdrop in [None, Some(1.0)] {
            let mut a = make(screen(Lang::En, Aspect::Portrait, "Haze"), backdrop);
            a.show_result(&force_pages()[0]);
            a.settle_bar();
            let Page::Info(i) = &mut a.page else {
                panic!("應該是結果頁");
            };
            for b in &mut i.buttons {
                b.label = format!("{0} {0} {0}", b.label);
            }
            let Page::Info(i) = &a.page else {
                panic!("應該是結果頁");
            };
            let b = a.info_layout(i).buttons;
            assert!(b[1].bottom <= b[2].top, "{backdrop:?}：{b:?}");
            assert_eq!(b[0].top, b[2].top, "{backdrop:?}：{b:?}");
        }
        println!("分成兩列：{split:#?}");
    }

    #[test]
    fn 視窗縮小之後點得到按鈕() {
        let l = Layout::new(Aspect::Portrait);
        let dpi = super::super::window::fit_dpi((l.w, l.h), 168.0, (1920, 1040));
        assert!(dpi < 168.0);
        let mut a = make(screen(Lang::ZhTw, Aspect::Portrait, "Haze"), Some(1.0));
        a.dpi = dpi;
        a.show_result(&long_done());
        a.prev = None;
        let Page::Info(i) = &a.page else {
            panic!("應該是結果頁");
        };
        for (n, r) in a.info_layout(i).buttons.iter().enumerate() {
            // 換成畫面上的整數像素，再照視窗訊息的算法換回 DIP
            let k = dpi / 96.0;
            let (px, py) = (
                ((r.left + r.right) / 2.0 * k).round(),
                ((r.top + r.bottom) / 2.0 * k).round(),
            );
            assert_eq!(a.hit(px / k, py / k), Hit::Button(n));
        }
    }

    // ---------- 更換安裝位置（任務單 194） ----------

    const DEFAULT_PATH: &str = "C:\\Users\\x\\AppData\\Local\\Programs\\Haze";
    const LONG_PATH: &str = "D:\\工作資料\\一個非常長而且沒有盡頭的資料夾名稱\\another very long folder name\\子資料夾\\再一層子資料夾\\Haze";

    fn fresh(lang: Lang, aspect: Aspect, scoped: bool) -> Screen {
        let mut s = screen(lang, aspect, "Haze");
        s.install_path = DEFAULT_PATH.into();
        if scoped {
            s.scope = Some(ScopeOption {
                machine: false,
                enabled: true,
                other: Some(ScopeTarget {
                    install_path: "C:\\Program Files\\Haze".into(),
                    conflict: None,
                }),
            });
        }
        s
    }

    fn mid(r: &D2D_RECT_F) -> (f32, f32) {
        ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0)
    }

    fn press(a: &mut App, down: (f32, f32), up: (f32, f32)) -> Vec<Action> {
        a.mouse_down(down.0, down.1);
        a.mouse_up(up.0, up.1, false);
        std::mem::take(&mut a.actions)
    }

    fn picks(actions: &[Action]) -> bool {
        matches!(actions, [Action::PickLocation])
    }

    #[test]
    fn 更換位置的每一個條件() {
        for backdrop in [None, Some(0.8)] {
            let app = |s: Screen| make(s, backdrop);
            let base = || fresh(Lang::ZhTw, Aspect::Standard, false);
            assert!(app(base()).location_ready());

            for kind in [
                InstallKind::Upgrade {
                    from: "0.1.0".into(),
                },
                InstallKind::Reinstall {
                    from: "0.2.0".into(),
                },
                InstallKind::Downgrade {
                    from: "0.3.0".into(),
                },
                InstallKind::Unordered {
                    from: "0.1.0".into(),
                },
            ] {
                let mut s = base();
                s.kind = kind;
                let a = app(s);
                assert!(!a.location_ready() && a.change_rect().is_none());
            }
            let mut s = base();
            s.mode = Mode::Uninstall;
            assert!(!make(s, None).location_ready());
            let mut s = base();
            s.already_installed = true;
            assert!(!app(s).location_ready());
            let mut s = base();
            s.blocked = Some(Blocked::LockedToUser);
            assert!(!app(s).location_ready());

            for phase in [Phase::Dragging, Phase::Absorbing, Phase::Working] {
                let mut a = app(base());
                let Page::Drag(d) = &mut a.page else {
                    panic!("拖曳頁");
                };
                d.phase = phase;
                assert!(!a.location_ready(), "{phase:?}");
            }
            let mut a = app(base());
            let Page::Drag(d) = &mut a.page else {
                panic!("拖曳頁");
            };
            d.phase = Phase::Returning;
            assert!(a.location_ready());

            let mut a = app(base());
            a.waiting = true;
            assert!(!a.location_ready());
            let mut a = app(base());
            a.go_to(Page::Drag(Drag::new(Mode::Install)));
            assert!(!a.location_ready(), "換頁中");
            let mut a = app(base());
            a.picking = true;
            assert!(!a.location_ready());
        }
    }

    #[test]
    fn 按變更和資料夾開啟選擇視窗_拖離不處理() {
        for backdrop in [None, Some(0.8)] {
            for aspect in Aspect::ALL {
                let app = || make(fresh(Lang::ZhTw, aspect, true), backdrop);
                let mut a = app();
                let change = mid(&a.change_rect().expect("變更"));
                let folder = a.layout.target;
                assert_eq!(a.hit(change.0, change.1), Hit::ChangeLocation);
                assert_eq!(a.hit(folder.0, folder.1), Hit::Target);
                assert!(picks(&press(&mut a, change, change)), "{aspect:?}");
                assert!(a.picking);
                let mut a = app();
                assert!(picks(&press(&mut a, folder, folder)), "{aspect:?}");
                let mut a = app();
                assert!(press(&mut a, change, (2.0, 200.0)).is_empty());
                let mut a = app();
                assert!(press(&mut a, folder, change).is_empty());
                let mut a = app();
                a.mouse_down(change.0, change.1);
                a.mouse_up(-1.0, -1.0, true);
                assert!(a.actions.is_empty());
            }
        }
        let mut s = fresh(Lang::ZhTw, Aspect::Standard, false);
        s.kind = InstallKind::Upgrade {
            from: "0.1.0".into(),
        };
        let mut a = make(s, None);
        let folder = a.layout.target;
        assert!(press(&mut a, folder, folder).is_empty());
    }

    #[test]
    fn 鍵盤移到變更再執行() {
        for key in [App::enter as fn(&mut App), App::space] {
            let mut a = make(fresh(Lang::ZhTw, Aspect::Standard, false), None);
            a.tab(false);
            assert_eq!(a.focus, Some(Stop::Change));
            a.tab(false);
            assert_eq!(a.focus, None);
            a.tab(false);
            key(&mut a);
            assert!(picks(&std::mem::take(&mut a.actions)));
            assert!(matches!(&a.page, Page::Drag(d) if d.phase == Phase::Idle));
        }
        // 沒有焦點時 Enter 照舊開始安裝
        let mut a = make(fresh(Lang::ZhTw, Aspect::Standard, false), None);
        a.enter();
        assert!(matches!(&a.page, Page::Drag(d) if d.phase == Phase::Absorbing));
    }

    const MACHINE_PATH: &str = "C:\\Program Files\\Haze";

    fn scoped_app(backdrop: Option<f32>) -> App {
        make(fresh(Lang::ZhTw, Aspect::Standard, true), backdrop)
    }

    /// 按幾次 Tab 或 Shift+Tab，記下每一次之後的焦點。
    fn walk(a: &mut App, back: bool, times: usize) -> Vec<Option<Stop>> {
        (0..times)
            .map(|_| {
                a.tab(back);
                a.focus
            })
            .collect()
    }

    #[test]
    fn 勾選框_可以用鍵盤切換() {
        for backdrop in [None, Some(0.8)] {
            let mut a = scoped_app(backdrop);
            walk(&mut a, false, 2);
            assert_eq!(a.focus, Some(Stop::Scope));
            a.space();
            assert_eq!(std::mem::take(&mut a.actions), [Action::SetScope(true)]);
            assert_eq!(a.s.install_path, MACHINE_PATH);
            assert_eq!(a.focus, Some(Stop::Scope));
            a.space();
            assert_eq!(std::mem::take(&mut a.actions), [Action::SetScope(false)]);
            assert_eq!(a.s.install_path, DEFAULT_PATH);
            assert_eq!(a.focus, Some(Stop::Scope));
        }
    }

    #[test]
    fn 勾選框_有焦點時按_enter_開始安裝() {
        let mut a = scoped_app(None);
        walk(&mut a, false, 2);
        a.enter();
        assert!(matches!(&a.page, Page::Drag(d) if d.phase == Phase::Absorbing));
        assert_eq!(a.actions, [Action::Start]);
        assert_eq!(a.focus, None);
    }

    #[test]
    fn 勾選框_灰色或沒有時_tab_略過() {
        let mut disabled = fresh(Lang::ZhTw, Aspect::Standard, true);
        disabled.scope.as_mut().expect("範圍").enabled = false;
        let none = fresh(Lang::ZhTw, Aspect::Standard, false);
        for s in [disabled, none] {
            let mut a = make(s, None);
            assert_eq!(a.focus_stops(), [Stop::Change]);
            assert_eq!(walk(&mut a, false, 2), [Some(Stop::Change), None]);
            assert_eq!(walk(&mut a, true, 2), [Some(Stop::Change), None]);
        }
    }

    #[test]
    fn 升級時只有勾選框可以停留() {
        let mut s = fresh(Lang::ZhTw, Aspect::Standard, true);
        s.kind = InstallKind::Upgrade {
            from: "0.1.0".into(),
        };
        let mut a = make(s, None);
        assert_eq!(a.focus_stops(), [Stop::Scope]);
        assert_eq!(walk(&mut a, false, 2), [Some(Stop::Scope), None]);
        assert_eq!(walk(&mut a, true, 2), [Some(Stop::Scope), None]);
    }

    #[test]
    fn 拖曳頁_shift_tab_反向移動() {
        let (change, scope) = (Some(Stop::Change), Some(Stop::Scope));
        let mut a = scoped_app(None);
        assert_eq!(walk(&mut a, false, 4), [change, scope, None, change]);
        let mut a = scoped_app(None);
        assert_eq!(walk(&mut a, true, 4), [scope, change, None, scope]);
    }

    #[test]
    fn 換頁和選擇資料夾時不移動焦點() {
        let mut changing = scoped_app(None);
        changing.go_to(Page::Drag(Drag::new(Mode::Install)));
        let mut picking = scoped_app(None);
        picking.picking = true;
        for mut a in [changing, picking] {
            for focus in [None, Some(Stop::Scope)] {
                a.focus = focus;
                for back in [false, true] {
                    a.tab(back);
                    assert_eq!(a.focus, focus);
                }
            }
        }
    }

    #[test]
    fn 安裝開始後不能用鍵盤切換範圍() {
        let mut a = scoped_app(None);
        walk(&mut a, false, 2);
        a.enter();
        a.actions.clear();
        for back in [false, true] {
            a.tab(back);
            a.space();
        }
        assert_eq!(a.focus, None);
        assert!(a.actions.is_empty());
        assert_eq!(a.s.install_path, DEFAULT_PATH);
    }

    #[test]
    fn 選擇視窗開著時不能開始安裝也不能再開() {
        let mut a = make(fresh(Lang::ZhTw, Aspect::Standard, false), None);
        a.tab(false);
        a.enter();
        a.actions.clear();
        let icon = a.layout.home;
        let folder = a.layout.target;
        a.enter();
        a.space();
        assert!(!a.mouse_down(icon.0, icon.1));
        a.mouse_move(folder.0, folder.1);
        a.mouse_up(folder.0, folder.1, false);
        a.start_absorb((0.0, 0.0));
        assert!(a.actions.is_empty());
        assert!(matches!(&a.page, Page::Drag(d) if d.phase == Phase::Idle));
        a.location_cancelled();
        assert!(a.location_ready());
        assert_eq!(a.s.install_path, DEFAULT_PATH);
    }

    fn refused(reason: LocationReason, suggested: Option<&str>) -> Location {
        Location::Refused {
            reason,
            suggested: suggested.map(String::from),
        }
    }

    fn acts(a: &App) -> Vec<Act> {
        let Page::Info(i) = &a.page else {
            panic!("結果頁");
        };
        i.buttons.iter().map(|b| b.act).collect()
    }

    #[test]
    fn 每一種原因的頁面和按鈕() {
        let cases = [
            (LocationReason::DriveRoot, None),
            (LocationReason::DriveRoot, Some("D:\\Program Files\\Haze")),
            (LocationReason::Drive, None),
            (LocationReason::FileSystem, None),
            (LocationReason::Occupied(LONG_NAME.into()), None),
            (LocationReason::Shared, Some(LONG_PATH)),
            (LocationReason::Shared, None),
            (LocationReason::Other, None),
        ];
        for lang in LANGS {
            for aspect in Aspect::ALL {
                for backdrop in [None, Some(0.8)] {
                    for (reason, suggested) in &cases {
                        let mut a = make(fresh(lang, aspect, true), backdrop);
                        a.location_result(refused(reason.clone(), *suggested));
                        let context = format!("{lang:?} {aspect:?} {reason:?}");
                        let expected = if suggested.is_some() {
                            [Act::Back, Act::UseSuggested]
                        } else {
                            [Act::Back, Act::PickAgain]
                        };
                        assert!(acts(&a) == expected, "{context}");
                        let Page::Info(i) = &a.page else {
                            panic!("結果頁");
                        };
                        assert!(i.glyph == Glyph::Info);
                        let expected_title = if suggested.is_some() {
                            match reason {
                                LocationReason::DriveRoot => texts::TITLE_LOC_ROOT,
                                LocationReason::Shared => texts::TITLE_LOC_SHARED,
                                _ => texts::TITLE_BAD_LOCATION,
                            }
                        } else {
                            texts::TITLE_BAD_LOCATION
                        };
                        assert_eq!(i.title, a.tr(expected_title), "{context}");
                        if backdrop.is_some() {
                            a.prev = None;
                            a.fade.settle();
                            a.settle_bar();
                            check_info(&a, &context);
                        } else {
                            let w = measure(&a.dw, &i.msg_draw, &a.fonts.msg, BOX_W).0;
                            assert!(w <= BOX_W + 0.5, "{context}");
                            let l = a.info_layout(i);
                            for b in &l.buttons {
                                assert!(b.bottom <= a.layout.h, "{context}：{b:?}");
                            }
                        }
                        assert_eq!(a.s.install_path, DEFAULT_PATH);
                    }
                }
            }
        }
    }

    #[test]
    fn 建議位置的頁面高度和其他頁面相同() {
        const SHORT_SUGGEST: &str = "D:\\Program Files\\Haze";
        for lang in [Lang::ZhTw, Lang::ZhCn] {
            for aspect in Aspect::ALL {
                for reason in [LocationReason::DriveRoot, LocationReason::Shared] {
                    for path in [SHORT_SUGGEST, LONG_PATH] {
                        let context = format!("{lang:?} {aspect:?} {reason:?} {path}");
                        let mut a = make(fresh(lang, aspect, true), Some(0.8));
                        a.location_result(refused(reason.clone(), Some(path)));
                        a.prev = None;
                        a.fade.settle();
                        a.settle_bar();
                        check_info(&a, &context);
                        let Page::Info(i) = &a.page else {
                            panic!("{context}：應該是結果頁");
                        };
                        assert_eq!(a.info_bar(i).height, 60.0, "{context}");
                        if path == SHORT_SUGGEST {
                            assert!(i.msg.contains(SHORT_SUGGEST), "{context}：{}", i.msg);
                        }
                    }
                }
            }
        }
        for lang in [Lang::En, Lang::Ja] {
            for aspect in Aspect::ALL {
                for reason in [LocationReason::DriveRoot, LocationReason::Shared] {
                    for path in [SHORT_SUGGEST, LONG_PATH] {
                        let context = format!("{lang:?} {aspect:?} {reason:?} {path}");
                        let mut a = make(fresh(lang, aspect, true), Some(0.8));
                        a.location_result(refused(reason.clone(), Some(path)));
                        a.prev = None;
                        a.fade.settle();
                        a.settle_bar();
                        check_info(&a, &context);
                    }
                }
            }
        }
    }

    #[test]
    fn 不能使用頁面的按鈕() {
        let page = |suggested: Option<&str>| {
            let mut a = make(fresh(Lang::ZhTw, Aspect::Standard, false), None);
            a.location_result(refused(LocationReason::Shared, suggested));
            a.prev = None;
            a.fade.settle();
            a
        };
        let mut a = page(None);
        a.activate(Hit::Button(0));
        assert!(matches!(a.page, Page::Drag(_)) && a.actions.is_empty());

        let mut a = page(None);
        a.activate(Hit::Button(1));
        assert!(matches!(a.page, Page::Drag(_)));
        assert!(picks(&std::mem::take(&mut a.actions)) && a.picking);

        let mut a = page(Some("D:\\Program Files\\Haze"));
        a.activate(Hit::Button(1));
        assert!(matches!(a.page, Page::Drag(_)));
        assert!(matches!(a.actions[..], [Action::UseSuggested]));
        a.location_result(Location::Ready("D:\\Program Files\\Haze".into()));
        assert_eq!(a.s.install_path, "D:\\Program Files\\Haze");
        assert!(matches!(&a.page, Page::Drag(d) if d.phase == Phase::Idle));
        assert_eq!(a.actions.len(), 1, "不自動開始安裝");
    }

    #[test]
    fn 更換位置_切換範圍_權限被拒絕() {
        let conflict = ConflictPrompt {
            existing: "Haze".into(),
            proposed: Some("Haze 2".into()),
            proposed_path: Some("C:\\x\\Haze 2".into()),
        };
        for backdrop in [None, Some(0.8)] {
            let mut s = fresh(Lang::ZhTw, Aspect::Standard, true);
            s.conflict = Some(conflict.clone());
            let mut a = make(s, backdrop);
            let icons = (a.layout.home, a.layout.target);

            a.location_result(Location::Ready("D:\\Apps\\Haze".into()));
            assert_eq!(a.s.install_path, "D:\\Apps\\Haze");
            assert_eq!(a.s.conflict, None);
            // 選回原本的位置時恢復撞名資訊
            a.location_result(Location::Ready(DEFAULT_PATH.into()));
            assert_eq!(a.s.conflict, Some(conflict.clone()));
            assert!(a.origin.is_none());

            a.location_result(Location::Ready("D:\\Apps\\Haze".into()));
            a.location_result(Location::Ready("E:\\Haze".into()));
            a.toggle_scope();
            assert_eq!(a.s.install_path, "C:\\Program Files\\Haze");
            assert_eq!(a.s.conflict, None);
            a.toggle_scope();
            assert_eq!(a.s.install_path, DEFAULT_PATH);
            assert_eq!(a.s.conflict, Some(conflict.clone()));

            a.toggle_scope();
            a.location_result(Location::Ready("D:\\Apps\\Haze".into()));
            a.work_done(Outcome::ElevationDenied);
            assert_eq!(a.s.install_path, "D:\\Apps\\Haze");
            assert!(a.denied);
            a.prev = None;
            a.fade.settle();
            a.toggle_scope();
            assert_eq!(a.s.install_path, DEFAULT_PATH);
            assert_eq!((a.layout.home, a.layout.target), icons);
        }
    }

    #[test]
    fn 有背景圖時變更和路徑和勾選框不重疊() {
        for lang in LANGS {
            for aspect in Aspect::ALL {
                for scoped in [false, true] {
                    for denied in [false, true] {
                        for path in [DEFAULT_PATH, "E:\\Haze", LONG_PATH] {
                            let context = format!("{lang:?} {aspect:?} {scoped} {denied} {path}");
                            let mut a = make(fresh(lang, aspect, scoped), Some(0.8));
                            let icons = (a.layout.home, a.layout.target);
                            a.denied = denied && scoped;
                            a.location_result(Location::Ready(path.into()));
                            a.settle_bar();
                            check_drag(&a, &context);
                            assert_eq!((a.layout.home, a.layout.target), icons);
                            let bar = a.drag_bar();
                            if !a.denied {
                                assert_eq!(bar.height, 60.0, "{context}");
                            }
                            let row = bar.path.expect("路徑");
                            let (shown, text, change) = a.bar_path_parts(row);
                            let change = change.expect("變更");
                            let mut rows = vec![text, change];
                            rows.extend(bar.scope);
                            rows.extend(bar.denied);
                            assert_apart(&rows, &context);
                            for r in &rows {
                                assert_within(r, &bar_area(&a), &context);
                            }
                            assert!(change.right <= row.right + 1.01, "{context}");
                            let need = measure(&a.dw, &shown, &a.fonts.bar_path, 10_000.0).0;
                            assert!(need <= text.right - text.left, "{context}：{shown}");
                            assert!(shown.starts_with(&path[..3]), "{context}：{shown}");
                            assert!(shown.ends_with("Haze"), "{context}：{shown}");
                            if let Some(scope) = bar.scope {
                                let hit = a.change_hit_rect().expect("點擊範圍");
                                assert!(!overlap(&hit, &scope), "{context}");
                            }
                        }
                    }
                }
            }
        }
        // 直式的 zh-TW 第一次安裝是兩列
        let a = make(fresh(Lang::ZhTw, Aspect::Portrait, true), Some(0.8));
        let bar = a.drag_bar();
        assert_eq!(bar.height, 60.0);
        assert!(bar.scope.expect("勾選框").top > bar.path.expect("路徑").top);
    }

    #[test]
    fn 沒有背景圖時不重疊() {
        for lang in LANGS {
            for aspect in Aspect::ALL {
                for scoped in [false, true] {
                    for path in [DEFAULT_PATH, LONG_PATH] {
                        let context = format!("{lang:?} {aspect:?} {scoped} {path}");
                        let mut a = make(fresh(lang, aspect, scoped), None);
                        a.location_result(Location::Ready(path.into()));
                        let l = a.layout;
                        let change = a.change_rect().expect("變更");
                        let ly = App::label_y(l.target.1);
                        let half = a.path_half(l.w, l.target.0);
                        let py = ly + a.path_offset();
                        let shown = a.fit_path(path, &a.fonts.sub, half * 2.0);
                        let need = measure(&a.dw, &shown, &a.fonts.sub, 10_000.0).0;
                        assert!(need <= half * 2.0, "{context}：{shown}");
                        assert!(shown.starts_with(&path[..3]) && shown.ends_with("Haze"));
                        let mut rows = vec![
                            rect(l.target.0 - 80.0, ly, l.target.0 + 80.0, ly + 16.0),
                            change,
                            rect(l.target.0 - half, py, l.target.0 + half, py + 16.0),
                        ];
                        let progress = a.progress_y();
                        assert!(py + 16.0 <= l.h, "{context}");
                        if scoped {
                            let scope = a.scope_rect();
                            let hit = a.change_hit_rect().expect("點擊範圍");
                            assert!(!overlap(&hit, &scope), "{context}");
                            rows.push(scope);
                            let denied = l.opt_y + 17.0;
                            rows.push(rect(0.0, denied, l.w, denied + 16.0));
                        }
                        assert_apart(&rows, &context);
                        // 進度條出現時路徑和「變更…」已經淡出
                        let mut d = Drag::new(Mode::Install);
                        d.bar_vis.x = 1.0;
                        assert_eq!(App::warning_factor(&d), 0.0, "{progress}");
                    }
                }
            }
        }
    }

    /// 全部的安裝情況。
    fn kinds() -> [InstallKind; 5] {
        let from = |v: &str| v.to_string();
        [
            InstallKind::Fresh,
            InstallKind::Upgrade {
                from: from("0.1.0"),
            },
            InstallKind::Downgrade {
                from: from("0.3.0"),
            },
            InstallKind::Reinstall {
                from: from("0.2.0"),
            },
            InstallKind::Unordered {
                from: from("build 6"),
            },
        ]
    }

    fn hint_cases(mut check: impl FnMut(App, String)) {
        for lang in LANGS {
            for aspect in Aspect::ALL {
                for backdrop in [None, Some(1.0)] {
                    for scoped in [false, true] {
                        for kind in kinds() {
                            let context =
                                format!("{lang:?} {aspect:?} {backdrop:?} {scoped} {kind:?}");
                            let mut s = fresh(lang, aspect, scoped);
                            s.kind = kind;
                            check(make(s, backdrop), context);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn 說明不和其他內容重疊() {
        let mut failures = Vec::new();
        hint_cases(|mut a, context| {
            a.shot_hint();
            let l = a.layout;
            let window = rect(0.0, 0.0, l.w, l.h);
            let text = a.tr(texts::HINT);
            let mut others = Vec::new();
            let (hint, need, room) = if a.backdrop.is_some() {
                let bar = a.drag_bar();
                let r = bar.hint.expect("說明");
                let need = measure(&a.dw, text, &a.fonts.bar_path, 100_000.0).0;
                others.extend([bar.note, bar.path, bar.scope].into_iter().flatten());
                // 路徑的文字框右端可能伸到勾選框的範圍以外
                (r, need, r.right - r.left)
            } else {
                let r = a.hint_rect();
                let need = measure(&a.dw, text, &a.fonts.sub, 100_000.0).0;
                let half = need / 2.0;
                let shown = rect(l.w / 2.0 - half, r.top, l.w / 2.0 + half, r.bottom);
                let ly = App::label_y(l.target.1);
                let py = ly + a.path_offset();
                let path_half = a.path_half(l.w, l.target.0);
                others.push(rect(l.target.0 - 80.0, ly, l.target.0 + 80.0, ly + 16.0));
                others.push(rect(
                    l.target.0 - path_half,
                    py,
                    l.target.0 + path_half,
                    py + 16.0,
                ));
                others.extend(a.change_rect());
                if a.s.scope.is_some() {
                    others.push(a.scope_rect());
                }
                if a.downgrade_warning().is_some() {
                    let dy = l.dy;
                    others.push(rect(0.0, 340.0 + dy, l.w, 358.0 + dy));
                }
                (shown, need, l.w)
            };
            if need > room {
                failures.push(format!("{context}：截斷，需要 {need}，只有 {room}"));
            }
            if hint.left < 0.0
                || hint.top < 0.0
                || hint.right > window.right
                || hint.bottom > window.bottom
            {
                failures.push(format!("{context}：超出視窗 {hint:?}"));
            }
            for o in &others {
                if overlap(&hint, o) {
                    failures.push(format!("{context}：重疊 {hint:?} {o:?}"));
                }
            }
        });
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn 說明出現時勾選框不換位置() {
        let mut failures = Vec::new();
        hint_cases(|a, context| {
            if a.backdrop.is_none() || a.s.scope.is_none() {
                return;
            }
            let before = a.drag_bar_with(false, false);
            let after = a.drag_bar_with(false, true);
            let (b, f) = (before.scope.expect("勾選框"), after.scope.expect("勾選框"));
            // 勾選框上緣和路徑上緣的垂直距離
            let gap = |bar: &DragBar, s: &D2D_RECT_F| bar.path.expect("路徑").top - s.top;
            // 和路徑同一列時跟著路徑最多上移一列，其他情況最多半列
            let on_path = |bar: &DragBar, s: &D2D_RECT_F| {
                // 11 字級單行文字框的筆畫中心，和勾選框的垂直中心相同代表同一列
                let path = bar.path.expect("路徑").top + (1.0156 - 0.36) * 11.0;
                (path - (s.top + s.bottom) / 2.0).abs() < 0.01
            };
            let moved = (b.top - f.top).abs();
            let ok = if on_path(&before, &b) && on_path(&after, &f) {
                moved <= bar::ROW && (gap(&before, &b) - gap(&after, &f)).abs() < 0.01
            } else {
                moved <= bar::ROW / 2.0
            };
            if b.left != f.left || !ok {
                failures.push(format!("{context}：{b:?} -> {f:?}"));
            }
        });
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    /// 說明沒有顯示時，版面要和沒有這項功能時相同。
    #[test]
    fn 沒有說明時版面不受說明寬度影響() {
        let mut failures = Vec::new();
        hint_cases(|mut a, context| {
            if a.backdrop.is_none() {
                return;
            }
            let now = a.drag_bar();
            let m = a.measured.as_mut().expect("量好的寬度");
            let hint_w = std::mem::take(&mut m.hint_w);
            let old = a.drag_bar();
            if (now.height, now.scope, now.path) != (old.height, old.scope, old.path) {
                failures.push(format!(
                    "{context}：說明寬 {hint_w}，{:?} -> {:?}",
                    old.scope, now.scope
                ));
            }
        });
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn 取消和其他內容不重疊() {
        for lang in LANGS {
            for aspect in Aspect::ALL {
                for backdrop in [None, Some(1.0)] {
                    for upgrade in [false, true] {
                        let context = format!("{lang:?} {aspect:?} {backdrop:?} {upgrade}");
                        let mut s = fresh(lang, aspect, false);
                        if upgrade {
                            s.kind = InstallKind::Upgrade {
                                from: "0.1.0".into(),
                            };
                        }
                        let mut a = make(s, backdrop);
                        a.shot_working();
                        let l = a.layout;
                        let cancel = a.cancel_rect();
                        assert_within(&cancel, &rect(0.0, 0.0, l.w, l.h), &context);
                        let (text, bar) = if let Some(m) = &a.measured {
                            let bar = a.drag_bar();
                            let cy = bar.top + bar.height / 2.0;
                            let right = bar::PAD + m.progress_w;
                            let (from, to) = (right + PROGRESS_GAP, a.install_bar_end(m.cancel_w));
                            assert!(to - from >= UNDO_BAR_MIN_W, "{context}：{from} {to}");
                            (
                                bar::line_rect(bar::PAD, right + 1.0, cy, 13.0),
                                rect(from, cy - 2.0, to, cy + 2.0),
                            )
                        } else {
                            let y = a.progress_y();
                            (
                                rect(l.w / 2.0 - 160.0, y, l.w / 2.0 + 160.0, y + 16.0),
                                rect(l.w / 2.0 - 160.0, y + 22.0, l.w / 2.0 + 160.0, y + 26.0),
                            )
                        };
                        assert!(!overlap(&cancel, &text), "{context}");
                        assert!(!overlap(&cancel, &bar), "{context}");
                    }
                }
            }
        }
    }

    #[test]
    fn 變更的顏色對比足夠() {
        for t in [LIGHT, DARK] {
            assert!(contrast(t.accent_text, t.bg) >= 4.5);
        }
    }
}
