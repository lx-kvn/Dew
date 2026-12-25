//! 打包工具畫面上的文字（四種語言）。內容照任務單 117 的 `117-packager-strings.tsv`。

ui::texts! {
    WELCOME_FOLDER {
        tw: "選擇 App 資料夾",
        cn: "选择应用文件夹",
        en: "Choose App Folder",
        ja: "アプリのフォルダーを選択",
    }
    SETTINGS {
        tw: "設定",
        cn: "设置",
        en: "Settings",
        ja: "設定",
    }
    RECENT {
        tw: "最近使用",
        cn: "最近使用",
        en: "Recent",
        ja: "最近使用した項目",
    }
    RECENT_EMPTY {
        tw: "沒有最近使用的設定檔",
        cn: "没有最近使用的配置文件",
        en: "No recent configurations",
        ja: "最近使用した設定ファイルはありません",
    }
    RECENT_MISSING {
        tw: "找不到設定檔「{p}」。已從清單移除。",
        cn: "找不到配置文件“{p}”。已从列表中移除。",
        en: "The configuration file “{p}” wasn’t found. It was removed from the list.",
        ja: "設定ファイル「{p}」が見つかりません。一覧から削除しました。",
    }
    WELCOME_DROP_HINT {
        tw: "也可以拖入 App 的資料夾或 .dew.json 設定檔。",
        cn: "也可以拖入应用的文件夹或 .dew.json 配置文件。",
        en: "You can also drag an app folder or a .dew.json file to this window.",
        ja: "アプリのフォルダーや .dew.json ファイルをこのウィンドウにドラッグすることもできます。",
    }
    LANGUAGE {
        tw: "語言",
        cn: "语言",
        en: "Language",
        ja: "言語",
    }
    LANG_SYSTEM {
        tw: "跟隨系統",
        cn: "跟随系统",
        en: "Use system language",
        ja: "システムに合わせる",
    }
    DONE {
        tw: "完成",
        cn: "完成",
        en: "Done",
        ja: "完了",
    }
    SETTINGS_SAVE_FAILED {
        tw: "無法儲存設定。",
        cn: "无法保存设置。",
        en: "The settings couldn’t be saved.",
        ja: "設定を保存できませんでした。",
    }
    PICK_CONFIG {
        tw: "開啟設定檔",
        cn: "打开配置文件",
        en: "Open Configuration",
        ja: "設定ファイルを開く",
    }
    AGAIN {
        tw: "製作另一個",
        cn: "制作另一个",
        en: "Create Another",
        ja: "別のインストーラーを作成",
    }
    REVEAL {
        tw: "在檔案總管中顯示",
        cn: "在文件资源管理器中显示",
        en: "Show in File Explorer",
        ja: "エクスプローラーで表示",
    }
    BACK {
        tw: "返回",
        cn: "返回",
        en: "Back",
        ja: "戻る",
    }
    PICK_ICON {
        tw: "選擇圖示",
        cn: "选择图标",
        en: "Choose Icon",
        ja: "アイコンを選択",
    }
    USE_EXE_ICON {
        tw: "使用主程式圖示",
        cn: "使用主程序图标",
        en: "Use App’s Icon",
        ja: "アプリから取得",
    }
    RESET {
        tw: "選擇其他資料夾",
        cn: "选择其他文件夹",
        en: "Change Folder",
        ja: "フォルダーを変更",
    }
    MAKE {
        tw: "製作安裝檔",
        cn: "制作安装包",
        en: "Create Installer",
        ja: "インストーラーを作成",
    }
    FIELD_NAME {
        tw: "名稱",
        cn: "名称",
        en: "Name",
        ja: "名前",
    }
    FIELD_VERSION {
        tw: "版本",
        cn: "版本",
        en: "Version",
        ja: "バージョン",
    }
    FIELD_PUBLISHER {
        tw: "發行者（選填）",
        cn: "发布者（可选）",
        en: "Publisher (optional)",
        ja: "発行元（省略可）",
    }
    FIELD_ID {
        tw: "可讀 ID",
        cn: "可读 ID",
        en: "App ID",
        ja: "アプリ ID",
    }
    FIELD_MAIN {
        tw: "主程式",
        cn: "主程序",
        en: "Main program",
        ja: "メインプログラム",
    }
    FIELD_CONFLICT {
        tw: "備用資料夾名稱",
        cn: "备用文件夹名称",
        en: "Alternative folder name",
        ja: "代わりのフォルダー名",
    }
    ADVANCED {
        tw: "進階",
        cn: "高级",
        en: "Advanced",
        ja: "詳細設定",
    }
    ROUND {
        tw: "套用圓角",
        cn: "应用圆角",
        en: "Round corners",
        ja: "角丸にする",
    }
    SCOPE_MACHINE {
        tw: "供此電腦的所有使用者使用",
        cn: "供此电脑的所有用户使用",
        en: "Install for all users of this PC",
        ja: "この PC のすべてのユーザー用にインストール",
    }
    SCOPE_CHANGE {
        tw: "允許在安裝時變更安裝範圍",
        cn: "允许在安装时更改安装范围",
        en: "Allow changing the install scope during setup",
        ja: "インストール時に対象ユーザーの変更を許可",
    }
    INSTALL_TO {
        tw: "安裝到「{p}」",
        cn: "安装到“{p}”",
        en: "Installs to “{p}”",
        ja: "インストール先: 「{p}」",
    }
    DROP_REJECTED {
        tw: "請拖入資料夾或 .dew.json 設定檔。",
        cn: "请拖入文件夹或 .dew.json 配置文件。",
        en: "Drag a folder or a .dew.json configuration file here.",
        ja: "フォルダーまたは .dew.json 設定ファイルをドラッグしてください。",
    }
    LOADING {
        tw: "正在讀取「{p}」…",
        cn: "正在读取“{p}”…",
        en: "Reading “{p}”…",
        ja: "「{p}」を読み込んでいます…",
    }
    MAKING {
        tw: "正在製作「{n}」{v}",
        cn: "正在制作“{n}”{v}",
        en: "Creating “{n}” {v}",
        ja: "「{n}」{v} を作成しています",
    }
    PROCESSED {
        tw: "已處理 {done}／{total}",
        cn: "已处理 {done}/{total}",
        en: "{done} of {total} processed",
        ja: "{done}/{total} を処理しました",
    }
    CLOSE_BLOCKED {
        tw: "製作完成前無法關閉。",
        cn: "制作完成前无法关闭。",
        en: "This window can’t be closed until the installer is finished.",
        ja: "作成が完了するまで閉じることはできません。",
    }
    DONE_TITLE {
        tw: "已製作安裝檔",
        cn: "已制作安装包",
        en: "The installer was created",
        ja: "インストーラーを作成しました",
    }
    FAIL_TITLE {
        tw: "無法製作安裝檔",
        cn: "无法制作安装包",
        en: "The installer couldn’t be created",
        ja: "インストーラーを作成できませんでした",
    }
    SOURCE_STATS {
        tw: "{count} 個檔案，共 {size}",
        cn: "{count} 个文件，共 {size}",
        en: "Files: {count}, total size: {size}",
        ja: "ファイル数: {count}、合計: {size}",
    }
    NO_ICON {
        tw: "沒有圖示",
        cn: "没有图标",
        en: "No icon",
        ja: "アイコンなし",
    }
    EXE_NO_ICON {
        tw: "主程式沒有圖示",
        cn: "主程序没有图标",
        en: "The app has no icon",
        ja: "アプリのアイコンなし",
    }
    ICON_UNREADABLE {
        tw: "無法讀取圖示",
        cn: "无法读取图标",
        en: "The icon can’t be read",
        ja: "アイコンを読み込めません",
    }
    NO_EXE {
        tw: "資料夾裡沒有 .exe",
        cn: "文件夹中没有 .exe",
        en: "No .exe in this folder",
        ja: "フォルダーに .exe がありません",
    }
    ID_HINT_EMPTY {
        tw: "例如 com.yourname.app。之後的每個版本都要使用相同的 ID。",
        cn: "例如 com.yourname.app。以后的每个版本都要使用相同的 ID。",
        en: "For example, com.yourname.app. Use the same ID for every later version.",
        ja: "例: com.yourname.app。以降のすべてのバージョンで同じ ID を使用してください。",
    }
    ID_HINT {
        tw: "每個版本都要使用相同的 ID，否則會視為不同的 App。",
        cn: "每个版本都要使用相同的 ID，否则将视为不同的应用。",
        en: "Use the same ID for every version. Otherwise, it’s treated as a different app.",
        ja: "すべてのバージョンで同じ ID を使用してください。異なる場合は別のアプリとして扱われます。",
    }
    VERSION_NOT_COMPARABLE {
        tw: "無法以此版本號比較新舊。安裝時一律視為升級。",
        cn: "无法使用此版本号比较新旧。安装时一律视为升级。",
        en: "Can’t compare versions. Always installs as an update.",
        ja: "新旧を比較できないため、常に更新として扱われます。",
    }
    CONFLICT_HINT {
        tw: "安裝資料夾已被其他程式使用時，改安裝到此資料夾。\n未填寫時使用「{p}」。",
        cn: "安装文件夹已被其他程序使用时，改为安装到此文件夹。\n未填写时使用“{p}”。",
        en: "Used when the install folder belongs to another program.\nIf left blank, “{p}” is used.",
        ja: "インストール先に別のプログラムがある場合に使用します。\n未入力の場合は「{p}」を使用します。",
    }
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
    NAME_ERR_ASCII {
        tw: "只能使用英文字母、數字和符號。",
        cn: "只能使用英文字母、数字和符号。",
        en: "Use only English letters, numbers, and symbols.",
        ja: "英字、数字、記号のみ使用できます。",
    }
    NAME_ERR_CHAR {
        tw: "不能包含下列字元：\\ / : * ? \" < > |",
        cn: "不能包含以下字符：\\ / : * ? \" < > |",
        en: "These characters can’t be used: \\ / : * ? \" < > |",
        ja: "次の文字は使用できません: \\ / : * ? \" < > |",
    }
    NAME_ERR_TRAILING {
        tw: "結尾不能是空格或句點。",
        cn: "结尾不能是空格或句点。",
        en: "The name can’t end with a space or period.",
        ja: "末尾にスペースやピリオドは使用できません。",
    }
    NAME_ERR_RESERVED {
        tw: "這是 Windows 保留的名稱。",
        cn: "这是 Windows 保留的名称。",
        en: "This name is reserved by Windows.",
        ja: "この名前は Windows で予約されています。",
    }
    NAME_ERR_LONG {
        tw: "名稱過長。",
        cn: "名称过长。",
        en: "The name is too long.",
        ja: "名前が長すぎます。",
    }
    NAME_ERR_SAME {
        tw: "不能與安裝資料夾「{p}」相同。",
        cn: "不能与安装文件夹“{p}”相同。",
        en: "The name can’t be the same as the install folder “{p}”.",
        ja: "インストール先のフォルダー「{p}」と同じ名前は使用できません。",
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
        ja: "インストーラーを元のフォルダー「{p}」に保存することはできません。別の場所を選択してください。",
    }
    ERR_READ_SOURCE {
        tw: "無法讀取來源資料夾中的「{p}」。",
        cn: "无法读取源文件夹中的“{p}”。",
        en: "“{p}” in the source folder couldn’t be read.",
        ja: "元のフォルダー内の「{p}」を読み込めませんでした。",
    }
    ERR_LINK {
        tw: "來源資料夾中的「{p}」是符號連結或目錄連接，無法打包。請改用實際的檔案或資料夾。",
        cn: "源文件夹中的“{p}”是符号链接或目录联接，无法打包。请改用实际的文件或文件夹。",
        en: "“{p}” in the source folder is a symbolic link or junction and can’t be packaged. Use the actual file or folder instead.",
        ja: "元のフォルダー内の「{p}」はシンボリックリンクまたはジャンクションのため、パッケージに含めることができません。実際のファイルまたはフォルダーを使用してください。",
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
        ja: "元のフォルダーにあるファイルの合計サイズが大きすぎます。",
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
    CFG_PATH {
        tw: "無法使用路徑「{p}」。",
        cn: "无法使用路径“{p}”。",
        en: "The path “{p}” can’t be used.",
        ja: "パス「{p}」を使用できません。",
    }
    CFG_KEPT_OTHER {
        tw: "未儲存設定檔：同一個位置已有其他 App 的「{p}」。",
        cn: "未保存配置文件：同一位置已有其他应用的“{p}”。",
        en: "The configuration file wasn’t saved because “{p}” in the same location belongs to another app.",
        ja: "同じ場所に別のアプリの「{p}」があるため、設定ファイルは保存されませんでした。",
    }
    DLG_FOLDER {
        tw: "選擇要打包的資料夾",
        cn: "选择要打包的文件夹",
        en: "Choose a Folder to Package",
        ja: "パッケージにするフォルダーの選択",
    }
    DLG_CONFIG {
        tw: "選擇設定檔",
        cn: "选择配置文件",
        en: "Choose a Configuration File",
        ja: "設定ファイルの選択",
    }
    DLG_ICON {
        tw: "選擇圖示",
        cn: "选择图标",
        en: "Choose an Icon",
        ja: "アイコンの選択",
    }
    DLG_SAVE {
        tw: "儲存安裝檔",
        cn: "保存安装包",
        en: "Save Installer",
        ja: "インストーラーの保存",
    }
    TYPE_CONFIG {
        tw: "打包設定檔 (*.dew.json)",
        cn: "打包配置文件 (*.dew.json)",
        en: "Dew configuration files (*.dew.json)",
        ja: "Dew 設定ファイル (*.dew.json)",
    }
    TYPE_JSON {
        tw: "所有 JSON (*.json)",
        cn: "所有 JSON (*.json)",
        en: "All JSON files (*.json)",
        ja: "すべての JSON ファイル (*.json)",
    }
    TYPE_PNG {
        tw: "PNG 圖片",
        cn: "PNG 图片",
        en: "PNG images",
        ja: "PNG 画像",
    }
    TYPE_EXE {
        tw: "應用程式",
        cn: "应用程序",
        en: "Applications",
        ja: "アプリケーション",
    }
    FATAL_WINDOW {
        tw: "無法開啟視窗。",
        cn: "无法打开窗口。",
        en: "The window couldn’t be opened.",
        ja: "ウィンドウを開けませんでした。",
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
