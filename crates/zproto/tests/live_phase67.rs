//! Test live Phase 6.7 — tài khoản PHỤ, chạy tay:
//! `cargo test -p zproto --test live_phase67 -- --ignored --nocapture --test-threads=1`.
//!
//! Chỉ gọi API **đọc**: getUnreadMark, getArchivedChatList, getHiddenConversations,
//! getAutoDeleteChat, getMute, getQuickMessageList, parseLink (URL công khai),
//! getGroupInviteBoxList, getListReminder (một hội thoại sẵn có). Không gọi API thay đổi dữ
//! liệu, không mở WebSocket. Chỉ in số lượng / bool / mã lỗi / tên khoá + kiểu JSON — không in
//! tên, ID, nội dung, hash mã PIN.

mod common;

use std::collections::BTreeSet;
use std::time::Duration;

use serde_json::Value;
use zproto::ThreadType;

async fn pause() {
    tokio::time::sleep(Duration::from_millis(1500)).await;
}

async fn login() -> zproto::Zalo {
    let creds = common::devstore::load().expect("phiên đã lưu");
    zproto::login_cookie(&creds).await.expect("login cookie")
}

/// Mã lỗi Zalo (nếu là lỗi API) — không in thông điệp.
fn code(e: &zproto::Error) -> String {
    match e {
        zproto::Error::Api { code, .. } => format!("api {code}"),
        zproto::Error::Decode(_) => "decode".into(),
        zproto::Error::Http(_) => "http".into(),
        _ => "khác".into(),
    }
}

/// Hình dạng JSON (khoá + kiểu), không có giá trị.
fn shape(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Bool(_) => "bool".into(),
        Value::Number(_) => "số".into(),
        Value::String(s) if s.starts_with('u') || s.starts_with('g') => "chuỗi(u/g…)".into(),
        Value::String(_) => "chuỗi".into(),
        Value::Array(a) => format!("[{}]", a.first().map(shape).unwrap_or_default()),
        Value::Object(m) => {
            let inner: Vec<String> = m.iter().map(|(k, v)| format!("{k}:{}", shape(v))).collect();
            format!("{{{}}}", inner.join(","))
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "cần phiên Zalo thật (tài khoản phụ)"]
async fn read_conversation_flags() {
    let zalo = login().await;

    pause().await;
    match zalo.get_unread_marks().await {
        Ok(m) => println!(
            "getUnreadMark: user={} group={}",
            m.convs_user.len(),
            m.convs_group.len()
        ),
        Err(e) => println!("getUnreadMark lỗi: {}", code(&e)),
    }

    pause().await;
    match zalo.get_archived_chat_list().await {
        Ok(a) => {
            let shapes: BTreeSet<String> = a.items.iter().map(shape).collect();
            println!(
                "getArchivedChatList: {} mục, version={:?}, hình dạng={shapes:?}, đọc được={}",
                a.items.len(),
                a.version,
                a.threads().len()
            );
        }
        Err(e) => println!("getArchivedChatList lỗi: {}", code(&e)),
    }

    pause().await;
    match zalo.get_hidden_conversations().await {
        Ok(h) => {
            println!(
                "getHiddenConversations: pin_set={} pin_len={} threads={}",
                h.pin_set(),
                h.pin.len(),
                h.threads.len()
            );
        }
        Err(e) => println!("getHiddenConversations lỗi: {}", code(&e)),
    }

    pause().await;
    match zalo.get_auto_delete_chat().await {
        Ok(a) => println!(
            "getAutoDeleteChat: {} hội thoại, ttl={:?}",
            a.convers.len(),
            a.convers.iter().map(|c| c.ttl).collect::<Vec<_>>()
        ),
        Err(e) => println!("getAutoDeleteChat lỗi: {}", code(&e)),
    }

    pause().await;
    match zalo.get_mute().await {
        Ok(m) => {
            let entries: Vec<_> = m.entries().collect();
            let now_s = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs() as i64;
            let detail: Vec<String> = entries
                .iter()
                .map(|(k, e)| {
                    let start_unit = match e.start_time {
                        Some(s) if s > 100_000_000_000 => "ms",
                        Some(s) if s > 0 => "s",
                        _ => "-",
                    };
                    let left = e.until_ms().map(|u| u / 1000 - now_s);
                    format!(
                        "{k:?} duration={} start={start_unit} mode={:?} còn_lại_s={left:?}",
                        e.duration, e.mute_mode
                    )
                })
                .collect();
            println!(
                "getMute: user={} group={} {detail:?}",
                m.chat_entries.len(),
                m.group_chat_entries.len()
            );
        }
        Err(e) => println!("getMute lỗi: {}", code(&e)),
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "cần phiên Zalo thật (tài khoản phụ)"]
async fn read_quick_link_invites_reminders() {
    let zalo = login().await;

    pause().await;
    match zalo.get_quick_message_list().await {
        Ok(q) => println!(
            "getQuickMessageList: {} tin, version={:?}, loại={:?}",
            q.items.len(),
            q.version,
            q.items.iter().map(|i| i.kind).collect::<Vec<_>>()
        ),
        Err(e) => println!("getQuickMessageList lỗi: {}", code(&e)),
    }

    pause().await;
    match zalo.parse_link("https://www.rust-lang.org").await {
        Ok(l) => println!(
            "parseLink: title={} desc={} thumb={} src={} href={} media={} error_maps={}",
            !l.data.title.is_empty(),
            !l.data.desc.is_empty(),
            !l.data.thumb.is_empty(),
            !l.data.src.is_empty(),
            !l.data.href.is_empty(),
            shape(&l.data.media),
            l.error_maps.len()
        ),
        Err(e) => println!("parseLink lỗi: {}", code(&e)),
    }

    pause().await;
    match zalo.get_group_invite_box_list(0).await {
        Ok(l) => println!(
            "getGroupInviteBoxList: {} lời mời, total={:?}, has_more={}",
            l.invitations.len(),
            l.total,
            l.has_more
        ),
        Err(e) => println!("getGroupInviteBoxList lỗi: {}", code(&e)),
    }

    // Nhắc hẹn của một hội thoại 1-1 sẵn có (người bạn đầu tiên) và một nhóm (nếu có).
    pause().await;
    let friends = zalo.get_all_friends().await.expect("getAllFriends");
    if let Some(f) = friends.first() {
        pause().await;
        match zalo
            .get_list_reminder(&f.user_id, ThreadType::User, 1, 20)
            .await
        {
            Ok(r) => println!(
                "getListReminder 1-1: {} nhắc hẹn, có id={} có tiêu đề={}",
                r.len(),
                r.iter().all(|x| x.reminder_key().is_some()),
                r.iter().all(|x| !x.title().is_empty())
            ),
            Err(e) => println!("getListReminder 1-1 lỗi: {}", code(&e)),
        }
    }
    pause().await;
    let groups = zalo
        .get_all_groups()
        .await
        .map(|g| g.group_ids())
        .unwrap_or_default();
    if let Some(gid) = groups.first() {
        pause().await;
        match zalo.get_list_reminder(gid, ThreadType::Group, 1, 20).await {
            Ok(r) => println!("getListReminder nhóm: {} nhắc hẹn", r.len()),
            Err(e) => println!("getListReminder nhóm lỗi: {}", code(&e)),
        }
    } else {
        println!("getListReminder nhóm: bỏ qua (không ở nhóm nào)");
    }
}
