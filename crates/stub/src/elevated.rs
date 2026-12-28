//! 安裝畫面與寫檔程式之間的傳輸（ADR-0015 第 2 節）。
//!
//! 範圍是整台電腦時，安裝畫面以一般權限執行，寫檔程式以系統管理員權限執行，兩者以具名管道溝通。
//! 這個模組只提供管道的建立與連線、雙方的身分核對，以及一行一個 JSON 的訊息格式。
//! 它不啟動任何行程，也不呼叫安裝核心。
//!
//! 以系統管理員權限執行的寫檔程式只透過這個模組接收指令，所以這裡的每一個檢查，
//! 都是為了讓其他程式無法冒充安裝畫面或寫檔程式。

pub mod msg;
pub mod pipe;
pub mod remote;

pub use msg::{Finished, LineReader, MAX_LINE, MsgError, ToUi, ToWorker, WireCause, encode};
pub use pipe::{Conn, PipeServer, Sender, connect};
pub use remote::{
    CONNECT_TIMEOUT, DriveError, Driven, Event, RemoteDesktop, RemoteRecycle, RemoteRecycled,
    WorkerProcess, drive,
};

#[cfg(test)]
mod tests;
