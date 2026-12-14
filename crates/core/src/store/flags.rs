//! Phase 6.7: cờ hội thoại (`thread_flags`) và tin nhắn nhanh (kv).
//!
//! Một dòng `thread_flags` cho mỗi hội thoại có cờ khác mặc định; không khoá ngoại tới `threads`
//! (cờ từ máy chủ có thể tới trước hội thoại). `list_conversations` ghép cờ vào
//! `Conversation::flags`.

use rusqlite::{OptionalExtension, params};
use shared::Timestamp;
use shared::model::{ConvFlags, QuickMessage, ThreadKind};

use super::{Store, from_json, ms_to_ts, to_json, ts_to_ms};
use crate::Result;

/// Khoá `kv` lưu danh sách [`QuickMessage`] (JSON). Bị xoá bởi [`Store::wipe`].
pub const QUICK_MESSAGES_KEY: &str = "quick_messages";

/// Cột cờ bật/tắt của `thread_flags`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Flag {
    Archived,
    Hidden,
    MarkedUnread,
}

impl Flag {
    fn column(self) -> &'static str {
        match self {
            Flag::Archived => "archived",
            Flag::Hidden => "hidden",
            Flag::MarkedUnread => "marked_unread",
        }
    }
}

impl Store {
    fn ensure_flags_row(&self, thread_id: &str) -> Result<()> {
        self.conn
            .prepare_cached(
                "INSERT INTO thread_flags (thread_id) VALUES (?1) ON CONFLICT(thread_id) DO NOTHING",
            )?
            .execute([thread_id])?;
        Ok(())
    }

    /// Đặt một cờ; trả `true` nếu giá trị đổi.
    fn set_flag(&self, thread_id: &str, flag: Flag, on: bool) -> Result<bool> {
        let col = flag.column();
        let before: Option<bool> = self
            .conn
            .prepare_cached(&format!(
                "SELECT {col} FROM thread_flags WHERE thread_id = ?1"
            ))?
            .query_row([thread_id], |r| r.get(0))
            .optional()?;
        if before.unwrap_or(false) == on {
            return Ok(false);
        }
        self.ensure_flags_row(thread_id)?;
        self.conn
            .prepare_cached(&format!(
                "UPDATE thread_flags SET {col} = ?2 WHERE thread_id = ?1"
            ))?
            .execute(params![thread_id, on])?;
        Ok(true)
    }

    /// Thay toàn bộ tập hội thoại có cờ `flag` bằng `ids` (đồng bộ từ máy chủ).
    fn replace_flag(&self, flag: Flag, ids: &[String]) -> Result<()> {
        let col = flag.column();
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(&format!("UPDATE thread_flags SET {col} = 0"), [])?;
        for id in ids {
            self.ensure_flags_row(id)?;
            tx.execute(
                &format!("UPDATE thread_flags SET {col} = 1 WHERE thread_id = ?1"),
                [id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Cờ của một hội thoại (mặc định nếu chưa có). `muted_until` chỉ có khi hội thoại đang tắt
    /// thông báo và chưa hết hạn.
    pub fn conv_flags(&self, thread_id: &str) -> Result<ConvFlags> {
        type Raw = (bool, bool, bool, Option<i64>, Option<i64>, Option<bool>);
        let raw: Option<Raw> = self
            .conn
            .prepare_cached(
                "SELECT f.archived, f.hidden, f.marked_unread, f.auto_delete_ms, f.muted_until_ms,
                        (SELECT t.muted FROM threads t WHERE t.id = f.thread_id)
                 FROM thread_flags f WHERE f.thread_id = ?1",
            )?
            .query_row([thread_id], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            })
            .optional()?;
        let Some((archived, hidden, marked_unread, auto_delete_ms, muted_until_ms, muted)) = raw
        else {
            return Ok(ConvFlags::default());
        };
        let now = super::now_ms();
        let muted_until = match muted_until_ms {
            Some(u) if muted.unwrap_or(false) && u > now => Some(ms_to_ts(u)?),
            _ => None,
        };
        Ok(ConvFlags {
            archived,
            hidden,
            marked_unread,
            auto_delete_ms: auto_delete_ms
                .filter(|v| *v > 0)
                .and_then(|v| u64::try_from(v).ok()),
            muted_until,
        })
    }

    /// Lưu trữ / bỏ lưu trữ. Trả `true` nếu đổi.
    pub fn set_archived(&self, thread_id: &str, archived: bool) -> Result<bool> {
        self.set_flag(thread_id, Flag::Archived, archived)
    }

    /// Ẩn / bỏ ẩn. Trả `true` nếu đổi.
    pub fn set_hidden(&self, thread_id: &str, hidden: bool) -> Result<bool> {
        self.set_flag(thread_id, Flag::Hidden, hidden)
    }

    /// Đánh dấu / bỏ đánh dấu chưa đọc. Trả `true` nếu đổi.
    pub fn set_marked_unread(&self, thread_id: &str, marked: bool) -> Result<bool> {
        self.set_flag(thread_id, Flag::MarkedUnread, marked)
    }

    /// Hội thoại đang được đánh dấu chưa đọc?
    pub fn is_marked_unread(&self, thread_id: &str) -> Result<bool> {
        Ok(self
            .conn
            .prepare_cached("SELECT marked_unread FROM thread_flags WHERE thread_id = ?1")?
            .query_row([thread_id], |r| r.get::<_, bool>(0))
            .optional()?
            .unwrap_or(false))
    }

    /// Thay tập hội thoại lưu trữ (đồng bộ `getArchivedChatList`).
    pub fn replace_archived(&self, ids: &[String]) -> Result<()> {
        self.replace_flag(Flag::Archived, ids)
    }

    /// Thay tập hội thoại ẩn (đồng bộ `getHiddenConversations`).
    pub fn replace_hidden(&self, ids: &[String]) -> Result<()> {
        self.replace_flag(Flag::Hidden, ids)
    }

    /// Thay tập hội thoại đánh dấu chưa đọc (đồng bộ `getUnreadMark`).
    pub fn replace_marked_unread(&self, ids: &[String]) -> Result<()> {
        self.replace_flag(Flag::MarkedUnread, ids)
    }

    /// Tin tự xoá (ms; `None`/0 = tắt).
    pub fn set_auto_delete(&self, thread_id: &str, ttl_ms: Option<u64>) -> Result<()> {
        self.ensure_flags_row(thread_id)?;
        let v = ttl_ms
            .filter(|v| *v > 0)
            .map(|v| i64::try_from(v).unwrap_or(i64::MAX));
        self.conn
            .prepare_cached("UPDATE thread_flags SET auto_delete_ms = ?2 WHERE thread_id = ?1")?
            .execute(params![thread_id, v])?;
        Ok(())
    }

    /// Thay toàn bộ thiết lập tin tự xoá (đồng bộ `getAutoDeleteChat`): `(id, ttl ms)`.
    pub fn replace_auto_delete(&self, items: &[(String, u64)]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("UPDATE thread_flags SET auto_delete_ms = NULL", [])?;
        for (id, ttl) in items {
            self.set_auto_delete(id, Some(*ttl))?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Hạn tắt thông báo (`None` = không hạn / không tắt). Không đổi cờ `threads.muted`.
    pub fn set_muted_until(&self, thread_id: &str, until: Option<Timestamp>) -> Result<()> {
        if until.is_none() {
            self.conn
                .prepare_cached(
                    "UPDATE thread_flags SET muted_until_ms = NULL WHERE thread_id = ?1",
                )?
                .execute([thread_id])?;
            return Ok(());
        }
        self.ensure_flags_row(thread_id)?;
        self.conn
            .prepare_cached("UPDATE thread_flags SET muted_until_ms = ?2 WHERE thread_id = ?1")?
            .execute(params![thread_id, until.map(ts_to_ms)])?;
        Ok(())
    }

    /// Thay toàn bộ trạng thái tắt thông báo (đồng bộ `getMute`): hội thoại trong `items` được
    /// tắt (kèm hạn, `None` = mãi mãi), mọi hội thoại khác bật lại. Không tạo hội thoại mới.
    pub fn replace_mutes(&self, items: &[(String, ThreadKind, Option<Timestamp>)]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("UPDATE threads SET muted = 0 WHERE muted <> 0", [])?;
        tx.execute("UPDATE thread_flags SET muted_until_ms = NULL", [])?;
        for (id, _kind, until) in items {
            tx.execute("UPDATE threads SET muted = 1 WHERE id = ?1", [id])?;
            if until.is_some() {
                self.set_muted_until(id, *until)?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// "Xoá hội thoại" ở máy này lúc `at`: xoá mọi tin (và chỉ mục tìm kiếm), đặt chưa đọc = 0,
    /// bỏ đánh dấu chưa đọc, ghi mốc `cleared_at_ms`. Dòng `threads`, cờ khác và thông tin người
    /// dùng / nhóm giữ nguyên. Hội thoại biến khỏi `list_conversations` tới khi có tin mới hơn
    /// `at`; tin cũ hơn (lịch sử nạp lại) bị bỏ qua. Trả `true` nếu có tin bị xoá.
    pub fn clear_conversation(&self, thread_id: &str, at: Timestamp) -> Result<bool> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM messages_fts WHERE rowid IN
                 (SELECT seq FROM messages WHERE thread_id = ?1)",
            [thread_id],
        )?;
        let n = tx.execute("DELETE FROM messages WHERE thread_id = ?1", [thread_id])?;
        tx.execute(
            "UPDATE threads SET unread_count = 0 WHERE id = ?1",
            [thread_id],
        )?;
        self.ensure_flags_row(thread_id)?;
        tx.execute(
            "UPDATE thread_flags SET cleared_at_ms = MAX(cleared_at_ms, ?2), marked_unread = 0
             WHERE thread_id = ?1",
            params![thread_id, ts_to_ms(at)],
        )?;
        tx.commit()?;
        Ok(n > 0)
    }

    // ---------------------------------------------------------------- tin nhắn nhanh

    /// Tin nhắn nhanh đã đồng bộ (rỗng nếu chưa có / JSON hỏng).
    pub fn quick_messages(&self) -> Result<Vec<QuickMessage>> {
        Ok(match self.kv_get(QUICK_MESSAGES_KEY)? {
            Some(json) => from_json(&json, "tin nhắn nhanh").unwrap_or_else(|e| {
                tracing::warn!("tin nhắn nhanh lưu bị hỏng, bỏ qua: {e}");
                Vec::new()
            }),
            None => Vec::new(),
        })
    }

    pub fn save_quick_messages(&self, items: &[QuickMessage]) -> Result<()> {
        self.kv_set(QUICK_MESSAGES_KEY, &to_json(items)?)
    }
}
