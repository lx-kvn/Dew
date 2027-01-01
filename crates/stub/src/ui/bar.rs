//! 有背景圖時視窗下方資訊區的版面（ADR-0023、任務單 192、193）。只有位置的計算，不量測文字，
//! 也不繪製。寬度和高度由呼叫的人量好傳入，座標是整個視窗的 DIP。

use ui::geom::rect;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

/// 資訊區左右的留白。
pub const PAD: f32 = 16.0;
/// 資訊區在一般情況下的高度。
pub const HEIGHT: f32 = 60.0;
/// 拖曳頁一列的高度，以及超過一列時第一列中心到資訊區上緣的距離。
pub const ROW: f32 = 20.0;
const FIRST_ROW: f32 = 20.0;
/// 結果頁高 60 的排法中，第二列中心到資訊區上緣的距離。
const SECOND_ROW: f32 = 41.0;
/// 結果頁清單和說明每一行的高度。
pub const LINE: f32 = 18.0;
/// 降版警告的三角形和後面的間距。
pub const NOTE_ICON: f32 = 20.0;
/// 路徑和勾選框之間最少的間距。
pub const PATH_GAP: f32 = 16.0;
/// 路徑文字和「變更…」之間的間距。
pub const CHANGE_GAP: f32 = 10.0;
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
    /// 不換行時的寬度，包含三角形
    pub width: f32,
}

/// 拖曳頁資訊區的內容。
#[derive(Clone, Copy, Debug)]
pub struct DragInput {
    pub w: f32,
    /// 視窗的高度
    pub h: f32,
    pub denied: bool,
    /// 拒絕說明的寬度
    pub denied_w: f32,
    pub note: Option<Note>,
    /// 兩個範圍的安裝路徑中較寬的那一個。0 代表沒有路徑
    pub path_w: f32,
    /// 「變更…」的寬度。0 代表沒有「變更…」。它和路徑同一列，判斷位置時算在路徑的寬度裡
    pub change_w: f32,
    /// 勾選框連同盾牌和文字的寬度
    pub scope_w: Option<f32>,
    /// 有沒有拖曳以外操作的說明這一列
    pub hint: bool,
    /// 說明的寬度。說明沒有顯示時也要傳入，勾選框的位置才不會在說明出現時改變
    pub hint_w: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct DragBar {
    pub top: f32,
    pub height: f32,
    pub denied: Option<D2D_RECT_F>,
    /// 版本或警告。有三角形時，三角形也在這個範圍裡
    pub note: Option<D2D_RECT_F>,
    pub path: Option<D2D_RECT_F>,
    /// 拖曳以外操作的說明
    pub hint: Option<D2D_RECT_F>,
    /// 勾選框的點擊範圍。方塊的左緣是 `left + 6`
    pub scope: Option<D2D_RECT_F>,
}

/// 勾選框放在哪裡。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ScopeSpot {
    /// 右邊，在整個資訊區的垂直正中間
    Middle,
    /// 右邊，和路徑同一列
    PathRow,
    /// 靠左，獨自在最後一列
    OwnRow,
}

/// 左邊由上到下是拒絕說明、版本或警告、路徑和操作說明，勾選框依能不能放下決定位置。
pub fn drag_bar(i: DragInput) -> DragBar {
    let note_lines = i.note.map_or(0, |n| n.lines.max(1));
    let has_path = i.path_w > 0.0;
    let path_w = if i.change_w > 0.0 {
        i.path_w + CHANGE_GAP + i.change_w
    } else {
        i.path_w
    };
    let left_rows = u32::from(i.denied) + note_lines + u32::from(has_path) + u32::from(i.hint);
    let spot = i.scope_w.map(|s| {
        // 勾選框在右邊時，左邊的內容最多可以有多寬
        let beside = i.w - PAD * 2.0 - PATH_GAP - s;
        let all_fit = (!i.denied || i.denied_w <= beside)
            && i.note.is_none_or(|n| n.lines <= 1 && n.width <= beside)
            && path_w <= beside
            && i.hint_w <= beside;
        let only_path = !i.denied && i.note.is_none();
        if all_fit {
            ScopeSpot::Middle
        } else if !only_path && has_path && (path_w <= beside || beside >= PATH_MIN) {
            // 版本或警告在自己的列，使用整個寬度
            ScopeSpot::PathRow
        } else {
            ScopeSpot::OwnRow
        }
    });
    let rows = left_rows + u32::from(spot == Some(ScopeSpot::OwnRow));
    let height = HEIGHT + ROW * rows.saturating_sub(2) as f32;
    let top = i.h - height;
    let mut cy = top + if rows > 1 { FIRST_ROW } else { height / 2.0 };
    let limit = match (spot, i.scope_w) {
        (Some(ScopeSpot::Middle), Some(s)) => i.w - PAD - s - PATH_GAP,
        _ => i.w - PAD,
    };
    let denied = i.denied.then(|| {
        let r = line_rect(PAD, limit, cy, 13.0);
        cy += ROW;
        r
    });
    let note = i.note.map(|_| {
        let first = line_rect(PAD, limit, cy, 13.0);
        cy += ROW * note_lines as f32;
        let bottom = first.bottom + ROW * (note_lines - 1) as f32;
        rect(first.left, first.top, first.right, bottom)
    });
    let mut path_cy = cy;
    let path = has_path.then(|| {
        path_cy = cy;
        let right = match (spot, i.scope_w) {
            (Some(ScopeSpot::PathRow), Some(s)) => i.w - PAD - s - PATH_GAP,
            _ => limit,
        };
        let r = line_rect(PAD, right, cy, 11.0);
        cy += ROW;
        r
    });
    let hint = i.hint.then(|| {
        let r = line_rect(PAD, limit, cy, 11.0);
        cy += ROW;
        r
    });
    let scope = spot.zip(i.scope_w).map(|(spot, s)| {
        let (l, cy) = match spot {
            ScopeSpot::Middle => (i.w - PAD - s, top + height / 2.0),
            ScopeSpot::PathRow => (i.w - PAD - s, path_cy),
            ScopeSpot::OwnRow => (PAD, cy),
        };
        rect(l - 6.0, cy - 11.0, l + s + 6.0, cy + 11.0)
    });
    DragBar {
        top,
        height,
        denied,
        note,
        path,
        hint,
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
    /// 說明不換行時的寬度。說明內含換行字元時是無限大
    pub msg_w: f32,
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
    // 內容能和整列按鈕並排時使用固定的高度
    let beside = |w: f32| w + if row > 0.0 { PATH_GAP + row } else { 0.0 } <= avail;
    let has_msg = i.msg_h > 0.0;
    if i.lines == 0
        && !(has_msg && i.desktop_w.is_some())
        && beside(i.title_w)
        && (!has_msg || beside(i.msg_w))
        && i.desktop_w.is_none_or(beside)
    {
        let top = i.h - HEIGHT;
        let two = has_msg || i.desktop_w.is_some();
        let title_cy = top + if two { FIRST_ROW } else { HEIGHT / 2.0 };
        place(&mut buttons, &i.buttons, &all, right, top + HEIGHT / 2.0);
        let text_right = if row > 0.0 {
            right - row - PATH_GAP
        } else {
            right
        };
        // 說明使用換行格式，基線在上緣下方 14，筆畫中心在上緣下方 9.32
        let msg = has_msg.then(|| {
            let y = top + SECOND_ROW - 9.32;
            rect(PAD, y, text_right, y + LINE)
        });
        return InfoBar {
            top,
            height: HEIGHT,
            title: line_rect(PAD, text_right, title_cy, 14.0),
            msg,
            list: None,
            buttons,
            desktop: i.desktop_w.map(|w| desktop_rect(w, top + SECOND_ROW)),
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
    let height = height_with(shown).max(HEIGHT);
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
            denied_w: 300.0,
            note: None,
            path_w: 250.0,
            change_w: 0.0,
            scope_w: Some(200.0),
            hint: false,
            hint_w: 0.0,
        }
    }

    fn note(lines: u32, width: f32) -> Option<Note> {
        Some(Note {
            lines,
            icon: true,
            width,
        })
    }

    fn center(r: D2D_RECT_F) -> f32 {
        (r.top + r.bottom) / 2.0
    }

    /// 單行文字框的筆畫中心。
    fn stroke(r: D2D_RECT_F, size: f32) -> f32 {
        r.top + (1.0156 - 0.36) * size
    }

    /// 各列由上到下不重疊、都在資訊區內，勾選框和左邊的內容至少隔 16。
    fn check(i: DragInput) -> DragBar {
        let bar = drag_bar(i);
        assert_eq!(bar.top, i.h - bar.height, "{i:?}");
        let rows: Vec<D2D_RECT_F> = [bar.denied, bar.note, bar.path, bar.hint]
            .into_iter()
            .flatten()
            .collect();
        for pair in rows.windows(2) {
            assert!(pair[0].bottom <= pair[1].top, "{i:?}：{pair:?}");
        }
        for r in rows.iter().chain(&bar.scope) {
            assert!(r.top >= bar.top && r.bottom <= i.h, "{i:?}：{r:?}");
        }
        if let Some(s) = bar.scope {
            for r in &rows {
                let below = r.bottom <= s.top + 1.0 || s.bottom <= r.top + 1.0;
                assert!(below || r.right + 16.0 <= s.left + 6.0, "{i:?}：{r:?}");
            }
        }
        bar
    }

    #[test]
    fn 一列和兩列高60_第三列起每列加20() {
        let one = check(input());
        assert_eq!(one.height, 60.0);
        assert!((stroke(one.path.unwrap(), 11.0) - one.top - 30.0).abs() < 0.01);
        let two = check(DragInput {
            note: note(1, 260.0),
            ..input()
        });
        assert_eq!(two.height, 60.0);
        assert!((stroke(two.note.unwrap(), 13.0) - two.top - 20.0).abs() < 0.01);
        assert!((stroke(two.path.unwrap(), 11.0) - two.top - 40.0).abs() < 0.01);
        let three = check(DragInput {
            note: note(1, 260.0),
            denied: true,
            ..input()
        });
        assert_eq!(three.height, 80.0);
        assert!((stroke(three.path.unwrap(), 11.0) - three.top - 60.0).abs() < 0.01);
    }

    #[test]
    fn 說明換行時每多一行多一列() {
        let bar = check(DragInput {
            note: note(2, 700.0),
            ..input()
        });
        // 說明兩列、路徑一列，勾選框和路徑同一列
        assert_eq!(bar.height, 80.0);
        let n = bar.note.unwrap();
        let single = line_rect(0.0, 1.0, 0.0, 13.0);
        assert!((n.bottom - n.top - (single.bottom - single.top) - 20.0).abs() < 0.01);
        assert!((stroke(bar.path.unwrap(), 11.0) - bar.top - 60.0).abs() < 0.01);
        assert_eq!(center(bar.scope.unwrap()), bar.top + 60.0);
    }

    #[test]
    fn 勾選框的四種位置() {
        // 右邊、垂直正中間：剩下 568 - 16 - 200 = 352
        for i in [
            input(),
            DragInput {
                note: note(1, 352.0),
                ..input()
            },
        ] {
            let bar = check(i);
            let s = bar.scope.unwrap();
            assert_eq!((s.right, center(s)), (590.0, bar.top + 30.0), "{i:?}");
        }
        // 只有路徑而且放不下：勾選框在第二列靠左，路徑使用整個寬度
        let second = check(DragInput {
            path_w: 353.0,
            ..input()
        });
        let s = second.scope.unwrap();
        assert_eq!(second.height, 60.0);
        assert_eq!((s.left, center(s)), (10.0, second.top + 40.0));
        assert_eq!(second.path.unwrap().right, 584.0);
        // 說明放不下：勾選框和路徑同一列，路徑縮短
        let beside = check(DragInput {
            note: note(1, 500.0),
            path_w: 900.0,
            ..input()
        });
        let s = beside.scope.unwrap();
        assert_eq!(beside.height, 60.0);
        assert_eq!((s.right, center(s)), (590.0, beside.top + 40.0));
        assert_eq!(beside.path.unwrap().right, 368.0);
        assert_eq!(beside.note.unwrap().right, 584.0);
        // 剩下 568 - 16 - 360 = 192，路徑又放不下：勾選框在最後一列
        let own = check(DragInput {
            note: note(1, 500.0),
            scope_w: Some(360.0),
            ..input()
        });
        let s = own.scope.unwrap();
        assert_eq!(own.height, 80.0);
        assert_eq!((s.left, center(s)), (10.0, own.top + 60.0));
    }

    #[test]
    fn 說明在路徑的下一列() {
        let hinted = || DragInput {
            hint: true,
            hint_w: 200.0,
            ..input()
        };
        // 勾選框在右邊正中間
        let middle = check(hinted());
        assert_eq!(middle.height, 60.0);
        assert!((stroke(middle.path.unwrap(), 11.0) - middle.top - 20.0).abs() < 0.01);
        assert!((stroke(middle.hint.unwrap(), 11.0) - middle.top - 40.0).abs() < 0.01);
        assert_eq!(center(middle.scope.unwrap()), middle.top + 30.0);
        // 勾選框和路徑同一列
        let beside = check(DragInput {
            note: note(1, 500.0),
            path_w: 900.0,
            ..hinted()
        });
        assert_eq!(beside.height, 80.0);
        assert!((stroke(beside.path.unwrap(), 11.0) - beside.top - 40.0).abs() < 0.01);
        assert!((stroke(beside.hint.unwrap(), 11.0) - beside.top - 60.0).abs() < 0.01);
        assert_eq!(center(beside.scope.unwrap()), beside.top + 40.0);
        // 勾選框獨自在最後一列
        let own = check(DragInput {
            path_w: 353.0,
            ..hinted()
        });
        assert_eq!(own.height, 80.0);
        assert!((stroke(own.hint.unwrap(), 11.0) - own.top - 40.0).abs() < 0.01);
        assert_eq!(center(own.scope.unwrap()), own.top + 60.0);
    }

    fn info() -> InfoInput {
        InfoInput {
            w: 600.0,
            h: 420.0,
            title_w: 120.0,
            msg_h: 0.0,
            msg_w: 0.0,
            lines: 0,
            buttons: vec![76.0, 100.0],
            upper: 0,
            desktop_w: Some(130.0),
        }
    }

    #[test]
    fn 標題加一項內容時高60() {
        let title_only = InfoInput {
            desktop_w: None,
            ..info()
        };
        let with_msg = InfoInput {
            msg_h: 18.0,
            msg_w: 200.0,
            ..title_only.clone()
        };
        for (i, title_cy) in [(title_only, 30.0), (with_msg, 20.0), (info(), 20.0)] {
            let bar = info_bar(&i);
            assert_eq!(bar.height, 60.0, "{i:?}");
            assert!((stroke(bar.title, 14.0) - bar.top - title_cy).abs() < 0.01);
            assert_eq!(bar.buttons[1].right, 584.0);
            assert_eq!(center(bar.buttons[0]), bar.top + 30.0);
            assert!(bar.title.right + 16.0 <= bar.buttons[0].left);
            if let Some(m) = bar.msg {
                assert!((m.top + 9.32 - bar.top - 41.0).abs() < 0.01);
                assert!(m.right + 16.0 <= bar.buttons[0].left);
            }
            if let Some(d) = bar.desktop {
                assert_eq!(center(d), bar.top + 41.0);
            }
        }
    }

    #[test]
    fn 內容放不下時使用比較高的排法() {
        let msg = InfoInput {
            msg_h: 18.0,
            msg_w: 200.0,
            desktop_w: None,
            ..info()
        };
        for i in [
            InfoInput {
                title_w: 500.0,
                ..info()
            },
            InfoInput {
                msg_w: 500.0,
                ..msg.clone()
            },
            InfoInput {
                msg_w: f32::INFINITY,
                ..msg.clone()
            },
            InfoInput {
                desktop_w: Some(130.0),
                ..msg.clone()
            },
            InfoInput { lines: 1, ..info() },
        ] {
            let bar = info_bar(&i);
            assert!(bar.height > 60.0, "{i:?}");
            assert!(bar.buttons[0].top >= bar.title.bottom, "{i:?}");
        }
    }

    #[test]
    fn 比較高的排法至少高60() {
        let bar = info_bar(&InfoInput {
            title_w: 900.0,
            buttons: Vec::new(),
            desktop_w: None,
            ..info()
        });
        assert_eq!(bar.height, 60.0);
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
