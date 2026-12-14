//! Phase 6.5: mapping nội dung mới (danh thiếp, vị trí, bình chọn, nhắc hẹn), cài đặt nhóm,
//! ngày sinh, bình chọn, bảng tin, thẻ phân loại, và Store (tên gợi nhớ, cài đặt nhóm, thẻ).
//! Dữ liệu giả; hình dạng tin nhận **đoán** khi zca-js không mô tả (ghi chú ở từng test).

use nhan_core::mapping::{
    Change, board_item, changes_from_event, content_from_raw, dob_from_raw, gender_from_raw,
    group_from_info, group_settings_from_raw, group_settings_update, labels_from_raw, poll_detail,
    preview_text,
};
use nhan_core::model::{
    BoardItem, Content, Gender, Group, GroupSettings, Label, Message, SendStatus, ThreadKind, User,
};
use nhan_core::store::{Store, StoredLabels};
use serde_json::json;
use shared::Timestamp;
use zproto::types::board::{Labels, ListBoard, PollDetail as RawPollDetail};
use zproto::types::event::{Event, GroupEvent};
use zproto::types::group::GroupInfo;

const ME: &str = "5550000000000000001";
const FRIEND: &str = "1110000000000000002";
const GROUP: &str = "9990000000000000003";

// ---------------------------------------------------------------- nội dung

#[test]
fn contact_card() {
    // Đoán: `sendCard` gửi msgInfo {contactUid, qrCodeUrl, phone}; bên nhận giả định giữ trong
    // params.
    let card = json!({
        "title": "Bạn C", "description": "", "href": "", "action": "recommened.user",
        "thumb": "https://ava.example.invalid/c.jpg",
        "params": "{\"contactUid\":\"1110000000000000009\",\"qrCodeUrl\":\"https://qr.example.invalid/c\",\"phone\":\"0900000000\"}"
    });
    let c = content_from_raw("chat.recommended", &card);
    assert_eq!(
        c,
        Content::Contact {
            user_id: "1110000000000000009".into(),
            name: "Bạn C".into(),
            avatar_url: Some("https://ava.example.invalid/c.jpg".into()),
            phone: Some("0900000000".into()),
        }
    );
    assert_eq!(preview_text(&c), "[Danh thiếp] Bạn C");
    // uid ở description (toàn chữ số), không có tên → tên = uid.
    let card = json!({"action": "recommened.user", "description": "123456"});
    assert_eq!(
        content_from_raw("chat.recommended", &card),
        Content::Contact {
            user_id: "123456".into(),
            name: "123456".into(),
            avatar_url: None,
            phone: None,
        }
    );
}

#[test]
fn location() {
    let loc = json!({"title": "Quán cà phê", "description": "1 Đường Giả, Quận Mẫu",
                     "params": "{\"latitude\":\"10.7769\",\"longitude\":106.7009}"});
    assert_eq!(
        content_from_raw("chat.location.new", &loc),
        Content::Location {
            lat: 10.7769,
            lng: 106.7009,
            title: Some("Quán cà phê".into()),
            address: Some("1 Đường Giả, Quận Mẫu".into()),
        }
    );
    // Toạ độ ngoài phạm vi / (0,0) → Unsupported.
    for params in [
        "{\"latitude\":100,\"longitude\":0}",
        "{\"latitude\":0,\"longitude\":0}",
        "{\"latitude\":\"abc\",\"longitude\":1}",
    ] {
        let loc = json!({"description": "X", "params": params});
        assert!(
            matches!(
                content_from_raw("chat.location.new", &loc),
                Content::Unsupported { .. }
            ),
            "{params}"
        );
    }
}

#[test]
fn poll_content() {
    // Đoán: id bình chọn nằm trong params (trực tiếp hoặc lồng chuỗi JSON).
    let p = json!({"title": "Đi ăn gì?", "params": "{\"pollId\":777}"});
    assert_eq!(
        content_from_raw("group.poll", &p),
        Content::Poll {
            poll_id: 777,
            question: "Đi ăn gì?".into()
        }
    );
    let p = json!({"title": "", "params": {"actions": [{"data": "{\"poll_id\":\"888\",\"question\":\"Mấy giờ?\"}"}]}});
    let c = content_from_raw("group.poll", &p);
    assert_eq!(
        c,
        Content::Poll {
            poll_id: 888,
            question: "Mấy giờ?".into()
        }
    );
    assert_eq!(preview_text(&c), "[Bình chọn] Mấy giờ?");
}

#[test]
fn reminders() {
    let todo = json!({"title": "", "params": "{\"item\":{\"content\":\"Nộp báo cáo\",\"dueDate\":1700000000000}}"});
    let c = content_from_raw("chat.todo", &todo);
    assert_eq!(
        c,
        Content::Reminder {
            title: "Nộp báo cáo".into(),
            at: Some(Timestamp::from_unix_timestamp(1_700_000_000).unwrap()),
        }
    );
    assert_eq!(preview_text(&c), "[Công việc] Nộp báo cáo");
    // Đoán: nhắc hẹn nhóm dưới msgType chứa "remind".
    let r = json!({"title": "Họp nhóm", "params": "{\"startTime\":1700000000}"});
    assert!(matches!(
        content_from_raw("group.remind", &r),
        Content::Reminder { ref title, at: Some(_) } if title == "Họp nhóm"
    ));
    // Không có tiêu đề → Unsupported.
    assert!(matches!(
        content_from_raw("chat.todo", &json!({"params": "{}"})),
        Content::Unsupported { .. }
    ));
}

#[test]
fn poll_event_emits_poll_updated() {
    // `GroupTopicPollParams` của zca-js: topic type 3, params.pollId.
    let g = GroupEvent::new(
        "update_board",
        json!({"groupId": GROUP, "sourceId": FRIEND,
               "groupTopic": {"type": 3, "params": "{\"pollId\":42}"}}),
        ME,
    );
    let changes = changes_from_event(&Event::Group(g), ME);
    assert!(matches!(changes[0], Change::GroupUpdated { .. }));
    assert!(changes.contains(&Change::PollUpdated {
        group_id: GROUP.into(),
        poll_id: 42
    }));
}

// ---------------------------------------------------------------- nhóm, hồ sơ

#[test]
fn group_settings_mapping() {
    let g: GroupInfo = serde_json::from_value(json!({
        "groupId": GROUP, "name": "N", "creatorId": ME, "adminIds": [],
        "setting": {"blockName": 1, "signAdminMsg": 0, "addMemberOnly": 0, "setTopicOnly": 1,
                    "enableMsgHistory": 1, "joinAppr": "1", "lockCreatePost": 0,
                    "lockCreatePoll": 1, "lockSendMsg": 0, "lockViewMember": 1,
                    "bannFeature": 0, "dirtyMedia": 0, "banDuration": 0}
    }))
    .unwrap();
    let s = group_from_info(&g).settings.unwrap();
    let want = GroupSettings {
        lock_rename: true,
        sign_admin_msg: false,
        admin_only_pin: true,
        new_members_see_history: true,
        join_approval: true,
        lock_create_note: false,
        lock_create_poll: true,
        lock_send_msg: false,
        lock_view_members: true,
    };
    assert_eq!(s, want);
    assert_eq!(group_settings_from_raw(g.setting.as_ref().unwrap()), want);
    let u = group_settings_update(&want);
    assert!(u.block_name && u.set_topic_only && u.enable_msg_history && u.join_appr);
    assert!(u.lock_create_poll && u.lock_view_member);
    assert!(!u.sign_admin_msg && !u.lock_create_post && !u.lock_send_msg);
    // Không có setting → None (chưa biết).
    let g: GroupInfo = serde_json::from_value(json!({"groupId": GROUP})).unwrap();
    assert_eq!(group_from_info(&g).settings, None);
}

#[test]
fn dob_and_gender() {
    // Live 2026-12-14: `sdob` dạng "dd/mm/yyyy".
    assert_eq!(
        dob_from_raw(Some("05/09/1999"), None).as_deref(),
        Some("1999-09-05")
    );
    assert_eq!(dob_from_raw(Some("31/02/1999"), None), None);
    // Không có sdob → dob (giây Unix, nửa đêm giờ VN = 17:00 UTC hôm trước).
    assert_eq!(
        dob_from_raw(None, Some(936_464_400)).as_deref(),
        Some("1999-09-05")
    );
    assert_eq!(
        dob_from_raw(Some(""), Some(936_464_400_000)).as_deref(),
        Some("1999-09-05")
    );
    assert_eq!(dob_from_raw(None, Some(0)), None);
    assert_eq!(gender_from_raw(Some(0)), Gender::Male);
    assert_eq!(gender_from_raw(Some(1)), Gender::Female);
    assert_eq!(gender_from_raw(None), Gender::Unknown);
}

// ---------------------------------------------------------------- bình chọn, bảng tin, thẻ

fn raw_poll(expired: i64) -> RawPollDetail {
    serde_json::from_value(json!({
        "creator": FRIEND, "question": "Đi ăn gì?",
        "options": [
            {"content": "Phở", "votes": 2, "voted": false, "voters": [ME, FRIEND], "option_id": 11},
            {"content": "Bún", "votes": 1, "voted": false, "voters": [FRIEND], "option_id": 12}
        ],
        "closed": false, "poll_id": 777, "allow_multi_choices": true,
        "allow_add_new_option": false, "is_anonymous": false,
        "created_time": 1_700_000_000_000i64, "expired_time": expired
    }))
    .unwrap()
}

#[test]
fn poll_detail_mapping() {
    let now = 1_700_000_100_000;
    let d = poll_detail(&raw_poll(0), GROUP, ME, now);
    assert_eq!(d.id, 777);
    assert_eq!(d.group_id, GROUP);
    assert_eq!(d.creator_id.as_deref(), Some(FRIEND));
    assert!(d.multi_choice && !d.closed && d.expires_at.is_none());
    assert!(d.options[0].voted && !d.options[1].voted);
    assert_eq!(d.options[0].votes, 2);
    // num_vote thiếu → số người bỏ phiếu khác nhau.
    assert_eq!(d.total_voters, 2);
    // Hết hạn → closed.
    let d = poll_detail(&raw_poll(now - 1), GROUP, ME, now);
    assert!(d.closed && d.expires_at.is_some());
}

#[test]
fn board_items() {
    // Hình dạng theo models/Board.d.ts của zca-js; `params` của topic là chuỗi JSON.
    let b: ListBoard = serde_json::from_value(json!({
        "items": [
            {"boardType": 1, "data": {"id": "n1", "type": 0, "params": "{\"title\":\"Lịch họp\"}",
                                      "creatorId": FRIEND, "createTime": 1_700_000_000_000i64}},
            {"boardType": 2, "data": {"id": "p1", "type": 2,
                                      "params": "{\"title\":\"Tin quan trọng\",\"msg_type\":1,\"global_msg_id\":\"555\",\"senderUid\":\"1110000000000000002\"}",
                                      "createTime": 1_700_000_001_000i64}},
            {"boardType": 3, "data": {"poll_id": 777, "question": "Đi ăn gì?", "created_time": 1_700_000_002_000i64}},
            {"boardType": 9, "data": {}}
        ],
        "count": 4
    }))
    .unwrap();
    let items: Vec<(BoardItem, i64)> = b
        .items
        .iter()
        .filter_map(|it| board_item(&it.entry()))
        .collect();
    assert_eq!(items.len(), 3);
    assert!(
        matches!(&items[0].0, BoardItem::Note { id, title, .. } if id == "n1" && title == "Lịch họp")
    );
    assert!(
        matches!(&items[1].0, BoardItem::PinnedMessage { message_id, sender_id, preview }
            if message_id == "555" && sender_id == FRIEND && preview == "Tin quan trọng")
    );
    assert_eq!(
        items[2].0,
        BoardItem::Poll {
            poll_id: 777,
            question: "Đi ăn gì?".into()
        }
    );
    assert_eq!(items[2].1, 1_700_000_002_000);
}

#[test]
fn labels_mapping() {
    // `labelData` là chuỗi JSON (live 2026-12-14: có 6 thẻ, version 1). Dạng id hội thoại đoán.
    let raw: Labels = serde_json::from_value(json!({
        "labelData": "[{\"id\":1,\"text\":\"Khách hàng\",\"textKey\":\"\",\"conversations\":[\"g9990000000000000003\",\"1110000000000000002\",\"u123\"],\"color\":\"#FF6905\",\"offset\":0,\"emoji\":\"\",\"createTime\":0},{\"id\":2,\"text\":\"Gia đình\",\"conversations\":[],\"color\":\"00AA00\",\"emoji\":\"🏠\"}]",
        "version": 3, "lastUpdateTime": 1_700_000_000_000i64
    }))
    .unwrap();
    assert_eq!(raw.version, 3);
    let labels = labels_from_raw(&raw);
    assert_eq!(
        labels,
        [
            Label {
                id: 1,
                text: "Khách hàng".into(),
                color: "#FF6905".into(),
                emoji: None,
                thread_ids: vec![GROUP.into(), FRIEND.into(), "123".into()],
            },
            Label {
                id: 2,
                text: "Gia đình".into(),
                color: "#00AA00".into(),
                emoji: Some("🏠".into()),
                thread_ids: vec![],
            }
        ]
    );
}

// ---------------------------------------------------------------- Store

fn user(id: &str, name: &str) -> User {
    User {
        id: id.into(),
        display_name: name.into(),
        avatar_url: None,
        phone: None,
        is_friend: true,
    }
}

fn group(settings: Option<GroupSettings>) -> Group {
    Group {
        id: GROUP.into(),
        name: "Nhóm".into(),
        avatar_url: None,
        creator_id: Some(ME.into()),
        admin_ids: vec![],
        member_ids: vec![ME.into(), FRIEND.into()],
        member_count: 2,
        settings,
    }
}

fn msg(id: &str, thread: &str, kind: ThreadKind, content: Content) -> Message {
    Message {
        styles: Vec::new(),
        ttl_ms: None,
        urgency: Default::default(),
        id: id.into(),
        client_id: format!("c{id}"),
        thread_id: thread.into(),
        thread_kind: kind,
        sender_id: FRIEND.into(),
        sender_name: None,
        is_self: false,
        content,
        quote: None,
        mentions: vec![],
        reactions: vec![],
        recalled: false,
        status: SendStatus::Sent,
        sent_at: Timestamp::from_unix_timestamp(1_700_000_000).unwrap(),
    }
}

#[test]
fn aliases_rename_everywhere() {
    let s = Store::open_in_memory().unwrap();
    s.upsert_users(&[user(FRIEND, "Bạn A"), user("200", "Bạn B")])
        .unwrap();
    s.insert_message(
        &msg(
            "m1",
            FRIEND,
            ThreadKind::User,
            Content::Text { text: "alo".into() },
        ),
        true,
    )
    .unwrap();
    s.set_alias(FRIEND, Some("  Zeta  ")).unwrap();
    assert_eq!(s.alias(FRIEND).unwrap().as_deref(), Some("Zeta"));
    assert_eq!(s.user(FRIEND).unwrap().unwrap().display_name, "Zeta");
    assert_eq!(s.user_zalo_name(FRIEND).unwrap().as_deref(), Some("Bạn A"));
    // Sắp xếp theo tên hiển thị (tên gợi nhớ).
    let names: Vec<String> = s
        .friends()
        .unwrap()
        .into_iter()
        .map(|u| u.display_name)
        .collect();
    assert_eq!(names, ["Bạn B", "Zeta"]);
    let conv = s.list_conversations().unwrap();
    assert_eq!(conv[0].title, "Zeta");
    // Xoá (rỗng) → tên Zalo.
    s.set_alias(FRIEND, Some(" ")).unwrap();
    assert_eq!(s.alias(FRIEND).unwrap(), None);
    assert_eq!(s.user(FRIEND).unwrap().unwrap().display_name, "Bạn A");
    // Thay toàn bộ từ máy chủ.
    s.replace_aliases(&[("200".into(), "Bé B".into())]).unwrap();
    assert_eq!(s.user("200").unwrap().unwrap().display_name, "Bé B");
    assert_eq!(s.alias(FRIEND).unwrap(), None);
    s.wipe().unwrap();
    assert_eq!(s.alias("200").unwrap(), None);
}

#[test]
fn group_settings_persist() {
    let s = Store::open_in_memory().unwrap();
    let st = GroupSettings {
        join_approval: true,
        lock_create_poll: true,
        ..GroupSettings::default()
    };
    s.upsert_groups(&[group(Some(st))]).unwrap();
    assert_eq!(s.group(GROUP).unwrap().unwrap().settings, Some(st));
    // `None` (chưa biết) không xoá cài đặt đã lưu.
    s.upsert_groups(&[group(None)]).unwrap();
    assert_eq!(s.group(GROUP).unwrap().unwrap().settings, Some(st));
    s.delete_thread(GROUP).unwrap();
    s.upsert_groups(&[group(None)]).unwrap();
    assert_eq!(s.group(GROUP).unwrap().unwrap().settings, None);
}

#[test]
fn labels_and_poll_group_in_store() {
    let s = Store::open_in_memory().unwrap();
    assert_eq!(s.labels().unwrap(), StoredLabels::default());
    let stored = StoredLabels {
        version: 4,
        labels: vec![Label {
            id: 1,
            text: "Công việc".into(),
            color: "#123456".into(),
            emoji: None,
            thread_ids: vec![GROUP.into()],
        }],
    };
    s.save_labels(&stored).unwrap();
    assert_eq!(s.labels().unwrap(), stored);
    // JSON hỏng → rỗng, không lỗi.
    s.kv_set(nhan_core::store::LABELS_KEY, "{hỏng").unwrap();
    assert_eq!(s.labels().unwrap(), StoredLabels::default());

    s.insert_message(
        &msg(
            "p1",
            GROUP,
            ThreadKind::Group,
            Content::Poll {
                poll_id: 777,
                question: "Đi ăn gì?".into(),
            },
        ),
        false,
    )
    .unwrap();
    assert_eq!(s.poll_group(777).unwrap().as_deref(), Some(GROUP));
    assert_eq!(s.poll_group(778).unwrap(), None);
    assert_eq!(s.poll_group(u64::MAX).unwrap(), None);
}

#[test]
fn reopen_file_db_keeps_v3_tables() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nhan.db");
    {
        let s = Store::open(&path).unwrap();
        s.upsert_users(&[user(FRIEND, "Bạn A")]).unwrap();
        s.set_alias(FRIEND, Some("A thân")).unwrap();
        s.upsert_groups(&[group(Some(GroupSettings::default()))])
            .unwrap();
    }
    for _ in 0..2 {
        let s = Store::open(&path).unwrap();
        assert_eq!(s.alias(FRIEND).unwrap().as_deref(), Some("A thân"));
        assert!(s.group(GROUP).unwrap().unwrap().settings.is_some());
    }
}
