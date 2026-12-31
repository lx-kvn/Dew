//! 顏色：兩套主題（淺色、深色）。

use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;

pub fn rgba(hex: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((hex >> 16) & 0xff) as f32 / 255.0,
        g: ((hex >> 8) & 0xff) as f32 / 255.0,
        b: (hex & 0xff) as f32 / 255.0,
        a,
    }
}

/// 淺色照舊專案（Apple 的系統色），深色用 Apple 深色模式的對應值。
#[derive(Clone, Copy)]
pub struct Theme {
    /// 視窗背景
    pub bg: D2D1_COLOR_F,
    /// 主要文字
    pub text: D2D1_COLOR_F,
    /// 說明、版本、路徑
    pub sub: D2D1_COLOR_F,
    /// 箭頭、關閉鈕等圖示
    pub tertiary: D2D1_COLOR_F,
    /// 主要按鈕底色、焦點框、資訊符號
    pub accent: D2D1_COLOR_F,
    /// 主要按鈕滑過時
    pub accent_hover: D2D1_COLOR_F,
    /// 連結色的文字
    pub accent_text: D2D1_COLOR_F,
    /// 進度條
    pub progress: D2D1_COLOR_F,
    /// 進度條的軌道
    pub track: D2D1_COLOR_F,
    /// 成功符號的底色
    pub success: D2D1_COLOR_F,
    /// 成功的文字
    pub success_text: D2D1_COLOR_F,
    /// 警告符號的底色
    pub warning: D2D1_COLOR_F,
    /// 警告的文字
    pub warning_text: D2D1_COLOR_F,
    /// 錯誤符號的底色
    pub danger: D2D1_COLOR_F,
    /// 錯誤的文字
    pub danger_text: D2D1_COLOR_F,
    /// 破壞性按鈕的文字
    pub danger_button: D2D1_COLOR_F,
    /// 使用者自己取消時的符號底色
    pub neutral: D2D1_COLOR_F,
    /// 滑過時的底色
    pub hover: D2D1_COLOR_F,
    /// 次要按鈕的底色
    pub btn2: D2D1_COLOR_F,
    /// 次要按鈕滑過時
    pub btn2_hover: D2D1_COLOR_F,
    /// 清單框的背景
    pub box_bg: D2D1_COLOR_F,
    /// 清單框的外框
    pub box_border: D2D1_COLOR_F,
}

/// 淺色主題的視窗背景色（`0xRRGGBB`）。背景圖透明的部分也墊這個顏色。
pub const LIGHT_BG: u32 = 0xf5f5f7;

pub const LIGHT: Theme = Theme {
    bg: hex(LIGHT_BG, 1.0),
    text: hex(0x1d1d1f, 1.0),
    sub: hex(0x6e6e73, 1.0),
    tertiary: hex(0x86868b, 1.0),
    accent: hex(0x0071e3, 1.0),
    accent_hover: hex(0x0062c4, 1.0),
    accent_text: hex(0x0066cc, 1.0),
    progress: hex(0x0071e3, 1.0),
    track: hex(0xe5e5ea, 1.0),
    success: hex(0x2e9e4a, 1.0),
    success_text: hex(0x1e7f37, 1.0),
    warning: hex(0xdd6e00, 1.0),
    warning_text: hex(0x9e6400, 1.0),
    danger: hex(0xd70015, 1.0),
    danger_text: hex(0xd70015, 1.0),
    danger_button: hex(0xb80012, 1.0),
    neutral: hex(0x6e6e73, 1.0),
    hover: hex(0x000000, 0.06),
    btn2: hex(0xe5e5ea, 1.0),
    btn2_hover: hex(0xd8d8dd, 1.0),
    box_bg: hex(0xffffff, 1.0),
    box_border: hex(0xe5e5ea, 1.0),
};

pub const DARK: Theme = Theme {
    bg: hex(0x1f1f1f, 1.0),
    text: hex(0xf5f5f7, 1.0),
    sub: hex(0x98989d, 1.0),
    tertiary: hex(0x8e8e93, 1.0),
    accent: hex(0x0071e3, 1.0),
    accent_hover: hex(0x0a6fd8, 1.0),
    accent_text: hex(0x409cff, 1.0),
    progress: hex(0x409cff, 1.0),
    track: hex(0x3a3a3c, 1.0),
    success: hex(0x2e9e4a, 1.0),
    success_text: hex(0x30d158, 1.0),
    warning: hex(0xdd6e00, 1.0),
    warning_text: hex(0xff9f0a, 1.0),
    danger: hex(0xd70015, 1.0),
    danger_text: hex(0xff6961, 1.0),
    danger_button: hex(0xff9f9a, 1.0),
    neutral: hex(0x8e8e93, 1.0),
    hover: hex(0xffffff, 0.08),
    btn2: hex(0x3a3a3c, 1.0),
    btn2_hover: hex(0x48484a, 1.0),
    box_bg: hex(0x2c2c2e, 1.0),
    box_border: hex(0x3a3a3c, 1.0),
};

// ---------- 有背景圖時（ADR-0023） ----------

/// 圖片的平均相對亮度低於這個值時視為深色的圖片。
pub const PHOTO_DARK_BELOW: f32 = 0.18;

/// 直接寫在圖片上的深色和淺色文字。
pub const STAGE_TEXT_DARK: D2D1_COLOR_F = hex(0x1d1d1f, 1.0);
pub const STAGE_TEXT_LIGHT: D2D1_COLOR_F = hex(0xffffff, 1.0);

/// 光暈不透明度的上限。超過時改用實色底色或外框。
pub const HALO_MAX: f32 = 0.5;

/// 光暈的顏色，和文字相反。
pub fn halo_color(text: D2D1_COLOR_F) -> D2D1_COLOR_F {
    if luminance(text) < PHOTO_DARK_BELOW {
        hex(0xffffff, 1.0)
    } else {
        hex(0x000000, 1.0)
    }
}

/// 讓 98% 的 `pixels`（RGB）對 `text` 達到 `ratio` 的最小光暈不透明度，以 0.01 為一格。
/// `coverage` 是光暈遮罩在筆畫周圍的覆蓋率。沒有像素或本來就達到時是 0，
/// 不透明的光暈也達不到時大於 1。
pub fn halo_alpha(
    text: D2D1_COLOR_F,
    pixels: impl Iterator<Item = [u8; 3]>,
    ratio: f32,
    coverage: f32,
) -> f32 {
    const NEVER: u32 = 101;
    let halo = halo_color(text);
    let passes = |[r, g, b]: [u8; 3], step: u32| {
        let bottom = D2D1_COLOR_F {
            r: f32::from(r) / 255.0,
            g: f32::from(g) / 255.0,
            b: f32::from(b) / 255.0,
            a: 1.0,
        };
        let top = D2D1_COLOR_F {
            a: step as f32 / 100.0 * coverage,
            ..halo
        };
        contrast(text, over(top, bottom)) >= ratio
    };
    // 每一格有幾個像素是從這一格開始合格。光暈和文字的顏色相反，不透明度越高，
    // 合格之後不會再變成不合格，所以可以二分搜尋
    let mut needed = [0usize; NEVER as usize + 1];
    let mut count = 0usize;
    for p in pixels {
        let step = if passes(p, 0) {
            0
        } else if !passes(p, 100) {
            NEVER
        } else {
            let (mut lo, mut hi) = (1, 100);
            while lo < hi {
                let mid = (lo + hi) / 2;
                if passes(p, mid) {
                    hi = mid;
                } else {
                    lo = mid + 1;
                }
            }
            lo
        };
        needed[step as usize] += 1;
        count += 1;
    }
    let target = (count * 98).div_ceil(100);
    let mut reached = 0;
    let step = needed
        .iter()
        .position(|&n| {
            reached += n;
            reached >= target
        })
        .unwrap_or(0);
    step as f32 / 100.0
}

/// 深色文字需要的光暈不超過這個值時才算是淺色的背景。深色字加上白色光暈在中間調的
/// 圖片上看起來像浮雕，所以只在光暈幾乎看不見時使用深色字。
pub const DARK_TEXT_HALO_MAX: f32 = 0.10;

/// 整個圖片區使用的文字顏色。`regions` 是每一個元素後方的像素、它要達到的對比值，以及
/// 它的光暈遮罩覆蓋率。
/// 深色文字需要的光暈不超過 [`DARK_TEXT_HALO_MAX`] 而且比白色文字少時用深色。其他情況
/// 優先用白色，白色超過 [`HALO_MAX`] 時用需要的值較小的顏色。兩種顏色需要的值相同時依照
/// 圖片的平均相對亮度 `average` 選擇。
pub fn stage_text(regions: &[(&[[u8; 3]], f32, f32)], average: f32) -> D2D1_COLOR_F {
    let need = |text| {
        regions
            .iter()
            .map(|&(pixels, ratio, coverage)| {
                halo_alpha(text, pixels.iter().copied(), ratio, coverage)
            })
            .fold(0.0, f32::max)
    };
    let (dark, light) = (need(STAGE_TEXT_DARK), need(STAGE_TEXT_LIGHT));
    let use_dark = if dark == light {
        average >= PHOTO_DARK_BELOW
    } else {
        dark < light && (dark <= DARK_TEXT_HALO_MAX || light > HALO_MAX)
    };
    if use_dark {
        STAGE_TEXT_DARK
    } else {
        STAGE_TEXT_LIGHT
    }
}

/// sRGB 的一個通道（0 到 1）轉成線性。
pub fn linear(channel: f32) -> f32 {
    if channel <= 0.04045 {
        channel / 12.92
    } else {
        ((channel + 0.055) / 1.055).powf(2.4)
    }
}

/// WCAG 2.1 的相對亮度。不考慮透明度。
pub fn luminance(c: D2D1_COLOR_F) -> f32 {
    0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b)
}

/// WCAG 2.1 的對比值，結果介於 1 和 21 之間。
pub fn contrast(a: D2D1_COLOR_F, b: D2D1_COLOR_F) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// 半透明的 `top` 疊在不透明的 `bottom` 上得到的顏色。Direct2D 在 sRGB 的數值上混合。
pub fn over(top: D2D1_COLOR_F, bottom: D2D1_COLOR_F) -> D2D1_COLOR_F {
    let mix = |t: f32, b: f32| t * top.a + b * (1.0 - top.a);
    D2D1_COLOR_F {
        r: mix(top.r, bottom.r),
        g: mix(top.g, bottom.g),
        b: mix(top.b, bottom.b),
        a: 1.0,
    }
}

pub const fn hex(hex: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((hex >> 16) & 0xff) as f32 / 255.0,
        g: ((hex >> 8) & 0xff) as f32 / 255.0,
        b: (hex & 0xff) as f32 / 255.0,
        a,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const THEMES: [(&str, Theme); 2] = [("LIGHT", LIGHT), ("DARK", DARK)];

    #[test]
    fn 對比_黑白是21() {
        let value = contrast(hex(0x000000, 1.0), hex(0xffffff, 1.0));
        for (name, _) in THEMES {
            assert!((value - 21.0).abs() < 0.01, "{name} 的黑白對比是 {value}");
        }
    }

    #[test]
    fn 文字對背景和清單框至少4點5() {
        for (name, t) in THEMES {
            for (field, c) in [
                ("text", t.text),
                ("sub", t.sub),
                ("accent_text", t.accent_text),
                ("success_text", t.success_text),
                ("warning_text", t.warning_text),
                ("danger_text", t.danger_text),
            ] {
                let bg = contrast(c, t.bg);
                let box_bg = contrast(c, t.box_bg);
                assert!(bg >= 4.5, "{name} 的 {field} 對 bg 是 {bg}");
                assert!(box_bg >= 4.5, "{name} 的 {field} 對 box_bg 是 {box_bg}");
            }
        }
    }

    #[test]
    fn 破壞性按鈕的文字對比() {
        for (name, t) in THEMES {
            // 有背景圖的資訊區以 `box_bg` 為按鈕底色，滑過時疊上 `hover`
            let box_hover = over(t.hover, t.box_bg);
            for (field, bg) in [
                ("btn2", t.btn2),
                ("btn2_hover", t.btn2_hover),
                ("box_bg", t.box_bg),
                ("box_bg 疊上 hover", box_hover),
            ] {
                let value = contrast(t.danger_button, bg);
                assert!(
                    value >= 4.5,
                    "{name} 的 danger_button 對 {field} 是 {value}"
                );
            }
        }
    }

    #[test]
    fn 圖示對背景至少3() {
        for (name, t) in THEMES {
            for (field, c) in [
                ("tertiary", t.tertiary),
                ("accent", t.accent),
                ("success", t.success),
                ("warning", t.warning),
                ("danger", t.danger),
                ("neutral", t.neutral),
            ] {
                let value = contrast(c, t.bg);
                assert!(value >= 3.0, "{name} 的 {field} 對 bg 是 {value}");
            }
        }
    }

    #[test]
    fn 符號底色上的白色至少3() {
        let white = hex(0xffffff, 1.0);
        for (name, t) in THEMES {
            for (field, c) in [
                ("success", t.success),
                ("warning", t.warning),
                ("danger", t.danger),
                ("neutral", t.neutral),
            ] {
                let value = contrast(white, c);
                assert!(value >= 3.0, "{name} 的白色對 {field} 是 {value}");
            }
        }
    }

    #[test]
    fn 主要按鈕上的白字至少4點5() {
        let white = hex(0xffffff, 1.0);
        for (name, t) in THEMES {
            for (field, c) in [("accent", t.accent), ("accent_hover", t.accent_hover)] {
                let value = contrast(white, c);
                assert!(value >= 4.5, "{name} 的白色對 {field} 是 {value}");
            }
        }
    }

    #[test]
    fn 進度條對軌道至少3() {
        for (name, t) in THEMES {
            let value = contrast(t.progress, t.track);
            assert!(value >= 3.0, "{name} 的 progress 對 track 是 {value}");
        }
    }

    fn solid(v: u8) -> Vec<[u8; 3]> {
        vec![[v; 3]; 100]
    }

    fn checker() -> Vec<[u8; 3]> {
        (0..100)
            .map(|n| [if n % 2 == 0 { 0 } else { 255 }; 3])
            .collect()
    }

    fn composite(text: D2D1_COLOR_F, v: u8, alpha: f32) -> f32 {
        let top = D2D1_COLOR_F {
            a: alpha,
            ..halo_color(text)
        };
        let bottom = hex(u32::from_be_bytes([0, v, v, v]), 1.0);
        contrast(text, over(top, bottom))
    }

    #[test]
    fn 全黑和全白的圖片不需要光暈() {
        for (v, text) in [(0, STAGE_TEXT_LIGHT), (255, STAGE_TEXT_DARK)] {
            let pixels = solid(v);
            assert_eq!(halo_alpha(text, pixels.iter().copied(), 4.5, 1.0), 0.0);
            let chosen = stage_text(&[(&pixels, 4.5, 1.0), (&pixels, 3.0, 1.0)], 0.5);
            assert_eq!(chosen.r, text.r, "{v}");
        }
    }

    #[test]
    fn 中間調的光暈是合格的最小值() {
        for text in [STAGE_TEXT_DARK, STAGE_TEXT_LIGHT] {
            let pixels = solid(128);
            let a = halo_alpha(text, pixels.iter().copied(), 4.5, 1.0);
            assert!(composite(text, 128, a) >= 4.5, "{a}");
            if a > 0.0 {
                assert!(composite(text, 128, a - 0.01) < 4.5, "{a}");
            }
        }
    }

    #[test]
    fn 黑白格子超過上限() {
        let pixels = checker();
        for text in [STAGE_TEXT_DARK, STAGE_TEXT_LIGHT] {
            let a = halo_alpha(text, pixels.iter().copied(), 4.5, 1.0);
            assert!(a > HALO_MAX, "{a}");
        }
    }

    #[test]
    fn 只有少數像素不合格時不畫光暈() {
        let mut pixels = solid(255);
        pixels[3] = [0; 3];
        pixels[60] = [0; 3];
        assert_eq!(
            halo_alpha(STAGE_TEXT_DARK, pixels.iter().copied(), 4.5, 1.0),
            0.0
        );
        pixels[70] = [0; 3];
        assert!(halo_alpha(STAGE_TEXT_DARK, pixels.iter().copied(), 4.5, 1.0) > HALO_MAX);
    }

    /// 兩種文字顏色各自需要的光暈，以及最後選到的顏色。
    fn choose(pixels: &[[u8; 3]]) -> (f32, f32, D2D1_COLOR_F) {
        let need = |text| halo_alpha(text, pixels.iter().copied(), 4.5, 1.0);
        (
            need(STAGE_TEXT_DARK),
            need(STAGE_TEXT_LIGHT),
            stage_text(&[(pixels, 4.5, 1.0)], 0.5),
        )
    }

    #[test]
    fn 中間調的圖片用白色字() {
        // 分別接近夕陽圖片的暗部和藍色摺紙圖片的顏色
        for (first, second) in [
            ([150, 90, 70], [190, 120, 100]),
            ([90, 110, 140], [150, 170, 185]),
        ] {
            let pixels: Vec<[u8; 3]> = (0..100)
                .map(|n| if n % 2 == 0 { first } else { second })
                .collect();
            let (dark, light, text) = choose(&pixels);
            assert!(dark > DARK_TEXT_HALO_MAX, "{dark}");
            assert!(light <= HALO_MAX, "{light}");
            assert_eq!(text.r, STAGE_TEXT_LIGHT.r, "{dark} {light}");
        }
    }

    #[test]
    fn 淺色的圖片用深色字() {
        for v in [200, 230, 255] {
            let (dark, light, text) = choose(&solid(v));
            assert!(dark <= DARK_TEXT_HALO_MAX && dark < light, "{dark} {light}");
            assert_eq!(text.r, STAGE_TEXT_DARK.r, "{v}");
        }
        assert_eq!(choose(&solid(0)).2.r, STAGE_TEXT_LIGHT.r);
    }

    #[test]
    fn 兩種顏色都超過上限時用需要的值較小的() {
        // 黑白格子對兩種顏色需要的值都超過上限，而且兩個值不相同
        let (dark, light, text) = choose(&checker());
        assert!(dark > HALO_MAX && light > HALO_MAX, "{dark} {light}");
        assert_ne!(dark, light);
        let smaller = if dark < light {
            STAGE_TEXT_DARK
        } else {
            STAGE_TEXT_LIGHT
        };
        assert_eq!(text.r, smaller.r, "{dark} {light}");
    }

    #[test]
    fn 需要的光暈相同時依照平均亮度選擇() {
        let none: &[[u8; 3]] = &[];
        assert_eq!(stage_text(&[(none, 4.5, 1.0)], 0.17).r, STAGE_TEXT_LIGHT.r);
        assert_eq!(stage_text(&[(none, 4.5, 1.0)], 0.18).r, STAGE_TEXT_DARK.r);
    }
}
