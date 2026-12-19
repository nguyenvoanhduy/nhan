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
    /// Cài đặt quyền của nhóm (`setting` trong `getGroupInfo`); `None` = chưa biết.
    #[serde(default)]
    pub settings: Option<GroupSettings>,
}

/// Cài đặt nhóm (Zalo `updateGroupSettings`). `creator_id` = trưởng nhóm, `admin_ids` = phó nhóm.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupSettings {
    /// `blockName`: chỉ trưởng/phó được đổi tên & ảnh nhóm.
    pub lock_rename: bool,
    /// `signAdminMsg`: đánh dấu tin của trưởng/phó.
    pub sign_admin_msg: bool,
    /// `setTopicOnly`: chỉ trưởng/phó được ghim tin / ghi chú.
    pub admin_only_pin: bool,
    /// `enableMsgHistory`: thành viên mới xem được tin cũ.
    pub new_members_see_history: bool,
    /// `joinAppr`: duyệt thành viên mới.
    pub join_approval: bool,
    /// `lockCreatePost`: thành viên không được tạo ghi chú, nhắc hẹn.
    pub lock_create_note: bool,
    /// `lockCreatePoll`: thành viên không được tạo bình chọn.
    pub lock_create_poll: bool,
    /// `lockSendMsg`: chỉ trưởng/phó được gửi tin.
    pub lock_send_msg: bool,
    /// `lockViewMember`: thành viên không xem được danh sách thành viên.
    pub lock_view_members: bool,
}

/// Vai trò của một người trong nhóm.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupRole {
    Owner,
    Deputy,
    Member,
}

impl Group {
    pub fn role_of(&self, user_id: &str) -> GroupRole {
        if self.creator_id.as_deref() == Some(user_id) {
            GroupRole::Owner
        } else if self.admin_ids.iter().any(|a| a == user_id) {
            GroupRole::Deputy
        } else {
            GroupRole::Member
        }
    }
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
    /// Lưu trữ / ẩn / đánh dấu chưa đọc / tin tự xoá / tắt thông báo có hạn (Phase 6.7).
    #[serde(default)]
    pub flags: ConvFlags,
}

/// Trạng thái phụ của hội thoại (Phase 6.7).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConvFlags {
    /// Đã lưu trữ (`updateArchivedChatList`) — không hiện trong danh sách chính.
    pub archived: bool,
    /// Ẩn trò chuyện (`setHiddenConversations`) — chỉ hiện khi nhập đúng mã PIN.
    pub hidden: bool,
    /// Đánh dấu chưa đọc (`addUnreadMark`).
    pub marked_unread: bool,
    /// Tin tự xoá sau (ms): 1 ngày / 7 ngày / 14 ngày; `None` = tắt.
    pub auto_delete_ms: Option<u64>,
    /// Tắt thông báo tới thời điểm này (`None` + `muted` = mãi mãi).
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub muted_until: Option<Timestamp>,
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
        /// Id album (`groupLayoutId`) nếu ảnh thuộc một album.
        #[serde(default)]
        group_layout_id: Option<String>,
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
        #[serde(default)]
        width: Option<u32>,
        #[serde(default)]
        height: Option<u32>,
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
    /// Bình chọn trong nhóm (`group.poll`). Chi tiết / bỏ phiếu qua `Backend::poll` / `vote_poll`.
    Poll {
        poll_id: u64,
        question: String,
    },
    /// Danh thiếp (`chat.recommended` với `action` "*.user").
    Contact {
        user_id: UserId,
        name: String,
        avatar_url: Option<String>,
        phone: Option<String>,
    },
    /// Vị trí (`chat.location.new`).
    Location {
        lat: f64,
        lng: f64,
        title: Option<String>,
        address: Option<String>,
    },
    /// Nhắc hẹn (`chat.todo` / nhắc hẹn nhóm): tiêu đề + thời điểm (nếu có).
    Reminder {
        title: String,
        #[serde(default, with = "time::serde::rfc3339::option")]
        at: Option<Timestamp>,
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
    /// Tự hỏi GitHub xem có bản Nhắn mới không (lúc mở app, rồi mỗi ngày một lần).
    pub check_updates: bool,
    /// Phiên bản người dùng đã bấm "Bỏ qua" (không nhắc lại bản này).
    pub skipped_update: Option<String>,
    /// Bật API cục bộ (127.0.0.1) cho bot trên cùng máy (`nhan-api`, mặc định tắt).
    pub api_enabled: bool,
    /// Cổng của API cục bộ.
    pub api_port: u16,
}

/// Cổng mặc định của API cục bộ (trùng `nhan_api::DEFAULT_PORT`).
pub const DEFAULT_API_PORT: u16 = 17_890;

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            notifications: true,
            notification_preview: true,
            sound: false,
            enter_to_send: true,
            check_updates: true,
            skipped_update: None,
            api_enabled: false,
            api_port: DEFAULT_API_PORT,
        }
    }
}

/// Bản phát hành mới hơn bản đang chạy (từ GitHub Releases).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateInfo {
    /// Phiên bản, không có tiền tố "v" (vd "0.2.0").
    pub version: String,
    /// Trang phát hành trên GitHub.
    pub url: String,
    /// Thời điểm phát hành (ISO 8601) nếu có.
    pub published_at: Option<String>,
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
    /// Kiểu chữ (đậm, nghiêng, màu...) theo vị trí UTF-16 trong chữ của tin (Phase 6.7).
    #[serde(default)]
    pub styles: Vec<TextStyle>,
    /// Mức độ: thường / quan trọng / khẩn cấp.
    #[serde(default)]
    pub urgency: Urgency,
    /// Tin tự huỷ sau khi gửi (ms), nếu có.
    #[serde(default)]
    pub ttl_ms: Option<u64>,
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

// ---------------------------------------------------------------- Phase 6.5

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Gender {
    Male,
    Female,
    #[default]
    Unknown,
}

/// Trang cá nhân (người khác hoặc chính mình).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UserProfile {
    pub user: User,
    /// Tên gợi nhớ mình đặt cho người này (`changeFriendAlias`).
    pub alias: Option<String>,
    pub gender: Gender,
    /// Ngày sinh dạng "YYYY-MM-DD" (nếu người đó công khai).
    pub dob: Option<String>,
    /// Giới thiệu bản thân.
    pub bio: Option<String>,
    pub cover_url: Option<String>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub last_online: Option<Timestamp>,
    /// Mình đã chặn người này.
    pub is_blocked: bool,
    /// Mình đã gửi lời mời kết bạn, đang chờ.
    pub request_sent: bool,
    /// Nhóm chung (id) — có thể rỗng nếu không lấy được.
    pub mutual_group_ids: Vec<ThreadId>,
}

/// Một lựa chọn trong bình chọn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PollOption {
    pub id: u64,
    pub text: String,
    pub votes: u32,
    /// Mình đã chọn lựa chọn này.
    pub voted: bool,
    /// Người đã chọn (rỗng nếu bình chọn ẩn danh).
    pub voter_ids: Vec<UserId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PollDetail {
    pub id: u64,
    pub group_id: ThreadId,
    pub question: String,
    pub options: Vec<PollOption>,
    pub creator_id: Option<UserId>,
    /// Cho chọn nhiều phương án.
    pub multi_choice: bool,
    /// Cho thành viên thêm phương án.
    pub allow_add_option: bool,
    pub anonymous: bool,
    /// Đã khoá (hết hạn hoặc người tạo khoá).
    pub closed: bool,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub expires_at: Option<Timestamp>,
    pub total_voters: u32,
}

/// Tham số tạo bình chọn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewPoll {
    pub question: String,
    pub options: Vec<String>,
    pub multi_choice: bool,
    pub allow_add_option: bool,
    pub anonymous: bool,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub expires_at: Option<Timestamp>,
}

/// Mục trên bảng tin nhóm (`getListBoard`): tin ghim, ghi chú, bình chọn.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum BoardItem {
    /// Tin được ghim trong nhóm.
    PinnedMessage {
        message_id: MessageId,
        sender_id: UserId,
        /// Một dòng xem trước nội dung.
        preview: String,
    },
    Note {
        id: String,
        title: String,
        creator_id: Option<UserId>,
        #[serde(default, with = "time::serde::rfc3339::option")]
        created_at: Option<Timestamp>,
    },
    Poll {
        poll_id: u64,
        question: String,
    },
}

/// Thẻ phân loại hội thoại (`getLabels`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Label {
    pub id: i64,
    pub text: String,
    /// Màu dạng "#rrggbb".
    pub color: String,
    pub emoji: Option<String>,
    pub thread_ids: Vec<ThreadId>,
}

// ---------------------------------------------------------------- Phase 6.7

/// Kiểu chữ Zalo (`styles[].st`): b, i, u, s, c_db342e, c_f27806, c_f7b503, c_15a85f, f_13, f_18,
/// lst_1, lst_2, ind_<n>.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StyleKind {
    Bold,
    Italic,
    Underline,
    Strike,
    Red,
    Orange,
    Yellow,
    Green,
    Small,
    Big,
    UnorderedList,
    OrderedList,
    /// Thụt lề `n` mức.
    Indent(u8),
}

/// Một đoạn kiểu chữ: `[start, start + len)` theo đơn vị UTF-16 (như Zalo).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextStyle {
    pub start: u32,
    pub len: u32,
    pub kind: StyleKind,
}

/// Mức độ tin (`urgency`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Urgency {
    #[default]
    Normal,
    Important,
    Urgent,
}

/// Tuỳ chọn gửi tin chữ nâng cao.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SendOptions {
    pub styles: Vec<TextStyle>,
    pub urgency: Urgency,
    /// Tin tự huỷ sau (ms); `None` = không.
    pub ttl_ms: Option<u64>,
}

/// Tắt thông báo trong bao lâu (`setMute`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MuteFor {
    OneHour,
    FourHours,
    /// Tới 8 giờ sáng hôm sau.
    Until8Am,
    Forever,
}

/// Tin nhắn nhanh (`getQuickMessageList`): gõ "/keyword" để chèn `text`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuickMessage {
    pub id: i64,
    pub keyword: String,
    pub text: String,
}

/// Xem trước link (`parseLink`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkPreview {
    pub url: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub thumb_url: Option<String>,
    /// Tên miền / trang hiển thị.
    pub site: Option<String>,
}

/// Lời mời vào nhóm đang chờ (`getGroupInviteBoxList`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GroupInvite {
    pub group_id: ThreadId,
    pub name: String,
    pub avatar_url: Option<String>,
    pub member_count: u32,
    pub inviter: Option<User>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub invited_at: Option<Timestamp>,
}

/// Thông tin nhóm xem trước từ link mời (`getGroupLinkInfo`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupLinkInfo {
    pub group_id: ThreadId,
    pub name: String,
    pub avatar_url: Option<String>,
    pub member_count: u32,
    /// Mình đã ở trong nhóm.
    pub already_member: bool,
    /// Vào nhóm cần trưởng/phó duyệt.
    pub needs_approval: bool,
}

/// Lặp lại nhắc hẹn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReminderRepeat {
    #[default]
    None,
    Daily,
    Weekly,
    Monthly,
}

/// Một nhắc hẹn của hội thoại (`getListReminder`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReminderItem {
    pub id: String,
    pub title: String,
    #[serde(with = "time::serde::rfc3339")]
    pub at: Timestamp,
    pub repeat: ReminderRepeat,
    pub creator_id: Option<UserId>,
}

/// Tham số tạo nhắc hẹn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewReminder {
    pub title: String,
    #[serde(with = "time::serde::rfc3339")]
    pub at: Timestamp,
    pub repeat: ReminderRepeat,
}
