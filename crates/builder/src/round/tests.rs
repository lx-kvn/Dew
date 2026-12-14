use super::*;

fn solid(w: u32, h: u32, rgba: [u8; 4]) -> Rgba {
    Rgba {
        w,
        h,
        px: rgba.repeat((w * h) as usize),
    }
}

fn alpha(img: &Rgba, x: u32, y: u32) -> u8 {
    img.px[((y * img.w + x) * 4 + 3) as usize]
}

#[test]
fn 形狀範圍是零到一而且對稱() {
    let s = shape();
    assert!(s.len() > 500, "曲線要切得夠細，實際 {} 個點", s.len());
    let min_x = s.iter().map(|p| p.0).fold(f64::MAX, f64::min);
    let max_x = s.iter().map(|p| p.0).fold(f64::MIN, f64::max);
    let min_y = s.iter().map(|p| p.1).fold(f64::MAX, f64::min);
    let max_y = s.iter().map(|p| p.1).fold(f64::MIN, f64::max);
    for (v, want) in [(min_x, 0.0), (max_x, 1.0), (min_y, 0.0), (max_y, 1.0)] {
        assert!(
            (v - want).abs() < 0.001,
            "範圍 {min_x}～{max_x}、{min_y}～{max_y}"
        );
    }
    // 角上 45° 那一點：四個角離邊一樣遠
    let corner = |fx: fn(f64) -> f64, fy: fn(f64) -> f64| {
        s.iter()
            .map(|&(x, y)| (fx(x) - fy(y)).abs())
            .zip(s.iter())
            .filter(|(_, p)| fx(p.0) < 0.3 && fy(p.1) < 0.3)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, p)| fx(p.0))
            .unwrap()
    };
    let tl = corner(|x| x, |y| y);
    let br = corner(|x| 1.0 - x, |y| 1.0 - y);
    let tr = corner(|x| 1.0 - x, |y| y);
    assert!(
        (tl - br).abs() < 0.002 && (tl - tr).abs() < 0.002,
        "{tl} {tr} {br}"
    );
}

#[test]
fn 方形圖切出圓角() {
    let out = round(&solid(512, 512, [10, 132, 255, 255]));
    assert_eq!((out.w, out.h, out.px.len()), (256, 256, 256 * 256 * 4));
    for (x, y) in [(0, 0), (255, 0), (0, 255), (255, 255), (10, 128), (128, 10)] {
        assert_eq!(alpha(&out, x, y), 0, "({x}, {y}) 在形狀外面要透明");
    }
    // 範本留白 92／1024 × 256 = 23，角從 36% 才開始彎，所以邊的中間是滿的
    for (x, y) in [(128, 128), (24, 128), (231, 128), (128, 24), (128, 231)] {
        assert_eq!(alpha(&out, x, y), 255, "({x}, {y}) 要不透明");
    }
    // 角落 45° 的地方比一般直角更往內收：(30, 30) 在外面
    assert_eq!(alpha(&out, 30, 30), 0);
    // 上下、左右對稱
    for y in 0..256 {
        for x in 0..256 {
            let a = alpha(&out, x, y);
            assert!(a.abs_diff(alpha(&out, 255 - x, y)) <= 1, "左右 ({x}, {y})");
            assert!(a.abs_diff(alpha(&out, x, 255 - y)) <= 1, "上下 ({x}, {y})");
        }
    }
    // 顏色不變
    let i = ((128 * 256 + 128) * 4) as usize;
    assert_eq!(&out.px[i..i + 3], &[10, 132, 255]);
}

#[test]
fn 滿版的圓角圖不留白() {
    let out = round_full(&solid(512, 512, [10, 132, 255, 255]));
    assert_eq!((out.w, out.h), (256, 256));
    // 四邊的中間頂到畫布邊緣，角落照樣切掉
    for (x, y) in [(0, 128), (255, 128), (128, 0), (128, 255)] {
        assert_eq!(alpha(&out, x, y), 255, "({x}, {y}) 要不透明");
    }
    for (x, y) in [(0, 0), (255, 0), (0, 255), (255, 255)] {
        assert_eq!(alpha(&out, x, y), 0, "({x}, {y}) 要透明");
    }
}

#[test]
fn 不是正方形的圖取中間() {
    // 左右兩邊紅、中間 100 寬是綠：取中間正方形後整張都是綠
    let (w, h) = (300u32, 100u32);
    let mut img = solid(w, h, [255, 0, 0, 255]);
    for y in 0..h {
        for x in 100..200 {
            let i = ((y * w + x) * 4) as usize;
            img.px[i..i + 4].copy_from_slice(&[0, 255, 0, 255]);
        }
    }
    let out = round(&img);
    assert_eq!((out.w, out.h), (256, 256));
    for (x, y) in [(30, 128), (225, 128), (128, 128)] {
        let i = ((y * 256 + x) * 4) as usize;
        assert_eq!(&out.px[i..i + 4], &[0, 255, 0, 255], "({x}, {y})");
    }
}

#[test]
fn 一像素的圖也能切() {
    let out = round(&solid(1, 1, [1, 2, 3, 255]));
    assert_eq!(alpha(&out, 128, 128), 255);
    assert_eq!(alpha(&out, 0, 0), 0);
}
