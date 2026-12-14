//! Mapping tin nhắn / nội dung / người dùng / nhóm (dữ liệu giả, URL `example.invalid`).

use nhan_core::mapping::{
    self, KIND_RECALLED, content_from_raw, emoji_to_icon, group_from_info, label, message_from_raw,
    preview_text, reaction_emoji, user_from_basic, user_from_profile, user_from_zalo_user,
};
use nhan_core::model::{Content, ThreadKind};
use serde_json::{Value, json};
use zproto::ThreadType;
use zproto::types::RawMessage;

const ME: &str = "5550000000000000001";
const FRIEND: &str = "1110000000000000002";
const GROUP: &str = "9990000000000000003";

fn raw(v: Value) -> RawMessage {
    serde_json::from_value(v).unwrap()
}

// ---------------------------------------------------------------- nội dung

#[test]
fn text() {
    assert_eq!(
        content_from_raw("webchat", &json!("xin chào 👋")),
        Content::Text {
            text: "xin chào 👋".into()
        }
    );
}

#[test]
fn photo() {
    let c = json!({
        "title": "", "description": "", "href": "https://photo.example.invalid/jpg/abc.jpg",
        "thumb": "https://photo.example.invalid/thumb/abc.jpg", "childnumber": 0, "action": "",
        "params": "{\"width\":1280,\"height\":960,\"rawUrl\":\"https://photo.example.invalid/raw/abc.jpg\",\"hd\":\"https://photo.example.invalid/hd/abc.jpg\"}",
        "type": ""
    });
    assert_eq!(
        content_from_raw("chat.photo", &c),
        Content::Image {
            group_layout_id: None,
            url: "https://photo.example.invalid/jpg/abc.jpg".into(),
            thumb_url: Some("https://photo.example.invalid/thumb/abc.jpg".into()),
            width: Some(1280),
            height: Some(960),
            caption: None,
        }
    );
    // Không có href → lấy params.hd; kích thước dạng chuỗi.
    let c = json!({"params": "{\"width\":\"640\",\"height\":\"480\",\"hd\":\"https://photo.example.invalid/hd/x.jpg\"}"});
    assert_eq!(
        content_from_raw("chat.photo", &c),
        Content::Image {
            group_layout_id: None,
            url: "https://photo.example.invalid/hd/x.jpg".into(),
            thumb_url: None,
            width: Some(640),
            height: Some(480),
            caption: None,
        }
    );
}

#[test]
fn file() {
    let c = json!({
        "title": "bao-cao-quy-3.pdf", "href": "https://file.example.invalid/f/abc",
        "thumb": "", "params": "{\"fileSize\":\"204800\",\"checksum\":\"00ff\",\"fileExt\":\"pdf\",\"fdata\":\"{}\",\"fType\":1}",
        "type": ""
    });
    let content = content_from_raw("share.file", &c);
    assert_eq!(
        content,
        Content::File {
            url: "https://file.example.invalid/f/abc".into(),
            name: "bao-cao-quy-3.pdf".into(),
            size: 204800,
        }
    );
    assert_eq!(preview_text(&content), "[Tệp] bao-cao-quy-3.pdf");
}

#[test]
fn sticker() {
    let c = json!({"id": 21345, "catId": 10301, "type": 7});
    assert_eq!(
        content_from_raw("chat.sticker", &c),
        Content::Sticker {
            id: 21345,
            category_id: 10301,
            url: None
        }
    );
    // Nội dung đôi khi là chuỗi JSON.
    let c = json!("{\"id\":\"7\",\"catId\":\"8\",\"url\":\"https://st.example.invalid/7.png\"}");
    assert_eq!(
        content_from_raw("chat.sticker", &c),
        Content::Sticker {
            id: 7,
            category_id: 8,
            url: Some("https://st.example.invalid/7.png".into())
        }
    );
}

#[test]
fn video_voice_gif() {
    let c = json!({
        "href": "https://video.example.invalid/v.mp4", "thumb": "https://video.example.invalid/v.jpg",
        "params": "{\"duration\":15500,\"video_width\":1280,\"video_height\":720}"
    });
    assert_eq!(
        content_from_raw("chat.video.msg", &c),
        Content::Video {
            height: Some(720),
            width: Some(1280),
            url: "https://video.example.invalid/v.mp4".into(),
            thumb_url: Some("https://video.example.invalid/v.jpg".into()),
            duration_ms: Some(15500),
            caption: None,
        }
    );
    let c = json!({"href": "https://voice.example.invalid/a.m4a", "params": "{\"duration\":4200}"});
    assert_eq!(
        content_from_raw("chat.voice", &c),
        Content::Voice {
            url: "https://voice.example.invalid/a.m4a".into(),
            duration_ms: Some(4200),
        }
    );
    let c = json!({"href": "https://gif.example.invalid/g.gif", "thumb": "https://gif.example.invalid/g.png",
                   "params": "{\"width\":200,\"height\":200}"});
    assert_eq!(
        content_from_raw("chat.gif", &c),
        Content::Gif {
            url: "https://gif.example.invalid/g.gif".into(),
            thumb_url: Some("https://gif.example.invalid/g.png".into()),
        }
    );
}

#[test]
fn link_and_card() {
    let c = json!({
        "title": "Tin tức hôm nay", "description": "Mô tả ngắn", "href": "https://news.example.invalid/a",
        "thumb": "https://news.example.invalid/a.jpg", "action": "recommened.link",
        "params": "{\"mediaTitle\":\"\",\"src\":\"news.example.invalid\"}", "type": ""
    });
    let content = content_from_raw("chat.recommended", &c);
    assert_eq!(
        content,
        Content::Link {
            url: "https://news.example.invalid/a".into(),
            title: Some("Tin tức hôm nay".into()),
            description: Some("Mô tả ngắn".into()),
            thumb_url: Some("https://news.example.invalid/a.jpg".into()),
        }
    );
    assert_eq!(preview_text(&content), "[Liên kết] Tin tức hôm nay");
    let card = json!({"title": "Bạn C", "description": "", "href": "", "action": "recommened.user",
                      "params": "{\"qrCodeUrl\":\"https://qr.example.invalid/c\"}"});
    assert_eq!(
        content_from_raw("chat.recommended", &card),
        Content::Unsupported {
            kind: "chat.recommended".into(),
            summary: "[Danh thiếp] Bạn C".into()
        }
    );
}

#[test]
fn unsupported_kinds() {
    let loc = json!({"title": "", "description": "1 Đường Giả, Quận Mẫu",
                     "params": "{\"latitude\":10.0,\"longitude\":106.0}"});
    // Phase 6.5: có toạ độ → Location (xem tests/phase65.rs); thiếu toạ độ → Unsupported.
    assert!(matches!(
        content_from_raw("chat.location.new", &loc),
        Content::Location { .. }
    ));
    let loc = json!({"title": "", "description": "1 Đường Giả, Quận Mẫu", "params": "{}"});
    assert_eq!(
        content_from_raw("chat.location.new", &loc),
        Content::Unsupported {
            kind: "chat.location.new".into(),
            summary: "[Vị trí] 1 Đường Giả, Quận Mẫu".into()
        }
    );
    let todo = json!({"title": "", "params": "{\"item\":{\"content\":\"Nộp báo cáo\"}}"});
    assert_eq!(
        preview_text(&content_from_raw("chat.todo", &todo)),
        "[Công việc] Nộp báo cáo"
    );
    assert_eq!(
        preview_text(&content_from_raw("chat.doodle", &json!({"href": "x"}))),
        label::DOODLE
    );
    assert_eq!(
        preview_text(&content_from_raw(
            "group.poll",
            &json!({"title": "Đi ăn gì?"})
        )),
        "[Bình chọn] Đi ăn gì?"
    );
    // Loại lạ: lấy chữ có sẵn, hoặc nhãn chung.
    assert_eq!(
        content_from_raw("chat.ecard", &json!({"title": "Chúc mừng sinh nhật"})),
        Content::Unsupported {
            kind: "chat.ecard".into(),
            summary: "Chúc mừng sinh nhật".into()
        }
    );
    assert_eq!(
        preview_text(&content_from_raw("chat.la", &json!({"x": [1, 2]}))),
        label::UNSUPPORTED
    );
}

#[test]
fn malformed_shapes_never_panic() {
    let shapes = [
        Value::Null,
        json!(42),
        json!([]),
        json!("không phải json"),
        json!({"href": 5, "params": "{hỏng"}),
        json!({"params": {"width": -5, "height": 1e30}}),
        json!({"id": "abc"}),
    ];
    for kind in [
        "webchat",
        "chat.photo",
        "share.file",
        "chat.sticker",
        "chat.video.msg",
        "chat.voice",
        "chat.gif",
        "chat.recommended",
        "chat.link",
        "chat.location.new",
        "chat.todo",
        "group.poll",
        "zzz",
        "",
    ] {
        for s in &shapes {
            let c = content_from_raw(kind, s);
            assert!(!preview_text(&c).is_empty(), "{kind} {s}");
        }
    }
    // Ảnh không có URL → Unsupported với nhãn ảnh.
    assert_eq!(
        content_from_raw("chat.photo", &json!({"params": "{hỏng"})),
        Content::Unsupported {
            kind: "chat.photo".into(),
            summary: label::IMAGE.into()
        }
    );
    // Kích thước âm / quá lớn → None, không panic.
    let c = content_from_raw(
        "chat.photo",
        &json!({"href": "https://p.example.invalid/a.jpg", "params": {"width": -5, "height": 1e30}}),
    );
    assert!(matches!(
        c,
        Content::Image {
            width: None,
            height: None,
            ..
        }
    ));
}

#[test]
fn previews() {
    let cases = [
        (
            Content::Text {
                text: "  dòng 1\n dòng 2 ".into(),
            },
            "dòng 1 dòng 2",
        ),
        (Content::Text { text: "  ".into() }, label::MESSAGE),
        (
            Content::Image {
                group_layout_id: None,
                url: "u".into(),
                thumb_url: None,
                width: None,
                height: None,
                caption: None,
            },
            "[Hình ảnh]",
        ),
        (
            Content::Sticker {
                id: 1,
                category_id: 2,
                url: None,
            },
            "[Sticker]",
        ),
        (
            Content::Video {
                height: None,
                width: None,
                url: "u".into(),
                thumb_url: None,
                duration_ms: None,
                caption: None,
            },
            "[Video]",
        ),
        (
            Content::Voice {
                url: "u".into(),
                duration_ms: None,
            },
            "[Tin nhắn thoại]",
        ),
        (
            Content::Gif {
                url: "u".into(),
                thumb_url: None,
            },
            "[GIF]",
        ),
        (
            Content::Link {
                url: "https://a.example.invalid".into(),
                title: None,
                description: None,
                thumb_url: None,
            },
            "[Liên kết] https://a.example.invalid",
        ),
    ];
    for (c, want) in cases {
        assert_eq!(preview_text(&c), want);
    }
}

// ---------------------------------------------------------------- tin nhắn

#[test]
fn incoming_user_message() {
    let m = message_from_raw(
        &raw(json!({
            "actionId": "1", "msgId": "7300000000000000010", "cliMsgId": "1700000000000",
            "msgType": "webchat", "uidFrom": FRIEND, "idTo": "0", "dName": "Bạn A",
            "ts": "1700000000123", "status": 1, "content": "chào nhé", "ttl": 0
        })),
        ThreadType::User,
        ME,
    );
    assert_eq!(m.id, "7300000000000000010");
    assert_eq!(m.client_id, "1700000000000");
    assert_eq!(m.thread_id, FRIEND);
    assert_eq!(m.thread_kind, ThreadKind::User);
    assert_eq!(m.sender_id, FRIEND);
    assert_eq!(m.sender_name.as_deref(), Some("Bạn A"));
    assert!(!m.is_self && !m.recalled);
    assert!(m.quote.is_none() && m.mentions.is_empty() && m.reactions.is_empty());
    assert_eq!(m.sent_at.unix_timestamp(), 1_700_000_000);
    assert_eq!(m.sent_at.millisecond(), 123);
    assert_eq!(m.sent_at.offset(), time::UtcOffset::UTC);
}

#[test]
fn self_message_from_other_device() {
    let m = message_from_raw(
        &raw(json!({
            "msgId": 7300000000000000011u64, "cliMsgId": 1700000000001u64, "msgType": "webchat",
            "uidFrom": "0", "idTo": FRIEND, "dName": "", "ts": "1700000000500", "content": "tôi đây"
        })),
        ThreadType::User,
        ME,
    );
    assert!(m.is_self);
    assert_eq!(m.sender_id, ME);
    assert_eq!(m.thread_id, FRIEND);
    assert_eq!(m.sender_name, None);
    assert_eq!(m.id, "7300000000000000011");
}

#[test]
fn group_message_with_quote_and_mentions() {
    let m = message_from_raw(
        &raw(json!({
            "msgId": "7300000000000000020", "cliMsgId": "1700000000002", "msgType": "webchat",
            "uidFrom": FRIEND, "idTo": GROUP, "dName": "Bạn A", "ts": "1700000001000",
            "content": "@Tất cả @Tôi xem ảnh này",
            "mentions": [
                {"uid": "-1", "pos": 0, "len": 7, "type": 1},
                {"uid": ME, "pos": 8, "len": 4, "type": 0},
                {"uid": "x", "pos": -1, "len": 3, "type": 0}
            ],
            "quote": {
                "ownerId": 0, "cliMsgId": 1699999999000u64, "globalMsgId": 7300000000000000001u64,
                "cliMsgType": 32, "ts": 1699999999000u64, "msg": "",
                "attach": "{\"href\":\"https://photo.example.invalid/q.jpg\",\"thumb\":\"\"}",
                "fromD": "Tôi", "ttl": 0
            }
        })),
        ThreadType::Group,
        ME,
    );
    assert_eq!(m.thread_id, GROUP);
    assert_eq!(m.thread_kind, ThreadKind::Group);
    assert_eq!(m.mentions.len(), 2);
    assert_eq!(
        (
            m.mentions[0].user_id.as_str(),
            m.mentions[0].pos,
            m.mentions[0].len
        ),
        ("-1", 0, 7)
    );
    assert_eq!(
        (
            m.mentions[1].user_id.as_str(),
            m.mentions[1].pos,
            m.mentions[1].len
        ),
        (ME, 8, 4)
    );
    let q = m.quote.unwrap();
    assert_eq!(q.message_id, "7300000000000000001");
    assert_eq!(q.client_id, "1699999999000");
    assert_eq!(q.sender_id, ME);
    assert_eq!(q.sender_name.as_deref(), Some("Tôi"));
    assert_eq!(q.text, "[Hình ảnh]");
}

#[test]
fn quote_texts() {
    let quote = |cli_type: Value, msg: &str, attach: Value| {
        let m = message_from_raw(
            &raw(json!({
                "msgId": "1", "cliMsgId": "2", "msgType": "webchat", "uidFrom": FRIEND, "idTo": "0",
                "ts": "1", "content": "trả lời",
                "quote": {"ownerId": FRIEND, "cliMsgId": 3, "globalMsgId": 4, "cliMsgType": cli_type,
                          "ts": 5, "msg": msg, "attach": attach, "fromD": "Bạn A"}
            })),
            ThreadType::User,
            ME,
        );
        m.quote.unwrap().text
    };
    assert_eq!(quote(json!(1), "tin gốc", json!("")), "tin gốc");
    assert_eq!(quote(json!(null), "", json!("")), label::MESSAGE);
    assert_eq!(quote(json!(36), "", json!("")), "[Sticker]");
    assert_eq!(
        quote(
            json!(46),
            "",
            json!({"title": "hop-dong.docx", "href": "https://file.example.invalid/x"})
        ),
        "[Tệp] hop-dong.docx"
    );
    assert_eq!(quote(json!(31), "", json!("")), "[Tin nhắn thoại]");
    assert_eq!(
        quote(json!(38), "https://a.example.invalid", json!("")),
        "[Liên kết] https://a.example.invalid"
    );
    assert_eq!(quote(json!(999), "lạ", json!("")), "lạ");
}

#[test]
fn recalled_message() {
    let m = message_from_raw(
        &raw(json!({
            "msgId": "8", "cliMsgId": "9", "msgType": "chat.undo", "uidFrom": FRIEND, "idTo": "0",
            "ts": "1700000000000",
            "content": {"globalMsgId": "7", "cliMsgId": "6", "deleteMsg": 1, "srcId": FRIEND, "destId": "0"}
        })),
        ThreadType::User,
        ME,
    );
    assert!(m.recalled);
    assert_eq!(
        m.content,
        Content::Unsupported {
            kind: KIND_RECALLED.into(),
            summary: label::RECALLED.into()
        }
    );
}

#[test]
fn media_message_preview() {
    let m = message_from_raw(
        &raw(json!({
            "msgId": "1", "cliMsgId": "2", "msgType": "chat.sticker", "uidFrom": FRIEND, "idTo": GROUP,
            "ts": "1", "content": {"id": 5, "catId": 6, "type": 7}
        })),
        ThreadType::Group,
        ME,
    );
    assert_eq!(preview_text(&m.content), "[Sticker]");
    let r = mapping::message_ref(&m);
    assert_eq!((r.msg_id.as_str(), r.cli_msg_id.as_str()), ("1", "2"));
}

// ---------------------------------------------------------------- reaction

#[test]
fn reaction_table() {
    assert_eq!(reaction_emoji("/-heart"), "❤️");
    assert_eq!(reaction_emoji("/-strong"), "👍");
    assert_eq!(reaction_emoji(":>"), "😆");
    assert_eq!(reaction_emoji(":o"), "😮");
    assert_eq!(reaction_emoji(":-(("), "😢");
    assert_eq!(reaction_emoji(":-h"), "😡");
    assert_eq!(reaction_emoji("/-beer"), "🍺");
    // Mã lạ: giữ nguyên, và đi được hai chiều.
    assert_eq!(reaction_emoji(":-f"), ":-f");
    assert_eq!(emoji_to_icon(":-f"), ":-f");
    // Ngược lại; bỏ qua U+FE0F.
    assert_eq!(emoji_to_icon("❤️"), "/-heart");
    assert_eq!(emoji_to_icon("❤"), "/-heart");
    assert_eq!(emoji_to_icon("👍"), "/-strong");
    assert_eq!(emoji_to_icon("🦀"), "🦀");
    for (icon, emoji) in mapping::REACTIONS {
        assert_eq!(emoji_to_icon(&reaction_emoji(icon)), *icon);
        assert_eq!(reaction_emoji(&emoji_to_icon(emoji)), *emoji);
    }
}

// ---------------------------------------------------------------- người dùng / nhóm

#[test]
fn users() {
    let p: zproto::types::Profile = serde_json::from_value(json!({
        "userId": ME, "displayName": "", "zaloName": "Tôi Zalo", "avatar": "https://ava.example.invalid/me.jpg",
        "phoneNumber": ""
    }))
    .unwrap();
    let u = user_from_profile(&p, false);
    assert_eq!(u.id, ME);
    assert_eq!(u.display_name, "Tôi Zalo");
    assert_eq!(
        u.avatar_url.as_deref(),
        Some("https://ava.example.invalid/me.jpg")
    );
    assert_eq!(u.phone, None);

    let z: zproto::types::friend::User = serde_json::from_value(json!({
        "userId": FRIEND, "displayName": "Bạn A", "zaloName": "A", "avatar": "",
        "phoneNumber": "0900000000", "isFr": 1
    }))
    .unwrap();
    let u = user_from_zalo_user(&z, mapping::is_friend_flag(&z));
    assert!(u.is_friend);
    assert_eq!(u.display_name, "Bạn A");
    assert_eq!(u.avatar_url, None);
    assert_eq!(u.phone.as_deref(), Some("0900000000"));

    let b: zproto::types::friend::UserBasic =
        serde_json::from_value(json!({"uid": "42", "zalo_name": "", "display_name": null}))
            .unwrap();
    let u = user_from_basic(&b);
    assert_eq!(u.display_name, "42");
    assert!(!u.is_friend);
}

#[test]
fn group() {
    let g: zproto::types::group::GroupInfo = serde_json::from_value(json!({
        "groupId": GROUP, "name": "Nhóm thử", "type": 1, "creatorId": FRIEND,
        "avt": "", "fullAvt": "https://ava.example.invalid/g.jpg",
        "memberIds": [], "adminIds": [ME], "memVerList": [format!("{FRIEND}_0"), format!("{ME}_1"), format!("{ME}_2")],
        "totalMember": 12
    }))
    .unwrap();
    let grp = group_from_info(&g);
    assert_eq!(grp.id, GROUP);
    assert_eq!(grp.name, "Nhóm thử");
    assert_eq!(
        grp.avatar_url.as_deref(),
        Some("https://ava.example.invalid/g.jpg")
    );
    assert_eq!(grp.creator_id.as_deref(), Some(FRIEND));
    assert_eq!(grp.admin_ids, [ME]);
    assert_eq!(grp.member_ids, [FRIEND, ME]);
    assert_eq!(grp.member_count, 12);

    let g: zproto::types::group::GroupInfo = serde_json::from_value(json!({
        "groupId": 5, "name": "N", "memberIds": ["1", 2], "totalMember": null
    }))
    .unwrap();
    let grp = group_from_info(&g);
    assert_eq!(grp.member_ids, ["1", "2"]);
    assert_eq!(grp.member_count, 2);
    assert_eq!(grp.creator_id, None);
}

#[test]
fn sticker_detail_to_info() {
    let d: zproto::types::misc::StickerDetail = serde_json::from_value(json!({
        "id": 23339, "cateId": "10425", "type": 7,
        "stickerUrl": "https://s.example.invalid/a.png",
        "stickerWebpUrl": ""
    }))
    .unwrap();
    let i = mapping::sticker_info(&d).unwrap();
    assert_eq!((i.id, i.category_id, i.kind), (23339, 10425, 7));
    assert_eq!(i.url.as_deref(), Some("https://s.example.invalid/a.png"));
    let none: zproto::types::misc::StickerDetail = serde_json::from_value(json!({})).unwrap();
    assert!(mapping::sticker_info(&none).is_none());
}
