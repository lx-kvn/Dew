//! G3 圓角（任務單 035）：把圖示切成 Apple 範本的連續曲率圓角方形。做法照實驗 08。

use crate::icon::Rgba;

/// 輸出大小：安裝清單放的就是 256 px。
pub(crate) const SIZE: u32 = 256;

/// 範本留白：1024 的畫布上，形狀是 840 大小、四邊各留 92。
const MARGIN: f64 = 92.0 / 1024.0;
const SIDE: f64 = 840.0 / 1024.0;

/// `../素材/App Icon 範本/App Icon 曲線範本.svg` 的路徑，原樣抄過來（2026-12-14，跟
/// `App Icon 圖標繪製範本.svg` 裡的一樣）。只有絕對座標的 M／C／L／Z。
/// SVG 裡外面包一層 `translate(1024, 373)`，加回去就是 0～1024 的座標。
const PATH: &str = "\
M0,278\
C0,292.243 0.006,306.483 -0.084,320.726\
C-0.153,332.722 -0.291,344.716 -0.616,356.709\
C-1.325,382.843 -2.863,409.203 -7.508,435.047\
C-12.221,461.264 -19.912,485.664 -32.037,509.484\
C-43.954,532.897 -59.526,554.321 -78.102,572.898\
C-96.679,591.474 -118.103,607.046 -141.516,618.963\
C-165.336,631.088 -189.736,638.779 -215.953,643.492\
C-241.797,648.137 -268.157,649.675 -294.291,650.384\
C-306.284,650.709 -318.278,650.847 -330.274,650.916\
C-344.517,651.006 -358.757,651 -373,651\
L-651,651\
C-665.243,651 -679.483,651.006 -693.726,650.916\
C-705.722,650.847 -717.716,650.709 -729.709,650.384\
C-755.842,649.675 -782.203,648.137 -808.046,643.492\
C-834.264,638.779 -858.664,631.088 -882.484,618.963\
C-905.896,607.046 -927.321,591.474 -945.897,572.898\
C-964.474,554.321 -980.045,532.897 -991.963,509.484\
C-1004.087,485.664 -1011.779,461.264 -1016.491,435.047\
C-1021.137,409.203 -1022.675,382.843 -1023.383,356.709\
C-1023.709,344.716 -1023.847,332.722 -1023.916,320.726\
C-1024.006,306.483 -1024,292.243 -1024,278\
L-1024,0\
C-1024,-14.243 -1024.006,-28.483 -1023.916,-42.726\
C-1023.847,-54.722 -1023.709,-66.716 -1023.383,-78.709\
C-1022.675,-104.842 -1021.137,-131.203 -1016.491,-157.046\
C-1011.779,-183.264 -1004.087,-207.664 -991.963,-231.484\
C-980.045,-254.896 -964.474,-276.321 -945.897,-294.897\
C-927.321,-313.474 -905.896,-329.045 -882.484,-340.963\
C-858.664,-353.087 -834.264,-360.779 -808.046,-365.491\
C-782.203,-370.137 -755.842,-371.675 -729.709,-372.384\
C-717.716,-372.709 -705.722,-372.847 -693.726,-372.916\
C-679.483,-373.006 -665.243,-373 -651,-373\
L-373,-373\
C-358.757,-373 -344.517,-373.006 -330.274,-372.916\
C-318.278,-372.847 -306.284,-372.709 -294.291,-372.384\
C-268.157,-371.675 -241.797,-370.137 -215.953,-365.491\
C-189.736,-360.779 -165.336,-353.087 -141.516,-340.963\
C-118.103,-329.045 -96.679,-313.474 -78.102,-294.897\
C-59.526,-276.321 -43.954,-254.896 -32.037,-231.484\
C-19.912,-207.664 -12.221,-183.264 -7.508,-157.046\
C-2.863,-131.203 -1.325,-104.842 -0.616,-78.709\
C-0.291,-66.716 -0.153,-54.722 -0.084,-42.726\
C0.006,-28.483 0,-14.243 0,0\
L0,278\
Z";

/// 每段三次貝茲曲線切幾份。1024 上誤差遠小於 0.1 px。
const STEPS: u32 = 24;

/// 把範本路徑換成 0～1 的封閉多邊形。
pub(crate) fn shape() -> Vec<(f64, f64)> {
    let mut nums = Vec::new();
    let mut cmds = Vec::new();
    let mut cur = String::new();
    let flush = |cur: &mut String, nums: &mut Vec<f64>| {
        if !cur.is_empty() {
            nums.push(cur.parse::<f64>().expect("範本路徑的數字"));
            cur.clear();
        }
    };
    for c in PATH.chars() {
        match c {
            'M' | 'C' | 'L' | 'Z' => {
                flush(&mut cur, &mut nums);
                cmds.push((c, nums.len()));
            }
            ',' | ' ' => flush(&mut cur, &mut nums),
            '-' => {
                flush(&mut cur, &mut nums);
                cur.push(c);
            }
            _ => cur.push(c),
        }
    }
    flush(&mut cur, &mut nums);

    let pt = |i: usize| ((nums[i] + 1024.0) / 1024.0, (nums[i + 1] + 373.0) / 1024.0);
    let mut poly = Vec::new();
    let mut at = (0.0, 0.0);
    for (k, &(cmd, start)) in cmds.iter().enumerate() {
        let end = cmds.get(k + 1).map_or(nums.len(), |c| c.1);
        let mut i = start;
        while i < end {
            match cmd {
                'M' | 'L' => {
                    at = pt(i);
                    poly.push(at);
                    i += 2;
                }
                'C' => {
                    let (c1, c2, p) = (pt(i), pt(i + 2), pt(i + 4));
                    for s in 1..=STEPS {
                        let t = f64::from(s) / f64::from(STEPS);
                        let u = 1.0 - t;
                        let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                        poly.push((
                            a * at.0 + b * c1.0 + c * c2.0 + d * p.0,
                            a * at.1 + b * c1.1 + c * c2.1 + d * p.1,
                        ));
                    }
                    at = p;
                    i += 6;
                }
                _ => unreachable!("範本路徑只有 M／C／L／Z"),
            }
        }
    }
    poly
}

/// 多邊形（放在 `[off, off + side]`）在 `size`×`size` 的格子上，每個像素被蓋住多少（0～1）。
/// 每個像素切 16 條掃描線，每條線上算精確的水平覆蓋。
fn coverage(poly: &[(f64, f64)], size: u32, off: f64, side: f64) -> Vec<f64> {
    const SUB: u32 = 16;
    let pts: Vec<(f64, f64)> = poly
        .iter()
        .map(|&(x, y)| (off + x * side, off + y * side))
        .collect();
    let n = size as usize;
    let mut cov = vec![0.0f64; n * n];
    let mut xs = Vec::new();
    for row in 0..size * SUB {
        let y = (f64::from(row) + 0.5) / f64::from(SUB);
        xs.clear();
        for i in 0..pts.len() {
            let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
            if (a.1 <= y) != (b.1 <= y) {
                xs.push(a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0));
            }
        }
        xs.sort_by(f64::total_cmp);
        let py = (row / SUB) as usize;
        for pair in xs.chunks_exact(2) {
            let (l, r) = (pair[0].max(0.0), pair[1].min(f64::from(size)));
            if l >= r {
                continue;
            }
            for px in (l.floor() as usize)..(r.ceil() as usize).min(n) {
                let w = r.min(px as f64 + 1.0) - l.max(px as f64);
                if w > 0.0 {
                    cov[py * n + px] += w / f64::from(SUB);
                }
            }
        }
    }
    cov
}

/// 雙線性取樣，用預乘透明度算（邊緣才不會有黑邊）。回傳預乘的 0～1。
fn sample(src: &Rgba, x: f64, y: f64) -> [f64; 4] {
    let max_x = f64::from(src.w - 1);
    let max_y = f64::from(src.h - 1);
    let fx = (x - 0.5).clamp(0.0, max_x);
    let fy = (y - 0.5).clamp(0.0, max_y);
    let (x0, y0) = (fx.floor() as u32, fy.floor() as u32);
    let (x1, y1) = ((x0 + 1).min(src.w - 1), (y0 + 1).min(src.h - 1));
    let (tx, ty) = (fx - f64::from(x0), fy - f64::from(y0));
    let get = |x: u32, y: u32| {
        let i = ((y * src.w + x) * 4) as usize;
        let a = f64::from(src.px[i + 3]) / 255.0;
        [
            f64::from(src.px[i]) / 255.0 * a,
            f64::from(src.px[i + 1]) / 255.0 * a,
            f64::from(src.px[i + 2]) / 255.0 * a,
            a,
        ]
    };
    let (a, b, c, d) = (get(x0, y0), get(x1, y0), get(x0, y1), get(x1, y1));
    std::array::from_fn(|k| {
        (a[k] * (1.0 - tx) + b[k] * tx) * (1.0 - ty) + (c[k] * (1.0 - tx) + d[k] * tx) * ty
    })
}

/// 安裝畫面用的圓角圖示：形狀照範本四邊留白。
pub(crate) fn round(src: &Rgba) -> Rgba {
    cut(src, MARGIN, SIDE)
}

/// exe 外層用的圓角圖示：同一個形狀，不留白、填滿畫布（留白的話在工作列上會看起來太小）。
pub(crate) fn round_full(src: &Rgba) -> Rgba {
    cut(src, 0.0, 1.0)
}

/// 把圖示切成圓角方形：輸出 256×256，`margin`、`side` 是形狀的位置和大小（佔畫布的比例），
/// 圖示縮放到填滿形狀的正方形（不是正方形的圖取中間），形狀外面全透明。`src` 不能是空的。
fn cut(src: &Rgba, margin: f64, side: f64) -> Rgba {
    assert!(src.w > 0 && src.h > 0, "圖不能是空的");
    let size = f64::from(SIZE);
    let (off, side) = (size * margin, size * side);
    let cov = coverage(&shape(), SIZE, off, side);
    let short = f64::from(src.w.min(src.h));
    let scale = short / side;
    // 不是正方形的圖取中間的正方形
    let (cx, cy) = (
        (f64::from(src.w) - short) / 2.0,
        (f64::from(src.h) - short) / 2.0,
    );
    let mut px = vec![0u8; (SIZE * SIZE * 4) as usize];
    for y in 0..SIZE {
        for x in 0..SIZE {
            let c = cov[(y * SIZE + x) as usize].min(1.0);
            if c <= 0.0 {
                continue;
            }
            let p = sample(
                src,
                cx + (f64::from(x) + 0.5 - off) * scale,
                cy + (f64::from(y) + 0.5 - off) * scale,
            );
            let i = ((y * SIZE + x) * 4) as usize;
            if p[3] > 0.0 {
                for (dst, v) in px[i..i + 3].iter_mut().zip(p) {
                    *dst = (v / p[3] * 255.0).round().min(255.0) as u8;
                }
            }
            px[i + 3] = (p[3] * c * 255.0).round().min(255.0) as u8;
        }
    }
    Rgba {
        w: SIZE,
        h: SIZE,
        px,
    }
}

#[cfg(test)]
mod tests;
