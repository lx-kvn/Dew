//! 把打包、設定檔和可讀 ID 的錯誤轉成指定語言的訊息（任務單 126）。

use std::io;
use std::path::Path;

use ui::i18n::Lang;
use ui::product::PRODUCT_NAME;

use crate::{BuildError, ConfigError, ID_MAX_LEN, ID_MIN_LEN, IdError, texts};

/// 給畫面看的製作錯誤。命令列的文字見 `BuildError` 的 `Display`，這裡不影響它。
pub fn build_message(e: &BuildError, lang: Lang) -> String {
    use BuildError as E;
    let plain = |text: ui::i18n::Text| text.get(lang).to_string();
    let with_path = |text: ui::i18n::Text, p: &str| text.fill(lang, &[("p", p)]);
    match e {
        E::OutputInsideSource { source, .. } => {
            with_path(texts::ERR_OUT_IN_SOURCE, last_part(source))
        }
        E::ReadSource { path, source } => {
            // 路徑是空字串代表讀不到的是來源資料夾本身，沒有名稱可以顯示
            let what = if path.is_empty() {
                plain(texts::ERR_READ_ROOT)
            } else {
                with_path(texts::ERR_READ_SOURCE, path)
            };
            with_reason(what, source, lang)
        }
        E::Link { path } => with_path(texts::ERR_LINK, path),
        E::PathExeNotFound { path } => with_path(texts::ERR_PATH_EXE, path),
        E::ReadIcon { path, source } => with_reason(
            with_path(texts::ERR_READ_ICON, last_part(path)),
            source,
            lang,
        ),
        E::ExtractIcon(_) => plain(texts::ERR_EXTRACT_ICON),
        E::RoundIcon(_) => plain(texts::ERR_BAD_PNG),
        E::ReadPicture { path, source } => with_reason(
            with_path(texts::ERR_READ_PICTURE, last_part(path)),
            source,
            lang,
        ),
        E::BadPicture { path, arrow, .. } => {
            let text = if *arrow {
                texts::ERR_BAD_ARROW
            } else {
                texts::ERR_BAD_PICTURE
            };
            with_path(text, last_part(path))
        }
        E::StampResources(_) => plain(texts::ERR_STAMP),
        E::ReadStub { .. } => with_path(texts::ERR_STUB, &format!("{PRODUCT_NAME}.exe")),
        E::TooLarge => plain(texts::ERR_TOO_LARGE),
        E::Manifest(_) => plain(texts::ERR_MANIFEST),
        E::WriteOutput { path, source } => with_reason(
            with_path(texts::ERR_WRITE_OUT, last_part(path)),
            source,
            lang,
        ),
        E::Payload(payload::PayloadError::Io(e)) => with_reason(plain(texts::ERR_PAYLOAD), e, lang),
        E::Payload(_) => plain(texts::ERR_PAYLOAD),
        E::Cancelled => plain(texts::ERR_CANCELLED),
    }
}

/// 給畫面看的設定檔錯誤。命令列的文字見 `ConfigError` 的 `Display`，這裡不影響它。
pub fn config_message(e: &ConfigError, lang: Lang) -> String {
    use ConfigError as C;
    let plain = |text: ui::i18n::Text| text.get(lang).to_string();
    let with_path = |text: ui::i18n::Text, p: &str| text.fill(lang, &[("p", last_part(p))]);
    match e {
        C::Read { path, source } => with_reason(with_path(texts::CFG_READ, path), source, lang),
        C::Write { path, source } => with_reason(with_path(texts::CFG_WRITE, path), source, lang),
        C::Parse { path, .. } => with_path(texts::CFG_PARSE, path),
        C::NewerFormat(_) => texts::CFG_NEWER.fill(lang, &[("app", PRODUCT_NAME)]),
        C::BadFormat(_) => plain(texts::CFG_FORMAT),
        C::BadId(_) => plain(texts::CFG_ID),
        C::BadFolderName(_) => plain(texts::CFG_FOLDER),
        C::BadConflictFolderName(_) => plain(texts::CFG_CONFLICT),
        // 這裡顯示完整的相對路徑，打包的人才知道是哪一個資料夾。
        C::BadPathExe(p) => texts::CFG_PATH_EXE.fill(lang, &[("p", p)]),
        C::BadFileType(_) => plain(texts::CFG_FILE_TYPE),
        C::BadPath { path, source } => with_reason(with_path(texts::CFG_PATH, path), source, lang),
        C::NeedsBackground => plain(texts::CFG_NEEDS_BACKGROUND),
    }
}

/// 可讀 ID 的錯誤在畫面上顯示的話。命令列的文字見 `IdError` 的 `Display`。
pub fn id_message(e: &IdError, lang: Lang) -> String {
    let count = |text: ui::i18n::Text, n: usize| text.fill(lang, &[("count", &n.to_string())]);
    match e {
        IdError::Empty => texts::ID_ERR_EMPTY.get(lang).to_string(),
        IdError::TooShort => count(texts::ID_ERR_SHORT, ID_MIN_LEN),
        IdError::TooLong => count(texts::ID_ERR_LONG, ID_MAX_LEN),
        IdError::BadChar(c) => texts::ID_ERR_CHAR.fill(lang, &[("c", &c.to_string())]),
        IdError::NoDot => texts::ID_ERR_NO_DOT.get(lang).to_string(),
        IdError::BadEdge => texts::ID_ERR_EDGE.get(lang).to_string(),
        IdError::DoubleDot => texts::ID_ERR_DOUBLE_DOT.get(lang).to_string(),
    }
}

/// 製作錯誤的完整路徑和系統的原始錯誤。沒有可以提供的資料時是 `None`。
///
/// 只帶有本專案繁體中文說明的錯誤，只在語言是繁體中文時提供該說明。
pub fn build_details(e: &BuildError, lang: Lang) -> Option<String> {
    use BuildError as E;
    let chinese = |text: String| (lang == Lang::ZhTw).then_some(text);
    match e {
        E::ReadSource { path, source }
        | E::ReadIcon { path, source }
        | E::ReadPicture { path, source }
        | E::ReadStub { path, source }
        | E::WriteOutput { path, source } => Some(format!("{path}: {source}")),
        E::OutputInsideSource { out, .. } => Some(out.clone()),
        E::Payload(payload::PayloadError::Io(e)) => Some(e.to_string()),
        E::Link { .. } | E::PathExeNotFound { .. } | E::TooLarge | E::Cancelled => None,
        E::BadPicture { path, detail, .. } => Some(if lang == Lang::ZhTw {
            format!("{path}: {detail}")
        } else {
            path.clone()
        }),
        E::ExtractIcon(why) | E::RoundIcon(why) | E::StampResources(why) => chinese(why.clone()),
        E::Manifest(e) | E::Payload(e) => chinese(e.to_string()),
    }
}

/// 設定檔錯誤的完整路徑和系統的原始錯誤。沒有可以提供的資料時是 `None`。
pub fn config_details(e: &ConfigError, lang: Lang) -> Option<String> {
    use ConfigError as C;
    let chinese = |text: String| (lang == Lang::ZhTw).then_some(text);
    match e {
        C::Read { path, source } | C::Write { path, source } | C::BadPath { path, source } => {
            Some(format!("{path}: {source}"))
        }
        C::Parse { path, detail } => serde_text(detail).map(|why| {
            let path = Path::new(path).display();
            format!("{path}: {why}")
        }),
        C::NewerFormat(_) | C::BadFormat(_) | C::BadPathExe(_) | C::NeedsBackground => None,
        C::BadId(e) => chinese(e.to_string()),
        C::BadFolderName(why) | C::BadConflictFolderName(why) => chinese(why.clone()),
        C::BadFileType(e) => chinese(e.to_string()),
    }
}

/// `ConfigError::Parse` 的 `detail` 是中文的位置說明，後面的全形括號裡是 `serde_json` 的原文。
/// 這裡只取原文，原文本身已經包含行號和欄號。不是這個格式時是 `None`。
fn serde_text(detail: &str) -> Option<&str> {
    detail.split_once('（')?.1.strip_suffix('）')
}

/// 系統錯誤在畫面上的原因。認得的種類回傳一句話（以句號結尾），其他回傳空字串。
pub fn io_reason(e: &io::Error, lang: Lang) -> &'static str {
    match e.raw_os_error() {
        // 檔案共用衝突、鎖定衝突
        Some(32) | Some(33) => return texts::IO_IN_USE.get(lang),
        Some(112) => return texts::IO_DISK_FULL.get(lang),
        _ => {}
    }
    match e.kind() {
        io::ErrorKind::StorageFull => texts::IO_DISK_FULL.get(lang),
        io::ErrorKind::PermissionDenied => texts::IO_DENIED.get(lang),
        io::ErrorKind::NotFound => texts::IO_NOT_FOUND.get(lang),
        _ => "",
    }
}

/// 說明和系統原因是兩句話。英文在兩句之間加一個空格，其他語言直接相接。
/// 原因是空的時候只有說明。
fn with_reason(mut message: String, source: &io::Error, lang: Lang) -> String {
    let reason = io_reason(source, lang);
    if !reason.is_empty() {
        if lang == Lang::En {
            message.push(' ');
        }
        message.push_str(reason);
    }
    message
}

/// 路徑最後一段（檔名或資料夾名）。分隔符號 `\` 和 `/` 都認。
fn last_part(path: &str) -> &str {
    path.trim_end_matches(['\\', '/'])
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 長路徑只留資料夾名() {
        let e = BuildError::OutputInsideSource {
            out: "C:\\a\\b\\haze-0.2.0\\x.exe".into(),
            source: "C:\\a\\b\\haze-0.2.0".into(),
        };
        assert_eq!(
            build_message(&e, Lang::ZhTw),
            "安裝檔不能儲存在來源資料夾「haze-0.2.0」中。請選擇其他位置。"
        );
        assert_eq!(last_part("D:/x/y/"), "y");
        assert_eq!(last_part("solo"), "solo");
    }

    /// 沒有存取權限的系統錯誤，當作測試用的代表值。
    fn denied() -> io::Error {
        io::Error::from(io::ErrorKind::PermissionDenied)
    }

    /// 每一種製作錯誤，加上它應該顯示的文字。
    fn 製作錯誤的文字() -> Vec<(BuildError, String)> {
        use BuildError as E;
        use payload::PayloadError as P;
        vec![
            (
                E::OutputInsideSource {
                    out: "C:\\a\\b\\haze-0.2.0\\x.exe".into(),
                    source: "C:\\a\\b\\haze-0.2.0".into(),
                },
                "安裝檔不能儲存在來源資料夾「haze-0.2.0」中。請選擇其他位置。".to_string(),
            ),
            (
                E::ReadSource {
                    path: "sub/a.dll".into(),
                    source: denied(),
                },
                "無法讀取來源資料夾中的「sub/a.dll」。沒有存取權限。".to_string(),
            ),
            (
                E::Link {
                    path: "sub/link".into(),
                },
                "來源資料夾中的「sub/link」是符號連結或目錄連接，無法打包。請改用實際的檔案或資料夾。"
                    .to_string(),
            ),
            (
                E::ReadIcon {
                    path: "C:\\a\\b\\icon.png".into(),
                    source: denied(),
                },
                "無法讀取圖示「icon.png」。沒有存取權限。".to_string(),
            ),
            (
                E::ExtractIcon("沒有圖示".into()),
                "無法從主程式取得圖示。".to_string(),
            ),
            (
                E::RoundIcon("壞掉的 PNG".into()),
                "無法讀取圖示。檔案可能不是有效的 PNG 圖片。".to_string(),
            ),
            (
                E::ReadPicture {
                    path: "C:\\a\\b\\bg.jpg".into(),
                    source: denied(),
                },
                "無法讀取圖片「bg.jpg」。沒有存取權限。".to_string(),
            ),
            (
                E::BadPicture {
                    path: "C:\\a\\b\\bg.jpg".into(),
                    arrow: false,
                    detail: "格式不對".into(),
                },
                "無法使用圖片「bg.jpg」。請選擇其他 PNG 或 JPEG 圖片。".to_string(),
            ),
            (
                E::BadPicture {
                    path: "C:\\a\\b\\arrow.png".into(),
                    arrow: true,
                    detail: "格式不對".into(),
                },
                "無法使用箭頭圖片「arrow.png」。請選擇其他 PNG 圖片。".to_string(),
            ),
            (
                E::StampResources("寫不進去".into()),
                "無法寫入安裝檔的圖示和版本資訊。".to_string(),
            ),
            (
                E::ReadStub {
                    path: "C:\\a\\b\\stub.exe".into(),
                    source: denied(),
                },
                format!("無法讀取「stub.exe」。請確認此檔案和「{PRODUCT_NAME}.exe」在同一個資料夾中。"),
            ),
            (
                E::PathExeNotFound {
                    path: "tools/cli.exe".into(),
                },
                "來源資料夾中找不到要加入 PATH 的執行檔「tools/cli.exe」。".to_string(),
            ),
            (E::TooLarge, "來源資料夾中的檔案總大小過大。".to_string()),
            (E::Manifest(P::NotExe), "打包設定不正確。".to_string()),
            (
                E::WriteOutput {
                    path: "C:\\a\\b\\out.exe".into(),
                    source: denied(),
                },
                "無法儲存安裝檔「out.exe」。沒有存取權限。".to_string(),
            ),
            (
                E::Payload(P::Io(denied())),
                "無法寫入安裝檔的內容。沒有存取權限。".to_string(),
            ),
            (E::Payload(P::NotExe), "無法寫入安裝檔的內容。".to_string()),
            (E::Cancelled, "已取消製作。".to_string()),
        ]
    }

    /// 每一種設定檔錯誤，加上它應該顯示的文字。
    fn 設定檔錯誤的文字() -> Vec<(ConfigError, String)> {
        use ConfigError as C;
        vec![
            (
                C::Read {
                    path: "C:\\a\\b\\app.dew.json".into(),
                    source: denied(),
                },
                "無法讀取設定檔「app.dew.json」。沒有存取權限。".to_string(),
            ),
            (
                C::Write {
                    path: "C:\\a\\b\\app.dew.json".into(),
                    source: denied(),
                },
                "無法儲存設定檔「app.dew.json」。沒有存取權限。".to_string(),
            ),
            (
                C::Parse {
                    path: "C:\\a\\b\\app.dew.json".into(),
                    detail: "第 1 行第 1 個字附近".into(),
                },
                "無法辨識設定檔「app.dew.json」的內容。".to_string(),
            ),
            (
                C::NewerFormat(2),
                format!(
                    "此設定檔由較新版本的 {PRODUCT_NAME} 建立。請更新 {PRODUCT_NAME} 後再開啟。"
                ),
            ),
            (C::BadFormat(0), "設定檔的格式版本不正確。".to_string()),
            (
                C::BadId(IdError::Empty),
                "設定檔中的可讀 ID 不正確。".to_string(),
            ),
            (
                C::BadFolderName("太長".into()),
                "設定檔中的安裝資料夾名稱不正確。".to_string(),
            ),
            (
                C::BadConflictFolderName("太長".into()),
                "設定檔中的備用資料夾名稱不正確。".to_string(),
            ),
            (
                C::BadPathExe("tools/cli.exe".into()),
                "無法將「tools/cli.exe」所在的資料夾加入 PATH。請選擇 .exe 檔案，並確認資料夾名稱不包含「;」和「%」。"
                    .to_string(),
            ),
            (
                C::BadPath {
                    path: "C:\\a\\b\\x".into(),
                    source: denied(),
                },
                "無法使用路徑「x」。沒有存取權限。".to_string(),
            ),
            (
                C::NeedsBackground,
                "設定檔缺少背景圖。視窗比例、深色模式的背景圖和解除安裝畫面的背景圖必須和背景圖一起設定。".to_string(),
            ),
        ]
    }

    #[test]
    fn 系統錯誤的原因() {
        let shared = "檔案正由其他程式使用中。";
        assert_eq!(
            io_reason(&io::Error::from_raw_os_error(32), Lang::ZhTw),
            shared
        );
        assert_eq!(
            io_reason(&io::Error::from_raw_os_error(33), Lang::ZhTw),
            shared
        );
        assert_eq!(
            io_reason(&io::Error::from_raw_os_error(112), Lang::ZhTw),
            "磁碟空間不足。"
        );
        assert_eq!(
            io_reason(
                &io::Error::from(io::ErrorKind::PermissionDenied),
                Lang::ZhTw
            ),
            "沒有存取權限。"
        );
        assert_eq!(
            io_reason(&io::Error::from(io::ErrorKind::NotFound), Lang::ZhTw),
            "找不到此檔案或資料夾。"
        );
        assert_eq!(io_reason(&io::Error::other("x"), Lang::ZhTw), "");
    }

    #[test]
    fn 每種製作錯誤都有畫面文字() {
        for (e, want) in 製作錯誤的文字() {
            assert_eq!(build_message(&e, Lang::ZhTw), want, "{e}");
        }
    }

    #[test]
    fn 每種設定檔錯誤都有畫面文字() {
        for (e, want) in 設定檔錯誤的文字() {
            assert_eq!(config_message(&e, Lang::ZhTw), want, "{e}");
        }
    }

    #[test]
    fn 製作錯誤的詳細資料() {
        use BuildError as E;
        use payload::PayloadError as P;
        let os = denied().to_string();
        let with_path = |path: &str| Some(format!("{path}: {os}"));
        // 每一項是錯誤、繁體中文的詳細資料、其他語言的詳細資料。
        let same = |e: BuildError, want: Option<String>| (e, want.clone(), want);
        let chinese = |e: BuildError, want: &str| (e, Some(want.to_string()), None);
        let cases = vec![
            same(
                E::ReadSource {
                    path: "sub/a.dll".into(),
                    source: denied(),
                },
                with_path("sub/a.dll"),
            ),
            same(
                E::ReadIcon {
                    path: "C:\\a\\icon.png".into(),
                    source: denied(),
                },
                with_path("C:\\a\\icon.png"),
            ),
            same(
                E::ReadPicture {
                    path: "C:\\a\\bg.jpg".into(),
                    source: denied(),
                },
                with_path("C:\\a\\bg.jpg"),
            ),
            same(
                E::ReadStub {
                    path: "C:\\a\\stub.exe".into(),
                    source: denied(),
                },
                with_path("C:\\a\\stub.exe"),
            ),
            same(
                E::WriteOutput {
                    path: "C:\\a\\out.exe".into(),
                    source: denied(),
                },
                with_path("C:\\a\\out.exe"),
            ),
            same(
                E::OutputInsideSource {
                    out: "C:\\a\\x.exe".into(),
                    source: "C:\\a".into(),
                },
                Some("C:\\a\\x.exe".into()),
            ),
            same(E::Payload(P::Io(denied())), Some(os.clone())),
            same(E::Link { path: "l".into() }, None),
            same(E::TooLarge, None),
            same(
                E::PathExeNotFound {
                    path: "tools/cli.exe".into(),
                },
                None,
            ),
            chinese(E::ExtractIcon("甲".into()), "甲"),
            chinese(E::RoundIcon("乙".into()), "乙"),
            (
                E::BadPicture {
                    path: "C:\\a\\bg.jpg".into(),
                    arrow: false,
                    detail: "丁".into(),
                },
                Some("C:\\a\\bg.jpg: 丁".to_string()),
                Some("C:\\a\\bg.jpg".to_string()),
            ),
            chinese(E::StampResources("丙".into()), "丙"),
            chinese(E::Manifest(P::NotExe), "不是 exe 檔"),
            chinese(E::Payload(P::NotExe), "不是 exe 檔"),
        ];
        for (e, tw, other) in cases {
            assert_eq!(build_details(&e, Lang::ZhTw), tw, "{e}");
            for lang in [Lang::ZhCn, Lang::En, Lang::Ja] {
                assert_eq!(build_details(&e, lang), other, "{e}");
            }
        }
    }

    #[test]
    fn 設定檔錯誤的詳細資料() {
        use ConfigError as C;
        let os = denied().to_string();
        let same = |e: ConfigError, want: Option<String>| (e, want.clone(), want);
        let chinese = |e: ConfigError, want: String| (e, Some(want), None);
        let file = || "C:\\a\\app.dew.json".to_string();
        let with_path = Some(format!("{}: {os}", file()));
        let cases = vec![
            same(
                C::Read {
                    path: file(),
                    source: denied(),
                },
                with_path.clone(),
            ),
            same(
                C::Write {
                    path: file(),
                    source: denied(),
                },
                with_path.clone(),
            ),
            same(
                C::BadPath {
                    path: file(),
                    source: denied(),
                },
                with_path,
            ),
            same(
                C::Parse {
                    path: file(),
                    detail: "第 1 行第 2 個字附近（expected value at line 1 column 2）".into(),
                },
                Some(format!("{}: expected value at line 1 column 2", file())),
            ),
            same(
                C::Parse {
                    path: file(),
                    detail: "沒有原文".into(),
                },
                None,
            ),
            same(C::NewerFormat(2), None),
            same(C::BadFormat(0), None),
            same(C::BadPathExe("tools/cli.exe".into()), None),
            same(C::NeedsBackground, None),
            chinese(C::BadId(IdError::Empty), IdError::Empty.to_string()),
            chinese(C::BadFolderName("太長".into()), "太長".into()),
            chinese(C::BadConflictFolderName("重複".into()), "重複".into()),
        ];
        for (e, tw, other) in cases {
            assert_eq!(config_details(&e, Lang::ZhTw), tw, "{e}");
            for lang in [Lang::ZhCn, Lang::En, Lang::Ja] {
                assert_eq!(config_details(&e, lang), other, "{e}");
            }
        }
    }

    #[test]
    fn 畫面文字不含命令列用語() {
        let banned = ["失敗", "symlink", "junction", "你", "(os error"];
        let mut texts: Vec<String> = 製作錯誤的文字()
            .iter()
            .map(|(e, _)| build_message(e, Lang::ZhTw))
            .collect();
        texts.extend(
            設定檔錯誤的文字()
                .iter()
                .map(|(e, _)| config_message(e, Lang::ZhTw)),
        );
        for text in texts {
            for b in banned {
                assert!(!text.contains(b), "{text}");
            }
        }
    }

    #[test]
    fn 原因空白時不多出空白() {
        let e = BuildError::ReadSource {
            path: "a.dll".into(),
            source: io::Error::other("x"),
        };
        assert_eq!(
            build_message(&e, Lang::ZhTw),
            "無法讀取來源資料夾中的「a.dll」。"
        );
    }

    #[test]
    fn 讀不到來源資料夾本身時不顯示空的名稱() {
        let read = |path: &str| BuildError::ReadSource {
            path: path.into(),
            source: denied(),
        };
        assert_eq!(
            build_message(&read(""), Lang::ZhTw),
            "無法讀取此資料夾。沒有存取權限。"
        );
        for lang in Lang::ALL {
            let root = build_message(&read(""), lang);
            assert!(root.starts_with(texts::ERR_READ_ROOT.get(lang)), "{root}");
            assert!(root.ends_with(io_reason(&denied(), lang)), "{root}");
            let inside = build_message(&read("sub/a.dll"), lang);
            assert!(inside.contains("sub/a.dll"), "{inside}");
            for text in [root, inside] {
                for empty in ["「」", "“”"] {
                    assert!(!text.contains(empty), "{lang:?}：{text}");
                }
            }
        }
    }

    #[test]
    fn 英文的錯誤和原因之間有空格() {
        let read = |source| BuildError::ReadSource {
            path: "a.txt".into(),
            source,
        };
        assert_eq!(
            build_message(&read(denied()), Lang::En),
            "“a.txt” in the source folder couldn’t be read. Access was denied."
        );
        assert_eq!(
            build_message(&read(io::Error::other("x")), Lang::En),
            "“a.txt” in the source folder couldn’t be read."
        );
    }

    #[test]
    fn 每一種錯誤在四種語言都沒有留下占位符() {
        for lang in Lang::ALL {
            let mut shown: Vec<String> = 製作錯誤的文字()
                .iter()
                .map(|(e, _)| build_message(e, lang))
                .collect();
            shown.extend(
                設定檔錯誤的文字()
                    .iter()
                    .map(|(e, _)| config_message(e, lang)),
            );
            shown.extend(
                [
                    IdError::Empty,
                    IdError::TooShort,
                    IdError::TooLong,
                    IdError::BadChar('_'),
                    IdError::NoDot,
                    IdError::BadEdge,
                    IdError::DoubleDot,
                ]
                .iter()
                .map(|e| id_message(e, lang)),
            );
            for text in shown {
                assert!(
                    !text.is_empty() && !text.contains(['{', '}']),
                    "{lang:?}：{text}"
                );
            }
        }
    }
}
