//! Tìm kiếm tin nhắn offline: FTS5 trên chữ đã bỏ dấu tiếng Việt.
//!
//! Bảng `messages_fts(body)` chỉ chứa `fold_vietnamese(chữ của tin)`, rowid = `messages.seq`.
//! Truy vấn cũng được bỏ dấu rồi tách từ, nên "xin chao" khớp "Xin chào" và "da nang" khớp
//! "Đà Nẵng". Đồng bộ chỉ mục làm thủ công trong Rust (chèn / xác nhận / thu hồi / xoá).

use rusqlite::{Connection, params};
use shared::model::{Content, Message};
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use super::Store;
use super::messages::{MESSAGE_COLS, MessageRow};
use crate::Result;

/// Số từ tối đa lấy từ câu truy vấn (chặn truy vấn quá dài).
const MAX_QUERY_TOKENS: usize = 16;

/// Bỏ dấu tiếng Việt + chữ thường: tách NFD, bỏ dấu kết hợp, đ/Đ → d.
///
/// `fold_vietnamese("Đà Nẵng")` == `"da nang"`.
pub fn fold_vietnamese(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.nfd() {
        if is_combining_mark(c) {
            continue;
        }
        match c {
            // Đ/đ không tách được bằng NFD; Ð/ð (eth) hay bị gõ nhầm thay cho Đ.
            'đ' | 'Đ' | 'ð' | 'Ð' => out.push('d'),
            _ => out.extend(c.to_lowercase()),
        }
    }
    out
}

/// Chữ dùng để đánh chỉ mục của một nội dung (chưa bỏ dấu). Rỗng = không đánh chỉ mục.
pub(super) fn searchable_text(content: &Content) -> String {
    match content {
        Content::Text { text } => text.clone(),
        Content::Link {
            url,
            title,
            description,
            ..
        } => [title.as_deref(), description.as_deref(), Some(url.as_str())]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join("\n"),
        Content::File { name, .. } => name.clone(),
        Content::Unsupported { summary, .. } => summary.clone(),
        Content::Poll { question, .. } => question.clone(),
        Content::Contact { name, .. } => name.clone(),
        Content::Location { title, address, .. } => [title.as_deref(), address.as_deref()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join("\n"),
        Content::Reminder { title, .. } => title.clone(),
        Content::Image { .. }
        | Content::Sticker { .. }
        | Content::Video { .. }
        | Content::Voice { .. }
        | Content::Gif { .. } => String::new(),
    }
}

/// Ghi lại chỉ mục cho dòng `seq` (xoá nếu `body` rỗng).
pub(super) fn fts_set(conn: &Connection, seq: i64, body: &str) -> Result<()> {
    fts_remove(conn, seq)?;
    let folded = fold_vietnamese(body);
    if !folded.trim().is_empty() {
        conn.prepare_cached("INSERT INTO messages_fts (rowid, body) VALUES (?1, ?2)")?
            .execute(params![seq, folded])?;
    }
    Ok(())
}

pub(super) fn fts_remove(conn: &Connection, seq: i64) -> Result<()> {
    conn.prepare_cached("DELETE FROM messages_fts WHERE rowid = ?1")?
        .execute([seq])?;
    Ok(())
}

/// Câu truy vấn FTS5 an toàn từ chữ người dùng gõ: bỏ dấu, tách theo ký tự không phải chữ/số
/// (giống tokenizer unicode61), mỗi từ đặt trong ngoặc kép (không còn cú pháp FTS nào lọt qua),
/// từ cuối khớp tiền tố (đang gõ dở). `None` nếu không còn từ nào.
pub(super) fn build_match_query(query: &str) -> Option<String> {
    let folded = fold_vietnamese(query);
    let tokens: Vec<&str> = folded
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .take(MAX_QUERY_TOKENS)
        .collect();
    let (last, rest) = tokens.split_last()?;
    let mut out = String::new();
    for t in rest {
        out.push('"');
        out.push_str(t);
        out.push_str("\" ");
    }
    out.push('"');
    out.push_str(last);
    out.push_str("\"*");
    Some(out)
}

impl Store {
    /// Tìm tin nhắn trong mọi hội thoại (không phân biệt dấu / hoa thường), mới nhất trước.
    pub fn search_messages(&self, query: &str, limit: usize) -> Result<Vec<Message>> {
        self.search_impl(None, query, limit)
    }

    /// Như `search_messages` nhưng chỉ trong một hội thoại.
    pub fn search_messages_in(
        &self,
        thread_id: &str,
        query: &str,
        limit: usize,
    ) -> Result<Vec<Message>> {
        self.search_impl(Some(thread_id), query, limit)
    }

    fn search_impl(
        &self,
        thread_id: Option<&str>,
        query: &str,
        limit: usize,
    ) -> Result<Vec<Message>> {
        let Some(fts_query) = build_match_query(query) else {
            return Ok(Vec::new());
        };
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let sql = format!(
            "SELECT {MESSAGE_COLS}
             FROM messages_fts JOIN messages m ON m.seq = messages_fts.rowid
             WHERE messages_fts MATCH ?1 AND (?2 IS NULL OR m.thread_id = ?2) AND m.recalled = 0
             ORDER BY m.sent_at_ms DESC, m.id DESC
             LIMIT ?3"
        );
        let mut stmt = self.conn.prepare_cached(&sql)?;
        let rows = stmt
            .query_map(params![fts_query, thread_id, limit], |r| {
                MessageRow::read(r, 0)
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter().map(MessageRow::into_message).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fold_basic() {
        assert_eq!(fold_vietnamese("Xin chào"), "xin chao");
        assert_eq!(fold_vietnamese("Đà Nẵng"), "da nang");
        assert_eq!(fold_vietnamese("đường ĐI"), "duong di");
        assert_eq!(
            fold_vietnamese("Tiếng Việt có dấu: ắ ằ ẳ ẵ ặ ơ ư ỹ"),
            "tieng viet co dau: a a a a a o u y"
        );
        assert_eq!(fold_vietnamese("ABC xyz 123"), "abc xyz 123");
        assert_eq!(fold_vietnamese(""), "");
    }

    #[test]
    fn fold_precomposed_and_decomposed_agree() {
        let nfc: String = "Nguyễn Thị Hướng".nfc().collect();
        let nfd: String = "Nguyễn Thị Hướng".nfd().collect();
        assert_eq!(fold_vietnamese(&nfc), "nguyen thi huong");
        assert_eq!(fold_vietnamese(&nfd), "nguyen thi huong");
    }

    #[test]
    fn fold_keeps_emoji_and_other_scripts() {
        assert_eq!(fold_vietnamese("Chào 👋 世界"), "chao 👋 世界");
    }

    #[test]
    fn match_query_quotes_and_prefixes() {
        assert_eq!(
            build_match_query("Xin chào").as_deref(),
            Some(r#""xin" "chao"*"#)
        );
        assert_eq!(build_match_query("Đà").as_deref(), Some(r#""da"*"#));
        assert_eq!(build_match_query("   ").as_deref(), None);
        assert_eq!(build_match_query("\"*()").as_deref(), None);
    }

    #[test]
    fn match_query_neutralizes_fts_syntax() {
        // Toán tử / cột / ngoặc của FTS5 chỉ còn là từ thường trong ngoặc kép.
        let q = build_match_query(r#"body:abc OR "x" NEAR(y) -z ^w"#).unwrap();
        assert_eq!(q, r#""body" "abc" "or" "x" "near" "y" "z" "w"*"#);
    }

    #[test]
    fn match_query_limits_tokens() {
        let long = "a ".repeat(100);
        let q = build_match_query(&long).unwrap();
        assert_eq!(q.matches('"').count(), MAX_QUERY_TOKENS * 2);
    }

    #[test]
    fn searchable_text_by_kind() {
        assert_eq!(
            searchable_text(&Content::Text {
                text: "chào".into()
            }),
            "chào"
        );
        assert_eq!(
            searchable_text(&Content::File {
                url: "https://example.invalid/f".into(),
                name: "Báo cáo.pdf".into(),
                size: 1
            }),
            "Báo cáo.pdf"
        );
        assert_eq!(
            searchable_text(&Content::Image {
                group_layout_id: None,
                url: "https://example.invalid/i".into(),
                thumb_url: None,
                width: None,
                height: None,
                caption: None,
            }),
            ""
        );
    }
}
