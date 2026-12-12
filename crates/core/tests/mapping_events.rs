//! Event realtime (zproto) → `Change` (dữ liệu giả).

use nhan_core::mapping::{Change, changes_from_event, timestamp_from_ms};
use nhan_core::model::{Content, ThreadKind};
use serde_json::{Value, json};
use zproto::ThreadType;
use zproto::types::RawMessage;
use zproto::types::event::{
    Delivered, Event, FriendEvent, FriendEventKind, GroupEvent, GroupEventKind, Reaction, Seen,
    Typing,
};

const ME: &str = "5550000000000000001";
const FRIEND: &str = "1110000000000000002";
const GROUP: &str = "9990000000000000003";

fn raw(v: Value) -> RawMessage {
    serde_json::from_value(v).unwrap()
}

#[test]
fn message_event_upserts() {
    let ev = Event::Message {
        thread_type: ThreadType::User,
        msg: raw(json!({
            "msgId": "10", "cliMsgId": "11", "msgType": "webchat", "uidFrom": FRIEND, "idTo": "0",
            "dName": "Bạn A", "ts": "1700000000000", "content": "alo"
        })),
    };
    let changes = changes_from_event(&ev, ME);
    assert_eq!(changes.len(), 1);
    let Change::Upsert(m) = &changes[0] else {
        panic!("cần Upsert: {changes:?}")
    };
    assert_eq!(m.id, "10");
    assert_eq!(m.thread_id, FRIEND);
    assert_eq!(m.content, Content::Text { text: "alo".into() });
}

#[test]
fn undo_event_recalls() {
    let msg = raw(json!({
        "msgId": "20", "cliMsgId": "21", "msgType": "chat.undo", "uidFrom": "0", "idTo": GROUP,
        "ts": "1700000000000",
        "content": {"globalMsgId": "7300000000000000005", "cliMsgId": "1699999999999", "deleteMsg": 1,
                    "srcId": ME, "destId": GROUP}
    }));
    let undo = msg.undo().unwrap();
    let ev = Event::Undo {
        thread_type: ThreadType::Group,
        msg,
        undo,
    };
    assert_eq!(
        changes_from_event(&ev, ME),
        [Change::Recall {
            thread_id: GROUP.into(),
            thread_kind: ThreadKind::Group,
            message_id: "7300000000000000005".into(),
            client_id: "1699999999999".into(),
            by: ME.into(),
        }]
    );
}

#[test]
fn old_messages_mix_upsert_and_recall() {
    let ev = Event::OldMessages {
        thread_type: ThreadType::User,
        msgs: vec![
            raw(
                json!({"msgId": "1", "cliMsgId": "2", "msgType": "webchat", "uidFrom": FRIEND,
                       "idTo": "0", "ts": "1", "content": "a"}),
            ),
            raw(
                json!({"msgId": "3", "cliMsgId": "4", "msgType": "chat.undo", "uidFrom": FRIEND,
                       "idTo": "0", "ts": "2",
                       "content": {"globalMsgId": "1", "cliMsgId": "2", "deleteMsg": 1}}),
            ),
        ],
    };
    let changes = changes_from_event(&ev, ME);
    assert_eq!(changes.len(), 2);
    assert!(matches!(&changes[0], Change::Upsert(m) if m.id == "1"));
    assert!(matches!(
        &changes[1],
        Change::Recall { message_id, thread_id, by, .. }
            if message_id == "1" && thread_id == FRIEND && by == FRIEND
    ));
}

fn reaction(uid_from: &str, id_to: &str, icon: &str) -> Reaction {
    Reaction::from_value(json!({
        "actionId": 1, "msgId": "90", "cliMsgId": 91, "msgType": "reaction",
        "uidFrom": uid_from, "idTo": id_to, "ts": "1700000000777", "ttl": 0,
        "content": format!(
            "{{\"rMsg\":[{{\"gMsgID\":\"7300000000000000030\",\"cMsgID\":\"1700000000030\",\"msgType\":1}}],\"rIcon\":\"{icon}\",\"rType\":5,\"source\":6}}"
        )
    }))
    .unwrap()
}

#[test]
fn reaction_from_friend_and_self() {
    let ev = Event::Reaction {
        thread_type: ThreadType::User,
        reaction: reaction(FRIEND, "0", "/-heart"),
    };
    assert_eq!(
        changes_from_event(&ev, ME),
        [Change::Reaction {
            thread_id: FRIEND.into(),
            thread_kind: ThreadKind::User,
            message_id: "7300000000000000030".into(),
            client_id: "1700000000030".into(),
            user_id: FRIEND.into(),
            emoji: Some("❤️".into()),
            at: timestamp_from_ms(1_700_000_000_777),
        }]
    );

    // Mình gỡ reaction từ thiết bị khác.
    let ev = Event::Reaction {
        thread_type: ThreadType::User,
        reaction: reaction("0", FRIEND, ""),
    };
    let changes = changes_from_event(&ev, ME);
    assert!(matches!(
        &changes[..],
        [Change::Reaction { user_id, thread_id, emoji: None, .. }] if user_id == ME && thread_id == FRIEND
    ));

    // Reaction cũ trong nhóm.
    let ev = Event::OldReactions {
        thread_type: ThreadType::Group,
        reactions: vec![
            reaction(FRIEND, GROUP, ":>"),
            reaction(FRIEND, GROUP, "/-strong"),
        ],
    };
    let emojis: Vec<_> = changes_from_event(&ev, ME)
        .into_iter()
        .map(|c| match c {
            Change::Reaction {
                emoji, thread_id, ..
            } => {
                assert_eq!(thread_id, GROUP);
                emoji.unwrap()
            }
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(emojis, ["😆", "👍"]);
}

#[test]
fn typing() {
    let t = Typing::parse(
        "gtyping",
        &format!(r#""uid":"{FRIEND}","ts":"1700000000999","isPC":1,"gid":"{GROUP}""#),
    )
    .unwrap()
    .unwrap();
    assert_eq!(
        changes_from_event(&Event::Typing(t), ME),
        [Change::Typing {
            thread_id: GROUP.into(),
            thread_kind: ThreadKind::Group,
            user_id: FRIEND.into(),
            at: timestamp_from_ms(1_700_000_000_999),
        }]
    );
}

#[test]
fn seen_and_delivered() {
    let s = Seen::from_value(
        ThreadType::User,
        json!({"idTo": FRIEND, "msgId": "50", "realMsgId": "51"}),
        ME,
    )
    .unwrap();
    assert_eq!(
        changes_from_event(&Event::Seen(s), ME),
        [Change::Seen {
            thread_id: FRIEND.into(),
            thread_kind: ThreadKind::User,
            message_id: "50".into(),
            user_ids: vec![FRIEND.into()],
            by_self: false,
        }]
    );
    let s = Seen::from_value(
        ThreadType::Group,
        json!({"msgId": "52", "groupId": GROUP, "seenUids": [FRIEND, ME]}),
        ME,
    )
    .unwrap();
    assert!(matches!(
        &changes_from_event(&Event::Seen(s), ME)[..],
        [Change::Seen { by_self: true, user_ids, .. }] if user_ids.len() == 2
    ));
    let d = Delivered::from_value(
        ThreadType::User,
        json!({"msgId": "53", "seen": 0, "deliveredUids": [FRIEND], "seenUids": [], "mSTs": 1}),
        ME,
    )
    .unwrap();
    assert_eq!(
        changes_from_event(&Event::Delivered(d), ME),
        [Change::Delivered {
            thread_id: FRIEND.into(),
            thread_kind: ThreadKind::User,
            message_id: "53".into(),
            user_ids: vec![FRIEND.into()],
            seen: false,
            by_self: false,
        }]
    );
}

#[test]
fn group_and_friend_events() {
    let g = GroupEvent::new(
        "update",
        json!({"groupId": GROUP, "groupName": "Tên mới", "sourceId": ME}),
        ME,
    );
    assert_eq!(
        changes_from_event(&Event::Group(g), ME),
        [Change::GroupUpdated {
            group_id: GROUP.into(),
            kind: GroupEventKind::Update,
            act: "update".into(),
            is_self: true,
        }]
    );
    let f = FriendEvent::new("add", json!(FRIEND), ME);
    assert_eq!(
        changes_from_event(&Event::Friend(f), ME),
        [Change::FriendUpdated {
            user_id: FRIEND.into(),
            kind: FriendEventKind::Add,
            is_self: false,
        }]
    );
    // Không xác định được ID → bỏ.
    let g = GroupEvent::new("update", json!({}), ME);
    assert!(changes_from_event(&Event::Group(g), ME).is_empty());
}

#[test]
fn control_events_produce_nothing() {
    for ev in [
        Event::Connected,
        Event::DuplicateConnection,
        Event::Disconnected {
            code: 1006,
            reason: String::new(),
            retry_in: None,
        },
        Event::FileDone {
            file_id: "1".into(),
            file_url: "https://f.example.invalid/1".into(),
        },
        Event::Unknown {
            cmd: 9,
            sub_cmd: 0,
            data: Value::Null,
        },
    ] {
        assert!(changes_from_event(&ev, ME).is_empty());
    }
}
