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
    pub bg: D2D1_COLOR_F,
    pub text: D2D1_COLOR_F,
    pub sub: D2D1_COLOR_F,
    pub accent: D2D1_COLOR_F,
    pub accent_hover: D2D1_COLOR_F,
    pub track: D2D1_COLOR_F,
    pub green: D2D1_COLOR_F,
    pub red: D2D1_COLOR_F,
    pub orange: D2D1_COLOR_F,
    pub hover: D2D1_COLOR_F,
    pub btn2: D2D1_COLOR_F,
    pub btn2_hover: D2D1_COLOR_F,
    pub box_bg: D2D1_COLOR_F,
    pub box_border: D2D1_COLOR_F,
    pub arrow: D2D1_COLOR_F,
    pub close: D2D1_COLOR_F,
}

pub const LIGHT: Theme = Theme {
    bg: hex(0xf5f5f7, 1.0),
    text: hex(0x1d1d1f, 1.0),
    sub: hex(0x86868b, 1.0),
    accent: hex(0x0071e3, 1.0),
    accent_hover: hex(0x0077ed, 1.0),
    track: hex(0xe5e5ea, 1.0),
    green: hex(0x34c759, 1.0),
    red: hex(0xff3b30, 1.0),
    orange: hex(0xff9500, 1.0),
    hover: hex(0x000000, 0.06),
    btn2: hex(0xe5e5ea, 1.0),
    btn2_hover: hex(0xd8d8dd, 1.0),
    box_bg: hex(0xffffff, 1.0),
    box_border: hex(0xe5e5ea, 1.0),
    arrow: hex(0xa1a1a6, 1.0),
    close: hex(0x8e8e93, 1.0),
};

pub const DARK: Theme = Theme {
    bg: hex(0x1f1f1f, 1.0),
    text: hex(0xf5f5f7, 1.0),
    sub: hex(0x98989d, 1.0),
    accent: hex(0x0a84ff, 1.0),
    accent_hover: hex(0x409cff, 1.0),
    track: hex(0x3a3a3c, 1.0),
    green: hex(0x30d158, 1.0),
    red: hex(0xff453a, 1.0),
    orange: hex(0xff9f0a, 1.0),
    hover: hex(0xffffff, 0.08),
    btn2: hex(0x3a3a3c, 1.0),
    btn2_hover: hex(0x48484a, 1.0),
    box_bg: hex(0x2c2c2e, 1.0),
    box_border: hex(0x3a3a3c, 1.0),
    arrow: hex(0x6e6e73, 1.0),
    close: hex(0x98989d, 1.0),
};

pub const fn hex(hex: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((hex >> 16) & 0xff) as f32 / 255.0,
        g: ((hex >> 8) & 0xff) as f32 / 255.0,
        b: (hex & 0xff) as f32 / 255.0,
        a,
    }
}
