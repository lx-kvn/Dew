//! 視窗比例和背景圖的範例程式（ADR-0023）。
//!
//! ```text
//! cargo run --release --example ui_background -p stub -- [--aspect 10:7|16:9|4:3|1:1|3:4] [--image <檔案>] [--dark-image <檔案>] [--arrow <PNG 檔> | --no-arrow] [--upgrade | --downgrade] [--dark | --light] [--lang zh-TW|zh-CN|en|ja] [--fail] [--frame-log <檔案>]
//! cargo run --release --example ui_background -p stub -- --shots <輸出資料夾> --images <圖片資料夾> [--arrows <箭頭資料夾>] [--icon <App 圖示的 PNG>] [--lang <語言>]
//! ```
//!
//! 第一種用法開啟真正的安裝視窗。拖曳之後在約 3 秒內回報進度，再顯示完成頁，`--fail` 時顯示
//! 失敗頁。這支程式不寫任何檔案（`--frame-log` 的紀錄除外），按鈕也不會啟動程式或開啟
//! 檔案總管。
//!
//! 第二種用法對每一種比例和資料夾裡的每一張圖片拍截圖，不開啟視窗。箭頭資料夾裡的
//! `right.png` 用在左右排列，`down.png` 用在上下排列。

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use stub::busy::{BusyApp, BusyKind};
use stub::item::Item;
use stub::ui::{
    AppIcon, Arrow, Aspect, Background, Cause, InstallKind, Lang, Mode, Notifier, Outcome,
    RunOptions, Scene, ScopeOption, ScopeTarget, Screen, Shooter, Worker, run_with,
};

const USAGE: &str = "用法：ui_background [--aspect 10:7|16:9|4:3|1:1|3:4] [--image <檔案>] \
                     [--dark-image <檔案>] [--dark | --light] [--lang <zh-TW|zh-CN|en|ja>] \
                     [--fail] [--frame-log <檔案>] \
                     [--arrow <PNG 檔> | --no-arrow] [--upgrade | --downgrade]\n      \
                     ui_background --shots <輸出資料夾> --images <圖片資料夾> [--arrows <箭頭資料夾>] \
                     [--icon <PNG>] [--lang <語言>]";

/// 不做任何事的 `Worker`，只回報假的進度和結果。
struct Pretend {
    fail: bool,
}

impl Worker for Pretend {
    fn start(&mut self, notify: Notifier) {
        let fail = self.fail;
        std::thread::spawn(move || {
            for step in 1..=30 {
                std::thread::sleep(Duration::from_millis(100));
                notify.progress(step as f32 / 30.0);
            }
            notify.done(if fail {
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
        let count = shots(lang, &out, &images, arrows.as_deref(), icon.as_deref())?;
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
    let mut screen = screen(lang, aspect, background);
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
    run_with(screen, Pretend { fail }, options).map_err(|e| format!("視窗開不起來：{e}"))?;
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    parse().unwrap_or_else(|message| {
        eprintln!("{message}");
        ExitCode::from(2)
    })
}
