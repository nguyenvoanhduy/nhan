//! Test live API tin nhắn — tài khoản PHỤ, chạy tay:
//! `cargo test -p zproto --test live_message -- --ignored --test-threads=1`.
//!
//! Chỉ gửi vào thread "Cloud của tôi" (`send2me_id`) của chính tài khoản; mỗi lần chạy gửi đúng
//! 2 tin, thu hồi/xoá lại ngay. Không mở WebSocket, không đụng nhóm, không in dữ liệu phiên.

mod common;

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use zproto::types::{RawMessage, ThreadType};

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default()
}

/// In kết quả một bước: chỉ ok / mã lỗi Zalo.
fn report<T>(step: &str, r: &zproto::Result<T>) -> bool {
    match r {
        Ok(_) => println!("{step}: ok"),
        Err(zproto::Error::Api { code, .. }) => println!("{step}: lỗi Zalo {code}"),
        Err(e) => println!("{step}: lỗi {e}"),
    }
    r.is_ok()
}

async fn pause() {
    tokio::time::sleep(Duration::from_millis(1200)).await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "cần phiên Zalo thật (tài khoản phụ)"]
async fn message_roundtrip_my_cloud() {
    let creds = common::devstore::load().expect("phiên đã lưu");
    let zalo = zproto::login_cookie(&creds).await.expect("login cookie");
    let me = zalo.own_id().to_owned();
    let thread = zalo
        .session
        .send2me_id
        .clone()
        .unwrap_or_else(|| me.clone());
    println!("có send2me_id: {}", zalo.session.send2me_id.is_some());
    let kind = ThreadType::User;
    let mut ok = true;

    // 1. Tin chữ.
    let text = format!("Nhắn test {}", now_ms());
    let first = zalo.send_message(text.as_str(), None, &thread, kind).await;
    if !report("send_message", &first) {
        panic!("gửi tin đầu thất bại");
    }
    let first = first.unwrap();
    println!(
        "tin 1: msgId={} cliMsgId={}",
        first.msg_id, first.cli_msg_id
    );
    pause().await;

    // 2. Reaction lên tin đó.
    let r = zalo.add_reaction("/-heart", &first, &thread, kind).await;
    ok &= report("add_reaction", &r);
    pause().await;

    // 3. Trả lời (quote) tin đó.
    let quoted = RawMessage {
        msg_id: first.msg_id.clone(),
        cli_msg_id: first.cli_msg_id.clone(),
        msg_type: "webchat".into(),
        uid_from: me.clone(),
        id_to: thread.clone(),
        ts: first.cli_msg_id.clone(),
        content: text.clone().into(),
        ttl: Some(0),
        ..Default::default()
    };
    let reply = zalo
        .send_message(
            format!("Nhắn test {} (trả lời)", now_ms()),
            Some(&quoted),
            &thread,
            kind,
        )
        .await;
    ok &= report("send_message (quote)", &reply);
    pause().await;

    // 4. Đang soạn tin.
    let r = zalo.send_typing_event(&thread, kind, None).await;
    ok &= report("send_typing_event", &r);
    pause().await;

    // 5. Thu hồi trả lời; xoá phía mình tin đầu.
    if let Ok(reply) = &reply {
        println!(
            "tin 2: msgId={} cliMsgId={}",
            reply.msg_id, reply.cli_msg_id
        );
        let r = zalo.undo(reply, &thread, kind).await;
        ok &= report("undo", &r);
        pause().await;
    }
    let r = zalo.delete_message(&first, "0", &thread, kind, true).await;
    ok &= report("delete_message (only me)", &r);

    // 6. Đọc lịch sử Cloud của tôi (chỉ đếm, không in nội dung).
    if zalo.session.send2me_id.is_some() {
        pause().await;
        let page = zalo
            .get_cloud_message(&thread, None, false, true, &[])
            .await;
        if report("get_cloud_message (isOA)", &page)
            && let Ok(p) = &page
        {
            println!(
                "cloud: {} tin, hasMore={}, isOld={}",
                p.group_msgs.len(),
                p.has_more,
                p.is_old
            );
        }
    }

    assert!(ok, "có bước thất bại, xem log ở trên");
}
