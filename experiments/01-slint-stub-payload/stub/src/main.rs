//! 實驗 01 的空殼：拖曳安裝畫面 + 從自己身上找負載、解壓。
//!
//! 參數：
//!   --timing-out <檔案>   把量到的數字一行一行加到這個檔案
//!   --auto-exit           畫出第一個畫面就結束（量冷啟動用）
//!   --extract-to <資料夾> 不開畫面，直接把負載解到這裡（量解壓速度用）
#![windows_subsystem = "windows"]

use std::cell::RefCell;
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use format::{Codec, HEADER_LEN, Header};

slint::slint! {
    export component Main inherits Window {
        title: "實驗 01：拖曳安裝";
        width: 640px;
        height: 400px;
        background: #f5f5f7;

        in property <length> icon-cx: 160px;
        in property <length> icon-cy: 200px;
        in property <float> icon-scale: 1.0;
        in property <float> icon-opacity: 1.0;
        in property <bool> folder-hot;
        in property <string> payload-info;
        in property <string> status;
        callback drag-start();
        callback drag-move(length, length);
        callback drag-end();

        property <length> size: 112px;

        Text {
            y: 32px;
            width: parent.width;
            horizontal-alignment: center;
            text: "把程式拖到右邊的資料夾";
            font-size: 22px;
            font-weight: 600;
            color: #1d1d1f;
        }

        // 安裝目錄
        Rectangle {
            x: 420px;
            y: 144px;
            width: 128px;
            height: 112px;
            border-radius: 14px;
            background: root.folder-hot ? #3a8dff : #9cc8ff;
            animate background { duration: 150ms; }
            Rectangle {
                x: 0px; y: -14px; width: 56px; height: 24px;
                border-radius: 8px;
                background: parent.background;
            }
        }
        Text {
            x: 420px; y: 266px; width: 128px;
            horizontal-alignment: center;
            text: "安裝目錄";
            color: #6e6e73;
        }

        // 程式圖示
        Rectangle {
            x: root.icon-cx - root.size * root.icon-scale / 2;
            y: root.icon-cy - root.size * root.icon-scale / 2;
            width: root.size * root.icon-scale;
            height: root.size * root.icon-scale;
            opacity: root.icon-opacity;
            border-radius: 24px * root.icon-scale;
            background: @linear-gradient(135deg, #ff9f0a 0%, #ff375f 100%);
            drop-shadow-blur: 12px;
            drop-shadow-color: #0003;
            drop-shadow-offset-y: 4px;
            Text {
                width: parent.width;
                height: parent.height;
                horizontal-alignment: center;
                vertical-alignment: center;
                text: "App";
                color: white;
                font-size: 28px * root.icon-scale;
                font-weight: 700;
            }
            TouchArea {
                mouse-cursor: self.pressed ? MouseCursor.grabbing : MouseCursor.grab;
                pointer-event(e) => {
                    if e.kind == PointerEventKind.down && e.button == PointerEventButton.left {
                        root.drag-start();
                    } else if e.kind == PointerEventKind.up || e.kind == PointerEventKind.cancel {
                        root.drag-end();
                    }
                }
                moved => {
                    root.drag-move(self.mouse-x - self.pressed-x, self.mouse-y - self.pressed-y);
                }
            }
        }

        Text {
            y: parent.height - 64px;
            width: parent.width;
            horizontal-alignment: center;
            text: root.payload-info;
            color: #6e6e73;
            font-size: 13px;
        }
        Text {
            y: parent.height - 40px;
            width: parent.width;
            horizontal-alignment: center;
            text: root.status;
            color: #1d1d1f;
            font-size: 13px;
        }
    }
}

const HOME: (f32, f32) = (160.0, 200.0);
const FOLDER: (f32, f32, f32, f32) = (420.0, 144.0, 548.0, 256.0);

// ---------- 啟動時間 ----------

fn filetime_100ns(ft: windows_sys::Win32::Foundation::FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64
}

/// 從程序建立到現在過了幾毫秒。
fn ms_since_process_start() -> f64 {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let zero = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let (mut created, mut exited, mut kernel, mut user, mut now) = (zero, zero, zero, zero, zero);
    // SAFETY: 都是本函式擁有的輸出參數，GetCurrentProcess 回傳的是不用關閉的假代碼。
    unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut created,
            &mut exited,
            &mut kernel,
            &mut user,
        );
        GetSystemTimePreciseAsFileTime(&mut now);
    }
    (filetime_100ns(now).saturating_sub(filetime_100ns(created))) as f64 / 10_000.0
}

// ---------- 參數與紀錄 ----------

struct Args {
    timing_out: Option<PathBuf>,
    auto_exit: bool,
    extract_to: Option<PathBuf>,
}

fn parse_args() -> Args {
    let mut a = Args {
        timing_out: None,
        auto_exit: false,
        extract_to: None,
    };
    let mut it = std::env::args_os().skip(1);
    while let Some(x) = it.next() {
        match x.to_str() {
            Some("--timing-out") => a.timing_out = it.next().map(PathBuf::from),
            Some("--auto-exit") => a.auto_exit = true,
            Some("--extract-to") => a.extract_to = it.next().map(PathBuf::from),
            _ => {}
        }
    }
    a
}

fn log_line(path: &Option<PathBuf>, line: &str) {
    if let Some(p) = path
        && let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(p)
    {
        let _ = writeln!(f, "{line}");
    }
}

// ---------- 負載 ----------

struct Payload {
    exe: PathBuf,
    offset: u64,
    header: Header,
}

fn find_payload() -> io::Result<Option<Payload>> {
    let exe = std::env::current_exe()?;
    let mut f = File::open(&exe)?;
    // 區段表一定在檔案開頭幾 KB 內
    let mut head = vec![0u8; 64 * 1024];
    let n = f.read(&mut head)?;
    let Some(start) = format::overlay_start(&head[..n]).or_else(|| {
        // 檔頭讀不完整時（理論上不會）退回讀整個檔案
        std::fs::read(&exe)
            .ok()
            .and_then(|all| format::overlay_start(&all))
    }) else {
        return Ok(None);
    };
    f.seek(SeekFrom::Start(start as u64))?;
    let mut hb = [0u8; HEADER_LEN];
    if f.read_exact(&mut hb).is_err() {
        return Ok(None);
    }
    Ok(Header::parse(&hb).map(|header| Payload {
        exe,
        offset: start as u64,
        header,
    }))
}

fn decoder<'a>(codec: Codec, r: impl Read + 'a) -> io::Result<Box<dyn Read + 'a>> {
    match codec {
        Codec::None => Ok(Box::new(r)),
        #[cfg(feature = "deflate")]
        Codec::Deflate => Ok(Box::new(flate2::read::DeflateDecoder::new(r))),
        #[cfg(feature = "zstd")]
        Codec::Zstd => Ok(Box::new(
            ruzstd::decoding::StreamingDecoder::new(r)
                .map_err(|e| io::Error::other(e.to_string()))?,
        )),
        #[cfg(feature = "xz")]
        Codec::Xz => Ok(Box::new(liblzma::read::XzDecoder::new(r))),
        #[allow(unreachable_patterns)] // 有些解壓方式沒編進這個空殼
        other => Err(io::Error::other(format!(
            "這個空殼沒有編進 {} 解壓",
            other.name()
        ))),
    }
}

struct ExtractResult {
    files: usize,
    bytes: u64,
    elapsed: Duration,
}

fn extract(p: &Payload, dest: &Path) -> io::Result<ExtractResult> {
    let t = Instant::now();
    let mut f = File::open(&p.exe)?;
    f.seek(SeekFrom::Start(p.offset + HEADER_LEN as u64))?;
    let packed = BufReader::with_capacity(1 << 20, f).take(p.header.packed_len);
    let raw = BufReader::with_capacity(1 << 20, decoder(p.header.codec, packed)?);
    let (mut files, mut bytes) = (0usize, 0u64);
    format::for_each_file(raw, |rel, body, _size| {
        // 實驗用：擋掉跳出目的地的路徑
        if rel.split('/').any(|c| c == ".." || c.is_empty()) || rel.contains(':') {
            return Err(io::Error::other(format!("不合法的路徑：{rel}")));
        }
        let out = dest.join(rel);
        if let Some(dir) = out.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut w = BufWriter::with_capacity(1 << 20, File::create(out)?);
        bytes += io::copy(body, &mut w)?;
        w.flush()?;
        files += 1;
        Ok(())
    })?;
    Ok(ExtractResult {
        files,
        bytes,
        elapsed: t.elapsed(),
    })
}

fn mb(b: u64) -> String {
    format!("{:.1} MB", b as f64 / 1_048_576.0)
}

// ---------- 彈簧 ----------

/// Apple 式彈簧：用「反應時間」和「阻尼比」描述，可以從任何速度接手（中途打斷）。
#[derive(Clone, Copy)]
struct Spring {
    response: f32,
    damping: f32,
}

impl Spring {
    fn step(self, x: &mut f32, v: &mut f32, target: f32, dt: f32) {
        let w = std::f32::consts::TAU / self.response;
        let a = -w * w * (*x - target) - 2.0 * self.damping * w * *v;
        *v += a * dt;
        *x += *v * dt;
    }
}

#[derive(Default)]
struct FrameStats {
    last: Option<Instant>,
    gaps_ms: Vec<f32>,
}

impl FrameStats {
    /// 記一次更新。畫圖跟計時器在同一條執行緒，畫一格太久的話下一次更新也會跟著晚，
    /// 所以更新間隔可以當作每格間隔的近似值。
    fn tick(&mut self, now: Instant) {
        if let Some(l) = self.last {
            self.gaps_ms.push((now - l).as_secs_f32() * 1000.0);
        }
        self.last = Some(now);
    }
    fn summary(&mut self) -> String {
        let mut g = std::mem::take(&mut self.gaps_ms);
        self.last = None;
        if g.is_empty() {
            return "沒有畫面".into();
        }
        g.sort_by(f32::total_cmp);
        let avg = g.iter().sum::<f32>() / g.len() as f32;
        let p99 = g[((g.len() as f32 * 0.99) as usize).min(g.len() - 1)];
        format!(
            "{} 格，平均間隔 {:.1} ms（約每秒 {:.0} 格），99% {:.1} ms，最長 {:.1} ms",
            g.len(),
            avg,
            1000.0 / avg,
            p99,
            g[g.len() - 1]
        )
    }
}

#[derive(PartialEq, Clone, Copy)]
enum Phase {
    Idle,
    Dragging,
    Returning,
    Dropping,
    Done,
}

struct State {
    phase: Phase,
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    scale: f32,
    vs: f32,
    opacity: f32,
    samples: Vec<(Instant, f32, f32)>,
    last_tick: Instant,
    drag_frames: FrameStats,
    anim_frames: FrameStats,
}

fn in_folder(x: f32, y: f32) -> bool {
    x >= FOLDER.0 && x <= FOLDER.2 && y >= FOLDER.1 && y <= FOLDER.3
}

fn main() {
    let args = parse_args();
    let payload = find_payload().ok().flatten();

    if let Some(dest) = &args.extract_to {
        let line = match &payload {
            None => "extract=沒有負載".to_string(),
            Some(p) => match extract(p, dest) {
                Ok(r) => format!(
                    "extract codec={} files={} bytes={} ms={:.0}",
                    p.header.codec.name(),
                    r.files,
                    r.bytes,
                    r.elapsed.as_secs_f64() * 1000.0
                ),
                Err(e) => format!("extract 失敗：{e}"),
            },
        };
        log_line(&args.timing_out, &line);
        return;
    }

    let ui = Main::new().expect("開不了視窗");
    ui.set_payload_info(
        match &payload {
            None => "沒有負載（純空殼）".to_string(),
            Some(p) => format!(
                "負載：{}，解壓後 {}，壓縮後 {}",
                p.header.codec.name(),
                mb(p.header.raw_len),
                mb(p.header.packed_len)
            ),
        }
        .into(),
    );

    let st = Rc::new(RefCell::new(State {
        phase: Phase::Idle,
        x: HOME.0,
        y: HOME.1,
        vx: 0.0,
        vy: 0.0,
        scale: 1.0,
        vs: 0.0,
        opacity: 1.0,
        samples: Vec::new(),
        last_tick: Instant::now(),
        drag_frames: FrameStats::default(),
        anim_frames: FrameStats::default(),
    }));

    // 啟動時間：只用 CPU 繪圖時 Slint 不支援「畫完一格通知我」，
    // 改成量到「事件迴圈開始跑、視窗已經顯示」為止（外部另外用 PowerShell 對照）。
    {
        let timing_out = args.timing_out.clone();
        let auto_exit = args.auto_exit;
        let ui_weak = ui.as_weak();
        slint::Timer::single_shot(Duration::ZERO, move || {
            let visible = ui_weak.upgrade().is_some_and(|u| u.window().is_visible());
            log_line(
                &timing_out,
                &format!(
                    "startup_ms={:.1} visible={visible}",
                    ms_since_process_start()
                ),
            );
            if auto_exit {
                let _ = slint::quit_event_loop();
            }
        });
    }

    let push = {
        let ui = ui.as_weak();
        move |s: &State| {
            if let Some(ui) = ui.upgrade() {
                ui.set_icon_cx(s.x);
                ui.set_icon_cy(s.y);
                ui.set_icon_scale(s.scale);
                ui.set_icon_opacity(s.opacity);
                ui.set_folder_hot(
                    matches!(s.phase, Phase::Dragging | Phase::Dropping) && in_folder(s.x, s.y),
                );
            }
        }
    };

    ui.on_drag_start({
        let st = st.clone();
        move || {
            let mut s = st.borrow_mut();
            if matches!(s.phase, Phase::Done | Phase::Dropping) {
                return;
            }
            s.phase = Phase::Dragging;
            s.samples.clear();
            s.drag_frames = FrameStats::default();
        }
    });

    ui.on_drag_move({
        let st = st.clone();
        let push = push.clone();
        move |dx, dy| {
            let mut s = st.borrow_mut();
            if s.phase != Phase::Dragging {
                return;
            }
            s.x += dx;
            s.y += dy;
            let now = Instant::now();
            let (x, y) = (s.x, s.y);
            s.samples.push((now, x, y));
            s.drag_frames.tick(now);
            s.samples
                .retain(|(t, _, _)| now - *t < Duration::from_millis(80));
            push(&s);
        }
    });

    ui.on_drag_end({
        let st = st.clone();
        let ui_weak = ui.as_weak();
        let timing_out = args.timing_out.clone();
        move || {
            let mut s = st.borrow_mut();
            if s.phase != Phase::Dragging {
                return;
            }
            // 放手瞬間的速度，交給彈簧接手
            if let (Some(a), Some(b)) = (s.samples.first().copied(), s.samples.last().copied()) {
                let dt = (b.0 - a.0).as_secs_f32();
                if dt > 0.005 {
                    s.vx = (b.1 - a.1) / dt;
                    s.vy = (b.2 - a.2) / dt;
                }
            }
            let summary = s.drag_frames.summary();
            log_line(&timing_out, &format!("drag: {summary}"));
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_status(format!("拖曳：{summary}").into());
            }
            s.phase = if in_folder(s.x, s.y) {
                Phase::Dropping
            } else {
                Phase::Returning
            };
            s.anim_frames = FrameStats::default();
            s.last_tick = Instant::now();
        }
    });

    // 彈簧動畫：用實際經過的時間算，不假設固定幀率
    let timer = slint::Timer::default();
    {
        let st = st.clone();
        let ui_weak = ui.as_weak();
        let timing_out = args.timing_out.clone();
        let payload = payload.map(Rc::new);
        let spring = Spring {
            response: 0.38,
            damping: 0.78,
        };
        let fold = Spring {
            response: 0.30,
            damping: 1.0,
        };
        timer.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(4),
            move || {
                let mut s = st.borrow_mut();
                let now = Instant::now();
                let dt = (now - s.last_tick).as_secs_f32().min(1.0 / 30.0);
                s.last_tick = now;
                if matches!(s.phase, Phase::Returning | Phase::Dropping) {
                    s.anim_frames.tick(now);
                }
                match s.phase {
                    Phase::Returning => {
                        let (mut x, mut vx, mut y, mut vy) = (s.x, s.vx, s.y, s.vy);
                        spring.step(&mut x, &mut vx, HOME.0, dt);
                        spring.step(&mut y, &mut vy, HOME.1, dt);
                        (s.x, s.vx, s.y, s.vy) = (x, vx, y, vy);
                        let still = (x - HOME.0).abs() < 0.3
                            && (y - HOME.1).abs() < 0.3
                            && vx.abs() < 5.0
                            && vy.abs() < 5.0;
                        if still {
                            (s.x, s.y, s.vx, s.vy) = (HOME.0, HOME.1, 0.0, 0.0);
                            s.phase = Phase::Idle;
                            let summary = s.anim_frames.summary();
                            log_line(&timing_out, &format!("spring-back: {summary}"));
                            if let Some(ui) = ui_weak.upgrade() {
                                ui.set_status(format!("回彈：{summary}").into());
                            }
                        }
                        push(&s);
                    }
                    Phase::Dropping => {
                        let (cx, cy) = ((FOLDER.0 + FOLDER.2) / 2.0, (FOLDER.1 + FOLDER.3) / 2.0);
                        let (mut x, mut vx, mut y, mut vy, mut sc, mut vs) =
                            (s.x, s.vx, s.y, s.vy, s.scale, s.vs);
                        fold.step(&mut x, &mut vx, cx, dt);
                        fold.step(&mut y, &mut vy, cy, dt);
                        fold.step(&mut sc, &mut vs, 0.35, dt);
                        (s.x, s.vx, s.y, s.vy, s.scale, s.vs) = (x, vx, y, vy, sc, vs);
                        s.opacity = ((sc - 0.35) / 0.65).clamp(0.0, 1.0);
                        if sc < 0.37 && vs.abs() < 0.05 {
                            let summary = s.anim_frames.summary();
                            log_line(&timing_out, &format!("drop: {summary}"));
                            if let Some(ui) = ui_weak.upgrade() {
                                ui.set_status("安裝中…".into());
                            }
                            s.phase = Phase::Done;
                            start_install(payload.clone(), ui_weak.clone(), timing_out.clone());
                        }
                        push(&s);
                    }
                    _ => {}
                }
            },
        );
    }

    ui.run().expect("事件迴圈出錯");
}

fn start_install(payload: Option<Rc<Payload>>, ui: slint::Weak<Main>, timing_out: Option<PathBuf>) {
    let Some(p) = payload else {
        if let Some(ui) = ui.upgrade() {
            ui.set_status("沒有負載可以裝".into());
        }
        return;
    };
    let p = Payload {
        exe: p.exe.clone(),
        offset: p.offset,
        header: p.header,
    };
    let dest = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.join("exp01-install")))
        .unwrap_or_else(|| PathBuf::from("exp01-install"));
    std::thread::spawn(move || {
        let _ = std::fs::remove_dir_all(&dest);
        let msg = match extract(&p, &dest) {
            Ok(r) => {
                let line = format!(
                    "裝好了：{} 個檔案，{}，用了 {:.0} ms（{}）",
                    r.files,
                    mb(r.bytes),
                    r.elapsed.as_secs_f64() * 1000.0,
                    dest.display()
                );
                log_line(&timing_out, &format!("install: {line}"));
                line
            }
            Err(e) => format!("安裝失敗：{e}"),
        };
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = ui.upgrade() {
                ui.set_status(msg.into());
            }
        });
    });
}
