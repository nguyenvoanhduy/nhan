//! `zproto` — giao thức Zalo cho client cá nhân, viết bằng Rust.
//!
//! Port từ [zca-js](https://github.com/RFS-ADRENO/zca-js) (giấy phép MIT), xem `NOTICE`.
//! Tài liệu giao thức: `docs/protocol-notes.md`.
//!
//! Crate này chỉ biết giao thức (đăng nhập, mã hoá, HTTP, WebSocket) và trả về
//! kiểu dữ liệu thô của Zalo. Chuyển sang mô hình của Nhắn là việc của `nhan-core`.
//!
//! Không phải sản phẩm của VNG/Zalo và không liên kết với VNG/Zalo.

pub mod crypto;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("chưa đăng nhập")]
    NotLoggedIn,
    #[error("Zalo trả lỗi {code}: {message}")]
    Api { code: i64, message: String },
    #[error("dữ liệu không hợp lệ: {0}")]
    Decode(String),
    #[error("lỗi mã hoá: {0}")]
    Crypto(String),
}

pub type Result<T> = std::result::Result<T, Error>;
