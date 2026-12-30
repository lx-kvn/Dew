//! 背景圖和箭頭的處理（任務單 197）。這個模組負責讀取、轉正、裁切、縮小和重新編碼。
//! 輸出一律由像素重新編碼，所以不含來源檔案的中繼資料。

use std::fs;
use std::path::Path;

use payload::{Aspect, ImageFormat, MAX_ARROW_LEN, MAX_BACKGROUND_LEN};
use ui::color::LIGHT_BG;
use windows::Win32::Graphics::Imaging::{
    GUID_ContainerFormatJpeg, GUID_ContainerFormatPng, GUID_WICPixelFormat24bppBGR,
    GUID_WICPixelFormat32bppBGRA, GUID_WICPixelFormat32bppPBGRA, IWICBitmapFrameDecode,
    IWICBitmapSource, IWICImagingFactory, WICBitmapCacheOnLoad, WICBitmapDitherTypeNone,
    WICBitmapEncoderNoCache, WICBitmapInterpolationModeHighQualityCubic,
    WICBitmapPaletteTypeMedianCut, WICBitmapTransformFlipHorizontal,
    WICBitmapTransformFlipVertical, WICBitmapTransformOptions, WICBitmapTransformRotate90,
    WICBitmapTransformRotate180, WICBitmapTransformRotate270, WICDecodeMetadataCacheOnLoad,
    WICJpegYCrCbSubsampling444, WICRect,
};
use windows::Win32::System::Com::StructuredStorage::{
    IPropertyBag2, PROPBAG2, PROPVARIANT, PropVariantClear,
};
use windows::Win32::System::Com::{IStream, STREAM_SEEK_END, STREAM_SEEK_SET};
use windows::Win32::System::Variant::{VARENUM, VARIANT, VT_R4, VT_UI1, VT_UI2};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::core::{GUID, Interface, PWSTR, w};

use crate::BuildError;
use crate::icon;

/// 來源圖片的大小上限。
const MAX_PICTURE_FILE: u64 = 64 << 20;
/// 來源圖片的像素數上限。
const MAX_PICTURE_PIXELS: u64 = 100_000_000;
/// 箭頭圖片的長邊上限。
const ARROW_SIDE: u32 = 256;
/// 背景圖 JPEG 品質的嘗試順序。
const JPEG_QUALITIES: [f32; 4] = [0.92, 0.85, 0.75, 0.6];
/// `PROPBAG2_TYPE_DATA`。
const PROPBAG2_TYPE_DATA: u32 = 1;

/// 背景圖裁切成 `aspect` 並縮小之後的檔案內容。`build` 和打包工具的預覽都使用這個函式。
pub fn background_image(path: &Path, aspect: Aspect) -> Result<Vec<u8>, BuildError> {
    let (bytes, format) = read_valid(path, false)?;
    match render_background(&bytes, format, aspect) {
        Ok(Some(out)) => Ok(out),
        Ok(None) => Err(bad_picture(path, false, "壓縮後的圖片仍然太大")),
        Err(e) => Err(bad_picture(path, false, e.to_string())),
    }
}

/// 最接近這張圖片的比例。
pub fn nearest_aspect(path: &Path) -> Result<Aspect, BuildError> {
    let (bytes, format) = read_valid(path, false)?;
    match oriented_size(&bytes, format) {
        Ok((w, h)) => Ok(pick_aspect(w, h)),
        Err(e) => Err(bad_picture(path, false, e.to_string())),
    }
}

/// 自訂箭頭的檔案內容。
pub fn arrow_image(path: &Path) -> Result<Vec<u8>, BuildError> {
    let (bytes, _) = read_valid(path, true)?;
    match render_arrow(&bytes) {
        Ok(Some(out)) => Ok(out),
        Ok(None) => Err(bad_picture(path, true, "圖片檔案太大")),
        Err(e) => Err(bad_picture(path, true, e.to_string())),
    }
}

fn bad_picture(path: &Path, arrow: bool, detail: impl Into<String>) -> BuildError {
    BuildError::BadPicture {
        path: path.display().to_string(),
        arrow,
        detail: detail.into(),
    }
}

/// 先看檔案大小再讀內容，然後只從檔頭確認格式和尺寸。
fn read_valid(path: &Path, arrow: bool) -> Result<(Vec<u8>, ImageFormat), BuildError> {
    let shown = path.display().to_string();
    let meta = fs::metadata(path).map_err(|source| BuildError::ReadPicture {
        path: shown.clone(),
        source,
    })?;
    if meta.len() > MAX_PICTURE_FILE {
        return Err(bad_picture(path, arrow, "檔案超過 64 MB"));
    }
    let bytes = fs::read(path).map_err(|source| BuildError::ReadPicture {
        path: shown,
        source,
    })?;
    let Some((format, w, h)) = payload::image_info(&bytes) else {
        return Err(bad_picture(path, arrow, "無法讀出圖片格式或尺寸"));
    };
    if arrow && format != ImageFormat::Png {
        return Err(bad_picture(path, arrow, "箭頭必須是 PNG 圖片"));
    }
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > MAX_PICTURE_PIXELS {
        return Err(bad_picture(path, arrow, "圖片尺寸過大"));
    }
    Ok((bytes, format))
}

fn pick_aspect(w: u32, h: u32) -> Aspect {
    let target = (f64::from(w) / f64::from(h)).ln();
    let mut best = Aspect::Standard;
    let mut best_diff = f64::INFINITY;
    for aspect in Aspect::ALL {
        let (aw, ah) = aspect.size();
        let diff = (target - (f64::from(aw) / f64::from(ah)).ln()).abs();
        if diff < best_diff {
            best_diff = diff;
            best = aspect;
        }
    }
    best
}

/// 解碼圖片的第 0 個畫格，並傳回寬和高。像素數超過上限時是錯誤。
/// 呼叫端在這個檢查通過之後才可以配置像素的記憶體。
fn decode(
    wic: &IWICImagingFactory,
    bytes: &[u8],
) -> windows::core::Result<(IWICBitmapFrameDecode, u32, u32)> {
    // SAFETY: 全部是 WIC／COM 介面呼叫。SHCreateMemStream 會複製 bytes，w 和 h 是本函式的
    // 輸出變數。
    unsafe {
        let stream =
            SHCreateMemStream(Some(bytes)).ok_or_else(windows::core::Error::from_thread)?;
        let dec =
            wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad)?;
        let frame = dec.GetFrame(0)?;
        let (mut w, mut h) = (0u32, 0u32);
        frame.GetSize(&mut w, &mut h)?;
        if w == 0 || h == 0 || u64::from(w) * u64::from(h) > MAX_PICTURE_PIXELS {
            return Err(windows::core::Error::empty());
        }
        Ok((frame, w, h))
    }
}

/// JPEG 的 EXIF 方向（1 到 8）。讀不到時當成 1。
fn exif_orientation(frame: &IWICBitmapFrameDecode, format: ImageFormat) -> u16 {
    if format != ImageFormat::Jpeg {
        return 1;
    }
    // SAFETY: 一般 COM 呼叫。
    let Ok(reader) = (unsafe { frame.GetMetadataQueryReader() }) else {
        return 1;
    };
    let mut value = PROPVARIANT::default();
    // SAFETY: 名稱是以 0 結尾的常數字串，value 是本函式的輸出變數。
    let got = unsafe { reader.GetMetadataByName(w!("/app1/ifd/{ushort=274}"), &mut value) }.is_ok();
    let mut orientation = 1;
    if got {
        // SAFETY: 讀取成功時 value 由系統填好。先確認型別是 VT_UI2，才讀 uiVal。
        unsafe {
            let inner = &value.Anonymous.Anonymous;
            if inner.vt == VT_UI2 {
                orientation = inner.Anonymous.uiVal;
            }
        }
    }
    // SAFETY: value 由本函式持有。空的值也可以清除。
    let _ = unsafe { PropVariantClear(&mut value) };
    orientation
}

/// EXIF 方向對應的 WIC 轉正選項。1 或認不得的方向回傳 `None`。
fn transform_for(orientation: u16) -> Option<WICBitmapTransformOptions> {
    let combine = |a: WICBitmapTransformOptions, b: WICBitmapTransformOptions| {
        WICBitmapTransformOptions(a.0 | b.0)
    };
    Some(match orientation {
        2 => WICBitmapTransformFlipHorizontal,
        3 => WICBitmapTransformRotate180,
        4 => WICBitmapTransformFlipVertical,
        5 => combine(
            WICBitmapTransformRotate270,
            WICBitmapTransformFlipHorizontal,
        ),
        6 => WICBitmapTransformRotate90,
        7 => combine(WICBitmapTransformRotate90, WICBitmapTransformFlipHorizontal),
        8 => WICBitmapTransformRotate270,
        _ => return None,
    })
}

/// 轉正後的圖片來源。需要轉正時先快取來源，讓 WIC 可以隨機存取。
fn oriented_source(
    wic: &IWICImagingFactory,
    frame: &IWICBitmapFrameDecode,
    format: ImageFormat,
) -> windows::core::Result<IWICBitmapSource> {
    let Some(options) = transform_for(exif_orientation(frame, format)) else {
        return frame.cast();
    };
    // SAFETY: 一般 COM 呼叫。回傳的物件持有它需要的來源。
    unsafe {
        let cached = wic.CreateBitmapFromSource(frame, WICBitmapCacheOnLoad)?;
        let flip = wic.CreateBitmapFlipRotator()?;
        flip.Initialize(&cached, options)?;
        flip.cast()
    }
}

/// 轉正之後的寬和高。只讀檔頭和中繼資料。
fn oriented_size(bytes: &[u8], format: ImageFormat) -> windows::core::Result<(u32, u32)> {
    let wic = icon::wic()?;
    let (frame, w, h) = decode(&wic, bytes)?;
    Ok(if (5..=8).contains(&exif_orientation(&frame, format)) {
        (h, w)
    } else {
        (w, h)
    })
}

/// 轉換像素格式。
fn convert(
    wic: &IWICImagingFactory,
    source: &IWICBitmapSource,
    format: &GUID,
) -> windows::core::Result<IWICBitmapSource> {
    // SAFETY: 一般 COM 呼叫。format 在呼叫期間有效。
    unsafe {
        let conv = wic.CreateFormatConverter()?;
        conv.Initialize(
            source,
            format,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeMedianCut,
        )?;
        conv.cast()
    }
}

/// 以高品質縮放成 `w`×`h`。呼叫端要傳入預乘透明度的來源。
fn scale(
    wic: &IWICImagingFactory,
    source: &IWICBitmapSource,
    w: u32,
    h: u32,
) -> windows::core::Result<IWICBitmapSource> {
    // SAFETY: 一般 COM 呼叫。
    unsafe {
        let scaler = wic.CreateBitmapScaler()?;
        scaler.Initialize(source, w, h, WICBitmapInterpolationModeHighQualityCubic)?;
        scaler.cast()
    }
}

/// 產生背景圖。任何一種編碼都超過 `MAX_BACKGROUND_LEN` 時傳回 `Ok(None)`。
fn render_background(
    bytes: &[u8],
    format: ImageFormat,
    aspect: Aspect,
) -> windows::core::Result<Option<Vec<u8>>> {
    let wic = icon::wic()?;
    let (frame, _, _) = decode(&wic, bytes)?;
    let source = oriented_source(&wic, &frame, format)?;
    let (mut sw, mut sh) = (0u32, 0u32);
    // SAFETY: sw 和 sh 是本函式的輸出變數。
    unsafe { source.GetSize(&mut sw, &mut sh)? };
    let (aw, ah) = aspect.size();
    let (x, y, cw, ch) = ui::image::cover_rect(sw, sh, aw, ah);
    let (dw, dh) = (aw * 2, ah * 2);

    // 裁切、轉成預乘透明度和縮小都由 WIC 串接，最後才複製像素。
    // SAFETY: 一般 COM 呼叫。cover_rect 傳回的範圍一定在來源圖片之內。
    let clipped: IWICBitmapSource = unsafe {
        let clip = wic.CreateBitmapClipper()?;
        clip.Initialize(
            &source,
            &WICRect {
                X: x as i32,
                Y: y as i32,
                Width: cw as i32,
                Height: ch as i32,
            },
        )?;
        clip.cast()?
    };
    let mut picture = convert(&wic, &clipped, &GUID_WICPixelFormat32bppPBGRA)?;
    // 寬和高分別取較小的值。裁切的進位誤差使其中一邊少 1 個像素時，那一邊不會被放大。
    let (w, h) = if cw > dw || ch > dh {
        let (w, h) = (cw.min(dw), ch.min(dh));
        let scaled = scale(&wic, &picture, w, h)?;
        picture = convert(&wic, &scaled, &GUID_WICPixelFormat32bppPBGRA)?;
        (w, h)
    } else {
        (cw, ch)
    };

    // w 和 h 不超過目標大小（最大 1440×1280），下面的乘法不會溢位。
    let stride = w * 4;
    let mut px = vec![0u8; stride as usize * h as usize];
    // SAFETY: px 的長度是 stride × h，WIC 由切片取得同一個長度。
    unsafe { picture.CopyPixels(std::ptr::null(), stride, &mut px)? };

    flatten(&mut px);
    let stride24 = w * 3;
    let mut bgr = vec![0u8; stride24 as usize * h as usize];
    for (dst, src) in bgr.chunks_exact_mut(3).zip(px.chunks_exact(4)) {
        dst.copy_from_slice(&src[..3]);
    }
    // SAFETY: bgr 的長度是 stride24 × h，WIC 由切片取得同一個長度，並且複製內容。
    let bitmap: IWICBitmapSource = unsafe {
        wic.CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat24bppBGR, stride24, &bgr)?
            .cast()?
    };

    // PNG 沒有失真，所以不比最高品質的 JPEG 大時使用 PNG。
    let png = encode_png24(&wic, &bitmap, w, h)?;
    let jpeg = encode_jpeg(&wic, &bitmap, w, h, JPEG_QUALITIES[0])?;
    let best = if png.len() <= jpeg.len() { png } else { jpeg };
    if best.len() <= MAX_BACKGROUND_LEN {
        return Ok(Some(best));
    }
    for &quality in &JPEG_QUALITIES[1..] {
        let jpeg = encode_jpeg(&wic, &bitmap, w, h, quality)?;
        if jpeg.len() <= MAX_BACKGROUND_LEN {
            return Ok(Some(jpeg));
        }
    }
    Ok(None)
}

/// 把預乘透明度的 BGRA 墊上 `LIGHT_BG`，變成不透明的 BGRA。
fn flatten(px: &mut [u8]) {
    let matte = [
        LIGHT_BG & 0xff,
        (LIGHT_BG >> 8) & 0xff,
        (LIGHT_BG >> 16) & 0xff,
    ];
    for p in px.chunks_exact_mut(4) {
        let a = u32::from(p[3]);
        let rest = 255 - a;
        for (c, m) in matte.iter().enumerate() {
            p[c] = (u32::from(p[c]) + (m * rest + 127) / 255).min(255) as u8;
        }
        p[3] = 255;
    }
}

fn encode_png24(
    wic: &IWICImagingFactory,
    bitmap: &IWICBitmapSource,
    w: u32,
    h: u32,
) -> windows::core::Result<Vec<u8>> {
    // SAFETY: 全部是 WIC／COM 介面呼叫。stream 和 bitmap 都活到呼叫結束。
    unsafe {
        let stream = SHCreateMemStream(None).ok_or_else(windows::core::Error::from_thread)?;
        let enc = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        enc.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        enc.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.ok_or_else(windows::core::Error::empty)?;
        frame.Initialize(None)?;
        frame.SetSize(w, h)?;
        let mut format = GUID_WICPixelFormat24bppBGR;
        frame.SetPixelFormat(&mut format)?;
        frame.WriteSource(bitmap, std::ptr::null())?;
        frame.Commit()?;
        enc.Commit()?;
        read_stream(&stream)
    }
}

/// 編碼成 4:4:4 的 JPEG。
fn encode_jpeg(
    wic: &IWICImagingFactory,
    bitmap: &IWICBitmapSource,
    w: u32,
    h: u32,
    quality: f32,
) -> windows::core::Result<Vec<u8>> {
    // SAFETY: 全部是 WIC／COM 介面呼叫。stream 和 bitmap 都活到呼叫結束。
    unsafe {
        let stream = SHCreateMemStream(None).ok_or_else(windows::core::Error::from_thread)?;
        let enc = wic.CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null())?;
        enc.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        let mut props: Option<IPropertyBag2> = None;
        enc.CreateNewFrame(&mut frame, &mut props)?;
        let frame = frame.ok_or_else(windows::core::Error::empty)?;
        let bag = props.ok_or_else(windows::core::Error::empty)?;
        write_prop(&bag, "ImageQuality", VT_R4, &variant_r4(quality))?;
        let subsampling = WICJpegYCrCbSubsampling444.0 as u8;
        write_prop(
            &bag,
            "JpegYCrCbSubsampling",
            VT_UI1,
            &variant_ui1(subsampling),
        )?;
        frame.Initialize(&bag)?;
        frame.SetSize(w, h)?;
        let mut format = GUID_WICPixelFormat24bppBGR;
        frame.SetPixelFormat(&mut format)?;
        frame.WriteSource(bitmap, std::ptr::null())?;
        frame.Commit()?;
        enc.Commit()?;
        read_stream(&stream)
    }
}

fn variant_r4(value: f32) -> VARIANT {
    let mut var = VARIANT::default();
    // SAFETY: 建構 VT_R4 的 VARIANT，只寫入這個型別對應的欄位。
    unsafe {
        let inner = &mut var.Anonymous.Anonymous;
        inner.vt = VT_R4;
        inner.Anonymous.fltVal = value;
    }
    var
}

fn variant_ui1(value: u8) -> VARIANT {
    let mut var = VARIANT::default();
    // SAFETY: 建構 VT_UI1 的 VARIANT，只寫入這個型別對應的欄位。
    unsafe {
        let inner = &mut var.Anonymous.Anonymous;
        inner.vt = VT_UI1;
        inner.Anonymous.bVal = value;
    }
    var
}

fn write_prop(
    bag: &IPropertyBag2,
    name: &str,
    vt: VARENUM,
    value: &VARIANT,
) -> windows::core::Result<()> {
    let mut wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    let prop = PROPBAG2 {
        dwType: PROPBAG2_TYPE_DATA,
        vt,
        cfType: 0,
        dwHint: 0,
        pstrName: PWSTR(wide.as_mut_ptr()),
        clsid: GUID::default(),
    };
    // SAFETY: wide 是以 0 結尾的字串，在呼叫期間有效。屬性和值各有一個，和傳入的數量 1 相同。
    unsafe { bag.Write(1, &prop, value) }
}

/// 讀出記憶體串流的全部內容。
fn read_stream(stream: &IStream) -> windows::core::Result<Vec<u8>> {
    let mut len = 0u64;
    // SAFETY: len 是本函式的輸出變數。
    unsafe {
        stream.Seek(0, STREAM_SEEK_END, Some(&mut len))?;
        stream.Seek(0, STREAM_SEEK_SET, None)?;
    }
    let len = u32::try_from(len).map_err(|_| windows::core::Error::empty())?;
    let mut buf = vec![0u8; len as usize];
    let mut got = 0u32;
    // SAFETY: buf 的長度是 len，傳給 Read 的長度也是 len。
    unsafe {
        stream
            .Read(buf.as_mut_ptr().cast(), len, Some(&mut got))
            .ok()?;
    }
    buf.truncate(got as usize);
    Ok(buf)
}

/// 產生箭頭圖片。結果超過 `MAX_ARROW_LEN` 時傳回 `Ok(None)`。
fn render_arrow(bytes: &[u8]) -> windows::core::Result<Option<Vec<u8>>> {
    let wic = icon::wic()?;
    let (frame, w, h) = decode(&wic, bytes)?;
    let mut source: IWICBitmapSource = frame.cast()?;
    if w > ARROW_SIDE || h > ARROW_SIDE {
        let ratio = f64::from(ARROW_SIDE) / f64::from(w.max(h));
        let side = |v: u32| ((f64::from(v) * ratio).round() as u32).clamp(1, ARROW_SIDE);
        // 先預乘透明度再縮小，邊緣才不會出現黑色。
        let premultiplied = convert(&wic, &source, &GUID_WICPixelFormat32bppPBGRA)?;
        source = scale(&wic, &premultiplied, side(w), side(h))?;
    }
    let source = convert(&wic, &source, &GUID_WICPixelFormat32bppBGRA)?;
    let out = icon::encode(&wic, &source)?;
    Ok((out.len() <= MAX_ARROW_LEN).then_some(out))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;
    use crate::icon::{Rgba, encode_png};

    /// 測試自己的暫存資料夾，結束時刪掉。
    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            static N: AtomicU32 = AtomicU32::new(0);
            let dir = std::env::temp_dir().join(format!(
                "DewPictureTest-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }

        fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
            let path = self.0.join(name);
            fs::write(&path, bytes).unwrap();
            path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    type Color = [u8; 4];
    const RED: Color = [220, 20, 20, 255];
    const GREEN: Color = [20, 200, 20, 255];
    const BLUE: Color = [20, 20, 220, 255];
    const YELLOW: Color = [230, 230, 20, 255];
    const MAGENTA: Color = [220, 20, 220, 255];

    fn png(w: u32, h: u32, color: impl Fn(u32, u32) -> Color) -> Vec<u8> {
        let px = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .flat_map(|(x, y)| color(x, y))
            .collect();
        encode_png(&Rgba { w, h, px }).unwrap()
    }

    fn jpeg(w: u32, h: u32, color: impl Fn(u32, u32) -> Color) -> Vec<u8> {
        let wic = icon::wic().unwrap();
        let mut bgr = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let [r, g, b, _] = color(x, y);
                bgr.extend_from_slice(&[b, g, r]);
            }
        }
        // SAFETY: bgr 的長度是 w × 3 × h。
        let bitmap: IWICBitmapSource = unsafe {
            wic.CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat24bppBGR, w * 3, &bgr)
                .unwrap()
                .cast()
                .unwrap()
        };
        encode_jpeg(&wic, &bitmap, w, h, 0.95).unwrap()
    }

    /// 以固定種子產生的雜訊。
    fn noise(x: u32, y: u32) -> Color {
        let mut v = (u64::from(x) << 32 | u64::from(y)).wrapping_add(0x9E37_79B9_7F4A_7C15);
        v = (v ^ (v >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        v = (v ^ (v >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        v ^= v >> 31;
        let b = v.to_le_bytes();
        [b[0], b[1], b[2], 255]
    }

    /// 解碼成 RGBA。
    fn pixels(bytes: &[u8]) -> Rgba {
        let wic = icon::wic().unwrap();
        let (frame, w, h) = decode(&wic, bytes).unwrap();
        let source = convert(&wic, &frame.cast().unwrap(), &GUID_WICPixelFormat32bppBGRA).unwrap();
        let mut px = vec![0u8; (w * h * 4) as usize];
        // SAFETY: px 的長度是 w × 4 × h。
        unsafe { source.CopyPixels(std::ptr::null(), w * 4, &mut px).unwrap() };
        for p in px.chunks_exact_mut(4) {
            p.swap(0, 2);
        }
        Rgba { w, h, px }
    }

    fn at(img: &Rgba, x: u32, y: u32) -> Color {
        let i = ((y * img.w + x) * 4) as usize;
        img.px[i..i + 4].try_into().unwrap()
    }

    fn close(a: Color, b: Color, tolerance: u8) -> bool {
        a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= tolerance)
    }

    fn is_png(bytes: &[u8]) -> bool {
        matches!(payload::image_info(bytes), Some((ImageFormat::Png, ..)))
    }

    fn contains(bytes: &[u8], needle: &[u8]) -> bool {
        bytes.windows(needle.len()).any(|w| w == needle)
    }

    /// 在 SOI 後面插入只有方向標籤的 EXIF 區段。
    fn with_orientation(jpeg: &[u8], orientation: u16) -> Vec<u8> {
        let mut body = b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01".to_vec();
        body.extend_from_slice(&orientation.to_be_bytes());
        body.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
        let mut out = jpeg[..2].to_vec();
        out.extend_from_slice(&[0xFF, 0xE1]);
        out.extend_from_slice(&(body.len() as u16 + 2).to_be_bytes());
        out.extend_from_slice(&body);
        out.extend_from_slice(&jpeg[2..]);
        out
    }

    #[test]
    fn 大圖從正中間裁切成兩倍大小() {
        let t = TempDir::new();
        for aspect in Aspect::ALL {
            let (aw, ah) = aspect.size();
            let (w, h, m) = (aw * 3, ah * 3, 300);
            // 左右多出來的部分是紅色和藍色，上下多出來的部分是黃色和洋紅色。
            let wide = png(w + 2 * m, h, |x, _| match x {
                x if x < m => RED,
                x if x >= m + w => BLUE,
                _ => GREEN,
            });
            let tall = png(w, h + 2 * m, |_, y| match y {
                y if y < m => YELLOW,
                y if y >= m + h => MAGENTA,
                _ => GREEN,
            });
            // 裁切範圍的四邊各有不同顏色，確認裁掉的不是內容。
            let framed = png(w, h, |x, y| match (x, y) {
                (x, _) if x < 30 => RED,
                (x, _) if x >= w - 30 => BLUE,
                (_, y) if y < 30 => YELLOW,
                (_, y) if y >= h - 30 => MAGENTA,
                _ => GREEN,
            });
            for (name, bytes) in [("wide.png", wide), ("tall.png", tall)] {
                let out = pixels(&background_image(&t.write(name, &bytes), aspect).unwrap());
                assert_eq!((out.w, out.h), (aw * 2, ah * 2), "{aspect:?} {name}");
                for p in out.px.chunks_exact(4) {
                    assert!(close(p.try_into().unwrap(), GREEN, 2), "{aspect:?} {name}");
                }
            }
            let out = pixels(&background_image(&t.write("framed.png", &framed), aspect).unwrap());
            let (cx, cy) = (out.w / 2, out.h / 2);
            assert!(close(at(&out, 5, cy), RED, 3), "{aspect:?}");
            assert!(close(at(&out, out.w - 6, cy), BLUE, 3), "{aspect:?}");
            assert!(close(at(&out, cx, 5), YELLOW, 3), "{aspect:?}");
            assert!(close(at(&out, cx, out.h - 6), MAGENTA, 3), "{aspect:?}");
            assert!(close(at(&out, cx, cy), GREEN, 3), "{aspect:?}");
        }
    }

    #[test]
    fn 小圖不放大而且比例正確() {
        let t = TempDir::new();
        let small = t.write("small.png", &png(100, 90, |_, _| GREEN));
        let dot = t.write("dot.png", &png(1, 1, |_, _| GREEN));
        for aspect in Aspect::ALL {
            let (aw, ah) = aspect.size();
            let out = pixels(&background_image(&small, aspect).unwrap());
            assert!(out.w <= 100 && out.h <= 90, "{aspect:?}");
            assert!(out.w == 100 || out.h == 90, "{aspect:?}");
            let ratio = f64::from(aw) / f64::from(ah);
            assert!(
                (f64::from(out.w) - f64::from(out.h) * ratio).abs() <= 1.0
                    || (f64::from(out.h) - f64::from(out.w) / ratio).abs() <= 1.0,
                "{aspect:?} {}x{}",
                out.w,
                out.h
            );
            let out = pixels(&background_image(&dot, aspect).unwrap());
            assert_eq!((out.w, out.h), (1, 1), "{aspect:?}");
        }
    }

    #[test]
    fn 透明的部分墊上淺色底色() {
        let t = TempDir::new();
        let bg = [
            (LIGHT_BG >> 16) as u8,
            (LIGHT_BG >> 8) as u8,
            LIGHT_BG as u8,
            255,
        ];
        let clear = t.write("clear.png", &png(60, 42, |_, _| [0, 0, 0, 0]));
        let out = pixels(&background_image(&clear, Aspect::Standard).unwrap());
        assert!(close(at(&out, 30, 21), bg, 0), "{:?}", at(&out, 30, 21));

        let half = t.write("half.png", &png(60, 42, |_, _| [255, 0, 0, 128]));
        let out = pixels(&background_image(&half, Aspect::Standard).unwrap());
        let want = [250, 122, 123, 255];
        assert!(close(at(&out, 30, 21), want, 2), "{:?}", at(&out, 30, 21));

        // 左半是透明的黑色，右半是不透明的白色。縮小之後的邊緣不可以比底色暗。
        let edge = png(2400, 1680, |x, _| {
            if x < 1201 {
                [0, 0, 0, 0]
            } else {
                [255, 255, 255, 255]
            }
        });
        let out = background_image(&t.write("edge.png", &edge), Aspect::Standard).unwrap();
        let out = pixels(&out);
        assert_eq!((out.w, out.h), (1200, 840));
        for p in out.px.chunks_exact(4) {
            assert!(p[0] >= 0xEC && p[1] >= 0xEC && p[2] >= 0xEC, "{p:?}");
            assert_eq!(p[3], 255);
        }
    }

    #[test]
    fn 純色用_png_雜訊用_jpeg() {
        let t = TempDir::new();
        let solid = t.write("solid.png", &png(1200, 840, |_, _| BLUE));
        assert!(is_png(&background_image(&solid, Aspect::Standard).unwrap()));

        let noisy = t.write("noise.png", &png(1200, 840, noise));
        let out = background_image(&noisy, Aspect::Standard).unwrap();
        assert!(matches!(
            payload::image_info(&out),
            Some((ImageFormat::Jpeg, 1200, 840))
        ));
        assert!(out.len() <= MAX_BACKGROUND_LEN, "{}", out.len());
        // SOF0 的三個色版取樣係數都是 1×1，也就是 4:4:4。
        let sof = out.windows(2).position(|w| w == [0xFF, 0xC0]).unwrap();
        let factors = [out[sof + 11], out[sof + 14], out[sof + 17]];
        assert_eq!(factors, [0x11, 0x11, 0x11]);
    }

    #[test]
    fn exif_的八種方向都會轉正() {
        let t = TempDir::new();
        let (w, h) = (64u32, 64u32);
        let quadrant = |x: u32, y: u32| match (x < 32, y < 32) {
            (true, true) => RED,
            (false, true) => GREEN,
            (true, false) => BLUE,
            (false, false) => YELLOW,
        };
        let base = jpeg(w, h, quadrant);
        for orientation in 1..=8u16 {
            let file = t.write("o.jpg", &with_orientation(&base, orientation));
            let out = pixels(&background_image(&file, Aspect::Square).unwrap());
            assert_eq!((out.w, out.h), (64, 64));
            for (x, y) in [(16, 16), (48, 16), (16, 48), (48, 48)] {
                // 轉正後的 (x, y) 在原圖的位置。
                let (sx, sy) = match orientation {
                    1 => (x, y),
                    2 => (w - 1 - x, y),
                    3 => (w - 1 - x, h - 1 - y),
                    4 => (x, h - 1 - y),
                    5 => (y, x),
                    6 => (y, h - 1 - x),
                    7 => (w - 1 - y, h - 1 - x),
                    _ => (w - 1 - y, x),
                };
                assert!(
                    close(at(&out, x, y), quadrant(sx, sy), 40),
                    "方向 {orientation} ({x}, {y}) {:?}",
                    at(&out, x, y)
                );
            }
        }
    }

    #[test]
    fn exif_方向_6_使用轉正的寬高而且輸出沒有_exif() {
        let t = TempDir::new();
        let base = jpeg(1920, 1080, noise);
        let rotated = with_orientation(&base, 6);
        assert!(contains(&rotated, b"Exif"));
        let file = t.write("o.jpg", &rotated);
        assert_eq!(nearest_aspect(&file).unwrap(), Aspect::Portrait);
        let out = background_image(&file, Aspect::Portrait).unwrap();
        assert!(matches!(payload::image_info(&out), Some((_, 960, 1280))));
        assert!(!contains(&out, b"Exif"));
        assert!(!contains(&out, b"eXIf"));
    }

    #[test]
    fn 最接近的比例() {
        let t = TempDir::new();
        let mut cases: Vec<_> = Aspect::ALL.iter().map(|&a| (a.size(), a)).collect();
        cases.extend([
            ((1920, 1080), Aspect::Wide),
            ((3000, 2000), Aspect::Standard),
            ((1080, 1920), Aspect::Portrait),
            ((1, 1), Aspect::Square),
        ]);
        for ((w, h), want) in cases {
            let file = t.write("a.png", &png(w, h, |_, _| RED));
            assert_eq!(nearest_aspect(&file).unwrap(), want, "{w}x{h}");
        }
    }

    #[test]
    fn 箭頭的大小和透明度() {
        let t = TempDir::new();
        let color = |x: u32, _| {
            if x % 512 < 256 {
                [0, 0, 0, 0]
            } else {
                [200, 100, 50, 128]
            }
        };
        let small = t.write("small.png", &png(32, 20, |_, _| [200, 100, 50, 128]));
        let out = pixels(&arrow_image(&small).unwrap());
        assert_eq!((out.w, out.h), (32, 20));
        assert!(close(at(&out, 10, 10), [200, 100, 50, 128], 0));

        let large = t.write("large.png", &png(512, 128, color));
        let out = pixels(&arrow_image(&large).unwrap());
        assert_eq!((out.w, out.h), (256, 64));
        assert_eq!(at(&out, 10, 32)[3], 0);
        assert!(close(at(&out, 200, 32), [200, 100, 50, 128], 3));

        let line = t.write("line.png", &png(2000, 1, |_, _| RED));
        let out = pixels(&arrow_image(&line).unwrap());
        assert_eq!((out.w, out.h), (256, 1));
    }

    #[test]
    fn 箭頭不接受_jpeg_和太大的結果() {
        let t = TempDir::new();
        let file = t.write("a.jpg", &jpeg(32, 32, |_, _| RED));
        assert!(matches!(
            arrow_image(&file),
            Err(BuildError::BadPicture { arrow: true, .. })
        ));
        let noisy = t.write(
            "noise.png",
            &png(256, 256, |x, y| {
                let [r, g, b, _] = noise(x, y);
                [r, g, b, noise(y, x)[0] | 1]
            }),
        );
        assert!(matches!(
            arrow_image(&noisy),
            Err(BuildError::BadPicture { arrow: true, .. })
        ));
    }

    /// 只有 PNG 檔頭、宣告 `w`×`h` 的內容。
    fn header_only(w: u32, h: u32) -> Vec<u8> {
        let mut out = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        out.extend_from_slice(&w.to_be_bytes());
        out.extend_from_slice(&h.to_be_bytes());
        out.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
        out
    }

    #[test]
    fn 無法使用的檔案傳回對應的錯誤() {
        let t = TempDir::new();
        let missing = t.0.join("missing.png");
        assert!(matches!(
            background_image(&missing, Aspect::Standard),
            Err(BuildError::ReadPicture { .. })
        ));
        assert!(matches!(
            nearest_aspect(&missing),
            Err(BuildError::ReadPicture { .. })
        ));
        assert!(matches!(
            arrow_image(&missing),
            Err(BuildError::ReadPicture { .. })
        ));

        let huge_file = t.0.join("huge-file.png");
        fs::File::create(&huge_file)
            .unwrap()
            .set_len(MAX_PICTURE_FILE + 1)
            .unwrap();
        let text = t.write("text.png", b"hello");
        let header = t.write("header.png", &header_only(10, 10));
        let huge = t.write("huge.png", &header_only(20_000, 20_000));
        for file in [&huge_file, &text, &header, &huge] {
            assert!(
                matches!(
                    background_image(file, Aspect::Standard),
                    Err(BuildError::BadPicture { arrow: false, .. })
                ),
                "{}",
                file.display()
            );
            assert!(
                matches!(
                    arrow_image(file),
                    Err(BuildError::BadPicture { arrow: true, .. })
                ),
                "{}",
                file.display()
            );
        }
        for file in [&huge_file, &text, &header, &huge] {
            assert!(matches!(
                nearest_aspect(file),
                Err(BuildError::BadPicture { arrow: false, .. })
            ));
        }
    }
}
