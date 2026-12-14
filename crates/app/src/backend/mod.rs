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
use shared::model::{
    Conversation, FoundUser, FriendRequest, Group, Mention, Message, MessageId, OutgoingFile,
    Settings, StickerInfo, ThreadKind, User,
};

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

#[allow(dead_code)] // TẠM (Phase 6): bỏ khi UI dùng hết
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

    // ---------------------------------------------------------------- bổ sung (Phase 4 phần 2)
    // Có cài đặt mặc định để backend nào chưa hỗ trợ vẫn biên dịch được. `send_text` là dạng
    // rút gọn của `send_message` (không @nhắc tên).

    /// Gửi tin chữ kèm `@nhắc tên` (chỉ nhóm; `pos`/`len` theo UTF-16 trên `text`).
    fn send_message(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        text: &str,
        quote: Option<Message>,
        mentions: Vec<Mention>,
    ) -> BoxFut<'_, BResult<Message>> {
        let _ = mentions;
        self.send_text(thread_id, kind, text, quote)
    }
    /// Một tin theo id (kể cả tin "đang gửi" `local-…`).
    fn message(&self, message_id: &str) -> Option<Message> {
        let _ = message_id;
        None
    }
    /// Tổng tin chưa đọc (bỏ hội thoại tắt thông báo) — cho badge/tray.
    fn total_unread(&self) -> u32 {
        self.conversations()
            .map(|cs| cs.iter().filter(|c| !c.muted).map(|c| c.unread_count).sum())
            .unwrap_or(0)
    }
    /// Kết nối lại realtime (sau `ConnectionState::Kicked` / `Offline { retry_in: None }`).
    fn reconnect(&self) -> BResult<()> {
        Err("chưa hỗ trợ".into())
    }
    /// Tắt / bật thông báo hội thoại.
    fn set_muted(&self, thread_id: &str, kind: ThreadKind, muted: bool) -> BoxFut<'_, BResult<()>> {
        let _ = (thread_id, kind, muted);
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    /// Báo "đã xem" các tin mới nhất của hội thoại (gọi khi mở / đang xem hội thoại có tin mới).
    fn mark_seen(&self, thread_id: &str) -> BoxFut<'_, BResult<()>> {
        let _ = thread_id;
        Box::pin(async { Ok(()) })
    }
    /// Gửi lại tin chữ bị lỗi (`SendStatus::Failed`).
    fn resend(&self, failed: Message) -> BoxFut<'_, BResult<Message>> {
        let _ = failed;
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    // ---------------------------------------------------------------- Phase 6: danh bạ, nhóm, cài đặt

    /// Tìm người theo số điện thoại (`None` = không có / ẩn khỏi tìm kiếm).
    fn find_user(&self, phone: &str) -> BoxFut<'_, BResult<Option<FoundUser>>> {
        let _ = phone;
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    /// Gửi lời mời kết bạn kèm lời nhắn.
    fn send_friend_request(&self, user_id: &str, message: &str) -> BoxFut<'_, BResult<()>> {
        let _ = (user_id, message);
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    /// Đồng ý lời mời kết bạn của `user_id`.
    fn accept_friend_request(&self, user_id: &str) -> BoxFut<'_, BResult<()>> {
        let _ = user_id;
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    /// Lời mời kết bạn đã nhận (chưa xử lý), mới nhất trước.
    fn friend_requests(&self) -> Vec<FriendRequest> {
        Vec::new()
    }
    /// Một nhóm theo id.
    fn group(&self, group_id: &str) -> Option<Group> {
        let _ = group_id;
        None
    }
    /// Tạo nhóm với các thành viên (bạn bè); trả id nhóm mới.
    fn create_group(
        &self,
        name: Option<String>,
        member_ids: Vec<String>,
    ) -> BoxFut<'_, BResult<String>> {
        let _ = (name, member_ids);
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    fn add_group_members(&self, group_id: &str, user_ids: Vec<String>) -> BoxFut<'_, BResult<()>> {
        let _ = (group_id, user_ids);
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    fn remove_group_member(&self, group_id: &str, user_id: &str) -> BoxFut<'_, BResult<()>> {
        let _ = (group_id, user_id);
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    fn rename_group(&self, group_id: &str, name: &str) -> BoxFut<'_, BResult<()>> {
        let _ = (group_id, name);
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    /// Rời nhóm (hội thoại nhóm biến khỏi danh sách).
    fn leave_group(&self, group_id: &str) -> BoxFut<'_, BResult<()>> {
        let _ = group_id;
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    /// Tìm tin trong một hội thoại (không dấu).
    fn search_in(&self, thread_id: &str, query: &str, limit: usize) -> BResult<Vec<Message>> {
        let _ = (thread_id, query, limit);
        Ok(Vec::new())
    }
    /// Cài đặt hiện tại (mặc định nếu chưa lưu).
    fn settings(&self) -> Settings {
        Settings::default()
    }
    fn save_settings(&self, settings: Settings) -> BResult<()> {
        let _ = settings;
        Err("chưa hỗ trợ".into())
    }
    /// Dung lượng dữ liệu cục bộ (CSDL + cache media), byte.
    fn cache_size(&self) -> u64 {
        0
    }
    /// Xoá cache media (không xoá tin nhắn).
    fn clear_cache(&self) -> BoxFut<'_, BResult<()>> {
        Box::pin(async { Ok(()) })
    }

    // ---------------------------------------------------------------- media (Phase 5)

    /// Gửi ảnh/tệp (mỗi tệp một tin; ảnh gửi kiểu ảnh, còn lại kiểu tệp). Hiện ngay bản
    /// "đang gửi" (qua `AppEvent::MessageUpserted`), trả các tin đã gửi.
    fn send_files(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        files: Vec<OutgoingFile>,
    ) -> BoxFut<'_, BResult<Vec<Message>>> {
        let _ = (thread_id, kind, files);
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    /// Gửi sticker.
    fn send_sticker(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        sticker: StickerInfo,
    ) -> BoxFut<'_, BResult<Message>> {
        let _ = (thread_id, kind, sticker);
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    /// Tìm sticker theo từ khoá (vd "haha", "yêu"); rỗng → bộ gợi ý mặc định.
    fn search_stickers(&self, keyword: &str) -> BoxFut<'_, BResult<Vec<StickerInfo>>> {
        let _ = keyword;
        Box::pin(async { Ok(Vec::new()) })
    }

    /// Chuyển tiếp tin chữ tới 1–5 hội thoại cùng loại; trả số hội thoại gửi thành công.
    fn forward_text(
        &self,
        msg: Message,
        targets: Vec<String>,
        kind: ThreadKind,
    ) -> BoxFut<'_, BResult<usize>> {
        let _ = (msg, targets, kind);
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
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
