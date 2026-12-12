//! EventBus: luồng sự kiện từ `nhan-core` lên giao diện (tokio broadcast).
//!
//! Giao diện nhận `AppEvent` rồi đọc lại dữ liệu cần thiết từ [`crate::Core`] (Store là nguồn
//! sự thật). Sự kiện chỉ mang đủ thông tin để biết phải làm mới phần nào.

pub use shared::event::{AppEvent, ConnectionState};
use shared::model::MessageId;
use tokio::sync::broadcast;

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
