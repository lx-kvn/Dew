//! 具名管道：安裝畫面建立，寫檔程式連上，兩端都核對對方的 pid。
//!
//! 所有 I/O 都用重疊 I/O。每一次呼叫都在本函式內等到 I/O 完成（或取消完成）才返回，
//! 所以 `OVERLAPPED` 結構和緩衝區都放在呼叫者的堆疊上，不會在 I/O 完成之前被移動或釋放。

use std::io;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde::de::DeserializeOwned;
use windows::Win32::Foundation::{
    CloseHandle, DUPLICATE_SAME_ACCESS, DuplicateHandle, ERROR_BROKEN_PIPE, ERROR_IO_PENDING,
    ERROR_PIPE_CONNECTED, ERROR_PIPE_NOT_CONNECTED, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, FILE_FLAGS_AND_ATTRIBUTES,
    FILE_SHARE_MODE, FlushFileBuffers, OPEN_EXISTING, PIPE_ACCESS_DUPLEX, ReadFile,
    SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT, WriteFile,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeClientProcessId,
    GetNamedPipeServerProcessId, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
    PIPE_WAIT,
};
use windows::Win32::System::Threading::{
    CreateEventW, GetCurrentProcess, ResetEvent, WaitForSingleObject,
};
use windows::core::HSTRING;

use super::msg::{LineReader, encode};
use crate::product::PRODUCT_NAME;

/// `accept` 檢查 `give_up` 的間隔。
const POLL: Duration = Duration::from_millis(50);
/// 管道的緩衝區大小。
const BUF_SIZE: u32 = 64 * 1024;
/// `recv` 一次讀取的上限。
const READ_CHUNK: usize = 4096;
/// 隨機部分的十六進位字元數。
const RANDOM_HEX_LEN: usize = 32;

fn name_prefix() -> String {
    format!(r"\\.\pipe\{PRODUCT_NAME}-")
}

/// 名稱必須是 `\\.\pipe\<PRODUCT_NAME>-` 後面剛好 32 個小寫十六進位字元。
fn valid_name(name: &str) -> bool {
    let prefix = name_prefix();
    match name.strip_prefix(prefix.as_str()) {
        Some(rest) => {
            rest.len() == RANDOM_HEX_LEN
                && rest.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        }
        None => false,
    }
}

fn os_err(e: &windows::core::Error) -> io::Error {
    let code = e.code().0 as u32;
    // Win32 錯誤碼包成 HRESULT 時，高 16 位元是 0x8007。
    if code & 0xFFFF_0000 == 0x8007_0000 {
        io::Error::from_raw_os_error((code & 0xFFFF) as i32)
    } else {
        io::Error::other(e.message())
    }
}

fn win32_code(e: &windows::core::Error) -> u32 {
    let code = e.code().0 as u32;
    if code & 0xFFFF_0000 == 0x8007_0000 {
        code & 0xFFFF
    } else {
        0
    }
}

fn new_event() -> io::Result<HANDLE> {
    // SAFETY: 建立沒有名稱、沒有安全性描述元的事件，不涉及任何指標。
    unsafe { CreateEventW(None, true, false, None) }.map_err(|e| os_err(&e))
}

fn close(h: HANDLE) {
    if !h.is_invalid() {
        // SAFETY: 呼叫者保證 h 是自己擁有、還沒關閉的 handle。
        unsafe {
            let _ = CloseHandle(h);
        }
    }
}

fn random_hex() -> io::Result<String> {
    let mut bytes = [0u8; RANDOM_HEX_LEN / 2];
    // SAFETY: 緩衝區是這裡的區域陣列；使用系統預設亂數器，不需要演算法 handle。
    let status = unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    if status.is_err() {
        return Err(io::Error::other(format!(
            "BCryptGenRandom 失敗：{status:?}"
        )));
    }
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// 以重疊 I/O 寫出全部資料。
fn write_all(handle: HANDLE, event: HANDLE, mut data: &[u8]) -> io::Result<()> {
    while !data.is_empty() {
        let mut ov = OVERLAPPED {
            hEvent: event,
            ..Default::default()
        };
        let mut n = 0u32;
        // SAFETY: ov、data 和 n 都在這個函式的堆疊或參數上。I/O 若是 pending，
        // 下面的 GetOverlappedResult 會等到它完成才返回，所以這些記憶體在 I/O 完成前不會被移動或釋放。
        // 同步失敗時 I/O 沒有開始，也不會留下對這些記憶體的參照。
        unsafe {
            let _ = ResetEvent(event);
            match WriteFile(handle, Some(data), Some(&mut n), Some(&mut ov)) {
                Ok(()) => {}
                Err(e) if win32_code(&e) == ERROR_IO_PENDING.0 => {
                    GetOverlappedResult(handle, &ov, &mut n, true).map_err(|e| os_err(&e))?;
                }
                Err(e) => return Err(os_err(&e)),
            }
        }
        if n == 0 {
            return Err(io::Error::new(io::ErrorKind::WriteZero, "管道寫入 0 bytes"));
        }
        data = &data[n as usize..];
    }
    Ok(())
}

/// 以重疊 I/O 讀一次。對方關閉時回傳 `Ok(0)`。
fn read_some(handle: HANDLE, event: HANDLE, buf: &mut [u8]) -> io::Result<usize> {
    let mut ov = OVERLAPPED {
        hEvent: event,
        ..Default::default()
    };
    let mut n = 0u32;
    // SAFETY: 和 write_all 相同。ov、buf 和 n 在 I/O 完成前都有效，
    // pending 時由 GetOverlappedResult 等到完成。
    let r = unsafe {
        let _ = ResetEvent(event);
        match ReadFile(handle, Some(buf), Some(&mut n), Some(&mut ov)) {
            Ok(()) => Ok(()),
            Err(e) if win32_code(&e) == ERROR_IO_PENDING.0 => {
                GetOverlappedResult(handle, &ov, &mut n, true)
            }
            Err(e) => Err(e),
        }
    };
    match r {
        Ok(()) => Ok(n as usize),
        Err(e) => {
            let code = win32_code(&e);
            if code == ERROR_BROKEN_PIPE.0 || code == ERROR_PIPE_NOT_CONNECTED.0 {
                Ok(0)
            } else {
                Err(os_err(&e))
            }
        }
    }
}

/// 安裝畫面建立的管道。
pub struct PipeServer {
    conn: Conn,
    name: String,
}

impl PipeServer {
    /// 建立一個新的管道。名稱是 `\\.\pipe\<PRODUCT_NAME>-<32 個小寫十六進位字元>`，
    /// 十六進位字元來自 BCryptGenRandom 的 16 bytes。
    pub fn create() -> io::Result<PipeServer> {
        let name = format!("{}{}", name_prefix(), random_hex()?);
        // SAFETY: 名稱是 HSTRING，呼叫期間有效。安全性描述元給 None，使用預設值。
        let handle = unsafe {
            CreateNamedPipeW(
                &HSTRING::from(name.as_str()),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                BUF_SIZE,
                BUF_SIZE,
                0,
                None,
            )
        };
        if handle.is_invalid() {
            return Err(os_err(&windows::core::Error::from_thread()));
        }
        // 事件建立失敗時，handle 由下面的 Conn 之前的路徑負責關閉。
        let read_ev = match new_event() {
            Ok(e) => e,
            Err(e) => {
                close(handle);
                return Err(e);
            }
        };
        let write_ev = match new_event() {
            Ok(e) => e,
            Err(e) => {
                close(read_ev);
                close(handle);
                return Err(e);
            }
        };
        Ok(PipeServer {
            conn: Conn {
                handle,
                read_ev,
                write_ev,
                server: true,
                reader: LineReader::new(),
            },
            name,
        })
    }

    /// 管道的完整名稱，用來放在寫檔程式的命令列上。
    pub fn name(&self) -> &str {
        &self.name
    }

    /// 等寫檔程式連上，最多等 `timeout`，或 `give_up` 回傳 true 為止。連上之後核對
    /// 對方的 pid 等於 `expected_pid`，不相等就中斷連線並回傳錯誤。
    ///
    /// `timeout` 到期時回傳 `TimedOut`，`give_up` 造成的是 `Interrupted`，
    /// pid 不符時回傳 `PermissionDenied`。失敗時管道隨著 `self` 關閉。
    pub fn accept(
        self,
        expected_pid: u32,
        timeout: Duration,
        give_up: &dyn Fn() -> bool,
    ) -> io::Result<Conn> {
        let conn = self.conn;
        let handle = conn.handle;
        let event = conn.read_ev;
        let mut ov = OVERLAPPED {
            hEvent: event,
            ..Default::default()
        };
        let start = Instant::now();
        // SAFETY: ov 是這個函式的區域變數。若連線是 pending，下面每一條離開迴圈的路徑
        // 都會先等到連線完成或取消完成（GetOverlappedResult 的 bWait 為 true），
        // ov 才會在函式返回時被釋放。
        unsafe {
            let _ = ResetEvent(event);
            match ConnectNamedPipe(handle, Some(&mut ov)) {
                Ok(()) => {}
                Err(e) if win32_code(&e) == ERROR_PIPE_CONNECTED.0 => {}
                Err(e) if win32_code(&e) == ERROR_IO_PENDING.0 => loop {
                    let w = WaitForSingleObject(event, POLL.as_millis() as u32);
                    let stop = if w == WAIT_OBJECT_0 {
                        let mut n = 0u32;
                        GetOverlappedResult(handle, &ov, &mut n, false).map_err(|e| os_err(&e))?;
                        break;
                    } else if w == WAIT_TIMEOUT {
                        if give_up() {
                            Some(io::ErrorKind::Interrupted)
                        } else if start.elapsed() >= timeout {
                            Some(io::ErrorKind::TimedOut)
                        } else {
                            None
                        }
                    } else {
                        Some(io::ErrorKind::Other)
                    };
                    if let Some(kind) = stop {
                        let _ = CancelIoEx(handle, Some(&ov));
                        // 等取消完成，ov 才能放掉。
                        let mut n = 0u32;
                        let _ = GetOverlappedResult(handle, &ov, &mut n, true);
                        let why = match kind {
                            io::ErrorKind::Interrupted => "等待寫檔程式連線時被中斷",
                            io::ErrorKind::TimedOut => "等待寫檔程式連線逾時",
                            _ => "等待寫檔程式連線時發生錯誤",
                        };
                        return Err(io::Error::new(kind, why));
                    }
                },
                Err(e) => return Err(os_err(&e)),
            }
        }
        let mut client = 0u32;
        // SAFETY: handle 是這個連線擁有的管道 handle，client 是區域變數。
        let got = unsafe { GetNamedPipeClientProcessId(handle, &mut client) };
        if got.is_err() || client != expected_pid {
            // SAFETY: handle 有效。中斷連線之後這個連線不會再被使用，隨著 conn 關閉。
            unsafe {
                let _ = DisconnectNamedPipe(handle);
            }
            let msg = match got {
                Ok(()) => format!("管道另一端的 pid 是 {client}，預期是 {expected_pid}"),
                Err(e) => format!("無法取得管道另一端的 pid（預期是 {expected_pid}）：{e}"),
            };
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, msg));
        }
        Ok(conn)
    }
}

/// 寫檔程式連上管道。連上之後核對管道的建立者 pid 等於 `expected_pid`。
///
/// 名稱不符格式時回傳 `InvalidInput`，不開啟任何東西。pid 不符時回傳 `PermissionDenied`。
/// 不重試，管道不存在時回傳開啟的錯誤。
pub fn connect(name: &str, expected_pid: u32) -> io::Result<Conn> {
    if !valid_name(name) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "管道名稱的格式不正確",
        ));
    }
    // SAFETY: 名稱是 HSTRING，呼叫期間有效。SECURITY_IDENTIFICATION 讓管道的建立者
    // 只能辨識寫檔程式的身分，不能以寫檔程式的權限行事。
    let handle = unsafe {
        CreateFileW(
            &HSTRING::from(name),
            0xC000_0000, // GENERIC_READ | GENERIC_WRITE
            FILE_SHARE_MODE(0),
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(
                FILE_FLAG_OVERLAPPED.0 | SECURITY_SQOS_PRESENT.0 | SECURITY_IDENTIFICATION.0,
            ),
            None,
        )
    }
    .map_err(|e| os_err(&e))?;
    let mut server = 0u32;
    // SAFETY: handle 是剛開啟的有效 handle，server 是區域變數。
    let got = unsafe { GetNamedPipeServerProcessId(handle, &mut server) };
    if got.is_err() || server != expected_pid {
        close(handle);
        let msg = match got {
            Ok(()) => format!("管道建立者的 pid 是 {server}，預期是 {expected_pid}"),
            Err(e) => format!("無法取得管道建立者的 pid（預期是 {expected_pid}）：{e}"),
        };
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, msg));
    }
    let read_ev = match new_event() {
        Ok(e) => e,
        Err(e) => {
            close(handle);
            return Err(e);
        }
    };
    let write_ev = match new_event() {
        Ok(e) => e,
        Err(e) => {
            close(read_ev);
            close(handle);
            return Err(e);
        }
    };
    Ok(Conn {
        handle,
        read_ev,
        write_ev,
        server: false,
        reader: LineReader::new(),
    })
}

/// 一條已經核對過身分的連線。兩端用同一個型別。
///
/// 這個型別可以移到另一條執行緒，但不能同時被多條執行緒共用。
/// 需要在 `recv` 等待時送訊息，請用 [`Conn::sender`]。
pub struct Conn {
    handle: HANDLE,
    /// `recv` 專用的事件。
    read_ev: HANDLE,
    /// `send` 專用的事件。
    write_ev: HANDLE,
    /// 是安裝畫面那一端（管道的建立者）時為 true。
    server: bool,
    reader: LineReader,
}

// SAFETY: HANDLE 只是核心物件的參照，可以在不同執行緒使用。Conn 沒有實作 Sync，
// 所以同一時間只有一條執行緒操作它的事件。
unsafe impl Send for Conn {}

impl Conn {
    /// 送出一則訊息（用 `msg::encode`）。寫入到全部送出或失敗為止。
    pub fn send<T: Serialize>(&self, msg: &T) -> io::Result<()> {
        write_all(self.handle, self.write_ev, &encode(msg)?)
    }

    /// 讀到至少一則訊息、對方關閉或出錯為止。對方關閉時回傳 `Ok(空的 Vec)`。
    pub fn recv<T: DeserializeOwned>(&mut self) -> io::Result<Vec<T>> {
        let mut buf = [0u8; READ_CHUNK];
        loop {
            let n = read_some(self.handle, self.read_ev, &mut buf)?;
            if n == 0 {
                if self.reader.has_pending() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "對方關閉連線時，最後一則訊息還沒送完",
                    ));
                }
                return Ok(Vec::new());
            }
            let msgs = self
                .reader
                .push::<T>(&buf[..n])
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
            if !msgs.is_empty() {
                return Ok(msgs);
            }
        }
    }

    /// 複製出一個只能送訊息的分身，讓另一條執行緒可以在 `recv` 等待時送出訊息。
    pub fn sender(&self) -> io::Result<Sender> {
        let mut dup = HANDLE::default();
        // SAFETY: 來源與目標都是目前行程，self.handle 有效，dup 是區域變數。
        unsafe {
            let me = GetCurrentProcess();
            DuplicateHandle(
                me,
                self.handle,
                me,
                &mut dup,
                0,
                false,
                DUPLICATE_SAME_ACCESS,
            )
        }
        .map_err(|e| os_err(&e))?;
        match new_event() {
            Ok(write_ev) => Ok(Sender {
                handle: dup,
                write_ev,
            }),
            Err(e) => {
                close(dup);
                Err(e)
            }
        }
    }
}

impl Drop for Conn {
    fn drop(&mut self) {
        if self.server {
            // SAFETY: handle 有效，這是它最後一次使用。兩者的錯誤都忽略。
            unsafe {
                let _ = FlushFileBuffers(self.handle);
                let _ = DisconnectNamedPipe(self.handle);
            }
        }
        close(self.read_ev);
        close(self.write_ev);
        close(self.handle);
    }
}

/// 只能送訊息的分身，見 [`Conn::sender`]。
pub struct Sender {
    handle: HANDLE,
    write_ev: HANDLE,
}

// SAFETY: 同 Conn。Sender 沒有實作 Sync。
unsafe impl Send for Sender {}

impl Sender {
    pub fn send<T: Serialize>(&self, msg: &T) -> io::Result<()> {
        write_all(self.handle, self.write_ev, &encode(msg)?)
    }
}

impl Drop for Sender {
    fn drop(&mut self) {
        close(self.write_ev);
        close(self.handle);
    }
}

/// 測試用：不經過 `encode`，直接寫出原始位元組。
#[cfg(test)]
pub(super) fn write_raw_for_test(conn: &Conn, data: &[u8]) {
    write_all(conn.handle, conn.write_ev, data).unwrap();
}
