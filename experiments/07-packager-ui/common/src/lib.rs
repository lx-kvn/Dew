//! 三個打包工具雛形共用的東西：掃資料夾、猜名稱和主程式、挖圖示、近似的 G3 圓角、
//! 檔案對話框、假打包。
//!
//! **假打包不寫任何檔案**：這個實驗只比畫面，打包核心是 M2 第 2 步的事。

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW,
};
use windows::Win32::System::Com::*;
use windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON};
use windows::core::{HSTRING, Interface, PCWSTR, w};

// ---------- 掃資料夾 ----------

#[derive(Clone)]
pub struct Scan {
    pub dir: PathBuf,
    pub files: usize,
    pub bytes: u64,
    /// 資料夾裡所有 exe 的相對路徑（`/` 分隔），照路徑排序。
    pub exes: Vec<String>,
    exe_sizes: Vec<u64>,
}

pub fn scan(dir: &Path) -> std::io::Result<Scan> {
    let mut s = Scan {
        dir: dir.to_path_buf(),
        files: 0,
        bytes: 0,
        exes: Vec::new(),
        exe_sizes: Vec::new(),
    };
    let mut stack = vec![dir.to_path_buf()];
    let mut exes = Vec::new();
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d)? {
            let e = e?;
            let ty = e.file_type()?;
            if ty.is_dir() {
                stack.push(e.path());
            } else if ty.is_file() {
                let len = e.metadata()?.len();
                s.files += 1;
                s.bytes += len;
                let p = e.path();
                if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")) {
                    let rel = p.strip_prefix(dir).unwrap_or(&p);
                    let rel = rel.to_string_lossy().replace('\\', "/");
                    exes.push((rel, len));
                }
            }
        }
    }
    exes.sort();
    s.exes = exes.iter().map(|e| e.0.clone()).collect();
    s.exe_sizes = exes.iter().map(|e| e.1).collect();
    Ok(s)
}

impl Scan {
    /// 猜主程式：檔名跟資料夾同名的優先，其次是最大的那支；看起來像安裝、更新、
    /// 解除安裝、當機回報的排後面。
    pub fn guess_main(&self) -> Option<usize> {
        let folder = self
            .dir
            .file_name()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let helper = |p: &str| {
            let p = p.to_lowercase();
            ["unins", "setup", "update", "crash", "helper", "install"]
                .iter()
                .any(|k| p.contains(k))
        };
        (0..self.exes.len()).max_by_key(|&i| {
            let p = &self.exes[i];
            let stem = Path::new(p)
                .file_stem()
                .map(|s| s.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            let same =
                !folder.is_empty() && (folder.starts_with(&stem) || stem.starts_with(&folder));
            (!helper(p), same, !p.contains('/'), self.exe_sizes[i])
        })
    }

    /// 猜程式名稱：主程式的「產品名稱」，沒有就用主程式檔名。
    pub fn guess_name(&self, main: usize) -> String {
        let exe = self.dir.join(&self.exes[main]);
        version_string(&exe, "ProductName")
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| {
                Path::new(&self.exes[main])
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default()
            })
    }

    pub fn main_path(&self, main: usize) -> PathBuf {
        self.dir.join(&self.exes[main])
    }
}

/// 主程式的產品版本，例如 `0.2.0`（後面的 `.0` 拿掉）。
pub fn exe_version(exe: &Path) -> Option<String> {
    if let Some(s) = version_string(exe, "ProductVersion").filter(|s| !s.trim().is_empty()) {
        return Some(s.trim().to_string());
    }
    let data = version_block(exe)?;
    let mut ptr = std::ptr::null_mut();
    let mut len = 0u32;
    // SAFETY: data 活到函式結束，VerQueryValueW 回傳的指標指進 data 裡
    unsafe {
        if !VerQueryValueW(data.as_ptr().cast(), w!("\\"), &mut ptr, &mut len).as_bool()
            || (len as usize) < size_of::<VS_FIXEDFILEINFO>()
        {
            return None;
        }
        let fi = &*(ptr as *const VS_FIXEDFILEINFO);
        let v = [
            fi.dwProductVersionMS >> 16,
            fi.dwProductVersionMS & 0xffff,
            fi.dwProductVersionLS >> 16,
            fi.dwProductVersionLS & 0xffff,
        ];
        if v == [0; 4] {
            return None;
        }
        let n = if v[3] == 0 { 3 } else { 4 };
        Some(
            v[..n]
                .iter()
                .map(|x| x.to_string())
                .collect::<Vec<_>>()
                .join("."),
        )
    }
}

fn version_block(exe: &Path) -> Option<Vec<u8>> {
    let path = HSTRING::from(exe.as_os_str());
    // SAFETY: path 以 0 結尾、活到函式結束；data 的長度就是傳進去的長度
    unsafe {
        let size = GetFileVersionInfoSizeW(&path, None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(&path, None, size, data.as_mut_ptr().cast()).ok()?;
        Some(data)
    }
}

fn version_string(exe: &Path, key: &str) -> Option<String> {
    let data = version_block(exe)?;
    let mut ptr = std::ptr::null_mut();
    let mut len = 0u32;
    // SAFETY: data 活到函式結束，VerQueryValueW 回傳的指標指進 data 裡、長度是 len
    unsafe {
        if !VerQueryValueW(
            data.as_ptr().cast(),
            w!("\\VarFileInfo\\Translation"),
            &mut ptr,
            &mut len,
        )
        .as_bool()
            || len < 4
        {
            return None;
        }
        let lang = *(ptr as *const u16);
        let cp = *(ptr as *const u16).add(1);
        let q = HSTRING::from(format!("\\StringFileInfo\\{lang:04x}{cp:04x}\\{key}"));
        if !VerQueryValueW(data.as_ptr().cast(), &q, &mut ptr, &mut len).as_bool() || len == 0 {
            return None;
        }
        let s = std::slice::from_raw_parts(ptr as *const u16, len as usize);
        let s = s.split(|&c| c == 0).next().unwrap_or(&[]);
        // 有些程式的版本資訊後面補了一串空白（使用者實測：名稱後面多一大段空格）
        Some(String::from_utf16_lossy(s).trim().to_string())
    }
}

pub fn fmt_size(bytes: u64) -> String {
    let mb = bytes as f64 / 1024.0 / 1024.0;
    if mb >= 1.0 {
        format!("{mb:.1} MB")
    } else {
        format!("{:.0} KB", (bytes as f64 / 1024.0).max(1.0))
    }
}

/// 預設的輸出檔名，例如「Haze 0.2.0 安裝檔.exe」。
pub fn default_output_name(name: &str, version: &str) -> String {
    let bad = |c: char| "\\/:*?\"<>|".contains(c) || c.is_control();
    let s: String = format!("{} {} 安裝檔", name.trim(), version.trim())
        .chars()
        .filter(|&c| !bad(c))
        .collect();
    format!("{}.exe", s.trim())
}

// ---------- 圖示 ----------

/// 沒有預乘透明度的 RGBA。
#[derive(Clone)]
pub struct Rgba {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

fn wic() -> Option<IWICImagingFactory> {
    // SAFETY: 呼叫端已經初始化 COM（三個雛形都在 main 開頭做）
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok() }
}

fn to_rgba(wic: &IWICImagingFactory, src: &IWICBitmapSource) -> Option<Rgba> {
    // SAFETY: 一般 WIC 呼叫，buf 的長度就是傳給 CopyPixels 的長度
    unsafe {
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(
            src,
            &GUID_WICPixelFormat32bppRGBA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeMedianCut,
        )
        .ok()?;
        let (mut w, mut h) = (0, 0);
        conv.GetSize(&mut w, &mut h).ok()?;
        let mut px = vec![0u8; (w * h * 4) as usize];
        conv.CopyPixels(std::ptr::null(), w * 4, &mut px).ok()?;
        Some(Rgba { w, h, px })
    }
}

/// 從 exe 挖第一個圖示（256 px）。
pub fn icon_from_exe(exe: &Path) -> Option<Rgba> {
    let wic = wic()?;
    let path = HSTRING::from(exe.as_os_str());
    let mut large = HICON::default();
    // SAFETY: path 活到函式結束；HICON 用完就 DestroyIcon
    unsafe {
        let hr = SHDefExtractIconW(&path, 0, 0, Some(&mut large), None, 256);
        if hr.is_err() || large.is_invalid() {
            return None;
        }
        let bmp = wic.CreateBitmapFromHICON(large).ok();
        let _ = DestroyIcon(large);
        to_rgba(&wic, &bmp?.cast().ok()?)
    }
}

/// 讀打包的人自己放的 PNG。
pub fn icon_from_png(path: &Path) -> Option<Rgba> {
    let wic = wic()?;
    let path = HSTRING::from(path.as_os_str());
    // SAFETY: 一般 WIC 呼叫
    unsafe {
        let dec = wic
            .CreateDecoderFromFilename(
                &path,
                None,
                GENERIC_READ_ACCESS,
                WICDecodeMetadataCacheOnLoad,
            )
            .ok()?;
        let frame = dec.GetFrame(0).ok()?;
        to_rgba(&wic, &frame.cast().ok()?)
    }
}

const GENERIC_READ_ACCESS: windows::Win32::Foundation::GENERIC_ACCESS_RIGHTS =
    windows::Win32::Foundation::GENERIC_READ;

fn sample(src: &Rgba, x: f32, y: f32) -> [f32; 4] {
    // 雙線性，用預乘透明度算，邊緣才不會有黑邊
    let fx = (x - 0.5).clamp(0.0, (src.w - 1) as f32);
    let fy = (y - 0.5).clamp(0.0, (src.h - 1) as f32);
    let (x0, y0) = (fx.floor() as u32, fy.floor() as u32);
    let (x1, y1) = ((x0 + 1).min(src.w - 1), (y0 + 1).min(src.h - 1));
    let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
    let get = |x: u32, y: u32| {
        let i = ((y * src.w + x) * 4) as usize;
        let a = src.px[i + 3] as f32 / 255.0;
        [
            src.px[i] as f32 * a,
            src.px[i + 1] as f32 * a,
            src.px[i + 2] as f32 * a,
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

/// **近似**的 Apple 圓角：用 n = 5 的超橢圓代替真正的 G3 曲線（M2 第 3 步會換成
/// `../素材/App Icon 範本/App Icon 曲線範本.svg` 的路徑）。版面照範本：1024 的畫布裡
/// 形狀 840、四邊各留 92。原圖縮放到蓋滿形狀，形狀外變透明。輸出 256×256。
pub fn round_g3(src: &Rgba) -> Rgba {
    const S: u32 = 256;
    let side = S as f32 * 840.0 / 1024.0;
    let off = S as f32 * 92.0 / 1024.0;
    let mut px = vec![0u8; (S * S * 4) as usize];
    let scale = src.w.min(src.h) as f32 / side;
    for y in 0..S {
        for x in 0..S {
            // 4×4 超取樣算覆蓋率
            let mut cover = 0.0;
            for sy in 0..4 {
                for sx in 0..4 {
                    let u = ((x as f32 + (sx as f32 + 0.5) / 4.0) - off) / side * 2.0 - 1.0;
                    let v = ((y as f32 + (sy as f32 + 0.5) / 4.0) - off) / side * 2.0 - 1.0;
                    if u.abs().powi(5) + v.abs().powi(5) <= 1.0 {
                        cover += 1.0 / 16.0;
                    }
                }
            }
            if cover == 0.0 {
                continue;
            }
            let c = sample(
                src,
                (x as f32 + 0.5 - off) * scale,
                (y as f32 + 0.5 - off) * scale,
            );
            let a = c[3] * cover;
            let i = ((y * S + x) * 4) as usize;
            if c[3] > 0.0 {
                px[i] = (c[0] / c[3]).round().min(255.0) as u8;
                px[i + 1] = (c[1] / c[3]).round().min(255.0) as u8;
                px[i + 2] = (c[2] / c[3]).round().min(255.0) as u8;
            }
            px[i + 3] = (a * 255.0).round() as u8;
        }
    }
    Rgba { w: S, h: S, px }
}

// ---------- 對話框 ----------

fn owner(h: Option<HWND>) -> HWND {
    // SAFETY: 只是拿目前作用中的視窗
    h.unwrap_or_else(|| unsafe { GetActiveWindow() })
}

fn result_path(item: &IShellItem) -> Option<PathBuf> {
    // SAFETY: GetDisplayName 回傳的字串用 CoTaskMemFree 釋放
    unsafe {
        let p = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s.map(PathBuf::from)
    }
}

/// 選資料夾（系統的「選取資料夾」對話框）。
pub fn pick_folder(h: Option<HWND>) -> Option<PathBuf> {
    // SAFETY: 一般 COM 呼叫
    unsafe {
        let d: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        d.SetOptions(d.GetOptions().ok()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)
            .ok()?;
        d.SetTitle(w!("選擇要打包的資料夾")).ok()?;
        d.Show(Some(owner(h))).ok()?;
        result_path(&d.GetResult().ok()?)
    }
}

/// 選一張 PNG 當圖示。
pub fn pick_png(h: Option<HWND>) -> Option<PathBuf> {
    // SAFETY: 一般 COM 呼叫；filter 的字串是靜態的
    unsafe {
        let d: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let f = [COMDLG_FILTERSPEC {
            pszName: w!("PNG 圖片"),
            pszSpec: w!("*.png"),
        }];
        d.SetFileTypes(&f).ok()?;
        d.SetTitle(w!("選擇圖示")).ok()?;
        d.Show(Some(owner(h))).ok()?;
        result_path(&d.GetResult().ok()?)
    }
}

/// 選安裝檔要存在哪裡。
pub fn pick_save(h: Option<HWND>, default_name: &str) -> Option<PathBuf> {
    // SAFETY: 一般 COM 呼叫；filter 的字串是靜態的，name 活到函式結束
    unsafe {
        let d: IFileSaveDialog =
            CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let f = [COMDLG_FILTERSPEC {
            pszName: w!("應用程式"),
            pszSpec: w!("*.exe"),
        }];
        d.SetFileTypes(&f).ok()?;
        d.SetDefaultExtension(w!("exe")).ok()?;
        let name = HSTRING::from(default_name);
        d.SetFileName(PCWSTR(name.as_ptr())).ok()?;
        d.SetTitle(w!("儲存安裝檔")).ok()?;
        d.Show(Some(owner(h))).ok()?;
        result_path(&d.GetResult().ok()?)
    }
}

/// 打開輸出的資料夾（假打包沒有真的檔案可以選取）。
pub fn reveal(out: &Path) {
    if let Some(dir) = out.parent() {
        let _ = std::process::Command::new("explorer").arg(dir).spawn();
    }
}

// ---------- 假打包 ----------

/// 假裝打包：跑大約 0.8 秒＋每 MB 0.15 秒，進度照真的會有的三段報。
/// `progress(比例, 這一段在做什麼)` 回傳 `false` 就取消。**不寫任何檔案。**
pub fn fake_pack(scan: &Scan, mut progress: impl FnMut(f32, &str) -> bool) -> Result<(), String> {
    let mb = scan.bytes as f32 / 1024.0 / 1024.0;
    let total = 0.8 + mb * 0.15;
    let stages = [
        (0.08, "正在整理檔案"),
        (0.92, "正在壓縮"),
        (1.0, "正在寫入安裝檔"),
    ];
    let t0 = Instant::now();
    loop {
        let t = t0.elapsed().as_secs_f32() / total;
        let p = t.min(1.0);
        let label = stages
            .iter()
            .find(|s| p <= s.0)
            .map_or("正在寫入安裝檔", |s| s.1);
        if !progress(p, label) {
            return Err("已取消".into());
        }
        if p >= 1.0 {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

// ---------- 量時間 ----------

/// 從程序建立到現在幾 ms（給 `--timing-out` 用）。
pub fn ms_since_process_start() -> f64 {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let (mut c, mut e, mut k, mut u) = Default::default();
    // SAFETY: 輸出參數都是本函式擁有的
    unsafe {
        let _ = GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u);
        let now = GetSystemTimePreciseAsFileTime();
        let f = |t: FILETIME| ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64;
        (f(now) - f(c)) as f64 / 10_000.0
    }
}
