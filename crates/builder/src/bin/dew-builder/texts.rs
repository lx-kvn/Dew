//! 命令列自己的文字（四種語言）。內容照任務單 128 第 2 節的表格。

ui::texts! {
    USE_NO_COMMAND {
        tw: "未指定命令。",
        cn: "未指定命令。",
        en: "No command was specified.",
        ja: "コマンドが指定されていません。",
    }
    USE_UNKNOWN_COMMAND {
        tw: "無法辨識命令「{c}」。",
        cn: "无法识别命令“{c}”。",
        en: "Unknown command \"{c}\".",
        ja: "コマンド「{c}」を認識できません。",
    }
    USE_UNKNOWN_OPTION {
        tw: "無法辨識選項「{o}」。",
        cn: "无法识别选项“{o}”。",
        en: "Unknown option \"{o}\".",
        ja: "オプション「{o}」を認識できません。",
    }
    USE_VALUE {
        tw: "{o} 需要指定值。",
        cn: "{o} 需要指定值。",
        en: "{o} requires a value.",
        ja: "{o} には値を指定してください。",
    }
    USE_REPEAT {
        tw: "{o} 只能指定一次。",
        cn: "{o} 只能指定一次。",
        en: "{o} can only be specified once.",
        ja: "{o} は 1 回だけ指定できます。",
    }
    USE_SCOPE {
        tw: "--scope 只能是 user 或 machine。",
        cn: "--scope 只能是 user 或 machine。",
        en: "--scope must be user or machine.",
        ja: "--scope には user または machine を指定してください。",
    }
    USE_NEEDS_BACKGROUND {
        tw: "{o} 必須和 --background 一起使用。",
        cn: "{o} 必须与 --background 一起使用。",
        en: "{o} can only be used with --background.",
        ja: "{o} は --background と一緒に指定してください。",
    }
    USE_ARROW_CONFLICT {
        tw: "--arrow 和 --no-arrow 不能同時使用。",
        cn: "--arrow 和 --no-arrow 不能同时使用。",
        en: "--arrow and --no-arrow can't be used together.",
        ja: "--arrow と --no-arrow は同時に指定できません。",
    }
    USE_UNINSTALL_BACKGROUND_CONFLICT {
        tw: "--uninstall-background 和 --no-uninstall-background 不能同時使用。",
        cn: "--uninstall-background 和 --no-uninstall-background 不能同时使用。",
        en: "--uninstall-background and --no-uninstall-background can't be used together.",
        ja: "--uninstall-background と --no-uninstall-background は同時に指定できません。",
    }
    USE_ASPECT {
        tw: "--aspect 只能是 10:7、16:9、4:3、1:1 或 3:4。",
        cn: "--aspect 只能是 10:7、16:9、4:3、1:1 或 3:4。",
        en: "--aspect must be 10:7, 16:9, 4:3, 1:1, or 3:4.",
        ja: "--aspect には 10:7、16:9、4:3、1:1、3:4 のいずれかを指定してください。",
    }
    USE_LANG {
        tw: "--lang 只能是 zh-TW、zh-CN、en 或 ja。",
        cn: "--lang 只能是 zh-TW、zh-CN、en 或 ja。",
        en: "--lang must be zh-TW, zh-CN, en, or ja.",
        ja: "--lang には zh-TW、zh-CN、en、ja のいずれかを指定してください。",
    }
    USE_FILE_TYPE_EMPTY {
        tw: "副檔名不能是空的。",
        cn: "文件扩展名不能为空。",
        en: "A file extension can't be empty.",
        ja: "拡張子を空にできません。",
    }
    USE_FILE_TYPE_TOO_LONG {
        tw: "副檔名「{e}」太長。",
        cn: "文件扩展名“{e}”太长。",
        en: "The file extension \"{e}\" is too long.",
        ja: "拡張子「{e}」が長すぎます。",
    }
    USE_FILE_TYPE_BAD_EXT {
        tw: "副檔名「{e}」不正確。只能使用英文字母、數字、-、_ 和 +。",
        cn: "文件扩展名“{e}”不正确。只能使用英文字母、数字、-、_ 和 +。",
        en: "The file extension \"{e}\" isn't valid. Use only English letters, numbers, -, _, and +.",
        ja: "拡張子「{e}」が正しくありません。英字、数字、-、_、+ のみ使用できます。",
    }
    USE_FILE_TYPE_BLOCKED {
        tw: "副檔名「.{e}」不能設定為檔案類型。",
        cn: "文件扩展名“.{e}”不能设置为文件类型。",
        en: "The file extension \".{e}\" can't be used as a file type.",
        ja: "拡張子「.{e}」はファイルの種類として指定できません。",
    }
    USE_FILE_TYPE_DUPLICATE {
        tw: "副檔名「.{e}」重複了。",
        cn: "文件扩展名“.{e}”重复了。",
        en: "The file extension \".{e}\" was specified more than once.",
        ja: "拡張子「.{e}」が重複しています。",
    }
    USE_FILE_TYPE_BAD_NAME {
        tw: "副檔名「.{e}」的類型名稱不正確。",
        cn: "文件扩展名“.{e}”的类型名称不正确。",
        en: "The type name for the file extension \".{e}\" isn't valid.",
        ja: "拡張子「.{e}」の種類の名前が正しくありません。",
    }
    USE_FILE_TYPE_TOO_MANY {
        tw: "檔案類型最多 {n} 項。",
        cn: "文件类型最多 {n} 项。",
        en: "At most {n} file types can be specified.",
        ja: "ファイルの種類は {n} 個までです。",
    }
    USE_ONE_SOURCE {
        tw: "請指定一個來源資料夾。",
        cn: "请指定一个源文件夹。",
        en: "Specify exactly one source folder.",
        ja: "ソースフォルダーを 1 つ指定してください。",
    }
    USE_ONE_CONFIG {
        tw: "請指定一個設定檔。",
        cn: "请指定一个配置文件。",
        en: "Specify exactly one configuration file.",
        ja: "設定ファイルを 1 つ指定してください。",
    }
    USE_INIT_OUT {
        tw: "請以 -o 指定設定檔的儲存位置。",
        cn: "请使用 -o 指定配置文件的保存位置。",
        en: "Use -o to specify where to save the configuration file.",
        ja: "-o で設定ファイルの保存先を指定してください。",
    }
    USE_HINT {
        tw: "執行 dew --help 可查看用法。",
        cn: "运行 dew --help 可查看用法。",
        en: "Run dew --help for usage information.",
        ja: "使い方を確認するには dew --help を実行してください。",
    }
    CONFIG_EXISTS {
        tw: "設定檔「{p}」已存在，未覆寫。請刪除該檔案，或指定其他位置。",
        cn: "配置文件“{p}”已存在，未覆盖。请删除该文件，或指定其他位置。",
        en: "The configuration file \"{p}\" already exists and wasn't overwritten. Delete it or specify another location.",
        ja: "設定ファイル「{p}」は既に存在するため、上書きしませんでした。ファイルを削除するか、別の場所を指定してください。",
    }
    MAIN_NOT_FOUND {
        tw: "來源資料夾中找不到主程式「{p}」。",
        cn: "源文件夹中找不到主程序“{p}”。",
        en: "The main program \"{p}\" wasn't found in the source folder.",
        ja: "ソースフォルダー内にメインプログラム「{p}」が見つかりません。",
    }
    NO_EXE {
        tw: "來源資料夾中找不到 .exe 檔案。請以 --main 指定主程式。",
        cn: "源文件夹中找不到 .exe 文件。请使用 --main 指定主程序。",
        en: "No .exe file was found in the source folder. Use --main to specify the main program.",
        ja: "ソースフォルダー内に .exe ファイルが見つかりません。--main でメインプログラムを指定してください。",
    }
    NO_ID {
        tw: "無法從名稱產生可讀 ID。請以 --id 指定。例如：--id com.yourname.app",
        cn: "无法从名称生成可读 ID。请使用 --id 指定。例如：--id com.yourname.app",
        en: "An app ID couldn't be created from the name. Use --id to specify one. Example: --id com.yourname.app",
        ja: "名前からアプリ ID を作成できませんでした。--id で指定してください。例: --id com.yourname.app",
    }
    FOLDER_FALLBACK {
        tw: "無法從名稱產生安裝資料夾名稱，已改用「{p}」。若要變更，請以 --folder 指定。",
        cn: "无法从名称生成安装文件夹名称，已改用“{p}”。若要更改，请使用 --folder 指定。",
        en: "An install folder name couldn't be created from the app name, so \"{p}\" was used. Use --folder to change it.",
        ja: "名前からインストール先のフォルダー名を作成できなかったため、「{p}」を使用します。変更するには --folder を使用してください。",
    }
    INIT_DONE {
        tw: "已儲存設定檔「{p}」。",
        cn: "已保存配置文件“{p}”。",
        en: "The configuration file \"{p}\" was saved.",
        ja: "設定ファイル「{p}」を保存しました。",
    }
    ID_NOTE {
        tw: "之後的每個版本都要使用相同的可讀 ID，否則會視為不同的 App。",
        cn: "后续每个版本都要使用相同的可读 ID，否则将视为不同的应用。",
        en: "Use the same app ID for all future versions. A version with a different ID is treated as a different app.",
        ja: "以降のすべてのバージョンで同じアプリ ID を使用してください。異なる場合は別のアプリとして扱われます。",
    }
    FIELD {
        tw: "{k}：{v}",
        cn: "{k}：{v}",
        en: "{k}: {v}",
        ja: "{k}: {v}",
    }
    K_ID {
        tw: "可讀 ID",
        cn: "可读 ID",
        en: "App ID",
        ja: "アプリ ID",
    }
    K_NAME {
        tw: "名稱",
        cn: "名称",
        en: "Name",
        ja: "名前",
    }
    K_PUBLISHER {
        tw: "發行者",
        cn: "发布者",
        en: "Publisher",
        ja: "発行元",
    }
    K_FOLDER {
        tw: "安裝資料夾",
        cn: "安装文件夹",
        en: "Install folder",
        ja: "インストール先のフォルダー",
    }
    K_CONFLICT {
        tw: "備用資料夾名稱",
        cn: "备用文件夹名称",
        en: "Alternative folder name",
        ja: "代わりのフォルダー名",
    }
    K_MAIN {
        tw: "主程式",
        cn: "主程序",
        en: "Main program",
        ja: "メインプログラム",
    }
    K_PATH_EXE {
        tw: "加入 PATH 的執行檔",
        cn: "添加到 PATH 的可执行文件",
        en: "Executable added to PATH",
        ja: "PATH に追加する実行ファイル",
    }
    K_DESKTOP {
        tw: "桌面捷徑",
        cn: "桌面快捷方式",
        en: "Desktop shortcut",
        ja: "デスクトップのショートカット",
    }
    K_FILE_TYPES {
        tw: "檔案類型",
        cn: "文件类型",
        en: "File types",
        ja: "ファイルの種類",
    }
    K_SCOPE {
        tw: "安裝範圍",
        cn: "安装范围",
        en: "Install scope",
        ja: "インストールの対象",
    }
    K_ICON {
        tw: "圖示",
        cn: "图标",
        en: "Icon",
        ja: "アイコン",
    }
    K_ROUND {
        tw: "圓角",
        cn: "圆角",
        en: "Rounded corners",
        ja: "角丸",
    }
    K_BACKGROUND {
        tw: "背景圖",
        cn: "背景图片",
        en: "Background image",
        ja: "背景画像",
    }
    K_BACKGROUND_DARK {
        tw: "深色模式的背景圖",
        cn: "深色模式的背景图片",
        en: "Background image for dark mode",
        ja: "ダークモードの背景画像",
    }
    K_UNINSTALL_BACKGROUND {
        tw: "解除安裝畫面的背景圖",
        cn: "卸载界面的背景图片",
        en: "Uninstaller background image",
        ja: "アンインストール画面の背景画像",
    }
    K_ASPECT {
        tw: "視窗比例",
        cn: "窗口比例",
        en: "Window aspect ratio",
        ja: "ウィンドウの縦横比",
    }
    K_ARROW {
        tw: "箭頭",
        cn: "箭头",
        en: "Arrow",
        ja: "矢印",
    }
    V_HIDDEN {
        tw: "不顯示",
        cn: "不显示",
        en: "Hidden",
        ja: "非表示",
    }
    K_SOURCE {
        tw: "來源資料夾",
        cn: "源文件夹",
        en: "Source folder",
        ja: "ソースフォルダー",
    }
    V_USER {
        tw: "目前使用者",
        cn: "当前用户",
        en: "Current user",
        ja: "現在のユーザー",
    }
    V_USER_LOCKED {
        tw: "目前使用者（安裝時無法變更）",
        cn: "当前用户（安装时无法更改）",
        en: "Current user (can't be changed during installation)",
        ja: "現在のユーザー（インストール時の変更不可）",
    }
    V_MACHINE {
        tw: "此電腦的所有使用者",
        cn: "此电脑的所有用户",
        en: "All users of this PC",
        ja: "この PC のすべてのユーザー",
    }
    V_MACHINE_LOCKED {
        tw: "此電腦的所有使用者（安裝時無法變更）",
        cn: "此电脑的所有用户（安装时无法更改）",
        en: "All users of this PC (can't be changed during installation)",
        ja: "この PC のすべてのユーザー（インストール時の変更不可）",
    }
    V_NONE {
        tw: "無",
        cn: "无",
        en: "None",
        ja: "なし",
    }
    V_FROM_MAIN {
        tw: "使用主程式圖示",
        cn: "使用主程序图标",
        en: "From the main program",
        ja: "メインプログラムのアイコン",
    }
    V_ON {
        tw: "開啟",
        cn: "开启",
        en: "On",
        ja: "オン",
    }
    VERSION_MISSING {
        tw: "無法讀取主程式「{p}」的版本。請以 --version 指定。",
        cn: "无法读取主程序“{p}”的版本。请使用 --version 指定。",
        en: "The version of the main program \"{p}\" couldn't be read. Use --version to specify it.",
        ja: "メインプログラム「{p}」のバージョンを読み取れませんでした。--version で指定してください。",
    }
    VERSION_NOT_COMPARABLE {
        tw: "無法比較版本號 {v} 的新舊。安裝時一律視為更新。",
        cn: "无法比较版本号 {v} 的新旧。安装时一律视为更新。",
        en: "Version {v} can't be compared with other versions. Installing it is always treated as an update.",
        ja: "バージョン {v} では新旧を比較できないため、常に更新として扱われます。",
    }
    STUB_MISSING {
        tw: "找不到 stub.exe。請以 --stub 指定位置。",
        cn: "找不到 stub.exe。请使用 --stub 指定位置。",
        en: "stub.exe wasn't found. Use --stub to specify its location.",
        ja: "stub.exe が見つかりません。--stub で場所を指定してください。",
    }
    STUB_UNREADABLE {
        tw: "無法讀取 --stub 指定的檔案「{p}」。",
        cn: "无法读取 --stub 指定的文件“{p}”。",
        en: "The file \"{p}\" specified by --stub couldn't be read.",
        ja: "--stub で指定されたファイル「{p}」を読み込めませんでした。",
    }
    BUILDING {
        tw: "正在製作「{n}」{v} 的安裝檔…",
        cn: "正在制作“{n}”{v} 的安装包…",
        en: "Creating the installer for \"{n}\" {v}...",
        ja: "「{n}」{v} のインストーラーを作成しています…",
    }
    PROGRESS {
        tw: "已完成 {pct}%",
        cn: "已完成 {pct}%",
        en: "{pct}% complete",
        ja: "{pct}% 完了",
    }
    NO_ICON {
        tw: "沒有可用的圖示。安裝檔會使用預設圖示。",
        cn: "没有可用的图标。安装包将使用默认图标。",
        en: "No icon is available. The installer will use a default icon.",
        ja: "使用できるアイコンがありません。インストーラーでは既定のアイコンが使用されます。",
    }
    BUILD_DONE {
        tw: "已製作安裝檔「{p}」。",
        cn: "已制作安装包“{p}”。",
        en: "The installer \"{p}\" was created.",
        ja: "インストーラー「{p}」を作成しました。",
    }
    STATS {
        tw: "檔案數：{count}，安裝檔大小：{size}",
        cn: "文件数：{count}，安装包大小：{size}",
        en: "Files: {count}, installer size: {size}",
        ja: "ファイル数: {count}、インストーラーのサイズ: {size}",
    }
    ERROR {
        tw: "錯誤：{m}",
        cn: "错误：{m}",
        en: "Error: {m}",
        ja: "エラー: {m}",
    }
    WARNING {
        tw: "警告：{m}",
        cn: "警告：{m}",
        en: "Warning: {m}",
        ja: "警告: {m}",
    }
    DETAILS {
        tw: "詳細資料：{m}",
        cn: "详细信息：{m}",
        en: "Details: {m}",
        ja: "詳細: {m}",
    }
    H_USAGE {
        tw: "用法",
        cn: "用法",
        en: "Usage",
        ja: "使い方",
    }
    H_OPTIONS {
        tw: "選項",
        cn: "选项",
        en: "options",
        ja: "オプション",
    }
    H_INIT {
        tw: "從來源資料夾建立設定檔。不會覆寫已存在的檔案。",
        cn: "从源文件夹创建配置文件。不会覆盖已存在的文件。",
        en: "Create a configuration file from a source folder. Existing files aren't overwritten.",
        ja: "ソースフォルダーから設定ファイルを作成します。既存のファイルは上書きしません。",
    }
    H_INIT_OUT {
        tw: "設定檔的儲存位置（必須指定）",
        cn: "配置文件的保存位置（必须指定）",
        en: "Where to save the configuration file (required)",
        ja: "設定ファイルの保存先（必須）",
    }
    H_ID {
        tw: "可讀 ID，例如 com.yourname.app",
        cn: "可读 ID，例如 com.yourname.app",
        en: "App ID, such as com.yourname.app",
        ja: "アプリ ID（例: com.yourname.app）",
    }
    H_NAME {
        tw: "名稱",
        cn: "名称",
        en: "Name",
        ja: "名前",
    }
    H_PUBLISHER {
        tw: "發行者",
        cn: "发布者",
        en: "Publisher",
        ja: "発行元",
    }
    H_MAIN {
        tw: "主程式在來源資料夾中的相對路徑",
        cn: "主程序在源文件夹中的相对路径",
        en: "Path to the main program, relative to the source folder",
        ja: "メインプログラムのパス（ソースフォルダーからの相対パス）",
    }
    H_PATH_EXE {
        tw: "將此執行檔所在的資料夾加入 PATH。以相對於來源資料夾的路徑指定",
        cn: "将此可执行文件所在的文件夹添加到 PATH。使用相对于源文件夹的路径指定",
        en: "Add the folder containing this executable to PATH. Specify a path relative to the source folder",
        ja: "この実行ファイルがあるフォルダーを PATH に追加。ソースフォルダーからの相対パスで指定",
    }
    H_DESKTOP {
        tw: "安裝時不建立桌面捷徑",
        cn: "安装时不创建桌面快捷方式",
        en: "Do not create a desktop shortcut during installation",
        ja: "インストール時にデスクトップのショートカットを作成しない",
    }
    H_FILE_TYPE {
        tw: "App 可以開啟的檔案類型，可重複使用",
        cn: "App 可以打开的文件类型，可重复使用",
        en: "A file type the app can open; can be repeated",
        ja: "App で開けるファイルの種類（複数回指定可）",
    }
    H_ICON {
        tw: "PNG 格式的圖示。未指定時使用主程式圖示",
        cn: "PNG 格式的图标。未指定时使用主程序图标",
        en: "Icon in PNG format. Default: the main program's icon",
        ja: "PNG 形式のアイコン。省略時はメインプログラムのアイコンを使用",
    }
    H_ROUND {
        tw: "為圖示套用圓角",
        cn: "为图标应用圆角",
        en: "Round the corners of the icon",
        ja: "アイコンを角丸にする",
    }
    H_BACKGROUND {
        tw: "安裝畫面的背景圖（PNG 或 JPEG）",
        cn: "安装界面的背景图片（PNG 或 JPEG）",
        en: "Background image for the installer window (PNG or JPEG)",
        ja: "インストール画面の背景画像（PNG または JPEG）",
    }
    H_BACKGROUND_DARK {
        tw: "深色模式使用的背景圖",
        cn: "深色模式使用的背景图片",
        en: "Background image for dark mode",
        ja: "ダークモードで使用する背景画像",
    }
    H_UNINSTALL_BACKGROUND {
        tw: "解除安裝畫面的背景圖。未指定時與安裝畫面相同",
        cn: "卸载界面的背景图片。未指定时与安装界面相同",
        en: "Background image for the uninstaller window. Defaults to the installer background",
        ja: "アンインストール画面の背景画像。省略するとインストール画面と同じ画像を使用",
    }
    H_NO_UNINSTALL_BACKGROUND {
        tw: "解除安裝畫面不使用背景圖",
        cn: "卸载界面不使用背景图片",
        en: "Don't use a background image in the uninstaller window",
        ja: "アンインストール画面で背景画像を使用しない",
    }
    H_ASPECT {
        tw: "視窗比例：10:7、16:9、4:3、1:1 或 3:4。未指定時選擇最接近背景圖的比例",
        cn: "窗口比例：10:7、16:9、4:3、1:1 或 3:4。未指定时选择最接近背景图片的比例",
        en: "Window aspect ratio: 10:7, 16:9, 4:3, 1:1, or 3:4. Defaults to the closest match for the background image",
        ja: "ウィンドウの縦横比: 10:7、16:9、4:3、1:1、3:4。省略すると背景画像に最も近い比率を使用",
    }
    H_ARROW {
        tw: "自訂的箭頭圖片",
        cn: "自定义的箭头图片",
        en: "Custom arrow image",
        ja: "独自の矢印の画像",
    }
    H_NO_ARROW {
        tw: "不顯示箭頭",
        cn: "不显示箭头",
        en: "Hide the arrow",
        ja: "矢印を表示しない",
    }
    H_FOLDER {
        tw: "安裝資料夾名稱",
        cn: "安装文件夹名称",
        en: "Install folder name",
        ja: "インストール先のフォルダー名",
    }
    H_CONFLICT {
        tw: "安裝資料夾已被其他程式使用時的備用資料夾名稱",
        cn: "安装文件夹已被其他程序使用时的备用文件夹名称",
        en: "Alternative folder name if the install folder is already in use by another program",
        ja: "インストール先が別のプログラムで使用されている場合の代わりのフォルダー名",
    }
    H_SCOPE {
        tw: "安裝範圍。user 是目前使用者（預設），machine 是此電腦的所有使用者",
        cn: "安装范围。user 为当前用户（默认），machine 为此电脑的所有用户",
        en: "Install scope: user for the current user (default), machine for all users of this PC",
        ja: "インストールの対象。user は現在のユーザー（既定）、machine はこの PC のすべてのユーザー",
    }
    H_LOCK {
        tw: "不允許在安裝時變更安裝範圍",
        cn: "不允许在安装时更改安装范围",
        en: "Don't allow changing the install scope during installation",
        ja: "インストール時に対象ユーザーの変更を許可しない",
    }
    H_BUILD {
        tw: "使用設定檔製作安裝檔。",
        cn: "使用配置文件制作安装包。",
        en: "Create an installer from a configuration file.",
        ja: "設定ファイルからインストーラーを作成します。",
    }
    H_SOURCE {
        tw: "來源資料夾。未指定時使用設定檔中的資料夾",
        cn: "源文件夹。未指定时使用配置文件中的文件夹",
        en: "Source folder. Default: the folder in the configuration file",
        ja: "ソースフォルダー。省略時は設定ファイル内のフォルダーを使用",
    }
    H_VERSION {
        tw: "版本。未指定時使用主程式的版本",
        cn: "版本。未指定时使用主程序的版本",
        en: "Version. Default: the main program's version",
        ja: "バージョン。省略時はメインプログラムのバージョンを使用",
    }
    H_BUILD_OUT {
        tw: "安裝檔的儲存位置。未指定時儲存在設定檔所在的資料夾",
        cn: "安装包的保存位置。未指定时保存在配置文件所在的文件夹",
        en: "Where to save the installer. Default: the folder containing the configuration file",
        ja: "インストーラーの保存先。省略時は設定ファイルと同じフォルダーに保存",
    }
    H_STUB {
        tw: "用來替代內建 stub.exe 的檔案。一般不需要指定",
        cn: "用于替代内置 stub.exe 的文件。一般无需指定",
        en: "Replacement for the built-in stub.exe. Usually not needed",
        ja: "内蔵の stub.exe の代わりに使用するファイル。通常は指定不要",
    }
    H_COMMON {
        tw: "共用選項",
        cn: "通用选项",
        en: "Common options",
        ja: "共通オプション",
    }
    H_LANG {
        tw: "訊息的語言。未指定時使用 Windows 的顯示語言",
        cn: "消息的语言。未指定时使用 Windows 的显示语言",
        en: "Message language. Default: Windows display language",
        ja: "メッセージの言語。省略時は Windows の表示言語を使用",
    }
    H_HELP {
        tw: "顯示這份說明",
        cn: "显示此说明",
        en: "Show this help",
        ja: "このヘルプを表示",
    }
    H_EXIT {
        tw: "結束代碼",
        cn: "退出代码",
        en: "Exit codes",
        ja: "終了コード",
    }
    H_EXIT_0 {
        tw: "成功",
        cn: "成功",
        en: "Success",
        ja: "成功",
    }
    H_EXIT_1 {
        tw: "作業失敗",
        cn: "操作失败",
        en: "Operation failed",
        ja: "処理に失敗",
    }
    H_EXIT_2 {
        tw: "命令或選項不正確",
        cn: "命令或选项不正确",
        en: "Invalid command or option",
        ja: "コマンドまたはオプションが正しくない",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ui::i18n::Lang;

    #[test]
    fn 翻譯表沒有問題() {
        let found = ui::i18n::problems(ALL);
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn 英文只有_ascii() {
        for (name, text) in ALL {
            assert!(text.get(Lang::En).is_ascii(), "{name}");
        }
    }
}
