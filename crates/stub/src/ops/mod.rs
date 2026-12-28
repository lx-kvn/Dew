//! 有副作用的動作（ADR-0002）。`desktop`、`files`、`registry`、`shortcut` 的每個動作都先經過日誌記下來，
//! 才真的去做。`remove` 是刪除的底層工具，本身不記日誌，由呼叫的人負責。

pub mod desktop;
pub mod file_type;
pub mod files;
pub mod path_env;
pub mod recorder;
pub mod registry;
pub mod remove;
pub mod shortcut;
