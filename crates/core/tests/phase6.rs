//! Phase 6: lời mời kết bạn, rời nhóm, cài đặt, migration v1→v2, dung lượng / xoá cache.
//! Chỉ dữ liệu giả và event realtime giả (không mạng, không Zalo).

use nhan_core::mapping::{Change, changes_from_event};
use nhan_core::model::{Content, Group, Message, SendStatus, Settings, Theme, ThreadKind, User};
use nhan_core::paths::AppPaths;
use nhan_core::ratelimit::RateLimiter;
use nhan_core::session::SessionStore;
use nhan_core::store::{SCHEMA_VERSION, Store, ThreadMeta};
use nhan_core::{AppEvent, Core};
use serde_json::json;
use shared::Timestamp;
use tokio::sync::broadcast::Receiver;
use zproto::Event;
use zproto::types::event::{FriendEvent, FriendEventKind, GroupEvent};

const ME: &str = "me";

fn ts(ms: i64) -> Timestamp {
    Timestamp::from_unix_timestamp_nanos(i128::from(ms) * 1_000_000).unwrap()
}

fn user(id: &str, name: &str, friend: bool) -> User {
    User {
        id: id.into(),
        display_name: name.into(),
        avatar_url: None,
        phone: None,
        is_friend: friend,
    }
}

fn text_msg(id: &str, thread: &str, kind: ThreadKind, text: &str, ms: i64) -> Message {
    Message {
        styles: Vec::new(),
        ttl_ms: None,
        urgency: Default::default(),
        id: id.into(),
        client_id: format!("c{id}"),
        thread_id: thread.into(),
        thread_kind: kind,
        sender_id: "alice".into(),
        sender_name: None,
        is_self: false,
        content: Content::Text { text: text.into() },
        quote: None,
        mentions: vec![],
        reactions: vec![],
        recalled: false,
        status: SendStatus::Sent,
        sent_at: ts(ms),
    }
}

/// Core chưa đăng nhập (mọi lệnh mạng bị bỏ qua) nhưng đã biết uid để áp event giả.
fn core_in(dir: &std::path::Path) -> Core {
    let paths = AppPaths::at(dir);
    paths.ensure().unwrap();
    let store = Store::open(&paths.db_path).unwrap();
    let sessions = SessionStore::new(&paths, "nhan-test-phase6");
    let core = Core::with_parts_at(paths, store, sessions, RateLimiter::default());
    core.set_own_id_for_test(ME);
    core
}

fn drain(rx: &mut Receiver<AppEvent>) -> Vec<AppEvent> {
    let mut out = Vec::new();
    while let Ok(ev) = rx.try_recv() {
        out.push(ev);
    }
    out
}

fn friend_event(act: &str, data: serde_json::Value) -> Event {
    Event::Friend(FriendEvent::new(act, data, ME))
}

// ------------------------------------------------------------------ mapping

#[test]
fn request_event_maps_to_received_request_with_message() {
    let ev = friend_event(
        "req_v2",
        json!({"fromUid": "bob", "toUid": ME, "src": 30, "message": "  Chào bạn  "}),
    );
    assert_eq!(
        changes_from_event(&ev, ME),
        [Change::FriendRequestReceived {
            user_id: "bob".into(),
            message: "Chào bạn".into(),
        }]
    );
    // Lời mời do chính mình gửi (thiết bị khác) → không phải lời mời đã nhận.
    let ev = friend_event(
        "req_v2",
        json!({"fromUid": ME, "toUid": "bob", "message": "hi"}),
    );
    assert_eq!(
        changes_from_event(&ev, ME),
        [Change::FriendUpdated {
            user_id: "bob".into(),
            kind: FriendEventKind::Request,
            is_self: true,
        }]
    );
}

#[test]
fn leave_event_with_me_maps_to_group_left() {
    let ev = Event::Group(GroupEvent::new(
        "leave",
        json!({"groupId": "g1", "sourceId": ME, "updateMembers": [{"id": ME, "dName": "Tôi"}]}),
        ME,
    ));
    assert_eq!(
        changes_from_event(&ev, ME),
        [Change::GroupLeft {
            group_id: "g1".into()
        }]
    );
    // Mình mời người khác ra → chỉ là nhóm thay đổi.
    let ev = Event::Group(GroupEvent::new(
        "remove_member",
        json!({"groupId": "g1", "sourceId": ME, "updateMembers": [{"id": "bob"}]}),
        ME,
    ));
    assert!(matches!(
        changes_from_event(&ev, ME)[..],
        [Change::GroupUpdated { .. }]
    ));
}

// ------------------------------------------------------------------ lời mời kết bạn

#[tokio::test]
async fn friend_request_lifecycle() {
    let dir = tempfile::tempdir().unwrap();
    let core = core_in(dir.path());
    let mut rx = core.subscribe();
    core.with_store(|s| s.upsert_users(&[user("bob", "Bob", false)]))
        .unwrap();

    // Nhận lời mời từ Bob (đã có hồ sơ) và Carol (chưa có hồ sơ → tên là id).
    core.handle_event(&friend_event(
        "req_v2",
        json!({"fromUid": "bob", "toUid": ME, "message": "Chào bạn"}),
    ))
    .await;
    core.handle_event(&friend_event(
        "req_v2",
        json!({"fromUid": "carol", "toUid": ME, "message": ""}),
    ))
    .await;
    assert!(
        drain(&mut rx)
            .iter()
            .any(|e| matches!(e, AppEvent::ContactsChanged))
    );
    let reqs = core.friend_requests().unwrap();
    assert_eq!(reqs.len(), 2);
    let bob = reqs.iter().find(|r| r.user.id == "bob").unwrap();
    assert_eq!(bob.user.display_name, "Bob");
    assert_eq!(bob.message, "Chào bạn");
    let carol = reqs.iter().find(|r| r.user.id == "carol").unwrap();
    assert_eq!(carol.user.display_name, "carol");
    assert!(!carol.user.is_friend);

    // Carol rút lời mời.
    core.handle_event(&friend_event(
        "undo_req",
        json!({"fromUid": "carol", "toUid": ME}),
    ))
    .await;
    let reqs = core.friend_requests().unwrap();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].user.id, "bob");

    // Đồng ý (ở thiết bị khác) → event `add` → hết lời mời, Bob thành bạn.
    core.handle_event(&friend_event("add", json!("bob"))).await;
    assert!(core.friend_requests().unwrap().is_empty());
    assert!(core.user("bob").unwrap().unwrap().is_friend);
    assert_eq!(core.friends().unwrap().len(), 1);

    // Huỷ kết bạn → bỏ cờ bạn bè.
    core.handle_event(&friend_event("remove", json!("bob")))
        .await;
    assert!(!core.user("bob").unwrap().unwrap().is_friend);
    assert!(core.friends().unwrap().is_empty());

    // Lời mời mới rồi bị từ chối.
    core.handle_event(&friend_event(
        "req_v2",
        json!({"fromUid": "dave", "toUid": ME, "message": "x"}),
    ))
    .await;
    assert_eq!(core.friend_requests().unwrap().len(), 1);
    core.handle_event(&friend_event(
        "reject",
        json!({"fromUid": ME, "toUid": "dave"}),
    ))
    .await;
    assert!(core.friend_requests().unwrap().is_empty());
}

#[test]
fn friend_requests_store_order_replace_and_keep_relation() {
    let s = Store::open_in_memory().unwrap();
    s.upsert_users(&[User {
        phone: Some("84900000000".into()),
        ..user("a", "An", true)
    }])
    .unwrap();
    s.upsert_friend_request("a", "cũ", ts(1_000)).unwrap();
    s.upsert_friend_request("b", "mới", ts(2_000)).unwrap();
    let r = s.friend_requests().unwrap();
    assert_eq!(
        r.iter().map(|r| r.user.id.as_str()).collect::<Vec<_>>(),
        ["b", "a"]
    );
    assert!(s.has_friend_request("a").unwrap());

    s.replace_friend_requests(&[("c".into(), "hi".into(), ts(3_000))])
        .unwrap();
    let r = s.friend_requests().unwrap();
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].received_at, ts(3_000));
    assert!(!s.remove_friend_request("a").unwrap());

    // Hồ sơ không mang quan hệ không được xoá cờ bạn / số điện thoại đã biết.
    s.upsert_users_keep_relation(&[user("a", "An mới", false)])
        .unwrap();
    let a = s.user("a").unwrap().unwrap();
    assert_eq!(a.display_name, "An mới");
    assert!(a.is_friend);
    assert_eq!(a.phone.as_deref(), Some("84900000000"));

    // Danh sách bạn mới thay thế cũ.
    s.replace_friends(&[user("b", "Bình", true)]).unwrap();
    let ids: Vec<_> = s.friends().unwrap().into_iter().map(|u| u.id).collect();
    assert_eq!(ids, ["b"]);
    assert!(!s.user("a").unwrap().unwrap().is_friend);
}

// ------------------------------------------------------------------ nhóm

#[tokio::test]
async fn leaving_group_removes_thread_messages_and_group() {
    let dir = tempfile::tempdir().unwrap();
    let core = core_in(dir.path());
    core.with_store(|s| {
        s.upsert_groups(&[Group {
            id: "g1".into(),
            name: "Nhóm Một".into(),
            avatar_url: None,
            creator_id: Some("alice".into()),
            admin_ids: vec![],
            member_ids: vec![ME.into(), "alice".into()],
            member_count: 2,
            settings: None,
        }])?;
        s.upsert_thread_meta(&ThreadMeta::new("g1", ThreadKind::Group))?;
        s.insert_message(
            &text_msg("m1", "g1", ThreadKind::Group, "hẹn đi Đà Nẵng", 1_000),
            true,
        )?;
        s.insert_message(
            &text_msg("m2", "alice", ThreadKind::User, "Đà Nẵng đẹp", 2_000),
            true,
        )?;
        Ok(())
    })
    .unwrap();
    assert_eq!(core.conversations().unwrap().len(), 2);
    assert_eq!(core.search("da nang", 10).unwrap().len(), 2);
    assert_eq!(core.search_in("g1", "da nang", 10).unwrap().len(), 1);
    assert_eq!(core.search_in("alice", "da nang", 10).unwrap()[0].id, "m2");
    core.set_open_thread(Some("g1")).unwrap();

    let mut rx = core.subscribe();
    core.handle_event(&Event::Group(GroupEvent::new(
        "leave",
        json!({"groupId": "g1", "sourceId": ME, "updateMembers": [{"id": ME}]}),
        ME,
    )))
    .await;
    let evs = drain(&mut rx);
    assert!(evs.iter().any(|e| matches!(e, AppEvent::ContactsChanged)));
    assert!(
        evs.iter()
            .any(|e| matches!(e, AppEvent::ConversationsChanged))
    );

    let convs = core.conversations().unwrap();
    assert_eq!(convs.len(), 1);
    assert_eq!(convs[0].id, "alice");
    assert!(core.group("g1").unwrap().is_none());
    assert!(core.groups().unwrap().is_empty());
    assert!(core.messages("g1", None, 10).unwrap().is_empty());
    // Chỉ mục tìm kiếm của nhóm cũng đã bị xoá.
    assert_eq!(core.search("da nang", 10).unwrap().len(), 1);
    // Lặp lại (Zalo gửi trùng) không lỗi.
    assert!(!core.with_store(|s| s.delete_thread("g1")).unwrap());
}

#[tokio::test]
async fn group_actions_need_login() {
    let dir = tempfile::tempdir().unwrap();
    let core = core_in(dir.path());
    assert!(
        core.create_group(Some("X"), &["a".into()])
            .await
            .unwrap_err()
            .is_auth()
    );
    assert!(core.leave_group("g1").await.unwrap_err().is_auth());
    assert!(core.find_user("0900000000").await.is_err());
    // Số điện thoại sai bị chặn trước khi gọi mạng.
    let e = core.find_user("abc").await.unwrap_err();
    assert!(e.to_string().contains("số điện thoại"));
}

// ------------------------------------------------------------------ cài đặt

#[test]
fn settings_roundtrip_survives_wipe_and_reopen() {
    let dir = tempfile::tempdir().unwrap();
    {
        let core = core_in(dir.path());
        assert_eq!(core.settings().unwrap(), Settings::default());
        let s = Settings {
            theme: Theme::Dark,
            notifications: false,
            notification_preview: false,
            sound: true,
            enter_to_send: false,
            check_updates: false,
            skipped_update: Some("0.2.0".into()),
            api_enabled: true,
            api_port: 18_000,
        };
        core.save_settings(&s).unwrap();
        assert_eq!(core.settings().unwrap(), s);
        // Xoá dữ liệu tài khoản không xoá cài đặt ứng dụng.
        core.with_store(|st| {
            st.kv_set("other", "1")?;
            st.wipe()
        })
        .unwrap();
        assert_eq!(core.settings().unwrap(), s);
        assert!(core.with_store(|st| st.kv_get("other")).unwrap().is_none());
    }
    let core = core_in(dir.path());
    assert_eq!(core.settings().unwrap().theme, Theme::Dark);

    // JSON hỏng / thiếu trường → mặc định cho phần thiếu.
    core.with_store(|st| st.kv_set("settings", r#"{"sound":true}"#))
        .unwrap();
    let s = core.settings().unwrap();
    assert!(s.sound);
    assert!(s.enter_to_send);
    core.with_store(|st| st.kv_set("settings", "không phải json"))
        .unwrap();
    assert_eq!(core.settings().unwrap(), Settings::default());
}

// ------------------------------------------------------------------ migration v1 → v2 → v3 → v4

#[test]
fn upgrades_v1_database_to_v2_keeping_data() {
    assert_eq!(SCHEMA_VERSION, 4);
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("nhan.db");
    {
        let s = Store::open(&db).unwrap();
        s.upsert_users(&[user("a", "An", true)]).unwrap();
        s.kv_set("k", "v").unwrap();
    }
    // Đưa file về đúng hình dạng v1: chưa có bảng lời mời, user_version = 1.
    {
        let c = rusqlite::Connection::open(&db).unwrap();
        c.execute_batch(
            "DROP INDEX friend_requests_time; DROP TABLE friend_requests;
             DROP TABLE aliases; DROP TABLE group_settings;
             DROP TABLE message_props; DROP TABLE thread_flags;
             PRAGMA user_version = 1;",
        )
        .unwrap();
    }
    let s = Store::open(&db).unwrap();
    assert_eq!(s.schema_version().unwrap(), 4);
    assert!(s.user("a").unwrap().unwrap().is_friend);
    s.set_alias("a", Some("An thân")).unwrap();
    assert_eq!(s.kv_get("k").unwrap().as_deref(), Some("v"));
    s.upsert_friend_request("b", "hi", ts(1)).unwrap();
    assert_eq!(s.friend_requests().unwrap().len(), 1);
    drop(s);

    // Migration v2 chạy lại trên bảng đã có (user_version bị lùi) vẫn không lỗi, giữ dữ liệu.
    {
        let c = rusqlite::Connection::open(&db).unwrap();
        c.execute_batch("PRAGMA user_version = 1;").unwrap();
    }
    let s = Store::open(&db).unwrap();
    assert_eq!(s.schema_version().unwrap(), 4);
    assert_eq!(s.friend_requests().unwrap().len(), 1);
    // v3 (tên gợi nhớ, cài đặt nhóm) cũng chạy lại được, giữ dữ liệu.
    assert_eq!(s.user("a").unwrap().unwrap().display_name, "An thân");
}

// ------------------------------------------------------------------ cache

#[test]
fn cache_size_and_clear_only_touch_media() {
    let dir = tempfile::tempdir().unwrap();
    let core = core_in(dir.path());
    core.with_store(|s| {
        s.insert_message(
            &text_msg("m1", "alice", ThreadKind::User, "xin chào", 1),
            true,
        )
    })
    .unwrap();
    let base = core.cache_size().unwrap();
    assert!(base > 0, "CSDL trên đĩa phải có dung lượng");

    let media = AppPaths::at(dir.path()).media_cache_dir;
    std::fs::write(media.join("a.jpg"), vec![0u8; 1000]).unwrap();
    std::fs::create_dir_all(media.join("sub")).unwrap();
    std::fs::write(media.join("sub").join("b.bin"), vec![0u8; 500]).unwrap();
    assert_eq!(core.cache_size().unwrap(), base + 1500);

    assert_eq!(core.clear_cache().unwrap(), 1500);
    assert!(media.is_dir());
    assert_eq!(std::fs::read_dir(&media).unwrap().count(), 0);
    assert_eq!(core.cache_size().unwrap(), base);
    // Tin nhắn còn nguyên.
    assert_eq!(core.messages("alice", None, 10).unwrap().len(), 1);
    // Không có gì để xoá.
    assert_eq!(core.clear_cache().unwrap(), 0);
}

#[test]
fn cache_without_paths_is_db_only() {
    let core = Core::with_parts(
        Store::open_in_memory().unwrap(),
        SessionStore::new(
            &AppPaths::at(std::env::temp_dir().join("nhan-unused")),
            "nhan-test-phase6",
        ),
        RateLimiter::default(),
    );
    assert_eq!(core.cache_size().unwrap(), 0);
    assert_eq!(core.clear_cache().unwrap(), 0);
}

fn group(id: &str) -> Group {
    Group {
        id: id.into(),
        name: format!("Nhóm {id}"),
        avatar_url: None,
        creator_id: None,
        admin_ids: vec![],
        member_ids: vec![ME.into()],
        member_count: 1,
        settings: None,
    }
}

#[test]
fn groups_missing_from_server_twice_in_a_row_are_pruned() {
    let dir = tempfile::tempdir().unwrap();
    let core = core_in(dir.path());
    core.with_store(|s| s.upsert_groups(&[group("g1"), group("g2"), group("g3")]))
        .unwrap();
    let ids = |core: &Core| -> Vec<String> {
        let mut v: Vec<String> = core.groups().unwrap().into_iter().map(|g| g.id).collect();
        v.sort();
        v
    };

    // Máy chủ trả danh sách rỗng (lỗi/thiếu) → không đụng gì.
    core.prune_left_groups(&[]).unwrap();
    assert_eq!(ids(&core), ["g1", "g2", "g3"]);

    // Lần 1: g2, g3 vắng → chỉ ghi nhận, chưa xoá.
    core.prune_left_groups(&["g1".into()]).unwrap();
    assert_eq!(ids(&core), ["g1", "g2", "g3"]);

    // Lần 2: g2 vẫn vắng → xoá; g3 quay lại → giữ và bỏ khỏi danh sách chờ.
    core.prune_left_groups(&["g1".into(), "g3".into()]).unwrap();
    assert_eq!(ids(&core), ["g1", "g3"]);

    // g3 vắng lần đầu sau khi đã quay lại → chưa xoá.
    core.prune_left_groups(&["g1".into()]).unwrap();
    assert_eq!(ids(&core), ["g1", "g3"]);
}
