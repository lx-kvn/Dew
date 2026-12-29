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
    neutral: hex(0x8e8e93, 1.0),
    hover: hex(0xffffff, 0.08),
    btn2: hex(0x3a3a3c, 1.0),
    btn2_hover: hex(0x48484a, 1.0),
    box_bg: hex(0x2c2c2e, 1.0),
    box_border: hex(0x3a3a3c, 1.0),
};

// ---------- 有背景圖時（ADR-0023） ----------

/// 圖片的平均相對亮度低於這個值時使用深色主題。
pub const PHOTO_DARK_BELOW: f32 = 0.18;

/// 文字後方的半透明底色。
pub const PLATE_LIGHT: D2D1_COLOR_F = hex(0xffffff, 0.78);
pub const PLATE_DARK: D2D1_COLOR_F = hex(0x141418, 0.78);

/// 安裝路徑的底色比其他底色淡，不透明度依照路徑後方的圖片決定（任務單 190）。
pub const PATH_PLATE_MIN: f32 = 0.45;
/// 深色主題在純白的圖片上需要 0.73 才達到 4.5:1，淺色主題在純黑上 0.72 就足夠。
pub const PATH_PLATE_MAX: f32 = 0.73;

/// 安裝路徑底色的不透明度：讓 `text` 對 `pixels`（RGB）的每一個像素都達到 4.5:1 的
/// 最小值，以 0.01 為一格。`plate` 只取顏色。到 [`PATH_PLATE_MAX`] 仍然達不到時
/// 傳回上限。
pub fn path_plate_alpha(
    text: D2D1_COLOR_F,
    plate: D2D1_COLOR_F,
    pixels: impl Iterator<Item = [u8; 3]> + Clone,
) -> f32 {
    let steps = (PATH_PLATE_MIN * 100.0).round() as u32..=(PATH_PLATE_MAX * 100.0).round() as u32;
    let passes = |a: f32| {
        let top = D2D1_COLOR_F { a, ..plate };
        pixels.clone().all(|[r, g, b]| {
            let bottom = D2D1_COLOR_F {
                r: f32::from(r) / 255.0,
                g: f32::from(g) / 255.0,
                b: f32::from(b) / 255.0,
                a: 1.0,
            };
            contrast(text, over(top, bottom)) >= 4.5
        })
    };
    steps
        .map(|s| s as f32 / 100.0)
        .find(|&a| passes(a))
        .unwrap_or(PATH_PLATE_MAX)
}

/// 有背景圖時的淺色主題。文字和圖示的顏色在「純黑的圖片加上 [`PLATE_LIGHT`]」上
/// 仍然看得清楚。
pub const PHOTO_LIGHT: Theme = Theme {
    sub: hex(0x48484d, 1.0),
    tertiary: hex(0x636368, 1.0),
    accent_text: hex(0x004c99, 1.0),
    success_text: hex(0x125423, 1.0),
    warning_text: hex(0x6e4500, 1.0),
    danger_text: hex(0xa30010, 1.0),
    progress: hex(0x0060c0, 1.0),
    track: hex(0x000000, 0.14),
    ..LIGHT
};

/// 有背景圖時的深色主題。文字和圖示的顏色在「純白的圖片加上 [`PLATE_DARK`]」上
/// 仍然看得清楚。
pub const PHOTO_DARK: Theme = Theme {
    sub: hex(0xc7c7cc, 1.0),
    tertiary: hex(0xaeaeb2, 1.0),
    accent_text: hex(0x9ccdff, 1.0),
    success_text: hex(0x7ee89a, 1.0),
    warning_text: hex(0xffb340, 1.0),
    danger_text: hex(0xffb0ab, 1.0),
    progress: hex(0x5cb0ff, 1.0),
    track: hex(0xffffff, 0.20),
    ..DARK
};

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

    #[test]
    fn 路徑底色的不透明度在範圍內而且看得清楚() {
        let (white, black, gray) = ([255u8; 3], [0u8; 3], [128u8; 3]);
        for (name, text, plate, extreme, easy) in [
            ("淺色", PHOTO_LIGHT.sub, PLATE_LIGHT, black, white),
            ("深色", PHOTO_DARK.sub, PLATE_DARK, white, black),
        ] {
            let mut mostly_easy = vec![easy; 100];
            mostly_easy[57] = extreme;
            for pixels in [
                vec![white],
                vec![black],
                vec![gray],
                vec![black, gray, white],
                mostly_easy,
            ] {
                let a = path_plate_alpha(text, plate, pixels.iter().copied());
                assert!((PATH_PLATE_MIN..=PATH_PLATE_MAX).contains(&a), "{name} {a}");
                for p in &pixels {
                    let bottom = rgba(u32::from_be_bytes([0, p[0], p[1], p[2]]), 1.0);
                    let top = D2D1_COLOR_F { a, ..plate };
                    let value = contrast(text, over(top, bottom));
                    assert!(value >= 4.5, "{name} {p:?} 在 {a} 是 {value}");
                }
            }
            // 容易看清楚的背景用下限，一個極端的像素就會提高
            let low = path_plate_alpha(text, plate, [easy].into_iter());
            let high = path_plate_alpha(text, plate, [easy, extreme].into_iter());
            assert_eq!(low, PATH_PLATE_MIN, "{name}");
            assert!(high > 0.68, "{name} {high}");
        }
    }

    #[test]
    fn 有背景圖時_最差背景上的對比() {
        let black = hex(0x000000, 1.0);
        let white = hex(0xffffff, 1.0);
        for (name, t, plate, worst) in [
            ("淺色", PHOTO_LIGHT, PLATE_LIGHT, black),
            ("深色", PHOTO_DARK, PLATE_DARK, white),
        ] {
            let bg = over(plate, worst);
            for (field, c) in [
                ("text", t.text),
                ("sub", t.sub),
                ("accent_text", t.accent_text),
                ("success_text", t.success_text),
                ("warning_text", t.warning_text),
                ("danger_text", t.danger_text),
            ] {
                let value = contrast(c, bg);
                assert!(value >= 4.5, "{name} 的 {field} 是 {value}");
            }
            // 箭頭、關閉按鈕和進度條的填色
            for (field, c) in [("tertiary", t.tertiary), ("progress", t.progress)] {
                let value = contrast(c, bg);
                assert!(value >= 3.0, "{name} 的 {field} 是 {value}");
            }
            // 清單框是不透明的，文字對它的對比也要足夠
            for (field, c) in [("text", t.text), ("sub", t.sub)] {
                let value = contrast(c, t.box_bg);
                assert!(value >= 4.5, "{name} 的 {field} 對 box_bg 是 {value}");
            }
        }
    }
}
