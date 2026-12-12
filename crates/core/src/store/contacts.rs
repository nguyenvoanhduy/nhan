//! Người dùng và nhóm.

use rusqlite::{OptionalExtension, Row, params};
use shared::model::{Group, User};

use super::{Store, fold_vietnamese, from_json, to_json};
use crate::Result;

const USER_COLS: &str = "id, display_name, avatar_url, phone, is_friend";
const GROUP_COLS: &str = "id, name, avatar_url, creator_id, admin_ids, member_ids, member_count";

fn user_from_row(r: &Row<'_>) -> rusqlite::Result<User> {
    Ok(User {
        id: r.get(0)?,
        display_name: r.get(1)?,
        avatar_url: r.get(2)?,
        phone: r.get(3)?,
        is_friend: r.get(4)?,
    })
}

/// Dòng thô của `chat_groups`; JSON được giải mã bên ngoài closure để lỗi ra `Error::Data`.
struct GroupRow {
    id: String,
    name: String,
    avatar_url: Option<String>,
    creator_id: Option<String>,
    admin_ids: String,
    member_ids: String,
    member_count: u32,
}

impl GroupRow {
    fn from_row(r: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(GroupRow {
            id: r.get(0)?,
            name: r.get(1)?,
            avatar_url: r.get(2)?,
            creator_id: r.get(3)?,
            admin_ids: r.get(4)?,
            member_ids: r.get(5)?,
            member_count: r.get(6)?,
        })
    }

    fn into_group(self) -> Result<Group> {
        Ok(Group {
            admin_ids: from_json(&self.admin_ids, "admin_ids")?,
            member_ids: from_json(&self.member_ids, "member_ids")?,
            id: self.id,
            name: self.name,
            avatar_url: self.avatar_url,
            creator_id: self.creator_id,
            member_count: self.member_count,
        })
    }
}

impl Store {
    /// Thêm hoặc ghi đè toàn bộ thông tin người dùng (một transaction).
    /// Lưu ý: `is_friend` cũng bị ghi đè — tầng mapping phải điền đúng.
    pub fn upsert_users(&self, users: &[User]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        {
            let mut stmt = tx.prepare_cached(
                "INSERT INTO users (id, display_name, name_fold, avatar_url, phone, is_friend)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(id) DO UPDATE SET
                     display_name = excluded.display_name,
                     name_fold    = excluded.name_fold,
                     avatar_url   = excluded.avatar_url,
                     phone        = excluded.phone,
                     is_friend    = excluded.is_friend",
            )?;
            for u in users {
                stmt.execute(params![
                    u.id,
                    u.display_name,
                    fold_vietnamese(&u.display_name),
                    u.avatar_url,
                    u.phone,
                    u.is_friend,
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn user(&self, id: &str) -> Result<Option<User>> {
        Ok(self
            .conn
            .prepare_cached(&format!("SELECT {USER_COLS} FROM users WHERE id = ?1"))?
            .query_row([id], user_from_row)
            .optional()?)
    }

    /// Người dùng theo danh sách id, giữ thứ tự đầu vào, bỏ qua id chưa có trong cache.
    pub fn users_by_ids<I, S>(&self, ids: I) -> Result<Vec<User>>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut stmt = self
            .conn
            .prepare_cached(&format!("SELECT {USER_COLS} FROM users WHERE id = ?1"))?;
        let mut out = Vec::new();
        for id in ids {
            if let Some(u) = stmt.query_row([id.as_ref()], user_from_row).optional()? {
                out.push(u);
            }
        }
        Ok(out)
    }

    /// Bạn bè, sắp theo tên đã bỏ dấu (A-Z kiểu "đủ dùng" cho tiếng Việt: Đ xếp cùng D).
    pub fn friends(&self) -> Result<Vec<User>> {
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT {USER_COLS} FROM users WHERE is_friend = 1
             ORDER BY name_fold, display_name, id"
        ))?;
        let rows = stmt.query_map([], user_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Thêm hoặc ghi đè toàn bộ thông tin nhóm (một transaction).
    pub fn upsert_groups(&self, groups: &[Group]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        {
            let mut stmt = tx.prepare_cached(
                "INSERT INTO chat_groups
                     (id, name, name_fold, avatar_url, creator_id, admin_ids, member_ids, member_count)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(id) DO UPDATE SET
                     name         = excluded.name,
                     name_fold    = excluded.name_fold,
                     avatar_url   = excluded.avatar_url,
                     creator_id   = excluded.creator_id,
                     admin_ids    = excluded.admin_ids,
                     member_ids   = excluded.member_ids,
                     member_count = excluded.member_count",
            )?;
            for g in groups {
                stmt.execute(params![
                    g.id,
                    g.name,
                    fold_vietnamese(&g.name),
                    g.avatar_url,
                    g.creator_id,
                    to_json(&g.admin_ids)?,
                    to_json(&g.member_ids)?,
                    g.member_count,
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn group(&self, id: &str) -> Result<Option<Group>> {
        let row = self
            .conn
            .prepare_cached(&format!(
                "SELECT {GROUP_COLS} FROM chat_groups WHERE id = ?1"
            ))?
            .query_row([id], GroupRow::from_row)
            .optional()?;
        row.map(GroupRow::into_group).transpose()
    }

    /// Mọi nhóm đã biết, sắp theo tên đã bỏ dấu.
    pub fn groups(&self) -> Result<Vec<Group>> {
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT {GROUP_COLS} FROM chat_groups ORDER BY name_fold, name, id"
        ))?;
        let rows = stmt
            .query_map([], GroupRow::from_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter().map(GroupRow::into_group).collect()
    }
}
