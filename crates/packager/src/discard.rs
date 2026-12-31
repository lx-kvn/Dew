//! 「要捨棄變更嗎？」警示：狀態、版面和畫畫（任務單 207）。
//!
//! 開啟、關閉和點擊的處理在 `view.rs`。遮罩、底色、外框和按鈕使用 `welcome.rs` 的畫法，
//! 和設定面板、更新面板相同。

use std::path::PathBuf;

use ui::color::Theme;
use ui::geom::rect;
use ui::i18n::Lang;
use windows::Win32::Graphics::Direct2D::Common::*;

use crate::texts;
use crate::view::{Fonts, Hit, Stop, W, est_lines};
use crate::welcome::{self, ButtonState, Pen};

/// 確認捨棄之後要執行的動作。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Leave {
    Back,
    Close,
    Open(PathBuf),
}

/// 開著的警示。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Discard {
    pub leave: Leave,
    /// 開啟警示之前的焦點。取消之後回到這裡。
    pub focus: Option<Stop>,
}

const WIDTH: f32 = 360.0;
const PAD_X: f32 = 24.0;
const PAD_Y: f32 = 20.0;
const TITLE_H: f32 = 22.0;
/// 標題和說明的間距。
const NOTE_GAP: f32 = 4.0;
/// 說明一行的高度。
const NOTE_LINE_H: f32 = 18.0;
/// 說明最多幾行。
pub const NOTE_LINES: usize = 2;
/// 說明和按鈕的間距。
const BUTTONS_GAP: f32 = 20.0;
const BUTTON_H: f32 = 32.0;
const BUTTON_GAP: f32 = 12.0;
const BUTTON_MIN_W: f32 = 80.0;

/// 警示的版面。
pub struct Layout {
    pub frame: D2D_RECT_F,
    pub title: D2D_RECT_F,
    pub note: D2D_RECT_F,
    pub cancel: D2D_RECT_F,
    pub discard: D2D_RECT_F,
}

impl Layout {
    /// 可以點的按鈕，由左到右。
    pub fn buttons(&self) -> [(Hit, D2D_RECT_F); 2] {
        [
            (Hit::DiscardCancel, self.cancel),
            (Hit::Discard, self.discard),
        ]
    }
}

/// 警示在高 `view_h` 的視窗中的版面。水平和垂直都置中。
pub fn layout(view_h: f32, lang: Lang) -> Layout {
    let inner = WIDTH - 2.0 * PAD_X;
    let lines = est_lines(texts::DISCARD_NOTE.get(lang), inner, NOTE_LINES);
    let note_h = lines as f32 * NOTE_LINE_H;
    let height = PAD_Y + TITLE_H + NOTE_GAP + note_h + BUTTONS_GAP + BUTTON_H + PAD_Y;
    let left = (W - WIDTH) / 2.0;
    let top = ((view_h - height) / 2.0).round();
    let (x, right) = (left + PAD_X, left + WIDTH - PAD_X);
    let title = rect(x, top + PAD_Y, right, top + PAD_Y + TITLE_H);
    let note_top = title.bottom + NOTE_GAP;
    let note = rect(x, note_top, right, note_top + note_h);
    let y = note.bottom + BUTTONS_GAP;
    let width = |label: &str| welcome::button_width(label, BUTTON_MIN_W);
    let discard = rect(
        right - width(texts::DISCARD.get(lang)),
        y,
        right,
        y + BUTTON_H,
    );
    let cancel_right = discard.left - BUTTON_GAP;
    let cancel = rect(
        cancel_right - width(texts::CANCEL.get(lang)),
        y,
        cancel_right,
        y + BUTTON_H,
    );
    Layout {
        frame: rect(left, top, left + WIDTH, top + height),
        title,
        note,
        cancel,
        discard,
    }
}

/// 畫警示需要的狀態。
pub struct View {
    pub theme: Theme,
    pub lang: Lang,
    pub view_h: f32,
    pub hover: Option<Hit>,
    pub pressed: Option<Hit>,
    pub kfocus: Option<Hit>,
}

impl View {
    pub fn draw(&self, pen: &Pen, fonts: &Fonts) {
        let t = &self.theme;
        let l = layout(self.view_h, self.lang);
        pen.surface(l.frame, t, self.view_h);
        pen.text(
            texts::DISCARD_TITLE.get(self.lang),
            &fonts.heading,
            l.title,
            t.text,
        );
        pen.text(
            texts::DISCARD_NOTE.get(self.lang),
            &fonts.hint,
            l.note,
            t.sub,
        );
        let state = |hit| {
            let hot = self.hover == Some(hit);
            ButtonState {
                primary: false,
                hot,
                down: hot && self.pressed == Some(hit),
                disabled: false,
                focus: self.kfocus == Some(hit),
            }
        };
        pen.button(
            t,
            fonts,
            l.cancel,
            texts::CANCEL.get(self.lang),
            state(Hit::DiscardCancel),
        );
        // 共用的按鈕畫法沒有紅字，所以按鈕不帶文字，文字另外畫。
        pen.button(t, fonts, l.discard, "", state(Hit::Discard));
        pen.text(
            texts::DISCARD.get(self.lang),
            &fonts.button,
            l.discard,
            t.danger_button,
        );
    }
}
