//! Siêu dữ liệu hội thoại (`threads`) và danh sách hội thoại cho UI.

use rusqlite::{Connection, OptionalExtension, Row, params};
use shared::Timestamp;
use shared::model::{ConvFlags, Conversation, ThreadId, ThreadKind};

use super::messages::{MESSAGE_COLS, MessageRow};
use super::{Store, kind_from_str, kind_to_str, ms_to_ts, now_ms, ts_to_ms};
use crate::Result;

/// Một dòng của bảng `threads` (dữ liệu thô, chưa ghép tên người dùng / nhóm).
#[derive(Debug, Clone, PartialEq)]
pub struct ThreadMeta {
    pub id: ThreadId,
    pub kind: ThreadKind,
    /// Tên riêng của hội thoại (vd tên gợi nhớ); rỗng = dùng tên người dùng / nhóm.
    pub title: String,
    pub avatar_url: Option<String>,
    pub pinned: bool,
    pub muted: bool,
    pub unread_count: u32,
    /// Hoạt động gần nhất (tin mới nhất...). `None` = chưa biết.
    pub last_activity: Option<Timestamp>,
    /// Con trỏ đồng bộ riêng của hội thoại (vd id tin cuối đã đồng bộ), do tầng sync quản lý.
    pub sync_cursor: Option<String>,
}

impl ThreadMeta {
    /// Hội thoại trống: không ghim, không tắt thông báo, chưa đọc = 0.
    pub fn new(id: impl Into<ThreadId>, kind: ThreadKind) -> Self {
        ThreadMeta {
            id: id.into(),
            kind,
            title: String::new(),
            avatar_url: None,
            pinned: false,
            muted: false,
            unread_count: 0,
            last_activity: None,
            sync_cursor: None,
        }
    }
}

/// Tạo dòng `threads` tối thiểu nếu chưa có.
pub(super) fn ensure_thread(conn: &Connection, id: &str, kind: ThreadKind) -> Result<()> {
    conn.prepare_cached(
        "INSERT INTO threads (id, kind) VALUES (?1, ?2) ON CONFLICT(id) DO NOTHING",
    )?
    .execute(params![id, kind_to_str(kind)])?;
    Ok(())
}

/// Đẩy `last_activity_ms` lên (không bao giờ lùi).
pub(super) fn bump_activity(conn: &Connection, id: &str, ms: i64) -> Result<()> {
    conn.prepare_cached(
        "UPDATE threads SET last_activity_ms = MAX(last_activity_ms, ?2) WHERE id = ?1",
    )?
    .execute(params![id, ms])?;
    Ok(())
}

/// Truy vấn danh sách hội thoại. 8 cột hội thoại, 6 cột cờ (`thread_flags`, Phase 6.7) rồi tới
/// `MESSAGE_COLS` của tin mới nhất.
///
/// Khi lấy cả danh sách (`?1` NULL), hội thoại đã "xoá" (`cleared_at_ms`) mà chưa có tin mới hơn
/// bị bỏ qua.
///
/// Tên: hội thoại 1-1 ưu tiên tên gợi nhớ (`aliases`), rồi `threads.title` (vd "Cloud của
/// tôi"), rồi `users.display_name`;
/// nhóm ưu tiên `chat_groups.name` (luôn mới nhất sau `upsert_groups`) rồi tới `threads.title`;
/// cuối cùng là id. Ảnh: ưu tiên ảnh của người dùng / nhóm, rồi `threads.avatar_url`.
fn conversations_sql() -> String {
    format!(
        "SELECT t.id, t.kind,
                CASE WHEN t.kind = 'group'
                     THEN COALESCE(NULLIF(g.name, ''), NULLIF(t.title, ''), t.id)
                     ELSE COALESCE(NULLIF(a.alias, ''), NULLIF(t.title, ''),
                                   NULLIF(u.display_name, ''), t.id)
                END,
                COALESCE(CASE WHEN t.kind = 'group' THEN g.avatar_url ELSE u.avatar_url END,
                         t.avatar_url),
                t.unread_count, t.pinned, t.muted, t.last_activity_ms,
                COALESCE(f.archived, 0), COALESCE(f.hidden, 0), COALESCE(f.marked_unread, 0),
                f.auto_delete_ms, f.muted_until_ms, COALESCE(f.cleared_at_ms, 0),
                {MESSAGE_COLS}
         FROM threads t
         LEFT JOIN users u        ON t.kind = 'user'  AND u.id = t.id
         LEFT JOIN aliases a      ON t.kind = 'user'  AND a.user_id = t.id
         LEFT JOIN chat_groups g  ON t.kind = 'group' AND g.id = t.id
         LEFT JOIN thread_flags f ON f.thread_id = t.id
         LEFT JOIN messages m     ON m.seq = (
             SELECT m2.seq FROM messages m2 WHERE m2.thread_id = t.id
             ORDER BY m2.sent_at_ms DESC, m2.id DESC LIMIT 1)
         WHERE (?1 IS NULL OR t.id = ?1)
           AND (?1 IS NOT NULL OR COALESCE(f.cleared_at_ms, 0) = 0
                OR t.last_activity_ms > f.cleared_at_ms)
         ORDER BY t.pinned DESC, t.last_activity_ms DESC, t.id"
    )
}

struct ConversationRow {
    id: String,
    kind: String,
    title: String,
    avatar_url: Option<String>,
    unread_count: u32,
    pinned: bool,
    muted: bool,
    last_activity_ms: i64,
    archived: bool,
    hidden: bool,
    marked_unread: bool,
    auto_delete_ms: Option<i64>,
    muted_until_ms: Option<i64>,
    last: Option<MessageRow>,
}

impl ConversationRow {
    fn read(r: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(ConversationRow {
            id: r.get(0)?,
            kind: r.get(1)?,
            title: r.get(2)?,
            avatar_url: r.get(3)?,
            unread_count: r.get(4)?,
            pinned: r.get(5)?,
            muted: r.get(6)?,
            last_activity_ms: r.get(7)?,
            archived: r.get(8)?,
            hidden: r.get(9)?,
            marked_unread: r.get(10)?,
            auto_delete_ms: r.get(11)?,
            muted_until_ms: r.get(12)?,
            // 13: cleared_at_ms (chỉ dùng trong WHERE).
            last: MessageRow::read_opt(r, 14)?,
        })
    }

    fn into_conversation(self, now_ms: i64) -> Result<Conversation> {
        // Tắt thông báo có hạn đã hết hạn → coi như đang bật thông báo.
        let expired = self.muted_until_ms.is_some_and(|u| u <= now_ms);
        let muted = self.muted && !expired;
        let muted_until = if muted {
            self.muted_until_ms.map(ms_to_ts).transpose()?
        } else {
            None
        };
        Ok(Conversation {
            flags: ConvFlags {
                archived: self.archived,
                hidden: self.hidden,
                marked_unread: self.marked_unread,
                auto_delete_ms: self
                    .auto_delete_ms
                    .filter(|v| *v > 0)
                    .and_then(|v| u64::try_from(v).ok()),
                muted_until,
            },
            kind: kind_from_str(&self.kind)?,
            last_message: self.last.map(MessageRow::into_message).transpose()?,
            id: self.id,
            title: self.title,
            avatar_url: self.avatar_url,
            unread_count: self.unread_count,
            pinned: self.pinned,
            muted,
            last_activity: (self.last_activity_ms > 0)
                .then(|| ms_to_ts(self.last_activity_ms))
                .transpose()?,
        })
    }
}

impl Store {
    /// Thêm hoặc cập nhật siêu dữ liệu hội thoại (vd từ danh sách hội thoại / ghim / tắt thông
    /// báo của máy chủ). Ghi đè mọi trường, trừ: `last_activity` chỉ tiến lên (lấy max) và
    /// `sync_cursor = None` giữ nguyên con trỏ cũ.
    pub fn upsert_thread_meta(&self, meta: &ThreadMeta) -> Result<()> {
        self.conn
            .prepare_cached(
                "INSERT INTO threads (id, kind, title, avatar_url, pinned, muted, unread_count,
                                      last_activity_ms, sync_cursor)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT(id) DO UPDATE SET
                     kind             = excluded.kind,
                     title            = excluded.title,
                     avatar_url       = excluded.avatar_url,
                     pinned           = excluded.pinned,
                     muted            = excluded.muted,
                     unread_count     = excluded.unread_count,
                     last_activity_ms = MAX(last_activity_ms, excluded.last_activity_ms),
                     sync_cursor      = COALESCE(excluded.sync_cursor, sync_cursor)",
            )?
            .execute(params![
                meta.id,
                kind_to_str(meta.kind),
                meta.title,
                meta.avatar_url,
                meta.pinned,
                meta.muted,
                meta.unread_count,
                meta.last_activity.map(ts_to_ms).unwrap_or(0),
                meta.sync_cursor,
            ])?;
        Ok(())
    }

    pub fn thread_meta(&self, id: &str) -> Result<Option<ThreadMeta>> {
        type Raw = (
            String,
            String,
            String,
            Option<String>,
            bool,
            bool,
            u32,
            i64,
            Option<String>,
        );
        let raw: Option<Raw> = self
            .conn
            .prepare_cached(
                "SELECT id, kind, title, avatar_url, pinned, muted, unread_count,
                        last_activity_ms, sync_cursor
                 FROM threads WHERE id = ?1",
            )?
            .query_row([id], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                    r.get(8)?,
                ))
            })
            .optional()?;
        let Some((id, kind, title, avatar_url, pinned, muted, unread_count, last_ms, cursor)) = raw
        else {
            return Ok(None);
        };
        Ok(Some(ThreadMeta {
            id,
            kind: kind_from_str(&kind)?,
            title,
            avatar_url,
            pinned,
            muted,
            unread_count,
            last_activity: if last_ms > 0 {
                Some(ms_to_ts(last_ms)?)
            } else {
                None
            },
            sync_cursor: cursor,
        }))
    }

    fn update_thread(&self, sql: &str, id: &str, value: impl rusqlite::ToSql) -> Result<bool> {
        let n = self.conn.prepare_cached(sql)?.execute(params![id, value])?;
        Ok(n > 0)
    }

    /// Ghim / bỏ ghim. Trả `false` nếu chưa có hội thoại.
    pub fn set_pinned(&self, thread_id: &str, pinned: bool) -> Result<bool> {
        self.update_thread(
            "UPDATE threads SET pinned = ?2 WHERE id = ?1",
            thread_id,
            pinned,
        )
    }

    /// Tắt / bật thông báo. Trả `false` nếu chưa có hội thoại.
    pub fn set_muted(&self, thread_id: &str, muted: bool) -> Result<bool> {
        self.update_thread(
            "UPDATE threads SET muted = ?2 WHERE id = ?1",
            thread_id,
            muted,
        )
    }

    /// Đặt số chưa đọc = 0. Trả `false` nếu chưa có hội thoại.
    pub fn mark_read(&self, thread_id: &str) -> Result<bool> {
        self.update_thread(
            "UPDATE threads SET unread_count = ?2 WHERE id = ?1",
            thread_id,
            0,
        )
    }

    /// Ghi con trỏ đồng bộ của hội thoại (`None` = xoá). Trả `false` nếu chưa có hội thoại.
    pub fn set_sync_cursor(&self, thread_id: &str, cursor: Option<&str>) -> Result<bool> {
        self.update_thread(
            "UPDATE threads SET sync_cursor = ?2 WHERE id = ?1",
            thread_id,
            cursor,
        )
    }

    /// Xoá hẳn một hội thoại khỏi máy: tin nhắn (kể cả chỉ mục tìm kiếm), dòng `threads` và —
    /// nếu là nhóm — dòng `chat_groups`. Dùng khi rời nhóm / bị mời ra khỏi nhóm: hội thoại biến
    /// khỏi danh sách như trên Zalo. Trả `true` nếu có gì bị xoá. Idempotent.
    pub fn delete_thread(&self, thread_id: &str) -> Result<bool> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM messages_fts WHERE rowid IN
                 (SELECT seq FROM messages WHERE thread_id = ?1)",
            [thread_id],
        )?;
        let msgs = tx.execute("DELETE FROM messages WHERE thread_id = ?1", [thread_id])?;
        let threads = tx.execute("DELETE FROM threads WHERE id = ?1", [thread_id])?;
        let groups = tx.execute("DELETE FROM chat_groups WHERE id = ?1", [thread_id])?;
        tx.execute(
            "DELETE FROM group_settings WHERE group_id = ?1",
            [thread_id],
        )?;
        tx.execute("DELETE FROM thread_flags WHERE thread_id = ?1", [thread_id])?;
        tx.commit()?;
        Ok(msgs + threads + groups > 0)
    }

    /// Tổng số tin chưa đọc cho badge: bỏ hội thoại đang tắt thông báo (tắt có hạn đã hết hạn thì
    /// tính lại) và hội thoại **ẩn**; hội thoại "đánh dấu chưa đọc" mà không có tin chưa đọc tính
    /// là 1. Hội thoại lưu trữ vẫn tính.
    pub fn total_unread(&self) -> Result<u32> {
        let n: i64 = self.conn.query_row(
            "SELECT COALESCE(SUM(CASE WHEN t.unread_count > 0 THEN t.unread_count
                                      WHEN COALESCE(f.marked_unread, 0) = 1 THEN 1
                                      ELSE 0 END), 0)
             FROM threads t LEFT JOIN thread_flags f ON f.thread_id = t.id
             WHERE (t.muted = 0 OR (f.muted_until_ms IS NOT NULL AND f.muted_until_ms <= ?1))
               AND COALESCE(f.hidden, 0) = 0
               AND (COALESCE(f.cleared_at_ms, 0) = 0 OR t.last_activity_ms > f.cleared_at_ms)",
            [now_ms()],
            |r| r.get(0),
        )?;
        Ok(u32::try_from(n).unwrap_or(u32::MAX))
    }

    /// Danh sách hội thoại cho UI: ghim trước, rồi hoạt động gần nhất trước; kèm tin mới nhất.
    pub fn list_conversations(&self) -> Result<Vec<Conversation>> {
        let mut stmt = self.conn.prepare_cached(&conversations_sql())?;
        let rows = stmt
            .query_map([None::<&str>], ConversationRow::read)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let now = now_ms();
        rows.into_iter().map(|r| r.into_conversation(now)).collect()
    }

    /// Một hội thoại (cùng quy tắc tên / ảnh như `list_conversations`).
    pub fn conversation(&self, thread_id: &str) -> Result<Option<Conversation>> {
        let row = self
            .conn
            .prepare_cached(&conversations_sql())?
            .query_row([Some(thread_id)], ConversationRow::read)
            .optional()?;
        row.map(|r| r.into_conversation(now_ms())).transpose()
    }
}
