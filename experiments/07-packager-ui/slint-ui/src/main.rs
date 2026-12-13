//! 雛形 B：用 Slint 的打包工具畫面。版面和自己畫的雛形 A 一樣，方便比較。
//!
//! `exp07-slint [資料夾] [--timing-out 檔案] [--auto-exit]`。**假打包，不寫任何檔案。**

#![windows_subsystem = "windows"]

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use slint::{
    ComponentHandle, Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString, VecModel,
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};

slint::slint! {
import { Button, LineEdit, ComboBox, Switch, ProgressIndicator, Palette } from "std-widgets.slint";

component Field inherits VerticalLayout {
    in property <string> label;
    spacing: 4px;
    Text { text: label; font-size: 12px; color: Palette.foreground.with-alpha(0.6); }
    @children
}

export component MainWindow inherits Window {
    title: "Dew 打包工具";
    width: 560px;
    height: 460px;
    default-font-size: 13px;

    in-out property <int> page: 0;          // 0 還沒選資料夾、1 填資料、2 製作中、3 做好了
    in property <image> app-icon;
    in property <bool> custom-icon;
    in-out property <string> app-name;
    in-out property <string> app-version;
    in-out property <string> publisher;
    in property <[string]> exes;
    in-out property <int> main-index;
    in-out property <bool> round;
    in property <string> source-name;
    in property <string> source-info;
    in property <float> progress;
    in property <string> stage;
    in property <string> done-file;
    in property <bool> drop-hover;

    callback pick-folder();
    callback pick-icon();
    callback icon-from-exe();
    callback round-changed(bool);
    callback main-changed(int);
    callback make();
    callback cancel();
    callback reveal();
    callback again();

    // ---------- 還沒選資料夾 ----------
    if page == 0: VerticalLayout {
        padding: 32px;
        Rectangle {
            border-radius: 12px;
            border-width: 1.5px;
            border-color: root.drop-hover ? Palette.accent-background : Palette.border;
            background: Palette.alternate-background;
            VerticalLayout {
                alignment: center;
                spacing: 12px;
                Text {
                    text: "把程式的資料夾拖進來";
                    font-size: 17px; font-weight: 600;
                    horizontal-alignment: center;
                }
                Text {
                    text: "資料夾裡要有程式的 .exe，整個資料夾會被打包進安裝檔";
                    color: Palette.foreground.with-alpha(0.6);
                    horizontal-alignment: center;
                }
                HorizontalLayout {
                    alignment: center;
                    padding-top: 8px;
                    Button { text: "選擇資料夾…"; primary: true; clicked => { root.pick-folder(); } }
                }
            }
        }
    }

    // ---------- 填資料 ----------
    if page == 1: VerticalLayout {
        padding: 32px;
        spacing: 24px;
        HorizontalLayout {
            spacing: 32px;
            VerticalLayout {
                width: 128px;
                spacing: 12px;
                alignment: start;
                Image { source: root.app-icon; width: 128px; height: 128px; image-rendering: smooth; }
                Switch {
                    text: "套用圓角";
                    checked <=> root.round;
                    toggled => { root.round-changed(self.checked); }
                }
                Button {
                    text: root.custom-icon ? "改用主程式的圖示" : "換一張圖…";
                    clicked => { if root.custom-icon { root.icon-from-exe(); } else { root.pick-icon(); } }
                }
            }
            VerticalLayout {
                spacing: 12px;
                alignment: start;
                Field { label: "名稱"; LineEdit { text <=> root.app-name; placeholder-text: "例如 Haze"; } }
                Field { label: "版本"; LineEdit { text <=> root.app-version; placeholder-text: "例如 1.0.0"; } }
                Field { label: "發行者（可以不填）"; LineEdit { text <=> root.publisher; } }
                Field {
                    label: "主程式";
                    ComboBox {
                        model: root.exes;
                        current-index <=> root.main-index;
                        selected => { root.main-changed(self.current-index); }
                    }
                }
            }
        }
        Rectangle { vertical-stretch: 1; }
        HorizontalLayout {
            spacing: 12px;
            VerticalLayout {
                alignment: center;
                Text { text: root.source-name; overflow: elide; }
                Text { text: root.source-info; font-size: 12px; color: Palette.foreground.with-alpha(0.6); }
            }
            Rectangle { horizontal-stretch: 1; }
            Button { text: "換資料夾…"; clicked => { root.pick-folder(); } }
            Button {
                text: "製作安裝檔…";
                primary: true;
                enabled: root.app-name != "" && root.app-version != "";
                clicked => { root.make(); }
            }
        }
    }

    // ---------- 製作中、做好了 ----------
    if page >= 2: VerticalLayout {
        padding: 48px;
        spacing: 16px;
        alignment: center;
        HorizontalLayout {
            alignment: center;
            Image { source: root.app-icon; width: 96px; height: 96px; image-rendering: smooth; }
        }
        Text {
            text: root.page == 2 ? "正在製作「" + root.app-name + "」的安裝檔" : "已製作「" + root.app-name + "」的安裝檔";
            font-size: 17px; font-weight: 600;
            horizontal-alignment: center;
        }
        if root.page == 2: ProgressIndicator { progress: root.progress; height: 6px; }
        Text {
            text: root.page == 2 ? root.stage : root.done-file;
            color: Palette.foreground.with-alpha(0.6);
            horizontal-alignment: center;
            overflow: elide;
        }
        HorizontalLayout {
            alignment: center;
            spacing: 12px;
            padding-top: 8px;
            if root.page == 2: Button { text: "取消"; clicked => { root.cancel(); } }
            if root.page == 3: Button { text: "再做一個"; clicked => { root.again(); } }
            if root.page == 3: Button { text: "在檔案總管中顯示"; primary: true; clicked => { root.reveal(); } }
        }
    }
}
}

struct State {
    scan: Option<common::Scan>,
    main: usize,
    exe_icon: Option<common::Rgba>,
    custom: Option<common::Rgba>,
    out: Option<PathBuf>,
    cancel: Arc<AtomicBool>,
}

fn to_image(icon: Option<&common::Rgba>, round: bool) -> Image {
    let Some(src) = icon else {
        return Image::default();
    };
    let img = if round {
        common::round_g3(src)
    } else {
        src.clone()
    };
    let buf = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&img.px, img.w, img.h);
    Image::from_rgba8(buf)
}

fn refresh_icon(ui: &MainWindow, st: &State) {
    let src = st.custom.as_ref().or(st.exe_icon.as_ref());
    ui.set_app_icon(to_image(src, ui.get_round()));
    ui.set_custom_icon(st.custom.is_some());
}

fn load_folder(ui: &MainWindow, st: &mut State, dir: PathBuf) {
    let Ok(scan) = common::scan(&dir) else { return };
    if scan.exes.is_empty() {
        // 雛形：沒有 exe 就當沒選，正式版要在畫面上說
        return;
    }
    let main = scan.guess_main().unwrap_or(0);
    let exe = scan.main_path(main);
    ui.set_app_name(scan.guess_name(main).into());
    ui.set_app_version(common::exe_version(&exe).unwrap_or_default().into());
    let model: Vec<SharedString> = scan.exes.iter().map(SharedString::from).collect();
    ui.set_exes(ModelRc::new(VecModel::from(model)));
    ui.set_main_index(main as i32);
    ui.set_source_name(
        dir.file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
            .into(),
    );
    ui.set_source_info(format!("{} 個檔案，{}", scan.files, common::fmt_size(scan.bytes)).into());
    st.exe_icon = common::icon_from_exe(&exe);
    st.custom = None;
    st.main = main;
    st.scan = Some(scan);
    refresh_icon(ui, st);
    ui.set_page(1);
}

fn main() -> Result<(), slint::PlatformError> {
    // SAFETY: 主執行緒一開始初始化 COM 一次（檔案對話框、WIC 要用）
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let mut args = std::env::args().skip(1);
    let (mut start_dir, mut timing_out, mut auto_exit, mut round) = (None, None, false, false);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--timing-out" => timing_out = args.next().map(PathBuf::from),
            "--auto-exit" => auto_exit = true,
            "--round" => round = true,
            _ => start_dir = Some(PathBuf::from(a)),
        }
    }

    let ui = MainWindow::new()?;
    ui.set_round(round);
    let st = Rc::new(RefCell::new(State {
        scan: None,
        main: 0,
        exe_icon: None,
        custom: None,
        out: None,
        cancel: Arc::new(AtomicBool::new(false)),
    }));
    if let Some(d) = start_dir {
        load_folder(&ui, &mut st.borrow_mut(), d);
    }

    let w = ui.as_weak();
    let s = st.clone();
    ui.on_pick_folder(move || {
        let ui = w.unwrap();
        if let Some(d) = common::pick_folder(None) {
            load_folder(&ui, &mut s.borrow_mut(), d);
        }
    });
    let w = ui.as_weak();
    let s = st.clone();
    ui.on_pick_icon(move || {
        let ui = w.unwrap();
        if let Some(p) = common::pick_png(None) {
            let mut st = s.borrow_mut();
            st.custom = common::icon_from_png(&p);
            refresh_icon(&ui, &st);
        }
    });
    let w = ui.as_weak();
    let s = st.clone();
    ui.on_icon_from_exe(move || {
        let ui = w.unwrap();
        let mut st = s.borrow_mut();
        st.custom = None;
        refresh_icon(&ui, &st);
    });
    let w = ui.as_weak();
    let s = st.clone();
    ui.on_round_changed(move |_| refresh_icon(&w.unwrap(), &s.borrow()));
    let w = ui.as_weak();
    let s = st.clone();
    ui.on_main_changed(move |i| {
        let ui = w.unwrap();
        let mut st = s.borrow_mut();
        st.main = i as usize;
        if let Some(scan) = &st.scan {
            st.exe_icon = common::icon_from_exe(&scan.main_path(i as usize));
        }
        refresh_icon(&ui, &st);
    });
    let w = ui.as_weak();
    let s = st.clone();
    ui.on_make(move || {
        let ui = w.unwrap();
        let name = common::default_output_name(&ui.get_app_name(), &ui.get_app_version());
        let Some(out) = common::pick_save(None, &name) else {
            return;
        };
        let mut st = s.borrow_mut();
        let Some(scan) = st.scan.clone() else { return };
        st.out = Some(out.clone());
        let cancel = Arc::new(AtomicBool::new(false));
        st.cancel = cancel.clone();
        ui.set_progress(0.0);
        ui.set_page(2);
        let w = ui.as_weak();
        std::thread::spawn(move || {
            let w2 = w.clone();
            let r = common::fake_pack(&scan, |p, label| {
                let label = label.to_string();
                let w = w2.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(ui) = w.upgrade() {
                        ui.set_progress(p);
                        ui.set_stage(label.into());
                    }
                });
                !cancel.load(Ordering::Relaxed)
            });
            let file = out
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = w.upgrade() {
                    if r.is_ok() {
                        ui.set_done_file(file.into());
                        ui.set_page(3);
                    } else {
                        ui.set_page(1);
                    }
                }
            });
        });
    });
    let s = st.clone();
    ui.on_cancel(move || s.borrow().cancel.store(true, Ordering::Relaxed));
    let s = st.clone();
    ui.on_reveal(move || {
        if let Some(o) = &s.borrow().out {
            common::reveal(o);
        }
    });
    let w = ui.as_weak();
    ui.on_again(move || w.unwrap().set_page(0));

    // 拖資料夾進視窗：Slint 本身沒有這個功能，要透過 winit 的事件（unstable-winit-030）
    {
        use slint::winit_030::{EventResult, WinitWindowAccessor, winit::event::WindowEvent};
        let w = ui.as_weak();
        let s = st.clone();
        ui.window().on_winit_window_event(move |_, ev| {
            let Some(ui) = w.upgrade() else {
                return EventResult::Propagate;
            };
            match ev {
                WindowEvent::HoveredFile(_) => ui.set_drop_hover(true),
                WindowEvent::HoveredFileCancelled => ui.set_drop_hover(false),
                WindowEvent::DroppedFile(p) => {
                    ui.set_drop_hover(false);
                    if p.is_dir() && ui.get_page() <= 1 {
                        load_folder(&ui, &mut s.borrow_mut(), p.clone());
                    }
                }
                _ => {}
            }
            EventResult::Propagate
        });
    }

    // 第一格畫完記時間
    let w = ui.as_weak();
    let mut first = true;
    let _ = ui.window().set_rendering_notifier(move |state, _| {
        if first && matches!(state, slint::RenderingState::AfterRendering) {
            first = false;
            let ms = common::ms_since_process_start();
            if let Some(p) = &timing_out {
                use std::io::Write;
                if let Ok(mut f) = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(p)
                {
                    let _ = writeln!(f, "startup_ms={ms:.1}");
                }
            }
            if auto_exit {
                let w = w.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(ui) = w.upgrade() {
                        let _ = ui.hide();
                    }
                });
            }
        }
    });

    ui.run()
}
