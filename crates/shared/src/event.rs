//! Sự kiện từ lõi (`nhan-core`) lên giao diện. Dùng chung cho bản desktop (dữ liệu thật)
//! và bản web (dữ liệu giả).

use std::time::Duration;

use crate::model::{Message, MessageId, ThreadId, UserId};

/// Trạng thái kết nối realtime.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionState {
    Connecting,
    Online,
    /// Mất kết nối; `retry_in = None` nghĩa là không tự nối lại nữa.
    Offline {
        retry_in: Option<Duration>,
    },
    /// Bị đá vì có Zalo Web khác đang mở cho tài khoản này.
    Kicked,
}

#[derive(Debug, Clone, PartialEq)]
pub enum AppEvent {
    Connection(ConnectionState),
    /// Đang / đã đồng bộ danh bạ, nhóm, ghim.
    SyncStarted,
    SyncFinished,
    /// Danh sách hội thoại cần đọc lại (tin mới, chưa đọc, ghim, tên...).
    ConversationsChanged,
    /// Danh bạ / nhóm thay đổi.
    ContactsChanged,
    /// Tin mới hoặc tin vừa đổi (trạng thái gửi, nội dung...). Khoá theo `message.id`.
    MessageUpserted(Box<Message>),
    /// Tin "đang gửi" `local_id` đã được máy chủ nhận, nay mang id thật.
    MessageConfirmed {
        thread_id: ThreadId,
        local_id: MessageId,
        message: Box<Message>,
    },
    MessageRecalled {
        thread_id: ThreadId,
        message_id: MessageId,
    },
    MessageDeleted {
        thread_id: ThreadId,
        message_id: MessageId,
    },
    ReactionsChanged {
        thread_id: ThreadId,
        message_id: MessageId,
    },
    Typing {
        thread_id: ThreadId,
        user_id: UserId,
    },
    Seen {
        thread_id: ThreadId,
        message_id: MessageId,
        user_ids: Vec<UserId>,
    },
    /// Ảnh/tệp `url` vừa được lưu vào cache trên máy → giao diện vẽ lại bằng bản cục bộ.
    MediaCached {
        url: String,
    },
    /// Thông tin / quyền / bảng tin của một nhóm đổi (phó nhóm, cài đặt, ghim, ghi chú, bình chọn...).
    GroupChanged {
        group_id: ThreadId,
    },
    /// Bình chọn đổi (có phiếu mới, khoá...).
    PollChanged {
        poll_id: u64,
    },
    /// Thẻ phân loại hội thoại đổi.
    LabelsChanged,
    /// Đã đăng xuất (chủ động hoặc phiên hết hạn).
    LoggedOut,
}
