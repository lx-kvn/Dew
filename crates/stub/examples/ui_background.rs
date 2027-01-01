//! 視窗比例和背景圖的範例程式（ADR-0023）。
//!
//! ```text
//! cargo run --release --example ui_background -p stub -- [--aspect 10:7|16:9|4:3|1:1|3:4] [--image <檔案>] [--dark-image <檔案>] [--arrow <PNG 檔> | --no-arrow] [--upgrade | --downgrade] [--uninstall [--kept]] [--dark | --light] [--lang zh-TW|zh-CN|en|ja] [--fail] [--frame-log <檔案>]
//! cargo run --release --example ui_background -p stub -- --shots <輸出資料夾> --images <圖片資料夾> [--arrows <箭頭資料夾>] [--icon <App 圖示的 PNG>] [--lang <語言>] [--uninstall]
//! ```
//!
//! 第一種用法開啟真正的安裝視窗。拖曳之後在約 3 秒內回報進度，再顯示完成頁，`--fail` 時顯示
//! 失敗頁。這支程式不寫任何檔案（`--frame-log` 的紀錄除外），按鈕也不會啟動程式或開啟
//! 檔案總管。
//!
//! 加上 `--uninstall` 時開啟解除安裝畫面。拖曳並等待復原的時間結束之後，在約 3 秒內回報進度，
//! 再顯示沒有保留檔案的完成頁。`--kept` 時完成頁列出四個保留的檔案，按下「移到資源回收筒」
//! 之後回報全部成功。`--fail` 時顯示失敗頁。這時同樣不寫入、移動或刪除任何檔案。
//!
//! 第二種用法對每一種比例和資料夾裡的每一張圖片拍截圖，不開啟視窗。箭頭資料夾裡的
//! `right.png` 用在左右排列，`down.png` 用在上下排列。加上 `--uninstall` 時改拍解除安裝的
//! 各個畫面。

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use stub::busy::{BusyApp, BusyKind};
use stub::item::Item;
use stub::ui::{
    AppIcon, Arrow, Aspect, Background, Cause, InstallKind, Lang, Location, LocationReason, Mode,
    Notifier, Outcome, Recycled, RunOptions, Scene, ScopeOption, ScopeTarget, Screen, Shooter,
    Worker, run_with,
};

const USAGE: &str = "用法：ui_background [--aspect 10:7|16:9|4:3|1:1|3:4] [--image <檔案>] \
                     [--dark-image <檔案>] [--dark | --light] [--lang <zh-TW|zh-CN|en|ja>] \
                     [--fail] [--frame-log <檔案>] \
                     [--arrow <PNG 檔> | --no-arrow] [--upgrade | --downgrade] [--uninstall [--kept]]\n      \
                     ui_background --shots <輸出資料夾> --images <圖片資料夾> [--arrows <箭頭資料夾>] \
                     [--icon <PNG>] [--lang <語言>] [--uninstall]";

/// 不做任何事的 `Worker`，只回報假的進度和結果。更換安裝位置使用假的規則，只讀取資料夾。
struct Pretend {
    fail: bool,
    /// 是否勾選了供所有使用者使用。
    machine: bool,
    /// 開啟的是不是解除安裝畫面。
    uninstall: bool,
    /// 解除安裝完成時有沒有保留的檔案。
    kept: bool,
    /// 上一次建議的位置。
    suggested: Option<String>,
}

impl Pretend {
    /// 不能使用。`drive` 是建議位置所在的磁碟機，只有勾選所有使用者時才附上建議。
    fn refuse(&mut self, reason: LocationReason, drive: Option<char>) -> Location {
        self.suggested = drive
            .filter(|_| self.machine)
            .map(|d| format!("{d}:\\Program Files\\Haze"));
        Location::Refused {
            reason,
            suggested: self.suggested.clone(),
        }
    }
}

/// 路徑開頭的磁碟機代號。
fn drive_of(path: &Path) -> Option<char> {
    let text = path.to_string_lossy();
    let mut chars = text.chars();
    let drive = chars.next().filter(char::is_ascii_alphabetic)?;
    (chars.next() == Some(':')).then(|| drive.to_ascii_uppercase())
}

impl Worker for Pretend {
    fn start(&mut self, notify: Notifier) {
        let fail = self.fail;
        let machine = self.machine;
        let (uninstall, kept) = (self.uninstall, self.kept);
        std::thread::spawn(move || {
            // 所有使用者範圍先結束等待系統管理員權限的狀態
            if machine {
                notify.foreground();
            }
            for step in 1..=30 {
                std::thread::sleep(Duration::from_millis(100));
                notify.progress(step as f32 / 30.0);
            }
            notify.done(if uninstall {
                if fail {
                    Outcome::UninstallFailed { removed: false }
                } else {
                    uninstalled(if kept { 4 } else { 0 })
                }
            } else if fail {
                Outcome::InstallRolledBack(Cause::DiskFull)
            } else {
                Outcome::Installed {
                    kept: vec![],
                    left_behind: false,
                    desktop_shortcut: true,
                }
            });
        });
    }

    fn set_desktop_shortcut(&mut self, present: bool, notify: Notifier) {
        notify.desktop_shortcut(Some(present));
    }

    /// 不移動任何檔案，只回報四個保留的檔案全部移走。
    fn recycle_kept(&mut self, notify: Notifier) {
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            notify.recycled(Some(all_recycled()));
        });
    }

    fn set_scope(&mut self, machine: bool) {
        self.machine = machine;
        self.suggested = None;
    }

    fn choose_location(&mut self, picked: &Path) -> Location {
        self.suggested = None;
        if picked.to_string_lossy().starts_with(r"\\") {
            return self.refuse(LocationReason::Drive, None);
        }
        let drive = drive_of(picked);
        if picked.parent().is_none() {
            return self.refuse(LocationReason::DriveRoot, drive);
        }
        let named = picked
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("Haze"));
        let target = if named {
            picked.to_path_buf()
        } else {
            picked.join("Haze")
        };
        let occupied = match std::fs::read_dir(&target) {
            Ok(mut entries) => entries.next().is_some(),
            // 同名的檔案，或讀不到內容的資料夾
            Err(_) => target.exists(),
        };
        if occupied {
            return self.refuse(LocationReason::Occupied("Haze".into()), None);
        }
        // 第一層是磁碟機，第二層是根目錄，第三層是資料夾
        let in_program_files = target
            .components()
            .nth(2)
            .is_some_and(|c| c.as_os_str().eq_ignore_ascii_case("Program Files"));
        if self.machine && !in_program_files {
            return self.refuse(LocationReason::Shared, drive);
        }
        Location::Ready(target.display().to_string())
    }

    fn use_suggested(&mut self) -> Location {
        match self.suggested.take() {
            Some(path) => Location::Ready(path),
            None => self.refuse(LocationReason::Other, None),
        }
    }
}

fn screen(lang: Lang, aspect: Aspect, background: Option<Background>) -> Screen {
    Screen {
        mode: Mode::Install,
        lang,
        name: "Haze".into(),
        version: "0.2.0".into(),
        install_path: "C:\\Users\\x\\AppData\\Local\\Programs\\Haze".into(),
        icon: AppIcon::Stock,
        already_installed: false,
        kind: InstallKind::Fresh,
        new_version: "0.2.0".into(),
        conflict: None,
        scope: None,
        blocked: None,
        elevated: false,
        aspect,
        background,
        arrow: Arrow::Builtin,
    }
}

/// 解除安裝完成。`kept` 是保留的檔案數，最多七個，有保留時可以移到資源回收筒。
fn uninstalled(kept: usize) -> Outcome {
    let files = [
        "config\\settings.json",
        "config\\keymap.json",
        "themes\\dark.css",
        "themes\\light.css",
        "themes\\我的主題.toml",
        "plugins\\list.txt",
        "notes.txt",
    ];
    Outcome::Uninstalled {
        kept: files
            .iter()
            .take(kept)
            .map(|s| Item::Path(s.to_string()))
            .collect(),
        more: 0,
        can_recycle: kept > 0,
    }
}

/// 四個保留的檔案全部移到資源回收筒的結果。
fn all_recycled() -> Recycled {
    Recycled {
        moved: 4,
        files: vec![],
        dirs: vec![],
        more: 0,
    }
}

/// 解除安裝畫面的截圖。`base` 是這一種比例和背景圖的安裝畫面，`arrow` 是自訂箭頭的圖片。
fn uninstall_shots(
    shooter: &Shooter,
    base: &Screen,
    arrow: Option<Vec<u8>>,
    prefix: &str,
    out: &Path,
) -> Result<usize, String> {
    let mut plain = base.clone();
    plain.mode = Mode::Uninstall;
    let mut machine = plain.clone();
    machine.scope = Some(ScopeOption {
        machine: true,
        enabled: false,
        other: None,
    });
    let mut no_arrow = plain.clone();
    no_arrow.arrow = Arrow::Hidden;
    let custom = arrow.map(|png| {
        let mut screen = plain.clone();
        screen.arrow = Arrow::Image(png);
        screen
    });
    let mut long = plain.clone();
    long.install_path =
        "D:\\工作資料\\很長的資料夾名稱\\another very long folder name\\工具\\更多的資料夾\\還要再深一層的資料夾\\跨平台影像處理與資料同步工作室\\Haze"
            .into();
    let busy = Outcome::UninstallInUse(
        ["Haze", "Haze Helper", "Haze Update Service"]
            .iter()
            .map(|name| BusyApp {
                name: name.to_string(),
                kind: BusyKind::Window,
            })
            .collect(),
    );
    let failed = Outcome::UninstallFailed { removed: false };
    let mut scenes: Vec<(&str, &Screen, Scene, bool)> = vec![
        ("01-initial", &plain, Scene::Initial, false),
        ("02-dragging", &plain, Scene::Dragging, false),
        ("03-grace", &plain, Scene::Grace, false),
        ("04-working", &plain, Scene::Working, false),
        ("05-done", &plain, Scene::Result(uninstalled(0)), false),
        ("06-kept", &plain, Scene::Result(uninstalled(4)), false),
        ("07-kept-many", &plain, Scene::Result(uninstalled(7)), false),
        (
            "08-recycled",
            &plain,
            Scene::Recycle(uninstalled(4), Some(Some(all_recycled()))),
            false,
        ),
        ("09-failed", &plain, Scene::Result(failed.clone()), false),
        ("10-in-use", &plain, Scene::Result(busy), false),
        ("11-machine", &machine, Scene::Initial, false),
        ("12-waiting", &machine, Scene::Waiting, false),
        ("13-denied", &machine, Scene::Denied, false),
        ("15-no-arrow", &no_arrow, Scene::Initial, false),
        ("16-long-path", &long, Scene::Initial, false),
        ("17-icon-focus", &plain, Scene::IconFocus, false),
        ("20-dark-initial", &plain, Scene::Initial, true),
        ("21-dark-kept", &plain, Scene::Result(uninstalled(4)), true),
        ("22-dark-failed", &plain, Scene::Result(failed), true),
        ("23-dark-icon-focus", &plain, Scene::IconFocus, true),
    ];
    if let Some(screen) = &custom {
        scenes.push(("14-arrow", screen, Scene::Initial, false));
    }
    for (name, screen, scene, dark) in &scenes {
        let path = out.join(format!("{prefix}_{name}.png"));
        shooter
            .shoot(screen, scene, *dark, &path)
            .map_err(|e| format!("{} 畫不出來：{e}", path.display()))?;
    }
    Ok(scenes.len())
}

fn parse_lang(tag: &str) -> Option<Lang> {
    match tag {
        "zh-TW" => Some(Lang::ZhTw),
        "zh-CN" => Some(Lang::ZhCn),
        "en" => Some(Lang::En),
        "ja" => Some(Lang::Ja),
        _ => None,
    }
}

fn parse_aspect(tag: &str) -> Option<Aspect> {
    match tag {
        "10:7" => Some(Aspect::Standard),
        "16:9" => Some(Aspect::Wide),
        "4:3" => Some(Aspect::Classic),
        "1:1" => Some(Aspect::Square),
        "3:4" => Some(Aspect::Portrait),
        _ => None,
    }
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("讀不到圖片 {}：{e}", path.display()))
}

/// 對每一種比例、每一張圖片拍各個狀態的畫面，以及深色模式的幾個畫面。`arrows` 有指定時
/// 再拍自訂箭頭的初始畫面，`icon` 有指定時取代 Windows 一般的程式圖示。
fn shots(
    lang: Lang,
    out: &Path,
    images: &Path,
    arrows: Option<&Path>,
    icon: Option<&Path>,
    uninstall: bool,
) -> Result<usize, String> {
    let icon = match icon {
        Some(path) => AppIcon::Png(read(path)?),
        None => AppIcon::Stock,
    };
    let mut files: Vec<PathBuf> = std::fs::read_dir(images)
        .map_err(|e| format!("讀不到圖片資料夾：{e}"))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.extension().is_some_and(|e| {
                ["png", "jpg", "jpeg"]
                    .iter()
                    .any(|x| e.eq_ignore_ascii_case(x))
            })
        })
        .collect();
    files.sort();
    if files.is_empty() {
        return Err("圖片資料夾裡沒有 PNG 或 JPEG".into());
    }
    std::fs::create_dir_all(out).map_err(|e| format!("建不了資料夾：{e}"))?;
    let shooter = Shooter::new(lang, 1.5).map_err(|e| format!("畫圖工具建不起來：{e}"))?;
    let mut count = 0;
    for file in &files {
        let image = read(file)?;
        let stem = file
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        for aspect in Aspect::ALL {
            let background = Some(Background {
                image: image.clone(),
                dark: None,
            });
            let mut install = screen(lang, aspect, background);
            install.icon = icon.clone();
            if uninstall {
                let (w, h) = aspect.size();
                let arrow = match arrows {
                    Some(dir) => {
                        let name = if aspect == Aspect::Portrait {
                            "down.png"
                        } else {
                            "right.png"
                        };
                        Some(read(&dir.join(name))?)
                    }
                    None => None,
                };
                let prefix = format!("{stem}_{w}x{h}");
                count += uninstall_shots(&shooter, &install, arrow, &prefix, out)?;
                continue;
            }
            let mut scoped = install.clone();
            scoped.scope = Some(ScopeOption {
                machine: false,
                enabled: true,
                other: Some(ScopeTarget {
                    install_path: "C:\\Program Files\\Haze".into(),
                    conflict: None,
                }),
            });
            let busy = Outcome::InstallInUse(
                ["Haze", "Haze Helper", "Haze Update Service"]
                    .iter()
                    .map(|name| BusyApp {
                        name: name.to_string(),
                        kind: BusyKind::Window,
                    })
                    .collect(),
            );
            let mut upgrade = install.clone();
            upgrade.kind = InstallKind::Upgrade {
                from: "0.2.0".into(),
            };
            upgrade.new_version = "0.3.0".into();
            let mut downgrade = install.clone();
            downgrade.kind = InstallKind::Downgrade {
                from: "0.2.0".into(),
            };
            downgrade.new_version = "0.1.0".into();
            downgrade.scope = Some(ScopeOption {
                machine: true,
                enabled: false,
                other: None,
            });
            let mut denied = install.clone();
            denied.scope = Some(ScopeOption {
                machine: true,
                enabled: true,
                other: Some(ScopeTarget {
                    install_path: install.install_path.clone(),
                    conflict: None,
                }),
            });
            let done = Outcome::Installed {
                kept: vec![],
                left_behind: false,
                desktop_shortcut: true,
            };
            let long = Outcome::Installed {
                kept: [
                    "settings (0.2.0).json",
                    "keymap (0.2.0).json",
                    "themes\\dark (0.2.0).css",
                    "themes\\light (0.2.0).css",
                    "themes\\我的主題 (0.2.0).toml",
                    "plugins\\list (0.2.0).txt",
                    "notes (0.2.0).txt",
                ]
                .iter()
                .map(|s| Item::Path(s.to_string()))
                .collect(),
                left_behind: true,
                desktop_shortcut: true,
            };
            let mut no_arrow = install.clone();
            no_arrow.arrow = Arrow::Hidden;
            let custom = match arrows {
                Some(dir) => {
                    let name = if aspect == Aspect::Portrait {
                        "down.png"
                    } else {
                        "right.png"
                    };
                    let mut screen = install.clone();
                    screen.arrow = Arrow::Image(read(&dir.join(name))?);
                    Some(screen)
                }
                None => None,
            };
            let mut scenes: Vec<(&str, &Screen, Scene)> = vec![
                ("1-initial", &install, Scene::Initial),
                ("2-dragging", &install, Scene::Dragging),
                ("3-working", &install, Scene::Working),
                ("4-done", &install, Scene::Result(done)),
                (
                    "5-failed",
                    &install,
                    Scene::Result(Outcome::InstallRolledBack(Cause::DiskFull)),
                ),
                ("6-list", &upgrade, Scene::Result(long)),
                ("7-upgrade", &upgrade, Scene::Initial),
                ("8-downgrade", &downgrade, Scene::Initial),
                ("10-downgrade-dragging", &downgrade, Scene::Dragging),
                ("9-denied", &denied, Scene::Denied),
                ("11-no-arrow", &no_arrow, Scene::Initial),
            ];
            if let Some(screen) = &custom {
                scenes.push(("12-arrow", screen, Scene::Initial));
            }
            scenes.push(("13-scope", &scoped, Scene::Initial));
            scenes.push(("14-waiting", &scoped, Scene::Waiting));
            scenes.push(("15-in-use", &upgrade, Scene::Result(busy.clone())));
            let long = "D:\\工作資料\\很長的資料夾名稱\\another very long folder name\\工具\\Haze";
            let suggested = Some("D:\\Program Files\\Haze".to_string());
            scenes.push((
                "16-location-moved",
                &scoped,
                Scene::Moved("D:\\Apps\\Haze".into()),
            ));
            scenes.push(("17-location-long", &scoped, Scene::Moved(long.into())));
            scenes.push(("18-location-hover", &scoped, Scene::ChangeHover));
            scenes.push((
                "19-location-shared",
                &scoped,
                Scene::Unusable(LocationReason::Shared, suggested),
            ));
            scenes.push((
                "19-location-occupied",
                &install,
                Scene::Unusable(LocationReason::Occupied("Haze".into()), None),
            ));
            scenes.push(("23-scope-focus", &scoped, Scene::ScopeFocus));
            let left = Outcome::AppsLeft {
                apps: ["Haze", "Haze Helper", "Haze Update Service"]
                    .iter()
                    .map(|name| BusyApp {
                        name: name.to_string(),
                        kind: BusyKind::Window,
                    })
                    .collect(),
                forced: false,
            };
            scenes.push(("24-end-failed", &upgrade, Scene::Result(left.clone())));
            scenes.push(("26-cancel-hover", &install, Scene::CancelHover));
            scenes.push(("27-hint", &install, Scene::Hint));
            scenes.push(("28-hint-scope", &scoped, Scene::Hint));
            scenes.push(("29-hint-upgrade", &upgrade, Scene::Hint));
            let (w, h) = aspect.size();
            for (name, screen, scene) in &scenes {
                let path = out.join(format!("{stem}_{w}x{h}_{name}.png"));
                shooter
                    .shoot(screen, scene, false, &path)
                    .map_err(|e| format!("{} 畫不出來：{e}", path.display()))?;
                count += 1;
            }
            // 深色模式：資訊區的顏色跟隨系統
            for (name, screen, scene) in [
                ("20-dark-downgrade", &downgrade, Scene::Initial),
                ("21-dark-scope", &scoped, Scene::Initial),
                ("22-dark-in-use", &upgrade, Scene::Result(busy)),
                ("25-dark-end-failed", &upgrade, Scene::Result(left)),
            ] {
                let path = out.join(format!("{stem}_{w}x{h}_{name}.png"));
                shooter
                    .shoot(screen, &scene, true, &path)
                    .map_err(|e| format!("{} 畫不出來：{e}", path.display()))?;
                count += 1;
            }
        }
    }
    Ok(count)
}

fn parse() -> Result<ExitCode, String> {
    let mut lang = Lang::ZhTw;
    let mut aspect = Aspect::Standard;
    let (mut image, mut dark_image, mut out, mut images, mut frame_log) =
        (None, None, None, None, None);
    let mut dark = None;
    let mut icon = None;
    let (mut arrow, mut arrows, mut no_arrow) = (None, None, false);
    let (mut upgrade, mut downgrade) = (false, false);
    let mut fail = false;
    let (mut uninstall, mut kept) = (false, false);
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut value = || args.next().ok_or_else(|| USAGE.to_string());
        match a.as_str() {
            "--aspect" => aspect = parse_aspect(&value()?).ok_or(USAGE)?,
            "--lang" => lang = parse_lang(&value()?).ok_or(USAGE)?,
            "--image" => image = Some(PathBuf::from(value()?)),
            "--dark-image" => dark_image = Some(PathBuf::from(value()?)),
            "--shots" => out = Some(PathBuf::from(value()?)),
            "--images" => images = Some(PathBuf::from(value()?)),
            "--icon" => icon = Some(PathBuf::from(value()?)),
            "--arrow" => arrow = Some(PathBuf::from(value()?)),
            "--arrows" => arrows = Some(PathBuf::from(value()?)),
            "--no-arrow" => no_arrow = true,
            "--uninstall" => uninstall = true,
            "--kept" => kept = true,
            "--upgrade" => upgrade = true,
            "--downgrade" => downgrade = true,
            "--frame-log" => frame_log = Some(PathBuf::from(value()?)),
            "--dark" => dark = Some(true),
            "--light" => dark = Some(false),
            "--fail" => fail = true,
            _ => return Err(USAGE.to_string()),
        }
    }
    if let Some(out) = out {
        let images = images.ok_or(USAGE)?;
        let (arrows, icon) = (arrows.as_deref(), icon.as_deref());
        let count = shots(lang, &out, &images, arrows, icon, uninstall)?;
        println!("已存 {count} 張到 {}", out.display());
        return Ok(ExitCode::SUCCESS);
    }
    if dark_image.is_some() && image.is_none() {
        return Err("--dark-image 要和 --image 一起使用".into());
    }
    let background = match image {
        Some(path) => Some(Background {
            image: read(&path)?,
            dark: dark_image.map(|p| read(&p)).transpose()?,
        }),
        None => None,
    };
    let options = RunOptions { dark, frame_log };
    if arrow.is_some() && no_arrow {
        return Err("--arrow 和 --no-arrow 不能一起使用".into());
    }
    if upgrade && downgrade {
        return Err("--upgrade 和 --downgrade 不能一起使用".into());
    }
    if kept && !uninstall {
        return Err("--kept 要和 --uninstall 一起使用".into());
    }
    if uninstall && (upgrade || downgrade) {
        return Err("--uninstall 不能和 --upgrade 或 --downgrade 一起使用".into());
    }
    let mut screen = screen(lang, aspect, background);
    if uninstall {
        screen.mode = Mode::Uninstall;
    }
    if let Some(path) = arrow {
        screen.arrow = Arrow::Image(read(&path)?);
    } else if no_arrow {
        screen.arrow = Arrow::Hidden;
    }
    if upgrade {
        screen.kind = InstallKind::Upgrade {
            from: "0.1.0".into(),
        };
    }
    if downgrade {
        screen.kind = InstallKind::Downgrade {
            from: "0.3.0".into(),
        };
    }
    // 第一次安裝時加上範圍勾選框，讓兩種範圍都能試
    if !uninstall && screen.kind == InstallKind::Fresh {
        screen.scope = Some(ScopeOption {
            machine: false,
            enabled: true,
            other: Some(ScopeTarget {
                install_path: "C:\\Program Files\\Haze".into(),
                conflict: None,
            }),
        });
    }
    let pretend = Pretend {
        fail,
        uninstall,
        kept,
        machine: false,
        suggested: None,
    };
    run_with(screen, pretend, options).map_err(|e| format!("視窗開不起來：{e}"))?;
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    parse().unwrap_or_else(|message| {
        eprintln!("{message}");
        ExitCode::from(2)
    })
}
