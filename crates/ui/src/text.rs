//! 文字：字型格式、量字寬。

use windows::Win32::Graphics::DirectWrite::*;
use windows::core::{HSTRING, Result};

use crate::geom::wide;

pub fn has_family(dw: &IDWriteFactory, name: &str) -> bool {
    // SAFETY: 一般 COM 呼叫，輸出參數是本函式擁有的
    unsafe {
        let mut coll = None;
        if dw.GetSystemFontCollection(&mut coll, false).is_err() {
            return false;
        }
        let Some(coll) = coll else { return false };
        let (mut idx, mut exists) = (0u32, windows::core::BOOL(0));
        coll.FindFamilyName(&HSTRING::from(name), &mut idx, &mut exists)
            .is_ok()
            && exists.as_bool()
    }
}

#[derive(Clone, Copy)]
pub enum Align {
    Center,
    Leading,
}

/// 字型家族和語言標記。同一個漢字在不同語言的字形不同，由語言標記決定。
#[derive(Clone, Copy)]
pub struct Face<'a> {
    pub family: &'a str,
    pub locale: &'a str,
}

pub fn format(
    dw: &IDWriteFactory,
    face: Face,
    size: f32,
    weight: DWRITE_FONT_WEIGHT,
    align: Align,
    wrap: bool,
    line: Option<(f32, f32)>,
) -> Result<IDWriteTextFormat> {
    // SAFETY: 一般 COM 呼叫
    unsafe {
        let f = dw.CreateTextFormat(
            &HSTRING::from(face.family),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            &HSTRING::from(face.locale),
        )?;
        f.SetTextAlignment(match align {
            Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
            Align::Leading => DWRITE_TEXT_ALIGNMENT_LEADING,
        })?;
        f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
        if !wrap {
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let trim = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                delimiter: 0,
                delimiterCount: 0,
            };
            let sign = dw.CreateEllipsisTrimmingSign(&f)?;
            f.SetTrimming(&trim, &sign)?;
        }
        if let Some((spacing, baseline)) = line {
            f.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, spacing, baseline)?;
        }
        Ok(f)
    }
}

/// 量一段字排好後的寬高。
pub fn measure(dw: &IDWriteFactory, s: &str, f: &IDWriteTextFormat, max_w: f32) -> (f32, f32) {
    // SAFETY: 一般 COM 呼叫，輸出參數是本函式擁有的
    unsafe {
        let Ok(layout) = dw.CreateTextLayout(&wide(s), f, max_w, 10_000.0) else {
            return (0.0, 0.0);
        };
        let mut m = DWRITE_TEXT_METRICS::default();
        if layout.GetMetrics(&mut m).is_err() {
            return (0.0, 0.0);
        }
        (m.widthIncludingTrailingWhitespace, m.height)
    }
}
