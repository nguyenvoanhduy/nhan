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
//! - `#kicked` / `#offline` — sau khi vào app, giả lập bị đá / mất kết nối.
//!
//! Gửi tin chứa `/loi` để giả lập gửi lỗi. Mỗi tin gửi thành công sẽ được "người kia" trả lời
//! (có sự kiện đang soạn tin trước).

#![cfg_attr(feature = "desktop", allow(dead_code))]

mod data;
mod qr;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use dioxus::core::spawn_forever;
use dioxus::prelude::document;
use futures_channel::mpsc::{UnboundedReceiver, UnboundedSender};
use shared::model::{
    Content, Conversation, Group, Message, Reaction, SendStatus, ThreadKind, User,
};

use self::data::{ME, ME_NAME, Thread};
use super::{AppEvent, BResult, Backend, BoxFut, ConnectionState, Cursor, QrError, QrStatus};
use crate::util::{fold, now, sleep};

const SESSION_KEY: &str = "nhan.mock.session";

pub struct MockBackend {
    inner: Rc<Inner>,
}

struct Inner {
    users: Vec<User>,
    groups: Vec<Group>,
    threads: RefCell<Vec<Thread>>,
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
                users: seed.users,
                groups: seed.groups,
                threads: RefCell::new(seed.threads),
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
        } else if self.flag("offline") {
            sleep(1500).await;
            self.emit(AppEvent::Connection(ConnectionState::Offline {
                retry_in: Some(Duration::from_secs(8)),
            }));
        }
    }

    /// "Người kia" đang soạn rồi trả lời.
    async fn auto_reply(self: Rc<Self>, thread_id: String, kind: ThreadKind, text: String) {
        let n = self.next();
        let from = match kind {
            ThreadKind::User => thread_id.clone(),
            ThreadKind::Group => {
                let members: Vec<String> = self
                    .groups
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
                "return [location.hash || '', localStorage.getItem('{SESSION_KEY}') || ''];"
            ))
            .join::<Vec<String>>()
            .await
            .unwrap_or_default();
            let hash = env.first().cloned().unwrap_or_default();
            let saved = env.get(1).is_some_and(|s| s == "1");
            *inner.flags.borrow_mut() = hash;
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
        self.inner.users.iter().find(|u| u.id == id).cloned()
    }

    fn friends(&self) -> BResult<Vec<User>> {
        Ok(self.inner.users.clone())
    }

    fn groups(&self) -> BResult<Vec<Group>> {
        Ok(self.inner.groups.clone())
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
            .filter(|m| !m.recalled)
            .filter(|m| {
                let hay = match &m.content {
                    Content::Text { text } => text.as_str(),
                    Content::Image { caption, .. } | Content::Video { caption, .. } => {
                        caption.as_deref().unwrap_or("")
                    }
                    Content::File { name, .. } => name.as_str(),
                    Content::Link { title, url, .. } => title.as_deref().unwrap_or(url),
                    _ => "",
                };
                fold(hay).contains(&q)
            })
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
        let inner = self.inner.clone();
        let thread_id = thread_id.to_string();
        let text = text.to_string();
        Box::pin(async move {
            let n = inner.next();
            let local_id = format!("local-{n}");
            let pending = Message {
                id: local_id.clone(),
                client_id: format!("cl{n}"),
                thread_id: thread_id.clone(),
                thread_kind: kind,
                sender_id: ME.into(),
                sender_name: Some(ME_NAME.into()),
                is_self: true,
                content: Content::Text { text: text.clone() },
                quote: quote.as_ref().map(data::quote_of),
                mentions: Vec::new(),
                reactions: Vec::new(),
                recalled: false,
                status: SendStatus::Pending,
                sent_at: now(),
            };
            inner.push(pending.clone());
            inner.emit(AppEvent::MessageUpserted(Box::new(pending.clone())));
            inner.emit(AppEvent::ConversationsChanged);
            sleep(450).await;

            if text.contains("/loi") {
                let failed = inner.with_msg(&thread_id, &local_id, |m| {
                    m.status = SendStatus::Failed;
                    m.clone()
                });
                if let Some(m) = failed {
                    inner.emit(AppEvent::MessageUpserted(Box::new(m)));
                }
                return Err("Không gửi được tin nhắn (giả lập lỗi mạng)".into());
            }

            let sent = inner
                .with_msg(&thread_id, &local_id, |m| {
                    m.id = format!("m{n}");
                    m.status = SendStatus::Sent;
                    m.clone()
                })
                .ok_or_else(|| "Hội thoại không tồn tại".to_string())?;
            inner.emit(AppEvent::MessageConfirmed {
                thread_id: thread_id.clone(),
                local_id,
                message: Box::new(sent.clone()),
            });
            spawn_forever(inner.clone().auto_reply(thread_id, kind, text));
            Ok(sent)
        })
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
}
