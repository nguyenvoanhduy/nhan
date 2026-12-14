//! Migrations nhúng trong code. Phần tử thứ `i` của `MIGRATIONS` đưa schema từ phiên bản `i`
//! lên `i + 1`; phiên bản hiện tại lưu ở `PRAGMA user_version`. Chỉ được THÊM migration mới vào
//! cuối danh sách, không sửa migration đã phát hành.

use rusqlite::Connection;

use crate::{Error, Result};

const MIGRATIONS: &[&str] = &[
    // v1 — bảng gốc.
    r#"
    CREATE TABLE users (
        id            TEXT PRIMARY KEY NOT NULL,
        display_name  TEXT NOT NULL,
        -- display_name đã bỏ dấu + chữ thường, để sắp xếp / lọc A-Z.
        name_fold     TEXT NOT NULL,
        avatar_url    TEXT,
        phone         TEXT,
        is_friend     INTEGER NOT NULL DEFAULT 0
    ) STRICT;
    CREATE INDEX users_friends ON users (is_friend, name_fold);

    -- "groups" là từ khoá SQL (window frame) nên đặt tên khác.
    CREATE TABLE chat_groups (
        id            TEXT PRIMARY KEY NOT NULL,
        name          TEXT NOT NULL,
        name_fold     TEXT NOT NULL,
        avatar_url    TEXT,
        creator_id    TEXT,
        admin_ids     TEXT NOT NULL DEFAULT '[]',  -- JSON [UserId]
        member_ids    TEXT NOT NULL DEFAULT '[]',  -- JSON [UserId]
        member_count  INTEGER NOT NULL DEFAULT 0
    ) STRICT;

    CREATE TABLE threads (
        id                TEXT PRIMARY KEY NOT NULL,
        kind              TEXT NOT NULL CHECK (kind IN ('user', 'group')),
        title             TEXT NOT NULL DEFAULT '',
        avatar_url        TEXT,
        pinned            INTEGER NOT NULL DEFAULT 0,
        muted             INTEGER NOT NULL DEFAULT 0,
        unread_count      INTEGER NOT NULL DEFAULT 0,
        last_activity_ms  INTEGER NOT NULL DEFAULT 0,
        -- Con trỏ đồng bộ riêng của hội thoại (vd id tin cuối đã đồng bộ), do tầng sync quản lý.
        sync_cursor       TEXT
    ) STRICT;
    CREATE INDEX threads_order ON threads (pinned DESC, last_activity_ms DESC);

    CREATE TABLE messages (
        seq          INTEGER PRIMARY KEY,           -- rowid; cũng là rowid trong messages_fts
        id           TEXT NOT NULL UNIQUE,          -- msgId (hoặc id tạm khi đang chờ gửi)
        client_id    TEXT NOT NULL DEFAULT '',      -- cliMsgId
        thread_id    TEXT NOT NULL REFERENCES threads (id),
        thread_kind  TEXT NOT NULL CHECK (thread_kind IN ('user', 'group')),
        sender_id    TEXT NOT NULL,
        sender_name  TEXT,
        is_self      INTEGER NOT NULL DEFAULT 0,
        pending      INTEGER NOT NULL DEFAULT 0,    -- 1 = tin của mình chưa có id máy chủ
        recalled     INTEGER NOT NULL DEFAULT 0,
        sent_at_ms   INTEGER NOT NULL,
        content      TEXT NOT NULL,                 -- JSON Content
        quote        TEXT,                          -- JSON QuotePreview
        mentions     TEXT NOT NULL DEFAULT '[]',    -- JSON [Mention]
        reactions    TEXT NOT NULL DEFAULT '[]'     -- JSON [Reaction]
    ) STRICT;
    CREATE INDEX messages_thread_time ON messages (thread_id, sent_at_ms, id);
    CREATE INDEX messages_self_client ON messages (thread_id, client_id) WHERE is_self = 1;

    -- Chỉ chứa chữ đã bỏ dấu (fold_vietnamese); rowid = messages.seq. Đồng bộ thủ công trong Rust
    -- (không dùng trigger vì hàm bỏ dấu viết bằng Rust).
    CREATE VIRTUAL TABLE messages_fts USING fts5 (
        body,
        tokenize = 'unicode61 remove_diacritics 2'
    );

    CREATE TABLE kv (
        key    TEXT PRIMARY KEY NOT NULL,
        value  TEXT NOT NULL
    ) STRICT;
    "#,
    // v2 — lời mời kết bạn đã nhận (chưa xử lý). Hồ sơ người mời nằm ở `users` (không dùng
    // khoá ngoại: lời mời có thể tới trước hồ sơ). `IF NOT EXISTS` để chạy lại vô hại.
    r#"
    CREATE TABLE IF NOT EXISTS friend_requests (
        user_id         TEXT PRIMARY KEY NOT NULL,
        message         TEXT NOT NULL DEFAULT '',
        received_at_ms  INTEGER NOT NULL
    ) STRICT;
    CREATE INDEX IF NOT EXISTS friend_requests_time ON friend_requests (received_at_ms DESC);
    "#,
    // v3 — Phase 6.5: tên gợi nhớ (`getAliasList`, thay tên hiển thị khắp app) và cài đặt quyền
    // của nhóm (`setting` trong `getGroupInfo`). Bảng riêng (không ALTER) để chạy lại vô hại và
    // để `upsert_users` / `replace_friends` không ghi đè tên gợi nhớ.
    r#"
    CREATE TABLE IF NOT EXISTS aliases (
        user_id     TEXT PRIMARY KEY NOT NULL,
        alias       TEXT NOT NULL,
        alias_fold  TEXT NOT NULL
    ) STRICT;
    CREATE TABLE IF NOT EXISTS group_settings (
        group_id  TEXT PRIMARY KEY NOT NULL,
        settings  TEXT NOT NULL                   -- JSON GroupSettings
    ) STRICT;
    "#,
    // v4 — Phase 6.7: thuộc tính phụ của tin (kiểu chữ, mức độ, tự huỷ) và cờ hội thoại (lưu trữ,
    // ẩn, đánh dấu chưa đọc, tin tự xoá, tắt thông báo có hạn, mốc "đã xoá hội thoại").
    // Bảng riêng (không ALTER) để chạy lại vô hại; `message_props` theo `messages.seq` (không đổi
    // khi tin chờ gửi được xác nhận), xoá theo tin nhờ ON DELETE CASCADE.
    r#"
    CREATE TABLE IF NOT EXISTS message_props (
        seq    INTEGER PRIMARY KEY NOT NULL REFERENCES messages (seq) ON DELETE CASCADE,
        props  TEXT NOT NULL                       -- JSON {styles, urgency, ttl_ms}
    ) STRICT;
    CREATE TABLE IF NOT EXISTS thread_flags (
        thread_id       TEXT PRIMARY KEY NOT NULL,
        archived        INTEGER NOT NULL DEFAULT 0,
        hidden          INTEGER NOT NULL DEFAULT 0,
        marked_unread   INTEGER NOT NULL DEFAULT 0,
        auto_delete_ms  INTEGER,
        muted_until_ms  INTEGER,
        -- "Xoá hội thoại" lúc này (ms): tin cũ hơn không được nạp lại, hội thoại ẩn khỏi danh
        -- sách tới khi có tin mới hơn. 0 = chưa xoá.
        cleared_at_ms   INTEGER NOT NULL DEFAULT 0
    ) STRICT;
    "#,
];

/// Phiên bản schema mà mã nguồn này tạo ra.
pub const SCHEMA_VERSION: u32 = MIGRATIONS.len() as u32;

pub(super) fn user_version(conn: &Connection) -> Result<u32> {
    let v: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    u32::try_from(v).map_err(|_| Error::Data(format!("user_version lạ: {v}")))
}

/// Áp dụng các migration còn thiếu, mỗi migration trong một transaction riêng.
pub(super) fn migrate(conn: &mut Connection) -> Result<()> {
    let current = user_version(conn)?;
    if current > SCHEMA_VERSION {
        return Err(Error::Data(format!(
            "CSDL có schema v{current}, mới hơn bản Nhắn này (v{SCHEMA_VERSION})"
        )));
    }
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(current as usize) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", (i + 1) as i64)?;
        tx.commit()?;
        tracing::debug!(version = i + 1, "đã áp dụng migration");
    }
    Ok(())
}
