//! EventBus: luồng sự kiện từ `nhan-core` lên giao diện (tokio broadcast).
//!
//! Giao diện nhận `AppEvent` rồi đọc lại dữ liệu cần thiết từ [`crate::Core`] (Store là nguồn
//! sự thật). Sự kiện chỉ mang đủ thông tin để biết phải làm mới phần nào.

use std::time::Duration;

use shared::model::{Message, MessageId, ThreadId, UserId};
use tokio::sync::broadcast;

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
    /// Đã đăng xuất (chủ động hoặc phiên hết hạn).
    LoggedOut,
}

/// Bên phát; nhân bản rẻ. Gửi khi không ai nghe thì bỏ qua.
#[derive(Debug, Clone)]
pub struct EventBus {
    tx: broadcast::Sender<AppEvent>,
}

impl EventBus {
    pub fn new(capacity: usize) -> Self {
        let (tx, _) = broadcast::channel(capacity.max(16));
        Self { tx }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<AppEvent> {
        self.tx.subscribe()
    }

    pub fn emit(&self, ev: AppEvent) {
        let _ = self.tx.send(ev);
    }
}

impl Default for EventBus {
    fn default() -> Self {
        Self::new(1024)
    }
}

/// Id tạm của tin "đang gửi" theo `client_id` (ổn định để UI thay thế khi có id thật).
pub fn local_message_id(client_id: &str) -> MessageId {
    format!("local-{client_id}")
}
