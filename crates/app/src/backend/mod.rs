//! Hợp đồng giữa giao diện và nguồn dữ liệu.
//!
//! - `MockBackend` (`mock.rs`): dữ liệu giả, chạy được trên web — để phát triển/kiểm thử UI.
//! - `RealBackend` (`real.rs`, chỉ feature `desktop`): nối `nhan-core` (Zalo thật).
//!
//! Giao diện chỉ dùng trait này (`Rc<dyn Backend>` trong context của Dioxus). Hàm đọc là đồng bộ
//! (Store cục bộ, nhanh); hàm có mạng trả `BoxFut`. Giao diện nghe `events()` để biết khi nào
//! đọc lại dữ liệu.

use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;

use futures_channel::mpsc::UnboundedReceiver;
use shared::Timestamp;
pub use shared::event::{AppEvent, ConnectionState};
use shared::model::{Conversation, Group, Message, MessageId, ThreadKind, User};

pub mod mock;
#[cfg(feature = "desktop")]
pub mod real;

pub type BoxFut<'a, T> = Pin<Box<dyn Future<Output = T> + 'a>>;
/// Lỗi đã được diễn đạt bằng tiếng Việt cho người dùng.
pub type BResult<T> = Result<T, String>;

/// Trạng thái đăng nhập QR để hiển thị.
#[derive(Debug, Clone, PartialEq)]
pub enum QrStatus {
    /// Ảnh PNG của mã QR mới.
    Image(Vec<u8>),
    /// Đã quét bởi `name`, chờ xác nhận trên điện thoại.
    Scanned { name: String },
    /// Đã xác nhận, đang lấy phiên.
    Confirmed,
}

/// Lỗi đăng nhập QR mà UI xử lý riêng.
#[derive(Debug, Clone, PartialEq)]
pub enum QrError {
    /// Mã hết hạn → hiện nút "Tạo mã mới".
    Expired,
    /// Người dùng bấm từ chối trên điện thoại.
    Declined,
    Other(String),
}

/// Con trỏ phân trang tin nhắn (cuộn ngược): lấy các tin trước tin này.
#[derive(Debug, Clone, PartialEq)]
pub struct Cursor {
    pub sent_at: Timestamp,
    pub id: MessageId,
}

impl From<&Message> for Cursor {
    fn from(m: &Message) -> Self {
        Cursor {
            sent_at: m.sent_at,
            id: m.id.clone(),
        }
    }
}

pub trait Backend {
    /// Kênh sự kiện mới cho một người nghe.
    fn events(&self) -> UnboundedReceiver<AppEvent>;

    // ---------------------------------------------------------------- phiên
    /// Khôi phục phiên đã lưu. `Ok(false)` = chưa có phiên (hiện màn QR).
    fn restore(&self) -> BoxFut<'_, BResult<bool>>;
    /// Một lượt đăng nhập QR; `on_status` được gọi trên luồng UI.
    fn login_qr(&self, on_status: Box<dyn FnMut(QrStatus)>) -> BoxFut<'_, Result<(), QrError>>;
    /// Đăng xuất; `wipe_data` xoá cả dữ liệu trên máy.
    fn logout(&self, wipe_data: bool) -> BoxFut<'_, BResult<()>>;
    fn own_id(&self) -> Option<String>;

    // ---------------------------------------------------------------- đọc (cục bộ)
    fn conversations(&self) -> BResult<Vec<Conversation>>;
    /// Tin của hội thoại, thứ tự cũ → mới; `before = None` là trang mới nhất.
    fn messages(
        &self,
        thread_id: &str,
        before: Option<&Cursor>,
        limit: usize,
    ) -> BResult<Vec<Message>>;
    fn user(&self, id: &str) -> Option<User>;
    fn friends(&self) -> BResult<Vec<User>>;
    fn groups(&self) -> BResult<Vec<Group>>;
    fn search(&self, query: &str, limit: usize) -> BResult<Vec<Message>>;
    /// Hội thoại đang mở (đánh dấu đã đọc; tin tới không tăng chưa đọc). `None` khi đóng.
    fn set_open_thread(&self, thread_id: Option<&str>);

    // ---------------------------------------------------------------- hành động (mạng)
    fn send_text(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        text: &str,
        quote: Option<Message>,
    ) -> BoxFut<'_, BResult<Message>>;
    fn react(&self, msg: Message, emoji: &str) -> BoxFut<'_, BResult<()>>;
    fn recall(&self, msg: Message) -> BoxFut<'_, BResult<()>>;
    fn delete_for_me(&self, msg: Message) -> BoxFut<'_, BResult<()>>;
    fn send_typing(&self, thread_id: &str, kind: ThreadKind) -> BoxFut<'_, BResult<()>>;
    fn set_pinned(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        pinned: bool,
    ) -> BoxFut<'_, BResult<()>>;
}

/// Backend dùng trong context của Dioxus.
pub type SharedBackend = Rc<dyn Backend>;

/// Backend mặc định theo nền tảng: desktop → RealBackend, web → MockBackend.
pub fn default_backend() -> SharedBackend {
    #[cfg(feature = "desktop")]
    {
        Rc::new(real::RealBackend::new())
    }
    #[cfg(not(feature = "desktop"))]
    {
        Rc::new(mock::MockBackend::new())
    }
}
