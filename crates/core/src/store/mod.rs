//! Cache cục bộ: SQLite (`rusqlite` bundled) + FTS5.
//!
//! `Store` là API **đồng bộ** bọc một `rusqlite::Connection` (Send, không Sync): tầng trên
//! (sync / EventBus) tự quyết định bọc trong `Mutex` hoặc chạy trên một luồng riêng.
//!
//! Bố cục:
//! - `schema`: migrations nhúng trong code, áp dụng theo `PRAGMA user_version`.
//! - `contacts`: người dùng (`users`) và nhóm (`chat_groups`).
//! - `threads`: siêu dữ liệu hội thoại (`threads`) và `list_conversations`.
//! - `messages`: tin nhắn (chèn idempotent, tin chờ gửi → xác nhận, thu hồi, xoá, reaction, phân trang).
//! - `search`: FTS5 trên chữ đã bỏ dấu tiếng Việt (`fold_vietnamese`).
//!
//! Quy ước lưu trữ: thời điểm là số nguyên mili-giây UTC; `Content`, `QuotePreview`, `Mention`,
//! `Reaction` và danh sách id là cột JSON (serde) vì không cần truy vấn theo chúng.

mod contacts;
mod messages;
mod schema;
mod search;
mod threads;

use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde::de::DeserializeOwned;
use shared::Timestamp;
use shared::model::ThreadKind;

use crate::{Error, Result};

pub use messages::{InsertOutcome, MessageCursor};
pub use schema::SCHEMA_VERSION;
pub use search::fold_vietnamese;
pub use threads::ThreadMeta;

/// Thời gian chờ khi CSDL đang bị khoá bởi kết nối khác.
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// Cache cục bộ của Nhắn. Xem tài liệu module.
pub struct Store {
    conn: Connection,
}

impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Store")
            .field("path", &self.conn.path())
            .finish_non_exhaustive()
    }
}

impl Store {
    /// Mở (hoặc tạo) CSDL tại `path`: bật WAL, khoá ngoại, busy timeout rồi chạy migrations.
    pub fn open(path: &Path) -> Result<Store> {
        let conn = Connection::open(path)?;
        // journal_mode trả về một dòng nên phải dùng biến thể `_and_check`.
        let mode: String =
            conn.pragma_update_and_check(None, "journal_mode", "WAL", |r| r.get(0))?;
        if !mode.eq_ignore_ascii_case("wal") {
            tracing::warn!(mode, "SQLite không bật được WAL");
        }
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        Self::init(conn)
    }

    /// CSDL trong bộ nhớ (cho test và bản chạy thử).
    pub fn open_in_memory() -> Result<Store> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Store> {
        conn.busy_timeout(BUSY_TIMEOUT)?;
        conn.pragma_update(None, "foreign_keys", true)?;
        let mut store = Store { conn };
        schema::migrate(&mut store.conn)?;
        Ok(store)
    }

    /// Phiên bản schema hiện tại của file CSDL (`PRAGMA user_version`).
    pub fn schema_version(&self) -> Result<u32> {
        schema::user_version(&self.conn)
    }

    // ---------------------------------------------------------------- key-value

    /// Đọc giá trị cài đặt / trạng thái đồng bộ.
    pub fn kv_get(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .prepare_cached("SELECT value FROM kv WHERE key = ?1")?
            .query_row([key], |r| r.get(0))
            .optional()?)
    }

    /// Ghi (đè) giá trị.
    pub fn kv_set(&self, key: &str, value: &str) -> Result<()> {
        self.conn
            .prepare_cached(
                "INSERT INTO kv (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            )?
            .execute(params![key, value])?;
        Ok(())
    }

    /// Xoá khoá; trả về `true` nếu khoá tồn tại.
    pub fn kv_delete(&self, key: &str) -> Result<bool> {
        let n = self
            .conn
            .prepare_cached("DELETE FROM kv WHERE key = ?1")?
            .execute([key])?;
        Ok(n > 0)
    }

    /// Xoá sạch dữ liệu (khi đăng xuất có chọn xoá dữ liệu); giữ nguyên lược đồ.
    pub fn wipe(&self) -> Result<()> {
        self.conn.execute_batch(
            "BEGIN;
             DELETE FROM messages_fts;
             DELETE FROM messages;
             DELETE FROM threads;
             DELETE FROM chat_groups;
             DELETE FROM users;
             DELETE FROM kv;
             COMMIT;
             VACUUM;",
        )?;
        Ok(())
    }
}

// -------------------------------------------------------------------- tiện ích chung

/// Thời điểm → mili-giây UTC (bỏ phần dưới mili-giây).
pub(crate) fn ts_to_ms(ts: Timestamp) -> i64 {
    (ts.unix_timestamp_nanos() / 1_000_000) as i64
}

/// Mili-giây UTC → thời điểm (offset UTC).
pub(crate) fn ms_to_ts(ms: i64) -> Result<Timestamp> {
    Timestamp::from_unix_timestamp_nanos(i128::from(ms) * 1_000_000)
        .map_err(|e| Error::Data(format!("thời điểm {ms} ms không hợp lệ: {e}")))
}

pub(crate) fn to_json<T: Serialize + ?Sized>(v: &T) -> Result<String> {
    serde_json::to_string(v).map_err(|e| Error::Data(format!("ghi JSON: {e}")))
}

pub(crate) fn from_json<T: DeserializeOwned>(s: &str, what: &str) -> Result<T> {
    serde_json::from_str(s).map_err(|e| Error::Data(format!("đọc JSON {what}: {e}")))
}

pub(crate) fn kind_to_str(kind: ThreadKind) -> &'static str {
    match kind {
        ThreadKind::User => "user",
        ThreadKind::Group => "group",
    }
}

pub(crate) fn kind_from_str(s: &str) -> Result<ThreadKind> {
    match s {
        "user" => Ok(ThreadKind::User),
        "group" => Ok(ThreadKind::Group),
        other => Err(Error::Data(format!("loại hội thoại lạ: {other:?}"))),
    }
}
