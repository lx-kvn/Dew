//! 更新面板：狀態、版面和畫畫（任務單 177）。
//!
//! 這裡只根據 [`Panel`] 畫畫。開啟、關閉和點擊的處理在 `view.rs`。面板的底色和外框由
//! `welcome.rs` 畫，因為和設定面板共用。

use std::sync::Arc;

use ui::color::Theme;
use ui::geom::rect;
use ui::i18n::{Lang, Text};
use ui::spring::Spring;
use windows::Win32::Graphics::Direct2D::Common::*;

use crate::texts;
use crate::update::{Control, Failure, Outcome, Remedy};
use crate::view::{Fonts, Hit};
use crate::welcome::{self, ButtonState, Pen};

/// 開啟視窗時要顯示的更新面板。
pub enum Start {
    /// 更新程式傳回的結果。
    Result(Outcome),
    /// 給截圖用：下載中的面板。
    #[cfg(update_test)]
    Downloading,
}

/// 更新面板的狀態。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Preparing,
    Downloading,
    Starting,
    Failed(Failure),
    Done,
}

/// 開著的更新面板。
#[derive(Debug)]
pub struct Panel {
    pub state: State,
    /// 「再試一次」使用的版本。沒有時從查詢開始。
    pub version: Option<String>,
    /// 進行中的背景工作的編號和取消旗標。
    pub job: Option<(u64, Arc<Control>)>,
    /// 已經下載和全部的位元組。
    pub done: u64,
    pub total: u64,
    /// 進度條畫的位置（0～1）
    pub bar: Spring,
}

impl Panel {
    pub fn new(version: Option<String>) -> Self {
        Self {
            state: State::Preparing,
            version,
            job: None,
            done: 0,
            total: 0,
            bar: Spring::new(0.0, 0.3, 1.0),
        }
    }

    /// 收到下載進度。進度不倒退，也不超過總數。
    pub fn progress(&mut self, done: u64, total: u64) {
        if !matches!(self.state, State::Preparing | State::Downloading) {
            return;
        }
        self.state = State::Downloading;
        self.total = total;
        self.done = done.min(total).max(self.done);
        if total > 0 {
            let fraction = (self.done as f64 / total as f64) as f32;
            self.bar.target = fraction.max(self.bar.target);
        }
    }

    /// 進入「正在啟動」，進度條直接填滿。
    pub fn starting(&mut self) {
        self.state = State::Starting;
        self.done = self.total;
        self.bar.target = 1.0;
        self.bar.settle();
    }

    /// 按鈕和位置，由左到右。
    pub fn layout(&self, lang: Lang) -> Vec<(Hit, D2D_RECT_F)> {
        let buttons = self.buttons();
        let mut right = BUTTON_RIGHT;
        let mut v: Vec<(Hit, D2D_RECT_F)> = buttons
            .iter()
            .rev()
            .map(|(hit, label)| {
                let width = welcome::button_width(label.get(lang), BUTTON_MIN_W);
                let r = rect(right - width, BUTTON_TOP, right, BUTTON_TOP + BUTTON_H);
                right -= width + BUTTON_GAP;
                (*hit, r)
            })
            .collect();
        v.reverse();
        v
    }

    /// 按鈕和文字，由左到右。
    fn buttons(&self) -> Vec<(Hit, Text)> {
        match self.state {
            State::Preparing | State::Downloading => vec![(Hit::UpdateCancel, texts::CANCEL)],
            State::Starting => Vec::new(),
            State::Failed(failure) => {
                let mut v = vec![(Hit::UpdateClose, texts::CLOSE)];
                match failure.remedy() {
                    Remedy::Retry => v.push((Hit::UpdateRetry, texts::RETRY)),
                    Remedy::DownloadPage => v.push((Hit::UpdatePage, texts::OPEN_DOWNLOAD)),
                    Remedy::None => {}
                }
                v
            }
            State::Done => vec![(Hit::UpdateClose, texts::DONE)],
        }
    }

    /// 主要按鈕。「取消」不是主要按鈕。
    pub fn primary(&self) -> Option<Hit> {
        match self.state {
            State::Failed(_) | State::Done => self.buttons().last().map(|(hit, _)| *hit),
            State::Preparing | State::Downloading | State::Starting => None,
        }
    }

    pub fn title(&self) -> Text {
        match self.state {
            State::Preparing | State::Downloading => texts::UPDATE_DOWNLOADING,
            State::Starting => texts::UPDATE_STARTING,
            State::Failed(_) => texts::UPDATE_FAIL_TITLE,
            State::Done => texts::UPDATE_DONE,
        }
    }

    /// 標題下面的說明。「正在啟動」沒有說明。
    pub fn message(&self, lang: Lang) -> Option<String> {
        Some(match self.state {
            State::Preparing => texts::UPDATE_PREPARING.get(lang).to_string(),
            State::Downloading => {
                let mb = |bytes: u64| format!("{:.1}", bytes as f64 / 1_048_576.0);
                texts::UPDATE_PROGRESS.fill(lang, &[("a", &mb(self.done)), ("b", &mb(self.total))])
            }
            State::Starting => return None,
            State::Failed(failure) => failure_text(failure).get(lang).to_string(),
            State::Done => texts::VERSION_LABEL.fill(lang, &[("v", env!("CARGO_PKG_VERSION"))]),
        })
    }

    /// 有沒有進度條。
    pub fn has_bar(&self) -> bool {
        matches!(
            self.state,
            State::Preparing | State::Downloading | State::Starting
        )
    }
}

fn failure_text(failure: Failure) -> Text {
    match failure {
        Failure::Network => texts::UPDATE_FAIL_NETWORK,
        Failure::Disk => texts::UPDATE_FAIL_DISK,
        Failure::Untrusted => texts::UPDATE_FAIL_UNTRUSTED,
        Failure::Updating => texts::UPDATE_FAIL_UPDATING,
        Failure::InUse => texts::UPDATE_FAIL_IN_USE,
        Failure::Permission => texts::UPDATE_FAIL_PERMISSION,
        Failure::Install => texts::UPDATE_FAIL_INSTALL,
        Failure::Incomplete => texts::UPDATE_FAIL_INCOMPLETE,
    }
}

// ---------- 版面 ----------

/// Dew 圖示的邊長。
pub const LOGO_D: f32 = 44.0;
const BUTTON_RIGHT: f32 = 436.0;
const BUTTON_TOP: f32 = 268.0;
const BUTTON_H: f32 = 32.0;
const BUTTON_GAP: f32 = 12.0;
const BUTTON_MIN_W: f32 = 80.0;
/// 說明最多幾行。
const MESSAGE_LINES: usize = 3;

pub fn panel_rect() -> D2D_RECT_F {
    rect(100.0, 162.0, 460.0, 318.0)
}

pub fn logo_rect() -> D2D_RECT_F {
    rect(124.0, 182.0, 124.0 + LOGO_D, 182.0 + LOGO_D)
}

pub fn title_rect() -> D2D_RECT_F {
    rect(182.0, 182.0, 436.0, 204.0)
}

/// 說明的範圍。有進度條時只有一行，下緣在進度條上方。
pub fn message_rect(has_bar: bool) -> D2D_RECT_F {
    rect(182.0, 206.0, 436.0, if has_bar { 238.0 } else { 260.0 })
}

pub fn bar_rect() -> D2D_RECT_F {
    rect(124.0, 242.0, 436.0, 248.0)
}

// ---------- 畫 ----------

/// 畫更新面板內容需要的狀態。
pub struct View<'a> {
    pub theme: Theme,
    pub lang: Lang,
    pub panel: &'a Panel,
    pub hover: Option<Hit>,
    pub pressed: Option<Hit>,
    pub kfocus: Option<Hit>,
}

impl View<'_> {
    pub fn draw(&self, pen: &Pen, fonts: &Fonts) {
        let t = &self.theme;
        let panel = self.panel;
        pen.bitmap(pen.g.logo_small.as_ref(), logo_rect());
        pen.text(
            panel.title().get(self.lang),
            &fonts.heading,
            title_rect(),
            t.text,
        );
        if let Some(message) = panel.message(self.lang) {
            let r = message_rect(panel.has_bar());
            let shown = fonts.fit(&message, &fonts.hint, r.right - r.left, MESSAGE_LINES);
            pen.text(&shown, &fonts.hint, r, t.sub);
        }
        if panel.has_bar() {
            let bar = bar_rect();
            pen.fill(bar, 3.0, t.track);
            let width = (bar.right - bar.left) * panel.bar.x.clamp(0.0, 1.0);
            if width >= 1.0 {
                let fill = rect(bar.left, bar.top, bar.left + width, bar.bottom);
                pen.fill(fill, 3.0f32.min(width / 2.0), t.progress);
            }
        }
        let primary = panel.primary();
        for ((hit, r), (_, label)) in panel.layout(self.lang).into_iter().zip(panel.buttons()) {
            let hot = self.hover == Some(hit);
            let state = ButtonState {
                primary: primary == Some(hit),
                hot,
                down: hot && self.pressed == Some(hit),
                disabled: false,
                focus: self.kfocus == Some(hit),
            };
            pen.button(t, fonts, r, label.get(self.lang), state);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ui::geom::inside;
    use ui::text;
    use windows::Win32::Graphics::DirectWrite::*;

    const LANGS: [Lang; 4] = [Lang::ZhTw, Lang::ZhCn, Lang::En, Lang::Ja];
    const FAILURES: [Failure; 8] = [
        Failure::Network,
        Failure::Disk,
        Failure::Untrusted,
        Failure::Updating,
        Failure::InUse,
        Failure::Permission,
        Failure::Install,
        Failure::Incomplete,
    ];

    fn states() -> Vec<Panel> {
        let mut states = vec![
            State::Preparing,
            State::Downloading,
            State::Starting,
            State::Done,
        ];
        states.extend(FAILURES.map(State::Failed));
        states
            .into_iter()
            .map(|state| {
                let mut panel = Panel::new(None);
                panel.state = state;
                // 上限是 64 MiB
                panel.done = 64 << 20;
                panel.total = 64 << 20;
                panel
            })
            .collect()
    }

    fn overlap(a: &D2D_RECT_F, b: &D2D_RECT_F) -> bool {
        a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
    }

    #[test]
    fn 每一種狀態的項目在面板內而且不重疊() {
        let p = panel_rect();
        for panel in states() {
            for lang in LANGS {
                let mut items = vec![logo_rect(), title_rect()];
                if panel.message(lang).is_some() {
                    items.push(message_rect(panel.has_bar()));
                }
                if panel.has_bar() {
                    items.push(bar_rect());
                }
                items.extend(panel.layout(lang).into_iter().map(|(_, r)| r));
                for (i, a) in items.iter().enumerate() {
                    assert!(
                        inside(&p, a.left, a.top) && a.right <= p.right && a.bottom <= p.bottom,
                        "{:?} {lang:?} 第 {i} 項超出面板",
                        panel.state
                    );
                    for (j, b) in items.iter().enumerate().skip(i + 1) {
                        assert!(
                            !overlap(a, b),
                            "{:?} {lang:?} 第 {i} 和第 {j} 項重疊",
                            panel.state
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn 每一種狀態的按鈕和主要按鈕() {
        let hits = |state| {
            let mut panel = Panel::new(None);
            panel.state = state;
            let buttons: Vec<Hit> = panel.layout(Lang::ZhTw).iter().map(|(h, _)| *h).collect();
            (buttons, panel.primary())
        };
        use Hit::{UpdateCancel, UpdateClose, UpdatePage, UpdateRetry};
        assert_eq!(hits(State::Preparing), (vec![UpdateCancel], None));
        assert_eq!(hits(State::Downloading), (vec![UpdateCancel], None));
        assert_eq!(hits(State::Starting), (vec![], None));
        assert_eq!(hits(State::Done), (vec![UpdateClose], Some(UpdateClose)));
        assert_eq!(
            hits(State::Failed(Failure::Network)),
            (vec![UpdateClose, UpdateRetry], Some(UpdateRetry))
        );
        assert_eq!(
            hits(State::Failed(Failure::Untrusted)),
            (vec![UpdateClose], Some(UpdateClose))
        );
        assert_eq!(
            hits(State::Failed(Failure::Incomplete)),
            (vec![UpdateClose, UpdatePage], Some(UpdatePage))
        );
        // 按鈕右緣是 436，間距是 12
        let mut panel = Panel::new(None);
        panel.state = State::Failed(Failure::Network);
        let layout = panel.layout(Lang::En);
        assert_eq!(layout[1].1.right, 436.0);
        assert_eq!(layout[1].1.left - layout[0].1.right, 12.0);
        assert_eq!((layout[0].1.top, layout[0].1.bottom), (268.0, 300.0));
    }

    #[test]
    fn 進度不倒退_也不超過總數() {
        let mut panel = Panel::new(None);
        panel.progress(0, 3 << 20);
        assert_eq!(panel.state, State::Downloading);
        assert_eq!(panel.message(Lang::ZhTw).as_deref(), Some("0.0 MB／3.0 MB"));
        panel.progress(2 << 20, 3 << 20);
        panel.progress(1 << 20, 3 << 20);
        assert_eq!(panel.done, 2 << 20);
        assert!((panel.bar.target - 2.0 / 3.0).abs() < 1e-6);
        panel.progress(9 << 20, 3 << 20);
        assert_eq!(panel.message(Lang::En).as_deref(), Some("3.0 MB of 3.0 MB"));
        assert_eq!(panel.bar.target, 1.0);
        panel.starting();
        assert_eq!(panel.bar.x, 1.0);
        assert_eq!(panel.message(Lang::En), None);
        panel.progress(0, 3 << 20);
        assert_eq!(panel.state, State::Starting);
    }

    fn lines(dw: &IDWriteFactory, s: &str, f: &IDWriteTextFormat, width: f32) -> (f32, f32) {
        let (_, line) = text::measure(dw, "Ag字", f, 1000.0);
        let (text_width, height) = text::measure(dw, s, f, width);
        (height / line, text_width)
    }

    #[test]
    fn 四種語言的文字符合行數() {
        // SAFETY: 一般 COM 呼叫
        let dw: IDWriteFactory =
            unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }.unwrap();
        for lang in LANGS {
            let fonts = Fonts::new(&dw, lang).unwrap();
            // 標題和按鈕的字型不換行，所以比對寬度
            let one_line = |s: &str, f: &IDWriteTextFormat, width: f32| {
                let (_, text_width) = lines(&dw, s, f, 1000.0);
                let (w, _) = text::measure(&dw, s, f, 1000.0);
                assert!(
                    w <= width && text_width <= width,
                    "{lang:?} 放不下一行：{s}（{w} > {width}）"
                );
            };
            for panel in states() {
                let title = title_rect();
                one_line(
                    panel.title().get(lang),
                    &fonts.heading,
                    title.right - title.left,
                );
                if let Some(message) = panel.message(lang) {
                    let r = message_rect(panel.has_bar());
                    let (count, _) = lines(&dw, &message, &fonts.hint, r.right - r.left);
                    let max = if panel.has_bar() { 1.0 } else { 3.0 };
                    assert!(count <= max + 0.05, "{lang:?} {count} 行：{message}");
                    let (_, height) = text::measure(&dw, &message, &fonts.hint, r.right - r.left);
                    assert!(height <= r.bottom - r.top, "{lang:?} 太高：{message}");
                }
                for ((_, r), (_, label)) in panel.layout(lang).into_iter().zip(panel.buttons()) {
                    one_line(label.get(lang), &fonts.button, r.right - r.left - 8.0);
                }
            }
            // 歡迎頁、設定面板的新版本和「更新」按鈕
            let available = texts::UPDATE_AVAILABLE.fill(lang, &[("v", "10.10.10")]);
            let r = welcome::download_rect();
            one_line(&available, &fonts.button, r.right - r.left);
            let r = welcome::update_result_rect();
            one_line(&available, &fonts.label, r.right - r.left);
            let r = welcome::update_now_rect(lang);
            one_line(
                texts::UPDATE_NOW.get(lang),
                &fonts.button,
                r.right - r.left - 8.0,
            );
        }
    }
}
