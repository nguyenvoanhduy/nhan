//! DoD Phase 3: Core + Store tạm + event realtime giả (không mạng, không Zalo).

use std::time::Duration;

use nhan_core::paths::AppPaths;
use nhan_core::ratelimit::RateLimiter;
use nhan_core::session::SessionStore;
use nhan_core::store::Store;
use nhan_core::{AppEvent, ConnectionState, Core};
use serde_json::json;
use tokio::sync::broadcast::Receiver;
use zproto::types::RawMessage;
use zproto::{Event, ThreadType};

/// Core chưa đăng nhập nhưng đã biết uid (giả lập phiên) để áp event.
fn core() -> (Core, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths::at(dir.path());
    let sessions = SessionStore::new(&paths, "nhan-test-core-events");
    let core = Core::with_parts(
        Store::open_in_memory().unwrap(),
        sessions,
        RateLimiter::default(),
    );
    core.set_own_id_for_test("me");
    (core, dir)
}

fn raw(v: serde_json::Value) -> RawMessage {
    serde_json::from_value(v).unwrap()
}

fn drain(rx: &mut Receiver<AppEvent>) -> Vec<AppEvent> {
    let mut out = Vec::new();
    while let Ok(ev) = rx.try_recv() {
        out.push(ev);
    }
    out
}

#[tokio::test]
async fn incoming_message_then_recall_then_reaction() {
    let (core, _d) = core();
    let mut rx = core.subscribe();

    let msg = raw(json!({
        "msgId": "100", "cliMsgId": "900", "msgType": "webchat", "uidFrom": "alice",
        "idTo": "0", "dName": "Alice", "ts": "1700000000000", "content": "Xin chào Nhắn"
    }));
    core.handle_event(&Event::Message {
        thread_type: ThreadType::User,
        msg: msg.clone(),
    })
    .await;
    // Trùng (Zalo gửi lại) → không nhân đôi.
    core.handle_event(&Event::Message {
        thread_type: ThreadType::User,
        msg,
    })
    .await;

    let convs = core.conversations().unwrap();
    assert_eq!(convs.len(), 1);
    assert_eq!(convs[0].id, "alice");
    assert_eq!(convs[0].unread_count, 1);
    assert_eq!(core.messages("alice", None, 50).unwrap().len(), 1);
    assert_eq!(core.search("xin chao", 10).unwrap().len(), 1);
    let evs = drain(&mut rx);
    assert_eq!(
        evs.iter()
            .filter(|e| matches!(e, AppEvent::MessageUpserted(_)))
            .count(),
        1
    );

    // Mở hội thoại → đã đọc; tin tiếp theo không tăng chưa đọc.
    core.set_open_thread(Some("alice")).unwrap();
    core.handle_event(&Event::Message {
        thread_type: ThreadType::User,
        msg: raw(json!({
            "msgId": "101", "cliMsgId": "901", "msgType": "webchat", "uidFrom": "alice",
            "idTo": "0", "ts": "1700000001000", "content": "tin 2"
        })),
    })
    .await;
    assert_eq!(core.conversations().unwrap()[0].unread_count, 0);

    // Thu hồi tin 100.
    core.handle_event(&Event::Message {
        thread_type: ThreadType::User,
        msg: raw(json!({
            "msgId": "102", "uidFrom": "alice", "idTo": "0", "msgType": "chat.undo",
            "ts": "1700000002000",
            "content": {"globalMsgId": "100", "cliMsgId": "900", "deleteMsg": 1,
                        "srcId": "alice", "destId": "0"}
        })),
    })
    .await;
    let m = core
        .with_store(|s| s.message("100"))
        .unwrap()
        .expect("tin 100");
    assert!(m.recalled);
    assert!(core.search("xin chao", 10).unwrap().is_empty());
    assert!(drain(&mut rx).iter().any(|e| matches!(
        e,
        AppEvent::MessageRecalled { message_id, .. } if message_id == "100"
    )));
}

#[tokio::test]
async fn own_message_from_other_device_and_connection_events() {
    let (core, _d) = core();
    let mut rx = core.subscribe();
    // Tin mình gửi từ điện thoại (uidFrom "0").
    core.handle_event(&Event::Message {
        thread_type: ThreadType::User,
        msg: raw(json!({
            "msgId": "200", "cliMsgId": "950", "msgType": "webchat", "uidFrom": "0",
            "idTo": "bob", "ts": "1700000000000", "content": "gửi từ điện thoại"
        })),
    })
    .await;
    let conv = &core.conversations().unwrap()[0];
    assert_eq!(conv.id, "bob");
    assert_eq!(conv.unread_count, 0);
    let last = conv.last_message.as_ref().unwrap();
    assert!(last.is_self);
    assert_eq!(last.sender_id, "me");

    core.handle_event(&Event::Connected).await;
    core.handle_event(&Event::Disconnected {
        code: 1006,
        reason: String::new(),
        retry_in: Some(Duration::from_secs(2)),
    })
    .await;
    core.handle_event(&Event::DuplicateConnection).await;
    let states: Vec<ConnectionState> = drain(&mut rx)
        .into_iter()
        .filter_map(|e| match e {
            AppEvent::Connection(s) => Some(s),
            _ => None,
        })
        .collect();
    assert_eq!(
        states,
        [
            ConnectionState::Online,
            ConnectionState::Offline {
                retry_in: Some(Duration::from_secs(2))
            },
            ConnectionState::Kicked
        ]
    );
}

#[tokio::test]
async fn old_messages_do_not_count_unread() {
    let (core, _d) = core();
    core.handle_event(&Event::OldMessages {
        thread_type: ThreadType::Group,
        msgs: vec![raw(json!({
            "msgId": "300", "cliMsgId": "1", "msgType": "webchat", "uidFrom": "carol",
            "idTo": "g1", "ts": "1700000000000", "content": "tin cũ nhóm"
        }))],
    })
    .await;
    let conv = &core.conversations().unwrap()[0];
    assert_eq!(conv.id, "g1");
    assert_eq!(conv.unread_count, 0);
}

#[tokio::test]
async fn actions_require_login() {
    let (core, _d) = core();
    assert!(!core.is_logged_in());
    let err = core
        .send_text("x", nhan_core::model::ThreadKind::User, "hi", None)
        .await
        .unwrap_err();
    assert!(matches!(err, nhan_core::Error::NotLoggedIn));
}
