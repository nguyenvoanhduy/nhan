//! `zproto` — giao thức Zalo cho client cá nhân, viết bằng Rust.
//!
//! Port từ [zca-js](https://github.com/RFS-ADRENO/zca-js) (giấy phép MIT), xem `NOTICE`.
//! Tài liệu giao thức: `docs/protocol-notes.md`.
//!
//! Crate này chỉ biết giao thức (đăng nhập, mã hoá, HTTP, WebSocket) và trả về
//! kiểu dữ liệu thô của Zalo. Chuyển sang mô hình của Nhắn là việc của `nhan-core`.
//!
//! Không phải sản phẩm của VNG/Zalo và không liên kết với VNG/Zalo.

pub mod api;
pub mod context;
pub mod crypto;
mod http;
pub mod listen;
pub mod login;
pub mod media;
pub mod types;

pub use api::Zalo;
pub use context::{Credentials, Session};
pub use listen::{ListenOptions, Listener};
pub use login::{QrEvent, login_cookie, login_qr};
pub use types::ThreadType;
pub use types::event::Event;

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
    #[error("tham số không hợp lệ: {0}")]
    InvalidInput(String),
    #[error("lỗi WebSocket: {0}")]
    WebSocket(String),
    #[error("lỗi mạng: {0}")]
    Http(String),
    #[error("đăng nhập thất bại: {0}")]
    Login(String),
    #[error("mã QR đã hết hạn")]
    QrExpired,
    #[error("đăng nhập bị từ chối trên điện thoại")]
    QrDeclined,
}

impl From<reqwest::Error> for Error {
    fn from(e: reqwest::Error) -> Self {
        // Bỏ URL khỏi thông báo: query có thể chứa tham số đăng nhập.
        Error::Http(e.without_url().to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;
