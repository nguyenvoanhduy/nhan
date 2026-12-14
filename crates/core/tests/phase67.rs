//! Test Phase 6.7 (không mạng): kiểu chữ / mức độ / tự huỷ lưu trong Store, cờ hội thoại
//! (lưu trữ, ẩn, đánh dấu chưa đọc, tự xoá, tắt thông báo có hạn), xoá hội thoại, tin nhắn
//! nhanh, và các hàm mapping mới. Dữ liệu giả.

use nhan_core::mapping::{
    group_link_info_from_raw, link_preview_from_raw, message_from_raw, quick_message_from_raw,
    reminder_item_from_raw, sort_reminders, style_kind_from_code, styles_from_raw,
};
use nhan_core::model::{
    Content, Message, ReminderItem, ReminderRepeat, SendStatus, StyleKind, TextStyle, ThreadKind,
    Urgency,
};
use nhan_core::store::{InsertOutcome, Store};
use serde_json::{Value, json};
use shared::Timestamp;
use shared::model::QuickMessage;
use zproto::ThreadType;
use zproto::types::RawMessage;
use zproto::types::conv::{LinkData, QuickMessageItem, Reminder};
use zproto::types::group::GroupInfo;

const ME: &str = "100";
const FRIEND: &str = "200";

fn ts(ms: i64) -> Timestamp {
    Timestamp::from_unix_timestamp_nanos(i128::from(ms) * 1_000_000).unwrap()
}

fn now_ms() -> i64 {
    i64::try_from(time::OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000).unwrap()
}

fn msg(id: &str, thread: &str, sender: &str, text: &str, ms: i64) -> Message {
    Message {
        styles: Vec::new(),
        ttl_ms: None,
        urgency: Urgency::Normal,
        id: id.into(),
        client_id: format!("c{id}"),
        thread_id: thread.into(),
        thread_kind: ThreadKind::User,
        sender_id: sender.into(),
        sender_name: None,
        is_self: sender == ME,
        content: Content::Text { text: text.into() },
        quote: None,
        mentions: vec![],
        reactions: vec![],
        recalled: false,
        status: SendStatus::Sent,
        sent_at: ts(ms),
    }
}

fn bold(start: u32, len: u32) -> TextStyle {
    TextStyle {
        start,
        len,
        kind: StyleKind::Bold,
    }
}

fn raw(v: Value) -> RawMessage {
    serde_json::from_value(v).unwrap()
}

// ================================================================ Store: thuộc tính tin

#[test]
fn styles_urgency_ttl_roundtrip() {
    let s = Store::open_in_memory().unwrap();
    let m = Message {
        styles: vec![
            bold(0, 3),
            TextStyle {
                start: 4,
                len: 2,
                kind: StyleKind::Indent(2),
            },
        ],
        urgency: Urgency::Urgent,
        ttl_ms: Some(60_000),
        ..msg("1", "a", FRIEND, "abc de", 1_000)
    };
    assert_eq!(s.insert_message(&m, true).unwrap(), InsertOutcome::Inserted);
    let got = s.message("1").unwrap().unwrap();
    assert_eq!(got.styles, m.styles);
    assert_eq!(got.urgency, Urgency::Urgent);
    assert_eq!(got.ttl_ms, Some(60_000));
    // Tin thường: không có dòng thuộc tính, đọc ra mặc định.
    s.insert_message(&msg("2", "a", FRIEND, "x", 2_000), true)
        .unwrap();
    let plain = s.message("2").unwrap().unwrap();
    assert!(plain.styles.is_empty());
    assert_eq!(plain.urgency, Urgency::Normal);
    assert_eq!(plain.ttl_ms, None);
    // Phân trang cũng mang thuộc tính.
    let page = s.messages("a", None, 10).unwrap();
    assert_eq!(page.iter().find(|m| m.id == "1").unwrap().styles.len(), 2);
}

#[test]
fn confirm_keeps_local_props_album_and_video_size() {
    let s = Store::open_in_memory().unwrap();
    let pending = Message {
        status: SendStatus::Pending,
        client_id: "cli-1".into(),
        styles: vec![bold(0, 2)],
        urgency: Urgency::Important,
        ..msg("local-1", "a", ME, "hi", 1_000)
    };
    s.insert_pending(&pending).unwrap();
    // Tiếng vọng từ máy chủ không có kiểu chữ → giữ của bản chờ.
    let echo = Message {
        client_id: "cli-1".into(),
        ..msg("900", "a", ME, "hi", 1_001)
    };
    assert_eq!(
        s.insert_message(&echo, false).unwrap(),
        InsertOutcome::Confirmed
    );
    let got = s.message("900").unwrap().unwrap();
    assert_eq!(got.styles, vec![bold(0, 2)]);
    assert_eq!(got.urgency, Urgency::Important);

    // Ảnh album: echo thiếu groupLayoutId / kích thước → giữ bản chờ.
    let img = |layout: Option<&str>, w: Option<u32>| Content::Image {
        url: "https://photo.example.invalid/a.jpg".into(),
        thumb_url: None,
        width: w,
        height: w,
        caption: None,
        group_layout_id: layout.map(str::to_owned),
    };
    s.insert_pending(&Message {
        status: SendStatus::Pending,
        client_id: "cli-2".into(),
        content: img(Some("777"), Some(640)),
        ..msg("local-2", "a", ME, "", 2_000)
    })
    .unwrap();
    s.insert_message(
        &Message {
            client_id: "cli-2".into(),
            content: img(None, None),
            ..msg("901", "a", ME, "", 2_001)
        },
        false,
    )
    .unwrap();
    assert_eq!(
        s.message("901").unwrap().unwrap().content,
        img(Some("777"), Some(640))
    );

    // Video: kích thước giữ khi echo không có.
    let video = |w: Option<u32>| Content::Video {
        url: "https://v.example.invalid/x.mp4".into(),
        thumb_url: None,
        duration_ms: Some(3_000),
        caption: None,
        width: w,
        height: w.map(|x| x * 2),
    };
    s.insert_pending(&Message {
        status: SendStatus::Pending,
        client_id: "cli-3".into(),
        content: video(Some(360)),
        ..msg("local-3", "a", ME, "", 3_000)
    })
    .unwrap();
    s.insert_message(
        &Message {
            client_id: "cli-3".into(),
            content: video(None),
            ..msg("902", "a", ME, "", 3_001)
        },
        false,
    )
    .unwrap();
    assert_eq!(s.message("902").unwrap().unwrap().content, video(Some(360)));
}

#[test]
fn recall_clears_props() {
    let s = Store::open_in_memory().unwrap();
    let m = Message {
        styles: vec![bold(0, 1)],
        urgency: Urgency::Urgent,
        ..msg("1", "a", FRIEND, "x", 1_000)
    };
    s.insert_message(&m, false).unwrap();
    assert!(s.mark_recalled("1").unwrap());
    let got = s.message("1").unwrap().unwrap();
    assert!(got.recalled);
    assert!(got.styles.is_empty());
    assert_eq!(got.urgency, Urgency::Normal);
}

// ================================================================ Store: cờ hội thoại

#[test]
fn flags_set_replace_and_list() {
    let s = Store::open_in_memory().unwrap();
    s.insert_message(&msg("1", "a", FRIEND, "x", 1_000), false)
        .unwrap();
    s.insert_message(&msg("2", "b", "300", "y", 2_000), false)
        .unwrap();
    assert_eq!(s.conv_flags("a").unwrap(), Default::default());

    assert!(s.set_archived("a", true).unwrap());
    assert!(!s.set_archived("a", true).unwrap(), "không đổi → false");
    assert!(s.set_hidden("b", true).unwrap());
    s.set_auto_delete("a", Some(86_400_000)).unwrap();
    let a = s.conv_flags("a").unwrap();
    assert!(a.archived && !a.hidden);
    assert_eq!(a.auto_delete_ms, Some(86_400_000));
    s.set_auto_delete("a", None).unwrap();
    assert_eq!(s.conv_flags("a").unwrap().auto_delete_ms, None);

    let list = s.list_conversations().unwrap();
    let flags = |id: &str| list.iter().find(|c| c.id == id).unwrap().flags.clone();
    assert!(flags("a").archived);
    assert!(flags("b").hidden);

    // Đồng bộ từ máy chủ thay toàn bộ tập (cờ có thể tới trước hội thoại).
    s.replace_archived(&["b".into(), "chưa-có".into()]).unwrap();
    assert!(!s.conv_flags("a").unwrap().archived);
    assert!(s.conv_flags("b").unwrap().archived);
    assert!(s.conv_flags("chưa-có").unwrap().archived);
    s.replace_hidden(&[]).unwrap();
    assert!(!s.conv_flags("b").unwrap().hidden);
    s.replace_marked_unread(&["a".into()]).unwrap();
    assert!(s.is_marked_unread("a").unwrap());
    s.replace_auto_delete(&[("b".into(), 604_800_000)]).unwrap();
    assert_eq!(s.conv_flags("b").unwrap().auto_delete_ms, Some(604_800_000));
}

#[test]
fn mute_until_expires() {
    let s = Store::open_in_memory().unwrap();
    s.insert_message(&msg("1", "a", FRIEND, "x", 1_000), true)
        .unwrap();
    s.insert_message(&msg("2", "b", FRIEND, "y", 2_000), true)
        .unwrap();
    let future = ts(now_ms() + 3_600_000);
    s.set_muted("a", true).unwrap();
    s.set_muted_until("a", Some(future)).unwrap();
    let c = s.conversation("a").unwrap().unwrap();
    assert!(c.muted);
    assert_eq!(c.flags.muted_until, Some(future));
    assert_eq!(s.total_unread().unwrap(), 1, "a tắt thông báo → chỉ đếm b");

    // Hết hạn → coi như bật lại.
    s.set_muted_until("a", Some(ts(now_ms() - 1_000))).unwrap();
    let c = s.conversation("a").unwrap().unwrap();
    assert!(!c.muted);
    assert_eq!(c.flags.muted_until, None);
    assert_eq!(s.total_unread().unwrap(), 2);

    // getMute: tắt mãi mãi b, a không còn trong danh sách → bật lại.
    s.replace_mutes(&[("b".into(), ThreadKind::User, None)])
        .unwrap();
    assert!(!s.conversation("a").unwrap().unwrap().muted);
    let b = s.conversation("b").unwrap().unwrap();
    assert!(b.muted);
    assert_eq!(b.flags.muted_until, None);
}

#[test]
fn badge_rules() {
    let s = Store::open_in_memory().unwrap();
    for (id, t) in [("a", "x"), ("b", "y"), ("c", "z"), ("d", "w")] {
        s.insert_message(&msg(&format!("m-{id}"), id, FRIEND, t, 1_000), true)
            .unwrap();
    }
    assert_eq!(s.total_unread().unwrap(), 4);
    s.set_hidden("a", true).unwrap();
    assert_eq!(s.total_unread().unwrap(), 3, "ẩn → không đếm");
    s.set_archived("b", true).unwrap();
    assert_eq!(s.total_unread().unwrap(), 3, "lưu trữ vẫn đếm");
    s.mark_read("c").unwrap();
    assert_eq!(s.total_unread().unwrap(), 2);
    s.set_marked_unread("c", true).unwrap();
    assert_eq!(s.total_unread().unwrap(), 3, "đánh dấu chưa đọc tính 1");
    let c = s.conversation("c").unwrap().unwrap();
    assert_eq!(c.unread_count, 0, "đánh dấu không đổi số tin chưa đọc");
    assert!(c.flags.marked_unread);
    s.set_marked_unread("d", true).unwrap();
    assert_eq!(
        s.total_unread().unwrap(),
        3,
        "có tin chưa đọc → đếm số tin, không cộng 1"
    );
}

#[test]
fn clear_conversation_hides_until_new_message() {
    let s = Store::open_in_memory().unwrap();
    s.insert_message(&msg("1", "a", FRIEND, "cũ", 1_000), true)
        .unwrap();
    s.insert_message(&msg("2", "a", FRIEND, "cũ 2", 2_000), true)
        .unwrap();
    s.set_archived("a", true).unwrap();
    s.set_marked_unread("a", true).unwrap();
    assert!(s.clear_conversation("a", ts(5_000)).unwrap());
    assert!(s.messages("a", None, 10).unwrap().is_empty());
    assert!(s.list_conversations().unwrap().is_empty());
    assert_eq!(s.total_unread().unwrap(), 0);
    let f = s.conv_flags("a").unwrap();
    assert!(f.archived, "cờ khác giữ nguyên");
    assert!(!f.marked_unread);

    // Lịch sử cũ nạp lại bị bỏ qua.
    assert_eq!(
        s.insert_message(&msg("3", "a", FRIEND, "cũ 3", 4_000), true)
            .unwrap(),
        InsertOutcome::Duplicate
    );
    assert!(s.list_conversations().unwrap().is_empty());
    // Tin mới → hội thoại hiện lại.
    s.insert_message(&msg("4", "a", FRIEND, "mới", 6_000), true)
        .unwrap();
    let list = s.list_conversations().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].unread_count, 1);
    assert_eq!(s.total_unread().unwrap(), 1);
    assert_eq!(s.messages("a", None, 10).unwrap().len(), 1);
}

#[test]
fn quick_messages_persist_and_wipe() {
    let s = Store::open_in_memory().unwrap();
    assert!(s.quick_messages().unwrap().is_empty());
    let items = vec![QuickMessage {
        id: 1,
        keyword: "chao".into(),
        text: "Xin chào!".into(),
    }];
    s.save_quick_messages(&items).unwrap();
    assert_eq!(s.quick_messages().unwrap(), items);
    s.insert_message(&msg("1", "a", FRIEND, "x", 1_000), false)
        .unwrap();
    s.set_hidden("a", true).unwrap();
    s.wipe().unwrap();
    assert!(s.quick_messages().unwrap().is_empty());
    assert_eq!(s.conv_flags("a").unwrap(), Default::default());
}

// ================================================================ mapping

#[test]
fn received_styles_urgency_ttl_album() {
    let m = message_from_raw(
        &raw(json!({
            "msgId": "7300000000000000100", "cliMsgId": "1700000000100", "msgType": "webchat",
            "uidFrom": FRIEND, "idTo": "0", "dName": "Bạn A", "ts": "1700000000100",
            "content": "đậm nghiêng", "ttl": 86400000,
            "textProperties": "{\"styles\":[{\"start\":0,\"len\":3,\"st\":\"b\"},{\"start\":4,\"len\":7,\"st\":\"i\"},{\"start\":0,\"len\":1,\"st\":\"zz\"}],\"ver\":0}",
            "metaData": {"urgency": 2}
        })),
        ThreadType::User,
        ME,
    );
    assert_eq!(
        m.styles,
        vec![
            bold(0, 3),
            TextStyle {
                start: 4,
                len: 7,
                kind: StyleKind::Italic
            }
        ]
    );
    assert_eq!(m.urgency, Urgency::Urgent);
    assert_eq!(m.ttl_ms, Some(86_400_000));

    let photo = message_from_raw(
        &raw(json!({
            "msgId": "7300000000000000101", "cliMsgId": "1700000000101", "msgType": "chat.photo",
            "uidFrom": FRIEND, "idTo": "0", "ts": "1700000000200",
            "content": {
                "href": "https://photo.example.invalid/a.jpg",
                "params": "{\"width\":10,\"height\":20,\"groupLayoutId\":\"1700000000999\",\"idInGroup\":0}"
            }
        })),
        ThreadType::User,
        ME,
    );
    match photo.content {
        Content::Image {
            group_layout_id, ..
        } => assert_eq!(group_layout_id.as_deref(), Some("1700000000999")),
        other => panic!("cần ảnh, có {other:?}"),
    }
}

#[test]
fn style_codes() {
    assert_eq!(style_kind_from_code("b"), Some(StyleKind::Bold));
    assert_eq!(style_kind_from_code("c_db342e"), Some(StyleKind::Red));
    assert_eq!(style_kind_from_code("ind_20"), Some(StyleKind::Indent(2)));
    assert_eq!(style_kind_from_code("?"), None);
    let raw: Vec<zproto::types::RawStyle> = serde_json::from_value(
        json!([{"start": -1, "len": 2, "st": "b"}, {"start": 0, "len": 0, "st": "b"}]),
    )
    .unwrap();
    assert!(styles_from_raw(&raw).is_empty());
}

#[test]
fn quick_message_and_link_preview() {
    let q: QuickMessageItem = serde_json::from_value(json!({
        "id": 5, "keyword": "/hen", "type": 0, "createdTime": 1, "lastModified": 2,
        "message": {"title": " Hẹn gặp lại ", "params": ""}, "media": null
    }))
    .unwrap();
    assert_eq!(
        quick_message_from_raw(&q),
        Some(QuickMessage {
            id: 5,
            keyword: "hen".into(),
            text: "Hẹn gặp lại".into()
        })
    );
    let empty: QuickMessageItem =
        serde_json::from_value(json!({"id": 6, "keyword": "x", "message": {"title": ""}})).unwrap();
    assert_eq!(quick_message_from_raw(&empty), None);

    let d: LinkData = serde_json::from_value(json!({
        "thumb": "https://img.example.invalid/t.png", "title": "Ví dụ", "desc": "",
        "src": "example.invalid", "href": "https://example.invalid/", "media": {}
    }))
    .unwrap();
    let p = link_preview_from_raw("https://example.invalid", &d).unwrap();
    assert_eq!(p.url, "https://example.invalid");
    assert_eq!(p.title.as_deref(), Some("Ví dụ"));
    assert_eq!(p.description, None);
    assert_eq!(p.site.as_deref(), Some("example.invalid"));
    let none: LinkData = serde_json::from_value(json!({"href": "https://x.invalid"})).unwrap();
    assert!(link_preview_from_raw("https://x.invalid", &none).is_none());
}

#[test]
fn group_link_info_flags() {
    let g: GroupInfo = serde_json::from_value(json!({
        "groupId": "g1", "name": "Nhóm thử", "totalMember": 3,
        "currentMems": [{"id": ME, "dName": "Tôi"}],
        "setting": {"joinAppr": 1}
    }))
    .unwrap();
    let info = group_link_info_from_raw(&g, ME, false);
    assert_eq!(info.group_id, "g1");
    assert!(info.already_member);
    assert!(info.needs_approval);
    let info = group_link_info_from_raw(&g, "999", false);
    assert!(!info.already_member);
}

#[test]
fn reminders_map_and_sort() {
    let r: Reminder = serde_json::from_value(json!({
        "reminderId": "r1", "creatorUid": FRIEND, "startTime": 1_700_000_000_000i64,
        "repeat": 2, "params": "{\"title\":\"Họp\"}"
    }))
    .unwrap();
    let item = reminder_item_from_raw(&r).unwrap();
    assert_eq!(item.id, "r1");
    assert_eq!(item.title, "Họp");
    assert_eq!(item.repeat, ReminderRepeat::Weekly);
    assert_eq!(item.creator_id.as_deref(), Some(FRIEND));
    assert_eq!(item.at, ts(1_700_000_000_000));
    let no_time: Reminder = serde_json::from_value(json!({"id": "r2"})).unwrap();
    assert!(reminder_item_from_raw(&no_time).is_none());

    let it = |id: &str, ms: i64| ReminderItem {
        id: id.into(),
        title: id.into(),
        at: ts(ms),
        repeat: ReminderRepeat::None,
        creator_id: None,
    };
    let mut items = vec![
        it("past-old", 100),
        it("far", 9_000),
        it("past-new", 400),
        it("soon", 600),
    ];
    sort_reminders(&mut items, ts(500));
    let ids: Vec<&str> = items.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(ids, ["soon", "far", "past-new", "past-old"]);
}
