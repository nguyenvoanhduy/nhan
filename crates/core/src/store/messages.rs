//! Tin nhắn: chèn idempotent, tin chờ gửi → xác nhận, thu hồi, xoá cục bộ, reaction, phân trang.
//!
//! Chống trùng:
//! - theo `id` (msgId): chèn lại cùng id → `InsertOutcome::Duplicate`.
//! - tin của mình theo `(thread_id, client_id)`: app có thể chèn bản "chờ gửi" với id tạm
//!   (`insert_pending`) trước khi biết id máy chủ. Khi bản từ máy chủ tới (qua `insert_message`
//!   — vd tiếng vọng WS) hoặc khi gọi `confirm_sent`, dòng chờ được cập nhật thay vì nhân đôi.

use rusqlite::{Connection, OptionalExtension, Row, params};
use shared::Timestamp;
use shared::model::{Content, Message, MessageId, Reaction, SendStatus};

use super::{
    Store, from_json, kind_from_str, kind_to_str, ms_to_ts, search, threads, to_json, ts_to_ms,
};
use crate::{Error, Result};

/// Kết quả của `insert_message` / `insert_pending`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertOutcome {
    /// Tin mới được thêm.
    Inserted,
    /// Tin của mình khớp một bản chờ gửi (cùng hội thoại + client_id) → bản chờ đã được xác nhận
    /// và mang id máy chủ.
    Confirmed,
    /// Đã có (cùng id, hoặc trùng bản chờ gửi) → không làm gì.
    Duplicate,
}

impl InsertOutcome {
    /// `true` nếu cache thay đổi (UI nên cập nhật).
    pub fn changed(self) -> bool {
        !matches!(self, InsertOutcome::Duplicate)
    }
}

/// Con trỏ phân trang: lấy các tin **trước** vị trí này (thứ tự `(sent_at, id)`).
/// Thường tạo từ tin cũ nhất đang hiển thị: `MessageCursor::of(&oldest)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageCursor {
    pub sent_at: Timestamp,
    pub id: MessageId,
}

impl MessageCursor {
    pub fn of(msg: &Message) -> Self {
        MessageCursor {
            sent_at: msg.sent_at,
            id: msg.id.clone(),
        }
    }
}

impl From<&Message> for MessageCursor {
    fn from(msg: &Message) -> Self {
        MessageCursor::of(msg)
    }
}

/// Cột đọc tin nhắn, bảng có bí danh `m`. Thứ tự phải khớp `MessageRow::read`.
pub(super) const MESSAGE_COLS: &str = "m.id, m.client_id, m.thread_id, m.thread_kind, m.sender_id, \
     m.sender_name, m.is_self, m.content, m.quote, m.mentions, m.reactions, m.recalled, m.sent_at_ms, m.pending";

/// Dòng thô; JSON/thời điểm giải mã ngoài closure của rusqlite để lỗi ra `Error::Data`.
pub(super) struct MessageRow {
    id: String,
    client_id: String,
    thread_id: String,
    thread_kind: String,
    sender_id: String,
    sender_name: Option<String>,
    is_self: bool,
    content: String,
    quote: Option<String>,
    mentions: String,
    reactions: String,
    recalled: bool,
    sent_at_ms: i64,
    /// 0 = đã gửi, 1 = chờ gửi, 2 = gửi lỗi.
    pending: i64,
}

impl MessageRow {
    /// Đọc `MESSAGE_COLS` bắt đầu từ cột `at`.
    pub(super) fn read(r: &Row<'_>, at: usize) -> rusqlite::Result<Self> {
        Ok(MessageRow {
            id: r.get(at)?,
            client_id: r.get(at + 1)?,
            thread_id: r.get(at + 2)?,
            thread_kind: r.get(at + 3)?,
            sender_id: r.get(at + 4)?,
            sender_name: r.get(at + 5)?,
            is_self: r.get(at + 6)?,
            content: r.get(at + 7)?,
            quote: r.get(at + 8)?,
            mentions: r.get(at + 9)?,
            reactions: r.get(at + 10)?,
            recalled: r.get(at + 11)?,
            sent_at_ms: r.get(at + 12)?,
            pending: r.get(at + 13)?,
        })
    }

    /// Như `read` nhưng trả `None` nếu LEFT JOIN không khớp (cột id là NULL).
    pub(super) fn read_opt(r: &Row<'_>, at: usize) -> rusqlite::Result<Option<Self>> {
        match r.get::<_, Option<String>>(at)? {
            Some(_) => Self::read(r, at).map(Some),
            None => Ok(None),
        }
    }

    pub(super) fn into_message(self) -> Result<Message> {
        Ok(Message {
            styles: Vec::new(),
            ttl_ms: None,
            urgency: Default::default(),
            thread_kind: kind_from_str(&self.thread_kind)?,
            content: from_json(&self.content, "content")?,
            quote: self
                .quote
                .as_deref()
                .map(|q| from_json(q, "quote"))
                .transpose()?,
            mentions: from_json(&self.mentions, "mentions")?,
            reactions: from_json(&self.reactions, "reactions")?,
            sent_at: ms_to_ts(self.sent_at_ms)?,
            id: self.id,
            client_id: self.client_id,
            thread_id: self.thread_id,
            sender_id: self.sender_id,
            sender_name: self.sender_name,
            is_self: self.is_self,
            recalled: self.recalled,
            status: match self.pending {
                1 => SendStatus::Pending,
                2 => SendStatus::Failed,
                _ => SendStatus::Sent,
            },
        })
    }
}

/// Nội dung thay thế cho tin đã thu hồi: Nhắn không giữ lại nội dung người gửi đã thu hồi.
fn recalled_placeholder() -> Content {
    Content::Unsupported {
        kind: "recalled".into(),
        summary: String::new(),
    }
}

/// Các cột JSON sẽ ghi xuống cho một tin (đã xoá nội dung nếu tin bị thu hồi).
struct Encoded {
    content: String,
    quote: Option<String>,
    mentions: String,
    reactions: String,
    sent_at_ms: i64,
    fts_body: String,
}

fn encode(msg: &Message) -> Result<Encoded> {
    let reactions = to_json(&msg.reactions)?;
    let sent_at_ms = ts_to_ms(msg.sent_at);
    if msg.recalled {
        return Ok(Encoded {
            content: to_json(&recalled_placeholder())?,
            quote: None,
            mentions: "[]".into(),
            reactions,
            sent_at_ms,
            fts_body: String::new(),
        });
    }
    Ok(Encoded {
        content: to_json(&msg.content)?,
        quote: msg.quote.as_ref().map(to_json).transpose()?,
        mentions: to_json(&msg.mentions)?,
        reactions,
        sent_at_ms,
        fts_body: search::searchable_text(&msg.content),
    })
}

fn seq_of(conn: &Connection, id: &str) -> Result<Option<i64>> {
    Ok(conn
        .prepare_cached("SELECT seq FROM messages WHERE id = ?1")?
        .query_row([id], |r| r.get(0))
        .optional()?)
}

/// Dòng chờ gửi của mình theo (thread, client_id): (seq, id).
fn pending_of(
    conn: &Connection,
    thread_id: &str,
    client_id: &str,
) -> Result<Option<(i64, String)>> {
    Ok(conn
        .prepare_cached(
            "SELECT seq, id FROM messages
             WHERE thread_id = ?1 AND client_id = ?2 AND is_self = 1 AND pending IN (1, 2)
             LIMIT 1",
        )?
        .query_row([thread_id, client_id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?)
}

/// Lõi của `insert_message` / `insert_pending`, chạy trong transaction của caller.
fn insert_in(
    conn: &Connection,
    msg: &Message,
    count_unread: bool,
    pending: bool,
) -> Result<InsertOutcome> {
    if seq_of(conn, &msg.id)?.is_some() {
        return Ok(InsertOutcome::Duplicate);
    }
    let enc = encode(msg)?;
    let has_client_id = msg.is_self && !msg.client_id.is_empty();

    if has_client_id && let Some((seq, _)) = pending_of(conn, &msg.thread_id, &msg.client_id)? {
        if pending {
            // Cùng một bản chờ gửi được chèn hai lần.
            return Ok(InsertOutcome::Duplicate);
        }
        // Bản từ máy chủ của tin đang chờ → xác nhận dòng chờ.
        conn.prepare_cached(
            "UPDATE messages SET
                 id = ?2, thread_kind = ?3, sender_id = ?4, sender_name = ?5, pending = 0,
                 recalled = ?6, sent_at_ms = ?7, content = ?8, quote = ?9, mentions = ?10,
                 reactions = ?11
             WHERE seq = ?1",
        )?
        .execute(params![
            seq,
            msg.id,
            kind_to_str(msg.thread_kind),
            msg.sender_id,
            msg.sender_name,
            msg.recalled,
            enc.sent_at_ms,
            enc.content,
            enc.quote,
            enc.mentions,
            enc.reactions,
        ])?;
        search::fts_set(conn, seq, &enc.fts_body)?;
        threads::bump_activity(conn, &msg.thread_id, enc.sent_at_ms)?;
        return Ok(InsertOutcome::Confirmed);
    }

    threads::ensure_thread(conn, &msg.thread_id, msg.thread_kind)?;
    conn.prepare_cached(
        "INSERT INTO messages
             (id, client_id, thread_id, thread_kind, sender_id, sender_name, is_self, pending,
              recalled, sent_at_ms, content, quote, mentions, reactions)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
    )?
    .execute(params![
        msg.id,
        msg.client_id,
        msg.thread_id,
        kind_to_str(msg.thread_kind),
        msg.sender_id,
        msg.sender_name,
        msg.is_self,
        pending,
        msg.recalled,
        enc.sent_at_ms,
        enc.content,
        enc.quote,
        enc.mentions,
        enc.reactions,
    ])?;
    let seq = conn.last_insert_rowid();
    search::fts_set(conn, seq, &enc.fts_body)?;
    threads::bump_activity(conn, &msg.thread_id, enc.sent_at_ms)?;
    if count_unread && !msg.is_self {
        conn.prepare_cached("UPDATE threads SET unread_count = unread_count + 1 WHERE id = ?1")?
            .execute([&msg.thread_id])?;
    }
    Ok(InsertOutcome::Inserted)
}

fn query_messages(
    conn: &Connection,
    sql: &str,
    params: impl rusqlite::Params,
) -> Result<Vec<Message>> {
    let mut stmt = conn.prepare_cached(sql)?;
    let rows = stmt
        .query_map(params, |r| MessageRow::read(r, 0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter().map(MessageRow::into_message).collect()
}

impl Store {
    /// Lưu một tin (từ máy chủ / realtime / lịch sử). Idempotent theo `id`; tin của mình khớp bản
    /// chờ gửi (cùng hội thoại + `client_id`) thì xác nhận bản chờ đó.
    ///
    /// Tự tạo dòng `threads` nếu chưa có và đẩy `last_activity` lên. `count_unread`: tăng số chưa
    /// đọc khi tin **mới** không phải của mình — truyền `false` khi hội thoại đang mở trên màn hình
    /// hoặc khi nạp lịch sử cũ.
    pub fn insert_message(&self, msg: &Message, count_unread: bool) -> Result<InsertOutcome> {
        let tx = self.conn.unchecked_transaction()?;
        let out = insert_in(&tx, msg, count_unread, false)?;
        tx.commit()?;
        Ok(out)
    }

    /// Như `insert_message` cho nhiều tin, trong một transaction (nạp lịch sử nhanh hơn).
    pub fn insert_messages(
        &self,
        msgs: &[Message],
        count_unread: bool,
    ) -> Result<Vec<InsertOutcome>> {
        let tx = self.conn.unchecked_transaction()?;
        let out = msgs
            .iter()
            .map(|m| insert_in(&tx, m, count_unread, false))
            .collect::<Result<Vec<_>>>()?;
        tx.commit()?;
        Ok(out)
    }

    /// Chèn bản "chờ gửi" (tiếng vọng cục bộ) của tin mình vừa gửi, với `id` tạm.
    /// Yêu cầu `is_self` và `client_id` khác rỗng. Sau đó gọi `confirm_sent` (hoặc để
    /// `insert_message` của bản từ máy chủ tự khớp theo `client_id`).
    pub fn insert_pending(&self, msg: &Message) -> Result<InsertOutcome> {
        if !msg.is_self || msg.client_id.is_empty() {
            return Err(Error::Data(
                "tin chờ gửi phải là tin của mình và có client_id".into(),
            ));
        }
        let tx = self.conn.unchecked_transaction()?;
        let out = insert_in(&tx, msg, false, true)?;
        tx.commit()?;
        Ok(out)
    }

    /// Máy chủ đã nhận tin chờ gửi `(thread_id, client_id)`: gán id thật và (tuỳ chọn) thời
    /// điểm của máy chủ. Trả `false` nếu không còn bản chờ nào (vd đã được xác nhận qua
    /// `insert_message`). Nếu tin với `server_id` đã có sẵn thì bỏ bản chờ cho khỏi trùng.
    pub fn confirm_sent(
        &self,
        thread_id: &str,
        client_id: &str,
        server_id: &str,
        server_sent_at: Option<Timestamp>,
    ) -> Result<bool> {
        let tx = self.conn.unchecked_transaction()?;
        let Some((seq, _)) = pending_of(&tx, thread_id, client_id)? else {
            return Ok(false);
        };
        if seq_of(&tx, server_id)?.is_some() {
            search::fts_remove(&tx, seq)?;
            tx.execute("DELETE FROM messages WHERE seq = ?1", [seq])?;
        } else {
            let sent_at_ms = server_sent_at.map(ts_to_ms);
            tx.execute(
                "UPDATE messages SET id = ?2, pending = 0,
                     sent_at_ms = COALESCE(?3, sent_at_ms)
                 WHERE seq = ?1",
                params![seq, server_id, sent_at_ms],
            )?;
            if let Some(ms) = sent_at_ms {
                threads::bump_activity(&tx, thread_id, ms)?;
            }
        }
        tx.commit()?;
        Ok(true)
    }

    /// Tin còn đang chờ máy chủ xác nhận? (`false` nếu không có tin này.)
    pub fn is_pending(&self, message_id: &str) -> Result<bool> {
        Ok(self
            .conn
            .prepare_cached("SELECT pending FROM messages WHERE id = ?1")?
            .query_row([message_id], |r| r.get::<_, i64>(0).map(|p| p == 1))
            .optional()?
            .unwrap_or(false))
    }

    /// Đổi trạng thái tin chờ gửi `(thread_id, client_id)`: `Failed` khi gửi lỗi, `Pending` khi
    /// gửi lại. Trả `false` nếu không còn bản chờ (đã xác nhận). `Sent` dùng `confirm_sent`.
    pub fn set_send_status(
        &self,
        thread_id: &str,
        client_id: &str,
        status: SendStatus,
    ) -> Result<bool> {
        let flag = match status {
            SendStatus::Pending => 1,
            SendStatus::Failed => 2,
            SendStatus::Sent => {
                return Err(Error::Data("dùng confirm_sent để đánh dấu đã gửi".into()));
            }
        };
        Ok(self
            .conn
            .prepare_cached(
                "UPDATE messages SET pending = ?3
                 WHERE thread_id = ?1 AND client_id = ?2 AND is_self = 1 AND pending IN (1, 2)",
            )?
            .execute(params![thread_id, client_id, flag])?
            > 0)
    }

    /// Thay nội dung tin chờ gửi `(thread_id, client_id)` (vd gắn URL sau khi tải ảnh/tệp lên).
    /// Trả `false` nếu không còn bản chờ.
    pub fn set_pending_content(
        &self,
        thread_id: &str,
        client_id: &str,
        content: &Content,
    ) -> Result<bool> {
        let tx = self.conn.unchecked_transaction()?;
        let Some((seq, _)) = pending_of(&tx, thread_id, client_id)? else {
            return Ok(false);
        };
        tx.execute(
            "UPDATE messages SET content = ?2 WHERE seq = ?1",
            params![seq, to_json(content)?],
        )?;
        search::fts_set(&tx, seq, &search::searchable_text(content))?;
        tx.commit()?;
        Ok(true)
    }

    /// Đánh dấu thu hồi: xoá nội dung / trích dẫn / nhắc tên (tôn trọng ý người gửi), gỡ khỏi
    /// chỉ mục tìm kiếm. Trả `false` nếu không có tin.
    pub fn mark_recalled(&self, message_id: &str) -> Result<bool> {
        let tx = self.conn.unchecked_transaction()?;
        let Some(seq) = seq_of(&tx, message_id)? else {
            return Ok(false);
        };
        tx.execute(
            "UPDATE messages SET recalled = 1, content = ?2, quote = NULL, mentions = '[]'
             WHERE seq = ?1",
            params![seq, to_json(&recalled_placeholder())?],
        )?;
        search::fts_remove(&tx, seq)?;
        tx.commit()?;
        Ok(true)
    }

    /// Xoá tin khỏi cache cục bộ ("xoá phía tôi"). Trả `false` nếu không có tin.
    pub fn delete_message_local(&self, message_id: &str) -> Result<bool> {
        let tx = self.conn.unchecked_transaction()?;
        let Some(seq) = seq_of(&tx, message_id)? else {
            return Ok(false);
        };
        search::fts_remove(&tx, seq)?;
        tx.execute("DELETE FROM messages WHERE seq = ?1", [seq])?;
        tx.commit()?;
        Ok(true)
    }

    /// Thay toàn bộ reaction của tin. Trả `false` nếu không có tin.
    pub fn set_reactions(&self, message_id: &str, reactions: &[Reaction]) -> Result<bool> {
        let n = self
            .conn
            .prepare_cached("UPDATE messages SET reactions = ?2 WHERE id = ?1")?
            .execute(params![message_id, to_json(reactions)?])?;
        Ok(n > 0)
    }

    pub fn message(&self, message_id: &str) -> Result<Option<Message>> {
        let sql = format!("SELECT {MESSAGE_COLS} FROM messages m WHERE m.id = ?1");
        Ok(query_messages(&self.conn, &sql, [message_id])?
            .into_iter()
            .next())
    }

    /// Tin mới nhất của hội thoại (kể cả tin đã thu hồi).
    pub fn latest_message(&self, thread_id: &str) -> Result<Option<Message>> {
        let sql = format!(
            "SELECT {MESSAGE_COLS} FROM messages m WHERE m.thread_id = ?1
             ORDER BY m.sent_at_ms DESC, m.id DESC LIMIT 1"
        );
        Ok(query_messages(&self.conn, &sql, [thread_id])?
            .into_iter()
            .next())
    }

    /// Một trang tin của hội thoại, thứ tự cũ → mới: `limit` tin ngay **trước** `before`
    /// (không gồm chính nó), hoặc `limit` tin mới nhất nếu `before = None`. Cuộn lên để tải thêm:
    /// truyền `MessageCursor::of(&tin_cũ_nhất_đang_hiển_thị)`; trang rỗng = hết.
    pub fn messages(
        &self,
        thread_id: &str,
        before: Option<&MessageCursor>,
        limit: usize,
    ) -> Result<Vec<Message>> {
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let mut out = match before {
            None => {
                let sql = format!(
                    "SELECT {MESSAGE_COLS} FROM messages m WHERE m.thread_id = ?1
                     ORDER BY m.sent_at_ms DESC, m.id DESC LIMIT ?2"
                );
                query_messages(&self.conn, &sql, params![thread_id, limit])?
            }
            Some(c) => {
                let sql = format!(
                    "SELECT {MESSAGE_COLS} FROM messages m
                     WHERE m.thread_id = ?1 AND (m.sent_at_ms, m.id) < (?2, ?3)
                     ORDER BY m.sent_at_ms DESC, m.id DESC LIMIT ?4"
                );
                query_messages(
                    &self.conn,
                    &sql,
                    params![thread_id, ts_to_ms(c.sent_at), c.id, limit],
                )?
            }
        };
        out.reverse();
        Ok(out)
    }
}
