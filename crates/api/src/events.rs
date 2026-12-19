//! `GET /v1/events`: luồng sự kiện JSON qua WebSocket.
//!
//! Mỗi khung là một object có `type`. Tin nhắn lần đầu thấy trong kết nối này là
//! `message.new`, những lần sau (đổi trạng thái gửi, nội dung...) là `message.updated`. Sự kiện
//! của trò chuyện ẩn bị lọc bỏ.

use std::collections::{HashSet, VecDeque};

use axum::extract::ws::{Message as WsMessage, WebSocket};
use nhan_core::{AppEvent, ConnectionState, Core};
use serde_json::{Value, json};
use tokio::sync::broadcast::error::RecvError;

use crate::API_VERSION;

/// Số id tin nhớ để phân biệt `message.new` / `message.updated`.
const SEEN_CAPACITY: usize = 4_096;

pub(crate) async fn stream(core: Core, mut socket: WebSocket) {
    let mut rx = core.subscribe();
    let mut state = WireState::new(hidden_threads(&core));
    let hello = json!({
        "type": "hello",
        "api_version": API_VERSION,
        "own_id": core.own_id(),
        "online": core.is_online(),
    });
    if send(&mut socket, &hello).await.is_err() {
        return;
    }
    loop {
        tokio::select! {
            ev = rx.recv() => match ev {
                Ok(ev) => {
                    if matches!(ev, AppEvent::ConversationsChanged) {
                        state.hidden = hidden_threads(&core);
                    }
                    let Some(frame) = state.wire_frame(&ev, |id| core.message(id).ok().flatten()) else {
                        continue;
                    };
                    if send(&mut socket, &frame).await.is_err() {
                        return;
                    }
                }
                Err(RecvError::Lagged(n)) => {
                    let frame = json!({"type": "lagged", "skipped": n});
                    if send(&mut socket, &frame).await.is_err() {
                        return;
                    }
                }
                Err(RecvError::Closed) => return,
            },
            incoming = socket.recv() => match incoming {
                // Bot không cần gửi gì; ping/pong do axum lo. Đóng / lỗi → kết thúc.
                Some(Ok(WsMessage::Close(_))) | Some(Err(_)) | None => return,
                Some(Ok(_)) => {}
            },
        }
    }
}

async fn send(socket: &mut WebSocket, v: &Value) -> Result<(), axum::Error> {
    socket.send(WsMessage::Text(v.to_string().into())).await
}

fn hidden_threads(core: &Core) -> HashSet<String> {
    core.conversations()
        .map(|list| {
            list.into_iter()
                .filter(|c| c.flags.hidden)
                .map(|c| c.id)
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) struct WireState {
    hidden: HashSet<String>,
    seen: HashSet<String>,
    order: VecDeque<String>,
}

impl WireState {
    pub(crate) fn new(hidden: HashSet<String>) -> Self {
        Self {
            hidden,
            seen: HashSet::new(),
            order: VecDeque::new(),
        }
    }

    /// `true` nếu lần đầu thấy `id`.
    fn first_sight(&mut self, id: &str) -> bool {
        if self.seen.contains(id) {
            return false;
        }
        self.seen.insert(id.to_owned());
        self.order.push_back(id.to_owned());
        if self.order.len() > SEEN_CAPACITY
            && let Some(old) = self.order.pop_front()
        {
            self.seen.remove(&old);
        }
        true
    }

    /// Sự kiện lõi → khung JSON gửi cho bot (`None` = không gửi).
    pub(crate) fn wire_frame(
        &mut self,
        ev: &AppEvent,
        lookup: impl Fn(&str) -> Option<shared::model::Message>,
    ) -> Option<Value> {
        let hidden = |t: &str| self.hidden.contains(t);
        Some(match ev {
            AppEvent::Connection(state) => {
                let s = match state {
                    ConnectionState::Connecting => "connecting",
                    ConnectionState::Online => "online",
                    ConnectionState::Offline { .. } => "offline",
                    ConnectionState::Kicked => "kicked",
                };
                json!({"type": "connection", "state": s})
            }
            AppEvent::MessageUpserted(m) => {
                if hidden(&m.thread_id) {
                    return None;
                }
                let kind = if self.first_sight(&m.id) {
                    "message.new"
                } else {
                    "message.updated"
                };
                json!({"type": kind, "message": m})
            }
            AppEvent::MessageConfirmed {
                thread_id,
                local_id,
                message,
            } => {
                if hidden(thread_id) {
                    return None;
                }
                // Tin thật đã được báo qua bản "đang gửi" → coi như đã thấy.
                self.first_sight(&message.id);
                json!({"type": "message.confirmed", "thread_id": thread_id, "local_id": local_id, "message": message})
            }
            AppEvent::MessageRecalled {
                thread_id,
                message_id,
            } => {
                if hidden(thread_id) {
                    return None;
                }
                json!({"type": "message.recalled", "thread_id": thread_id, "message_id": message_id})
            }
            AppEvent::MessageDeleted {
                thread_id,
                message_id,
            } => {
                if hidden(thread_id) {
                    return None;
                }
                json!({"type": "message.deleted", "thread_id": thread_id, "message_id": message_id})
            }
            AppEvent::ReactionsChanged {
                thread_id,
                message_id,
            } => {
                if hidden(thread_id) {
                    return None;
                }
                let reactions = lookup(message_id).map(|m| m.reactions).unwrap_or_default();
                json!({"type": "reactions", "thread_id": thread_id, "message_id": message_id, "reactions": reactions})
            }
            AppEvent::Typing { thread_id, user_id } => {
                if hidden(thread_id) {
                    return None;
                }
                json!({"type": "typing", "thread_id": thread_id, "user_id": user_id})
            }
            AppEvent::Seen {
                thread_id,
                message_id,
                user_ids,
            } => {
                if hidden(thread_id) {
                    return None;
                }
                json!({"type": "seen", "thread_id": thread_id, "message_id": message_id, "user_ids": user_ids})
            }
            AppEvent::ConversationsChanged => json!({"type": "conversations.changed"}),
            AppEvent::ContactsChanged => json!({"type": "contacts.changed"}),
            AppEvent::LoggedOut => json!({"type": "logged_out"}),
            AppEvent::SyncStarted
            | AppEvent::SyncFinished
            | AppEvent::MediaCached { .. }
            | AppEvent::GroupChanged { .. }
            | AppEvent::PollChanged { .. }
            | AppEvent::LabelsChanged => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::model::{Content, Message, SendStatus, ThreadKind};

    fn msg(id: &str, thread: &str) -> Message {
        Message {
            id: id.into(),
            client_id: "c".into(),
            thread_id: thread.into(),
            thread_kind: ThreadKind::User,
            sender_id: "alice".into(),
            sender_name: None,
            is_self: false,
            content: Content::Text {
                text: "chào".into(),
            },
            quote: None,
            mentions: vec![],
            reactions: vec![],
            recalled: false,
            status: SendStatus::Sent,
            sent_at: time::OffsetDateTime::UNIX_EPOCH,
            styles: vec![],
            urgency: Default::default(),
            ttl_ms: None,
        }
    }

    #[test]
    fn tin_moi_roi_cap_nhat() {
        let mut st = WireState::new(HashSet::new());
        let ev = AppEvent::MessageUpserted(Box::new(msg("m1", "t1")));
        let a = st.wire_frame(&ev, |_| None).unwrap();
        let b = st.wire_frame(&ev, |_| None).unwrap();
        assert_eq!(a["type"], "message.new");
        assert_eq!(a["message"]["content"]["text"], "chào");
        assert_eq!(b["type"], "message.updated");
    }

    #[test]
    fn loc_tro_chuyen_an() {
        let mut st = WireState::new(HashSet::from(["bimat".to_owned()]));
        let ev = AppEvent::MessageUpserted(Box::new(msg("m1", "bimat")));
        assert!(st.wire_frame(&ev, |_| None).is_none());
        let typing = AppEvent::Typing {
            thread_id: "bimat".into(),
            user_id: "u".into(),
        };
        assert!(st.wire_frame(&typing, |_| None).is_none());
    }

    #[test]
    fn ket_noi_va_bo_qua_su_kien_noi_bo() {
        let mut st = WireState::new(HashSet::new());
        let v = st
            .wire_frame(&AppEvent::Connection(ConnectionState::Kicked), |_| None)
            .unwrap();
        assert_eq!(v, json!({"type": "connection", "state": "kicked"}));
        assert!(st.wire_frame(&AppEvent::SyncStarted, |_| None).is_none());
    }

    #[test]
    fn nho_co_gioi_han() {
        let mut st = WireState::new(HashSet::new());
        for i in 0..(SEEN_CAPACITY + 10) {
            st.first_sight(&format!("m{i}"));
        }
        assert_eq!(st.seen.len(), SEEN_CAPACITY);
        assert!(st.first_sight("m0"));
    }
}
