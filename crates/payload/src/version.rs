//! 版本號比較（ADR-0013 第 8 點）。安裝檔判斷升級、降版，打包核心檢查版本號，都用這一份。

/// `new` 跟 `installed` 比較的結果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VersionOrder {
    /// `new` 比較新。
    Newer,
    /// 一樣。
    Same,
    /// `new` 比較舊。
    Older,
    /// 比不出來。
    Unknown,
}

/// `new` 跟 `installed` 比：`new` 比較新就是 `Newer`。
pub fn compare(new: &str, installed: &str) -> VersionOrder {
    let new = new.trim();
    let installed = installed.trim();
    if new == installed {
        return VersionOrder::Same;
    }

    let Some((new_body, new_suffix)) = split_version(new) else {
        return VersionOrder::Unknown;
    };
    let Some((installed_body, installed_suffix)) = split_version(installed) else {
        return VersionOrder::Unknown;
    };

    let new_segments = match parse_body(new_body) {
        Some(segments) => segments,
        None => return VersionOrder::Unknown,
    };
    let installed_segments = match parse_body(installed_body) {
        Some(segments) => segments,
        None => return VersionOrder::Unknown,
    };

    let len = new_segments.len().max(installed_segments.len());
    for i in 0..len {
        let a = new_segments.get(i).copied().unwrap_or(0);
        let b = installed_segments.get(i).copied().unwrap_or(0);
        if a > b {
            return VersionOrder::Newer;
        }
        if a < b {
            return VersionOrder::Older;
        }
    }

    match (new_suffix, installed_suffix) {
        (None, None) => VersionOrder::Same,
        (Some(_), None) => VersionOrder::Older,
        (None, Some(_)) => VersionOrder::Newer,
        (Some(a), Some(b)) => {
            if a == b {
                VersionOrder::Same
            } else {
                VersionOrder::Unknown
            }
        }
    }
}

/// 這個版本號能不能拿來比新舊，也就是 [`compare`] 會不會因為它的格式回傳 `Unknown`。
/// 頭尾的空白不算。
pub fn is_comparable(version: &str) -> bool {
    let v = version.trim();
    split_version(v).is_some_and(|(body, _)| parse_body(body).is_some())
}

/// 用第一個 `-` 切成主體和後綴。
fn split_version(text: &str) -> Option<(&str, Option<&str>)> {
    match text.split_once('-') {
        Some((body, suffix)) => {
            if body.is_empty() {
                None
            } else {
                Some((body, Some(suffix)))
            }
        }
        None => {
            if text.is_empty() {
                None
            } else {
                Some((text, None))
            }
        }
    }
}

fn parse_body(body: &str) -> Option<Vec<u64>> {
    let parts: Vec<&str> = body.split('.').collect();
    if parts.is_empty() || parts.len() > 8 {
        return None;
    }
    let mut segments = Vec::with_capacity(parts.len());
    for part in parts {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        segments.push(part.parse::<u64>().ok()?);
    }
    Some(segments)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeric_segments() {
        assert_eq!(compare("1.10", "1.9"), VersionOrder::Newer);
        assert_eq!(compare("1.9", "1.10"), VersionOrder::Older);
        assert_eq!(compare("2.0", "10.0"), VersionOrder::Older);
        assert_eq!(compare("10.0", "2.0"), VersionOrder::Newer);
    }

    #[test]
    fn different_segment_counts() {
        assert_eq!(compare("1.2", "1.2.0"), VersionOrder::Same);
        assert_eq!(compare("1.2.0", "1.2"), VersionOrder::Same);
        assert_eq!(compare("1.2.1", "1.2"), VersionOrder::Newer);
    }

    #[test]
    fn leading_zeros() {
        assert_eq!(compare("01.2", "1.2"), VersionOrder::Same);
        assert_eq!(compare("1.002", "1.2"), VersionOrder::Same);
    }

    #[test]
    fn suffix_older_than_no_suffix() {
        assert_eq!(compare("1.2.0-beta", "1.2.0"), VersionOrder::Older);
        assert_eq!(compare("1.2.0", "1.2.0-beta"), VersionOrder::Newer);
        assert_eq!(compare("1.2.0-beta", "1.2"), VersionOrder::Older);
    }

    #[test]
    fn suffix_comparison() {
        assert_eq!(compare("1.2.0-beta", "1.2.0-rc"), VersionOrder::Unknown);
        assert_eq!(compare("1.2.0-beta", "1.2.0-beta"), VersionOrder::Same);
    }

    #[test]
    fn body_decides_over_suffix() {
        assert_eq!(compare("1.3-beta", "1.2"), VersionOrder::Newer);
        assert_eq!(compare("1.2-beta", "1.3"), VersionOrder::Older);
    }

    #[test]
    fn invalid_bodies() {
        assert_eq!(compare("", "1.0"), VersionOrder::Unknown);
        assert_eq!(compare("abc", "1.0"), VersionOrder::Unknown);
        assert_eq!(compare("1..2", "1.0"), VersionOrder::Unknown);
        assert_eq!(compare("1.2.", "1.0"), VersionOrder::Unknown);
        assert_eq!(compare("v1.2", "1.0"), VersionOrder::Unknown);
        assert_eq!(
            compare("18446744073709551616", "1.0"),
            VersionOrder::Unknown
        );
        assert_eq!(compare("1.2.3.4.5.6.7.8.9", "1.0"), VersionOrder::Unknown);
        assert_eq!(compare("1.2", "abc"), VersionOrder::Unknown);
    }

    #[test]
    fn trimmed_whitespace() {
        assert_eq!(compare("  1.10  ", "\t1.9\n"), VersionOrder::Newer);
        assert_eq!(compare(" 1.2 ", "1.2.0"), VersionOrder::Same);
    }

    #[test]
    fn identical_unreadable_is_same() {
        assert_eq!(compare("nightly", "nightly"), VersionOrder::Same);
        assert_eq!(compare("nightly ", " nightly"), VersionOrder::Same);
        assert_eq!(compare("", ""), VersionOrder::Same);
    }

    #[test]
    fn 能比較的版本號() {
        for v in ["1", "1.2.3", " 1.2 ", "1.2.0-beta", "1.2.3.4.5.6.7.8"] {
            assert!(is_comparable(v), "{v:?}");
        }
    }

    #[test]
    fn 不能比較的版本號() {
        for v in [
            "",
            "v1.2",
            "2024 Spring",
            "1..2",
            "-beta",
            "1.2.3.4.5.6.7.8.9",
            "1.x",
        ] {
            assert!(!is_comparable(v), "{v:?}");
        }
    }

    #[test]
    fn 能比較就不會因為格式得到_unknown() {
        for v in ["1", "1.2.3", " 1.2 ", "1.2.0-beta", "1.2.3.4.5.6.7.8"] {
            assert_ne!(compare(v, "1.0"), VersionOrder::Unknown, "{v:?}");
        }
    }
}
