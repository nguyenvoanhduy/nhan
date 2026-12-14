//! MockBackend: dữ liệu giả cho bản web (phát triển/kiểm thử giao diện, không cần mạng).
//!
//! Cơ chế cho dev (đặt trong hash của URL, có thể kết hợp bằng `&`):
//! - `#logged-in`   — bỏ qua màn QR (coi như đã có phiên). Sau khi "quét" thành công một lần,
//!   phiên giả được nhớ trong `localStorage` (`nhan.mock.session`) cho tới khi đăng xuất.
//! - `#qr-wait`     — màn QR đứng yên ở "Đang chờ quét".
//! - `#qr-scanned`  — dừng ở "Đã quét — xác nhận trên điện thoại".
//! - `#qr-expired`  — lần đầu mã hết hạn (bấm "Tạo mã mới" để thử lại).
//! - `#qr-declined` — lần đầu người dùng từ chối trên điện thoại.
//! - `#qr-error`    — lần đầu lỗi mạng.
//! - `#kicked` / `#offline` — sau khi vào app, giả lập bị đá / mất kết nối (tự thử lại).
//! - `#offline-hard` — mất kết nối hẳn (`retry_in: None`, hiện nút "Kết nối lại").
//!
//! Gửi tin chứa `/loi` để giả lập gửi lỗi ("Gửi lại" thì luôn thành công). Mỗi tin gửi thành công sẽ được "người kia" trả lời
//! (có sự kiện đang soạn tin trước).
//!
//! Danh bạ (Phase 6): "Thêm bạn" theo SĐT — `0900000001` → người lạ, `0900000002` → bạn đã có,
//! số khác → không tìm thấy. Có sẵn 3 lời mời kết bạn. Nhóm tạo/sửa/rời được (kèm tin hệ thống).
//! Cài đặt lưu ở `localStorage` (`nhan.mock.settings`).
//!
//! Media (giống Core): tin "đang gửi" phát trước với URL rỗng, tải lên xong phát lại cùng id cục
//! bộ với URL thật (`data:` URL dựng từ chính bytes), rồi `MessageConfirmed`. Chỉ jpg/png/webp
//! gửi dạng ảnh; GIF và loại khác gửi dạng tệp. Tệp có tên chứa `loi` giả lập gửi lỗi. Sticker là mặt cười SVG (`stickers.rs`), tìm theo từ khoá không dấu.

#![cfg_attr(feature = "desktop", allow(dead_code))]

mod data;
mod qr;
mod stickers;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use dioxus::core::spawn_forever;
use dioxus::prelude::document;
use futures_channel::mpsc::{UnboundedReceiver, UnboundedSender};
use shared::model::{
    Content, Conversation, FoundUser, FriendRequest, Group, Mention, Message, OutgoingFile,
    QuotePreview, Reaction, SendStatus, Settings, StickerInfo, Theme, ThreadKind, User,
};

use self::data::{ME, ME_NAME, Thread};
use super::{AppEvent, BResult, Backend, BoxFut, ConnectionState, Cursor, QrError, QrStatus};
use crate::util::{data_url, fold, guess_mime, image_size, now, sleep};

const SESSION_KEY: &str = "nhan.mock.session";
const SETTINGS_KEY: &str = "nhan.mock.settings";
/// Dung lượng giả: CSDL tin nhắn (giữ lại khi xoá cache) + cache media.
const DB_BYTES: u64 = 12_900_000;
const MEDIA_CACHE_BYTES: u64 = 171_300_000;
/// Giống giới hạn của `nhan-core` (chống spam).
const MAX_FORWARD: usize = 5;
/// Giống giới hạn kích thước tệp của bản thật (byte).
const MAX_FILE_BYTES: usize = 100 * 1024 * 1024;
/// Tệp lớn hơn thế này không nhúng thành `data:` URL (giả lập "đã tải lên" bằng URL giả).
const MAX_INLINE_BYTES: usize = 8 * 1024 * 1024;

pub struct MockBackend {
    inner: Rc<Inner>,
}

struct Inner {
    /// Bạn bè.
    users: RefCell<Vec<User>>,
    groups: RefCell<Vec<Group>>,
    threads: RefCell<Vec<Thread>>,
    requests: RefCell<Vec<FriendRequest>>,
    /// Người mình đã gửi lời mời (đang chờ).
    sent_requests: RefCell<Vec<String>>,
    settings: RefCell<Settings>,
    cache_bytes: Cell<u64>,
    open: RefCell<Option<String>>,
    senders: RefCell<Vec<UnboundedSender<AppEvent>>>,
    logged_in: Cell<bool>,
    seq: Cell<u64>,
    qr_attempts: Cell<u32>,
    /// Hash của URL lúc khởi động (cờ dev).
    flags: RefCell<String>,
}

impl Default for MockBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl MockBackend {
    pub fn new() -> Self {
        let seed = data::seed(now());
        Self {
            inner: Rc::new(Inner {
                users: RefCell::new(seed.users),
                groups: RefCell::new(seed.groups),
                threads: RefCell::new(seed.threads),
                requests: RefCell::new(data::friend_requests(now())),
                sent_requests: RefCell::new(Vec::new()),
                settings: RefCell::new(Settings::default()),
                cache_bytes: Cell::new(DB_BYTES + MEDIA_CACHE_BYTES),
                open: RefCell::new(None),
                senders: RefCell::new(Vec::new()),
                logged_in: Cell::new(false),
                seq: Cell::new(0),
                qr_attempts: Cell::new(0),
                flags: RefCell::new(String::new()),
            }),
        }
    }
}

impl Inner {
    fn emit(&self, ev: AppEvent) {
        self.senders
            .borrow_mut()
            .retain(|s| s.unbounded_send(ev.clone()).is_ok());
    }

    fn next(&self) -> u64 {
        let n = self.seq.get() + 1;
        self.seq.set(n);
        n
    }

    fn flag(&self, f: &str) -> bool {
        self.flags.borrow().contains(f)
    }

    fn with_msg<R>(&self, thread: &str, id: &str, f: impl FnOnce(&mut Message) -> R) -> Option<R> {
        let mut threads = self.threads.borrow_mut();
        let t = threads.iter_mut().find(|t| t.conv.id == thread)?;
        t.msgs.iter_mut().find(|m| m.id == id).map(f)
    }

    fn push(&self, msg: Message) {
        let is_open = self.open.borrow().as_deref() == Some(msg.thread_id.as_str());
        let mut threads = self.threads.borrow_mut();
        if let Some(t) = threads.iter_mut().find(|t| t.conv.id == msg.thread_id) {
            if !msg.is_self && !is_open {
                t.conv.unread_count += 1;
            }
            t.msgs.push(msg);
        }
    }

    fn user(&self, id: &str) -> Option<User> {
        self.users
            .borrow()
            .iter()
            .find(|u| u.id == id)
            .cloned()
            .or_else(|| data::stranger(id))
    }

    fn is_friend(&self, id: &str) -> bool {
        self.users.borrow().iter().any(|u| u.id == id)
    }

    /// Tạo hội thoại 1-1 rỗng nếu chưa có (nhắn cho bạn / người lạ lần đầu).
    fn ensure_user_thread(&self, user_id: &str) {
        if self.threads.borrow().iter().any(|t| t.conv.id == user_id) {
            return;
        }
        let Some(u) = self.user(user_id) else {
            return;
        };
        self.threads.borrow_mut().push(Thread {
            conv: Conversation {
                id: u.id,
                kind: ThreadKind::User,
                title: u.display_name,
                avatar_url: u.avatar_url,
                last_message: None,
                unread_count: 0,
                pinned: false,
                muted: false,
                last_activity: None,
            },
            msgs: Vec::new(),
        });
    }

    /// Tin hệ thống (tạo nhóm, đổi tên, thêm/xoá thành viên...) — hiện giữa khung chat.
    fn system_msg(&self, thread_id: &str, kind: ThreadKind, text: String) {
        let n = self.next();
        let msg = Message {
            id: format!("s{n}"),
            client_id: format!("cs{n}"),
            thread_id: thread_id.to_string(),
            thread_kind: kind,
            sender_id: ME.into(),
            sender_name: Some(ME_NAME.into()),
            is_self: true,
            content: Content::Unsupported {
                kind: "system".into(),
                summary: text,
            },
            quote: None,
            mentions: Vec::new(),
            reactions: Vec::new(),
            recalled: false,
            status: SendStatus::Sent,
            sent_at: now(),
        };
        self.push(msg.clone());
        self.emit(AppEvent::MessageUpserted(Box::new(msg)));
    }

    fn names(&self, ids: &[String]) -> String {
        ids.iter()
            .map(|id| data::name_of(id).unwrap_or_else(|| id.clone()))
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Sửa một nhóm (lỗi nếu không có), rồi báo danh bạ + danh sách hội thoại đổi.
    fn with_group<R>(&self, id: &str, f: impl FnOnce(&mut Group) -> BResult<R>) -> BResult<R> {
        let r = {
            let mut groups = self.groups.borrow_mut();
            let g = groups
                .iter_mut()
                .find(|g| g.id == id)
                .ok_or_else(|| "Bạn không còn ở trong nhóm này".to_string())?;
            f(g)?
        };
        Ok(r)
    }

    fn contacts_changed(&self) {
        self.emit(AppEvent::ContactsChanged);
        self.emit(AppEvent::ConversationsChanged);
    }

    fn persist_settings(&self) {
        let s = self.settings.borrow();
        let theme = match s.theme {
            Theme::System => "system",
            Theme::Light => "light",
            Theme::Dark => "dark",
        };
        let b = |v: bool| if v { '1' } else { '0' };
        let raw = format!(
            "{theme};{}{}{}{}",
            b(s.notifications),
            b(s.notification_preview),
            b(s.sound),
            b(s.enter_to_send)
        );
        let _ = document::eval(&format!(
            "localStorage.setItem('{SETTINGS_KEY}', {});",
            crate::util::js_str(&raw)
        ));
    }

    fn set_logged_in(&self, v: bool) {
        self.logged_in.set(v);
        let js = if v {
            format!("localStorage.setItem('{SESSION_KEY}', '1');")
        } else {
            format!("localStorage.removeItem('{SESSION_KEY}');")
        };
        let _ = document::eval(&js);
    }

    /// Giả lập kết nối realtime sau khi vào app.
    async fn go_online(self: Rc<Self>) {
        self.emit(AppEvent::Connection(ConnectionState::Connecting));
        self.emit(AppEvent::SyncStarted);
        sleep(700).await;
        self.emit(AppEvent::Connection(ConnectionState::Online));
        self.emit(AppEvent::SyncFinished);
        if self.flag("kicked") {
            sleep(1500).await;
            self.emit(AppEvent::Connection(ConnectionState::Kicked));
        } else if self.flag("offline-hard") {
            sleep(1500).await;
            self.emit(AppEvent::Connection(ConnectionState::Offline {
                retry_in: None,
            }));
        } else if self.flag("offline") {
            sleep(1500).await;
            self.emit(AppEvent::Connection(ConnectionState::Offline {
                retry_in: Some(Duration::from_secs(8)),
            }));
        }
    }

    fn find_msg(&self, id: &str) -> Option<Message> {
        let threads = self.threads.borrow();
        threads
            .iter()
            .flat_map(|t| t.msgs.iter())
            .find(|m| m.id == id)
            .cloned()
    }

    /// Gửi tin chữ (giả): tin "đang gửi" → ~0,45 s → xác nhận (hoặc lỗi nếu `may_fail` và có `/loi`).
    async fn send(
        self: Rc<Self>,
        thread_id: String,
        kind: ThreadKind,
        text: String,
        quote: Option<QuotePreview>,
        mentions: Vec<Mention>,
        may_fail: bool,
    ) -> BResult<Message> {
        let pending = self.push_pending(
            &thread_id,
            kind,
            Content::Text { text: text.clone() },
            quote,
            mentions,
        );
        sleep(450).await;

        if may_fail && text.contains("/loi") {
            self.fail(&pending);
            return Err("Không gửi được tin nhắn (giả lập lỗi mạng)".into());
        }
        let sent = self.confirm(&pending)?;
        spawn_forever(self.clone().auto_reply(thread_id, kind, text));
        Ok(sent)
    }

    /// Thêm tin "đang gửi" của mình và báo cho giao diện.
    fn push_pending(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        content: Content,
        quote: Option<QuotePreview>,
        mentions: Vec<Mention>,
    ) -> Message {
        if kind == ThreadKind::User {
            self.ensure_user_thread(thread_id);
        }
        let n = self.next();
        let pending = Message {
            id: format!("local-{n}"),
            client_id: format!("cl{n}"),
            thread_id: thread_id.to_string(),
            thread_kind: kind,
            sender_id: ME.into(),
            sender_name: Some(ME_NAME.into()),
            is_self: true,
            content,
            quote,
            mentions,
            reactions: Vec::new(),
            recalled: false,
            status: SendStatus::Pending,
            sent_at: now(),
        };
        self.push(pending.clone());
        self.emit(AppEvent::MessageUpserted(Box::new(pending.clone())));
        self.emit(AppEvent::ConversationsChanged);
        pending
    }

    /// Tin "đang gửi" → lỗi.
    fn fail(&self, pending: &Message) {
        let failed = self.with_msg(&pending.thread_id, &pending.id, |m| {
            m.status = SendStatus::Failed;
            m.clone()
        });
        if let Some(m) = failed {
            self.emit(AppEvent::MessageUpserted(Box::new(m)));
        }
    }

    /// Tin "đang gửi" → đã gửi (đổi sang id "máy chủ").
    fn confirm(&self, pending: &Message) -> BResult<Message> {
        let server_id = pending.id.replace("local-", "m");
        let sent = self
            .with_msg(&pending.thread_id, &pending.id, |m| {
                m.id = server_id;
                m.status = SendStatus::Sent;
                m.clone()
            })
            .ok_or_else(|| "Hội thoại không tồn tại".to_string())?;
        self.emit(AppEvent::MessageConfirmed {
            thread_id: pending.thread_id.clone(),
            local_id: pending.id.clone(),
            message: Box::new(sent.clone()),
        });
        Ok(sent)
    }

    /// "Người kia" đang soạn rồi trả lời.
    async fn auto_reply(self: Rc<Self>, thread_id: String, kind: ThreadKind, text: String) {
        let n = self.next();
        let from = match kind {
            ThreadKind::User => thread_id.clone(),
            ThreadKind::Group => {
                let members: Vec<String> = self
                    .groups
                    .borrow()
                    .iter()
                    .find(|g| g.id == thread_id)
                    .map(|g| g.member_ids.iter().filter(|m| *m != ME).cloned().collect())
                    .unwrap_or_default();
                match members.get(n as usize % members.len().max(1)) {
                    Some(m) => m.clone(),
                    None => return,
                }
            }
        };
        sleep(900).await;
        self.emit(AppEvent::Typing {
            thread_id: thread_id.clone(),
            user_id: from.clone(),
        });
        sleep(2200).await;
        let msg = Message {
            id: format!("r{n}"),
            client_id: format!("cr{n}"),
            thread_id: thread_id.clone(),
            thread_kind: kind,
            sender_name: data::name_of(&from),
            sender_id: from,
            is_self: false,
            content: Content::Text {
                text: data::auto_reply(&text, n).into(),
            },
            quote: None,
            mentions: Vec::new(),
            reactions: Vec::new(),
            recalled: false,
            status: SendStatus::Sent,
            sent_at: now(),
        };
        self.push(msg.clone());
        self.emit(AppEvent::MessageUpserted(Box::new(msg)));
        self.emit(AppEvent::ConversationsChanged);
    }
}

impl Backend for MockBackend {
    fn events(&self) -> UnboundedReceiver<AppEvent> {
        let (tx, rx) = futures_channel::mpsc::unbounded();
        self.inner.senders.borrow_mut().push(tx);
        rx
    }

    fn restore(&self) -> BoxFut<'_, BResult<bool>> {
        let inner = self.inner.clone();
        Box::pin(async move {
            let env = document::eval(&format!(
                "return [location.hash || '', localStorage.getItem('{SESSION_KEY}') || '', \
                 localStorage.getItem('{SETTINGS_KEY}') || ''];"
            ))
            .join::<Vec<String>>()
            .await
            .unwrap_or_default();
            let hash = env.first().cloned().unwrap_or_default();
            let saved = env.get(1).is_some_and(|s| s == "1");
            *inner.flags.borrow_mut() = hash;
            if let Some(s) = env.get(2).and_then(|raw| parse_settings(raw)) {
                *inner.settings.borrow_mut() = s;
            }
            sleep(600).await; // để thấy màn chờ
            let ok = saved || inner.flag("logged-in");
            if ok {
                inner.logged_in.set(true);
                spawn_forever(inner.clone().go_online());
            }
            Ok(ok)
        })
    }

    fn login_qr(&self, mut on_status: Box<dyn FnMut(QrStatus)>) -> BoxFut<'_, Result<(), QrError>> {
        let inner = self.inner.clone();
        Box::pin(async move {
            let attempt = inner.qr_attempts.get() + 1;
            inner.qr_attempts.set(attempt);
            sleep(400).await;
            on_status(QrStatus::Image(qr::fake_qr_png(attempt)));
            if inner.flag("qr-error") && attempt == 1 {
                sleep(800).await;
                return Err(QrError::Other(
                    "Không kết nối được máy chủ Zalo. Kiểm tra mạng rồi thử lại.".into(),
                ));
            }
            if inner.flag("qr-wait") {
                loop {
                    sleep(60_000).await;
                }
            }
            if inner.flag("qr-expired") && attempt == 1 {
                sleep(1500).await;
                return Err(QrError::Expired);
            }
            sleep(3000).await;
            on_status(QrStatus::Scanned {
                name: ME_NAME.into(),
            });
            if inner.flag("qr-scanned") {
                loop {
                    sleep(60_000).await;
                }
            }
            if inner.flag("qr-declined") && attempt == 1 {
                sleep(1500).await;
                return Err(QrError::Declined);
            }
            sleep(2500).await;
            on_status(QrStatus::Confirmed);
            sleep(800).await;
            inner.set_logged_in(true);
            spawn_forever(inner.clone().go_online());
            Ok(())
        })
    }

    fn logout(&self, _wipe_data: bool) -> BoxFut<'_, BResult<()>> {
        let inner = self.inner.clone();
        Box::pin(async move {
            sleep(300).await;
            inner.set_logged_in(false);
            inner.open.borrow_mut().take();
            inner.emit(AppEvent::LoggedOut);
            Ok(())
        })
    }

    fn own_id(&self) -> Option<String> {
        self.inner.logged_in.get().then(|| ME.to_string())
    }

    fn conversations(&self) -> BResult<Vec<Conversation>> {
        let threads = self.inner.threads.borrow();
        let mut v: Vec<Conversation> = threads
            .iter()
            .map(|t| {
                let mut c = t.conv.clone();
                c.last_message = t.msgs.last().cloned();
                c.last_activity = c.last_message.as_ref().map(|m| m.sent_at);
                c
            })
            .collect();
        v.sort_by(|a, b| {
            b.pinned
                .cmp(&a.pinned)
                .then(b.last_activity.cmp(&a.last_activity))
        });
        Ok(v)
    }

    fn messages(
        &self,
        thread_id: &str,
        before: Option<&Cursor>,
        limit: usize,
    ) -> BResult<Vec<Message>> {
        let threads = self.inner.threads.borrow();
        let Some(t) = threads.iter().find(|t| t.conv.id == thread_id) else {
            return Ok(Vec::new());
        };
        let end = match before {
            None => t.msgs.len(),
            Some(c) => t
                .msgs
                .iter()
                .position(|m| m.id == c.id)
                .unwrap_or_else(|| t.msgs.partition_point(|m| m.sent_at < c.sent_at)),
        };
        Ok(t.msgs[end.saturating_sub(limit)..end].to_vec())
    }

    fn user(&self, id: &str) -> Option<User> {
        if id == ME {
            return Some(User {
                id: ME.into(),
                display_name: ME_NAME.into(),
                avatar_url: None,
                phone: Some("0900 000 000".into()),
                is_friend: false,
            });
        }
        self.inner.user(id)
    }

    fn friends(&self) -> BResult<Vec<User>> {
        Ok(self.inner.users.borrow().clone())
    }

    fn groups(&self) -> BResult<Vec<Group>> {
        Ok(self.inner.groups.borrow().clone())
    }

    fn search(&self, query: &str, limit: usize) -> BResult<Vec<Message>> {
        let q = fold(query.trim());
        if q.is_empty() {
            return Ok(Vec::new());
        }
        let threads = self.inner.threads.borrow();
        let mut hits: Vec<Message> = threads
            .iter()
            .flat_map(|t| t.msgs.iter())
            .filter(|m| !m.recalled && fold(haystack(m)).contains(&q))
            .cloned()
            .collect();
        hits.sort_by_key(|m| std::cmp::Reverse(m.sent_at));
        hits.truncate(limit);
        Ok(hits)
    }

    fn set_open_thread(&self, thread_id: Option<&str>) {
        *self.inner.open.borrow_mut() = thread_id.map(str::to_string);
        if let Some(id) = thread_id {
            let changed = {
                let mut threads = self.inner.threads.borrow_mut();
                match threads.iter_mut().find(|t| t.conv.id == id) {
                    Some(t) if t.conv.unread_count > 0 => {
                        t.conv.unread_count = 0;
                        true
                    }
                    _ => false,
                }
            };
            if changed {
                self.inner.emit(AppEvent::ConversationsChanged);
            }
        }
    }

    fn send_text(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        text: &str,
        quote: Option<Message>,
    ) -> BoxFut<'_, BResult<Message>> {
        self.send_message(thread_id, kind, text, quote, Vec::new())
    }

    fn react(&self, msg: Message, emoji: &str) -> BoxFut<'_, BResult<()>> {
        let inner = self.inner.clone();
        let emoji = emoji.to_string();
        Box::pin(async move {
            inner
                .with_msg(&msg.thread_id, &msg.id, |m| {
                    match m.reactions.iter_mut().find(|r| r.emoji == emoji) {
                        Some(r) => {
                            if let Some(i) = r.user_ids.iter().position(|u| u == ME) {
                                r.user_ids.remove(i);
                            } else {
                                r.user_ids.push(ME.into());
                            }
                        }
                        None => m.reactions.push(Reaction {
                            emoji: emoji.clone(),
                            user_ids: vec![ME.into()],
                        }),
                    }
                    m.reactions.retain(|r| !r.user_ids.is_empty());
                })
                .ok_or_else(|| "Không tìm thấy tin nhắn".to_string())?;
            inner.emit(AppEvent::ReactionsChanged {
                thread_id: msg.thread_id,
                message_id: msg.id,
            });
            Ok(())
        })
    }

    fn recall(&self, msg: Message) -> BoxFut<'_, BResult<()>> {
        let inner = self.inner.clone();
        Box::pin(async move {
            inner
                .with_msg(&msg.thread_id, &msg.id, |m| m.recalled = true)
                .ok_or_else(|| "Không tìm thấy tin nhắn".to_string())?;
            inner.emit(AppEvent::MessageRecalled {
                thread_id: msg.thread_id,
                message_id: msg.id,
            });
            inner.emit(AppEvent::ConversationsChanged);
            Ok(())
        })
    }

    fn delete_for_me(&self, msg: Message) -> BoxFut<'_, BResult<()>> {
        let inner = self.inner.clone();
        Box::pin(async move {
            {
                let mut threads = inner.threads.borrow_mut();
                if let Some(t) = threads.iter_mut().find(|t| t.conv.id == msg.thread_id) {
                    t.msgs.retain(|m| m.id != msg.id);
                }
            }
            inner.emit(AppEvent::MessageDeleted {
                thread_id: msg.thread_id,
                message_id: msg.id,
            });
            inner.emit(AppEvent::ConversationsChanged);
            Ok(())
        })
    }

    fn send_typing(&self, _thread_id: &str, _kind: ThreadKind) -> BoxFut<'_, BResult<()>> {
        Box::pin(async { Ok(()) })
    }

    fn set_pinned(
        &self,
        thread_id: &str,
        _kind: ThreadKind,
        pinned: bool,
    ) -> BoxFut<'_, BResult<()>> {
        let inner = self.inner.clone();
        let thread_id = thread_id.to_string();
        Box::pin(async move {
            {
                let mut threads = inner.threads.borrow_mut();
                if let Some(t) = threads.iter_mut().find(|t| t.conv.id == thread_id) {
                    t.conv.pinned = pinned;
                }
            }
            inner.emit(AppEvent::ConversationsChanged);
            Ok(())
        })
    }

    fn send_message(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        text: &str,
        quote: Option<Message>,
        mentions: Vec<Mention>,
    ) -> BoxFut<'_, BResult<Message>> {
        let mentions = if kind == ThreadKind::Group {
            mentions
        } else {
            Vec::new()
        };
        Box::pin(self.inner.clone().send(
            thread_id.to_string(),
            kind,
            text.to_string(),
            quote.as_ref().map(data::quote_of),
            mentions,
            true,
        ))
    }

    fn message(&self, message_id: &str) -> Option<Message> {
        self.inner.find_msg(message_id)
    }

    fn reconnect(&self) -> BResult<()> {
        let inner = self.inner.clone();
        inner.emit(AppEvent::Connection(ConnectionState::Connecting));
        spawn_forever(async move {
            sleep(900).await;
            inner.emit(AppEvent::Connection(ConnectionState::Online));
        });
        Ok(())
    }

    fn set_muted(
        &self,
        thread_id: &str,
        _kind: ThreadKind,
        muted: bool,
    ) -> BoxFut<'_, BResult<()>> {
        let inner = self.inner.clone();
        let thread_id = thread_id.to_string();
        Box::pin(async move {
            sleep(150).await;
            {
                let mut threads = inner.threads.borrow_mut();
                let t = threads
                    .iter_mut()
                    .find(|t| t.conv.id == thread_id)
                    .ok_or_else(|| "Hội thoại không tồn tại".to_string())?;
                t.conv.muted = muted;
            }
            inner.emit(AppEvent::ConversationsChanged);
            Ok(())
        })
    }

    fn mark_seen(&self, thread_id: &str) -> BoxFut<'_, BResult<()>> {
        let inner = self.inner.clone();
        let thread_id = thread_id.to_string();
        Box::pin(async move {
            let changed = {
                let mut threads = inner.threads.borrow_mut();
                match threads.iter_mut().find(|t| t.conv.id == thread_id) {
                    Some(t) if t.conv.unread_count > 0 => {
                        t.conv.unread_count = 0;
                        true
                    }
                    _ => false,
                }
            };
            // Đếm số lần gọi để e2e kiểm tra không gọi dồn dập.
            let _ = document::eval(&format!(
                "const s = (window.__nhanSeen = window.__nhanSeen || {{}}); \
                 s['{thread_id}'] = (s['{thread_id}'] || 0) + 1;"
            ));
            if changed {
                inner.emit(AppEvent::ConversationsChanged);
            }
            Ok(())
        })
    }

    fn resend(&self, failed: Message) -> BoxFut<'_, BResult<Message>> {
        let inner = self.inner.clone();
        Box::pin(async move {
            if failed.status != SendStatus::Failed {
                return Err("Chỉ gửi lại được tin bị lỗi".into());
            }
            let Content::Text { text } = failed.content.clone() else {
                return Err("Chỉ gửi lại được tin chữ".into());
            };
            {
                let mut threads = inner.threads.borrow_mut();
                if let Some(t) = threads.iter_mut().find(|t| t.conv.id == failed.thread_id) {
                    t.msgs.retain(|m| m.id != failed.id);
                }
            }
            inner.emit(AppEvent::MessageDeleted {
                thread_id: failed.thread_id.clone(),
                message_id: failed.id.clone(),
            });
            inner
                .send(
                    failed.thread_id,
                    failed.thread_kind,
                    text,
                    failed.quote,
                    failed.mentions,
                    false,
                )
                .await
        })
    }

    fn send_files(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        files: Vec<OutgoingFile>,
    ) -> BoxFut<'_, BResult<Vec<Message>>> {
        let inner = self.inner.clone();
        let thread_id = thread_id.to_string();
        Box::pin(async move {
            if files.is_empty() {
                return Ok(Vec::new());
            }
            if let Some(f) = files.iter().find(|f| f.bytes.len() > MAX_FILE_BYTES) {
                return Err(format!("Tệp “{}” vượt quá 100 MB", f.name));
            }
            // Mỗi tệp một tin, hiện ngay bản "đang gửi" của tất cả.
            let pending: Vec<(Message, &OutgoingFile)> = files
                .iter()
                .map(|f| {
                    // Giống Core: bản "đang gửi" đầu tiên chưa có URL.
                    let content = file_content(f, false);
                    (
                        inner.push_pending(&thread_id, kind, content, None, Vec::new()),
                        f,
                    )
                })
                .collect();
            let mut sent = Vec::new();
            let mut failed = Vec::new();
            for (msg, f) in pending {
                // "Tải lên" lâu hơn với tệp lớn.
                let ms = 700 + (f.bytes.len() / (256 * 1024)).min(2000) as u32;
                sleep(ms).await;
                if fold(&f.name).contains("loi") {
                    inner.fail(&msg);
                    failed.push(f.name.clone());
                    continue;
                }
                // Tải lên xong: phát lại tin (cùng id cục bộ) với URL thật, rồi mới xác nhận.
                let uploaded = inner.with_msg(&msg.thread_id, &msg.id, |m| {
                    m.content = file_content(f, true);
                    m.clone()
                });
                if let Some(m) = uploaded {
                    inner.emit(AppEvent::MessageUpserted(Box::new(m)));
                }
                sleep(250).await;
                sent.push(inner.confirm(&msg)?);
            }
            inner.emit(AppEvent::ConversationsChanged);
            match failed.as_slice() {
                [] => Ok(sent),
                [one] => Err(format!("Không gửi được “{one}” (giả lập lỗi mạng)")),
                many => Err(format!(
                    "Không gửi được {} tệp (giả lập lỗi mạng)",
                    many.len()
                )),
            }
        })
    }

    fn send_sticker(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        sticker: StickerInfo,
    ) -> BoxFut<'_, BResult<Message>> {
        let inner = self.inner.clone();
        let thread_id = thread_id.to_string();
        Box::pin(async move {
            let content = Content::Sticker {
                id: sticker.id,
                category_id: sticker.category_id,
                url: sticker.url,
            };
            let pending = inner.push_pending(&thread_id, kind, content, None, Vec::new());
            sleep(350).await;
            let sent = inner.confirm(&pending)?;
            inner.emit(AppEvent::ConversationsChanged);
            Ok(sent)
        })
    }

    fn search_stickers(&self, keyword: &str) -> BoxFut<'_, BResult<Vec<StickerInfo>>> {
        let keyword = keyword.to_string();
        Box::pin(async move {
            sleep(200).await; // giả lập mạng
            Ok(stickers::search(&keyword))
        })
    }

    // ------------------------------------------------------------ Phase 6

    fn find_user(&self, phone: &str) -> BoxFut<'_, BResult<Option<FoundUser>>> {
        let inner = self.inner.clone();
        let digits: String = phone.chars().filter(char::is_ascii_digit).collect();
        Box::pin(async move {
            // +84 / 84xxxxxxxxx → 0xxxxxxxxx
            let local = match digits.strip_prefix("84") {
                Some(rest) if digits.len() == 11 => format!("0{rest}"),
                _ => digits,
            };
            if local.len() < 9 {
                return Err("Số điện thoại không hợp lệ".into());
            }
            sleep(500).await; // giả lập mạng
            let id = match local.as_str() {
                data::PHONE_STRANGER => data::STRANGER_ID,
                data::PHONE_FRIEND => data::FRIEND_BY_PHONE_ID,
                _ => return Ok(None),
            };
            Ok(inner.user(id).map(|user| FoundUser {
                is_friend: inner.is_friend(id),
                request_sent: inner.sent_requests.borrow().iter().any(|s| s == id),
                user,
            }))
        })
    }

    fn send_friend_request(&self, user_id: &str, message: &str) -> BoxFut<'_, BResult<()>> {
        let inner = self.inner.clone();
        let (user_id, empty) = (user_id.to_string(), message.trim().is_empty());
        Box::pin(async move {
            sleep(400).await;
            if empty {
                return Err("Hãy nhập lời nhắn kèm lời mời".into());
            }
            if inner.is_friend(&user_id) {
                return Err("Hai bạn đã là bạn bè".into());
            }
            let mut sent = inner.sent_requests.borrow_mut();
            if !sent.contains(&user_id) {
                sent.push(user_id);
            }
            Ok(())
        })
    }

    fn accept_friend_request(&self, user_id: &str) -> BoxFut<'_, BResult<()>> {
        let inner = self.inner.clone();
        let user_id = user_id.to_string();
        Box::pin(async move {
            sleep(350).await;
            let req = {
                let mut reqs = inner.requests.borrow_mut();
                let i = reqs
                    .iter()
                    .position(|r| r.user.id == user_id)
                    .ok_or_else(|| "Lời mời không còn hiệu lực".to_string())?;
                reqs.remove(i)
            };
            let name = req.user.display_name.clone();
            inner.users.borrow_mut().push(User {
                is_friend: true,
                ..req.user
            });
            inner.ensure_user_thread(&user_id);
            inner.system_msg(
                &user_id,
                ThreadKind::User,
                format!("Bạn và {name} đã trở thành bạn bè"),
            );
            inner.contacts_changed();
            Ok(())
        })
    }

    fn friend_requests(&self) -> Vec<FriendRequest> {
        self.inner.requests.borrow().clone()
    }

    fn group(&self, group_id: &str) -> Option<Group> {
        self.inner
            .groups
            .borrow()
            .iter()
            .find(|g| g.id == group_id)
            .cloned()
    }

    fn create_group(
        &self,
        name: Option<String>,
        member_ids: Vec<String>,
    ) -> BoxFut<'_, BResult<String>> {
        let inner = self.inner.clone();
        Box::pin(async move {
            let mut members: Vec<String> = Vec::new();
            for id in member_ids {
                if id != ME && !members.contains(&id) {
                    members.push(id);
                }
            }
            if members.len() < 2 {
                return Err("Cần chọn ít nhất 2 người bạn để tạo nhóm".into());
            }
            if let Some(id) = members.iter().find(|id| !inner.is_friend(id)) {
                return Err(format!(
                    "{} chưa là bạn bè",
                    inner.names(std::slice::from_ref(id))
                ));
            }
            sleep(600).await;
            let n = inner.next();
            let id = format!("95{n:03}");
            let title = name
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| {
                    let mut all = vec![ME.to_string()];
                    all.extend(members.iter().take(2).cloned());
                    inner.names(&all)
                });
            let mut member_ids = vec![ME.to_string()];
            member_ids.extend(members.iter().cloned());
            inner.groups.borrow_mut().push(Group {
                id: id.clone(),
                name: title.clone(),
                avatar_url: None,
                creator_id: Some(ME.into()),
                admin_ids: vec![ME.into()],
                member_count: member_ids.len() as u32,
                member_ids,
                settings: None,
            });
            inner.threads.borrow_mut().push(Thread {
                conv: Conversation {
                    id: id.clone(),
                    kind: ThreadKind::Group,
                    title,
                    avatar_url: None,
                    last_message: None,
                    unread_count: 0,
                    pinned: false,
                    muted: false,
                    last_activity: None,
                },
                msgs: Vec::new(),
            });
            inner.system_msg(
                &id,
                ThreadKind::Group,
                format!("Bạn đã tạo nhóm với {}", inner.names(&members)),
            );
            inner.contacts_changed();
            Ok(id)
        })
    }

    fn add_group_members(&self, group_id: &str, user_ids: Vec<String>) -> BoxFut<'_, BResult<()>> {
        let inner = self.inner.clone();
        let group_id = group_id.to_string();
        Box::pin(async move {
            sleep(400).await;
            let added = inner.with_group(&group_id, |g| {
                let new: Vec<String> = user_ids
                    .into_iter()
                    .filter(|id| !g.member_ids.contains(id))
                    .collect();
                if new.is_empty() {
                    return Err("Những người này đã ở trong nhóm".into());
                }
                g.member_ids.extend(new.iter().cloned());
                g.member_count += new.len() as u32;
                Ok(new)
            })?;
            inner.system_msg(
                &group_id,
                ThreadKind::Group,
                format!("Bạn đã thêm {} vào nhóm", inner.names(&added)),
            );
            inner.contacts_changed();
            Ok(())
        })
    }

    fn remove_group_member(&self, group_id: &str, user_id: &str) -> BoxFut<'_, BResult<()>> {
        let inner = self.inner.clone();
        let (group_id, user_id) = (group_id.to_string(), user_id.to_string());
        Box::pin(async move {
            if user_id == ME {
                return Err("Dùng “Rời nhóm” để tự rời khỏi nhóm".into());
            }
            sleep(400).await;
            inner.with_group(&group_id, |g| {
                let i = g
                    .member_ids
                    .iter()
                    .position(|m| *m == user_id)
                    .ok_or_else(|| "Người này không còn trong nhóm".to_string())?;
                g.member_ids.remove(i);
                g.admin_ids.retain(|a| *a != user_id);
                g.member_count = g.member_count.saturating_sub(1);
                Ok(())
            })?;
            inner.system_msg(
                &group_id,
                ThreadKind::Group,
                format!("Bạn đã xoá {} khỏi nhóm", inner.names(&[user_id])),
            );
            inner.contacts_changed();
            Ok(())
        })
    }

    fn rename_group(&self, group_id: &str, name: &str) -> BoxFut<'_, BResult<()>> {
        let inner = self.inner.clone();
        let (group_id, name) = (group_id.to_string(), name.trim().to_string());
        Box::pin(async move {
            if name.is_empty() {
                return Err("Tên nhóm không được để trống".into());
            }
            sleep(300).await;
            inner.with_group(&group_id, |g| {
                g.name = name.clone();
                Ok(())
            })?;
            if let Some(t) = inner
                .threads
                .borrow_mut()
                .iter_mut()
                .find(|t| t.conv.id == group_id)
            {
                t.conv.title = name.clone();
            }
            inner.system_msg(
                &group_id,
                ThreadKind::Group,
                format!("Bạn đã đổi tên nhóm thành “{name}”"),
            );
            inner.contacts_changed();
            Ok(())
        })
    }

    fn leave_group(&self, group_id: &str) -> BoxFut<'_, BResult<()>> {
        let inner = self.inner.clone();
        let group_id = group_id.to_string();
        Box::pin(async move {
            sleep(400).await;
            let existed = {
                let mut groups = inner.groups.borrow_mut();
                let before = groups.len();
                groups.retain(|g| g.id != group_id);
                groups.len() != before
            };
            if !existed {
                return Err("Bạn không còn ở trong nhóm này".into());
            }
            inner.threads.borrow_mut().retain(|t| t.conv.id != group_id);
            if inner.open.borrow().as_deref() == Some(group_id.as_str()) {
                inner.open.borrow_mut().take();
            }
            inner.contacts_changed();
            Ok(())
        })
    }

    fn search_in(&self, thread_id: &str, query: &str, limit: usize) -> BResult<Vec<Message>> {
        let q = fold(query.trim());
        if q.is_empty() {
            return Ok(Vec::new());
        }
        let threads = self.inner.threads.borrow();
        let Some(t) = threads.iter().find(|t| t.conv.id == thread_id) else {
            return Ok(Vec::new());
        };
        Ok(t.msgs
            .iter()
            .rev()
            .filter(|m| !m.recalled && fold(haystack(m)).contains(&q))
            .take(limit)
            .cloned()
            .collect())
    }

    fn settings(&self) -> Settings {
        self.inner.settings.borrow().clone()
    }

    fn save_settings(&self, settings: Settings) -> BResult<()> {
        *self.inner.settings.borrow_mut() = settings;
        self.inner.persist_settings();
        Ok(())
    }

    fn cache_size(&self) -> u64 {
        self.inner.cache_bytes.get()
    }

    fn clear_cache(&self) -> BoxFut<'_, BResult<()>> {
        let inner = self.inner.clone();
        Box::pin(async move {
            sleep(700).await;
            inner.cache_bytes.set(DB_BYTES);
            Ok(())
        })
    }

    fn forward_text(
        &self,
        msg: Message,
        targets: Vec<String>,
        kind: ThreadKind,
    ) -> BoxFut<'_, BResult<usize>> {
        let inner = self.inner.clone();
        Box::pin(async move {
            let Content::Text { text } = &msg.content else {
                return Err("Hiện chỉ chuyển tiếp được tin chữ".into());
            };
            if targets.is_empty() || targets.len() > MAX_FORWARD {
                return Err(format!("Chọn từ 1 tới {MAX_FORWARD} hội thoại"));
            }
            sleep(500).await;
            let mut ok = 0;
            for target in targets {
                let exists = inner
                    .threads
                    .borrow()
                    .iter()
                    .any(|t| t.conv.id == target && t.conv.kind == kind);
                if !exists {
                    continue;
                }
                let n = inner.next();
                let m = Message {
                    id: format!("f{n}"),
                    client_id: format!("cf{n}"),
                    thread_id: target,
                    thread_kind: kind,
                    sender_id: ME.into(),
                    sender_name: Some(ME_NAME.into()),
                    is_self: true,
                    content: Content::Text { text: text.clone() },
                    quote: None,
                    mentions: Vec::new(),
                    reactions: Vec::new(),
                    recalled: false,
                    status: SendStatus::Sent,
                    sent_at: now(),
                };
                inner.push(m.clone());
                inner.emit(AppEvent::MessageUpserted(Box::new(m)));
                ok += 1;
            }
            inner.emit(AppEvent::ConversationsChanged);
            Ok(ok)
        })
    }
}

/// Phần chữ của tin dùng để tìm kiếm.
fn haystack(m: &Message) -> &str {
    match &m.content {
        Content::Text { text } => text.as_str(),
        Content::Image { caption, .. } | Content::Video { caption, .. } => {
            caption.as_deref().unwrap_or("")
        }
        Content::File { name, .. } => name.as_str(),
        Content::Link { title, url, .. } => title.as_deref().unwrap_or(url),
        _ => "",
    }
}

/// Đọc cài đặt đã lưu: `"<theme>;<4 cờ 0/1>"` (xem `persist_settings`).
fn parse_settings(raw: &str) -> Option<Settings> {
    let (theme, flags) = raw.split_once(';')?;
    let theme = match theme {
        "light" => Theme::Light,
        "dark" => Theme::Dark,
        _ => Theme::System,
    };
    let f: Vec<bool> = flags.chars().map(|c| c == '1').collect();
    if f.len() != 4 {
        return None;
    }
    Some(Settings {
        theme,
        notifications: f[0],
        notification_preview: f[1],
        sound: f[2],
        enter_to_send: f[3],
    })
}

/// Nội dung tin cho một tệp gửi đi: ảnh jpg/png/webp → `Image` (xem bằng `data:` URL), còn lại
/// (kể cả GIF) → `File` — giống Core. `uploaded = false` → URL rỗng (bản "đang gửi" đầu tiên).
fn file_content(f: &OutgoingFile, uploaded: bool) -> Content {
    let mime = f
        .mime
        .clone()
        .filter(|m| !m.is_empty())
        .or_else(|| guess_mime(&f.name).map(str::to_string))
        .unwrap_or_else(|| "application/octet-stream".into());
    let inline = f.bytes.len() <= MAX_INLINE_BYTES;
    let url = if !uploaded {
        String::new()
    } else if inline {
        data_url(&mime, &f.bytes)
    } else {
        format!("https://example.com/files/{}", f.name.replace(' ', "%20"))
    };
    let photo = matches!(mime.as_str(), "image/jpeg" | "image/png" | "image/webp");
    if photo && inline {
        let (width, height) = image_size(&f.bytes).unzip();
        Content::Image {
            url,
            thumb_url: None,
            width,
            height,
            caption: None,
        }
    } else {
        Content::File {
            url,
            name: f.name.clone(),
            size: f.bytes.len() as u64,
        }
    }
}
