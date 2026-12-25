//! 文字：字型格式、量字寬。

use windows::Win32::Graphics::DirectWrite::*;
use windows::core::{HSTRING, Interface, PCWSTR, Result};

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

/// 日文文字優先使用的字型。Yu Gothic UI 的假名較窄，小字的濁點會與筆畫連在一起。
const JA_FAMILY: &str = "BIZ UDPGothic";

/// 日文用的遞補規則。電腦上沒有 `JA_FAMILY` 時是 `None`，由系統決定字型。
fn ja_fallback(dw: &IDWriteFactory) -> Result<Option<IDWriteFontFallback>> {
    if !has_family(dw, JA_FAMILY) {
        return Ok(None);
    }
    // 只列日文標點、假名、漢字和全形字元。英文字母和數字不在範圍內，維持原本的字型。
    let ranges = [
        (0x3000, 0x30FF),
        (0x31F0, 0x31FF),
        (0x3400, 0x4DBF),
        (0x4E00, 0x9FFF),
        (0xF900, 0xFAFF),
        (0xFF00, 0xFFEF),
    ]
    .map(|(first, last)| DWRITE_UNICODE_RANGE { first, last });
    let family = HSTRING::from(JA_FAMILY);
    // SAFETY: 一般 COM 呼叫。`family` 活到本函式結束，指向它的指標在呼叫期間有效
    unsafe {
        let factory: IDWriteFactory2 = dw.cast()?;
        let builder = factory.CreateFontFallbackBuilder()?;
        builder.AddMapping(
            &ranges,
            &[family.as_ptr()],
            None::<&IDWriteFontCollection>,
            PCWSTR::null(),
            PCWSTR::null(),
            1.0,
        )?;
        builder.AddMappings(&factory.GetSystemFontFallback()?)?;
        Ok(Some(builder.CreateFontFallback()?))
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
        if face.locale == "ja-jp"
            && let Some(fallback) = ja_fallback(dw)?
        {
            f.cast::<IDWriteTextFormat1>()?.SetFontFallback(&fallback)?;
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: f32 = 13.0;

    fn factory() -> IDWriteFactory {
        // SAFETY: 一般 COM 呼叫
        unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }.unwrap()
    }

    fn family(dw: &IDWriteFactory) -> &'static str {
        if has_family(dw, "Segoe UI Variable Text") {
            "Segoe UI Variable Text"
        } else {
            "Segoe UI"
        }
    }

    /// 用 `format()` 建立的格式量寬度。
    fn width(dw: &IDWriteFactory, locale: &str, s: &str) -> f32 {
        let face = Face {
            family: family(dw),
            locale,
        };
        let weight = DWRITE_FONT_WEIGHT_NORMAL;
        let f = format(dw, face, SIZE, weight, Align::Leading, true, None).unwrap();
        measure(dw, s, &f, 10_000.0).0
    }

    /// 用沒有遞補規則的格式量寬度。
    fn plain_width(dw: &IDWriteFactory, locale: &str, s: &str) -> f32 {
        // SAFETY: 一般 COM 呼叫
        let f = unsafe {
            dw.CreateTextFormat(
                &HSTRING::from(family(dw)),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                SIZE,
                &HSTRING::from(locale),
            )
        }
        .unwrap();
        measure(dw, s, &f, 10_000.0).0
    }

    /// 這台電腦沒有 `JA_FAMILY` 時說明原因並回傳 `true`。CI 的電腦不一定有這個字型。
    fn skip_without_ja_family(dw: &IDWriteFactory) -> bool {
        let missing = !has_family(dw, JA_FAMILY);
        if missing {
            eprintln!("這台電腦沒有 {JA_FAMILY}，不執行這個測試");
        }
        missing
    }

    #[test]
    fn 日文的假名比系統遞補的寬() {
        let dw = factory();
        if skip_without_ja_family(&dw) {
            return;
        }
        let (ja, plain) = (
            width(&dw, "ja-jp", "ごみ箱"),
            plain_width(&dw, "ja-jp", "ごみ箱"),
        );
        assert!(ja > plain, "{ja} 沒有大於 {plain}");
    }

    #[test]
    fn 日文介面的英文字母不變() {
        let dw = factory();
        if skip_without_ja_family(&dw) {
            return;
        }
        let (ja, plain) = (
            width(&dw, "ja-jp", "Haze 0.2.0"),
            plain_width(&dw, "ja-jp", "Haze 0.2.0"),
        );
        assert!((ja - plain).abs() < 0.01, "{ja} 和 {plain} 不同");
    }

    #[test]
    fn 日文字型沒有的漢字仍然有寬度() {
        let dw = factory();
        assert!(width(&dw, "ja-jp", "们") > 0.0);
    }

    #[test]
    fn 中文不使用日文的遞補規則() {
        let dw = factory();
        for locale in ["zh-tw", "zh-cn"] {
            let (made, plain) = (width(&dw, locale, "確認"), plain_width(&dw, locale, "確認"));
            assert_eq!(made, plain, "{locale}");
        }
    }
}
