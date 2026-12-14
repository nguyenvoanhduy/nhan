//! Test `Store`: tin nhắn (idempotent, chờ gửi → xác nhận, thu hồi, xoá, reaction, phân trang)
//! và tìm kiếm FTS5 không dấu. Chỉ dùng dữ liệu giả, không mạng.

use nhan_core::Error;
use nhan_core::model::{Content, Mention, Message, QuotePreview, Reaction, SendStatus, ThreadKind};
use nhan_core::store::{InsertOutcome, MessageCursor, Store, fold_vietnamese};
use shared::Timestamp;

const T0: i64 = 1_765_000_000_000;

fn ts(ms: i64) -> Timestamp {
    Timestamp::from_unix_timestamp_nanos(i128::from(ms) * 1_000_000).unwrap()
}

fn msg(id: &str, thread: &str, sender: &str, text: &str, ms: i64) -> Message {
    Message {
        styles: Vec::new(),
        ttl_ms: None,
        urgency: Default::default(),
        id: id.into(),
        client_id: format!("c{id}"),
        thread_id: thread.into(),
        thread_kind: ThreadKind::User,
        sender_id: sender.into(),
        sender_name: None,
        is_self: sender == "me",
        content: Content::Text { text: text.into() },
        quote: None,
        mentions: vec![],
        reactions: vec![],
        recalled: false,
        status: SendStatus::Sent,
        sent_at: ts(ms),
    }
}

/// Tin của mình đang chờ gửi: id tạm, client_id cố định.
fn pending(temp_id: &str, thread: &str, client_id: &str, text: &str, ms: i64) -> Message {
    Message {
        client_id: client_id.into(),
        status: SendStatus::Pending,
        ..msg(temp_id, thread, "me", text, ms)
    }
}

#[test]
fn send_status_failed_then_retry_then_confirm() {
    let s = Store::open_in_memory().unwrap();
    s.insert_pending(&pending("local-9", "a", "cli-9", "x", 1_000))
        .unwrap();
    let status = |id: &str| s.message(id).unwrap().unwrap().status;
    assert_eq!(status("local-9"), SendStatus::Pending);
    assert!(s.set_send_status("a", "cli-9", SendStatus::Failed).unwrap());
    assert_eq!(status("local-9"), SendStatus::Failed);
    assert!(!s.is_pending("local-9").unwrap());
    assert!(
        s.set_send_status("a", "cli-9", SendStatus::Pending)
            .unwrap()
    );
    assert!(s.set_send_status("a", "cli-9", SendStatus::Sent).is_err());
    assert!(s.confirm_sent("a", "cli-9", "srv-9", None).unwrap());
    assert_eq!(status("srv-9"), SendStatus::Sent);
    assert!(!s.set_send_status("a", "cli-9", SendStatus::Failed).unwrap());
    let conv = s.conversation("a").unwrap().unwrap();
    assert!(conv.last_activity.is_some());
}

fn ids(msgs: &[Message]) -> Vec<&str> {
    msgs.iter().map(|m| m.id.as_str()).collect()
}

fn count(s: &Store, thread: &str) -> usize {
    s.messages(thread, None, 10_000).unwrap().len()
}

// ------------------------------------------------------------------ chèn & đọc

#[test]
fn roundtrip_all_fields() {
    let s = Store::open_in_memory().unwrap();
    let mut m = msg("1001", "g1", "u2", "Chào @An", T0 + 123);
    m.thread_kind = ThreadKind::Group;
    m.sender_name = Some("Bình".into());
    m.quote = Some(QuotePreview {
        message_id: "900".into(),
        client_id: "c900".into(),
        sender_id: "u1".into(),
        sender_name: Some("An".into()),
        text: "[Hình ảnh]".into(),
    });
    m.mentions = vec![Mention {
        user_id: "u1".into(),
        pos: 5,
        len: 3,
    }];
    m.reactions = vec![Reaction {
        emoji: "❤️".into(),
        user_ids: vec!["u1".into(), "u3".into()],
    }];
    assert_eq!(s.insert_message(&m, true).unwrap(), InsertOutcome::Inserted);
    assert_eq!(s.message("1001").unwrap().as_ref(), Some(&m));
    assert_eq!(s.latest_message("g1").unwrap().as_ref(), Some(&m));
    assert_eq!(s.message("nope").unwrap(), None);
    assert_eq!(s.latest_message("nope").unwrap(), None);
    // Hội thoại được tự tạo với đúng loại.
    assert_eq!(
        s.thread_meta("g1").unwrap().unwrap().kind,
        ThreadKind::Group
    );
}

#[test]
fn roundtrip_every_content_kind() {
    let s = Store::open_in_memory().unwrap();
    let contents = vec![
        Content::Text { text: "".into() },
        Content::Image {
            group_layout_id: None,
            url: "https://example.invalid/i.jpg".into(),
            thumb_url: Some("https://example.invalid/t.jpg".into()),
            width: Some(640),
            height: Some(480),
            caption: Some("Chú thích".into()),
        },
        Content::File {
            url: "https://example.invalid/f".into(),
            name: "Báo cáo.pdf".into(),
            size: 123_456_789_012,
        },
        Content::Sticker {
            id: 1,
            category_id: 2,
            url: None,
        },
        Content::Video {
            height: None,
            width: None,
            url: "https://example.invalid/v.mp4".into(),
            thumb_url: None,
            duration_ms: Some(9_000),
            caption: None,
        },
        Content::Voice {
            url: "https://example.invalid/a.m4a".into(),
            duration_ms: None,
        },
        Content::Gif {
            url: "https://example.invalid/g.gif".into(),
            thumb_url: None,
        },
        Content::Link {
            url: "https://example.invalid/bai-viet".into(),
            title: Some("Du lịch Huế".into()),
            description: None,
            thumb_url: None,
        },
        Content::Unsupported {
            kind: "chat.todo".into(),
            summary: "[Việc cần làm]".into(),
        },
    ];
    for (i, c) in contents.iter().enumerate() {
        let mut m = msg(&i.to_string(), "t", "u", "", T0 + i as i64);
        m.content = c.clone();
        s.insert_message(&m, false).unwrap();
        assert_eq!(s.message(&m.id).unwrap().unwrap(), m);
    }
    // File và link tìm được theo tên / tiêu đề.
    assert_eq!(ids(&s.search_messages("bao cao", 10).unwrap()), ["2"]);
    assert_eq!(ids(&s.search_messages("hue", 10).unwrap()), ["7"]);
}

#[test]
fn insert_is_idempotent_by_id() {
    let s = Store::open_in_memory().unwrap();
    let m = msg("1", "a", "a", "xin chào", T0);
    assert_eq!(s.insert_message(&m, true).unwrap(), InsertOutcome::Inserted);
    assert!(InsertOutcome::Inserted.changed());
    for _ in 0..3 {
        assert_eq!(
            s.insert_message(&m, true).unwrap(),
            InsertOutcome::Duplicate
        );
    }
    assert!(!InsertOutcome::Duplicate.changed());
    assert_eq!(count(&s, "a"), 1);
    assert_eq!(s.conversation("a").unwrap().unwrap().unread_count, 1);
    assert_eq!(s.search_messages("xin chao", 10).unwrap().len(), 1);
}

#[test]
fn batch_insert() {
    let s = Store::open_in_memory().unwrap();
    let batch: Vec<_> = (0..5)
        .map(|i| msg(&format!("{i}"), "a", "a", "hi", T0 + i))
        .collect();
    let out = s.insert_messages(&batch, false).unwrap();
    assert!(out.iter().all(|o| *o == InsertOutcome::Inserted));
    let out = s.insert_messages(&batch[3..], false).unwrap();
    assert_eq!(out, [InsertOutcome::Duplicate, InsertOutcome::Duplicate]);
    assert_eq!(count(&s, "a"), 5);
    assert_eq!(s.conversation("a").unwrap().unwrap().unread_count, 0);
}

// ------------------------------------------------------------------ chờ gửi → xác nhận

#[test]
fn pending_then_server_echo_is_deduped() {
    let s = Store::open_in_memory().unwrap();
    let p = pending("local-1", "a", "cli-1", "đang gửi", T0);
    assert_eq!(s.insert_pending(&p).unwrap(), InsertOutcome::Inserted);
    assert!(s.is_pending("local-1").unwrap());
    // Chèn lại cùng bản chờ (cùng id hoặc id tạm khác) → trùng.
    assert_eq!(s.insert_pending(&p).unwrap(), InsertOutcome::Duplicate);
    let p2 = pending("local-2", "a", "cli-1", "đang gửi", T0);
    assert_eq!(s.insert_pending(&p2).unwrap(), InsertOutcome::Duplicate);

    // Tiếng vọng từ máy chủ: id thật, thời điểm máy chủ.
    let echo = Message {
        status: SendStatus::Sent,
        ..pending("srv-1", "a", "cli-1", "đang gửi", T0 + 50)
    };
    assert_eq!(
        s.insert_message(&echo, true).unwrap(),
        InsertOutcome::Confirmed
    );
    assert_eq!(ids(&s.messages("a", None, 10).unwrap()), ["srv-1"]);
    assert_eq!(s.message("local-1").unwrap(), None);
    assert_eq!(s.message("srv-1").unwrap().unwrap(), echo);
    assert!(!s.is_pending("srv-1").unwrap());
    assert!(!s.is_pending("local-1").unwrap());
    // Tin của mình không tăng chưa đọc.
    assert_eq!(s.conversation("a").unwrap().unwrap().unread_count, 0);
    // Gọi confirm_sent muộn: không còn bản chờ.
    assert!(!s.confirm_sent("a", "cli-1", "srv-1", None).unwrap());
    assert_eq!(
        s.insert_message(&echo, true).unwrap(),
        InsertOutcome::Duplicate
    );
    assert_eq!(s.search_messages("dang gui", 10).unwrap().len(), 1);
}

#[test]
fn pending_then_confirm_sent_then_echo() {
    let s = Store::open_in_memory().unwrap();
    s.insert_pending(&pending("local-1", "a", "cli-1", "chào", T0))
        .unwrap();
    assert!(
        s.confirm_sent("a", "cli-1", "srv-1", Some(ts(T0 + 7)))
            .unwrap()
    );
    let got = s.message("srv-1").unwrap().unwrap();
    assert_eq!(got.sent_at, ts(T0 + 7));
    assert_eq!(got.client_id, "cli-1");
    assert!(!s.is_pending("srv-1").unwrap());
    assert_eq!(
        s.thread_meta("a").unwrap().unwrap().last_activity,
        Some(ts(T0 + 7))
    );
    // Tiếng vọng tới sau → trùng theo id.
    let echo = pending("srv-1", "a", "cli-1", "chào", T0 + 7);
    assert_eq!(
        s.insert_message(&echo, true).unwrap(),
        InsertOutcome::Duplicate
    );
    assert_eq!(count(&s, "a"), 1);
    assert_eq!(s.search_messages("chao", 10).unwrap()[0].id, "srv-1");
}

#[test]
fn pending_content_updated_after_upload() {
    let s = Store::open_in_memory().unwrap();
    let mut p = pending("local-f", "a", "cli-f", "", T0);
    p.content = Content::File {
        url: String::new(),
        name: "bao cao.pdf".into(),
        size: 10,
    };
    s.insert_pending(&p).unwrap();
    let done = Content::File {
        url: "https://f/x".into(),
        name: "báo cáo.pdf".into(),
        size: 10,
    };
    assert!(s.set_pending_content("a", "cli-f", &done).unwrap());
    assert_eq!(s.message("local-f").unwrap().unwrap().content, done);
    assert_eq!(s.search_messages("bao cao", 10).unwrap().len(), 1);
    assert!(s.confirm_sent("a", "cli-f", "srv-f", None).unwrap());
    // Đã xác nhận → không còn bản chờ để sửa.
    assert!(!s.set_pending_content("a", "cli-f", &done).unwrap());
    assert_eq!(s.message("srv-f").unwrap().unwrap().content, done);
}

#[test]
fn confirm_sent_keeps_time_when_not_given() {
    let s = Store::open_in_memory().unwrap();
    s.insert_pending(&pending("l", "a", "cli", "x", T0))
        .unwrap();
    assert!(s.confirm_sent("a", "cli", "srv", None).unwrap());
    assert_eq!(s.message("srv").unwrap().unwrap().sent_at, ts(T0));
}

#[test]
fn confirm_sent_when_server_copy_already_stored() {
    let s = Store::open_in_memory().unwrap();
    s.insert_pending(&pending("local", "a", "cli-9", "hi", T0))
        .unwrap();
    // Bản máy chủ tới mà không có client_id → không khớp được, chèn riêng.
    let mut srv = pending("srv-9", "a", "", "hi", T0 + 1);
    srv.client_id.clear();
    assert_eq!(
        s.insert_message(&srv, true).unwrap(),
        InsertOutcome::Inserted
    );
    assert_eq!(count(&s, "a"), 2);
    // confirm_sent dọn bản chờ cho khỏi trùng.
    assert!(s.confirm_sent("a", "cli-9", "srv-9", None).unwrap());
    assert_eq!(ids(&s.messages("a", None, 10).unwrap()), ["srv-9"]);
    assert_eq!(s.search_messages("hi", 10).unwrap().len(), 1);
}

#[test]
fn client_id_dedupe_is_per_thread_and_self_only() {
    let s = Store::open_in_memory().unwrap();
    s.insert_pending(&pending("l1", "a", "same", "x", T0))
        .unwrap();
    // Cùng client_id ở hội thoại khác → tin khác.
    assert_eq!(
        s.insert_pending(&pending("l2", "b", "same", "x", T0))
            .unwrap(),
        InsertOutcome::Inserted
    );
    // Tin của người khác cùng client_id → không đụng tới bản chờ.
    let mut other = msg("o1", "a", "u", "x", T0);
    other.client_id = "same".into();
    assert_eq!(
        s.insert_message(&other, true).unwrap(),
        InsertOutcome::Inserted
    );
    assert!(s.is_pending("l1").unwrap());
    assert_eq!(count(&s, "a"), 2);
    // Hai tin của mình đã xác nhận trùng client_id (hiếm) vẫn được giữ cả hai.
    let s2 = Store::open_in_memory().unwrap();
    let a = pending("s1", "a", "dup", "x", T0);
    let b = pending("s2", "a", "dup", "y", T0 + 1);
    assert_eq!(
        s2.insert_message(&a, false).unwrap(),
        InsertOutcome::Inserted
    );
    assert_eq!(
        s2.insert_message(&b, false).unwrap(),
        InsertOutcome::Inserted
    );
}

#[test]
fn insert_pending_rejects_invalid() {
    let s = Store::open_in_memory().unwrap();
    let not_self = msg("1", "a", "u", "x", T0);
    assert!(matches!(s.insert_pending(&not_self), Err(Error::Data(_))));
    let mut no_cli = pending("2", "a", "", "x", T0);
    no_cli.client_id.clear();
    assert!(matches!(s.insert_pending(&no_cli), Err(Error::Data(_))));
    assert!(!s.confirm_sent("a", "nothing", "srv", None).unwrap());
}

// ------------------------------------------------------------------ phân trang

#[test]
fn pagination_walks_back_without_gaps_or_dupes() {
    let s = Store::open_in_memory().unwrap();
    // 25 tin, chèn lộn xộn để chắc thứ tự lấy từ sent_at chứ không theo thứ tự chèn.
    let mut all: Vec<_> = (1..=25)
        .map(|i| msg(&format!("m{i:02}"), "a", "a", "x", T0 + i * 1000))
        .collect();
    all.reverse();
    all.swap(3, 17);
    s.insert_messages(&all, false).unwrap();
    // Một tin ở hội thoại khác không được lẫn vào.
    s.insert_message(&msg("zz", "b", "b", "x", T0 + 12_500), false)
        .unwrap();

    let p1 = s.messages("a", None, 10).unwrap();
    let expect = |r: std::ops::RangeInclusive<i64>| -> Vec<String> {
        r.map(|i| format!("m{i:02}")).collect()
    };
    assert_eq!(ids(&p1), expect(16..=25));
    let p2 = s
        .messages("a", Some(&MessageCursor::of(&p1[0])), 10)
        .unwrap();
    assert_eq!(ids(&p2), expect(6..=15));
    let p3 = s.messages("a", Some(&(&p2[0]).into()), 10).unwrap();
    assert_eq!(ids(&p3), expect(1..=5));
    let p4 = s
        .messages("a", Some(&MessageCursor::of(&p3[0])), 10)
        .unwrap();
    assert!(p4.is_empty());
    assert!(s.messages("a", None, 0).unwrap().is_empty());
    assert!(s.messages("nope", None, 10).unwrap().is_empty());
}

#[test]
fn pagination_with_equal_timestamps() {
    let s = Store::open_in_memory().unwrap();
    // 7 tin cùng một mili-giây: thứ tự phụ theo id, không mất / lặp tin giữa các trang.
    let batch: Vec<_> = ["a1", "a2", "a3", "a4", "a5", "a6", "a7"]
        .iter()
        .map(|id| msg(id, "t", "u", "x", T0))
        .collect();
    s.insert_messages(&batch, false).unwrap();
    let mut seen = Vec::new();
    let mut cursor: Option<MessageCursor> = None;
    loop {
        let page = s.messages("t", cursor.as_ref(), 3).unwrap();
        if page.is_empty() {
            break;
        }
        assert!(page.len() <= 3);
        cursor = Some(MessageCursor::of(&page[0]));
        let mut ids: Vec<String> = page.into_iter().map(|m| m.id).collect();
        ids.extend(seen);
        seen = ids;
    }
    assert_eq!(seen, ["a1", "a2", "a3", "a4", "a5", "a6", "a7"]);
}

#[test]
fn cursor_from_deleted_message_still_works() {
    let s = Store::open_in_memory().unwrap();
    for i in 1..=5 {
        s.insert_message(&msg(&format!("m{i}"), "a", "a", "x", T0 + i), false)
            .unwrap();
    }
    let m4 = s.message("m4").unwrap().unwrap();
    assert!(s.delete_message_local("m4").unwrap());
    let page = s.messages("a", Some(&MessageCursor::of(&m4)), 10).unwrap();
    assert_eq!(ids(&page), ["m1", "m2", "m3"]);
}

// ------------------------------------------------------------------ thu hồi / xoá / reaction

#[test]
fn recall_wipes_content_and_search() {
    let s = Store::open_in_memory().unwrap();
    let mut m = msg("1", "a", "a", "Bí mật ở Đà Nẵng", T0);
    m.mentions = vec![Mention {
        user_id: "x".into(),
        pos: 0,
        len: 2,
    }];
    m.quote = Some(QuotePreview {
        message_id: "0".into(),
        client_id: "c0".into(),
        sender_id: "a".into(),
        sender_name: None,
        text: "trước".into(),
    });
    m.reactions = vec![Reaction {
        emoji: "👍".into(),
        user_ids: vec!["me".into()],
    }];
    s.insert_message(&m, true).unwrap();
    assert_eq!(s.search_messages("da nang", 10).unwrap().len(), 1);

    assert!(s.mark_recalled("1").unwrap());
    let got = s.message("1").unwrap().unwrap();
    assert!(got.recalled);
    assert!(matches!(got.content, Content::Unsupported { ref kind, .. } if kind == "recalled"));
    assert_eq!(got.quote, None);
    assert!(got.mentions.is_empty());
    assert_eq!(got.reactions, m.reactions);
    assert!(s.search_messages("da nang", 10).unwrap().is_empty());
    assert!(s.search_messages("bi mat", 10).unwrap().is_empty());
    // Vẫn hiển thị trong lịch sử và là tin cuối của hội thoại.
    assert_eq!(count(&s, "a"), 1);
    let last = s.conversation("a").unwrap().unwrap().last_message.unwrap();
    assert!(last.recalled);
    assert!(s.mark_recalled("1").unwrap());
    assert!(!s.mark_recalled("nope").unwrap());
}

#[test]
fn inserting_recalled_message_is_not_indexed() {
    let s = Store::open_in_memory().unwrap();
    let mut m = msg("1", "a", "a", "nội dung đã thu hồi", T0);
    m.recalled = true;
    s.insert_message(&m, false).unwrap();
    assert!(s.message("1").unwrap().unwrap().recalled);
    assert!(s.search_messages("noi dung", 10).unwrap().is_empty());
}

#[test]
fn delete_local_removes_row_and_index() {
    let s = Store::open_in_memory().unwrap();
    s.insert_message(&msg("1", "a", "a", "xin chào", T0), false)
        .unwrap();
    s.insert_message(&msg("2", "a", "a", "xin chào lần nữa", T0 + 1), false)
        .unwrap();
    assert!(s.delete_message_local("2").unwrap());
    assert!(!s.delete_message_local("2").unwrap());
    assert_eq!(s.message("2").unwrap(), None);
    assert_eq!(ids(&s.search_messages("xin chao", 10).unwrap()), ["1"]);
    assert_eq!(s.latest_message("a").unwrap().unwrap().id, "1");
    assert_eq!(
        s.conversation("a")
            .unwrap()
            .unwrap()
            .last_message
            .unwrap()
            .id,
        "1"
    );
    // Chèn lại sau khi xoá được coi là tin mới.
    assert_eq!(
        s.insert_message(&msg("2", "a", "a", "lại", T0 + 1), false)
            .unwrap(),
        InsertOutcome::Inserted
    );
}

#[test]
fn reactions_update() {
    let s = Store::open_in_memory().unwrap();
    s.insert_message(&msg("1", "a", "a", "hi", T0), false)
        .unwrap();
    let r = vec![
        Reaction {
            emoji: "❤️".into(),
            user_ids: vec!["a".into()],
        },
        Reaction {
            emoji: "😆".into(),
            user_ids: vec!["a".into(), "me".into()],
        },
    ];
    assert!(s.set_reactions("1", &r).unwrap());
    assert_eq!(s.message("1").unwrap().unwrap().reactions, r);
    assert!(s.set_reactions("1", &r[1..]).unwrap());
    assert_eq!(s.message("1").unwrap().unwrap().reactions, r[1..]);
    assert!(s.set_reactions("1", &[]).unwrap());
    assert!(s.message("1").unwrap().unwrap().reactions.is_empty());
    assert!(!s.set_reactions("nope", &r).unwrap());
}

// ------------------------------------------------------------------ tìm kiếm

fn search_fixture() -> Store {
    let s = Store::open_in_memory().unwrap();
    let rows = [
        ("1", "a", "Xin chào mọi người", 1),
        ("2", "a", "Mình đang ở Đà Nẵng", 2),
        ("3", "b", "ĐÀ NẴNG mưa to quá", 3),
        ("4", "b", "Chào buổi sáng", 4),
        ("5", "a", "Hẹn gặp ở Hà Nội", 5),
        ("6", "b", "đi đường cẩn thận nhé", 6),
    ];
    for (id, thread, text, t) in rows {
        s.insert_message(&msg(id, thread, "u", text, T0 + t), false)
            .unwrap();
    }
    s
}

#[test]
fn search_ignores_diacritics_and_case() {
    let s = search_fixture();
    assert_eq!(ids(&s.search_messages("xin chao", 10).unwrap()), ["1"]);
    assert_eq!(ids(&s.search_messages("Xin chào", 10).unwrap()), ["1"]);
    // Mới nhất trước.
    assert_eq!(ids(&s.search_messages("da nang", 10).unwrap()), ["3", "2"]);
    assert_eq!(ids(&s.search_messages("Đà Nẵng", 10).unwrap()), ["3", "2"]);
    assert_eq!(ids(&s.search_messages("DUONG", 10).unwrap()), ["6"]);
    assert_eq!(ids(&s.search_messages("chao", 10).unwrap()), ["4", "1"]);
}

#[test]
fn search_prefix_on_last_token() {
    let s = search_fixture();
    assert_eq!(ids(&s.search_messages("da na", 10).unwrap()), ["3", "2"]);
    assert_eq!(ids(&s.search_messages("ha n", 10).unwrap()), ["5"]);
    // Chỉ từ cuối là tiền tố: "chà" (không đủ "chào") ở giữa câu truy vấn thì không khớp.
    assert!(s.search_messages("cha moi", 10).unwrap().is_empty());
    assert_eq!(ids(&s.search_messages("chao moi", 10).unwrap()), ["1"]);
}

#[test]
fn search_limit_and_thread_filter() {
    let s = search_fixture();
    assert_eq!(ids(&s.search_messages("o", 10).unwrap()), ["5", "2"]);
    assert_eq!(s.search_messages("da nang", 1).unwrap().len(), 1);
    assert_eq!(
        ids(&s.search_messages_in("b", "da nang", 10).unwrap()),
        ["3"]
    );
    assert_eq!(
        ids(&s.search_messages_in("a", "da nang", 10).unwrap()),
        ["2"]
    );
    assert!(
        s.search_messages_in("zzz", "da nang", 10)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn search_is_safe_against_fts_syntax() {
    let s = search_fixture();
    for q in [
        "",
        "   ",
        "\"",
        "\"\"",
        "*",
        "-",
        "^",
        "(",
        ")",
        "AND",
        "OR NOT",
        "NEAR(",
        "body:x",
        "a\"b",
        "'; DROP TABLE messages; --",
        "chào\"",
        "{body}: x",
        "x*y",
    ] {
        s.search_messages(q, 10)
            .unwrap_or_else(|e| panic!("truy vấn {q:?} lỗi: {e}"));
    }
    // "and"/"or" chỉ là từ thường.
    assert!(s.search_messages("AND", 10).unwrap().is_empty());
    assert!(s.search_messages("", 10).unwrap().is_empty());
    assert_eq!(count(&s, "a"), 3);
    // Dấu câu trong truy vấn bị bỏ qua như tokenizer.
    assert_eq!(ids(&s.search_messages("xin, chào!", 10).unwrap()), ["1"]);
}

#[test]
fn search_reflects_pending_confirmation() {
    let s = Store::open_in_memory().unwrap();
    s.insert_pending(&pending("local", "a", "cli", "bản nháp", T0))
        .unwrap();
    assert_eq!(ids(&s.search_messages("ban nhap", 10).unwrap()), ["local"]);
    // Máy chủ trả nội dung (đã chuẩn hoá) khác chút → chỉ mục theo nội dung mới.
    let echo = pending("srv", "a", "cli", "bản chính thức", T0 + 1);
    assert_eq!(
        s.insert_message(&echo, false).unwrap(),
        InsertOutcome::Confirmed
    );
    assert!(s.search_messages("ban nhap", 10).unwrap().is_empty());
    assert_eq!(ids(&s.search_messages("chinh thuc", 10).unwrap()), ["srv"]);
}

#[test]
fn fold_is_public_and_consistent() {
    assert_eq!(fold_vietnamese("Đà Nẵng"), "da nang");
    assert_eq!(fold_vietnamese("XIN CHÀO"), "xin chao");
    assert_eq!(fold_vietnamese("Hồ Chí Minh"), "ho chi minh");
    assert_eq!(fold_vietnamese("Phở bò"), "pho bo");
}
