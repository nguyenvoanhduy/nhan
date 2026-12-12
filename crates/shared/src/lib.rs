//! Mô hình dữ liệu dùng chung giữa `nhan-core` (logic) và `app` (giao diện).
//! Đây là mô hình *của Nhắn*, độc lập với định dạng thô của giao thức Zalo
//! (định dạng thô nằm trong crate `zproto`, `nhan-core` chịu trách nhiệm chuyển đổi).

pub mod event;
pub mod model;

/// Thời điểm, serialize dạng RFC3339.
pub type Timestamp = time::OffsetDateTime;
