//! `dew --help` 的內容（任務單 128 第 5 節）。

use std::fmt::Write;

use ui::i18n::{Lang, Text};

use crate::texts;

/// 組出指定語言的說明，結尾沒有換行。
///
/// 選項縮排四個空格，說明從第 37 欄開始。選項的部分只有 ASCII 字元，所以四種語言都能對齊。
pub fn help(lang: Lang) -> String {
    let t = |text: Text| text.get(lang);
    let colon = match lang {
        Lang::ZhTw | Lang::ZhCn => "：",
        Lang::En | Lang::Ja => ":",
    };
    let rows = |out: &mut String, list: &[(&str, Text)]| {
        for (option, text) in list {
            // 寫進 String 不會失敗。
            let _ = writeln!(out, "    {option:<32}{}", t(*text));
        }
    };

    let mut out = String::new();
    let options = t(texts::H_OPTIONS);
    let _ = writeln!(out, "{}{colon}", t(texts::H_USAGE));
    let _ = writeln!(out, "  dew init <SOURCE> -o <CONFIG> [{options}]");
    let _ = writeln!(out, "  dew build <CONFIG> [{options}]");

    let _ = writeln!(out, "\ninit\n  {}", t(texts::H_INIT));
    rows(
        &mut out,
        &[
            ("-o, --output <CONFIG>", texts::H_INIT_OUT),
            ("--id <ID>", texts::H_ID),
            ("--name <NAME>", texts::H_NAME),
            ("--publisher <NAME>", texts::H_PUBLISHER),
            ("--main <PATH>", texts::H_MAIN),
            ("--path-exe <PATH>", texts::H_PATH_EXE),
            ("--no-desktop-shortcut", texts::H_DESKTOP),
            ("--file-type <EXT[=NAME]>", texts::H_FILE_TYPE),
            ("--icon <PNG>", texts::H_ICON),
            ("--round-icon", texts::H_ROUND),
            ("--background <IMAGE>", texts::H_BACKGROUND),
            ("--background-dark <IMAGE>", texts::H_BACKGROUND_DARK),
            (
                "--uninstall-background <IMAGE>",
                texts::H_UNINSTALL_BACKGROUND,
            ),
            (
                "--no-uninstall-background",
                texts::H_NO_UNINSTALL_BACKGROUND,
            ),
            ("--aspect <RATIO>", texts::H_ASPECT),
            ("--arrow <PNG>", texts::H_ARROW),
            ("--no-arrow", texts::H_NO_ARROW),
            ("--folder <NAME>", texts::H_FOLDER),
            ("--conflict-folder-name <NAME>", texts::H_CONFLICT),
            ("--scope <user|machine>", texts::H_SCOPE),
            ("--lock-scope", texts::H_LOCK),
        ],
    );

    let _ = writeln!(out, "\nbuild\n  {}", t(texts::H_BUILD));
    rows(
        &mut out,
        &[
            ("--source <SOURCE>", texts::H_SOURCE),
            ("--version <VERSION>", texts::H_VERSION),
            ("-o, --output <EXE>", texts::H_BUILD_OUT),
            ("--stub <EXE>", texts::H_STUB),
        ],
    );

    let _ = writeln!(out, "\n{}{colon}", t(texts::H_COMMON));
    rows(
        &mut out,
        &[
            ("--lang <zh-TW|zh-CN|en|ja>", texts::H_LANG),
            ("-h, --help", texts::H_HELP),
        ],
    );

    let _ = writeln!(out, "\n{}{colon}", t(texts::H_EXIT));
    let _ = writeln!(out, "    0  {}", t(texts::H_EXIT_0));
    let _ = writeln!(out, "    1  {}", t(texts::H_EXIT_1));
    let _ = write!(out, "    2  {}", t(texts::H_EXIT_2));
    out
}
