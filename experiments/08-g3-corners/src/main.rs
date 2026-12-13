//! 實驗 08：G3 圓角（Apple 連續曲率）跟一般圓角、超橢圓比，縮小後看不看得出差別。
//!
//! 跑法（在本資料夾）：`cargo run --release -- [曲線範本.svg] [輸出資料夾]`
//! 預設讀 `../../../素材/App Icon 範本/App Icon 曲線範本.svg`，輸出到 `results/`。
//!
//! 做法跟之後打包核心要做的一樣：在 256 px 上用形狀切出圖示（安裝檔清單裡放的就是 256 px 的 PNG），
//! 再用面積平均縮成各種大小，模擬安裝畫面和工作列把它縮小顯示。

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::{SHCreateMemStream, SHDefExtractIconW};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON};
use windows::core::{HSTRING, Interface};

/// 安裝清單裡放的圖示大小。
const BASE: u32 = 256;
/// 縮小後要看的大小：安裝畫面 128（150% 縮放是 192，這裡看 128 和 64）、工作列和視窗標題 48／32／24／16。
const SIZES: [u32; 7] = [256, 128, 64, 48, 32, 24, 16];

// ---------- 圖片 ----------

#[derive(Clone)]
struct Rgba {
    w: u32,
    h: u32,
    /// RGBA，沒有預乘。
    px: Vec<u8>,
}

fn wic() -> IWICImagingFactory {
    // SAFETY: main 開頭已經初始化 COM。
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).unwrap() }
}

fn to_rgba(wic: &IWICImagingFactory, src: &IWICBitmapSource) -> Rgba {
    // SAFETY: 一般 WIC 呼叫，px 的長度就是傳給 CopyPixels 的長度。
    unsafe {
        let conv = wic.CreateFormatConverter().unwrap();
        conv.Initialize(
            src,
            &GUID_WICPixelFormat32bppRGBA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeMedianCut,
        )
        .unwrap();
        let (mut w, mut h) = (0, 0);
        conv.GetSize(&mut w, &mut h).unwrap();
        let mut px = vec![0u8; (w * h * 4) as usize];
        conv.CopyPixels(std::ptr::null(), w * 4, &mut px).unwrap();
        Rgba { w, h, px }
    }
}

fn icon_from_exe(exe: &Path) -> Option<Rgba> {
    let wic = wic();
    let path = HSTRING::from(exe.as_os_str());
    let mut large = HICON::default();
    // SAFETY: path 活到函式結束；HICON 用完就 DestroyIcon。
    unsafe {
        let hr = SHDefExtractIconW(&path, 0, 0, Some(&mut large), None, 256);
        if hr.is_err() || large.is_invalid() {
            return None;
        }
        let bmp = wic.CreateBitmapFromHICON(large).ok();
        let _ = DestroyIcon(large);
        Some(to_rgba(&wic, &bmp?.cast().ok()?))
    }
}

fn load_png(p: &Path) -> Option<Rgba> {
    let wic = wic();
    let path = HSTRING::from(p.as_os_str());
    // SAFETY: 一般 WIC 呼叫。
    unsafe {
        let dec = wic
            .CreateDecoderFromFilename(&path, None, GENERIC_READ, WICDecodeMetadataCacheOnLoad)
            .ok()?;
        let frame = dec.GetFrame(0).ok()?;
        Some(to_rgba(&wic, &frame.cast().ok()?))
    }
}

fn save_png(img: &Rgba, path: &Path) {
    let wic = wic();
    // WIC 的 PNG 編碼器一定吃 BGRA，先換順序。
    let mut bgra = img.px.clone();
    for p in bgra.chunks_exact_mut(4) {
        p.swap(0, 2);
    }
    // SAFETY: 一般 WIC 呼叫；bgra 活到函式結束，stride × 高 = 長度；讀回 stream 時 buf 長度就是傳給 Read 的長度。
    let bytes = unsafe {
        let bmp = wic
            .CreateBitmapFromMemory(
                img.w,
                img.h,
                &GUID_WICPixelFormat32bppBGRA,
                img.w * 4,
                &bgra,
            )
            .unwrap();
        let stream = SHCreateMemStream(None).unwrap();
        let enc = wic
            .CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())
            .unwrap();
        enc.Initialize(&stream, WICBitmapEncoderNoCache).unwrap();
        let mut frame = None;
        enc.CreateNewFrame(&mut frame, std::ptr::null_mut())
            .unwrap();
        let frame = frame.unwrap();
        frame.Initialize(None).unwrap();
        frame.SetSize(img.w, img.h).unwrap();
        let mut fmt = GUID_WICPixelFormat32bppBGRA;
        frame.SetPixelFormat(&mut fmt).unwrap();
        frame.WriteSource(&bmp, std::ptr::null()).unwrap();
        frame.Commit().unwrap();
        enc.Commit().unwrap();
        let mut len = 0u64;
        stream.Seek(0, STREAM_SEEK_END, Some(&mut len)).unwrap();
        stream.Seek(0, STREAM_SEEK_SET, None).unwrap();
        let mut buf = vec![0u8; len as usize];
        let mut got = 0u32;
        stream
            .Read(buf.as_mut_ptr().cast(), buf.len() as u32, Some(&mut got))
            .ok()
            .unwrap();
        buf.truncate(got as usize);
        buf
    };
    std::fs::write(path, bytes).unwrap();
}

/// 雙線性取樣，用預乘透明度算（邊緣才不會有黑邊）。回傳預乘的 0～1。
fn sample(src: &Rgba, x: f64, y: f64) -> [f64; 4] {
    let fx = (x - 0.5).clamp(0.0, (src.w - 1) as f64);
    let fy = (y - 0.5).clamp(0.0, (src.h - 1) as f64);
    let (x0, y0) = (fx.floor() as u32, fy.floor() as u32);
    let (x1, y1) = ((x0 + 1).min(src.w - 1), (y0 + 1).min(src.h - 1));
    let (tx, ty) = (fx - x0 as f64, fy - y0 as f64);
    let get = |x: u32, y: u32| {
        let i = ((y * src.w + x) * 4) as usize;
        let a = src.px[i + 3] as f64 / 255.0;
        [
            src.px[i] as f64 / 255.0 * a,
            src.px[i + 1] as f64 / 255.0 * a,
            src.px[i + 2] as f64 / 255.0 * a,
            a,
        ]
    };
    let (a, b, c, d) = (get(x0, y0), get(x1, y0), get(x0, y1), get(x1, y1));
    let mut o = [0.0; 4];
    for k in 0..4 {
        o[k] = (a[k] * (1.0 - tx) + b[k] * tx) * (1.0 - ty) + (c[k] * (1.0 - tx) + d[k] * tx) * ty;
    }
    o
}

/// 面積平均縮小（預乘透明度算）。
fn downscale(src: &Rgba, size: u32) -> Rgba {
    if size == src.w {
        return src.clone();
    }
    let r = src.w as f64 / size as f64;
    let mut px = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            let (x0, x1, y0, y1) = (
                x as f64 * r,
                (x + 1) as f64 * r,
                y as f64 * r,
                (y + 1) as f64 * r,
            );
            let mut acc = [0.0f64; 4];
            let mut sy = y0.floor() as u32;
            while (sy as f64) < y1 {
                let wy = (y1.min(sy as f64 + 1.0) - y0.max(sy as f64)).max(0.0);
                let mut sx = x0.floor() as u32;
                while (sx as f64) < x1 {
                    let wx = (x1.min(sx as f64 + 1.0) - x0.max(sx as f64)).max(0.0);
                    let i = ((sy * src.w + sx) * 4) as usize;
                    let a = src.px[i + 3] as f64 / 255.0;
                    let w = wx * wy;
                    acc[0] += src.px[i] as f64 * a * w;
                    acc[1] += src.px[i + 1] as f64 * a * w;
                    acc[2] += src.px[i + 2] as f64 * a * w;
                    acc[3] += a * w;
                    sx += 1;
                }
                sy += 1;
            }
            let area = r * r;
            let a = acc[3] / area;
            let i = ((y * size + x) * 4) as usize;
            if acc[3] > 0.0 {
                px[i] = (acc[0] / acc[3]).round().min(255.0) as u8;
                px[i + 1] = (acc[1] / acc[3]).round().min(255.0) as u8;
                px[i + 2] = (acc[2] / acc[3]).round().min(255.0) as u8;
            }
            px[i + 3] = (a * 255.0).round().min(255.0) as u8;
        }
    }
    Rgba {
        w: size,
        h: size,
        px,
    }
}

// ---------- 形狀 ----------

/// 單位正方形（0～1）裡的封閉多邊形。
type Poly = Vec<(f64, f64)>;

/// 讀 Affinity 匯出的 SVG：只有絕對座標的 M／C／L／Z。
/// 路徑本身在 1024 的頁面上，外面包一層 `translate(1024, 373)`，換回頁面座標再除以 1024。
fn template_poly(svg: &str) -> Poly {
    let start = svg.find(" d=\"").expect("SVG 裡找不到 path") + 4;
    let end = start + svg[start..].find('"').unwrap();
    let d = &svg[start..end];
    // 切成指令字母和數字
    let mut toks = Vec::new();
    let mut num = String::new();
    let flush = |num: &mut String, toks: &mut Vec<String>| {
        if !num.is_empty() {
            toks.push(std::mem::take(num));
        }
    };
    for c in d.chars() {
        match c {
            'M' | 'C' | 'L' | 'Z' => {
                flush(&mut num, &mut toks);
                toks.push(c.to_string());
            }
            ',' | ' ' => flush(&mut num, &mut toks),
            '-' => {
                flush(&mut num, &mut toks);
                num.push(c);
            }
            _ => num.push(c),
        }
    }
    flush(&mut num, &mut toks);

    let pt = |x: f64, y: f64| ((x + 1024.0) / 1024.0, (y + 373.0) / 1024.0);
    let mut poly: Poly = Vec::new();
    let mut i = 0;
    let mut cmd = "";
    let mut cur = (0.0, 0.0);
    let n = |i: usize| toks[i].parse::<f64>().unwrap();
    while i < toks.len() {
        if toks[i].chars().all(|c| c.is_ascii_alphabetic()) {
            cmd = if toks[i] == "M" {
                "M"
            } else if toks[i] == "C" {
                "C"
            } else if toks[i] == "L" {
                "L"
            } else {
                "Z"
            };
            i += 1;
            if cmd == "Z" {
                continue;
            }
        }
        match cmd {
            "M" | "L" => {
                cur = pt(n(i), n(i + 1));
                poly.push(cur);
                i += 2;
            }
            "C" => {
                let (c1, c2, p) = (
                    pt(n(i), n(i + 1)),
                    pt(n(i + 2), n(i + 3)),
                    pt(n(i + 4), n(i + 5)),
                );
                // 每段貝茲曲線切 24 份，在 1024 上誤差遠小於 0.1 px
                for k in 1..=24 {
                    let t = k as f64 / 24.0;
                    let u = 1.0 - t;
                    let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                    poly.push((
                        a * cur.0 + b * c1.0 + c * c2.0 + d * p.0,
                        a * cur.1 + b * c1.1 + c * c2.1 + d * p.1,
                    ));
                }
                cur = p;
                i += 6;
            }
            _ => panic!("SVG 路徑有不認得的指令"),
        }
    }
    poly
}

/// 超橢圓 |2x-1|^n + |2y-1|^n = 1（實驗 07 用 n = 5 近似 G3）。
fn superellipse(n: f64) -> Poly {
    (0..2048)
        .map(|k| {
            let t = k as f64 / 2048.0 * std::f64::consts::TAU;
            let (c, s) = (t.cos(), t.sin());
            let x = c.signum() * c.abs().powf(2.0 / n);
            let y = s.signum() * s.abs().powf(2.0 / n);
            (0.5 + x / 2.0, 0.5 + y / 2.0)
        })
        .collect()
}

/// 一般圓角（圓弧），半徑是邊長的 `r`。
fn rounded_rect(r: f64) -> Poly {
    let mut p = Vec::new();
    let corners = [
        (1.0 - r, 1.0 - r, 0.0),
        (r, 1.0 - r, 90.0),
        (r, r, 180.0),
        (1.0 - r, r, 270.0),
    ];
    for (cx, cy, a0) in corners {
        for k in 0..=128 {
            let a = (a0 + k as f64 / 128.0 * 90.0f64).to_radians();
            p.push((cx + r * a.cos(), cy + r * a.sin()));
        }
    }
    p
}

/// 多邊形在 `size` 大小的格子上，每個像素被蓋住多少（0～1）。
/// 形狀放在 `[off, off + side]` 的正方形裡。每個像素切 16 條掃描線，每條線上算精確的水平覆蓋。
fn rasterize(poly: &Poly, size: u32, off: f64, side: f64) -> Vec<f64> {
    const SUB: u32 = 16;
    let pts: Vec<(f64, f64)> = poly
        .iter()
        .map(|&(x, y)| (off + x * side, off + y * side))
        .collect();
    let mut cov = vec![0.0f64; (size * size) as usize];
    let mut xs = Vec::new();
    for row in 0..size * SUB {
        let y = (row as f64 + 0.5) / SUB as f64;
        xs.clear();
        for i in 0..pts.len() {
            let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
            if (a.1 <= y) != (b.1 <= y) {
                xs.push(a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0));
            }
        }
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let py = (row / SUB) as usize;
        for pair in xs.chunks_exact(2) {
            let (l, r) = (pair[0].max(0.0), pair[1].min(size as f64));
            if l >= r {
                continue;
            }
            let (pl, pr) = (l.floor() as usize, (r.ceil() as usize).min(size as usize));
            for px in pl..pr {
                let w = r.min(px as f64 + 1.0) - l.max(px as f64);
                if w > 0.0 {
                    cov[py * size as usize + px] += w / SUB as f64;
                }
            }
        }
    }
    cov
}

/// 用形狀切圖示：圖示縮放到填滿形狀的正方形，形狀外面透明。
fn cut(src: &Rgba, poly: &Poly, margin: bool) -> Rgba {
    let s = BASE as f64;
    let (off, side) = if margin {
        (s * 92.0 / 1024.0, s * 840.0 / 1024.0)
    } else {
        (0.0, s)
    };
    let cov = rasterize(poly, BASE, off, side);
    let scale = src.w.min(src.h) as f64 / side;
    let mut px = vec![0u8; (BASE * BASE * 4) as usize];
    for y in 0..BASE {
        for x in 0..BASE {
            let c = cov[(y * BASE + x) as usize].min(1.0);
            if c <= 0.0 {
                continue;
            }
            let p = sample(
                src,
                (x as f64 + 0.5 - off) * scale,
                (y as f64 + 0.5 - off) * scale,
            );
            let i = ((y * BASE + x) * 4) as usize;
            if p[3] > 0.0 {
                px[i] = (p[0] / p[3] * 255.0).round().min(255.0) as u8;
                px[i + 1] = (p[1] / p[3] * 255.0).round().min(255.0) as u8;
                px[i + 2] = (p[2] / p[3] * 255.0).round().min(255.0) as u8;
            }
            px[i + 3] = (p[3] * c * 255.0).round() as u8;
        }
    }
    Rgba {
        w: BASE,
        h: BASE,
        px,
    }
}

/// 不切，只照同樣的留白縮進去（對照用：原本的圖示長什麼樣子）。
fn uncut(src: &Rgba, margin: bool) -> Rgba {
    let mut sq = Rgba {
        w: BASE,
        h: BASE,
        px: vec![0u8; (BASE * BASE * 4) as usize],
    };
    let full: Poly = vec![(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
    let c = cut(src, &full, margin);
    sq.px.copy_from_slice(&c.px);
    sq
}

/// 合成的滿版方形圖示：漸層底加白色圖案，代表「本來就是方的」圖示。
fn synthetic() -> Rgba {
    let n = 512u32;
    let mut px = vec![0u8; (n * n * 4) as usize];
    for y in 0..n {
        for x in 0..n {
            let t = y as f64 / n as f64;
            let (r, g, b) = (
                0x5a as f64 * (1.0 - t) + 0x00 as f64 * t,
                0xc8 as f64 * (1.0 - t) + 0x5c as f64 * t,
                0xfa as f64 * (1.0 - t) + 0xe6 as f64 * t,
            );
            // 白色圓環
            let (dx, dy) = (x as f64 + 0.5 - 256.0, y as f64 + 0.5 - 256.0);
            let d = (dx * dx + dy * dy).sqrt();
            let ring = ((40.0 - (d - 150.0).abs()).clamp(0.0, 1.0)) * 1.0;
            let i = ((y * n + x) * 4) as usize;
            px[i] = (r * (1.0 - ring) + 255.0 * ring) as u8;
            px[i + 1] = (g * (1.0 - ring) + 255.0 * ring) as u8;
            px[i + 2] = (b * (1.0 - ring) + 255.0 * ring) as u8;
            px[i + 3] = 255;
        }
    }
    Rgba { w: n, h: n, px }
}

/// 放大看角落：三種形狀的邊在 1024 滿版上疊在一起，取左上角。
fn corner_overlay(shapes: &[(&str, &Poly, [u8; 3])]) -> Rgba {
    const S: u32 = 1024;
    const CROP: u32 = 400;
    let mut px = vec![255u8; (CROP * CROP * 4) as usize];
    for (_, poly, color) in shapes {
        let cov = rasterize(poly, S, 0.0, S as f64);
        for y in 0..CROP {
            for x in 0..CROP {
                let c = cov[(y * S + x) as usize];
                // 邊緣 = 覆蓋率在中間的像素，拿它畫線（約 1～2 px 粗）
                let edge = 1.0 - (c - 0.5).abs() * 2.0;
                if edge > 0.0 {
                    let i = ((y * CROP + x) * 4) as usize;
                    for k in 0..3 {
                        px[i + k] =
                            (px[i + k] as f64 * (1.0 - edge) + color[k] as f64 * edge) as u8;
                    }
                }
            }
        }
    }
    Rgba {
        w: CROP,
        h: CROP,
        px,
    }
}

fn main() {
    // SAFETY: 整個程式只有這條執行緒用 COM，開頭初始化一次。
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap() };
    let args: Vec<String> = std::env::args().skip(1).collect();
    let svg_path = PathBuf::from(
        args.first()
            .cloned()
            .unwrap_or_else(|| "../../../素材/App Icon 範本/App Icon 曲線範本.svg".into()),
    );
    let out = PathBuf::from(args.get(1).cloned().unwrap_or_else(|| "results".into()));
    std::fs::create_dir_all(&out).unwrap();
    let svg = std::fs::read_to_string(&svg_path).expect("讀不到曲線範本 SVG");

    let g3 = template_poly(&svg);
    let (minx, maxx) = g3
        .iter()
        .fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p.0), b.max(p.0)));
    let (miny, maxy) = g3
        .iter()
        .fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p.1), b.max(p.1)));
    println!(
        "範本：{} 個點，範圍 x {minx:.4}～{maxx:.4}、y {miny:.4}～{maxy:.4}",
        g3.len()
    );
    let se5 = superellipse(5.0);
    let rr = rounded_rect(0.2237);

    let shapes: [(&str, &str, &Poly); 3] = [
        ("g3", "Apple 範本（G3）", &g3),
        ("se5", "超橢圓 n=5（實驗 07）", &se5),
        ("round", "一般圓角（半徑 22.37%）", &rr),
    ];
    save_png(
        &corner_overlay(&[
            ("g3", &g3, [0, 0, 0]),
            ("se5", &se5, [255, 59, 48]),
            ("round", &rr, [0, 122, 255]),
        ]),
        &out.join("corner-overlay.png"),
    );

    let sysroot = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    let mut sources: Vec<(&str, &str, Rgba)> = vec![("square", "滿版方形（合成）", synthetic())];
    if let Some(i) = icon_from_exe(Path::new("../../../實驗/測試資料/haze-0.2.0/Haze.exe")) {
        sources.push(("haze", "Haze（本來就有圓角）", i));
    }
    if let Some(i) = icon_from_exe(&Path::new(&sysroot).join("System32").join("notepad.exe")) {
        sources.push(("notepad", "記事本（Windows 風格、不是方的）", i));
    }
    // 第三個參數之後可以再給自己的 PNG
    for p in args.iter().skip(2) {
        if let Some(i) = load_png(Path::new(p)) {
            sources.push(("custom", "自己給的 PNG", i));
        }
    }

    let mut html = String::new();
    html.push_str(HTML_HEAD);
    html.push_str("<h2>角落放大（1024 滿版的左上角）</h2><p>黑：Apple 範本　紅：超橢圓 n=5　藍：一般圓角</p><img class=raw src=\"corner-overlay.png\">");
    for (sid, sname, src) in &sources {
        let _ = write!(html, "<h2>{sname}</h2>");
        for margin in [true, false] {
            let mname = if margin {
                "留白（照範本：形狀 840／1024，四邊留 92）"
            } else {
                "滿版（形狀撐滿 1024）"
            };
            let _ = write!(html, "<h3>{mname}</h3><table><tr><th></th>");
            for s in SIZES {
                let _ = write!(html, "<th>{s}</th>");
            }
            html.push_str("<th>32 放大 4 倍</th><th>24 放大 4 倍</th></tr>");
            let mut rows: Vec<(String, String)> = vec![("orig".into(), "原圖（不切）".into())];
            rows.extend(
                shapes
                    .iter()
                    .map(|(k, n, _)| (k.to_string(), n.to_string())),
            );
            for (k, name) in rows {
                let base = if k == "orig" {
                    uncut(src, margin)
                } else {
                    let poly = shapes.iter().find(|s| s.0 == k).unwrap().2;
                    cut(src, poly, margin)
                };
                let _ = write!(html, "<tr><td>{name}</td>");
                for s in SIZES {
                    let f = format!("{sid}-{k}-{}-{s}.png", if margin { "m" } else { "f" });
                    save_png(&downscale(&base, s), &out.join(&f));
                    let _ = write!(html, "<td><img class=raw src=\"{f}\"></td>");
                }
                for s in [32, 24] {
                    let f = format!("{sid}-{k}-{}-{s}.png", if margin { "m" } else { "f" });
                    let _ = write!(html, "<td><img class=zoom data-z=4 src=\"{f}\"></td>");
                }
                html.push_str("</tr>");
            }
            html.push_str("</table>");
        }
    }
    // 量差多少：同一張滿版方形圖，G3 跟另外兩種在各大小下透明度差超過 10% 的像素數和最大差
    let sq = synthetic();
    let g3m = cut(&sq, &g3, true);
    println!("跟 Apple 範本比（留白版，透明度差 > 10% 的像素數／最大差）：");
    html.push_str("<h2>跟 Apple 範本差多少（滿版方形圖、留白版）</h2><table><tr><th>大小</th><th>超橢圓 n=5</th><th>一般圓角</th></tr>");
    for s in SIZES {
        let a = downscale(&g3m, s);
        let mut row = format!("<tr><td>{s}</td>");
        let mut line = format!("  {s:>3}:");
        for poly in [&se5, &rr] {
            let b = downscale(&cut(&sq, poly, true), s);
            let (mut n, mut mx) = (0, 0i32);
            for i in (3..a.px.len()).step_by(4) {
                let d = (a.px[i] as i32 - b.px[i] as i32).abs();
                mx = mx.max(d);
                if d > 25 {
                    n += 1;
                }
            }
            let _ = write!(row, "<td>{n} 格，最大 {:.0}%</td>", mx as f64 / 2.55);
            let _ = write!(line, "  {n} 格／{:.0}%", mx as f64 / 2.55);
        }
        println!("{line}");
        html.push_str(&row);
        html.push_str("</tr>");
    }
    html.push_str("</table>");
    html.push_str(HTML_TAIL);
    std::fs::write(out.join("index.html"), html).unwrap();
    println!("輸出到 {}", out.display());
}

const HTML_HEAD: &str = r#"<!DOCTYPE html><html lang="zh-Hant"><meta charset="utf-8"><title>實驗 08：G3 圓角</title>
<style>
body{font:14px "Segoe UI","Microsoft JhengHei UI",sans-serif;margin:24px;background:#f5f5f7;color:#1d1d1f}
body.dark{background:#1f1f1f;color:#f5f5f7}
table{border-collapse:collapse;margin-bottom:24px}td,th{padding:8px 10px;text-align:center;vertical-align:middle}
td:first-child{text-align:left;white-space:nowrap}
.zoom{image-rendering:pixelated}
button{font:inherit;padding:6px 14px;border-radius:8px;border:0;background:#0a84ff;color:#fff}
</style>
<p><button onclick="document.body.classList.toggle('dark')">切換深色／淺色背景</button>　圖片照螢幕的實際像素顯示（不受 Windows 縮放影響），「放大 4 倍」是一格一格放大看邊緣。</p>
"#;

const HTML_TAIL: &str = r#"<script>
// 讓圖片一個像素對一個螢幕像素，不被 Windows 的縮放比例放大糊掉
const r = window.devicePixelRatio || 1;
for (const img of document.querySelectorAll('img')) {
  img.onload = () => {
    const z = img.classList.contains('zoom') ? Number(img.dataset.z) : 1;
    img.style.width = (img.naturalWidth * z / r) + 'px';
  };
  if (img.complete) img.onload();
}
</script></html>
"#;
