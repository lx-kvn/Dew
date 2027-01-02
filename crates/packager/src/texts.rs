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
    AUTO_UPDATE {
        tw: "自動檢查更新",
        cn: "自动检查更新",
        en: "Check for updates automatically",
        ja: "アップデートを自動的に確認",
    }
    VERSION_LABEL {
        tw: "版本 {v}",
        cn: "版本 {v}",
        en: "Version {v}",
        ja: "バージョン {v}",
    }
    CHECK_UPDATE {
        tw: "檢查更新",
        cn: "检查更新",
        en: "Check for Updates",
        ja: "アップデートを確認",
    }
    UPDATE_CHECKING {
        tw: "正在檢查更新…",
        cn: "正在检查更新…",
        en: "Checking for updates…",
        ja: "アップデートを確認中…",
    }
    UPDATE_LATEST {
        tw: "已是最新版本。",
        cn: "已是最新版本。",
        en: "Dew is up to date.",
        ja: "最新バージョンです。",
    }
    UPDATE_FAILED {
        tw: "無法檢查更新。請確認網路連線。",
        cn: "无法检查更新。请确认网络连接。",
        en: "Couldn’t check for updates. Check your connection.",
        ja: "アップデートを確認できません。",
    }
    UPDATE_NEWER {
        tw: "可以下載 {v}",
        cn: "可以下载 {v}",
        en: "{v} is available",
        ja: "{v} をダウンロードできます",
    }
    OPEN_DOWNLOAD {
        tw: "開啟下載頁",
        cn: "打开下载页",
        en: "Open Page",
        ja: "ページを開く",
    }
    UPDATE_OPEN_FAILED {
        tw: "無法開啟瀏覽器。",
        cn: "无法打开浏览器。",
        en: "Couldn’t open the browser.",
        ja: "ブラウザーを開けません。",
    }
    UPDATE_NOW {
        tw: "更新",
        cn: "更新",
        en: "Update",
        ja: "アップデート",
    }
    UPDATE_AVAILABLE {
        tw: "可以更新至 {v}",
        cn: "可以更新至 {v}",
        en: "{v} is available",
        ja: "{v} にアップデートできます",
    }
    UPDATE_DOWNLOADING {
        tw: "正在下載更新",
        cn: "正在下载更新",
        en: "Downloading Update",
        ja: "アップデートをダウンロード中",
    }
    UPDATE_PREPARING {
        tw: "正在準備下載…",
        cn: "正在准备下载…",
        en: "Preparing to download…",
        ja: "ダウンロードを準備中…",
    }
    UPDATE_PROGRESS {
        tw: "{a} MB／{b} MB",
        cn: "{a} MB／{b} MB",
        en: "{a} MB of {b} MB",
        ja: "{a} MB／{b} MB",
    }
    UPDATE_STARTING {
        tw: "正在準備安裝",
        cn: "正在准备安装",
        en: "Preparing to Install",
        ja: "インストールを準備中",
    }
    UPDATE_DONE {
        tw: "已更新 Dew",
        cn: "已更新 Dew",
        en: "Dew Has Been Updated",
        ja: "Dew をアップデートしました",
    }
    INSTALLING_TITLE {
        tw: "正在安裝更新",
        cn: "正在安装更新",
        en: "Installing Update",
        ja: "アップデートをインストール中",
    }
    INSTALLING_BODY {
        tw: "完成後會重新開啟 Dew。",
        cn: "完成后会重新打开 Dew。",
        en: "Dew will reopen when it’s finished.",
        ja: "完了後に Dew が再び開きます。",
    }
    UPDATE_FAIL_TITLE {
        tw: "無法更新 Dew",
        cn: "无法更新 Dew",
        en: "Couldn’t Update Dew",
        ja: "Dew をアップデートできません",
    }
    UPDATE_FAIL_NETWORK {
        tw: "無法下載更新。請確認網路連線。",
        cn: "无法下载更新。请确认网络连接。",
        en: "The update couldn’t be downloaded. Check your connection.",
        ja: "ダウンロードできませんでした。ネットワーク接続を確認してください。",
    }
    UPDATE_FAIL_DISK {
        tw: "無法儲存更新檔案。請確認磁碟空間。",
        cn: "无法保存更新文件。请确认磁盘空间。",
        en: "The update couldn’t be saved. Check your disk space.",
        ja: "保存できませんでした。ディスクの空き容量を確認してください。",
    }
    UPDATE_FAIL_UNTRUSTED {
        tw: "無法確認更新的來源，因此未安裝。",
        cn: "无法确认更新的来源，因此未安装。",
        en: "The source of the update couldn’t be verified, so it wasn’t installed.",
        ja: "提供元を確認できないため、インストールしませんでした。",
    }
    UPDATE_FAIL_UPDATING {
        tw: "其他 Dew 視窗正在更新。",
        cn: "其他 Dew 窗口正在更新。",
        en: "Another Dew window is updating.",
        ja: "別の Dew ウインドウがアップデート中です。",
    }
    UPDATE_FAIL_IN_USE {
        tw: "Dew 正在使用中。請結束其他 Dew 視窗和命令列，再試一次。",
        cn: "Dew 正在使用中。请结束其他 Dew 窗口和命令行，再试一次。",
        en: "Dew is in use. Close other Dew windows and command lines, then try again.",
        ja: "Dew は使用中です。ほかのウインドウとコマンドラインを終了してください。",
    }
    UPDATE_FAIL_PERMISSION {
        tw: "未取得系統管理員權限。",
        cn: "未获得管理员权限。",
        en: "Administrator permission wasn’t granted.",
        ja: "管理者の権限を取得できませんでした。",
    }
    UPDATE_FAIL_INSTALL {
        tw: "無法安裝更新。目前的版本沒有變更。",
        cn: "无法安装更新。当前版本没有更改。",
        en: "The update couldn’t be installed. The current version hasn’t changed.",
        ja: "インストールできませんでした。現在のバージョンは変更されていません。",
    }
    UPDATE_FAIL_INCOMPLETE {
        tw: "更新未完成。請從下載頁重新安裝 Dew。",
        cn: "更新未完成。请从下载页重新安装 Dew。",
        en: "The update didn’t finish. Reinstall Dew from the download page.",
        ja: "完了しませんでした。ダウンロードページから再インストールしてください。",
    }
    CANCEL {
        tw: "取消",
        cn: "取消",
        en: "Cancel",
        ja: "キャンセル",
    }
    DISCARD_TITLE {
        tw: "要捨棄變更嗎？",
        cn: "要放弃更改吗？",
        en: "Discard your changes?",
        ja: "変更を破棄しますか？",
    }
    DISCARD_NOTE {
        tw: "離開後無法復原已變更的設定。",
        cn: "离开后无法恢复已更改的设置。",
        en: "Your changes can’t be restored.",
        ja: "移動すると、変更した設定は元に戻せません。",
    }
    DISCARD {
        tw: "捨棄變更",
        cn: "放弃更改",
        en: "Discard Changes",
        ja: "変更を破棄",
    }
    CLOSE {
        tw: "關閉",
        cn: "关闭",
        en: "Close",
        ja: "閉じる",
    }
    RETRY {
        tw: "再試一次",
        cn: "重试",
        en: "Try Again",
        ja: "再試行",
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
    CHANGE_FOLDER {
        tw: "變更資料夾",
        cn: "更改文件夹",
        en: "Change",
        ja: "変更",
    }
    MAIN_MISSING {
        tw: "資料夾中沒有「{p}」。請重新選擇主程式。",
        cn: "文件夹中没有“{p}”。请重新选择主程序。",
        en: "“{p}” isn’t in this folder. Choose the main program again.",
        ja: "「{p}」がありません。メインプログラムを選択し直してください。",
    }
    SOURCE_MISSING {
        tw: "找不到資料夾「{p}」。請選擇 App 目前所在的資料夾。",
        cn: "找不到文件夹“{p}”。请选择应用当前所在的文件夹。",
        en: "The folder “{p}” can’t be found. Choose the folder that contains the app.",
        ja: "フォルダー「{p}」が見つかりません。アプリのあるフォルダーを選択してください。",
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
    FIELD_PATH {
        tw: "加入 PATH 的執行檔",
        cn: "添加到 PATH 的可执行文件",
        en: "Executable to add to PATH",
        ja: "PATH に追加する実行ファイル",
    }
    PATH_NONE {
        tw: "無",
        cn: "无",
        en: "None",
        ja: "なし",
    }
    PATH_HINT {
        tw: "可從終端機執行此檔案和同一資料夾中的其他執行檔。",
        cn: "可从终端运行此文件和同一文件夹中的其他可执行文件。",
        en: "This program and others in the same folder can be run from a terminal.",
        ja: "このファイルと、同じフォルダー内の他の実行ファイルをターミナルから実行できます。",
    }
    FIELD_FILE_TYPES {
        tw: "可開啟的檔案類型",
        cn: "可打开的文件类型",
        en: "File types the app can open",
        ja: "開くことができるファイルの種類",
    }
    FILE_TYPES_EXAMPLE {
        tw: "例如 .haze, .hzt",
        cn: "例如 .haze, .hzt",
        en: "For example, .haze, .hzt",
        ja: "例: .haze, .hzt",
    }
    FILE_TYPES_HINT {
        tw: "其他 App 已開啟此類型的檔案時，不變更使用者的預設 App。",
        cn: "其他应用已打开此类型的文件时，不更改用户的默认应用。",
        en: "If another app already opens a file type, the user’s default app isn’t changed.",
        ja: "別のアプリで開くように設定されている場合、既定のアプリは変更されません。",
    }
    FILE_TYPES_ERR_BAD {
        tw: "「{e}」不是正確的副檔名。",
        cn: "“{e}”不是正确的扩展名。",
        en: "“{e}” isn’t a valid file extension.",
        ja: "「{e}」は正しい拡張子ではありません。",
    }
    FILE_TYPES_ERR_BLOCKED {
        tw: "無法使用「.{e}」，此類型的檔案由系統執行。",
        cn: "无法使用“.{e}”，此类型的文件由系统运行。",
        en: "“.{e}” can’t be used because Windows runs this type of file.",
        ja: "「.{e}」は Windows が実行する種類のファイルのため、使用できません。",
    }
    FILE_TYPES_ERR_DUPLICATE {
        tw: "「.{e}」重複。",
        cn: "“.{e}”重复。",
        en: "“.{e}” is listed more than once.",
        ja: "「.{e}」が重複しています。",
    }
    FILE_TYPES_ERR_MANY {
        tw: "檔案類型最多 {n} 項。",
        cn: "文件类型最多 {n} 项。",
        en: "You can add up to {n} file types.",
        ja: "ファイルの種類は {n} 個まで追加できます。",
    }
    PATH_ERR_MISSING {
        tw: "來源資料夾中沒有此檔案。",
        cn: "源文件夹中没有此文件。",
        en: "This file isn’t in the source folder.",
        ja: "ソースフォルダーにこのファイルがありません。",
    }
    PATH_ERR_UNSAFE {
        tw: "資料夾名稱含有「;」或「%」，無法加入 PATH。",
        cn: "文件夹名称包含“;”或“%”，无法添加到 PATH。",
        en: "A folder name contains “;” or “%”, so it can’t be added to PATH.",
        ja: "フォルダー名に「;」または「%」が含まれているため、PATH に追加できません。",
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
    DESKTOP_SHORTCUT {
        tw: "建立桌面捷徑",
        cn: "创建桌面快捷方式",
        en: "Create a desktop shortcut",
        ja: "デスクトップのショートカットを作成",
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
        tw: "取消製作後才能關閉。",
        cn: "取消制作后才能关闭。",
        en: "Cancel the creation before closing this window.",
        ja: "作成をキャンセルしてから閉じてください。",
    }
    COPY {
        tw: "複製",
        cn: "复制",
        en: "Copy",
        ja: "コピー",
    }
    COPIED {
        tw: "已複製",
        cn: "已复制",
        en: "Copied",
        ja: "コピーしました",
    }
    REQUIRED {
        tw: "必填",
        cn: "必填",
        en: "Required",
        ja: "必須",
    }
    CANCELING {
        tw: "正在取消…",
        cn: "正在取消…",
        en: "Canceling…",
        ja: "キャンセルしています…",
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
        en: "Files: {count} ({size})",
        ja: "{count} ファイル（{size}）",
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
        tw: "無法以此版本號比較新舊。安裝時一律視為更新。",
        cn: "无法使用此版本号比较新旧。安装时一律视为更新。",
        en: "Can’t compare versions. Always installs as an update.",
        ja: "新旧を比較できないため、常に更新として扱われます。",
    }
    CONFLICT_HINT {
        tw: "安裝資料夾已被其他程式使用時，改安裝到此資料夾。\n未填寫時使用「{p}」。",
        cn: "安装文件夹已被其他程序使用时，改为安装到此文件夹。\n未填写时使用“{p}”。",
        en: "Used when the install folder belongs to another program.\nIf left blank, “{p}” is used.",
        ja: "インストール先に別のプログラムがある場合に使用します。\n未入力の場合は「{p}」を使用します。",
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
    STAGE_TITLE {
        tw: "安裝畫面",
        cn: "安装界面",
        en: "Installer",
        ja: "インストール画面",
    }
    TAB_APP {
        tw: "程式",
        cn: "程序",
        en: "App",
        ja: "アプリ",
    }
    STAGE_PREVIEW {
        tw: "預覽",
        cn: "预览",
        en: "Preview",
        ja: "プレビュー",
    }
    STAGE_BACKGROUND {
        tw: "背景圖",
        cn: "背景图",
        en: "Background",
        ja: "背景画像",
    }
    STAGE_DARK {
        tw: "深色模式的背景圖",
        cn: "深色模式的背景图",
        en: "Background in dark mode",
        ja: "ダークモードの背景画像",
    }
    STAGE_ASPECT {
        tw: "視窗比例",
        cn: "窗口比例",
        en: "Window aspect ratio",
        ja: "ウィンドウの縦横比",
    }
    STAGE_ARROW {
        tw: "箭頭",
        cn: "箭头",
        en: "Arrow",
        ja: "矢印",
    }
    STAGE_UNINSTALL {
        tw: "解除安裝畫面的背景圖",
        cn: "卸载界面的背景图",
        en: "Uninstaller background",
        ja: "アンインストールの背景画像",
    }
    STAGE_UNINSTALL_SAME {
        tw: "與安裝畫面相同",
        cn: "与安装界面相同",
        en: "Same as installer",
        ja: "インストールと同じ",
    }
    STAGE_VIEW_INSTALL {
        tw: "安裝",
        cn: "安装",
        en: "Installer",
        ja: "インストール",
    }
    STAGE_VIEW_UNINSTALL {
        tw: "解除安裝",
        cn: "卸载",
        en: "Uninstaller",
        ja: "アンインストール",
    }
    STAGE_LIGHT {
        tw: "淺色",
        cn: "浅色",
        en: "Light",
        ja: "ライト",
    }
    STAGE_NIGHT {
        tw: "深色",
        cn: "深色",
        en: "Dark",
        ja: "ダーク",
    }
    STAGE_NONE {
        tw: "無",
        cn: "无",
        en: "None",
        ja: "なし",
    }
    STAGE_SAME {
        tw: "與背景圖相同",
        cn: "与背景图相同",
        en: "Same as background",
        ja: "背景画像と同じ",
    }
    STAGE_PICK {
        tw: "選擇圖片…",
        cn: "选择图片…",
        en: "Choose Image…",
        ja: "画像を選択…",
    }
    STAGE_ARROW_DEFAULT {
        tw: "預設樣式",
        cn: "默认样式",
        en: "Default",
        ja: "標準",
    }
    STAGE_ARROW_HIDDEN {
        tw: "不顯示",
        cn: "不显示",
        en: "Hidden",
        ja: "表示しない",
    }
    STAGE_DROP_HINT {
        tw: "也可以將圖片拖到此視窗。",
        cn: "也可以将图片拖到此窗口。",
        en: "You can also drag an image to this window.",
        ja: "画像をこのウィンドウにドラッグすることもできます。",
    }
    STAGE_DRAW_FAILED {
        tw: "無法顯示預覽。",
        cn: "无法显示预览。",
        en: "The preview couldn’t be displayed.",
        ja: "プレビューを表示できませんでした。",
    }
    DLG_PICTURE {
        tw: "選擇圖片",
        cn: "选择图片",
        en: "Choose an Image",
        ja: "画像の選択",
    }
    TYPE_PICTURE {
        tw: "PNG 和 JPEG 圖片",
        cn: "PNG 和 JPEG 图片",
        en: "PNG and JPEG images",
        ja: "PNG・JPEG 画像",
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
