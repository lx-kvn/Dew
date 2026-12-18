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

pub const LIGHT: Theme = Theme {
    bg: hex(0xf5f5f7, 1.0),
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
    warning_text: hex(0xb25000, 1.0),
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

    /// WCAG 2.1 的相對亮度。
    fn luminance(c: D2D1_COLOR_F) -> f32 {
        let channel = |x: f32| {
            if x <= 0.04045 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(c.r) + 0.7152 * channel(c.g) + 0.0722 * channel(c.b)
    }

    /// WCAG 2.1 的對比值，結果介於 1 和 21 之間。
    fn contrast(a: D2D1_COLOR_F, b: D2D1_COLOR_F) -> f32 {
        let (la, lb) = (luminance(a), luminance(b));
        let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
        (hi + 0.05) / (lo + 0.05)
    }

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
}
