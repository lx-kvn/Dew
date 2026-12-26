//! 無訊息模式（ADR-0019）使用的參數、結束代碼和記錄檔，以及安裝和解除安裝的流程。

pub mod apps;
pub mod args;
pub mod code;
pub mod install;
pub mod log;
pub mod uninstall;

use crate::env::Env;
use crate::self_delete;
use log::Log;

/// 清除之前搬走、還沒刪除的解除安裝程式，結果寫入記錄檔。安裝和解除安裝共用。
fn sweep_trash(env: &Env, log: &mut Log) {
    let swept = self_delete::sweep_trash(env);
    for path in &swept.removed {
        log.line(&format!("Removed leftover file: {}", path.display()));
    }
    for (path, _) in &swept.skipped {
        log.line(&format!("Leftover file still in use: {}", path.display()));
    }
}
