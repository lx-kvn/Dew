//! 安裝畫面截圖：用假的 `Screen` 把每個畫面存成 PNG（淺色和深色各一組），
//! 改了畫面之後拿來並排比對。圖是程式自己畫的，不是拍螢幕。
//!
//! ```text
//! cargo run --release --example ui_shots -- <輸出資料夾> [--icon <App 圖示的 PNG>] [--lang <zh-TW|zh-CN|en|ja>] [--scale <1|1.25|1.5|2>] [--name <名稱>]
//! ```
//!
//! 沒給 `--icon` 就用 Windows 一般的程式圖示。沒給 `--lang` 就用 `zh-TW`。
//! 沒給 `--scale` 就用 2。`--name` 取代所有畫面的程式名稱「Haze」。路徑、名稱都是假的。

use std::path::PathBuf;
use std::process::ExitCode;

use stub::busy::{BusyApp, BusyKind};
use stub::item::Item;
use stub::ui::{
    AppIcon, Arrow, Aspect, Blocked, Cause, ConflictPrompt, InstallKind, Lang, LocationReason,
    Mode, Outcome, Recycled, Scene, ScopeOption, ScopeTarget, Screen, Shooter,
};

const USAGE: &str = "用法：ui_shots <輸出資料夾> [--icon <PNG>] [--lang <zh-TW|zh-CN|en|ja>] \
                     [--scale <1|1.25|1.5|2>] [--name <名稱>]";

fn parse_lang(tag: &str) -> Option<Lang> {
    match tag {
        "zh-TW" => Some(Lang::ZhTw),
        "zh-CN" => Some(Lang::ZhCn),
        "en" => Some(Lang::En),
        "ja" => Some(Lang::Ja),
        _ => None,
    }
}

fn parse_scale(s: &str) -> Option<f32> {
    match s {
        "1" => Some(1.0),
        "1.25" => Some(1.25),
        "1.5" => Some(1.5),
        "2" => Some(2.0),
        _ => None,
    }
}

fn screen(
    lang: Lang,
    name: &str,
    mode: Mode,
    icon: &Option<Vec<u8>>,
    already_installed: bool,
) -> Screen {
    Screen {
        mode,
        lang,
        name: name.into(),
        version: "0.2.0".into(),
        install_path: user_path(name),
        icon: icon.clone().map_or(AppIcon::Stock, AppIcon::Png),
        already_installed,
        kind: InstallKind::Fresh,
        new_version: "0.2.0".into(),
        conflict: None,
        scope: None,
        blocked: None,
        elevated: false,
        aspect: Aspect::Standard,
        background: None,
        arrow: Arrow::Builtin,
    }
}

fn user_path(folder: &str) -> String {
    format!("C:\\Users\\x\\AppData\\Local\\Programs\\{folder}")
}

/// 假的清單內容。「Haze」換成指定的程式名稱。
fn list(name: &str, items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.replace("Haze", name)).collect()
}

/// 假的正在使用檔案的程式。
fn apps_of(name: &str, kind: BusyKind, items: &[&str]) -> Vec<BusyApp> {
    list(name, items)
        .into_iter()
        .map(|name| BusyApp { name, kind })
        .collect()
}

/// 假的可以要求結束的程式。
fn apps(name: &str, items: &[&str]) -> Vec<BusyApp> {
    apps_of(name, BusyKind::Window, items)
}

fn paths(name: &str, items: &[&str]) -> Vec<Item> {
    list(name, items).into_iter().map(Item::Path).collect()
}

/// 有桌面捷徑勾選框的安裝完成。
fn desktop_done(kept: Vec<Item>, left_behind: bool) -> Outcome {
    Outcome::Installed {
        kept,
        left_behind,
        desktop_shortcut: true,
    }
}

fn main() -> ExitCode {
    let mut dir = None;
    let mut icon_path = None;
    let mut lang = Lang::ZhTw;
    let mut scale = 2.0;
    let mut name = "Haze".to_string();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--icon" => icon_path = args.next().map(PathBuf::from),
            "--lang" => {
                let Some(tag) = args.next() else {
                    eprintln!("{USAGE}");
                    return ExitCode::from(2);
                };
                let Some(parsed) = parse_lang(&tag) else {
                    eprintln!("{USAGE}");
                    return ExitCode::from(2);
                };
                lang = parsed;
            }
            "--scale" => {
                let Some(parsed) = args.next().as_deref().and_then(parse_scale) else {
                    eprintln!("{USAGE}");
                    return ExitCode::from(2);
                };
                scale = parsed;
            }
            "--name" => {
                let Some(value) = args.next() else {
                    eprintln!("{USAGE}");
                    return ExitCode::from(2);
                };
                name = value;
            }
            _ => dir = Some(PathBuf::from(a)),
        }
    }
    let Some(dir) = dir else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let icon = match icon_path.map(std::fs::read).transpose() {
        Ok(i) => i,
        Err(e) => {
            eprintln!("讀不到圖示：{e}");
            return ExitCode::from(2);
        }
    };
    if let Err(e) = std::fs::create_dir_all(&dir) {
        eprintln!("建不了資料夾：{e}");
        return ExitCode::from(2);
    }

    let install = screen(lang, &name, Mode::Install, &icon, false);
    let blocked = screen(lang, &name, Mode::Install, &icon, true);
    let uninstall = screen(lang, &name, Mode::Uninstall, &icon, false);
    let mut upgrade = screen(lang, &name, Mode::Install, &icon, false);
    upgrade.kind = InstallKind::Upgrade {
        from: "0.2.0".into(),
    };
    upgrade.new_version = "0.3.0".into();
    let mut unordered = screen(lang, &name, Mode::Install, &icon, false);
    unordered.kind = InstallKind::Unordered {
        from: "0.2.0".into(),
    };
    unordered.new_version = "build 7".into();
    let mut reinstall = screen(lang, &name, Mode::Install, &icon, false);
    reinstall.kind = InstallKind::Reinstall {
        from: "0.2.0".into(),
    };
    reinstall.new_version = "0.2.0".into();
    let mut downgrade = screen(lang, &name, Mode::Install, &icon, false);
    downgrade.kind = InstallKind::Downgrade {
        from: "0.2.0".into(),
    };
    downgrade.new_version = "0.1.0".into();
    let mut conflict = screen(lang, &name, Mode::Install, &icon, false);
    conflict.conflict = Some(ConflictPrompt {
        existing: name.clone(),
        proposed: Some(format!("{name} 2")),
        proposed_path: Some(user_path(&format!("{name} 2"))),
    });
    let mut conflict_full = screen(lang, &name, Mode::Install, &icon, false);
    conflict_full.conflict = Some(ConflictPrompt {
        existing: name.clone(),
        proposed: None,
        proposed_path: None,
    });
    let machine_path = format!("C:\\Program Files\\{name}");
    let mut scope_off = screen(lang, &name, Mode::Install, &icon, false);
    scope_off.scope = Some(ScopeOption {
        machine: false,
        enabled: true,
        other: Some(ScopeTarget {
            install_path: machine_path.clone(),
            conflict: None,
        }),
    });
    let mut scope_on = screen(lang, &name, Mode::Install, &icon, false);
    scope_on.install_path = machine_path;
    scope_on.scope = Some(ScopeOption {
        machine: true,
        enabled: true,
        other: Some(ScopeTarget {
            install_path: user_path(&name),
            conflict: None,
        }),
    });
    let mut scope_fixed = screen(lang, &name, Mode::Install, &icon, false);
    scope_fixed.install_path = format!("C:\\Program Files\\{name}");
    scope_fixed.kind = InstallKind::Upgrade {
        from: "0.2.0".into(),
    };
    scope_fixed.new_version = "0.3.0".into();
    scope_fixed.scope = Some(ScopeOption {
        machine: true,
        enabled: false,
        other: None,
    });
    let mut uninstall_machine = screen(lang, &name, Mode::Uninstall, &icon, false);
    uninstall_machine.install_path = format!("C:\\Program Files\\{name}");
    uninstall_machine.scope = Some(ScopeOption {
        machine: true,
        enabled: false,
        other: None,
    });
    let mut uninstall_machine_elevated = uninstall_machine.clone();
    uninstall_machine_elevated.elevated = true;
    let mut blocked_locked_machine = screen(lang, &name, Mode::Install, &icon, false);
    blocked_locked_machine.blocked = Some(Blocked::LockedToMachine);
    let mut blocked_locked_user = screen(lang, &name, Mode::Install, &icon, false);
    blocked_locked_user.blocked = Some(Blocked::LockedToUser);
    let mut blocked_both = screen(lang, &name, Mode::Install, &icon, false);
    blocked_both.blocked = Some(Blocked::InstalledInBoth);
    let kept = paths(
        &name,
        &[
            "config\\settings.json",
            "config\\keymap.json",
            "logs\\2026-12-10.log",
            "logs\\2026-12-11.log",
            "logs\\2026-12-12.log",
            "themes\\我的主題.toml",
            "notes.txt",
        ],
    );
    // 解除安裝完成畫面按過「移到資源回收筒」之後的畫面。按下之前的清單和 11 相同。
    let recycle = |result| {
        let before = Outcome::Uninstalled {
            kept: kept.clone(),
            more: 0,
            can_recycle: true,
        };
        Scene::Recycle(before, result)
    };
    let recycled = |moved, files: &[Item], dirs: Vec<Item>| {
        recycle(Some(Some(Recycled {
            moved,
            files: files.to_vec(),
            dirs,
            more: 0,
        })))
    };
    let moved = format!("D:\\Apps\\{name}");
    let long =
        format!("D:\\工作資料\\很長的資料夾名稱\\another very long folder name\\工具\\{name}");
    let suggested = format!("D:\\Program Files\\{name}");
    let unusable = |reason, suggested: Option<&String>| Scene::Unusable(reason, suggested.cloned());
    let location: [(&str, &Screen, Scene); 6] = [
        ("40-location-moved", &scope_off, Scene::Moved(moved)),
        ("41-location-moved-long", &scope_off, Scene::Moved(long)),
        ("42-location-hover", &scope_off, Scene::ChangeHover),
        (
            "43-location-shared",
            &scope_on,
            unusable(LocationReason::Shared, Some(&suggested)),
        ),
        (
            "44-location-root",
            &scope_on,
            unusable(LocationReason::DriveRoot, Some(&suggested)),
        ),
        (
            "45-location-occupied",
            &install,
            unusable(LocationReason::Occupied(name.clone()), None),
        ),
    ];
    let mut shots: Vec<(&str, &Screen, Scene)> = vec![
        ("01-install", &install, Scene::Initial),
        ("02-install-dragging", &install, Scene::Dragging),
        ("03-install-progress", &install, Scene::Working),
        (
            "04-install-done",
            &install,
            Scene::Result(Outcome::Installed {
                kept: vec![],
                left_behind: false,
                desktop_shortcut: false,
            }),
        ),
        (
            "05-install-failed",
            &install,
            Scene::Result(Outcome::InstallRolledBack(Cause::DiskFull)),
        ),
        (
            "06-install-done-keyboard",
            &install,
            Scene::ResultKeyboard(Outcome::Installed {
                kept: vec![],
                left_behind: false,
                desktop_shortcut: false,
            }),
        ),
        (
            "07-install-incomplete",
            &install,
            Scene::Result(Outcome::InstallIncomplete({
                let mut left = paths(&name, &["Haze.exe"]);
                left.extend([Item::StartMenuShortcut, Item::Registry]);
                left
            })),
        ),
        ("08-already-installed", &blocked, Scene::Initial),
        ("09-uninstall", &uninstall, Scene::Initial),
        ("10-uninstall-dragging", &uninstall, Scene::Dragging),
        (
            "11-uninstall-done-kept",
            &uninstall,
            Scene::Result(Outcome::Uninstalled {
                kept: kept.clone(),
                more: 0,
                can_recycle: true,
            }),
        ),
        (
            "12-uninstall-done-clean",
            &uninstall,
            Scene::Result(Outcome::Uninstalled {
                kept: vec![],
                more: 0,
                can_recycle: false,
            }),
        ),
        (
            "13-uninstall-incomplete",
            &uninstall,
            Scene::Result(Outcome::UninstallIncomplete(paths(&name, &["Haze.exe"]))),
        ),
        ("14-uninstall-progress", &uninstall, Scene::Working),
        (
            "15-install-cancelled",
            &install,
            Scene::Result(Outcome::Cancelled),
        ),
        (
            "16-uninstall-failed",
            &uninstall,
            Scene::Result(Outcome::UninstallFailed { removed: false }),
        ),
        (
            "17-uninstall-leftovers",
            &uninstall,
            Scene::Result(Outcome::UninstallFailed { removed: true }),
        ),
        ("18-uninstall-grace", &uninstall, Scene::Grace),
        (
            "19-uninstall-in-use",
            &uninstall,
            Scene::Result(Outcome::UninstallInUse(apps(&name, &["Haze"]))),
        ),
        (
            "20-uninstall-in-use-many",
            &uninstall,
            Scene::Result(Outcome::UninstallInUse(apps(&name, &["Haze", "記事本"]))),
        ),
        ("21-upgrade", &upgrade, Scene::Initial),
        ("22-upgrade-dragging", &upgrade, Scene::Dragging),
        ("23-upgrade-progress", &upgrade, Scene::Working),
        ("24-unordered", &unordered, Scene::Initial),
        ("25-reinstall", &reinstall, Scene::Initial),
        ("26-downgrade", &downgrade, Scene::Initial),
        ("27-conflict", &conflict, Scene::Conflict),
        ("28-conflict-full", &conflict_full, Scene::Conflict),
        (
            "29-upgrade-done",
            &upgrade,
            Scene::Result(Outcome::Installed {
                kept: vec![],
                left_behind: false,
                desktop_shortcut: false,
            }),
        ),
        (
            "30-upgrade-done-kept",
            &upgrade,
            Scene::Result(Outcome::Installed {
                kept: paths(
                    &name,
                    &["settings (0.2.0).json", "themes\\dark (0.2.0).css"],
                ),
                left_behind: true,
                desktop_shortcut: false,
            }),
        ),
        (
            "31-upgrade-done-left",
            &upgrade,
            Scene::Result(Outcome::Installed {
                kept: vec![],
                left_behind: true,
                desktop_shortcut: false,
            }),
        ),
        (
            "32-upgrade-cancelled",
            &upgrade,
            Scene::Result(Outcome::Cancelled),
        ),
        (
            "33-upgrade-failed",
            &upgrade,
            Scene::Result(Outcome::InstallRolledBack(Cause::Other)),
        ),
        (
            "34-install-in-use",
            &upgrade,
            Scene::Result(Outcome::InstallInUse(apps(&name, &["Haze"]))),
        ),
        ("35-scope-off", &scope_off, Scene::Initial),
        ("36-scope-on", &scope_on, Scene::Initial),
        ("37-scope-fixed", &scope_fixed, Scene::Initial),
        ("38-scope-waiting", &scope_on, Scene::Waiting),
        ("39-scope-denied", &scope_on, Scene::Denied),
        (
            "40-install-interrupted",
            &install,
            Scene::Result(Outcome::InstallInterrupted),
        ),
        (
            "41-install-not-started",
            &install,
            Scene::Result(Outcome::InstallNotStarted),
        ),
        (
            "42-blocked-locked-machine",
            &blocked_locked_machine,
            Scene::Initial,
        ),
        (
            "43-blocked-locked-user",
            &blocked_locked_user,
            Scene::Initial,
        ),
        ("44-blocked-both", &blocked_both, Scene::Initial),
        ("45-scope-off-hover", &scope_off, Scene::ScopeHover),
        ("46-scope-off-pressed", &scope_off, Scene::ScopePressed),
        ("47-scope-on-hover", &scope_on, Scene::ScopeHover),
        ("48-scope-on-pressed", &scope_on, Scene::ScopePressed),
        ("49-uninstall-machine", &uninstall_machine, Scene::Initial),
        (
            "50-uninstall-machine-waiting",
            &uninstall_machine,
            Scene::Waiting,
        ),
        (
            "51-uninstall-machine-denied",
            &uninstall_machine,
            Scene::Denied,
        ),
        (
            "52-uninstall-interrupted",
            &uninstall_machine,
            Scene::Result(Outcome::UninstallInterrupted),
        ),
        (
            "53-uninstall-machine-elevated",
            &uninstall_machine_elevated,
            Scene::Initial,
        ),
        (
            "54-install-write-blocked",
            &install,
            Scene::Result(Outcome::InstallRolledBack(Cause::Blocked)),
        ),
        (
            "55-in-use-no-window",
            &upgrade,
            Scene::Result(Outcome::InstallInUse(apps_of(
                &name,
                BusyKind::NoWindow,
                &["Haze"],
            ))),
        ),
        (
            "56-ending-one",
            &upgrade,
            Scene::Ending(apps(&name, &["Haze"])),
        ),
        (
            "57-ending-many",
            &upgrade,
            Scene::Ending(apps(&name, &["Haze", "記事本"])),
        ),
        (
            "58-end-failed",
            &upgrade,
            Scene::Result(Outcome::AppsLeft {
                apps: apps(&name, &["Haze"]),
                forced: false,
            }),
        ),
        (
            "59-end-failed-many",
            &upgrade,
            Scene::Result(Outcome::AppsLeft {
                apps: apps(&name, &["Haze", "記事本"]),
                forced: false,
            }),
        ),
        (
            "60-force-failed",
            &upgrade,
            Scene::Result(Outcome::AppsLeft {
                apps: apps(&name, &["Haze"]),
                forced: true,
            }),
        ),
        (
            "61-in-use-explorer",
            &upgrade,
            Scene::Result(Outcome::InstallInUse(apps_of(
                &name,
                BusyKind::Explorer,
                &["檔案總管"],
            ))),
        ),
        (
            "62-in-use-system",
            &upgrade,
            Scene::Result(Outcome::InstallInUse(apps_of(
                &name,
                BusyKind::System,
                &["Haze Update Service"],
            ))),
        ),
        (
            "63-in-use-protected",
            &upgrade,
            Scene::Result(Outcome::InstallInUse(apps_of(
                &name,
                BusyKind::Protected,
                &["Haze"],
            ))),
        ),
        (
            "64-desktop-done",
            &install,
            Scene::Result(desktop_done(vec![], false)),
        ),
        (
            "65-desktop-off",
            &install,
            Scene::DesktopOff(desktop_done(vec![], false)),
        ),
        (
            "66-desktop-focus",
            &install,
            Scene::DesktopFocus(desktop_done(vec![], false)),
        ),
        (
            "67-desktop-upgrade-kept",
            &upgrade,
            Scene::Result(desktop_done(
                paths(
                    &name,
                    &[
                        "settings (0.2.0).json",
                        "keymap (0.2.0).json",
                        "themes\\dark (0.2.0).css",
                        "themes\\light (0.2.0).css",
                        "themes\\我的主題 (0.2.0).toml",
                        "plugins\\list (0.2.0).txt",
                        "notes (0.2.0).txt",
                    ],
                ),
                true,
            )),
        ),
        ("68-uninstall-recycle-waiting", &uninstall, recycle(None)),
        (
            "69-uninstall-recycled",
            &uninstall,
            recycled(kept.len(), &[], vec![]),
        ),
        (
            "70-uninstall-recycled-kept",
            &uninstall,
            recycled(kept.len() - 2, &kept[..2], vec![]),
        ),
        (
            "71-uninstall-recycled-dirs",
            &uninstall,
            recycled(kept.len(), &[], paths(&name, &["logs", "themes"])),
        ),
        (
            "72-uninstall-recycle-failed",
            &uninstall,
            recycled(0, &kept, vec![]),
        ),
        (
            "73-uninstall-recycle-unknown",
            &uninstall,
            recycle(Some(None)),
        ),
        ("74-scope-off-focus", &scope_off, Scene::ScopeFocus),
        ("75-scope-on-focus", &scope_on, Scene::ScopeFocus),
        ("76-uninstall-icon-focus", &uninstall, Scene::IconFocus),
        (
            "77-end-failed-focus",
            &upgrade,
            Scene::ResultKeyboard(Outcome::AppsLeft {
                apps: apps(&name, &["Haze"]),
                forced: false,
            }),
        ),
        ("78-install-cancel-hover", &install, Scene::CancelHover),
        ("79-install-cancelling", &install, Scene::Cancelling),
        ("80-hint", &install, Scene::Hint),
        ("81-hint-scope", &scope_off, Scene::Hint),
        ("82-hint-downgrade", &downgrade, Scene::Hint),
    ];

    let shooter = match Shooter::new(lang, scale) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("畫圖工具建不起來：{e}");
            return ExitCode::FAILURE;
        }
    };
    shots.extend(location);
    for dark in [false, true] {
        for (name, screen, scene) in &shots {
            let suffix = if dark { "-dark" } else { "" };
            let path = dir.join(format!("{name}{suffix}.png"));
            if let Err(e) = shooter.shoot(screen, scene, dark, &path) {
                eprintln!("{} 畫不出來：{e}", path.display());
                return ExitCode::FAILURE;
            }
        }
    }
    println!("已存到 {}", dir.display());
    ExitCode::SUCCESS
}
