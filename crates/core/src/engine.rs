//! `Core`: điều phối phiên đăng nhập, đồng bộ, realtime và gửi tin cho giao diện.
//!
//! - Store (SQLite) là nguồn sự thật; giao diện đọc qua các hàm `conversations()`,
//!   `messages()`, `search()`... và nghe [`AppEvent`] để biết khi nào đọc lại.
//! - Không giữ khoá Store qua `.await`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};

use serde_json::{Value, json};
use shared::model::{
    Content, Conversation, FoundUser, FriendRequest, Group, Mention, Message, OutgoingFile,
    Reaction, SendOptions, SendStatus, Settings, StickerInfo, TextStyle, ThreadId, ThreadKind,
    User, UserId,
};
use time::OffsetDateTime;
use tokio::sync::{broadcast, mpsc};
use zproto::api::{
    AttachmentKind, FILE_DONE_TIMEOUT, FileDoneWaiters, ForwardPayload, ImageFormat,
    MessageContent, MessageRef, Uploaded, UploadedImage, image_info,
};
use zproto::types::RawMessage;
use zproto::types::event::FriendEventKind;
use zproto::types::group::CreateGroupOptions;
use zproto::types::misc::{MuteAction, MuteDuration};
use zproto::{Event, ListenOptions, Listener, QrEvent, ThreadType, Zalo};

use crate::bus::{AppEvent, ConnectionState, EventBus, local_message_id};
use crate::mapping::{self, Change};
use crate::media::MediaCache;
use crate::paths::AppPaths;
use crate::ratelimit::RateLimiter;
use crate::session::{KEYRING_SERVICE, SessionStore};
use crate::store::{MessageCursor, Store, ThreadMeta};
use crate::{Error, Result};

/// Tên hiển thị của hội thoại gửi cho chính mình (`send2me_id`).
pub const CLOUD_TITLE: &str = "Cloud của tôi";

/// Số tin tối đa mỗi lần báo đã xem.
const SEEN_BATCH: usize = 20;

/// Số hội thoại tối đa mỗi lần chuyển tiếp (không phải công cụ gửi hàng loạt).
pub const MAX_FORWARD_TARGETS: usize = 5;

/// Số nhóm mỗi lần gọi `getGroupInfo`.
const GROUP_INFO_CHUNK: usize = 50;
/// kv: id các nhóm vắng khỏi `getAllGroups` ở lần đồng bộ trước (chờ xác nhận để xoá).
const MISSING_GROUPS_KEY: &str = "groups_missing_since_last_sync";

/// Số tệp tối đa mỗi lần gửi (thấp hơn `max_file` của Zalo nếu Zalo cho nhiều hơn).
pub const MAX_FILES_PER_SEND: usize = 10;

/// Số sticker tối đa mỗi lần tìm (mỗi sticker tốn một request `getStickersDetail`).
pub const STICKER_SEARCH_LIMIT: usize = 30;

/// Từ khoá dùng khi tìm sticker với từ khoá rỗng (bộ gợi ý mặc định).
pub const DEFAULT_STICKER_KEYWORDS: &[&str] = &["haha", "yêu", "chào"];

/// Số kết quả tìm sticker giữ trong bộ nhớ (theo từ khoá).
const STICKER_CACHE_CAP: usize = 32;

/// Mã lỗi `findUser`: không có tài khoản / người đó ẩn khỏi tìm kiếm theo SĐT.
const FIND_USER_NOT_FOUND: i64 = 216;
/// Mã lỗi `sendFriendRequest`: đã là bạn.
const FR_ALREADY_FRIEND: i64 = 225;
/// Mã lỗi `sendFriendRequest`: người kia đã mời mình → Zalo coi lời mời là đồng ý.
const FR_TREATED_AS_ACCEPT: i64 = 222;

/// Khoá giới hạn tốc độ chung cho lời mời kết bạn (không phải công cụ kết bạn hàng loạt).
const FRIEND_REQUEST_LIMIT_KEY: &str = "friend-request";
/// Khoá giới hạn tốc độ chung cho thao tác quản lý nhóm (cả bình chọn, ghi chú).
const GROUP_ACTION_LIMIT_KEY: &str = "group-action";
/// Khoá giới hạn tốc độ chung cho thao tác hồ sơ / quan hệ (tên gợi nhớ, chặn, huỷ kết bạn,
/// sửa hồ sơ, ảnh đại diện, thẻ phân loại).
const PROFILE_ACTION_LIMIT_KEY: &str = "profile-action";

// Phase 6.5: các nhóm hàm của `Core` tách theo file (cùng quyền truy cập nội bộ của module này).
mod board;
mod group_admin;
mod local_media;
// Phase 6.6: album, video, tin thoại.
mod media_send;
// Phase 6.7: cờ hội thoại, tin nhắn nhanh, link, lời mời nhóm, nhắc hẹn.
mod conv_tools;
mod profile;

/// Lõi ứng dụng; nhân bản rẻ (Arc).
#[derive(Clone)]
pub struct Core {
    inner: Arc<Inner>,
}

struct Inner {
    store: Mutex<Store>,
    sessions: SessionStore,
    bus: EventBus,
    limiter: RateLimiter,
    zalo: RwLock<Option<Arc<Zalo>>>,
    own_uid: RwLock<Option<String>>,
    listener: Mutex<Option<Listener>>,
    open_thread: Mutex<Option<ThreadId>>,
    /// Luồng gửi tệp chờ `file_done` từ listener.
    uploads: FileDoneWaiters,
    /// Realtime đang kết nối (cần cho gửi tệp: URL tới qua `file_done`).
    online: AtomicBool,
    /// `clientId` (ms) cấp gần nhất, để các tin gửi liền nhau không trùng.
    last_client_ms: Mutex<i64>,
    /// Kết quả tìm sticker theo từ khoá (chữ thường).
    sticker_cache: Mutex<HashMap<String, Vec<StickerInfo>>>,
    /// Thư mục dữ liệu (cho dung lượng / xoá cache media). `None` khi ghép bằng
    /// [`Core::with_parts`] (test) — khi đó chỉ tính được dung lượng file CSDL.
    paths: Option<AppPaths>,
    /// Cache ảnh theo URL (`None` khi không biết thư mục dữ liệu).
    media: Option<MediaCache>,
    /// Bình chọn → nhóm (biết được từ tin, bảng tin, lúc tạo).
    poll_groups: Mutex<HashMap<u64, ThreadId>>,
    /// Hash MD5 của mã PIN trò chuyện ẩn (từ `getHiddenConversations` / lúc đặt). Chỉ trong bộ
    /// nhớ, không ghi đĩa, không log.
    hidden_pin: Mutex<Option<String>>,
    /// Kết quả `parseLink` gần đây (theo URL).
    link_cache: Mutex<HashMap<String, conv_tools::CachedLink>>,
}

fn now() -> OffsetDateTime {
    OffsetDateTime::now_utc()
}

fn now_ms() -> i64 {
    (now().unix_timestamp_nanos() / 1_000_000) as i64
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Core {
    /// Mở dữ liệu ở thư mục mặc định của hệ điều hành.
    pub fn open_default() -> Result<Self> {
        Self::open(AppPaths::new()?)
    }

    /// Mở dữ liệu ở `paths` (tạo thư mục nếu cần), phiên lưu với keyring service mặc định.
    pub fn open(paths: AppPaths) -> Result<Self> {
        paths.ensure()?;
        let store = Store::open(&paths.db_path)?;
        let sessions = SessionStore::new(&paths, KEYRING_SERVICE);
        Ok(Self::with_parts_at(
            paths,
            store,
            sessions,
            RateLimiter::default(),
        ))
    }

    /// Ghép từ các phần có sẵn (dùng cho test: Store trong RAM, keyring service riêng).
    /// Không biết thư mục dữ liệu → `cache_size` chỉ tính CSDL, `clear_cache` không làm gì.
    pub fn with_parts(store: Store, sessions: SessionStore, limiter: RateLimiter) -> Self {
        Self::build(store, sessions, limiter, None)
    }

    /// Như [`Self::with_parts`] nhưng biết thư mục dữ liệu `paths` (cache media).
    pub fn with_parts_at(
        paths: AppPaths,
        store: Store,
        sessions: SessionStore,
        limiter: RateLimiter,
    ) -> Self {
        Self::build(store, sessions, limiter, Some(paths))
    }

    fn build(
        store: Store,
        sessions: SessionStore,
        limiter: RateLimiter,
        paths: Option<AppPaths>,
    ) -> Self {
        Self {
            inner: Arc::new(Inner {
                store: Mutex::new(store),
                sessions,
                bus: EventBus::default(),
                limiter,
                zalo: RwLock::new(None),
                own_uid: RwLock::new(None),
                listener: Mutex::new(None),
                open_thread: Mutex::new(None),
                uploads: FileDoneWaiters::new(),
                online: AtomicBool::new(false),
                last_client_ms: Mutex::new(0),
                sticker_cache: Mutex::new(HashMap::new()),
                media: paths
                    .as_ref()
                    .map(|p| MediaCache::new(p.media_cache_dir.clone())),
                paths,
                poll_groups: Mutex::new(HashMap::new()),
                hidden_pin: Mutex::new(None),
                link_cache: Mutex::new(HashMap::new()),
            }),
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<AppEvent> {
        self.inner.bus.subscribe()
    }

    /// Truy cập Store (đồng bộ, khoá ngắn). Không giữ guard qua `.await`.
    pub fn with_store<R>(&self, f: impl FnOnce(&Store) -> Result<R>) -> Result<R> {
        f(&lock(&self.inner.store))
    }

    pub fn own_id(&self) -> Option<String> {
        self.inner
            .own_uid
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Chỉ dùng cho test: đặt uid để áp event giả mà không cần đăng nhập.
    #[doc(hidden)]
    pub fn set_own_id_for_test(&self, uid: &str) {
        *self
            .inner
            .own_uid
            .write()
            .unwrap_or_else(|e| e.into_inner()) = Some(uid.to_owned());
    }

    pub fn is_logged_in(&self) -> bool {
        self.zalo().is_ok()
    }

    fn zalo(&self) -> Result<Arc<Zalo>> {
        self.inner
            .zalo
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .ok_or(Error::NotLoggedIn)
    }

    fn emit(&self, ev: AppEvent) {
        self.inner.bus.emit(ev);
    }

    /// `clientId` (ms) mới, tăng dần (không trùng khi gửi liền nhau).
    fn next_client_ms(&self) -> i64 {
        let mut last = lock(&self.inner.last_client_ms);
        *last = now_ms().max(*last + 1);
        *last
    }

    // ============================================================ phiên

    /// Có phiên đã lưu thì đăng nhập lại bằng cookie và bắt đầu đồng bộ. `Ok(false)` nếu chưa
    /// có phiên (cần quét QR). Lỗi đăng nhập (cookie hết hạn) → trả lỗi, phiên lưu giữ nguyên
    /// để người dùng quyết định (gọi `logout` để xoá).
    pub async fn restore(&self) -> Result<bool> {
        let Some(creds) = self.inner.sessions.load()? else {
            return Ok(false);
        };
        let zalo = zproto::login_cookie(&creds).await?;
        self.inner.sessions.save(&zalo.credentials()?)?;
        self.start(zalo).await?;
        Ok(true)
    }

    /// Đăng nhập QR (một lượt; `Err(Zalo(QrExpired))` → gọi lại để lấy mã mới), lưu phiên,
    /// rồi bắt đầu đồng bộ.
    pub async fn login_qr(&self, on_event: impl FnMut(QrEvent)) -> Result<()> {
        let creds = zproto::login_qr(None, on_event).await?;
        let zalo = zproto::login_cookie(&creds).await?;
        self.inner.sessions.save(&zalo.credentials()?)?;
        self.start(zalo).await
    }

    /// Đăng xuất: dừng realtime, huỷ phiên phía Zalo (cố gắng), xoá phiên lưu.
    /// `wipe_data`: xoá luôn cache tin nhắn/danh bạ trên máy.
    pub async fn logout(&self, wipe_data: bool) -> Result<()> {
        self.stop_listener();
        let zalo = self
            .inner
            .zalo
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        *self
            .inner
            .own_uid
            .write()
            .unwrap_or_else(|e| e.into_inner()) = None;
        if let Some(z) = zalo
            && let Ok(z) = Arc::try_unwrap(z)
        {
            let _ = z.logout().await;
        }
        *lock(&self.inner.hidden_pin) = None;
        lock(&self.inner.link_cache).clear();
        self.inner.sessions.clear()?;
        if wipe_data {
            lock(&self.inner.store).wipe()?;
        }
        self.emit(AppEvent::LoggedOut);
        Ok(())
    }

    async fn start(&self, zalo: Zalo) -> Result<()> {
        self.stop_listener();
        let uid = zalo.own_id().to_owned();
        let zalo = Arc::new(zalo);
        *self.inner.zalo.write().unwrap_or_else(|e| e.into_inner()) = Some(zalo.clone());
        *self
            .inner
            .own_uid
            .write()
            .unwrap_or_else(|e| e.into_inner()) = Some(uid);

        // "Cloud của tôi" (gửi tin cho chính mình): đặt tên thay vì hiện ID số.
        if let Some(cloud) = zalo.session.send2me_id.clone() {
            self.with_store(|s| {
                let mut meta = s
                    .thread_meta(&cloud)?
                    .unwrap_or_else(|| ThreadMeta::new(&cloud, ThreadKind::User));
                if meta.title.is_empty() {
                    meta.title = CLOUD_TITLE.to_owned();
                    s.upsert_thread_meta(&meta)?;
                }
                Ok(())
            })?;
        }

        // Realtime trước để không lỡ tin trong lúc đồng bộ.
        self.emit(AppEvent::Connection(ConnectionState::Connecting));
        let (listener, rx) = zalo.listen(ListenOptions::default())?;
        *lock(&self.inner.listener) = Some(listener);
        tokio::spawn(self.clone().event_loop(rx));

        let me = self.clone();
        tokio::spawn(async move {
            if let Err(e) = me.sync_all().await {
                tracing::warn!("đồng bộ ban đầu lỗi: {e}");
            }
        });
        Ok(())
    }

    fn stop_listener(&self) {
        self.inner.online.store(false, Ordering::Relaxed);
        if let Some(l) = lock(&self.inner.listener).take() {
            l.stop();
        }
    }

    // ============================================================ đồng bộ

    /// Tải hồ sơ mình, bạn bè, nhóm, hội thoại ghim vào Store.
    pub async fn sync_all(&self) -> Result<()> {
        let zalo = self.zalo()?;
        self.emit(AppEvent::SyncStarted);

        let me = zalo.fetch_account_info().await?;
        let me = mapping::user_from_profile(&me, false);
        let friends: Vec<User> = zalo
            .get_all_friends()
            .await?
            .iter()
            .map(|u| mapping::user_from_zalo_user(u, true))
            .collect();
        self.with_store(|s| {
            // Thay cả danh sách: ai đã huỷ kết bạn lúc app tắt sẽ mất cờ bạn bè.
            s.replace_friends(&friends)?;
            s.upsert_users(std::slice::from_ref(&me))
        })?;
        self.emit(AppEvent::ContactsChanged);

        if let Err(e) = self.refresh_friend_requests().await {
            tracing::warn!("không lấy được lời mời kết bạn: {e}");
        }

        let group_ids = zalo.get_all_groups().await?.group_ids();
        if let Err(e) = self.prune_left_groups(&group_ids) {
            tracing::warn!("không dọn được nhóm đã rời: {e}");
        }
        for chunk in group_ids.chunks(GROUP_INFO_CHUNK) {
            let info = zalo.get_group_info(chunk).await?;
            let groups: Vec<Group> = info
                .grid_info_map
                .values()
                .map(mapping::group_from_info)
                .collect();
            self.with_store(|s| {
                s.upsert_groups(&groups)?;
                for g in &groups {
                    ensure_thread(s, &g.id, ThreadKind::Group)?;
                }
                Ok(())
            })?;
        }

        self.sync_aliases(&zalo).await;
        if let Err(e) = self.refresh_labels().await {
            tracing::warn!("không lấy được thẻ phân loại: {e}");
        }

        match zalo.get_pin_conversations().await {
            Ok(pins) => self.with_store(|s| {
                for (t, id) in pins.threads() {
                    ensure_thread(s, &id, mapping::thread_kind(t))?;
                    s.set_pinned(&id, true)?;
                }
                Ok(())
            })?,
            Err(e) => tracing::warn!("không lấy được hội thoại ghim: {e}"),
        }

        // Phase 6.7: cờ hội thoại, tắt thông báo, tin nhắn nhanh (lỗi từng phần chỉ ghi log).
        self.sync_conversation_flags(&zalo).await;

        self.emit(AppEvent::ContactsChanged);
        self.emit(AppEvent::ConversationsChanged);
        self.emit(AppEvent::SyncFinished);
        Ok(())
    }

    async fn event_loop(self, mut rx: mpsc::Receiver<Event>) {
        let mut first_connect = true;
        while let Some(ev) = rx.recv().await {
            if matches!(ev, Event::Connected) && first_connect {
                first_connect = false;
                // Xin tin gần đây (cmd 510/511) để lấp khoảng thời gian app tắt.
                if let Some(l) = lock(&self.inner.listener).as_ref() {
                    let _ = l.request_old_messages(ThreadType::User, None);
                    let _ = l.request_old_messages(ThreadType::Group, None);
                }
            }
            self.handle_event(&ev).await;
        }
    }

    /// Áp một event realtime vào Store và phát lên EventBus. Công khai để test bằng event giả.
    pub async fn handle_event(&self, ev: &Event) {
        match ev {
            Event::Connected => {
                self.inner.online.store(true, Ordering::Relaxed);
                self.emit(AppEvent::Connection(ConnectionState::Online))
            }
            Event::Disconnected { retry_in, .. } => {
                self.inner.online.store(false, Ordering::Relaxed);
                self.emit(AppEvent::Connection(ConnectionState::Offline {
                    retry_in: *retry_in,
                }))
            }
            Event::DuplicateConnection => {
                self.inner.online.store(false, Ordering::Relaxed);
                self.emit(AppEvent::Connection(ConnectionState::Kicked))
            }
            Event::FileDone { file_id, file_url } => {
                self.inner.uploads.notify(file_id, file_url);
            }
            _ => {
                let Some(uid) = self.own_id() else { return };
                let history = matches!(ev, Event::OldMessages { .. });
                for change in mapping::changes_from_event(ev, &uid) {
                    if let Err(e) = self.apply(change, history).await {
                        tracing::warn!("áp event lỗi: {e}");
                    }
                }
            }
        }
    }

    async fn apply(&self, change: Change, history: bool) -> Result<()> {
        match change {
            Change::Upsert(msg) => self.apply_message(*msg, history)?,
            Change::Recall {
                thread_id,
                message_id,
                ..
            } => {
                if self.with_store(|s| s.mark_recalled(&message_id))? {
                    self.emit(AppEvent::MessageRecalled {
                        thread_id,
                        message_id,
                    });
                    self.emit(AppEvent::ConversationsChanged);
                }
            }
            Change::Reaction {
                thread_id,
                message_id,
                user_id,
                emoji,
                ..
            } => {
                let changed = self.with_store(|s| {
                    let Some(m) = s.message(&message_id)? else {
                        return Ok(false);
                    };
                    let reactions = apply_reaction(&m.reactions, &user_id, emoji.as_deref());
                    s.set_reactions(&message_id, &reactions)
                })?;
                if changed {
                    self.emit(AppEvent::ReactionsChanged {
                        thread_id,
                        message_id,
                    });
                }
            }
            Change::Typing {
                thread_id, user_id, ..
            } => self.emit(AppEvent::Typing { thread_id, user_id }),
            Change::Seen {
                thread_id,
                message_id,
                user_ids,
                by_self,
                ..
            } => {
                if by_self {
                    // Đã xem trên thiết bị khác.
                    self.with_store(|s| s.mark_read(&thread_id))?;
                    self.emit(AppEvent::ConversationsChanged);
                }
                self.emit(AppEvent::Seen {
                    thread_id,
                    message_id,
                    user_ids,
                });
            }
            Change::Delivered { .. } => {}
            Change::GroupUpdated { group_id, .. } => {
                if let Ok(zalo) = self.zalo()
                    && let Err(e) = self.refresh_group(&zalo, &group_id).await
                {
                    tracing::warn!("tải lại thông tin nhóm lỗi: {e}");
                }
                self.emit(AppEvent::ContactsChanged);
                self.emit(AppEvent::ConversationsChanged);
                self.emit(AppEvent::GroupChanged { group_id });
            }
            Change::PollUpdated { group_id, poll_id } => {
                self.remember_poll_group(poll_id, &group_id);
                self.emit(AppEvent::PollChanged { poll_id });
            }
            Change::GroupLeft { group_id } => self.forget_group(&group_id)?,
            Change::FriendRequestReceived { user_id, message } => {
                self.ensure_profile(&user_id).await;
                self.with_store(|s| s.upsert_friend_request(&user_id, &message, now()))?;
                self.emit(AppEvent::ContactsChanged);
            }
            Change::FriendUpdated { user_id, kind, .. } => match kind {
                FriendEventKind::Add => self.became_friends(&user_id).await?,
                FriendEventKind::Remove => {
                    self.with_store(|s| {
                        s.remove_friend_request(&user_id)?;
                        s.set_friend(&user_id, false)
                    })?;
                    self.emit(AppEvent::ContactsChanged);
                }
                // Người kia rút lời mời / một bên từ chối → bỏ lời mời đang chờ (nếu có).
                FriendEventKind::UndoRequest | FriendEventKind::RejectRequest => {
                    if self.with_store(|s| s.remove_friend_request(&user_id))? {
                        self.emit(AppEvent::ContactsChanged);
                    }
                }
                // Lời mời do chính mình gửi (thiết bị khác), đã xem lời mời, ghim: không đổi danh bạ.
                FriendEventKind::Request
                | FriendEventKind::SeenFriendRequest
                | FriendEventKind::PinCreate
                | FriendEventKind::PinUnpin => {}
                FriendEventKind::Block
                | FriendEventKind::Unblock
                | FriendEventKind::BlockCall
                | FriendEventKind::UnblockCall
                | FriendEventKind::Unknown => {
                    self.refresh_friends().await;
                    self.emit(AppEvent::ContactsChanged);
                }
            },
        }
        Ok(())
    }

    /// Tải lại danh sách bạn bè (bỏ qua lỗi / khi chưa đăng nhập).
    async fn refresh_friends(&self) {
        let Ok(zalo) = self.zalo() else { return };
        match zalo.get_all_friends().await {
            Ok(friends) => {
                let users: Vec<User> = friends
                    .iter()
                    .map(|u| mapping::user_from_zalo_user(u, true))
                    .collect();
                if let Err(e) = self.with_store(|s| s.replace_friends(&users)) {
                    tracing::warn!("lưu danh sách bạn bè lỗi: {e}");
                }
            }
            Err(e) => tracing::warn!("tải lại bạn bè lỗi: {e}"),
        }
    }

    /// Có hồ sơ của `user_id` trong Store chưa; chưa thì tải bằng `getUserInfo` (nếu đã đăng
    /// nhập; lỗi chỉ ghi log — giao diện hiện id thay cho tên).
    async fn ensure_profile(&self, user_id: &str) {
        if self
            .with_store(|s| s.user(user_id))
            .ok()
            .flatten()
            .is_some()
        {
            return;
        }
        let Ok(zalo) = self.zalo() else { return };
        match zalo.get_user_info(&[user_id]).await {
            Ok(info) => {
                if let Some(u) = info.profile(user_id) {
                    let user = mapping::user_from_zalo_user(u, mapping::is_friend_flag(u));
                    if let Err(e) = self.with_store(|s| s.upsert_users_keep_relation(&[user])) {
                        tracing::warn!("lưu hồ sơ lỗi: {e}");
                    }
                }
            }
            Err(e) => tracing::warn!("tải hồ sơ lỗi: {e}"),
        }
    }

    /// Đã thành bạn với `user_id` (đồng ý lời mời / người kia đồng ý): bỏ lời mời, đặt cờ bạn,
    /// tải lại danh sách bạn bè nếu được.
    async fn became_friends(&self, user_id: &str) -> Result<()> {
        self.ensure_profile(user_id).await;
        self.with_store(|s| {
            s.remove_friend_request(user_id)?;
            s.set_friend(user_id, true)
        })?;
        self.refresh_friends().await;
        self.emit(AppEvent::ContactsChanged);
        self.emit(AppEvent::ConversationsChanged);
        Ok(())
    }

    /// Dọn nhóm đã rời / bị mời ra **lúc app tắt**: nhóm có trên máy nhưng không còn trong
    /// `getAllGroups`. Để tránh xoá nhầm khi API trả thiếu, chỉ xoá khi danh sách máy chủ không rỗng
    /// và nhóm vắng mặt ở **hai lần đồng bộ liên tiếp** (lần đầu chỉ ghi nhận vào kv).
    pub fn prune_left_groups(&self, server_ids: &[String]) -> Result<()> {
        if server_ids.is_empty() {
            return Ok(());
        }
        let server: std::collections::HashSet<&str> =
            server_ids.iter().map(String::as_str).collect();
        let missing: Vec<String> = self
            .with_store(|s| s.groups())?
            .into_iter()
            .map(|g| g.id)
            .filter(|id| !server.contains(id.as_str()))
            .collect();
        let previous: Vec<String> = self
            .with_store(|s| s.kv_get(MISSING_GROUPS_KEY))?
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or_default();
        let (confirmed, pending): (Vec<String>, Vec<String>) =
            missing.into_iter().partition(|id| previous.contains(id));
        for id in &confirmed {
            tracing::info!("nhóm không còn trên máy chủ ở 2 lần đồng bộ → xoá khỏi máy");
            self.forget_group(id)?;
        }
        let pending = serde_json::to_string(&pending).unwrap_or_else(|_| "[]".into());
        self.with_store(|s| s.kv_set(MISSING_GROUPS_KEY, &pending))?;
        Ok(())
    }

    /// Bỏ nhóm khỏi máy (đã rời / bị mời ra): xoá hội thoại, tin nhắn và thông tin nhóm.
    fn forget_group(&self, group_id: &str) -> Result<()> {
        self.with_store(|s| s.delete_thread(group_id))?;
        if lock(&self.inner.open_thread).as_deref() == Some(group_id) {
            *lock(&self.inner.open_thread) = None;
        }
        self.emit(AppEvent::ContactsChanged);
        self.emit(AppEvent::ConversationsChanged);
        Ok(())
    }

    /// `getGroupInfo` một nhóm → Store. Trả nhóm nếu Zalo có trả về.
    async fn refresh_group(&self, zalo: &Zalo, group_id: &str) -> Result<Option<Group>> {
        let info = zalo.get_group_info(&[group_id]).await?;
        let groups: Vec<Group> = info
            .grid_info_map
            .values()
            .map(mapping::group_from_info)
            .collect();
        let uid = self.own_id();
        self.with_store(|s| {
            s.upsert_groups(&groups)?;
            // Mới được thêm vào nhóm → hiện hội thoại (như `sync_all`). Chỉ khi chắc mình còn
            // trong nhóm, để sự kiện muộn không dựng lại nhóm vừa rời.
            for g in &groups {
                if uid.as_ref().is_some_and(|u| g.member_ids.contains(u)) {
                    ensure_thread(s, &g.id, ThreadKind::Group)?;
                }
            }
            Ok(())
        })?;
        Ok(groups.into_iter().find(|g| g.id == group_id))
    }

    fn apply_message(&self, msg: Message, history: bool) -> Result<()> {
        let open = lock(&self.inner.open_thread).clone();
        let is_open = open.as_deref() == Some(msg.thread_id.as_str());
        let count_unread = !history && !is_open;
        let out = self.with_store(|s| s.insert_message(&msg, count_unread))?;
        if let Content::Poll { poll_id, .. } = &msg.content {
            self.remember_poll_group(*poll_id, &msg.thread_id);
            if out != crate::store::InsertOutcome::Duplicate {
                self.emit(AppEvent::PollChanged { poll_id: *poll_id });
            }
        }
        use crate::store::InsertOutcome;
        match out {
            InsertOutcome::Inserted => {
                self.emit(AppEvent::MessageUpserted(Box::new(msg)));
                self.emit(AppEvent::ConversationsChanged);
            }
            InsertOutcome::Confirmed => {
                self.emit(AppEvent::MessageConfirmed {
                    thread_id: msg.thread_id.clone(),
                    local_id: local_message_id(&msg.client_id),
                    message: Box::new(msg),
                });
                self.emit(AppEvent::ConversationsChanged);
            }
            InsertOutcome::Duplicate => {}
        }
        Ok(())
    }

    // ============================================================ đọc cho UI

    pub fn conversations(&self) -> Result<Vec<Conversation>> {
        self.with_store(|s| s.list_conversations())
    }

    pub fn messages(
        &self,
        thread_id: &str,
        before: Option<&MessageCursor>,
        limit: usize,
    ) -> Result<Vec<Message>> {
        self.with_store(|s| s.messages(thread_id, before, limit))
    }

    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<Message>> {
        self.with_store(|s| s.search_messages(query, limit))
    }

    pub fn friends(&self) -> Result<Vec<User>> {
        self.with_store(|s| s.friends())
    }

    pub fn groups(&self) -> Result<Vec<Group>> {
        self.with_store(|s| s.groups())
    }

    /// Hội thoại đang mở trên màn hình (tin tới không tăng chưa đọc); mở thì đánh dấu đã đọc.
    pub fn set_open_thread(&self, thread_id: Option<&str>) -> Result<()> {
        *lock(&self.inner.open_thread) = thread_id.map(str::to_owned);
        if let Some(t) = thread_id {
            let read = self.with_store(|s| s.mark_read(t))?;
            // Mở hội thoại "đánh dấu chưa đọc" → bỏ dấu (như Zalo), báo máy chủ ở nền.
            let unmarked = self.unmark_unread_on_open(t)?;
            if read || unmarked {
                self.emit(AppEvent::ConversationsChanged);
            }
        }
        Ok(())
    }

    // ============================================================ hành động

    /// Gửi tin chữ (có thể trả lời `quote`). Hiện ngay bản "đang gửi", rồi xác nhận hoặc
    /// đánh dấu lỗi. Có giới hạn tốc độ theo hội thoại.
    pub async fn send_text(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        text: &str,
        quote: Option<&Message>,
    ) -> Result<Message> {
        self.send_message(thread_id, kind, text, quote, &[]).await
    }

    /// Như [`Self::send_text`], kèm `@nhắc tên` (chỉ có tác dụng trong nhóm; `pos`/`len` theo
    /// UTF-16 trên `text`, `user_id == "-1"` là @Tất cả).
    pub async fn send_message(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        text: &str,
        quote: Option<&Message>,
        mentions: &[Mention],
    ) -> Result<Message> {
        self.send_message_with(
            thread_id,
            kind,
            text,
            quote,
            mentions,
            &SendOptions::default(),
        )
        .await
    }

    /// Như [`Self::send_message`], kèm kiểu chữ / mức độ / tự huỷ (Phase 6.7). Đoạn kiểu chữ
    /// nằm ngoài chữ (theo UTF-16) bị cắt bớt hoặc bỏ.
    pub async fn send_message_with(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        text: &str,
        quote: Option<&Message>,
        mentions: &[Mention],
        opts: &SendOptions,
    ) -> Result<Message> {
        // Chỉ bỏ khoảng trắng cuối để không lệch vị trí @nhắc tên / kiểu chữ.
        let text = text.trim_end();
        if text.trim().is_empty() {
            return Err(Error::Data("tin nhắn rỗng".into()));
        }
        let zalo = self.zalo()?;
        let uid = zalo.own_id().to_owned();
        self.inner.limiter.acquire(thread_id).await;

        let client_ms = self.next_client_ms();
        let mut pending = pending_message(
            thread_id,
            kind,
            &uid,
            client_ms,
            Content::Text {
                text: text.to_owned(),
            },
        );
        pending.quote = quote.map(|q| quote_of(q, &uid));
        if kind == ThreadKind::Group {
            pending.mentions = mentions.to_vec();
        }
        pending.styles = clamp_styles(&opts.styles, text);
        pending.urgency = opts.urgency;
        pending.ttl_ms = opts.ttl_ms.filter(|t| *t > 0);
        self.show_pending(&pending)?;

        let raw_quote = quote.map(raw_for_quote);
        let content = MessageContent {
            mentions: raw_mentions(&pending.mentions),
            styles: pending.styles.iter().map(mapping::style_to_raw).collect(),
            urgency: mapping::urgency_to_raw(pending.urgency),
            ttl: pending
                .ttl_ms
                .map_or(0, |t| i64::try_from(t).unwrap_or(i64::MAX)),
            ..MessageContent::new(text)
        };
        let sent = zalo
            .send_message_with_client_id(
                content,
                raw_quote.as_ref(),
                thread_id,
                mapping::thread_type(kind),
                client_ms,
            )
            .await;
        self.finish_send(pending, sent.map_err(Into::into))
    }

    /// Lưu tin "đang gửi" và báo giao diện.
    fn show_pending(&self, pending: &Message) -> Result<()> {
        self.with_store(|s| s.insert_pending(pending))?;
        self.emit(AppEvent::MessageUpserted(Box::new(pending.clone())));
        self.emit(AppEvent::ConversationsChanged);
        Ok(())
    }

    /// Kết thúc một lần gửi: xác nhận tin chờ bằng id máy chủ, hoặc đánh dấu lỗi.
    fn finish_send(&self, pending: Message, sent: Result<MessageRef>) -> Result<Message> {
        let thread_id = pending.thread_id.clone();
        let client_id = pending.client_id.clone();
        match sent {
            Ok(r) => {
                self.with_store(|s| s.confirm_sent(&thread_id, &client_id, &r.msg_id, None))?;
                let msg = self
                    .with_store(|s| s.message(&r.msg_id))?
                    .unwrap_or_else(|| Message {
                        id: r.msg_id.clone(),
                        status: SendStatus::Sent,
                        ..pending.clone()
                    });
                self.emit(AppEvent::MessageConfirmed {
                    thread_id,
                    local_id: pending.id.clone(),
                    message: Box::new(msg.clone()),
                });
                Ok(msg)
            }
            Err(e) => {
                self.with_store(|s| s.set_send_status(&thread_id, &client_id, SendStatus::Failed))?;
                let failed = Message {
                    status: SendStatus::Failed,
                    ..pending
                };
                self.emit(AppEvent::MessageUpserted(Box::new(failed)));
                Err(e)
            }
        }
    }

    /// Đổi nội dung tin "đang gửi" (gắn URL sau khi tải lên) và báo giao diện.
    fn update_pending(&self, pending: &mut Message, content: Content) -> Result<()> {
        pending.content = content;
        self.with_store(|s| {
            s.set_pending_content(&pending.thread_id, &pending.client_id, &pending.content)
        })?;
        self.emit(AppEvent::MessageUpserted(Box::new(pending.clone())));
        Ok(())
    }

    // ============================================================ ảnh, tệp, sticker

    /// Gửi ảnh/tệp, mỗi tệp một tin, lần lượt (có giới hạn tốc độ). Ảnh PNG/JPEG/WebP gửi kiểu
    /// ảnh; còn lại (kể cả GIF) gửi kiểu tệp — tệp cần realtime đang kết nối vì Zalo báo URL
    /// qua `file_done`.
    ///
    /// Kiểm tra trước (số tệp, cỡ, đuôi cấm theo `settings.features.sharefile`): sai thì trả lỗi,
    /// không gửi gì. Mỗi tệp hiện ngay bản "đang gửi" rồi được xác nhận hoặc đánh dấu lỗi; nếu
    /// có tệp lỗi, trả lỗi đầu tiên sau khi đã thử hết (các tin thành công vẫn có qua event).
    pub async fn send_files(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        files: Vec<OutgoingFile>,
    ) -> Result<Vec<Message>> {
        let zalo = self.zalo()?;
        let limits = zalo.share_file_limits();
        if files.len() > MAX_FILES_PER_SEND {
            return Err(Error::Data(format!(
                "mỗi lần gửi tối đa {MAX_FILES_PER_SEND} tệp"
            )));
        }
        limits.check_count(files.len())?;
        let prepared: Vec<PreparedFile> = files.into_iter().map(PreparedFile::new).collect();
        for f in &prepared {
            limits.check_file(&f.name, f.bytes.len() as u64)?;
        }
        if prepared.iter().any(|f| f.image.is_none()) && !self.is_online() {
            return Err(Error::Data(
                "chưa kết nối realtime nên chưa gửi được tệp, thử lại sau".into(),
            ));
        }

        let uid = zalo.own_id().to_owned();
        let mut sent = Vec::new();
        let mut first_err = None;
        for f in prepared {
            self.inner.limiter.acquire(thread_id).await;
            let client_ms = self.next_client_ms();
            let content = match f.image {
                Some((w, h)) => Content::Image {
                    group_layout_id: None,
                    url: String::new(),
                    thumb_url: None,
                    width: Some(w),
                    height: Some(h),
                    caption: None,
                },
                None => Content::File {
                    url: String::new(),
                    name: f.name.clone(),
                    size: f.bytes.len() as u64,
                },
            };
            let mut pending = pending_message(thread_id, kind, &uid, client_ms, content);
            self.show_pending(&pending)?;
            let r = self
                .upload_and_send(&zalo, &f, &mut pending, client_ms)
                .await;
            match self.finish_send(pending, r) {
                Ok(m) => sent.push(m),
                Err(e) => {
                    tracing::warn!("gửi tệp lỗi: {e}");
                    first_err.get_or_insert(e);
                }
            }
        }
        match first_err {
            Some(e) => Err(e),
            None => Ok(sent),
        }
    }

    /// Kênh realtime đang kết nối.
    pub fn is_online(&self) -> bool {
        self.inner.online.load(Ordering::Relaxed)
    }

    async fn upload_and_send(
        &self,
        zalo: &Zalo,
        f: &PreparedFile,
        pending: &mut Message,
        client_ms: i64,
    ) -> Result<MessageRef> {
        let thread_id = pending.thread_id.clone();
        let tt = mapping::thread_type(pending.thread_kind);
        let up = zalo
            .upload_attachment(&f.name, &f.bytes, &thread_id, tt, client_ms)
            .await?;
        match up {
            Uploaded::Image(img) => {
                self.show_uploaded_image(pending, &img)?;
                Ok(zalo.send_image(&img, "", &thread_id, tt, client_ms).await?)
            }
            Uploaded::File(p) => {
                let url = self.wait_file_url(&p.file_id).await?;
                let file = p.complete(url);
                let content = Content::File {
                    url: file.file_url.clone(),
                    name: file.file_name.clone(),
                    size: file.total_size,
                };
                self.update_pending(pending, content)?;
                Ok(zalo.send_file(&file, &thread_id, tt).await?)
            }
        }
    }

    /// Gắn URL ảnh vừa tải lên vào tin "đang gửi" (giữ chú thích nếu có).
    fn show_uploaded_image(&self, pending: &mut Message, img: &UploadedImage) -> Result<()> {
        let url = if img.normal_url.is_empty() {
            img.hd_url.clone()
        } else {
            img.normal_url.clone()
        };
        let caption = match &pending.content {
            Content::Image { caption, .. } => caption.clone(),
            _ => None,
        };
        let content = Content::Image {
            group_layout_id: None,
            url,
            thumb_url: Some(img.thumb_url.clone()).filter(|t| !t.is_empty()),
            width: Some(img.width),
            height: Some(img.height),
            caption,
        };
        self.update_pending(pending, content)
    }

    /// Chờ `file_done` của tệp vừa tải lên (URL tới qua realtime).
    async fn wait_file_url(&self, file_id: &str) -> Result<String> {
        self.inner
            .uploads
            .wait(file_id, FILE_DONE_TIMEOUT)
            .await
            .map_err(|e| {
                tracing::warn!("chờ file_done lỗi: {e}");
                Error::Data("Zalo chưa báo xử lý xong tệp, hãy thử gửi lại".into())
            })
    }

    /// Gửi sticker (hiện "đang gửi" trước, như tin chữ).
    pub async fn send_sticker(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        sticker: StickerInfo,
    ) -> Result<Message> {
        let id = i64::try_from(sticker.id).map_err(|_| Error::Data("sticker id sai".into()))?;
        let cate =
            i64::try_from(sticker.category_id).map_err(|_| Error::Data("sticker id sai".into()))?;
        let zalo = self.zalo()?;
        let uid = zalo.own_id().to_owned();
        self.inner.limiter.acquire(thread_id).await;
        let client_ms = self.next_client_ms();
        let pending = pending_message(
            thread_id,
            kind,
            &uid,
            client_ms,
            Content::Sticker {
                id: sticker.id,
                category_id: sticker.category_id,
                url: sticker.url.clone(),
            },
        );
        self.show_pending(&pending)?;
        let sent = zalo
            .send_sticker_with_client_id(
                id,
                cate,
                sticker.kind,
                thread_id,
                mapping::thread_type(kind),
                client_ms,
            )
            .await;
        self.finish_send(pending, sent.map_err(Into::into))
    }

    /// Tìm sticker theo từ khoá (`getStickers` → `getStickersDetail`), tối đa
    /// [`STICKER_SEARCH_LIMIT`]. Từ khoá rỗng → gộp kết quả của [`DEFAULT_STICKER_KEYWORDS`].
    /// Kết quả được nhớ theo từ khoá trong phiên chạy.
    pub async fn search_stickers(&self, keyword: &str) -> Result<Vec<StickerInfo>> {
        let key = keyword.trim().to_lowercase();
        if let Some(hit) = lock(&self.inner.sticker_cache).get(&key) {
            return Ok(hit.clone());
        }
        let zalo = self.zalo()?;
        let keywords: Vec<&str> = if key.is_empty() {
            DEFAULT_STICKER_KEYWORDS.to_vec()
        } else {
            vec![key.as_str()]
        };
        let per_keyword = STICKER_SEARCH_LIMIT.div_ceil(keywords.len());
        let mut ids: Vec<i64> = Vec::new();
        for kw in keywords {
            match zalo.get_stickers(kw).await {
                Ok(found) => ids.extend(
                    found
                        .into_iter()
                        .filter(|id| *id > 0)
                        .take(per_keyword)
                        .collect::<Vec<_>>(),
                ),
                // Bộ mặc định: một từ khoá lỗi thì bỏ qua.
                Err(e) if key.is_empty() => tracing::warn!("tìm sticker lỗi: {e}"),
                Err(e) => return Err(e.into()),
            }
        }
        let mut seen = std::collections::HashSet::new();
        ids.retain(|id| seen.insert(*id));
        ids.truncate(STICKER_SEARCH_LIMIT);
        let out: Vec<StickerInfo> = if ids.is_empty() {
            Vec::new()
        } else {
            zalo.get_stickers_detail(&ids)
                .await?
                .iter()
                .filter_map(mapping::sticker_info)
                .collect()
        };
        let mut cache = lock(&self.inner.sticker_cache);
        if cache.len() >= STICKER_CACHE_CAP {
            cache.clear();
        }
        cache.insert(key, out.clone());
        Ok(out)
    }

    /// Thả cảm xúc `emoji` (ký tự emoji, vd "❤️") lên tin.
    pub async fn react(&self, msg: &Message, emoji: &str) -> Result<()> {
        let zalo = self.zalo()?;
        let icon = mapping::emoji_to_icon(emoji);
        zalo.add_reaction(
            icon.as_str(),
            &mapping::message_ref(msg),
            &msg.thread_id,
            mapping::thread_type(msg.thread_kind),
        )
        .await?;
        let uid = zalo.own_id().to_owned();
        let changed = self.with_store(|s| {
            let Some(m) = s.message(&msg.id)? else {
                return Ok(false);
            };
            s.set_reactions(&msg.id, &apply_reaction(&m.reactions, &uid, Some(emoji)))
        })?;
        if changed {
            self.emit(AppEvent::ReactionsChanged {
                thread_id: msg.thread_id.clone(),
                message_id: msg.id.clone(),
            });
        }
        Ok(())
    }

    /// Thu hồi tin của mình (với mọi người).
    pub async fn recall(&self, msg: &Message) -> Result<()> {
        if !msg.is_self {
            return Err(Error::Data("chỉ thu hồi được tin của mình".into()));
        }
        let zalo = self.zalo()?;
        zalo.undo(
            &mapping::message_ref(msg),
            &msg.thread_id,
            mapping::thread_type(msg.thread_kind),
        )
        .await?;
        self.with_store(|s| s.mark_recalled(&msg.id))?;
        self.emit(AppEvent::MessageRecalled {
            thread_id: msg.thread_id.clone(),
            message_id: msg.id.clone(),
        });
        self.emit(AppEvent::ConversationsChanged);
        Ok(())
    }

    /// Xoá tin ở phía mình.
    pub async fn delete_for_me(&self, msg: &Message) -> Result<()> {
        let zalo = self.zalo()?;
        zalo.delete_message(
            &mapping::message_ref(msg),
            &msg.sender_id,
            &msg.thread_id,
            mapping::thread_type(msg.thread_kind),
            true,
        )
        .await?;
        self.with_store(|s| s.delete_message_local(&msg.id))?;
        self.emit(AppEvent::MessageDeleted {
            thread_id: msg.thread_id.clone(),
            message_id: msg.id.clone(),
        });
        self.emit(AppEvent::ConversationsChanged);
        Ok(())
    }

    /// Báo "đang soạn tin".
    pub async fn send_typing(&self, thread_id: &str, kind: ThreadKind) -> Result<()> {
        self.zalo()?
            .send_typing_event(thread_id, mapping::thread_type(kind), None)
            .await?;
        Ok(())
    }

    /// Kết nối lại realtime (sau khi bị đá vì Zalo Web khác, hoặc mất mạng hẳn).
    pub fn reconnect(&self) -> Result<()> {
        let zalo = self.zalo()?;
        self.stop_listener();
        self.emit(AppEvent::Connection(ConnectionState::Connecting));
        let (listener, rx) = zalo.listen(ListenOptions::default())?;
        *lock(&self.inner.listener) = Some(listener);
        tokio::spawn(self.clone().event_loop(rx));
        Ok(())
    }

    /// Tắt (`muted = true`, vô thời hạn) hoặc bật lại thông báo của hội thoại.
    pub async fn set_muted(&self, thread_id: &str, kind: ThreadKind, muted: bool) -> Result<()> {
        let action = if muted {
            MuteAction::Mute
        } else {
            MuteAction::Unmute
        };
        self.zalo()?
            .set_mute(
                thread_id,
                mapping::thread_type(kind),
                action,
                MuteDuration::Forever,
            )
            .await?;
        self.with_store(|s| {
            ensure_thread(s, thread_id, kind)?;
            s.set_muted(thread_id, muted)?;
            // `set_muted` = tắt vô thời hạn / bật lại: bỏ hạn tắt có thời hạn (Phase 6.7).
            s.set_muted_until(thread_id, None)
        })?;
        self.emit(AppEvent::ConversationsChanged);
        Ok(())
    }

    /// Báo "đã xem" các tin mới nhất của người khác trong hội thoại (tối đa 50) và đánh dấu đã đọc.
    pub async fn mark_seen(&self, thread_id: &str) -> Result<()> {
        let msgs = self.with_store(|s| s.messages(thread_id, None, 50))?;
        let incoming: Vec<RawMessage> = msgs
            .iter()
            .filter(|m| !m.is_self && !m.recalled && m.status == SendStatus::Sent)
            .rev()
            .take(SEEN_BATCH)
            .map(raw_for_quote)
            .collect();
        let read = self.with_store(|s| s.mark_read(thread_id))?;
        if read || self.unmark_unread_on_open(thread_id)? {
            self.emit(AppEvent::ConversationsChanged);
        }
        let Some(first) = msgs.first() else {
            return Ok(());
        };
        if incoming.is_empty() {
            return Ok(());
        }
        self.zalo()?
            .send_seen_event(&incoming, mapping::thread_type(first.thread_kind))
            .await?;
        Ok(())
    }

    /// Một tin theo id (tin "đang gửi" có id `local-…`).
    pub fn message(&self, message_id: &str) -> Result<Option<Message>> {
        self.with_store(|s| s.message(message_id))
    }

    /// Tổng số tin chưa đọc (bỏ hội thoại tắt thông báo) — cho badge.
    pub fn total_unread(&self) -> Result<u32> {
        self.with_store(|s| s.total_unread())
    }

    /// Gửi lại tin chữ bị lỗi: bỏ bản lỗi rồi gửi như tin mới (giữ trích dẫn/@nhắc nếu còn).
    pub async fn resend(&self, failed: &Message) -> Result<Message> {
        if failed.status != SendStatus::Failed {
            return Err(Error::Data("chỉ gửi lại được tin bị lỗi".into()));
        }
        let Content::Text { text } = &failed.content else {
            return Err(Error::Data("chỉ gửi lại được tin chữ".into()));
        };
        let quote = match &failed.quote {
            Some(q) => self.with_store(|s| s.message(&q.message_id))?,
            None => None,
        };
        if self.with_store(|s| s.delete_message_local(&failed.id))? {
            self.emit(AppEvent::MessageDeleted {
                thread_id: failed.thread_id.clone(),
                message_id: failed.id.clone(),
            });
        }
        let opts = SendOptions {
            styles: failed.styles.clone(),
            urgency: failed.urgency,
            ttl_ms: failed.ttl_ms,
        };
        self.send_message_with(
            &failed.thread_id,
            failed.thread_kind,
            text,
            quote.as_ref(),
            &failed.mentions,
            &opts,
        )
        .await
    }

    /// Chuyển tiếp tin **chữ** tới nhiều hội thoại cùng loại (tối đa 5 lần một lúc để tránh spam).
    /// Trả về số hội thoại gửi thành công.
    pub async fn forward_text(
        &self,
        msg: &Message,
        targets: &[ThreadId],
        kind: ThreadKind,
    ) -> Result<usize> {
        let Content::Text { text } = &msg.content else {
            return Err(Error::Data("hiện chỉ chuyển tiếp được tin chữ".into()));
        };
        if targets.is_empty() || targets.len() > MAX_FORWARD_TARGETS {
            return Err(Error::Data(format!(
                "chọn từ 1 tới {MAX_FORWARD_TARGETS} hội thoại"
            )));
        }
        let zalo = self.zalo()?;
        for t in targets {
            self.inner.limiter.acquire(t).await;
        }
        let payload = ForwardPayload {
            message: text.clone(),
            ttl: 0,
            reference: None,
        };
        let res = zalo
            .forward_message(&payload, targets, mapping::thread_type(kind))
            .await?;
        self.emit(AppEvent::ConversationsChanged);
        Ok(res.success.len())
    }

    /// Ghim / bỏ ghim hội thoại.
    pub async fn set_pinned(&self, thread_id: &str, kind: ThreadKind, pinned: bool) -> Result<()> {
        self.zalo()?
            .set_pinned_conversations(pinned, &[thread_id], mapping::thread_type(kind))
            .await?;
        self.with_store(|s| {
            ensure_thread(s, thread_id, kind)?;
            s.set_pinned(thread_id, pinned)
        })?;
        self.emit(AppEvent::ConversationsChanged);
        Ok(())
    }

    // ============================================================ Phase 6: danh bạ

    /// Một người trong cache.
    pub fn user(&self, id: &str) -> Result<Option<User>> {
        self.with_store(|s| s.user(id))
    }

    /// Lời mời kết bạn đã nhận (chưa xử lý), mới nhất trước.
    pub fn friend_requests(&self) -> Result<Vec<FriendRequest>> {
        self.with_store(|s| s.friend_requests())
    }

    /// Tải lại lời mời kết bạn đã nhận từ máy chủ (`getFriendRecommendations`, lọc
    /// `recommType = 2`) và thay toàn bộ bảng lời mời. Chỉ đọc phía Zalo.
    pub async fn refresh_friend_requests(&self) -> Result<()> {
        let zalo = self.zalo()?;
        let recs = zalo.get_friend_recommendations().await?;
        let mut users = Vec::new();
        let mut requests = Vec::new();
        for d in recs.received_requests() {
            users.push(mapping::user_from_recomm(d));
            let message = d
                .recomm_info
                .as_ref()
                .and_then(|i| i.message.as_deref())
                .unwrap_or_default()
                .trim()
                .to_owned();
            let at = mapping::zalo_time(d.recomm_time).unwrap_or_else(now);
            requests.push((d.user_id.clone(), message, at));
        }
        self.with_store(|s| {
            s.upsert_users_keep_relation(&users)?;
            s.replace_friend_requests(&requests)
        })?;
        self.emit(AppEvent::ContactsChanged);
        Ok(())
    }

    /// Tìm người theo số điện thoại. `Ok(None)` = không có tài khoản / người đó ẩn khỏi tìm
    /// kiếm (Zalo trả mã 216). `request_sent` lấy từ danh sách lời mời mình đã gửi
    /// (`getSentFriendRequest`; lỗi → `false`).
    pub async fn find_user(&self, phone: &str) -> Result<Option<FoundUser>> {
        let phone = normalize_phone_input(phone)?;
        let zalo = self.zalo()?;
        let basic = match zalo.find_user(&phone).await {
            Ok(u) => u,
            Err(zproto::Error::Api {
                code: FIND_USER_NOT_FOUND,
                ..
            }) => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        if basic.uid.is_empty() {
            return Ok(None);
        }
        let mut user = mapping::user_from_basic(&basic);
        let known = self.with_store(|s| s.user(&user.id))?;
        let is_friend = known.as_ref().is_some_and(|u| u.is_friend);
        user.is_friend = is_friend;
        if user.phone.is_none() {
            user.phone = known.and_then(|u| u.phone);
        }
        // Lưu hồ sơ để giao diện tra được tên/ảnh sau khi gửi lời mời.
        self.with_store(|s| s.upsert_users_keep_relation(std::slice::from_ref(&user)))?;
        let is_self = self.own_id().as_deref() == Some(user.id.as_str());
        let request_sent = if is_friend || is_self {
            false
        } else {
            match zalo.get_sent_friend_requests().await {
                Ok(sent) => {
                    sent.contains_key(&user.id) || sent.values().any(|r| r.user_id == user.id)
                }
                Err(e) => {
                    tracing::warn!("không lấy được lời mời đã gửi: {e}");
                    false
                }
            }
        };
        Ok(Some(FoundUser {
            user,
            is_friend,
            request_sent,
        }))
    }

    /// Gửi lời mời kết bạn kèm lời nhắn (có giới hạn tốc độ). Zalo báo đã là bạn (225) hoặc
    /// người kia đã mời mình (222 — lời mời được coi là đồng ý) → coi như thành bạn.
    pub async fn send_friend_request(&self, user_id: &str, message: &str) -> Result<()> {
        let zalo = self.zalo()?;
        if user_id.trim().is_empty() || zalo.own_id() == user_id {
            return Err(Error::Data("không gửi được lời mời cho người này".into()));
        }
        self.inner.limiter.acquire(FRIEND_REQUEST_LIMIT_KEY).await;
        match zalo.send_friend_request(user_id, message.trim()).await {
            Ok(()) => {
                self.ensure_profile(user_id).await;
                self.emit(AppEvent::ContactsChanged);
                Ok(())
            }
            Err(zproto::Error::Api {
                code: FR_ALREADY_FRIEND | FR_TREATED_AS_ACCEPT,
                ..
            }) => self.became_friends(user_id).await,
            Err(e) => Err(e.into()),
        }
    }

    /// Đồng ý lời mời kết bạn của `user_id`.
    pub async fn accept_friend_request(&self, user_id: &str) -> Result<()> {
        let zalo = self.zalo()?;
        self.inner.limiter.acquire(FRIEND_REQUEST_LIMIT_KEY).await;
        match zalo.accept_friend_request(user_id).await {
            Ok(()) => {}
            // Đã là bạn (đồng ý ở thiết bị khác) → chỉ cần cập nhật máy này.
            Err(zproto::Error::Api {
                code: FR_ALREADY_FRIEND,
                ..
            }) => {}
            Err(e) => return Err(e.into()),
        }
        self.became_friends(user_id).await
    }

    // ============================================================ Phase 6: nhóm

    /// Một nhóm trong cache.
    pub fn group(&self, group_id: &str) -> Result<Option<Group>> {
        self.with_store(|s| s.group(group_id))
    }

    /// Tạo nhóm với các thành viên (bỏ trùng, bỏ chính mình); trả id nhóm mới. Hội thoại nhóm
    /// được tạo ngay và đưa lên đầu danh sách.
    pub async fn create_group(&self, name: Option<&str>, member_ids: &[UserId]) -> Result<String> {
        let zalo = self.zalo()?;
        let uid = zalo.own_id().to_owned();
        let members = clean_ids(member_ids, Some(&uid));
        if members.is_empty() {
            return Err(Error::Data("hãy chọn ít nhất một thành viên".into()));
        }
        let name = name
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map(str::to_owned);
        self.inner.limiter.acquire(GROUP_ACTION_LIMIT_KEY).await;
        let res = zalo
            .create_group(&CreateGroupOptions {
                name: name.clone(),
                members,
            })
            .await?;
        let group_id = res.group_id.clone();
        if group_id.is_empty() {
            return Err(Error::Data("Zalo không trả về mã nhóm mới".into()));
        }
        if !res.error_members.is_empty() {
            tracing::warn!(
                n = res.error_members.len(),
                "một số người chưa được thêm vào nhóm mới"
            );
        }
        let fetched = match self.refresh_group(&zalo, &group_id).await {
            Ok(g) => g,
            Err(e) => {
                tracing::warn!("tải thông tin nhóm mới lỗi: {e}");
                None
            }
        };
        if fetched.is_none() {
            // Tạm dựng từ những gì đã biết; sự kiện nhóm / lần đồng bộ sau sẽ ghi đè.
            let mut member_ids = vec![uid.clone()];
            member_ids.extend(res.success_members.iter().cloned());
            let member_ids = clean_ids(&member_ids, None);
            let g = Group {
                id: group_id.clone(),
                name: name.clone().unwrap_or_default(),
                avatar_url: None,
                creator_id: Some(uid.clone()),
                admin_ids: Vec::new(),
                member_count: u32::try_from(member_ids.len()).unwrap_or(u32::MAX),
                member_ids,
                settings: None,
            };
            self.with_store(|s| s.upsert_groups(std::slice::from_ref(&g)))?;
        }
        self.with_store(|s| {
            let mut meta = s
                .thread_meta(&group_id)?
                .unwrap_or_else(|| ThreadMeta::new(&group_id, ThreadKind::Group));
            meta.last_activity = Some(now());
            s.upsert_thread_meta(&meta)
        })?;
        self.emit(AppEvent::ContactsChanged);
        self.emit(AppEvent::ConversationsChanged);
        Ok(group_id)
    }

    /// Thêm thành viên. Người không thêm được (riêng tư, chặn...) → lỗi nêu số người, những
    /// người còn lại vẫn đã được thêm.
    pub async fn add_group_members(&self, group_id: &str, user_ids: &[UserId]) -> Result<()> {
        let zalo = self.zalo()?;
        let ids = clean_ids(user_ids, Some(zalo.own_id()));
        if ids.is_empty() {
            return Err(Error::Data("hãy chọn ít nhất một người".into()));
        }
        self.inner.limiter.acquire(GROUP_ACTION_LIMIT_KEY).await;
        let res = zalo.add_user_to_group(group_id, &ids).await?;
        let failed = res.error_members.len();
        self.after_group_change(&zalo, group_id, |g| {
            for id in ids.iter().filter(|id| !res.error_members.contains(id)) {
                if !g.member_ids.contains(id) {
                    g.member_ids.push(id.clone());
                }
            }
        })
        .await?;
        if failed > 0 {
            return Err(Error::Data(format!(
                "{failed} người chưa được thêm vào nhóm (có thể do cài đặt riêng tư của họ)"
            )));
        }
        Ok(())
    }

    /// Mời một thành viên ra khỏi nhóm (cần quyền trưởng/phó nhóm).
    pub async fn remove_group_member(&self, group_id: &str, user_id: &str) -> Result<()> {
        let zalo = self.zalo()?;
        if zalo.own_id() == user_id {
            return Err(Error::Data(
                "muốn ra khỏi nhóm thì dùng \"Rời nhóm\"".into(),
            ));
        }
        self.inner.limiter.acquire(GROUP_ACTION_LIMIT_KEY).await;
        let res = zalo.remove_user_from_group(group_id, &[user_id]).await?;
        if !res.error_members.is_empty() {
            return Err(Error::Data(
                "không mời được người này ra khỏi nhóm (cần quyền trưởng hoặc phó nhóm)".into(),
            ));
        }
        self.after_group_change(&zalo, group_id, |g| {
            g.member_ids.retain(|id| id != user_id);
            g.admin_ids.retain(|id| id != user_id);
        })
        .await
    }

    /// Đổi tên nhóm (tên rỗng bị từ chối, không để Zalo tự đặt theo giờ).
    pub async fn rename_group(&self, group_id: &str, name: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            return Err(Error::Data("tên nhóm không được để trống".into()));
        }
        let zalo = self.zalo()?;
        self.inner.limiter.acquire(GROUP_ACTION_LIMIT_KEY).await;
        zalo.change_group_name(group_id, name).await?;
        self.after_group_change(&zalo, group_id, |g| g.name = name.to_owned())
            .await
    }

    /// Rời nhóm (không im lặng — nhóm thấy thông báo như trên Zalo). Hội thoại nhóm, tin nhắn
    /// và thông tin nhóm bị xoá khỏi máy (`Store::delete_thread`).
    pub async fn leave_group(&self, group_id: &str) -> Result<()> {
        let zalo = self.zalo()?;
        self.inner.limiter.acquire(GROUP_ACTION_LIMIT_KEY).await;
        zalo.leave_group(group_id, false).await?;
        self.forget_group(group_id)
    }

    /// Sau một thay đổi nhóm thành công: tải lại `getGroupInfo`; lỗi thì sửa tạm bản cache bằng
    /// `patch`. Phát `ContactsChanged` + `ConversationsChanged`.
    async fn after_group_change(
        &self,
        zalo: &Zalo,
        group_id: &str,
        patch: impl FnOnce(&mut Group),
    ) -> Result<()> {
        let fetched = match self.refresh_group(zalo, group_id).await {
            Ok(g) => g,
            Err(e) => {
                tracing::warn!("tải lại thông tin nhóm lỗi: {e}");
                None
            }
        };
        if fetched.is_none() {
            self.with_store(|s| {
                if let Some(mut g) = s.group(group_id)? {
                    patch(&mut g);
                    g.member_count = g
                        .member_count
                        .max(u32::try_from(g.member_ids.len()).unwrap_or(u32::MAX));
                    s.upsert_groups(std::slice::from_ref(&g))?;
                }
                Ok(())
            })?;
        }
        self.emit(AppEvent::ContactsChanged);
        self.emit(AppEvent::ConversationsChanged);
        Ok(())
    }

    // ============================================================ Phase 6: tìm kiếm, cài đặt

    /// Tìm tin trong một hội thoại (không dấu), mới nhất trước.
    pub fn search_in(&self, thread_id: &str, query: &str, limit: usize) -> Result<Vec<Message>> {
        self.with_store(|s| s.search_messages_in(thread_id, query, limit))
    }

    /// Cài đặt ứng dụng (mặc định nếu chưa lưu).
    pub fn settings(&self) -> Result<Settings> {
        self.with_store(|s| s.settings())
    }

    pub fn save_settings(&self, settings: &Settings) -> Result<()> {
        self.with_store(|s| s.save_settings(settings))
    }

    /// Dung lượng dữ liệu cục bộ (byte): file CSDL (+ WAL) và thư mục cache media.
    pub fn cache_size(&self) -> Result<u64> {
        let db = self.with_store(|s| Ok(s.db_size()))?;
        let media = self
            .inner
            .paths
            .as_ref()
            .map_or(0, |p| dir_size(&p.media_cache_dir));
        Ok(db + media)
    }

    /// Xoá mọi thứ trong thư mục cache media (giữ thư mục; không đụng tới tin nhắn / CSDL).
    /// Trả số byte đã giải phóng. Mục nào xoá lỗi thì vẫn xoá tiếp, rồi trả lỗi đầu tiên.
    pub fn clear_cache(&self) -> Result<u64> {
        let Some(paths) = self.inner.paths.as_ref() else {
            return Ok(0);
        };
        if let Some(m) = &self.inner.media {
            m.forget_known();
        }
        let dir = &paths.media_cache_dir;
        let entries = match std::fs::read_dir(dir) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
            Err(e) => return Err(e.into()),
        };
        let mut freed = 0;
        let mut first_err: Option<std::io::Error> = None;
        for entry in entries {
            let r = entry.and_then(|entry| {
                let path = entry.path();
                let meta = std::fs::symlink_metadata(&path)?;
                if meta.is_dir() {
                    let size = dir_size(&path);
                    std::fs::remove_dir_all(&path)?;
                    Ok(size)
                } else {
                    std::fs::remove_file(&path)?;
                    Ok(meta.len())
                }
            });
            match r {
                Ok(n) => freed += n,
                Err(e) => {
                    first_err.get_or_insert(e);
                }
            }
        }
        match first_err {
            Some(e) => Err(e.into()),
            None => Ok(freed),
        }
    }
}

/// Tổng dung lượng file trong `dir` (đệ quy, không theo symlink; lỗi đọc → bỏ qua).
fn dir_size(dir: &std::path::Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .map(|e| match std::fs::symlink_metadata(e.path()) {
            Ok(m) if m.is_dir() => dir_size(&e.path()),
            Ok(m) if m.is_file() => m.len(),
            _ => 0,
        })
        .sum()
}

/// Bỏ id rỗng / trùng / `skip` (thường là chính mình), giữ thứ tự.
fn clean_ids(ids: &[UserId], skip: Option<&str>) -> Vec<UserId> {
    let mut seen = std::collections::HashSet::new();
    ids.iter()
        .map(|id| id.trim())
        .filter(|id| !id.is_empty() && Some(*id) != skip && seen.insert(*id))
        .map(str::to_owned)
        .collect()
}

/// Số điện thoại người dùng gõ → dạng gửi Zalo: bỏ khoảng trắng / `.` / `-` / `()`, `+84…` →
/// `84…` (số bắt đầu `0` được zproto đổi sang `84…`). Lỗi nếu còn ký tự khác hoặc độ dài lạ.
fn normalize_phone_input(phone: &str) -> Result<String> {
    let cleaned: String = phone
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '.' | '-' | '(' | ')'))
        .collect();
    let digits = cleaned.strip_prefix('+').unwrap_or(&cleaned);
    if !(8..=15).contains(&digits.len()) || !digits.chars().all(|c| c.is_ascii_digit()) {
        return Err(Error::Data("số điện thoại không hợp lệ".into()));
    }
    Ok(digits.to_owned())
}

/// Phân loại lỗi cho giao diện (crate `app` không phụ thuộc trực tiếp `zproto`).
impl Error {
    /// Mã QR đã hết hạn — tạo mã mới.
    pub fn is_qr_expired(&self) -> bool {
        matches!(self, Error::Zalo(zproto::Error::QrExpired))
    }

    /// Người dùng từ chối đăng nhập trên điện thoại.
    pub fn is_qr_declined(&self) -> bool {
        matches!(self, Error::Zalo(zproto::Error::QrDeclined))
    }

    /// Lỗi mạng / WebSocket (thường thử lại được).
    pub fn is_network(&self) -> bool {
        matches!(
            self,
            Error::Zalo(zproto::Error::Http(_) | zproto::Error::WebSocket(_))
        )
    }

    /// Đăng nhập thất bại hoặc phiên không còn hiệu lực.
    pub fn is_auth(&self) -> bool {
        matches!(
            self,
            Error::NotLoggedIn | Error::Zalo(zproto::Error::Login(_) | zproto::Error::NotLoggedIn)
        )
    }
}

/// `@nhắc tên` của giao diện → dạng `zproto` (`uid == "-1"` là @Tất cả, `type` 1).
/// Cắt các đoạn kiểu chữ về trong `[0, độ dài UTF-16 của text)`; bỏ đoạn rỗng / nằm ngoài.
fn clamp_styles(styles: &[TextStyle], text: &str) -> Vec<TextStyle> {
    let total = u32::try_from(text.encode_utf16().count()).unwrap_or(u32::MAX);
    styles
        .iter()
        .filter(|s| s.start < total && s.len > 0)
        .map(|s| TextStyle {
            len: s.len.min(total - s.start),
            ..*s
        })
        .collect()
}

fn raw_mentions(mentions: &[Mention]) -> Vec<zproto::types::Mention> {
    mentions
        .iter()
        .map(|m| zproto::types::Mention {
            uid: m.user_id.clone(),
            pos: i64::from(m.pos),
            len: i64::from(m.len),
            kind: i64::from(m.user_id == "-1"),
        })
        .collect()
}

/// Tin "đang gửi" của mình với `client_id` = `client_ms`.
fn pending_message(
    thread_id: &str,
    kind: ThreadKind,
    uid: &str,
    client_ms: i64,
    content: Content,
) -> Message {
    let client_id = client_ms.to_string();
    Message {
        styles: Vec::new(),
        ttl_ms: None,
        urgency: Default::default(),
        id: local_message_id(&client_id),
        client_id,
        thread_id: thread_id.to_owned(),
        thread_kind: kind,
        sender_id: uid.to_owned(),
        sender_name: None,
        is_self: true,
        content,
        quote: None,
        mentions: Vec::new(),
        reactions: Vec::new(),
        recalled: false,
        status: SendStatus::Pending,
        sent_at: now(),
    }
}

/// Tệp đã phân loại để gửi: ảnh (PNG/JPEG/WebP đọc được kích thước) hay tệp thường.
struct PreparedFile {
    /// Tên gửi lên Zalo (ảnh thiếu đuôi đúng thì thêm đuôi theo định dạng thật).
    name: String,
    bytes: Vec<u8>,
    /// `Some((rộng, cao))` nếu gửi kiểu ảnh.
    image: Option<(u32, u32)>,
}

impl PreparedFile {
    fn new(f: OutgoingFile) -> Self {
        let info = if f.is_image() {
            image_info(&f.bytes).filter(|i| i.format != ImageFormat::Gif)
        } else {
            None
        };
        let base = if f.name.trim().is_empty() {
            "tep".to_owned()
        } else {
            f.name.trim().to_owned()
        };
        match info {
            Some(i) => {
                let name = if AttachmentKind::from_file_name(&base) == AttachmentKind::Image {
                    base
                } else {
                    format!("{base}.{}", i.format.extension())
                };
                Self {
                    name,
                    bytes: f.bytes,
                    image: Some((i.width, i.height)),
                }
            }
            // Tên đuôi ảnh mà nội dung không đọc được → upload báo lỗi rõ ràng.
            None => Self {
                name: base,
                bytes: f.bytes,
                image: None,
            },
        }
    }
}

/// Tạo dòng hội thoại nếu chưa có (không ghi đè ghim/tắt thông báo/chưa đọc).
fn ensure_thread(s: &Store, id: &str, kind: ThreadKind) -> Result<()> {
    if s.thread_meta(id)?.is_none() {
        s.upsert_thread_meta(&ThreadMeta::new(id, kind))?;
    }
    Ok(())
}

/// Bỏ mọi reaction cũ của `user_id`, rồi thêm `emoji` nếu có.
fn apply_reaction(current: &[Reaction], user_id: &str, emoji: Option<&str>) -> Vec<Reaction> {
    let mut out: Vec<Reaction> = current
        .iter()
        .map(|r| Reaction {
            emoji: r.emoji.clone(),
            user_ids: r
                .user_ids
                .iter()
                .filter(|u| *u != user_id)
                .cloned()
                .collect(),
        })
        .filter(|r| !r.user_ids.is_empty())
        .collect();
    if let Some(e) = emoji {
        match out.iter_mut().find(|r| r.emoji == e) {
            Some(r) => r.user_ids.push(user_id.to_owned()),
            None => out.push(Reaction {
                emoji: e.to_owned(),
                user_ids: vec![user_id.to_owned()],
            }),
        }
    }
    out
}

fn quote_of(m: &Message, own_uid: &str) -> shared::model::QuotePreview {
    shared::model::QuotePreview {
        message_id: m.id.clone(),
        client_id: m.client_id.clone(),
        sender_id: if m.is_self {
            own_uid.to_owned()
        } else {
            m.sender_id.clone()
        },
        sender_name: m.sender_name.clone(),
        text: mapping::preview_text(&m.content),
    }
}

/// Dựng `RawMessage` tối thiểu để trả lời (zproto cần msgType/content của tin gốc).
fn raw_for_quote(m: &Message) -> RawMessage {
    let (msg_type, content): (&str, Value) = match &m.content {
        Content::Text { text } => ("webchat", Value::String(text.clone())),
        Content::Image {
            url,
            thumb_url,
            caption,
            ..
        } => (
            "chat.photo",
            json!({"href": url, "thumb": thumb_url, "title": caption.clone().unwrap_or_default()}),
        ),
        Content::File { url, name, .. } => ("share.file", json!({"href": url, "title": name})),
        Content::Sticker {
            id, category_id, ..
        } => ("chat.sticker", json!({"id": id, "catId": category_id})),
        Content::Video { url, thumb_url, .. } => {
            ("chat.video.msg", json!({"href": url, "thumb": thumb_url}))
        }
        Content::Voice { url, .. } => ("chat.voice", json!({"href": url})),
        Content::Gif { url, thumb_url } => ("chat.gif", json!({"href": url, "thumb": thumb_url})),
        Content::Link {
            url,
            title,
            description,
            thumb_url,
        } => (
            "chat.recommended",
            json!({"href": url, "title": title, "description": description, "thumb": thumb_url}),
        ),
        Content::Poll { .. }
        | Content::Contact { .. }
        | Content::Location { .. }
        | Content::Reminder { .. } => (
            "webchat",
            Value::String(crate::mapping::preview_text(&m.content)),
        ),
        Content::Unsupported { summary, .. } => ("webchat", Value::String(summary.clone())),
    };
    RawMessage {
        msg_id: m.id.clone(),
        cli_msg_id: m.client_id.clone(),
        msg_type: msg_type.to_owned(),
        uid_from: if m.is_self {
            "0".to_owned()
        } else {
            m.sender_id.clone()
        },
        id_to: m.thread_id.clone(),
        d_name: m.sender_name.clone().unwrap_or_default(),
        ts: ((m.sent_at.unix_timestamp_nanos() / 1_000_000) as i64).to_string(),
        content,
        ..RawMessage::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phone_input_normalized() {
        assert_eq!(
            normalize_phone_input(" 090 123-4567 ").unwrap(),
            "0901234567"
        );
        assert_eq!(
            normalize_phone_input("+84 90 1234567").unwrap(),
            "84901234567"
        );
        assert_eq!(
            normalize_phone_input("(090) 1234.567").unwrap(),
            "0901234567"
        );
        for bad in ["", "abc", "0901x34567", "123", "+", "12345678901234567"] {
            assert!(normalize_phone_input(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn styles_clamped_to_text() {
        use shared::model::StyleKind;
        let st = |start, len| TextStyle {
            start,
            len,
            kind: StyleKind::Bold,
        };
        // "a😀b" = 4 đơn vị UTF-16.
        let out = clamp_styles(&[st(0, 1), st(1, 10), st(4, 1), st(2, 0)], "a😀b");
        assert_eq!(out, vec![st(0, 1), st(1, 3)]);
    }

    #[test]
    fn clean_ids_dedup_and_skip() {
        let ids: Vec<UserId> = ["a", " b ", "a", "", "me", "c"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        assert_eq!(clean_ids(&ids, Some("me")), ["a", "b", "c"]);
    }

    #[test]
    fn reaction_replace_and_remove() {
        let r = apply_reaction(&[], "u1", Some("❤️"));
        let r = apply_reaction(&r, "u2", Some("❤️"));
        assert_eq!(r[0].user_ids, ["u1", "u2"]);
        let r = apply_reaction(&r, "u1", Some("😆"));
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].user_ids, ["u2"]);
        let r = apply_reaction(&r, "u2", None);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].emoji, "😆");
    }
}
