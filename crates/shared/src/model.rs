use serde::{Deserialize, Serialize};

use crate::Timestamp;

/// ID người dùng / nhóm phía Zalo là chuỗi số (vd "1234567890123456789").
pub type UserId = String;
pub type ThreadId = String;
pub type MessageId = String;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct User {
    pub id: UserId,
    pub display_name: String,
    pub avatar_url: Option<String>,
    pub phone: Option<String>,
    /// Đã là bạn bè trên Zalo.
    pub is_friend: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Group {
    pub id: ThreadId,
    pub name: String,
    pub avatar_url: Option<String>,
    pub creator_id: Option<UserId>,
    pub admin_ids: Vec<UserId>,
    pub member_ids: Vec<UserId>,
    /// Tổng số thành viên (có thể lớn hơn member_ids.len() nếu chưa tải hết).
    pub member_count: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThreadKind {
    /// Hội thoại 1-1 (thread id = id người kia).
    User,
    Group,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Conversation {
    pub id: ThreadId,
    pub kind: ThreadKind,
    pub title: String,
    pub avatar_url: Option<String>,
    pub last_message: Option<Message>,
    pub unread_count: u32,
    pub pinned: bool,
    pub muted: bool,
    /// Lần hoạt động gần nhất (tin cuối hoặc cập nhật từ máy chủ).
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub last_activity: Option<Timestamp>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Content {
    Text {
        text: String,
    },
    Image {
        url: String,
        thumb_url: Option<String>,
        width: Option<u32>,
        height: Option<u32>,
        #[serde(default)]
        caption: Option<String>,
    },
    File {
        url: String,
        name: String,
        size: u64,
    },
    Sticker {
        id: u64,
        category_id: u64,
        url: Option<String>,
    },
    Video {
        url: String,
        thumb_url: Option<String>,
        duration_ms: Option<u64>,
        #[serde(default)]
        caption: Option<String>,
    },
    Voice {
        url: String,
        duration_ms: Option<u64>,
    },
    Gif {
        url: String,
        thumb_url: Option<String>,
    },
    Link {
        url: String,
        title: Option<String>,
        description: Option<String>,
        thumb_url: Option<String>,
    },
    /// Tin hệ thống / loại chưa hỗ trợ: hiển thị mô tả thô.
    Unsupported {
        kind: String,
        summary: String,
    },
}

/// Lời mời kết bạn nhận được (từ realtime `fr/req_v2` hoặc API).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FriendRequest {
    pub user: User,
    /// Lời nhắn kèm lời mời.
    pub message: String,
    #[serde(with = "time::serde::rfc3339")]
    pub received_at: Timestamp,
}

/// Kết quả tìm người theo số điện thoại.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FoundUser {
    pub user: User,
    /// Đã là bạn bè.
    pub is_friend: bool,
    /// Mình đã gửi lời mời và đang chờ.
    pub request_sent: bool,
}

/// Giao diện sáng / tối / theo hệ thống.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

/// Cài đặt của ứng dụng (lưu cục bộ).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: Theme,
    /// Hiện thông báo hệ thống khi có tin mới.
    pub notifications: bool,
    /// Hiện nội dung tin trong thông báo (tắt = chỉ báo "Bạn có tin nhắn mới").
    pub notification_preview: bool,
    /// Phát âm thanh khi có tin mới.
    pub sound: bool,
    /// Nhấn Enter để gửi (tắt = Ctrl+Enter để gửi, Enter xuống dòng).
    pub enter_to_send: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            notifications: true,
            notification_preview: true,
            sound: false,
            enter_to_send: true,
        }
    }
}

/// Sticker để chọn / gửi (`getStickersDetail` của Zalo).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickerInfo {
    pub id: u64,
    pub category_id: u64,
    /// `type` của Zalo (cần khi gửi).
    pub kind: i64,
    /// Ảnh tĩnh / động để hiển thị.
    pub url: Option<String>,
}

/// Tệp người dùng chọn để gửi (ảnh → gửi dạng ảnh; còn lại → gửi dạng tệp).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutgoingFile {
    pub name: String,
    pub bytes: Vec<u8>,
    /// MIME nếu biết (vd "image/png"); không có thì đoán theo đuôi tên.
    pub mime: Option<String>,
}

impl OutgoingFile {
    /// Là ảnh (gửi kiểu ảnh)?
    pub fn is_image(&self) -> bool {
        if let Some(m) = &self.mime {
            return m.starts_with("image/") && m != "image/svg+xml";
        }
        let ext = self
            .name
            .rsplit('.')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        matches!(
            ext.as_str(),
            "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp"
        )
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reaction {
    pub emoji: String,
    pub user_ids: Vec<UserId>,
}

/// Trạng thái gửi của tin mình gửi (tin người khác luôn `Sent`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SendStatus {
    #[default]
    Sent,
    /// Đang chờ máy chủ xác nhận.
    Pending,
    /// Gửi thất bại (có thể gửi lại).
    Failed,
}

/// `@nhắc tên` trong tin nhóm; `user_id == "-1"` là @Tất cả. `pos`/`len` tính theo UTF-16 như Zalo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mention {
    pub user_id: UserId,
    pub pos: u32,
    pub len: u32,
}

/// Tin được trích dẫn khi trả lời (bản tóm tắt để hiển thị).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuotePreview {
    pub message_id: MessageId,
    pub client_id: String,
    pub sender_id: UserId,
    pub sender_name: Option<String>,
    /// Chữ của tin gốc, hoặc mô tả ngắn ("[Hình ảnh]"...).
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub id: MessageId,
    /// `cliMsgId` của Zalo, cần cho thu hồi / reaction.
    pub client_id: String,
    pub thread_id: ThreadId,
    pub thread_kind: ThreadKind,
    pub sender_id: UserId,
    pub sender_name: Option<String>,
    pub is_self: bool,
    pub content: Content,
    pub quote: Option<QuotePreview>,
    pub mentions: Vec<Mention>,
    pub reactions: Vec<Reaction>,
    pub recalled: bool,
    #[serde(default)]
    pub status: SendStatus,
    #[serde(with = "time::serde::rfc3339")]
    pub sent_at: Timestamp,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_serializes_with_tag() {
        let c = Content::Text {
            text: "xin chào".into(),
        };
        let json = serde_json::to_string(&c).unwrap();
        assert_eq!(json, r#"{"type":"text","text":"xin chào"}"#);
    }
}
