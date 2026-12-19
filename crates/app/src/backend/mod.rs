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
    BoardItem, Conversation, FoundUser, FriendRequest, Gender, Group, GroupInvite, GroupLinkInfo,
    GroupSettings, Label, LinkPreview, Mention, Message, MessageId, MuteFor, NewPoll, NewReminder,
    OutgoingFile, PollDetail, QuickMessage, ReminderItem, SendOptions, Settings, StickerInfo,
    ThreadKind, UpdateInfo, User, UserProfile,
};

#[cfg(feature = "desktop")]
pub mod media;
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

/// Trạng thái API cục bộ cho bot (`nhan-api`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ApiStatus {
    /// Bản này có API không (bản web dữ liệu giả cũng giả lập được).
    pub supported: bool,
    /// Địa chỉ đang nghe, vd `http://127.0.0.1:17890` (`None` = đang tắt).
    pub address: Option<String>,
    /// Lỗi khi bật (vd cổng đã bị chiếm).
    pub error: Option<String>,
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
    /// Hỏi GitHub bản Nhắn mới nhất (không cần đăng nhập). `Ok(None)` = đang dùng bản mới nhất.
    fn check_update(&self) -> BoxFut<'_, BResult<Option<UpdateInfo>>> {
        Box::pin(async { Ok(None) })
    }

    // ---------------------------------------------------------------- API cục bộ cho bot

    fn api_status(&self) -> ApiStatus {
        ApiStatus::default()
    }
    /// Bật/tắt API cục bộ ở `port` (lưu vào cài đặt) rồi trả trạng thái mới.
    fn configure_api(&self, enabled: bool, port: u16) -> BoxFut<'_, BResult<ApiStatus>> {
        let _ = (enabled, port);
        Box::pin(async { Err("bản này không có API cục bộ".into()) })
    }
    /// Token hiện tại (tạo nếu chưa có).
    fn api_token(&self) -> BResult<String> {
        Err("bản này không có API cục bộ".into())
    }
    /// Đổi token (bot cũ mất quyền); khởi động lại API nếu đang bật.
    fn regenerate_api_token(&self) -> BoxFut<'_, BResult<ApiStatus>> {
        Box::pin(async { Err("bản này không có API cục bộ".into()) })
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

    // ---------------------------------------------------------------- Phase 6.5
    // Mặc định: đọc → rỗng / None, ghi → Err("chưa hỗ trợ"). Lỗi trả về là câu tiếng Việt.

    // --- (2) Media trên máy

    /// Nguồn hiển thị cho ảnh/video thumbnail `url` của Zalo: URL cục bộ nếu đã có trong cache,
    /// không thì trả lại `url` và (bản thật) tải về cache ở nền → `AppEvent::MediaCached { url }`.
    fn media_src(&self, url: &str) -> String {
        url.to_owned()
    }
    /// Tải tệp/ảnh `url` về thư mục Tải về (Downloads) với tên `file_name` (tự thêm hậu tố nếu
    /// trùng). Trả đường dẫn tệp đã lưu.
    fn save_media(&self, url: &str, file_name: &str) -> BoxFut<'_, BResult<String>> {
        let _ = (url, file_name);
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    /// Mở thư mục chứa `path` và chọn tệp đó (Explorer / Finder / trình quản lý tệp).
    fn reveal_path(&self, path: &str) -> BResult<()> {
        let _ = path;
        Err("chưa hỗ trợ".into())
    }

    // --- (3) Bình chọn

    /// Chi tiết bình chọn (luôn hỏi máy chủ).
    fn poll(&self, poll_id: u64) -> BoxFut<'_, BResult<PollDetail>> {
        let _ = poll_id;
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    /// Bỏ phiếu: `option_ids` là toàn bộ lựa chọn của mình sau khi bấm (rỗng = rút phiếu).
    fn vote_poll(&self, poll_id: u64, option_ids: Vec<u64>) -> BoxFut<'_, BResult<PollDetail>> {
        let _ = (poll_id, option_ids);
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    /// Tạo bình chọn trong nhóm; trả id bình chọn.
    fn create_poll(&self, group_id: &str, poll: NewPoll) -> BoxFut<'_, BResult<u64>> {
        let _ = (group_id, poll);
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    /// Khoá bình chọn (chỉ người tạo / trưởng-phó nhóm).
    fn lock_poll(&self, poll_id: u64) -> BoxFut<'_, BResult<()>> {
        let _ = poll_id;
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }

    // --- (5) Trang cá nhân

    /// Trang cá nhân của `user_id` (mình hoặc người khác).
    fn user_profile(&self, user_id: &str) -> BoxFut<'_, BResult<UserProfile>> {
        let _ = user_id;
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    /// Huỷ kết bạn.
    fn remove_friend(&self, user_id: &str) -> BoxFut<'_, BResult<()>> {
        let _ = user_id;
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    /// Chặn / bỏ chặn nhắn tin.
    fn set_blocked(&self, user_id: &str, blocked: bool) -> BoxFut<'_, BResult<()>> {
        let _ = (user_id, blocked);
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    /// Đặt / xoá (None hoặc rỗng) tên gợi nhớ. Tên hiển thị khắp app đổi theo.
    fn set_alias(&self, user_id: &str, alias: Option<String>) -> BoxFut<'_, BResult<()>> {
        let _ = (user_id, alias);
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    /// Sửa trang cá nhân của mình (tên, ngày sinh "YYYY-MM-DD", giới tính, giới thiệu).
    fn update_my_profile(
        &self,
        name: String,
        dob: Option<String>,
        gender: Gender,
        bio: Option<String>,
    ) -> BoxFut<'_, BResult<()>> {
        let _ = (name, dob, gender, bio);
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    /// Đổi ảnh đại diện của mình (ảnh JPEG/PNG).
    fn change_my_avatar(&self, image: OutgoingFile) -> BoxFut<'_, BResult<()>> {
        let _ = image;
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }

    // --- (6) Quản trị nhóm (trưởng nhóm = `creator_id`, phó nhóm = `admin_ids`)

    /// Thêm / bỏ phó nhóm (chỉ trưởng nhóm).
    fn set_group_deputy(
        &self,
        group_id: &str,
        user_id: &str,
        deputy: bool,
    ) -> BoxFut<'_, BResult<()>> {
        let _ = (group_id, user_id, deputy);
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    /// Chuyển quyền trưởng nhóm (mình thành thành viên thường).
    fn transfer_group_owner(&self, group_id: &str, user_id: &str) -> BoxFut<'_, BResult<()>> {
        let _ = (group_id, user_id);
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    /// Cập nhật cài đặt quyền của nhóm (trưởng/phó).
    fn update_group_settings(
        &self,
        group_id: &str,
        settings: GroupSettings,
    ) -> BoxFut<'_, BResult<()>> {
        let _ = (group_id, settings);
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    /// Đổi ảnh nhóm.
    fn change_group_avatar(&self, group_id: &str, image: OutgoingFile) -> BoxFut<'_, BResult<()>> {
        let _ = (group_id, image);
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    /// Người đang chờ duyệt vào nhóm.
    fn pending_members(&self, group_id: &str) -> BoxFut<'_, BResult<Vec<User>>> {
        let _ = group_id;
        Box::pin(async { Ok(Vec::new()) })
    }
    /// Duyệt (`approve = true`) hoặc từ chối người chờ vào nhóm.
    fn review_pending_members(
        &self,
        group_id: &str,
        user_ids: Vec<String>,
        approve: bool,
    ) -> BoxFut<'_, BResult<()>> {
        let _ = (group_id, user_ids, approve);
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    /// Link mời vào nhóm (`None` = đang tắt).
    fn group_link(&self, group_id: &str) -> BoxFut<'_, BResult<Option<String>>> {
        let _ = group_id;
        Box::pin(async { Ok(None) })
    }
    /// Bật (tạo link mới) / tắt link mời; trả link khi bật.
    fn set_group_link(&self, group_id: &str, enabled: bool) -> BoxFut<'_, BResult<Option<String>>> {
        let _ = (group_id, enabled);
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    /// Giải tán nhóm (chỉ trưởng nhóm) — hội thoại biến khỏi danh sách như rời nhóm.
    fn disperse_group(&self, group_id: &str) -> BoxFut<'_, BResult<()>> {
        let _ = group_id;
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }

    // --- (7) Bảng tin nhóm & phân loại

    /// Bảng tin nhóm: tin ghim, ghi chú, bình chọn (mới nhất trước).
    fn group_board(&self, group_id: &str) -> BoxFut<'_, BResult<Vec<BoardItem>>> {
        let _ = group_id;
        Box::pin(async { Ok(Vec::new()) })
    }
    /// Tạo ghi chú nhóm (`pin` = ghim lên đầu hội thoại).
    fn create_note(&self, group_id: &str, title: &str, pin: bool) -> BoxFut<'_, BResult<()>> {
        let _ = (group_id, title, pin);
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    /// Thẻ phân loại (đọc từ cache; đồng bộ lúc `sync`).
    fn labels(&self) -> Vec<Label> {
        Vec::new()
    }
    /// Gắn hội thoại vào thẻ `label_id` (`None` = bỏ khỏi mọi thẻ). Một hội thoại ≤ 1 thẻ.
    fn set_conversation_label(
        &self,
        thread_id: &str,
        label_id: Option<i64>,
    ) -> BoxFut<'_, BResult<()>> {
        let _ = (thread_id, label_id);
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }

    // ---------------------------------------------------------------- Phase 6.6: media nâng cao

    /// Gửi ảnh kèm chú thích: ≥ 2 ảnh → một album (Zalo `groupLayoutId`); chú thích (+ @nhắc tên,
    /// vị trí UTF-16 trong `caption`) gắn vào ảnh theo cách Zalo hiển thị. `images` chỉ gồm ảnh.
    /// Hiện ngay bản "đang gửi" như `send_files`; trả các tin đã gửi.
    fn send_media(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        images: Vec<OutgoingFile>,
        caption: Option<String>,
        mentions: Vec<Mention>,
    ) -> BoxFut<'_, BResult<Vec<Message>>> {
        let _ = (thread_id, kind, images, caption, mentions);
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    /// Gửi video dạng tin video (xem được ngay trên điện thoại). `thumb` là ảnh JPEG khung hình đầu
    /// (UI tự chụp), `duration_ms`/`width`/`height` lấy từ thẻ `<video>`.
    #[allow(clippy::too_many_arguments)]
    fn send_video(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        video: OutgoingFile,
        thumb: OutgoingFile,
        duration_ms: u64,
        width: u32,
        height: u32,
        caption: Option<String>,
    ) -> BoxFut<'_, BResult<Message>> {
        let _ = (
            thread_id,
            kind,
            video,
            thumb,
            duration_ms,
            width,
            height,
            caption,
        );
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    /// Gửi tin nhắn thoại đã ghi âm (`audio.mime` cho biết định dạng, ưu tiên "audio/mp4" AAC).
    fn send_voice(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        audio: OutgoingFile,
        duration_ms: u64,
    ) -> BoxFut<'_, BResult<Message>> {
        let _ = (thread_id, kind, audio, duration_ms);
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    /// Thêm phương án vào bình chọn (nếu bình chọn cho phép / mình là người tạo).
    fn add_poll_options(
        &self,
        poll_id: u64,
        options: Vec<String>,
    ) -> BoxFut<'_, BResult<PollDetail>> {
        let _ = (poll_id, options);
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }

    // ---------------------------------------------------------------- Phase 6.7: tiện ích hội thoại

    /// Gửi tin chữ kèm kiểu chữ / mức độ / tự huỷ (`opts`); còn lại như `send_message`.
    fn send_message_with(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        text: &str,
        quote: Option<Message>,
        mentions: Vec<Mention>,
        opts: SendOptions,
    ) -> BoxFut<'_, BResult<Message>> {
        let _ = opts;
        self.send_message(thread_id, kind, text, quote, mentions)
    }
    /// Xoá toàn bộ hội thoại ở phía mình (`deleteChat`) — biến khỏi danh sách.
    fn delete_conversation(&self, thread_id: &str, kind: ThreadKind) -> BoxFut<'_, BResult<()>> {
        let _ = (thread_id, kind);
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    /// Đánh dấu / bỏ đánh dấu chưa đọc.
    fn set_marked_unread(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        marked: bool,
    ) -> BoxFut<'_, BResult<()>> {
        let _ = (thread_id, kind, marked);
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    /// Lưu trữ / bỏ lưu trữ hội thoại.
    fn set_archived(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        archived: bool,
    ) -> BoxFut<'_, BResult<()>> {
        let _ = (thread_id, kind, archived);
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    /// Ẩn / bỏ ẩn hội thoại (cần đã đặt mã PIN).
    fn set_hidden(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        hidden: bool,
    ) -> BoxFut<'_, BResult<()>> {
        let _ = (thread_id, kind, hidden);
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    /// Đã đặt mã PIN cho trò chuyện ẩn chưa.
    fn hidden_pin_set(&self) -> bool {
        false
    }
    /// Đặt / đổi mã PIN 4 số cho trò chuyện ẩn.
    fn set_hidden_pin(&self, pin: &str) -> BoxFut<'_, BResult<()>> {
        let _ = pin;
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    /// Xoá mã PIN (mọi hội thoại ẩn hiện lại).
    fn reset_hidden_pin(&self) -> BoxFut<'_, BResult<()>> {
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    /// Kiểm tra mã PIN (đúng → UI hiện các hội thoại ẩn tới khi khoá lại).
    fn verify_hidden_pin(&self, pin: &str) -> bool {
        let _ = pin;
        false
    }
    /// Tin tự xoá: `ttl_ms` = 1 / 7 / 14 ngày; `None` = tắt.
    fn set_auto_delete(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        ttl_ms: Option<u64>,
    ) -> BoxFut<'_, BResult<()>> {
        let _ = (thread_id, kind, ttl_ms);
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    /// Tắt thông báo trong một khoảng (bật lại bằng `set_muted(.., false)`).
    fn mute_for(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        duration: MuteFor,
    ) -> BoxFut<'_, BResult<()>> {
        let _ = (thread_id, kind, duration);
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }

    /// Tin nhắn nhanh (cache; đồng bộ lúc `sync`).
    fn quick_messages(&self) -> Vec<QuickMessage> {
        Vec::new()
    }
    /// Thêm (`id = None`) hoặc sửa tin nhắn nhanh.
    fn save_quick_message(
        &self,
        id: Option<i64>,
        keyword: &str,
        text: &str,
    ) -> BoxFut<'_, BResult<()>> {
        let _ = (id, keyword, text);
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    fn remove_quick_message(&self, id: i64) -> BoxFut<'_, BResult<()>> {
        let _ = id;
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }

    /// Xem trước link (khi soạn tin có URL). `None` = không có thông tin.
    fn link_preview(&self, url: &str) -> BoxFut<'_, BResult<Option<LinkPreview>>> {
        let _ = url;
        Box::pin(async { Ok(None) })
    }
    /// Gửi link dạng thẻ xem trước (`sendLink`), kèm lời nhắn tuỳ chọn.
    fn send_link(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        url: &str,
        text: Option<String>,
    ) -> BoxFut<'_, BResult<Message>> {
        let _ = (thread_id, kind, url, text);
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }

    /// Lời mời vào nhóm đang chờ mình trả lời.
    fn group_invites(&self) -> BoxFut<'_, BResult<Vec<GroupInvite>>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    /// Đồng ý (`accept`) / từ chối lời mời vào nhóm.
    fn respond_group_invite(&self, group_id: &str, accept: bool) -> BoxFut<'_, BResult<()>> {
        let _ = (group_id, accept);
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    /// Xem trước nhóm từ link mời (zalo.me/g/...).
    fn group_link_info(&self, link: &str) -> BoxFut<'_, BResult<GroupLinkInfo>> {
        let _ = link;
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    /// Vào nhóm bằng link; `Ok(true)` = đã vào, `Ok(false)` = đã gửi yêu cầu chờ duyệt.
    fn join_group_link(&self, link: &str) -> BoxFut<'_, BResult<bool>> {
        let _ = link;
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    /// Từ chối lời mời kết bạn.
    fn reject_friend_request(&self, user_id: &str) -> BoxFut<'_, BResult<()>> {
        let _ = user_id;
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    /// Lời mời kết bạn mình đã gửi, đang chờ (mới nhất trước).
    fn sent_friend_requests(&self) -> BoxFut<'_, BResult<Vec<User>>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    /// Thu hồi lời mời kết bạn mình đã gửi.
    fn undo_friend_request(&self, user_id: &str) -> BoxFut<'_, BResult<()>> {
        let _ = user_id;
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }

    /// Nhắc hẹn của hội thoại (sắp tới trước).
    fn reminders(
        &self,
        thread_id: &str,
        kind: ThreadKind,
    ) -> BoxFut<'_, BResult<Vec<ReminderItem>>> {
        let _ = (thread_id, kind);
        Box::pin(async { Ok(Vec::new()) })
    }
    fn create_reminder(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        reminder: NewReminder,
    ) -> BoxFut<'_, BResult<()>> {
        let _ = (thread_id, kind, reminder);
        Box::pin(async { Err("chưa hỗ trợ".into()) })
    }
    fn remove_reminder(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        reminder_id: &str,
    ) -> BoxFut<'_, BResult<()>> {
        let _ = (thread_id, kind, reminder_id);
        Box::pin(async { Err("chưa hỗ trợ".into()) })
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
