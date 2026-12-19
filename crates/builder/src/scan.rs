//! 掃描來源資料夾、猜預設值（任務單 031）。
//!
//! 選了資料夾之後，先幫忙填好名稱、版本、主程式。猜不到的一律回 `None`，由呼叫的人決定。

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW,
};
use windows::core::{HSTRING, w};

use crate::BuildError;

/// 來源資料夾裡的一個檔案。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScanFile {
    /// 相對來源資料夾、用 `/` 分隔。
    pub path: String,
    pub size: u64,
}

/// 掃描結果。
#[derive(Clone, Debug)]
pub struct Scan {
    pub source: PathBuf,
    /// 所有檔案，依路徑排序。
    pub files: Vec<ScanFile>,
    /// 所有檔案大小加總。
    pub total_bytes: u64,
    /// 所有 `.exe` 的相對路徑（`/` 分隔），依路徑排序。
    pub exes: Vec<String>,
}

/// 遞迴列出來源資料夾裡所有檔案。不跟著資料夾連結（symlink／junction）走，遇到就回報是哪一個。
pub fn scan(source: &Path) -> Result<Scan, BuildError> {
    let mut files = Vec::new();
    let mut stack = vec![source.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let rd = fs::read_dir(&dir).map_err(|e| read_err(source, &dir, e))?;
        for entry in rd {
            let entry = entry.map_err(|e| read_err(source, &dir, e))?;
            let path = entry.path();
            let ty = entry.file_type().map_err(|e| read_err(source, &path, e))?;
            if ty.is_symlink() {
                return Err(BuildError::Link {
                    path: rel_path(source, &path),
                });
            }
            if ty.is_dir() {
                stack.push(path);
            } else if ty.is_file() {
                let size = entry
                    .metadata()
                    .map_err(|e| read_err(source, &path, e))?
                    .len();
                files.push(ScanFile {
                    path: rel_path(source, &path),
                    size,
                });
            }
        }
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    let total_bytes = files
        .iter()
        .try_fold(0u64, |s, f| s.checked_add(f.size))
        .ok_or(BuildError::TooLarge)?;
    let exes = files
        .iter()
        .filter(|f| is_exe(&f.path))
        .map(|f| f.path.clone())
        .collect();
    Ok(Scan {
        source: source.to_path_buf(),
        files,
        total_bytes,
        exes,
    })
}

fn is_exe(rel: &str) -> bool {
    Path::new(rel)
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("exe"))
}

fn rel_path(root: &Path, p: &Path) -> String {
    p.strip_prefix(root)
        .unwrap_or(p)
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

fn read_err(root: &Path, p: &Path, e: io::Error) -> BuildError {
    BuildError::ReadSource {
        path: rel_path(root, p),
        source: e,
    }
}

impl Scan {
    /// 猜主程式，回傳 `exes` 裡的相對路徑。依序比：路徑不含 `unins`、`setup`、`update`、
    /// `crash`、`helper`、`install`（不分大小寫）的優先 → 檔名跟資料夾名開頭對得上的優先 →
    /// 在最上層的優先 → 檔案大的優先。只排順序、不排除任何 exe；沒有 exe 就回 `None`。
    pub fn guess_main(&self) -> Option<&str> {
        let folder = self
            .source
            .file_name()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let helper = |p: &str| {
            let p = p.to_lowercase();
            ["unins", "setup", "update", "crash", "helper", "install"]
                .iter()
                .any(|k| p.contains(k))
        };
        self.exes
            .iter()
            .max_by_key(|p| {
                let stem = Path::new(p.as_str())
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                let same =
                    !folder.is_empty() && (folder.starts_with(&stem) || stem.starts_with(&folder));
                let size = self
                    .files
                    .iter()
                    .find(|f| &f.path == *p)
                    .map_or(0, |f| f.size);
                (!helper(p), same, !p.contains('/'), size)
            })
            .map(String::as_str)
    }

    /// 猜程式名稱：主程式版本資訊的 `ProductName`，沒有就用主程式檔名去掉 `.exe`。
    pub fn guess_name(&self, main: &str) -> String {
        exe_product_name(&self.main_path(main)).unwrap_or_else(|| {
            Path::new(main)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        })
    }

    /// 猜版本：見 [`exe_version`]。
    pub fn guess_version(&self, main: &str) -> Option<String> {
        exe_version(&self.main_path(main))
    }

    fn main_path(&self, main: &str) -> PathBuf {
        let mut p = self.source.clone();
        p.extend(main.split('/'));
        p
    }
}

/// 預設輸出檔名：`{名稱}-{版本}-setup.exe`。名稱和版本各自去掉 Windows 檔名不允許的字元
/// 和頭尾空白，空的部分就省略，最後一定接上 `setup`。
pub fn default_output_name(name: &str, version: &str) -> String {
    let clean = |s: &str| -> String {
        let bad = |c: char| r#"\/:*?"<>|"#.contains(c) || c.is_control();
        s.chars()
            .filter(|&c| !bad(c))
            .collect::<String>()
            .trim()
            .to_string()
    };
    let name = clean(name);
    let version = clean(version);
    let mut parts = Vec::new();
    if !name.is_empty() {
        parts.push(name);
    }
    if !version.is_empty() {
        parts.push(version);
    }
    parts.push("setup".to_string());
    format!("{}.exe", parts.join("-"))
}

/// exe 版本資訊的 `ProductName`（去掉前後空白，空的當沒有）。
pub fn exe_product_name(exe: &Path) -> Option<String> {
    version_string(exe, "ProductName")
}

/// exe 的產品版本：`ProductVersion`，沒有就用 `FileVersion`，再沒有就用固定版本資訊的數字
/// （第四段是 0 就省略）。字串都去掉前後空白。
pub fn exe_version(exe: &Path) -> Option<String> {
    if let Some(s) =
        version_string(exe, "ProductVersion").or_else(|| version_string(exe, "FileVersion"))
    {
        return Some(s);
    }
    let data = version_block(exe)?;
    let mut ptr = std::ptr::null_mut();
    let mut len = 0u32;
    // SAFETY: data 活到函式結束，VerQueryValueW 回傳的指標指進 data 裡；
    // 先確認長度夠放一個 VS_FIXEDFILEINFO 才讀，用 read_unaligned 避免對齊問題。
    unsafe {
        if !VerQueryValueW(data.as_ptr().cast(), w!("\\"), &mut ptr, &mut len).as_bool()
            || (len as usize) < size_of::<VS_FIXEDFILEINFO>()
        {
            return None;
        }
        let fi = std::ptr::read_unaligned(ptr as *const VS_FIXEDFILEINFO);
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
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join("."),
        )
    }
}

fn version_block(exe: &Path) -> Option<Vec<u8>> {
    let path = HSTRING::from(exe.as_os_str());
    // SAFETY: path 以 0 結尾、活到函式結束；data 的長度就是傳進去的長度。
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

/// 讀版本資訊的字串欄位，去掉前後空白（有些 exe 會補一長串空白）；空的回 `None`。
/// 先照 exe 登記的語言／字碼頁找；有些 exe 登記的跟實際存字串的對不上，找不到再試
/// 最常見的英文（Unicode、Windows-1252）和中性語言。
fn version_string(exe: &Path, key: &str) -> Option<String> {
    let data = version_block(exe)?;
    let mut langs = Vec::new();
    let mut ptr = std::ptr::null_mut();
    let mut len = 0u32;
    // SAFETY: data 活到函式結束，VerQueryValueW 回傳的指標指進 data 裡、長度是 len 位元組；
    // 先確認至少 4 位元組（一組語言＋字碼頁）才讀。
    unsafe {
        if VerQueryValueW(
            data.as_ptr().cast(),
            w!("\\VarFileInfo\\Translation"),
            &mut ptr,
            &mut len,
        )
        .as_bool()
            && len >= 4
        {
            let lang = std::ptr::read_unaligned(ptr as *const u16);
            let cp = std::ptr::read_unaligned((ptr as *const u16).add(1));
            langs.push(format!("{lang:04x}{cp:04x}"));
        }
    }
    for fallback in ["040904b0", "040904e4", "000004b0"] {
        if !langs.iter().any(|l| l == fallback) {
            langs.push(fallback.to_string());
        }
    }
    langs.iter().find_map(|l| query_string(&data, l, key))
}

fn query_string(data: &[u8], lang: &str, key: &str) -> Option<String> {
    let q = HSTRING::from(format!("\\StringFileInfo\\{lang}\\{key}"));
    let mut ptr = std::ptr::null_mut();
    let mut len = 0u32;
    // SAFETY: data 活到函式結束，VerQueryValueW 回傳的指標指進 data 裡；
    // 字串值的 len 是 UTF-16 字元數（含結尾的 0），只讀這麼多。
    let s = unsafe {
        if !VerQueryValueW(data.as_ptr().cast(), &q, &mut ptr, &mut len).as_bool() || len == 0 {
            return None;
        }
        let u = std::slice::from_raw_parts(ptr as *const u16, len as usize);
        let u = u.split(|&c| c == 0).next().unwrap_or(&[]);
        String::from_utf16_lossy(u)
    };
    let s = s.trim().to_string();
    (!s.is_empty()).then_some(s)
}

#[cfg(test)]
mod tests;
