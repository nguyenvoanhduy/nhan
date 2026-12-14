//! Test `Store`: mở/migrations, key-value, người dùng, nhóm, danh sách hội thoại.
//! Chỉ dùng dữ liệu giả, không mạng.

use nhan_core::Error;
use nhan_core::model::{Content, Group, Message, SendStatus, ThreadKind, User};
use nhan_core::store::{SCHEMA_VERSION, Store, ThreadMeta};
use shared::Timestamp;

const T0: i64 = 1_765_000_000_000;

fn ts(ms: i64) -> Timestamp {
    Timestamp::from_unix_timestamp_nanos(i128::from(ms) * 1_000_000).unwrap()
}

fn user(id: &str, name: &str, friend: bool) -> User {
    User {
        id: id.into(),
        display_name: name.into(),
        avatar_url: Some(format!("https://example.invalid/u/{id}.jpg")),
        phone: None,
        is_friend: friend,
    }
}

fn group(id: &str, name: &str) -> Group {
    Group {
        id: id.into(),
        name: name.into(),
        avatar_url: Some(format!("https://example.invalid/g/{id}.jpg")),
        creator_id: Some("100".into()),
        admin_ids: vec!["100".into()],
        member_ids: vec!["100".into(), "101".into()],
        member_count: 2,
        settings: None,
    }
}

fn msg(id: &str, thread: &str, kind: ThreadKind, sender: &str, text: &str, ms: i64) -> Message {
    Message {
        styles: Vec::new(),
        ttl_ms: None,
        urgency: Default::default(),
        id: id.into(),
        client_id: format!("c{id}"),
        thread_id: thread.into(),
        thread_kind: kind,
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

// ------------------------------------------------------------------ mở & migrations

#[test]
fn in_memory_has_current_schema() {
    let s = Store::open_in_memory().unwrap();
    assert_eq!(s.schema_version().unwrap(), SCHEMA_VERSION);
    const { assert!(SCHEMA_VERSION >= 1) };
}

#[test]
fn file_db_reopen_is_idempotent_and_persists() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nhan.db");
    {
        let s = Store::open(&path).unwrap();
        s.upsert_users(&[user("1", "An", true)]).unwrap();
        s.kv_set("sync.last", "42").unwrap();
        s.insert_message(&msg("m1", "1", ThreadKind::User, "1", "xin chào", T0), true)
            .unwrap();
        // WAL đang bật: có file -wal cạnh CSDL khi kết nối còn mở.
        assert!(dir.path().join("nhan.db-wal").exists());
    }
    for _ in 0..2 {
        let s = Store::open(&path).unwrap();
        assert_eq!(s.schema_version().unwrap(), SCHEMA_VERSION);
        assert_eq!(s.user("1").unwrap().unwrap().display_name, "An");
        assert_eq!(s.kv_get("sync.last").unwrap().as_deref(), Some("42"));
        assert_eq!(s.search_messages("xin chao", 10).unwrap().len(), 1);
        assert_eq!(s.list_conversations().unwrap()[0].unread_count, 1);
    }
}

#[test]
fn two_connections_on_same_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nhan.db");
    let a = Store::open(&path).unwrap();
    let b = Store::open(&path).unwrap();
    a.kv_set("k", "v").unwrap();
    assert_eq!(b.kv_get("k").unwrap().as_deref(), Some("v"));
}

#[test]
fn refuses_newer_schema() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("future.db");
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.pragma_update(None, "user_version", 9999).unwrap();
    }
    let err = Store::open(&path).unwrap_err();
    assert!(matches!(err, Error::Data(_)), "{err:?}");
}

// ------------------------------------------------------------------ key-value

#[test]
fn kv_roundtrip() {
    let s = Store::open_in_memory().unwrap();
    assert_eq!(s.kv_get("theme").unwrap(), None);
    s.kv_set("theme", "dark").unwrap();
    assert_eq!(s.kv_get("theme").unwrap().as_deref(), Some("dark"));
    s.kv_set("theme", "light").unwrap();
    assert_eq!(s.kv_get("theme").unwrap().as_deref(), Some("light"));
    s.kv_set("empty", "").unwrap();
    assert_eq!(s.kv_get("empty").unwrap().as_deref(), Some(""));
    assert!(s.kv_delete("theme").unwrap());
    assert!(!s.kv_delete("theme").unwrap());
    assert_eq!(s.kv_get("theme").unwrap(), None);
}

// ------------------------------------------------------------------ người dùng

#[test]
fn users_upsert_and_lookup() {
    let s = Store::open_in_memory().unwrap();
    assert_eq!(s.user("1").unwrap(), None);
    let mut u = user("1", "Nguyễn Văn A", true);
    u.phone = Some("0900000000".into());
    s.upsert_users(std::slice::from_ref(&u)).unwrap();
    assert_eq!(s.user("1").unwrap().as_ref(), Some(&u));

    // Ghi đè toàn bộ.
    let u2 = User {
        display_name: "A mới".into(),
        avatar_url: None,
        phone: None,
        is_friend: false,
        ..u.clone()
    };
    s.upsert_users(std::slice::from_ref(&u2)).unwrap();
    assert_eq!(s.user("1").unwrap().as_ref(), Some(&u2));
    assert!(s.friends().unwrap().is_empty());
    s.upsert_users(&[]).unwrap();
}

#[test]
fn users_by_ids_keeps_input_order_and_skips_missing() {
    let s = Store::open_in_memory().unwrap();
    s.upsert_users(&[
        user("1", "A", true),
        user("2", "B", true),
        user("3", "C", false),
    ])
    .unwrap();
    let got = s.users_by_ids(["3", "x", "1"]).unwrap();
    let ids: Vec<_> = got.iter().map(|u| u.id.as_str()).collect();
    assert_eq!(ids, ["3", "1"]);
    let owned: Vec<String> = vec!["2".into()];
    assert_eq!(s.users_by_ids(&owned).unwrap()[0].display_name, "B");
    assert!(s.users_by_ids(Vec::<String>::new()).unwrap().is_empty());
}

#[test]
fn friends_sorted_by_folded_name() {
    let s = Store::open_in_memory().unwrap();
    s.upsert_users(&[
        user("1", "Đức", true),
        user("2", "Zed", true),
        user("3", "bình", true),
        user("4", "Anh", true),
        user("5", "Ân", true),
        user("6", "Cường", false), // không phải bạn
        user("7", "Dũng", true),
    ])
    .unwrap();
    let names: Vec<_> = s
        .friends()
        .unwrap()
        .into_iter()
        .map(|u| u.display_name)
        .collect();
    // an < anh < binh < duc < dung < zed (Đ xếp cùng D, không phân biệt hoa thường).
    assert_eq!(names, ["Ân", "Anh", "bình", "Đức", "Dũng", "Zed"]);
}

// ------------------------------------------------------------------ nhóm

#[test]
fn groups_upsert_lookup_and_order() {
    let s = Store::open_in_memory().unwrap();
    assert_eq!(s.group("g1").unwrap(), None);
    let g1 = group("g1", "Đồng nghiệp");
    let g2 = group("g2", "Bạn cấp 3");
    let g3 = group("g3", "Gia đình");
    s.upsert_groups(&[g1.clone(), g2.clone(), g3.clone()])
        .unwrap();
    assert_eq!(s.group("g1").unwrap().as_ref(), Some(&g1));
    let names: Vec<_> = s.groups().unwrap().into_iter().map(|g| g.name).collect();
    assert_eq!(names, ["Bạn cấp 3", "Đồng nghiệp", "Gia đình"]);

    let mut g1b = g1.clone();
    g1b.name = "Đồng nghiệp (mới)".into();
    g1b.member_ids.push("102".into());
    g1b.admin_ids.clear();
    g1b.member_count = 50;
    g1b.creator_id = None;
    s.upsert_groups(std::slice::from_ref(&g1b)).unwrap();
    assert_eq!(s.group("g1").unwrap().as_ref(), Some(&g1b));
    assert_eq!(s.groups().unwrap().len(), 3);
}

// ------------------------------------------------------------------ hội thoại

#[test]
fn thread_meta_roundtrip_and_merge_rules() {
    let s = Store::open_in_memory().unwrap();
    assert_eq!(s.thread_meta("t").unwrap(), None);
    let mut m = ThreadMeta::new("t", ThreadKind::Group);
    m.title = "Nhóm".into();
    m.pinned = true;
    m.unread_count = 3;
    m.last_activity = Some(ts(T0 + 5_000));
    m.sync_cursor = Some("cur-1".into());
    s.upsert_thread_meta(&m).unwrap();
    assert_eq!(s.thread_meta("t").unwrap().as_ref(), Some(&m));

    // last_activity không lùi; sync_cursor None giữ nguyên; trường khác ghi đè.
    let mut older = ThreadMeta::new("t", ThreadKind::Group);
    older.last_activity = Some(ts(T0));
    older.muted = true;
    s.upsert_thread_meta(&older).unwrap();
    let got = s.thread_meta("t").unwrap().unwrap();
    assert_eq!(got.last_activity, Some(ts(T0 + 5_000)));
    assert_eq!(got.sync_cursor.as_deref(), Some("cur-1"));
    assert!(got.muted);
    assert!(!got.pinned);
    assert_eq!(got.unread_count, 0);
    assert_eq!(got.title, "");

    assert!(s.set_sync_cursor("t", Some("cur-2")).unwrap());
    assert_eq!(
        s.thread_meta("t").unwrap().unwrap().sync_cursor.as_deref(),
        Some("cur-2")
    );
    assert!(s.set_sync_cursor("t", None).unwrap());
    assert_eq!(s.thread_meta("t").unwrap().unwrap().sync_cursor, None);
    assert!(!s.set_sync_cursor("missing", Some("x")).unwrap());
}

#[test]
fn setters_on_missing_thread_return_false() {
    let s = Store::open_in_memory().unwrap();
    assert!(!s.set_pinned("nope", true).unwrap());
    assert!(!s.set_muted("nope", true).unwrap());
    assert!(!s.mark_read("nope").unwrap());
    assert_eq!(s.conversation("nope").unwrap(), None);
    assert!(s.list_conversations().unwrap().is_empty());
}

#[test]
fn conversation_title_and_avatar_fallback() {
    let s = Store::open_in_memory().unwrap();
    s.upsert_users(&[user("u1", "Trần Bình", true)]).unwrap();
    s.upsert_groups(&[group("g1", "Gia đình")]).unwrap();

    s.upsert_thread_meta(&ThreadMeta::new("u1", ThreadKind::User))
        .unwrap();
    let mut g = ThreadMeta::new("g1", ThreadKind::Group);
    g.title = "Tên cũ".into();
    s.upsert_thread_meta(&g).unwrap();
    s.upsert_thread_meta(&ThreadMeta::new("u-unknown", ThreadKind::User))
        .unwrap();
    let mut g2 = ThreadMeta::new("g-unknown", ThreadKind::Group);
    g2.title = "Nhóm lạ".into();
    g2.avatar_url = Some("https://example.invalid/t.jpg".into());
    s.upsert_thread_meta(&g2).unwrap();

    let c = s.conversation("u1").unwrap().unwrap();
    assert_eq!(c.title, "Trần Bình");
    assert_eq!(
        c.avatar_url.as_deref(),
        Some("https://example.invalid/u/u1.jpg")
    );
    assert_eq!(c.kind, ThreadKind::User);
    assert_eq!(c.last_message, None);

    // Nhóm: tên nhóm thắng tiêu đề hội thoại.
    assert_eq!(s.conversation("g1").unwrap().unwrap().title, "Gia đình");
    // Chưa biết người dùng / nhóm: tiêu đề hội thoại, rồi tới id.
    assert_eq!(
        s.conversation("u-unknown").unwrap().unwrap().title,
        "u-unknown"
    );
    let c = s.conversation("g-unknown").unwrap().unwrap();
    assert_eq!(c.title, "Nhóm lạ");
    assert_eq!(
        c.avatar_url.as_deref(),
        Some("https://example.invalid/t.jpg")
    );

    // Hội thoại 1-1 có tên gợi nhớ: ưu tiên tên gợi nhớ.
    let mut alias = ThreadMeta::new("u1", ThreadKind::User);
    alias.title = "Bình béo".into();
    s.upsert_thread_meta(&alias).unwrap();
    assert_eq!(s.conversation("u1").unwrap().unwrap().title, "Bình béo");
}

#[test]
fn conversations_sorted_pinned_then_activity() {
    let s = Store::open_in_memory().unwrap();
    s.upsert_users(&[
        user("a", "A", true),
        user("b", "B", true),
        user("c", "C", true),
    ])
    .unwrap();
    s.upsert_groups(&[group("g", "G")]).unwrap();

    s.insert_message(&msg("1", "a", ThreadKind::User, "a", "cũ nhất", T0), true)
        .unwrap();
    s.insert_message(&msg("2", "b", ThreadKind::User, "b", "giữa", T0 + 10), true)
        .unwrap();
    s.insert_message(
        &msg("3", "g", ThreadKind::Group, "a", "nhóm", T0 + 20),
        true,
    )
    .unwrap();
    // Hội thoại chỉ có meta, hoạt động mới nhất.
    let mut c = ThreadMeta::new("c", ThreadKind::User);
    c.last_activity = Some(ts(T0 + 30));
    s.upsert_thread_meta(&c).unwrap();

    let order = |s: &Store| -> Vec<String> {
        s.list_conversations()
            .unwrap()
            .into_iter()
            .map(|c| c.id)
            .collect()
    };
    assert_eq!(order(&s), ["c", "g", "b", "a"]);

    assert!(s.set_pinned("a", true).unwrap());
    assert_eq!(order(&s), ["a", "c", "g", "b"]);
    assert!(s.set_pinned("b", true).unwrap());
    assert_eq!(order(&s), ["b", "a", "c", "g"]);

    // Tin mới ở "a" đưa "a" lên đầu nhóm ghim.
    s.insert_message(&msg("4", "a", ThreadKind::User, "me", "mới", T0 + 40), true)
        .unwrap();
    assert_eq!(order(&s), ["a", "b", "c", "g"]);
    assert!(s.set_pinned("a", false).unwrap());
    assert_eq!(order(&s), ["b", "a", "c", "g"]);

    let list = s.list_conversations().unwrap();
    let a = list.iter().find(|c| c.id == "a").unwrap();
    assert_eq!(a.last_message.as_ref().unwrap().id, "4");
    assert!(a.last_message.as_ref().unwrap().is_self);
    let g = list.iter().find(|c| c.id == "g").unwrap();
    assert_eq!(g.kind, ThreadKind::Group);
    assert_eq!(g.title, "G");
    assert_eq!(
        g.last_message.as_ref().unwrap().content,
        Content::Text {
            text: "nhóm".into()
        }
    );
    assert!(
        list.iter()
            .find(|c| c.id == "c")
            .unwrap()
            .last_message
            .is_none()
    );
}

#[test]
fn unread_mute_and_total() {
    let s = Store::open_in_memory().unwrap();
    for (i, ms) in [(1, T0), (2, T0 + 1), (3, T0 + 2)] {
        s.insert_message(
            &msg(&format!("a{i}"), "a", ThreadKind::User, "a", "hi", ms),
            true,
        )
        .unwrap();
    }
    s.insert_message(&msg("b1", "b", ThreadKind::User, "b", "hi", T0), true)
        .unwrap();
    // Tin của mình và tin khi hội thoại đang mở không tăng chưa đọc.
    s.insert_message(&msg("b2", "b", ThreadKind::User, "me", "hi", T0 + 3), true)
        .unwrap();
    s.insert_message(&msg("b3", "b", ThreadKind::User, "b", "hi", T0 + 4), false)
        .unwrap();

    let unread = |id: &str| s.conversation(id).unwrap().unwrap().unread_count;
    assert_eq!(unread("a"), 3);
    assert_eq!(unread("b"), 1);
    assert_eq!(s.total_unread().unwrap(), 4);

    assert!(s.set_muted("a", true).unwrap());
    assert!(s.conversation("a").unwrap().unwrap().muted);
    assert_eq!(s.total_unread().unwrap(), 1);

    assert!(s.mark_read("b").unwrap());
    assert_eq!(unread("b"), 0);
    assert_eq!(s.total_unread().unwrap(), 0);
    assert!(s.set_muted("a", false).unwrap());
    assert_eq!(s.total_unread().unwrap(), 3);
    assert!(s.mark_read("a").unwrap());
    assert_eq!(unread("a"), 0);
}

#[test]
fn meta_upsert_does_not_touch_messages() {
    let s = Store::open_in_memory().unwrap();
    s.insert_message(&msg("1", "a", ThreadKind::User, "a", "hi", T0 + 100), true)
        .unwrap();
    let mut m = ThreadMeta::new("a", ThreadKind::User);
    m.unread_count = 7;
    m.last_activity = Some(ts(T0));
    s.upsert_thread_meta(&m).unwrap();
    let c = s.conversation("a").unwrap().unwrap();
    assert_eq!(c.unread_count, 7);
    assert_eq!(c.last_message.unwrap().id, "1");
    assert_eq!(
        s.thread_meta("a").unwrap().unwrap().last_activity,
        Some(ts(T0 + 100))
    );
}
