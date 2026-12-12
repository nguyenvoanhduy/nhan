//! `nhan-core` — logic ứng dụng Nhắn, nằm giữa `zproto` (giao thức) và `app` (giao diện).
//!
//! Trách nhiệm (xem PLAN.md):
//! - Lưu và khôi phục phiên đăng nhập (cookie, imei, secret) qua OS keyring.
//! - Cache cục bộ (SQLite + FTS5) cho hội thoại, tin nhắn, danh bạ.
//! - Chuyển kiểu thô của `zproto` sang `shared::model`.
//! - Phát luồng sự kiện cho giao diện.

pub use shared::model;
