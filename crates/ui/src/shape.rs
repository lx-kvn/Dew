//! Apple 範本的連續曲率圓角（任務單 192）。

use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::core::Result;

/// 右上角的 10 段三次貝茲曲線。抄自 `builder/src/round.rs` 的 `PATH`（原始檔是
/// `../素材/App Icon 範本/App Icon 曲線範本.svg`）從 `(-373,-373)` 到 `(0,0)` 的部分。
/// 每個點改成（離右緣的距離, 離上緣的距離），單位和範本相同，除以 [`UNIT`] 得到半徑的倍數。
/// `ui` 不可以依賴 `builder`，所以在這裡抄一份。
const CORNER: [[(f32, f32); 3]; 10] = [
    [(358.757, 0.0), (344.517, 0.0), (330.274, 0.084)],
    [(318.278, 0.153), (306.284, 0.291), (294.291, 0.616)],
    [(268.157, 1.325), (241.797, 2.863), (215.953, 7.509)],
    [(189.736, 12.221), (165.336, 19.913), (141.516, 32.037)],
    [(118.103, 43.955), (96.679, 59.526), (78.102, 78.103)],
    [(59.526, 96.679), (43.954, 118.104), (32.037, 141.516)],
    [(19.912, 165.336), (12.221, 189.736), (7.508, 215.954)],
    [(2.863, 241.797), (1.325, 268.158), (0.616, 294.291)],
    [(0.291, 306.284), (0.153, 318.278), (0.084, 330.274)],
    [(0.0, 344.517), (0.0, 358.757), (0.0, 373.0)],
];
/// 曲線起點離角的距離。
const EXTENT: f32 = 373.0;
/// 名目半徑對應的範本長度。
const UNIT: f32 = 230.0;

type Point = (f32, f32);

/// 一個角：起點和 10 段曲線（控制點 1、控制點 2、終點），依順時針方向排列。
#[derive(Clone, Debug, PartialEq)]
struct Corner {
    start: Point,
    curves: Vec<[Point; 3]>,
}

/// 寬或高放不下兩個角時縮小半徑。
fn fitted_radius(rect: &D2D_RECT_F, r: f32) -> f32 {
    let w = (rect.right - rect.left).max(0.0);
    let h = (rect.bottom - rect.top).max(0.0);
    r.max(0.0).min(w.min(h) / 2.0 / (EXTENT / UNIT))
}

/// 依順時針方向的四個角：右上、右下、左下、左上。角和角之間是直線。
fn corners(rect: &D2D_RECT_F, r: f32) -> [Corner; 4] {
    let k = fitted_radius(rect, r) / UNIT;
    let D2D_RECT_F {
        left,
        top,
        right,
        bottom,
    } = *rect;
    // 把右上角鏡射到指定的角。`sx`、`sy` 是從角往矩形內部的方向
    let make = |cx: f32, cy: f32, sx: f32, sy: f32, reverse: bool| {
        let map = |(dx, dy): Point| (cx + sx * dx * k, cy + sy * dy * k);
        let mut points = vec![map((EXTENT, 0.0))];
        points.extend(CORNER.iter().flatten().map(|&p| map(p)));
        if reverse {
            points.reverse();
        }
        Corner {
            start: points[0],
            curves: points[1..]
                .chunks_exact(3)
                .map(|c| [c[0], c[1], c[2]])
                .collect(),
        }
    };
    [
        make(right, top, -1.0, 1.0, false),
        make(right, bottom, -1.0, -1.0, true),
        make(left, bottom, 1.0, -1.0, false),
        make(left, top, 1.0, 1.0, true),
    ]
}

/// Apple 範本曲線的圓角矩形。`r` 是名目半徑，曲線從離角 373/230 倍半徑的位置開始。
pub fn smooth_rect(d2d: &ID2D1Factory, rect: D2D_RECT_F, r: f32) -> Result<ID2D1PathGeometry> {
    // 點的型別沒有從 `windows` 匯出，所以從貝茲線段的欄位取得
    let point = |(x, y): Point| {
        let mut s = D2D1_BEZIER_SEGMENT::default();
        s.point1.X = x;
        s.point1.Y = y;
        s.point1
    };
    let corners = corners(&rect, r);
    // SAFETY: 一般 COM 呼叫。`sink` 只在本函式內使用，`Close` 之後不再呼叫
    unsafe {
        let geometry = d2d.CreatePathGeometry()?;
        let sink = geometry.Open()?;
        sink.BeginFigure(point(corners[0].start), D2D1_FIGURE_BEGIN_FILLED);
        for (n, corner) in corners.iter().enumerate() {
            if n > 0 {
                sink.AddLine(point(corner.start));
            }
            for [a, b, c] in &corner.curves {
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: point(*a),
                    point2: point(*b),
                    point3: point(*c),
                });
            }
        }
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close()?;
        Ok(geometry)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::rect;

    fn points(c: &Corner) -> Vec<Point> {
        std::iter::once(c.start)
            .chain(c.curves.iter().flatten().copied())
            .collect()
    }

    fn close(a: Point, b: Point) -> bool {
        (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01
    }

    #[test]
    fn 四個角互相對稱() {
        let r = rect(10.0, 20.0, 110.0, 80.0);
        let [tr, br, bl, tl] = corners(&r, 8.0).map(|c| points(&c));
        let (mx, my) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
        let n = tr.len();
        assert_eq!(n, 31);
        for i in 0..n {
            let (x, y) = tr[i];
            assert!(close(br[n - 1 - i], (x, 2.0 * my - y)));
            assert!(close(bl[i], (2.0 * mx - x, 2.0 * my - y)));
            assert!(close(tl[n - 1 - i], (2.0 * mx - x, y)));
        }
        // 右上角對 45 度線也是對稱的
        for i in 0..n {
            let (x, y) = tr[n - 1 - i];
            let mirrored = (r.right - (y - r.top), r.top + (r.right - x));
            assert!((tr[i].0 - mirrored.0).abs() < 0.05, "{i}");
            assert!((tr[i].1 - mirrored.1).abs() < 0.05, "{i}");
        }
    }

    #[test]
    fn 所有的點都在矩形內() {
        for (w, h, r) in [
            (100.0, 30.0, 6.5),
            (16.0, 16.0, 3.6),
            (3.0, 1.0, 20.0),
            (0.0, 0.0, 5.0),
        ] {
            let area = rect(5.0, 7.0, 5.0 + w, 7.0 + h);
            for c in corners(&area, r) {
                for (x, y) in points(&c) {
                    assert!(
                        x >= area.left - 0.001 && x <= area.right + 0.001,
                        "{w}x{h} {x}"
                    );
                    assert!(
                        y >= area.top - 0.001 && y <= area.bottom + 0.001,
                        "{w}x{h} {y}"
                    );
                }
            }
        }
    }

    #[test]
    fn 直線和曲線相接處的方向連續() {
        let area = rect(0.0, 0.0, 120.0, 60.0);
        let [tr, br, bl, tl] = corners(&area, 10.0).map(|c| points(&c));
        // 每個角的第一個和最後一個控制點要在相鄰的直線上
        let n = tr.len();
        for (c, first_horizontal) in [(&tr, true), (&br, false), (&bl, true), (&tl, false)] {
            let same = |a: Point, b: Point, horizontal: bool| {
                if horizontal {
                    (a.1 - b.1).abs() < 0.001
                } else {
                    (a.0 - b.0).abs() < 0.001
                }
            };
            assert!(same(c[0], c[1], first_horizontal));
            assert!(same(c[n - 1], c[n - 2], !first_horizontal));
        }
    }

    #[test]
    fn 很小的矩形縮小半徑() {
        let area = rect(0.0, 0.0, 10.0, 4.0);
        let r = fitted_radius(&area, 6.5);
        assert!((r * EXTENT / UNIT - 2.0).abs() < 0.001, "{r}");
        assert_eq!(fitted_radius(&rect(0.0, 0.0, 100.0, 100.0), 6.5), 6.5);
        // SAFETY: 一般 COM 呼叫
        let d2d: ID2D1Factory =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) }.unwrap();
        for area in [area, rect(1.0, 1.0, 1.0, 1.0)] {
            smooth_rect(&d2d, area, 6.5).unwrap();
        }
    }
}
