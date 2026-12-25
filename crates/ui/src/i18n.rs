//! 語言、翻譯表和依語言選字型用的語言標記。

use windows::Win32::Globalization::{GetUserDefaultLocaleName, GetUserDefaultUILanguage};

/// 支援的語言。順序和 [`Text`] 的四個欄位相同。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    ZhTw,
    ZhCn,
    En,
    Ja,
}

impl Lang {
    /// 四種語言，順序和 [`Text`] 的欄位相同。
    pub const ALL: [Lang; 4] = [Lang::ZhTw, Lang::ZhCn, Lang::En, Lang::Ja];

    /// DirectWrite 的語言標記。
    pub fn locale(self) -> &'static str {
        match self {
            Lang::ZhTw => "zh-tw",
            Lang::ZhCn => "zh-cn",
            Lang::En => "en-us",
            Lang::Ja => "ja-jp",
        }
    }

    /// 錯誤訊息和測試用的語言標籤。
    fn tag(self) -> &'static str {
        match self {
            Lang::ZhTw => "tw",
            Lang::ZhCn => "cn",
            Lang::En => "en",
            Lang::Ja => "ja",
        }
    }

    fn index(self) -> usize {
        match self {
            Lang::ZhTw => 0,
            Lang::ZhCn => 1,
            Lang::En => 2,
            Lang::Ja => 3,
        }
    }

    /// Windows 的語言代碼（LANGID）對應的語言。
    pub fn from_langid(id: u16) -> Lang {
        let primary = id & 0x3ff;
        if matches!(id, 0x0404 | 0x0c04 | 0x1404 | 0x7c04) {
            Lang::ZhTw
        } else if primary == 0x04 {
            Lang::ZhCn
        } else if primary == 0x11 {
            Lang::Ja
        } else {
            Lang::En
        }
    }

    /// Windows 的顯示語言。
    pub fn system() -> Lang {
        // SAFETY: 只讀取目前使用者的顯示語言，不需要釋放任何資源。
        let id = unsafe { GetUserDefaultUILanguage() };
        Self::from_langid(id)
    }
}

/// 選漢字字形用的語言標記。
///
/// 中文和日文介面使用介面的語言。英文介面可能出現中文或日文的程式名稱和路徑，
/// 這些漢字的字形依 Windows 的地區格式決定。
pub fn font_locale(lang: Lang) -> &'static str {
    match lang {
        Lang::En => {
            // LOCALE_NAME_MAX_LENGTH
            let mut buf = [0u16; 85];
            // SAFETY: 緩衝區由本函式擁有，API 依切片長度寫入。
            let len = unsafe { GetUserDefaultLocaleName(&mut buf) };
            // 回傳值包含結尾的 0；讀取失敗時是 0
            let len = usize::try_from(len).unwrap_or(0).saturating_sub(1);
            han_locale(&String::from_utf16_lossy(&buf[..len]))
        }
        Lang::ZhTw | Lang::ZhCn | Lang::Ja => lang.locale(),
    }
}

/// 地區格式名稱對應的漢字語言標記。比對時不分大小寫。
fn han_locale(name: &str) -> &'static str {
    let name = name.to_ascii_lowercase();
    let is_language = |lang: &str| {
        name.strip_prefix(lang)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('-'))
    };
    let traditional = ["zh-tw", "zh-hk", "zh-mo", "zh-hant"];
    if traditional.iter().any(|p| name.starts_with(p)) {
        "zh-tw"
    } else if is_language("zh") {
        "zh-cn"
    } else if is_language("ja") {
        "ja-jp"
    } else {
        "en-us"
    }
}

/// 一句文字的四種語言。
#[derive(Clone, Copy, Debug)]
pub struct Text([&'static str; 4]);

impl Text {
    /// 以繁體中文、簡體中文、英文、日文的順序建立一句文字。
    pub const fn new(all: [&'static str; 4]) -> Self {
        Self(all)
    }

    /// 取出這個語言的字。
    pub fn get(self, lang: Lang) -> &'static str {
        self.0[lang.index()]
    }

    /// 取出這個語言的字，並把 `{名稱}` 換成 `args` 中同名的值。
    pub fn fill(self, lang: Lang, args: &[(&str, &str)]) -> String {
        fill(self.get(lang), args)
    }
}

/// 從頭到尾只掃描範本一次，代入的值不再掃描。
fn fill(template: &str, args: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            out.push_str(&rest[open..]);
            return out;
        };
        let name = &after[..close];
        match args.iter().find(|(key, _)| *key == name) {
            Some((_, value)) => out.push_str(value),
            None => {
                out.push('{');
                out.push_str(name);
                out.push('}');
            }
        }
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    out
}

/// 取出範本中的占位符名稱；大括號沒有配對時回傳錯誤說明。
fn placeholders(s: &str) -> Result<Vec<&str>, &'static str> {
    let bytes = s.as_bytes();
    let mut names = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => {
                let start = i + 1;
                let mut j = start;
                while j < bytes.len() && bytes[j] != b'}' {
                    if bytes[j] == b'{' {
                        return Err("左大括號沒有配對");
                    }
                    j += 1;
                }
                if j >= bytes.len() {
                    return Err("左大括號沒有配對");
                }
                names.push(&s[start..j]);
                i = j + 1;
            }
            b'}' => return Err("右大括號沒有配對"),
            _ => i += 1,
        }
    }
    Ok(names)
}

/// 檢查翻譯表，回傳每一個問題的說明。沒有問題時是空的。
pub fn problems(all: &[(&str, Text)]) -> Vec<String> {
    let mut out = Vec::new();
    for (name, text) in all {
        let mut shapes: Vec<Option<Vec<&str>>> = Vec::with_capacity(Lang::ALL.len());
        for lang in Lang::ALL {
            let tag = lang.tag();
            let s = text.get(lang);
            if s.is_empty() {
                out.push(format!("{name}（{tag}）：文字是空的"));
            }
            if s.trim() != s {
                out.push(format!("{name}（{tag}）：開頭或結尾有空白"));
            }
            match placeholders(s) {
                Ok(names) => shapes.push(Some(names)),
                Err(msg) => {
                    out.push(format!("{name}（{tag}）：{msg}"));
                    shapes.push(None);
                }
            }
        }
        let Some(tw) = &shapes[0] else {
            continue;
        };
        let mut tw_sorted = tw.clone();
        tw_sorted.sort_unstable();
        for (i, lang) in Lang::ALL.iter().enumerate().skip(1) {
            let Some(other) = &shapes[i] else {
                continue;
            };
            let mut sorted = other.clone();
            sorted.sort_unstable();
            if sorted != tw_sorted {
                out.push(format!(
                    "{name}（{}）：占位符的種類或次數和繁體中文不同",
                    lang.tag()
                ));
            }
        }
    }
    out
}

/// 一句文字的四種語言排在一起，少寫一種語言就無法編譯。
///
/// 每一項展開成同名的常數，另外在測試時展開 `ALL`。
#[macro_export]
macro_rules! texts {
    (
        $(
            $(#[$meta:meta])*
            $name:ident {
                tw: $tw:expr,
                cn: $cn:expr,
                en: $en:expr,
                ja: $ja:expr $(,)?
            } $(,)?
        )*
    ) => {
        $(
            $(#[$meta])*
            pub const $name: $crate::i18n::Text =
                $crate::i18n::Text::new([$tw, $cn, $en, $ja]);
        )*

        #[cfg(test)]
        pub const ALL: &[(&str, $crate::i18n::Text)] = &[
            $(
                (stringify!($name), $name),
            )*
        ];
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    crate::texts! {
        /// 測試用的項目。
        SAMPLE { tw: "繁體", cn: "简体", en: "English", ja: "日本語" }
    }

    #[test]
    fn 語言代碼_中文分成繁簡() {
        for id in [0x0404, 0x0c04, 0x1404, 0x7c04] {
            assert_eq!(Lang::from_langid(id), Lang::ZhTw);
        }
        for id in [0x0804, 0x1004, 0x0004] {
            assert_eq!(Lang::from_langid(id), Lang::ZhCn);
        }
    }

    #[test]
    fn 語言代碼_日文() {
        assert_eq!(Lang::from_langid(0x0411), Lang::Ja);
        assert_eq!(Lang::from_langid(0x0011), Lang::Ja);
    }

    #[test]
    fn 語言代碼_其他都用英文() {
        for id in [0x0409, 0x0809, 0x040c, 0x0412, 0, 0x1000] {
            assert_eq!(Lang::from_langid(id), Lang::En);
        }
    }

    #[test]
    fn 漢字字型_依地區格式() {
        for name in ["zh-TW", "zh-HK", "zh-MO", "zh-Hant-CN", "ZH-tw"] {
            assert_eq!(han_locale(name), "zh-tw", "{name}");
        }
        for name in ["zh-CN", "zh-SG", "zh-Hans-HK", "zh"] {
            assert_eq!(han_locale(name), "zh-cn", "{name}");
        }
        for name in ["ja-JP", "ja"] {
            assert_eq!(han_locale(name), "ja-jp", "{name}");
        }
        for name in ["en-US", "ko-KR", "", "zha-Latn", "jav-Latn"] {
            assert_eq!(han_locale(name), "en-us", "{name}");
        }
        assert_eq!(font_locale(Lang::ZhTw), "zh-tw");
        assert_eq!(font_locale(Lang::ZhCn), "zh-cn");
        assert_eq!(font_locale(Lang::Ja), "ja-jp");
    }

    #[test]
    fn 讀得到系統語言() {
        let _ = Lang::system();
    }

    #[test]
    fn 取出每一種語言() {
        assert_eq!(SAMPLE.get(Lang::ZhTw), "繁體");
        assert_eq!(SAMPLE.get(Lang::ZhCn), "简体");
        assert_eq!(SAMPLE.get(Lang::En), "English");
        assert_eq!(SAMPLE.get(Lang::Ja), "日本語");
        assert_eq!(
            Lang::ALL.map(Lang::locale),
            ["zh-tw", "zh-cn", "en-us", "ja-jp"]
        );
        assert_eq!(ALL.len(), 1);
        assert_eq!(ALL[0].0, "SAMPLE");
        assert_eq!(ALL[0].1.get(Lang::En), "English");
    }

    #[test]
    fn 代入_同一個占位符兩次() {
        let t = Text::new(["{n} 和 {n}", "", "", ""]);
        assert_eq!(t.fill(Lang::ZhTw, &[("n", "Haze")]), "Haze 和 Haze");
    }

    #[test]
    fn 代入_值裡的大括號原樣保留() {
        let t = Text::new(["{n} {v}", "", "", ""]);
        assert_eq!(t.fill(Lang::ZhTw, &[("n", "{v}"), ("v", "1.0")]), "{v} 1.0");
    }

    #[test]
    fn 代入_缺少的值原樣保留() {
        let t = Text::new(["{n} {v}", "", "", ""]);
        assert_eq!(t.fill(Lang::ZhTw, &[("n", "Haze")]), "Haze {v}");
    }

    #[test]
    fn 代入_沒有配對的大括號() {
        let t = Text::new(["a{b", "", "", ""]);
        assert_eq!(t.fill(Lang::ZhTw, &[]), "a{b");
    }

    #[test]
    fn 檢查_正確的表沒有問題() {
        let table = [(
            "ok",
            Text::new(["{n} 的 {v}", "{v} 的 {n}", "{n} {v}", "{v} {n}"]),
        )];
        let found = problems(&table);
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn 檢查_找得出每一種問題() {
        let table = [
            ("空白的項目", Text::new(["", "ok", "ok", "ok"])),
            ("結尾空白的項目", Text::new(["ok ", "ok", "ok", "ok"])),
            (
                "少一個占位符的項目",
                Text::new(["{n} {v}", "{n}", "{n} {v}", "{n} {v}"]),
            ),
            (
                "多一個占位符的項目",
                Text::new(["{n}", "{n} {v}", "{n}", "{n}"]),
            ),
            ("大括號沒配對的項目", Text::new(["{n", "{n}", "{n}", "{n}"])),
        ];
        let found = problems(&table);
        for (name, _) in table {
            assert!(
                found.iter().any(|p| p.contains(name)),
                "缺少 {name} 的問題：{found:?}"
            );
        }
    }
}
