//! Cache cục bộ: SQLite (`rusqlite` bundled) + FTS5.
//!
//! `Store` là API **đồng bộ** bọc một `rusqlite::Connection` (Send, không Sync): tầng trên
//! (sync / EventBus) tự quyết định bọc trong `Mutex` hoặc chạy trên một luồng riêng.
//!
//! Bố cục:
//! - `schema`: migrations nhúng trong code, áp dụng theo `PRAGMA user_version`.
//! - `contacts`: người dùng (`users`), nhóm (`chat_groups`), lời mời kết bạn (`friend_requests`).
//! - `extras` (Phase 6.5): tên gợi nhớ (`aliases`), cài đặt nhóm (`group_settings`), thẻ phân
//!   loại (kv [`LABELS_KEY`]), tra nhóm của bình chọn.
//! - `threads`: siêu dữ liệu hội thoại (`threads`) và `list_conversations`.
//! - `flags` (Phase 6.7): cờ hội thoại (`thread_flags`: lưu trữ, ẩn, đánh dấu chưa đọc, tin tự
//!   xoá, tắt thông báo có hạn, "đã xoá hội thoại"), tin nhắn nhanh (kv [`QUICK_MESSAGES_KEY`]).
//! - `messages`: tin nhắn (chèn idempotent, tin chờ gửi → xác nhận, thu hồi, xoá, reaction, phân trang).
//! - `search`: FTS5 trên chữ đã bỏ dấu tiếng Việt (`fold_vietnamese`).
//!
//! Quy ước lưu trữ: thời điểm là số nguyên mili-giây UTC; `Content`, `QuotePreview`, `Mention`,
//! `Reaction` và danh sách id là cột JSON (serde) vì không cần truy vấn theo chúng.

mod contacts;
mod extras;
mod flags;
mod messages;
mod schema;
mod search;
mod threads;

use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde::de::DeserializeOwned;
use shared::Timestamp;
use shared::model::{Settings, ThreadKind};

use crate::{Error, Result};

pub use extras::{LABELS_KEY, StoredLabels};
pub use flags::QUICK_MESSAGES_KEY;
pub use messages::{InsertOutcome, MessageCursor};
pub use schema::SCHEMA_VERSION;
pub use search::fold_vietnamese;
pub use threads::ThreadMeta;

/// Khoá `kv` lưu [`Settings`] (JSON). Không bị xoá bởi [`Store::wipe`].
pub const SETTINGS_KEY: &str = "settings";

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

    /// Xoá sạch dữ liệu (khi đăng xuất có chọn xoá dữ liệu); giữ nguyên lược đồ và cài đặt
    /// ứng dụng ([`SETTINGS_KEY`] — không phải dữ liệu tài khoản).
    pub fn wipe(&self) -> Result<()> {
        self.conn.execute_batch(&format!(
            "BEGIN;
             DELETE FROM messages_fts;
             DELETE FROM messages;
             DELETE FROM threads;
             DELETE FROM chat_groups;
             DELETE FROM users;
             DELETE FROM friend_requests;
             DELETE FROM aliases;
             DELETE FROM group_settings;
             DELETE FROM message_props;
             DELETE FROM thread_flags;
             DELETE FROM kv WHERE key <> '{SETTINGS_KEY}';
             COMMIT;
             VACUUM;"
        ))?;
        Ok(())
    }

    /// File CSDL (`None` nếu CSDL trong bộ nhớ).
    pub fn db_file(&self) -> Option<PathBuf> {
        self.conn
            .path()
            .filter(|p| !p.is_empty())
            .map(PathBuf::from)
    }

    /// Dung lượng file CSDL kèm `-wal`/`-shm` (byte); 0 nếu CSDL trong bộ nhớ.
    pub fn db_size(&self) -> u64 {
        let Some(db) = self.db_file() else { return 0 };
        ["", "-wal", "-shm"]
            .iter()
            .map(|suffix| {
                let mut p = db.clone().into_os_string();
                p.push(suffix);
                std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0)
            })
            .sum()
    }

    // ---------------------------------------------------------------- cài đặt

    /// Cài đặt ứng dụng (mặc định nếu chưa lưu hoặc JSON hỏng).
    pub fn settings(&self) -> Result<Settings> {
        Ok(match self.kv_get(SETTINGS_KEY)? {
            Some(json) => serde_json::from_str(&json).unwrap_or_else(|e| {
                tracing::warn!("cài đặt lưu bị hỏng, dùng mặc định: {e}");
                Settings::default()
            }),
            None => Settings::default(),
        })
    }

    pub fn save_settings(&self, settings: &Settings) -> Result<()> {
        self.kv_set(SETTINGS_KEY, &to_json(settings)?)
    }
}

// -------------------------------------------------------------------- tiện ích chung

/// Thời điểm → mili-giây UTC (bỏ phần dưới mili-giây).
pub(crate) fn ts_to_ms(ts: Timestamp) -> i64 {
    (ts.unix_timestamp_nanos() / 1_000_000) as i64
}

/// Bây giờ (mili-giây UTC).
pub(crate) fn now_ms() -> i64 {
    ts_to_ms(time::OffsetDateTime::now_utc())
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
