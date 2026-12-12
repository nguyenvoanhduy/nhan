//! Test live WebSocket listener — tài khoản PHỤ, chạy tay:
//! `cargo test -p zproto --test live_listen -- --ignored --nocapture`.
//!
//! Chỉ in số lượng event theo loại (không in nội dung, tên, ID, khoá).

mod common;

use std::collections::BTreeMap;
use std::time::Duration;

use tokio::time::{Instant, timeout_at};
use zproto::listen::ListenOptions;
use zproto::types::ThreadType;
use zproto::types::event::Event;

fn kind(ev: &Event) -> String {
    match ev {
        Event::Connected => "connected".into(),
        Event::Disconnected { code, .. } => format!("disconnected({code})"),
        Event::DuplicateConnection => "duplicate_connection".into(),
        Event::Message { thread_type, .. } => format!("message/{thread_type:?}"),
        Event::Undo { thread_type, .. } => format!("undo/{thread_type:?}"),
        Event::OldMessages { thread_type, .. } => format!("old_messages/{thread_type:?}"),
        Event::Reaction { thread_type, .. } => format!("reaction/{thread_type:?}"),
        Event::OldReactions { thread_type, .. } => format!("old_reactions/{thread_type:?}"),
        Event::Typing(t) => format!("typing/{:?}", t.thread_type),
        Event::Seen(s) => format!("seen/{:?}", s.thread_type),
        Event::Delivered(d) => format!("delivered/{:?}", d.thread_type),
        Event::Group(g) => format!("group/{:?}", g.kind),
        Event::Friend(f) => format!("friend/{:?}", f.kind),
        Event::FileDone { .. } => "file_done".into(),
        Event::SyncAction { .. } => "sync_action".into(),
        Event::Unknown { cmd, sub_cmd, .. } => format!("unknown({cmd}/{sub_cmd})"),
        Event::Error { cmd, sub_cmd, .. } => format!("error({cmd}/{sub_cmd})"),
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "cần phiên Zalo thật (tài khoản phụ)"]
async fn listener_receives_cipher_key() {
    let creds = common::devstore::load().expect("phiên đã lưu");
    let zalo = zproto::login_cookie(&creds).await.expect("login cookie");
    let socket = zalo.session.settings.pointer("/features/socket");
    // Cấu hình socket (không bí mật) — để đối chiếu chính sách reconnect.
    if let Some(s) = socket {
        println!("ping_interval = {}", s["ping_interval"]);
        println!("close_and_retry_codes = {}", s["close_and_retry_codes"]);
        println!("rotate_error_codes = {}", s["rotate_error_codes"]);
        println!("retries = {}", s["retries"]);
    } else {
        println!("settings thiếu features.socket");
    }
    println!("số URL WS = {}", zalo.session.ws_urls.len());

    let (listener, mut events) = zalo.listen(ListenOptions::default()).expect("listen");
    let start = Instant::now();
    let deadline = start + Duration::from_secs(45);
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut connected_after = None;
    let mut old_msgs = None;

    while let Ok(Some(ev)) = timeout_at(deadline, events.recv()).await {
        match &ev {
            Event::Connected if connected_after.is_none() => {
                connected_after = Some(start.elapsed());
                assert!(listener.is_connected());
                // Chỉ đọc: xin tin 1-1 cũ (cmd 510).
                listener
                    .request_old_messages(ThreadType::User, None)
                    .expect("request_old_messages");
            }
            Event::OldMessages { msgs, .. } => old_msgs = Some(msgs.len()),
            Event::DuplicateConnection => println!("bị đá: có phiên Zalo Web khác"),
            // Thông báo lỗi đã được listener bỏ mọi giá trị trong ngoặc kép → không lộ nội dung.
            Event::Error {
                cmd,
                sub_cmd,
                message,
            } => println!("lỗi {cmd}/{sub_cmd}: {message}"),
            _ => {}
        }
        *counts.entry(kind(&ev)).or_default() += 1;
    }

    listener.stop();
    let mut last = None;
    while let Ok(Some(ev)) =
        timeout_at(Instant::now() + Duration::from_secs(10), events.recv()).await
    {
        *counts.entry(kind(&ev)).or_default() += 1;
        last = Some(ev);
    }

    println!("cipher key sau {connected_after:?}");
    println!("số tin cũ (510) = {old_msgs:?}");
    for (k, n) in &counts {
        println!("{k}: {n}");
    }
    assert!(connected_after.is_some(), "không nhận được cipher key");
    assert!(
        matches!(
            last,
            Some(Event::Disconnected {
                code: 1000,
                retry_in: None,
                ..
            })
        ),
        "phải kết thúc bằng Disconnected(1000)"
    );
    assert!(
        listener.is_finished() || {
            tokio::time::sleep(Duration::from_millis(200)).await;
            listener.is_finished()
        }
    );
}
