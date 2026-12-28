//! 以 `IFileOperation` 實作 [`Bin`]（任務單 184、實驗 23）。
//!
//! 進度回報的介面（`IFileOperationProgressSink`）在這裡自行提供函式表。`windows` 套件的
//! `#[implement]` 需要直接相依 `windows-core`，這個專案沒有加入它。
//!
//! 資源回收筒的容量只讀取登錄表，不寫入。
//!
//! 這個模組沒有自動測試，因為不可以在開發用的電腦上操作真正的資源回收筒。

use std::cell::RefCell;
use std::ffi::c_void;
use std::io;
use std::marker::PhantomData;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};

use windows::Win32::Foundation::{
    E_ABORT, E_NOINTERFACE, E_POINTER, ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, S_OK, WIN32_ERROR,
};
use windows::Win32::Storage::FileSystem::{GetVolumeNameForVolumeMountPointW, GetVolumePathNameW};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_ROUTINE_FLAGS, RRF_RT_ANY, RRF_RT_REG_DWORD,
    RegGetValueW,
};
use windows::Win32::UI::Shell::{
    FOF_NOCONFIRMATION, FOF_NOCONFIRMMKDIR, FOF_NOERRORUI, FOF_SILENT, FOFX_EARLYFAILURE,
    FOFX_RECYCLEONDELETE, FileOperation, IFileOperation, IFileOperationProgressSink,
    IFileOperationProgressSink_Vtbl, IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
    TSF_DELETE_RECYCLE_IF_POSSIBLE,
};
use windows::core::{GUID, HRESULT, IUnknown, IUnknown_Vtbl, Interface, PCWSTR};

use super::recycle::{Bin, BinError, Capacity, Recycled};
use crate::ops::remove::to_io;

/// 群組原則的機碼。裡面的 `RecycleBinSize` 會取代使用者的設定。
const POLICY_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer";
/// 各磁碟區的資源回收筒設定，後面接磁碟區的 GUID。
const VOLUME_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume";

/// 真正的資源回收筒。建立它的執行緒初始化 COM，所以不可以傳到別的執行緒。
pub struct ShellBin {
    /// 原始指標讓這個型別不是 `Send`。
    _thread: PhantomData<*const ()>,
}

impl ShellBin {
    pub fn new() -> io::Result<ShellBin> {
        // SAFETY: 成功時由 `Drop` 呼叫對應的 CoUninitialize。
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
            .ok()
            .map_err(to_io)?;
        Ok(ShellBin {
            _thread: PhantomData,
        })
    }
}

impl Drop for ShellBin {
    fn drop(&mut self) {
        // SAFETY: 和 `new` 裡成功的 CoInitializeEx 成對，在同一個執行緒。
        unsafe { CoUninitialize() };
    }
}

impl Bin for ShellBin {
    fn capacity(&self, path: &Path) -> Capacity {
        for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
            // 只有確定沒有這個值時才繼續。查詢失敗時無法排除群組原則。
            if read_value(root, POLICY_KEY, "RecycleBinSize", RRF_RT_ANY, None)
                != ERROR_FILE_NOT_FOUND
            {
                return Capacity::Unknown;
            }
        }
        let Some(volume) = volume_guid(path) else {
            return Capacity::Unknown;
        };
        let mut megabytes = 0u32;
        match read_value(
            HKEY_CURRENT_USER,
            &format!(r"{VOLUME_KEY}\{volume}"),
            "MaxCapacity",
            RRF_RT_REG_DWORD,
            Some(&mut megabytes),
        ) {
            ERROR_SUCCESS => Capacity::Limit(u64::from(megabytes) * 1024 * 1024),
            ERROR_FILE_NOT_FOUND => Capacity::Unset,
            _ => Capacity::Unknown,
        }
    }

    fn recycle(&self, path: &Path) -> Result<Recycled, BinError> {
        let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
        if wide.starts_with(&r"\\?\".encode_utf16().collect::<Vec<_>>()) {
            return Err(BinError::Other(io::Error::other(
                r"資源回收筒不接受 \\?\ 開頭的路徑",
            )));
        }
        wide.push(0);
        let seen = Rc::new(RefCell::new(Seen::default()));
        let (performed, aborted) = perform(&wide, &seen).map_err(other)?;

        let seen = seen.take();
        if seen.would_delete {
            return Err(BinError::WouldDelete);
        }
        performed.map_err(other)?;
        if aborted.map_err(other)? {
            return Err(BinError::Other(io::Error::other("操作已經中止")));
        }
        match seen.deleted {
            None => Err(BinError::Other(io::Error::other("沒有收到刪除的結果"))),
            Some((hr, _)) if hr.is_err() => Err(other(windows::core::Error::from(hr))),
            Some((_, Some(at))) => Ok(Recycled::At(at)),
            Some((_, None)) => Ok(Recycled::Vanished),
        }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// 讀取一個登錄值。`data` 是 `None` 時只查詢值是否存在。
fn read_value(
    root: HKEY,
    key: &str,
    name: &str,
    flags: REG_ROUTINE_FLAGS,
    data: Option<&mut u32>,
) -> WIN32_ERROR {
    let (key, name) = (wide(key), wide(name));
    let data = data.map(|d| std::ptr::from_mut(d).cast::<c_void>());
    let mut size = size_of::<u32>() as u32;
    let size = data.map(|_| std::ptr::from_mut(&mut size));
    // SAFETY: 兩個字串都以 0 結尾；`data` 指向 `size` 個 bytes 的緩衝區，或兩者都是空的。
    unsafe {
        RegGetValueW(
            root,
            PCWSTR(key.as_ptr()),
            PCWSTR(name.as_ptr()),
            flags,
            None,
            data,
            size,
        )
    }
}

/// `path` 所在磁碟區的 GUID，包含大括號。無法取得時是 `None`。
fn volume_guid(path: &Path) -> Option<String> {
    let prefix: Vec<u16> = r"\\?\".encode_utf16().collect();
    // 加上 `\\?\` 讓長路徑也能查詢。
    let mut full = prefix.clone();
    full.extend(path.as_os_str().encode_wide());
    full.push(0);
    let mut mount = vec![0u16; full.len() + 1];
    // SAFETY: `full` 以 0 結尾；輸出的緩衝區比輸入長，長度一併傳入。
    unsafe { GetVolumePathNameW(PCWSTR(full.as_ptr()), &mut mount) }.ok()?;
    let end = mount.iter().position(|&c| c == 0)?;
    // 查詢磁碟區名稱時使用沒有前置字串的掛接點。`mount[end]` 是結尾的 0。
    let mount = &mount[..=end];
    let mount = mount.strip_prefix(&prefix[..]).unwrap_or(mount);
    // 磁碟區名稱是 `\\?\Volume{GUID}\`，最長 49 個字元。
    let mut name = [0u16; 64];
    // SAFETY: `mount` 以 0 結尾；緩衝區的長度一併傳入。
    unsafe { GetVolumeNameForVolumeMountPointW(PCWSTR(mount.as_ptr()), &mut name) }.ok()?;
    let name = String::from_utf16_lossy(&name);
    let start = name.find('{')?;
    let end = start + name[start..].find('}')?;
    Some(name[start..=end].to_string())
}

fn other(e: windows::core::Error) -> BinError {
    BinError::Other(to_io(e))
}

type Performed = (windows::core::Result<()>, windows::core::Result<bool>);

/// 執行一次刪除操作。`path` 以 0 結尾。外層的錯誤代表還沒有開始執行。
fn perform(path: &[u16], seen: &Rc<RefCell<Seen>>) -> windows::core::Result<Performed> {
    // SAFETY: 呼叫端已經在這個執行緒初始化 COM；`path` 以 0 結尾。
    unsafe {
        let operation: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        operation.SetOperationFlags(
            FOFX_RECYCLEONDELETE
                | FOFX_EARLYFAILURE
                | FOF_SILENT
                | FOF_NOCONFIRMATION
                | FOF_NOERRORUI
                | FOF_NOCONFIRMMKDIR,
        )?;
        let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(path.as_ptr()), None)?;
        let sink = new_sink(seen.clone());
        // 沒有登錄成功就收不到 `PreDeleteItem`，無法阻止永久刪除，所以失敗時不執行。
        let cookie = operation.Advise(&sink)?;
        let queued = operation.DeleteItem(&item, None);
        let performed = queued.and_then(|()| operation.PerformOperations());
        let aborted = operation.GetAnyOperationsAborted().map(|b| b.as_bool());
        let _ = operation.Unadvise(cookie);
        Ok((performed, aborted))
    }
}

/// 進度回報收到的資料。
#[derive(Default)]
struct Seen {
    would_delete: bool,
    /// `PostDeleteItem` 的結果代碼和新項目的路徑。
    deleted: Option<(HRESULT, Option<PathBuf>)>,
}

/// COM 物件。第一個欄位一定要是函式表的指標。
#[repr(C)]
struct Sink {
    vtable: *const IFileOperationProgressSink_Vtbl,
    references: AtomicU32,
    seen: Rc<RefCell<Seen>>,
}

fn new_sink(seen: Rc<RefCell<Seen>>) -> IFileOperationProgressSink {
    let sink = Box::new(Sink {
        vtable: &VTABLE,
        references: AtomicU32::new(1),
        seen,
    });
    // SAFETY: 指標的開頭是這個介面的函式表，參考計數是 1，由傳回的介面擁有。
    unsafe { IFileOperationProgressSink::from_raw(Box::into_raw(sink).cast()) }
}

static VTABLE: IFileOperationProgressSink_Vtbl = IFileOperationProgressSink_Vtbl {
    base__: IUnknown_Vtbl {
        QueryInterface: query_interface,
        AddRef: add_ref,
        Release: release,
    },
    StartOperations: ok0,
    FinishOperations: finish,
    PreRenameItem: pre_rename,
    PostRenameItem: post_rename,
    PreMoveItem: pre_transfer,
    PostMoveItem: post_transfer,
    PreCopyItem: pre_transfer,
    PostCopyItem: post_transfer,
    PreDeleteItem: pre_delete,
    PostDeleteItem: post_delete,
    PreNewItem: pre_new,
    PostNewItem: post_new,
    UpdateProgress: progress,
    ResetTimer: ok0,
    PauseTimer: ok0,
    ResumeTimer: ok0,
};

// 以下的函式只由 COM 呼叫，`this` 一定是 `new_sink` 建立的物件。

unsafe extern "system" fn query_interface(
    this: *mut c_void,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    if iid.is_null() || out.is_null() {
        return E_POINTER;
    }
    // SAFETY: 兩個指標由呼叫端提供，上面已經檢查不是空的。
    unsafe {
        if *iid == IUnknown::IID || *iid == IFileOperationProgressSink::IID {
            add_ref(this);
            *out = this;
            S_OK
        } else {
            *out = std::ptr::null_mut();
            E_NOINTERFACE
        }
    }
}

unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
    // SAFETY: `this` 是還活著的 `Sink`。
    let sink = unsafe { &*this.cast::<Sink>() };
    sink.references.fetch_add(1, Ordering::SeqCst) + 1
}

unsafe extern "system" fn release(this: *mut c_void) -> u32 {
    // SAFETY: `this` 是還活著的 `Sink`。
    let left = unsafe { &*this.cast::<Sink>() }
        .references
        .fetch_sub(1, Ordering::SeqCst)
        - 1;
    if left == 0 {
        // SAFETY: 沒有其他參考了，物件由 `Box::into_raw` 產生。
        drop(unsafe { Box::from_raw(this.cast::<Sink>()) });
    }
    left
}

unsafe extern "system" fn pre_delete(this: *mut c_void, flags: u32, _item: *mut c_void) -> HRESULT {
    if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 != 0 {
        return S_OK;
    }
    // SAFETY: `this` 是還活著的 `Sink`。
    let sink = unsafe { &*this.cast::<Sink>() };
    sink.seen.borrow_mut().would_delete = true;
    E_ABORT
}

unsafe extern "system" fn post_delete(
    this: *mut c_void,
    _flags: u32,
    _item: *mut c_void,
    result: HRESULT,
    created: *mut c_void,
) -> HRESULT {
    // SAFETY: `created` 是空的，或在這次呼叫期間有效的 IShellItem。
    let path = unsafe { IShellItem::from_raw_borrowed(&created) }.and_then(file_system_path);
    // SAFETY: `this` 是還活著的 `Sink`。
    let sink = unsafe { &*this.cast::<Sink>() };
    sink.seen.borrow_mut().deleted = Some((result, path));
    S_OK
}

fn file_system_path(item: &IShellItem) -> Option<PathBuf> {
    // SAFETY: 傳回的字串以 0 結尾，使用完以 CoTaskMemFree 釋放。
    unsafe {
        let name = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = PathBuf::from(std::ffi::OsString::from_wide(name.as_wide()));
        CoTaskMemFree(Some(name.0 as *const c_void));
        Some(path)
    }
}

unsafe extern "system" fn ok0(_: *mut c_void) -> HRESULT {
    S_OK
}

unsafe extern "system" fn finish(_: *mut c_void, _: HRESULT) -> HRESULT {
    S_OK
}

unsafe extern "system" fn progress(_: *mut c_void, _: u32, _: u32) -> HRESULT {
    S_OK
}

unsafe extern "system" fn pre_rename(_: *mut c_void, _: u32, _: *mut c_void, _: PCWSTR) -> HRESULT {
    S_OK
}

unsafe extern "system" fn post_rename(
    _: *mut c_void,
    _: u32,
    _: *mut c_void,
    _: PCWSTR,
    _: HRESULT,
    _: *mut c_void,
) -> HRESULT {
    S_OK
}

unsafe extern "system" fn pre_transfer(
    _: *mut c_void,
    _: u32,
    _: *mut c_void,
    _: *mut c_void,
    _: PCWSTR,
) -> HRESULT {
    S_OK
}

unsafe extern "system" fn post_transfer(
    _: *mut c_void,
    _: u32,
    _: *mut c_void,
    _: *mut c_void,
    _: PCWSTR,
    _: HRESULT,
    _: *mut c_void,
) -> HRESULT {
    S_OK
}

unsafe extern "system" fn pre_new(_: *mut c_void, _: u32, _: *mut c_void, _: PCWSTR) -> HRESULT {
    S_OK
}

unsafe extern "system" fn post_new(
    _: *mut c_void,
    _: u32,
    _: *mut c_void,
    _: PCWSTR,
    _: PCWSTR,
    _: u32,
    _: HRESULT,
    _: *mut c_void,
) -> HRESULT {
    S_OK
}
