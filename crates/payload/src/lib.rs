//! 負載格式 v1（ADR-0008）：寫入、從 exe 找出來、讀出檔案內容。
//!
//! 負載接在空殼程式本體後面，起點是 exe 最後一個區段的結尾（ADR-0001）。
//! 讀的是外來的檔案，所以任何輸入都只能得到錯誤或正確的資料，不能讓程式崩潰或吃光記憶體。

mod background;
mod error;
mod file_type;
mod format;
mod image;
mod manifest;
mod pe;
mod read;
mod screen;
pub mod version;
mod write;

pub use background::{
    Aspect, MAX_ARROW_LEN, MAX_ARROW_SIDE, MAX_BACKGROUND_LEN, MAX_BACKGROUND_SIDE,
};
pub use error::PayloadError;
pub use file_type::{
    FileType, FileTypeError, MAX_EXT_LEN, MAX_FILE_TYPES, MAX_TYPE_NAME_LEN, check_file_types,
    normalize_ext,
};
pub use format::{Codec, HEADER_LEN, MAGIC, MAX_MANIFEST_LEN, VERSION};
pub use image::{ImageFormat, image_info};
pub use manifest::{
    FileEntry, InstallScope, MAX_COMPONENT_LEN, MAX_ICON_LEN, MAX_PATH_LEN, Manifest, NameError,
    PNG_SIGNATURE, check_folder_name, is_reserved_name, path_dir_is_safe,
};
pub use read::{EntryReader, FileReader, NextFile, Payload, open};
pub use screen::{MAX_SCREEN_LEN, UninstallScreen};
pub use write::{WriteOptions, write_payload, write_payload_with};

pub type Result<T> = std::result::Result<T, PayloadError>;

#[cfg(test)]
mod tests;
