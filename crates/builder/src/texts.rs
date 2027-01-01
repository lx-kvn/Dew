//! 打包錯誤的文字（四種語言），打包工具和命令列共用。內容照任務單 117 的 `117-packager-strings.tsv`。

ui::texts! {
    ID_ERR_EMPTY {
        tw: "未填寫可讀 ID。",
        cn: "未填写可读 ID。",
        en: "Enter an app ID.",
        ja: "アプリ ID を入力してください。",
    }
    ID_ERR_SHORT {
        tw: "可讀 ID 至少需要 {count} 個字元。",
        cn: "可读 ID 至少需要 {count} 个字符。",
        en: "The app ID must have at least {count} characters.",
        ja: "アプリ ID は {count} 文字以上にしてください。",
    }
    ID_ERR_LONG {
        tw: "可讀 ID 最多 {count} 個字元。",
        cn: "可读 ID 最多 {count} 个字符。",
        en: "The app ID can have at most {count} characters.",
        ja: "アプリ ID は {count} 文字以内にしてください。",
    }
    ID_ERR_CHAR {
        tw: "可讀 ID 不能包含「{c}」。只能使用英文字母、數字、「.」和「-」。",
        cn: "可读 ID 不能包含“{c}”。只能使用英文字母、数字、“.”和“-”。",
        en: "The app ID can’t contain “{c}”. Use only English letters, numbers, periods, and hyphens.",
        ja: "アプリ ID に「{c}」は使用できません。英字、数字、「.」、「-」のみ使用できます。",
    }
    ID_ERR_NO_DOT {
        tw: "可讀 ID 至少需要一個「.」，例如 com.yourname.app。",
        cn: "可读 ID 至少需要一个“.”，例如 com.yourname.app。",
        en: "The app ID must contain at least one period, such as com.yourname.app.",
        ja: "アプリ ID には「.」が 1 つ以上必要です。例: com.yourname.app",
    }
    ID_ERR_EDGE {
        tw: "可讀 ID 的開頭和結尾不能是「.」或「-」。",
        cn: "可读 ID 的开头和结尾不能是“.”或“-”。",
        en: "The app ID can’t start or end with a period or hyphen.",
        ja: "アプリ ID の先頭と末尾に「.」や「-」は使用できません。",
    }
    ID_ERR_DOUBLE_DOT {
        tw: "可讀 ID 不能包含連續的「.」。",
        cn: "可读 ID 不能包含连续的“.”。",
        en: "The app ID can’t contain consecutive periods.",
        ja: "アプリ ID で「.」を連続して使用することはできません。",
    }
    IO_IN_USE {
        tw: "檔案正由其他程式使用中。",
        cn: "文件正由其他程序使用。",
        en: "The file is being used by another program.",
        ja: "ファイルは別のプログラムで使用中です。",
    }
    IO_DISK_FULL {
        tw: "磁碟空間不足。",
        cn: "磁盘空间不足。",
        en: "There isn’t enough disk space.",
        ja: "ディスクの空き領域が不足しています。",
    }
    IO_DENIED {
        tw: "沒有存取權限。",
        cn: "没有访问权限。",
        en: "Access was denied.",
        ja: "アクセスが拒否されました。",
    }
    IO_NOT_FOUND {
        tw: "找不到此檔案或資料夾。",
        cn: "找不到此文件或文件夹。",
        en: "The file or folder wasn’t found.",
        ja: "ファイルまたはフォルダーが見つかりません。",
    }
    ERR_OUT_IN_SOURCE {
        tw: "安裝檔不能儲存在來源資料夾「{p}」中。請選擇其他位置。",
        cn: "安装包不能保存在源文件夹“{p}”中。请选择其他位置。",
        en: "The installer can’t be saved in the source folder “{p}”. Choose another location.",
        ja: "インストーラーをソースフォルダー「{p}」に保存することはできません。別の場所を選択してください。",
    }
    ERR_READ_SOURCE {
        tw: "無法讀取來源資料夾中的「{p}」。",
        cn: "无法读取源文件夹中的“{p}”。",
        en: "“{p}” in the source folder couldn’t be read.",
        ja: "ソースフォルダー内の「{p}」を読み込めませんでした。",
    }
    ERR_READ_ROOT {
        tw: "無法讀取此資料夾。",
        cn: "无法读取此文件夹。",
        en: "This folder couldn’t be read.",
        ja: "このフォルダーを読み込めませんでした。",
    }
    ERR_LINK {
        tw: "來源資料夾中的「{p}」是符號連結或目錄連接，無法打包。請改用實際的檔案或資料夾。",
        cn: "源文件夹中的“{p}”是符号链接或目录联接，无法打包。请改用实际的文件或文件夹。",
        en: "“{p}” in the source folder is a symbolic link or junction and can’t be packaged. Use the actual file or folder instead.",
        ja: "ソースフォルダー内の「{p}」はシンボリックリンクまたはジャンクションのため、パッケージに含めることができません。実際のファイルまたはフォルダーを使用してください。",
    }
    ERR_PATH_EXE {
        tw: "來源資料夾中找不到要加入 PATH 的執行檔「{p}」。",
        cn: "源文件夹中找不到要添加到 PATH 的可执行文件“{p}”。",
        en: "The executable to add to PATH, “{p}”, wasn’t found in the source folder.",
        ja: "PATH に追加する実行ファイル「{p}」がソースフォルダー内に見つかりません。",
    }
    ERR_READ_ICON {
        tw: "無法讀取圖示「{p}」。",
        cn: "无法读取图标“{p}”。",
        en: "The icon “{p}” couldn’t be read.",
        ja: "アイコン「{p}」を読み込めませんでした。",
    }
    ERR_EXTRACT_ICON {
        tw: "無法從主程式取得圖示。",
        cn: "无法从主程序获取图标。",
        en: "The icon couldn’t be extracted from the app.",
        ja: "アプリからアイコンを取得できませんでした。",
    }
    ERR_BAD_PNG {
        tw: "無法讀取圖示。檔案可能不是有效的 PNG 圖片。",
        cn: "无法读取图标。文件可能不是有效的 PNG 图片。",
        en: "The icon couldn’t be read. The file might not be a valid PNG image.",
        ja: "アイコンを読み込めませんでした。有効な PNG 画像ではない可能性があります。",
    }
    ERR_READ_PICTURE {
        tw: "無法讀取圖片「{p}」。",
        cn: "无法读取图片“{p}”。",
        en: "The image “{p}” couldn’t be read.",
        ja: "画像「{p}」を読み込めませんでした。",
    }
    ERR_BAD_PICTURE {
        tw: "無法使用圖片「{p}」。請選擇其他 PNG 或 JPEG 圖片。",
        cn: "无法使用图片“{p}”。请选择其他 PNG 或 JPEG 图片。",
        en: "The image “{p}” can’t be used. Choose another PNG or JPEG image.",
        ja: "画像「{p}」は使用できません。別の PNG または JPEG 画像を選択してください。",
    }
    ERR_BAD_ARROW {
        tw: "無法使用箭頭圖片「{p}」。請選擇其他 PNG 圖片。",
        cn: "无法使用箭头图片“{p}”。请选择其他 PNG 图片。",
        en: "The arrow image “{p}” can’t be used. Choose another PNG image.",
        ja: "矢印の画像「{p}」は使用できません。別の PNG 画像を選択してください。",
    }
    ERR_STAMP {
        tw: "無法寫入安裝檔的圖示和版本資訊。",
        cn: "无法写入安装包的图标和版本信息。",
        en: "The installer’s icon and version information couldn’t be written.",
        ja: "インストーラーのアイコンとバージョン情報を書き込めませんでした。",
    }
    ERR_STUB {
        tw: "無法讀取「stub.exe」。請確認此檔案和「{p}」在同一個資料夾中。",
        cn: "无法读取“stub.exe”。请确认此文件与“{p}”在同一文件夹中。",
        en: "“stub.exe” couldn’t be read. Make sure it’s in the same folder as “{p}”.",
        ja: "「stub.exe」を読み込めませんでした。「{p}」と同じフォルダーにあることを確認してください。",
    }
    ERR_TOO_LARGE {
        tw: "來源資料夾中的檔案總大小過大。",
        cn: "源文件夹中的文件总大小过大。",
        en: "The total size of the files in the source folder is too large.",
        ja: "ソースフォルダーにあるファイルの合計サイズが大きすぎます。",
    }
    ERR_MANIFEST {
        tw: "打包設定不正確。",
        cn: "打包设置不正确。",
        en: "The packaging settings aren’t valid.",
        ja: "パッケージの設定が正しくありません。",
    }
    ERR_WRITE_OUT {
        tw: "無法儲存安裝檔「{p}」。",
        cn: "无法保存安装包“{p}”。",
        en: "The installer “{p}” couldn’t be saved.",
        ja: "インストーラー「{p}」を保存できませんでした。",
    }
    ERR_PAYLOAD {
        tw: "無法寫入安裝檔的內容。",
        cn: "无法写入安装包的内容。",
        en: "The installer’s contents couldn’t be written.",
        ja: "インストーラーの内容を書き込めませんでした。",
    }
    ERR_CANCELLED {
        tw: "已取消製作。",
        cn: "已取消制作。",
        en: "The installer creation was canceled.",
        ja: "作成をキャンセルしました。",
    }
    CFG_READ {
        tw: "無法讀取設定檔「{p}」。",
        cn: "无法读取配置文件“{p}”。",
        en: "The configuration file “{p}” couldn’t be read.",
        ja: "設定ファイル「{p}」を読み込めませんでした。",
    }
    CFG_WRITE {
        tw: "無法儲存設定檔「{p}」。",
        cn: "无法保存配置文件“{p}”。",
        en: "The configuration file “{p}” couldn’t be saved.",
        ja: "設定ファイル「{p}」を保存できませんでした。",
    }
    CFG_PARSE {
        tw: "無法辨識設定檔「{p}」的內容。",
        cn: "无法识别配置文件“{p}”的内容。",
        en: "The contents of the configuration file “{p}” weren’t recognized.",
        ja: "設定ファイル「{p}」の内容を認識できませんでした。",
    }
    CFG_NEWER {
        tw: "此設定檔由較新版本的 {app} 建立。請更新 {app} 後再開啟。",
        cn: "此配置文件由较新版本的 {app} 创建。请更新 {app} 后再打开。",
        en: "This configuration file was created by a newer version of {app}. Update {app}, and then open it again.",
        ja: "この設定ファイルは新しいバージョンの {app} で作成されています。{app} を更新してから開いてください。",
    }
    CFG_FORMAT {
        tw: "設定檔的格式版本不正確。",
        cn: "配置文件的格式版本不正确。",
        en: "The configuration file’s format version isn’t valid.",
        ja: "設定ファイルの形式バージョンが正しくありません。",
    }
    CFG_ID {
        tw: "設定檔中的可讀 ID 不正確。",
        cn: "配置文件中的可读 ID 不正确。",
        en: "The app ID in the configuration file isn’t valid.",
        ja: "設定ファイル内のアプリ ID が正しくありません。",
    }
    CFG_FOLDER {
        tw: "設定檔中的安裝資料夾名稱不正確。",
        cn: "配置文件中的安装文件夹名称不正确。",
        en: "The install folder name in the configuration file isn’t valid.",
        ja: "設定ファイル内のインストール先フォルダー名が正しくありません。",
    }
    CFG_CONFLICT {
        tw: "設定檔中的備用資料夾名稱不正確。",
        cn: "配置文件中的备用文件夹名称不正确。",
        en: "The alternative folder name in the configuration file isn’t valid.",
        ja: "設定ファイル内の代わりのフォルダー名が正しくありません。",
    }
    CFG_PATH_EXE {
        tw: "無法將「{p}」所在的資料夾加入 PATH。請選擇 .exe 檔案，並確認資料夾名稱不包含「;」和「%」。",
        cn: "无法将“{p}”所在的文件夹添加到 PATH。请选择 .exe 文件，并确认文件夹名称不包含“;”和“%”。",
        en: "The folder containing “{p}” can’t be added to PATH. Choose an .exe file, and make sure the folder names don’t contain “;” or “%”.",
        ja: "「{p}」があるフォルダーを PATH に追加できません。.exe ファイルを選択し、フォルダー名に「;」や「%」が含まれていないことを確認してください。",
    }
    CFG_FILE_TYPE {
        tw: "設定檔中的檔案類型不正確。",
        cn: "配置文件中的文件类型不正确。",
        en: "The file types in the configuration file aren’t valid.",
        ja: "設定ファイル内のファイルの種類が正しくありません。",
    }
    CFG_PATH {
        tw: "無法使用路徑「{p}」。",
        cn: "无法使用路径“{p}”。",
        en: "The path “{p}” can’t be used.",
        ja: "パス「{p}」を使用できません。",
    }
    CFG_NEEDS_BACKGROUND {
        tw: "設定檔缺少背景圖。視窗比例、深色模式的背景圖和解除安裝畫面的背景圖必須和背景圖一起設定。",
        cn: "配置文件缺少背景图片。窗口比例、深色模式的背景图片和卸载界面的背景图片必须与背景图片一起设置。",
        en: "The configuration file doesn’t include a background image. An aspect ratio, dark mode background image, or uninstaller background image requires one.",
        ja: "設定ファイルに背景画像がありません。縦横比、ダークモードの背景画像、アンインストール画面の背景画像を設定するには、背景画像が必要です。",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 翻譯表沒有問題() {
        let found = ui::i18n::problems(ALL);
        assert!(found.is_empty(), "{found:?}");
    }
}
