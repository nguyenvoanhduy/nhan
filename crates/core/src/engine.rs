//! `Core`: điều phối phiên đăng nhập, đồng bộ, realtime và gửi tin cho giao diện.
//!
//! - Store (SQLite) là nguồn sự thật; giao diện đọc qua các hàm `conversations()`,
//!   `messages()`, `search()`... và nghe [`AppEvent`] để biết khi nào đọc lại.
//! - Không giữ khoá Store qua `.await`.

use std::sync::{Arc, Mutex, MutexGuard, RwLock};

use serde_json::{Value, json};
use shared::model::{
    Content, Conversation, Group, Mention, Message, Reaction, SendStatus, ThreadId, ThreadKind,
    User,
};
use time::OffsetDateTime;
use tokio::sync::{broadcast, mpsc};
use zproto::api::{ForwardPayload, MessageContent};
use zproto::types::RawMessage;
use zproto::types::misc::{MuteAction, MuteDuration};
use zproto::{Event, ListenOptions, Listener, QrEvent, ThreadType, Zalo};

use crate::bus::{AppEvent, ConnectionState, EventBus, local_message_id};
use crate::mapping::{self, Change};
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
        Ok(Self::with_parts(store, sessions, RateLimiter::default()))
    }

    /// Ghép từ các phần có sẵn (dùng cho test: Store trong RAM, keyring service riêng).
    pub fn with_parts(store: Store, sessions: SessionStore, limiter: RateLimiter) -> Self {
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
        let mut users = vec![mapping::user_from_profile(&me, false)];
        users.extend(
            zalo.get_all_friends()
                .await?
                .iter()
                .map(|u| mapping::user_from_zalo_user(u, true)),
        );
        self.with_store(|s| s.upsert_users(&users))?;
        self.emit(AppEvent::ContactsChanged);

        let group_ids = zalo.get_all_groups().await?.group_ids();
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
            Event::Connected => self.emit(AppEvent::Connection(ConnectionState::Online)),
            Event::Disconnected { retry_in, .. } => {
                self.emit(AppEvent::Connection(ConnectionState::Offline {
                    retry_in: *retry_in,
                }))
            }
            Event::DuplicateConnection => self.emit(AppEvent::Connection(ConnectionState::Kicked)),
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
                    && let Ok(info) = zalo.get_group_info(&[group_id.as_str()]).await
                {
                    let groups: Vec<Group> = info
                        .grid_info_map
                        .values()
                        .map(mapping::group_from_info)
                        .collect();
                    self.with_store(|s| s.upsert_groups(&groups))?;
                }
                self.emit(AppEvent::ContactsChanged);
                self.emit(AppEvent::ConversationsChanged);
            }
            Change::FriendUpdated { .. } => {
                if let Ok(zalo) = self.zalo()
                    && let Ok(friends) = zalo.get_all_friends().await
                {
                    let users: Vec<User> = friends
                        .iter()
                        .map(|u| mapping::user_from_zalo_user(u, true))
                        .collect();
                    self.with_store(|s| s.upsert_users(&users))?;
                }
                self.emit(AppEvent::ContactsChanged);
            }
        }
        Ok(())
    }

    fn apply_message(&self, msg: Message, history: bool) -> Result<()> {
        let open = lock(&self.inner.open_thread).clone();
        let is_open = open.as_deref() == Some(msg.thread_id.as_str());
        let count_unread = !history && !is_open;
        let out = self.with_store(|s| s.insert_message(&msg, count_unread))?;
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
        if let Some(t) = thread_id
            && self.with_store(|s| s.mark_read(t))?
        {
            self.emit(AppEvent::ConversationsChanged);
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
        // Chỉ bỏ khoảng trắng cuối để không lệch vị trí @nhắc tên.
        let text = text.trim_end();
        if text.trim().is_empty() {
            return Err(Error::Data("tin nhắn rỗng".into()));
        }
        let zalo = self.zalo()?;
        let uid = zalo.own_id().to_owned();
        self.inner.limiter.acquire(thread_id).await;

        let client_ms = now_ms();
        let client_id = client_ms.to_string();
        let pending = Message {
            id: local_message_id(&client_id),
            client_id: client_id.clone(),
            thread_id: thread_id.to_owned(),
            thread_kind: kind,
            sender_id: uid.clone(),
            sender_name: None,
            is_self: true,
            content: Content::Text {
                text: text.to_owned(),
            },
            quote: quote.map(|q| quote_of(q, &uid)),
            mentions: if kind == ThreadKind::Group {
                mentions.to_vec()
            } else {
                Vec::new()
            },
            reactions: Vec::new(),
            recalled: false,
            status: SendStatus::Pending,
            sent_at: now(),
        };
        self.with_store(|s| s.insert_pending(&pending))?;
        self.emit(AppEvent::MessageUpserted(Box::new(pending.clone())));
        self.emit(AppEvent::ConversationsChanged);

        let raw_quote = quote.map(raw_for_quote);
        let content = MessageContent {
            mentions: pending
                .mentions
                .iter()
                .map(|m| zproto::types::Mention {
                    uid: m.user_id.clone(),
                    pos: i64::from(m.pos),
                    len: i64::from(m.len),
                    kind: i64::from(m.user_id == "-1"),
                })
                .collect(),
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
        match sent {
            Ok(r) => {
                self.with_store(|s| s.confirm_sent(thread_id, &client_id, &r.msg_id, None))?;
                let msg = self
                    .with_store(|s| s.message(&r.msg_id))?
                    .unwrap_or_else(|| Message {
                        id: r.msg_id.clone(),
                        status: SendStatus::Sent,
                        ..pending.clone()
                    });
                self.emit(AppEvent::MessageConfirmed {
                    thread_id: thread_id.to_owned(),
                    local_id: pending.id.clone(),
                    message: Box::new(msg.clone()),
                });
                Ok(msg)
            }
            Err(e) => {
                self.with_store(|s| s.set_send_status(thread_id, &client_id, SendStatus::Failed))?;
                let failed = Message {
                    status: SendStatus::Failed,
                    ..pending
                };
                self.emit(AppEvent::MessageUpserted(Box::new(failed)));
                Err(e.into())
            }
        }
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
            s.set_muted(thread_id, muted)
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
        if self.with_store(|s| s.mark_read(thread_id))? {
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
        self.send_message(
            &failed.thread_id,
            failed.thread_kind,
            text,
            quote.as_ref(),
            &failed.mentions,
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
