//! `nhan-core` — logic ứng dụng Nhắn, nằm giữa `zproto` (giao thức) và `app` (giao diện).
//!
//! Trách nhiệm (xem PLAN.md):
//! - `session`: lưu và khôi phục phiên đăng nhập (file mã hoá, khoá trong OS keyring).
//! - `store`: cache cục bộ SQLite + FTS5 cho hội thoại, tin nhắn, danh bạ, nhóm.
//! - `mapping`: chuyển kiểu thô của `zproto` sang `shared::model`.
//! - `paths`: thư mục dữ liệu của ứng dụng.
//! - `engine` (`Core`): đăng nhập, đồng bộ, realtime → Store → `bus` (`AppEvent`), gửi tin.
//! - `ratelimit`: giới hạn tốc độ gửi.
//! - `media`: cache ảnh theo URL, lưu tệp về máy, mở thư mục chứa (Phase 6.5).
//! - `update`: kiểm tra bản Nhắn mới qua GitHub Releases (tuỳ chọn).

pub mod bus;
mod engine;
pub mod mapping;
pub mod media;
pub mod paths;
pub mod ratelimit;
pub mod session;
pub mod store;
pub mod update;

pub use bus::{AppEvent, ConnectionState, EventBus};
pub use engine::Core;
pub use shared::model;
pub use zproto::QrEvent;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Zalo(#[from] zproto::Error),
    #[error("CSDL: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("keyring: {0}")]
    Keyring(String),
    #[error("I/O: {0}")]
    Io(#[from] std::io::Error),
    #[error("dữ liệu: {0}")]
    Data(String),
    #[error("chưa đăng nhập")]
    NotLoggedIn,
}

pub type Result<T> = std::result::Result<T, Error>;
