//! Phase 6.5: tên gợi nhớ, thẻ phân loại hội thoại, tra nhóm của bình chọn.

use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use shared::model::{Label, ThreadId};

use super::{Store, fold_vietnamese, to_json};
use crate::Result;

/// Khoá `kv` lưu [`StoredLabels`] (JSON). Bị xoá bởi [`Store::wipe`].
pub const LABELS_KEY: &str = "labels";

/// Thẻ phân loại đã đồng bộ (`getLabels`) kèm phiên bản của Zalo.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StoredLabels {
    pub version: i64,
    pub labels: Vec<Label>,
}

impl Store {
    // ---------------------------------------------------------------- tên gợi nhớ

    /// Tên gợi nhớ mình đặt cho `user_id`.
    pub fn alias(&self, user_id: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .prepare_cached("SELECT alias FROM aliases WHERE user_id = ?1")?
            .query_row([user_id], |r| r.get::<_, String>(0))
            .optional()?
            .filter(|a| !a.trim().is_empty()))
    }

    /// Đặt (`Some`, khác rỗng) hoặc xoá (`None` / rỗng) tên gợi nhớ.
    pub fn set_alias(&self, user_id: &str, alias: Option<&str>) -> Result<()> {
        match alias.map(str::trim).filter(|a| !a.is_empty()) {
            Some(a) => {
                self.conn
                    .prepare_cached(
                        "INSERT INTO aliases (user_id, alias, alias_fold) VALUES (?1, ?2, ?3)
                         ON CONFLICT(user_id) DO UPDATE SET
                             alias = excluded.alias, alias_fold = excluded.alias_fold",
                    )?
                    .execute(params![user_id, a, fold_vietnamese(a)])?;
            }
            None => {
                self.conn
                    .prepare_cached("DELETE FROM aliases WHERE user_id = ?1")?
                    .execute([user_id])?;
            }
        }
        Ok(())
    }

    /// Thay toàn bộ tên gợi nhớ bằng danh sách `(user_id, alias)` từ máy chủ (bỏ tên rỗng).
    pub fn replace_aliases(&self, items: &[(String, String)]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM aliases", [])?;
        for (id, alias) in items {
            self.set_alias(id, Some(alias))?;
        }
        tx.commit()?;
        Ok(())
    }

    // ---------------------------------------------------------------- thẻ phân loại

    /// Thẻ phân loại đã lưu (rỗng nếu chưa đồng bộ hoặc JSON hỏng).
    pub fn labels(&self) -> Result<StoredLabels> {
        Ok(match self.kv_get(LABELS_KEY)? {
            Some(json) => serde_json::from_str(&json).unwrap_or_else(|e| {
                tracing::warn!("thẻ phân loại lưu bị hỏng, bỏ qua: {e}");
                StoredLabels::default()
            }),
            None => StoredLabels::default(),
        })
    }

    pub fn save_labels(&self, labels: &StoredLabels) -> Result<()> {
        self.kv_set(LABELS_KEY, &to_json(labels)?)
    }

    // ---------------------------------------------------------------- bình chọn

    /// Nhóm chứa tin bình chọn `poll_id` (tra trong tin đã lưu).
    pub fn poll_group(&self, poll_id: u64) -> Result<Option<ThreadId>> {
        let Ok(id) = i64::try_from(poll_id) else {
            return Ok(None);
        };
        Ok(self
            .conn
            .prepare_cached(
                "SELECT thread_id FROM messages
                 WHERE json_extract(content, '$.type') = 'poll'
                   AND json_extract(content, '$.poll_id') = ?1
                 LIMIT 1",
            )?
            .query_row([id], |r| r.get(0))
            .optional()?)
    }
}
