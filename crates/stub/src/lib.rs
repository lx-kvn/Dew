//! 安裝檔空殼本體的邏輯。

pub mod busy;
pub mod elevated;
pub mod end_apps;
pub mod env;
pub mod install;
pub mod item;
pub mod journal;
pub mod ops;
pub mod pending;
pub use ::ui::product;
pub mod role;
pub mod roots;
pub mod secure;
pub mod self_delete;
pub mod silent;
pub mod ui;
pub mod undo;
pub mod uninstall;
pub use payload::version;
