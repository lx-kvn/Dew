//! 有背景圖時視窗下方資訊區的版面（ADR-0023、任務單 192）。只有位置的計算，不量測文字，
//! 也不繪製。寬度和高度由呼叫的人量好傳入，座標是整個視窗的 DIP。

use ui::geom::rect;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

/// 資訊區左右的留白。
pub const PAD: f32 = 16.0;
/// 拖曳頁一列的高度，以及第一列中心到資訊區上緣的距離。
const ROW: f32 = 20.0;
const FIRST_ROW: f32 = 22.0;
/// 會換行的文字每一行的高度。
pub const LINE: f32 = 18.0;
/// 降版警告的三角形和後面的間距。
pub const NOTE_ICON: f32 = 20.0;
/// 路徑和勾選框之間最少的間距。
const PATH_GAP: f32 = 16.0;
/// 和勾選框放在同一列時，放不下的路徑至少要有這麼寬。
const PATH_MIN: f32 = 200.0;
/// 按鈕的高度和間距。
pub const BUTTON_H: f32 = 30.0;
pub const BUTTON_GAP: f32 = 8.0;
/// 清單框的內距、最多和最少的行數。
pub const LIST_PAD_Y: f32 = 8.0;
pub const LIST_PAD_X: f32 = 10.0;
const LIST_MAX: usize = 5;
const LIST_MIN: usize = 2;
/// 資訊區的上緣不可以高於這個位置，上面要留給關閉按鈕。
const MIN_TOP: f32 = 56.0;

/// 筆畫中心在 `cy` 的單行文字框。單行格式的基線在上緣下方 1.0156 個字級，漢字和大寫字母的
/// 中心在基線上方大約 0.36 個字級。
pub fn line_rect(left: f32, right: f32, cy: f32, size: f32) -> D2D_RECT_F {
    let top = cy - (1.0156 - 0.36) * size;
    rect(left, top, right, top + size * 1.27)
}

/// 版本或降版警告。
#[derive(Clone, Copy, Debug)]
pub struct Note {
    /// 換行之後的行數
    pub lines: u32,
    /// 前面有沒有三角形驚嘆號
    pub icon: bool,
}

/// 拖曳頁資訊區的內容。
#[derive(Clone, Copy, Debug)]
pub struct DragInput {
    pub w: f32,
    /// 視窗的高度
    pub h: f32,
    pub denied: bool,
    pub note: Option<Note>,
    /// 兩個範圍的安裝路徑中較寬的那一個
    pub path_w: f32,
    /// 勾選框連同盾牌和文字的寬度
    pub scope_w: Option<f32>,
}

#[derive(Clone, Copy, Debug)]
pub struct DragBar {
    pub top: f32,
    pub height: f32,
    pub denied: Option<D2D_RECT_F>,
    /// 版本或警告。有三角形時，三角形也在這個範圍裡
    pub note: Option<D2D_RECT_F>,
    pub path: D2D_RECT_F,
    /// 勾選框的點擊範圍。方塊的左緣是 `left + 6`
    pub scope: Option<D2D_RECT_F>,
}

/// 由上到下是拒絕說明、版本或警告、路徑和勾選框。
pub fn drag_bar(i: DragInput) -> DragBar {
    let avail = i.w - PAD * 2.0;
    // 路徑放得下，或剩下的寬度還夠用時，勾選框和路徑在同一列
    let moved = i.scope_w.is_some_and(|s| {
        let rest = avail - PATH_GAP - s;
        i.path_w > rest && rest < PATH_MIN
    });
    let note_lines = i.note.map_or(0, |n| n.lines.max(1));
    let rows = u32::from(i.denied) + u32::from(i.note.is_some()) + 1 + u32::from(moved);
    let extra = note_lines.saturating_sub(1) as f32 * LINE;
    let height = 24.0 + ROW * rows as f32 + extra;
    let top = i.h - height;
    let mut cy = top + FIRST_ROW;
    let full = |cy: f32, size: f32| line_rect(PAD, i.w - PAD, cy, size);
    let denied = i.denied.then(|| {
        let r = full(cy, 13.0);
        cy += ROW;
        r
    });
    let note = i.note.map(|_| {
        let first = full(cy, 13.0);
        cy += ROW + extra;
        rect(first.left, first.top, first.right, first.bottom + extra)
    });
    let path_cy = cy;
    let scope_cy = if moved { cy + ROW } else { cy };
    let scope = i.scope_w.map(|s| {
        let l = i.w - PAD - s;
        rect(l - 6.0, scope_cy - 11.0, i.w - PAD + 6.0, scope_cy + 11.0)
    });
    let right = match i.scope_w {
        Some(s) if !moved => i.w - PAD - s - PATH_GAP,
        _ => i.w - PAD,
    };
    DragBar {
        top,
        height,
        denied,
        note,
        path: line_rect(PAD, right, path_cy, 11.0),
        scope,
    }
}

/// 結果頁資訊區的內容。
#[derive(Clone, Debug)]
pub struct InfoInput {
    pub w: f32,
    pub h: f32,
    pub title_w: f32,
    /// 說明換行之後的高度，沒有說明時是 0
    pub msg_h: f32,
    /// 清單的項目數
    pub lines: usize,
    /// 按鈕的寬度，由左到右
    pub buttons: Vec<f32>,
    /// 按鈕放不下一列時，移到上一列的是哪一個
    pub upper: usize,
    /// 勾選框連同文字的寬度
    pub desktop_w: Option<f32>,
}

#[derive(Clone, Debug)]
pub struct InfoBar {
    pub top: f32,
    pub height: f32,
    pub title: D2D_RECT_F,
    pub msg: Option<D2D_RECT_F>,
    pub list: Option<D2D_RECT_F>,
    pub buttons: Vec<D2D_RECT_F>,
    /// 勾選框的點擊範圍。方塊的左緣是 `left + 6`，垂直中心是 `top + 14`
    pub desktop: Option<D2D_RECT_F>,
}

fn row_width(widths: impl Iterator<Item = f32>) -> f32 {
    widths.fold(0.0, |sum, w| {
        sum + w + if sum > 0.0 { BUTTON_GAP } else { 0.0 }
    })
}

/// 靠右排一列按鈕，`cy` 是垂直中心。
fn place(buttons: &mut [D2D_RECT_F], widths: &[f32], row: &[usize], right: f32, cy: f32) {
    let mut x = right - row_width(row.iter().map(|&n| widths[n]));
    for &n in row {
        buttons[n] = rect(x, cy - BUTTON_H / 2.0, x + widths[n], cy + BUTTON_H / 2.0);
        x += widths[n] + BUTTON_GAP;
    }
}

fn desktop_rect(w: f32, cy: f32) -> D2D_RECT_F {
    rect(PAD - 6.0, cy - 14.0, PAD + w + 6.0, cy + 14.0)
}

pub fn info_bar(i: &InfoInput) -> InfoBar {
    let avail = i.w - PAD * 2.0;
    let right = i.w - PAD;
    let all: Vec<usize> = (0..i.buttons.len()).collect();
    let row = row_width(i.buttons.iter().copied());
    let mut buttons = vec![D2D_RECT_F::default(); i.buttons.len()];
    // 只有標題和按鈕時排成矮的一條
    let beside = |w: f32| row == 0.0 || w + PATH_GAP + row <= avail;
    if i.msg_h <= 0.0 && i.lines == 0 && beside(i.title_w) && i.desktop_w.is_none_or(beside) {
        let height = 72.0;
        let top = i.h - height;
        let title_cy = top + if i.desktop_w.is_some() { 23.0 } else { 36.0 };
        place(&mut buttons, &i.buttons, &all, right, top + 36.0);
        let title_right = if row > 0.0 {
            right - row - PATH_GAP
        } else {
            right
        };
        return InfoBar {
            top,
            height,
            title: line_rect(PAD, title_right, title_cy, 14.0),
            msg: None,
            list: None,
            buttons,
            desktop: i.desktop_w.map(|w| desktop_rect(w, top + 49.0)),
        };
    }

    // 放不下一列的三個按鈕分成兩列
    let split = i.buttons.len() > 2 && row > avail;
    let lower: Vec<usize> = all
        .iter()
        .copied()
        .filter(|&n| !(split && n == i.upper))
        .collect();
    let lower_w = row_width(lower.iter().map(|&n| i.buttons[n]));
    // 勾選框在按鈕列的左邊。放不下時移到上一列
    let raised = i.desktop_w.is_some_and(|w| w + PATH_GAP + lower_w > avail);
    let upper_w = if split { i.buttons[i.upper] } else { 0.0 };
    // 上一列：另一顆按鈕，或移上來的勾選框。兩者放不下時各占一列
    let shares = raised && split && i.desktop_w.is_some_and(|w| w + PATH_GAP + upper_w <= avail);
    let button_upper = if split { BUTTON_H + BUTTON_GAP } else { 0.0 };
    let desktop_upper = if raised && !shares {
        16.0 + BUTTON_GAP
    } else {
        0.0
    };

    let msg_block = if i.msg_h > 0.0 { 4.0 + i.msg_h } else { 0.0 };
    let button_block = if i.buttons.is_empty() {
        0.0
    } else {
        14.0 + desktop_upper + button_upper + BUTTON_H
    };
    let list_height = |n: usize| n as f32 * LINE + LIST_PAD_Y * 2.0;
    let height_with = |n: usize| {
        let list_block = if n > 0 { 12.0 + list_height(n) } else { 0.0 };
        PAD + 20.0 + msg_block + list_block + button_block + PAD
    };
    let mut shown = i.lines.min(LIST_MAX);
    while shown > LIST_MIN && i.h - height_with(shown) < MIN_TOP {
        shown -= 1;
    }
    let height = height_with(shown);
    let top = i.h - height;
    let mut y = top + PAD;
    let title = line_rect(PAD, right, y + 10.0, 14.0);
    y += 20.0;
    let msg = (i.msg_h > 0.0).then(|| {
        y += 4.0;
        let r = rect(PAD, y, right, y + i.msg_h);
        y += i.msg_h;
        r
    });
    let list = (shown > 0).then(|| {
        y += 12.0;
        let r = rect(PAD, y, right, y + list_height(shown));
        y = r.bottom;
        r
    });
    let mut desktop = None;
    if !i.buttons.is_empty() {
        y += 14.0;
        if desktop_upper > 0.0 {
            desktop = i.desktop_w.map(|w| desktop_rect(w, y + 8.0));
            y += desktop_upper;
        }
        if split {
            let cy = y + BUTTON_H / 2.0;
            place(&mut buttons, &i.buttons, &[i.upper], right, cy);
            if shares {
                desktop = i.desktop_w.map(|w| desktop_rect(w, cy));
            }
            y += button_upper;
        }
        let cy = y + BUTTON_H / 2.0;
        place(&mut buttons, &i.buttons, &lower, right, cy);
        if !raised {
            desktop = i.desktop_w.map(|w| desktop_rect(w, cy));
        }
    }
    InfoBar {
        top,
        height,
        title,
        msg,
        list,
        buttons,
        desktop,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> DragInput {
        DragInput {
            w: 600.0,
            h: 420.0,
            denied: false,
            note: None,
            path_w: 250.0,
            scope_w: Some(200.0),
        }
    }

    #[test]
    fn 資訊區的高度隨列數改變() {
        let note = |lines| Some(Note { lines, icon: true });
        for (i, height) in [
            (input(), 44.0),
            (
                DragInput {
                    note: note(1),
                    ..input()
                },
                64.0,
            ),
            (
                DragInput {
                    note: note(1),
                    denied: true,
                    ..input()
                },
                84.0,
            ),
            (
                DragInput {
                    note: note(2),
                    ..input()
                },
                82.0,
            ),
        ] {
            let bar = drag_bar(i);
            assert_eq!(bar.height, height, "{i:?}");
            assert_eq!(bar.top, 420.0 - height, "{i:?}");
        }
    }

    #[test]
    fn 只有一列時在正中間() {
        let bar = drag_bar(input());
        let scope = bar.scope.unwrap();
        assert_eq!((scope.top + scope.bottom) / 2.0, bar.top + 22.0);
    }

    #[test]
    fn 路徑放不下時先縮短_剩下不到200才把勾選框移到下一列() {
        // 剩下 568 - 16 - 200 = 352，路徑縮短後留在同一列
        let long = drag_bar(DragInput {
            path_w: 900.0,
            ..input()
        });
        assert_eq!(long.height, 44.0);
        assert!(long.path.right + 16.0 <= long.scope.unwrap().left + 6.0);
        // 剩下 568 - 16 - 360 = 192
        let moved = drag_bar(DragInput {
            path_w: 900.0,
            scope_w: Some(360.0),
            ..input()
        });
        assert_eq!(moved.height, 64.0);
        assert!(moved.scope.unwrap().top >= moved.path.bottom - 4.0);
        assert_eq!(moved.path.right, 584.0);
        // 剩下不到 200，但路徑放得下
        let short = drag_bar(DragInput {
            path_w: 150.0,
            scope_w: Some(360.0),
            ..input()
        });
        assert_eq!(short.height, 44.0);
    }

    fn info() -> InfoInput {
        InfoInput {
            w: 600.0,
            h: 420.0,
            title_w: 120.0,
            msg_h: 0.0,
            lines: 0,
            buttons: vec![76.0, 100.0],
            upper: 0,
            desktop_w: Some(130.0),
        }
    }

    #[test]
    fn 只有標題時高72_放不下時換排法() {
        let bar = info_bar(&info());
        assert_eq!(bar.height, 72.0);
        assert_eq!(bar.buttons[1].right, 584.0);
        let wide = info_bar(&InfoInput {
            title_w: 500.0,
            ..info()
        });
        assert!(wide.height > 72.0);
        assert!(wide.buttons[0].top >= wide.title.bottom);
    }

    #[test]
    fn 清單在矮視窗減少行數_最少兩行() {
        let list = |h: f32, msg_h: f32| {
            let bar = info_bar(&InfoInput {
                h,
                msg_h,
                lines: 9,
                ..info()
            });
            let r = bar.list.unwrap();
            (bar.top, ((r.bottom - r.top - 16.0) / 18.0) as usize)
        };
        assert_eq!(list(540.0, 18.0).1, 5);
        let (top, n) = list(260.0, 18.0);
        assert!(top >= 56.0 && (2..5).contains(&n), "{top} {n}");
        assert_eq!(list(200.0, 36.0).1, 2);
    }
}
