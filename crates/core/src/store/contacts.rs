//! Người dùng, nhóm và lời mời kết bạn đã nhận.
//!
//! Tên hiển thị đọc ra = tên gợi nhớ (`aliases`, nếu có) thay cho tên Zalo; tên Zalo gốc vẫn
//! nằm ở `users.display_name` ([`Store::user_zalo_name`]).

use rusqlite::{Connection, OptionalExtension, Row, params};
use shared::Timestamp;
use shared::model::{FriendRequest, Group, User};

use super::{Store, fold_vietnamese, from_json, ms_to_ts, to_json, ts_to_ms};
use crate::Result;

/// `SELECT` người dùng (alias `u`) kèm tên gợi nhớ (alias `a`) — dùng với [`user_from_row`].
const USER_SELECT: &str = "SELECT u.id, COALESCE(NULLIF(a.alias, ''), u.display_name),
            u.avatar_url, u.phone, u.is_friend
     FROM users u LEFT JOIN aliases a ON a.user_id = u.id";
/// `SELECT` nhóm (alias `g`) kèm cài đặt (alias `s`) — dùng với [`GroupRow::from_row`].
const GROUP_SELECT: &str = "SELECT g.id, g.name, g.avatar_url, g.creator_id, g.admin_ids,
            g.member_ids, g.member_count, s.settings
     FROM chat_groups g LEFT JOIN group_settings s ON s.group_id = g.id";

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
    settings: Option<String>,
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
            settings: r.get(7)?,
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
            // JSON hỏng (phiên bản cũ / lỗi ghi) → coi như chưa biết.
            settings: self
                .settings
                .as_deref()
                .and_then(|j| serde_json::from_str(j).ok()),
        })
    }
}

/// Ghi người dùng (không mở transaction — người gọi tự lo).
fn write_users(conn: &Connection, users: &[User]) -> Result<()> {
    let mut stmt = conn.prepare_cached(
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
    Ok(())
}

impl Store {
    /// Thêm hoặc ghi đè toàn bộ thông tin người dùng (một transaction).
    /// Lưu ý: `is_friend` cũng bị ghi đè — tầng mapping phải điền đúng.
    pub fn upsert_users(&self, users: &[User]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        write_users(&tx, users)?;
        tx.commit()?;
        Ok(())
    }

    pub fn user(&self, id: &str) -> Result<Option<User>> {
        Ok(self
            .conn
            .prepare_cached(&format!("{USER_SELECT} WHERE u.id = ?1"))?
            .query_row([id], user_from_row)
            .optional()?)
    }

    /// Tên Zalo gốc (bỏ qua tên gợi nhớ).
    pub fn user_zalo_name(&self, id: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .prepare_cached("SELECT display_name FROM users WHERE id = ?1")?
            .query_row([id], |r| r.get(0))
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
            .prepare_cached(&format!("{USER_SELECT} WHERE u.id = ?1"))?;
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
            "{USER_SELECT} WHERE u.is_friend = 1
             ORDER BY COALESCE(a.alias_fold, u.name_fold), 2, u.id"
        ))?;
        let rows = stmt.query_map([], user_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Thêm hoặc ghi đè toàn bộ thông tin nhóm (một transaction). `settings = None` giữ cài đặt
    /// đã lưu (nếu có).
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
            let mut set = tx.prepare_cached(
                "INSERT INTO group_settings (group_id, settings) VALUES (?1, ?2)
                 ON CONFLICT(group_id) DO UPDATE SET settings = excluded.settings",
            )?;
            for g in groups {
                if let Some(st) = &g.settings {
                    set.execute(params![g.id, to_json(st)?])?;
                }
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn group(&self, id: &str) -> Result<Option<Group>> {
        let row = self
            .conn
            .prepare_cached(&format!("{GROUP_SELECT} WHERE g.id = ?1"))?
            .query_row([id], GroupRow::from_row)
            .optional()?;
        row.map(GroupRow::into_group).transpose()
    }

    /// Mọi nhóm đã biết, sắp theo tên đã bỏ dấu.
    pub fn groups(&self) -> Result<Vec<Group>> {
        let mut stmt = self.conn.prepare_cached(&format!(
            "{GROUP_SELECT} ORDER BY g.name_fold, g.name, g.id"
        ))?;
        let rows = stmt
            .query_map([], GroupRow::from_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter().map(GroupRow::into_group).collect()
    }

    /// Thêm / cập nhật hồ sơ nhưng **giữ quan hệ đã biết**: `is_friend` lấy từ dòng cũ (nếu có)
    /// và `phone` cũ được giữ khi hồ sơ mới không có. Dùng cho hồ sơ không mang thông tin quan
    /// hệ (tìm theo SĐT, người gửi lời mời...).
    pub fn upsert_users_keep_relation(&self, users: &[User]) -> Result<()> {
        let mut merged = Vec::with_capacity(users.len());
        for u in users {
            let mut u = u.clone();
            if let Some(old) = self.user(&u.id)? {
                u.is_friend = old.is_friend;
                if u.phone.is_none() {
                    u.phone = old.phone;
                }
            }
            merged.push(u);
        }
        self.upsert_users(&merged)
    }

    /// Đặt cờ bạn bè của một người. `false` nếu chưa có người này trong cache.
    pub fn set_friend(&self, user_id: &str, is_friend: bool) -> Result<bool> {
        let n = self
            .conn
            .prepare_cached("UPDATE users SET is_friend = ?2 WHERE id = ?1")?
            .execute(params![user_id, is_friend])?;
        Ok(n > 0)
    }

    /// Thay toàn bộ danh sách bạn bè: người trong `friends` được ghi (là bạn), người khác đang
    /// là bạn trong cache thì bỏ cờ bạn (đã huỷ kết bạn lúc app tắt). Một transaction.
    pub fn replace_friends(&self, friends: &[User]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("UPDATE users SET is_friend = 0 WHERE is_friend = 1", [])?;
        write_users(&tx, friends)?;
        tx.commit()?;
        Ok(())
    }

    // ---------------------------------------------------------------- lời mời kết bạn

    /// Lưu (hoặc ghi đè) lời mời kết bạn đã nhận từ `user_id`.
    pub fn upsert_friend_request(
        &self,
        user_id: &str,
        message: &str,
        received_at: Timestamp,
    ) -> Result<()> {
        self.conn
            .prepare_cached(
                "INSERT INTO friend_requests (user_id, message, received_at_ms)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(user_id) DO UPDATE SET
                     message        = excluded.message,
                     received_at_ms = excluded.received_at_ms",
            )?
            .execute(params![user_id, message, ts_to_ms(received_at)])?;
        Ok(())
    }

    /// Bỏ lời mời của `user_id` (đã đồng ý / từ chối / người kia rút lại). `true` nếu có.
    pub fn remove_friend_request(&self, user_id: &str) -> Result<bool> {
        let n = self
            .conn
            .prepare_cached("DELETE FROM friend_requests WHERE user_id = ?1")?
            .execute([user_id])?;
        Ok(n > 0)
    }

    /// Thay toàn bộ lời mời bằng danh sách từ máy chủ `(user_id, lời nhắn, thời điểm)`.
    pub fn replace_friend_requests(&self, requests: &[(String, String, Timestamp)]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM friend_requests", [])?;
        for (id, msg, at) in requests {
            self.upsert_friend_request(id, msg, *at)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Có lời mời đang chờ từ `user_id` không.
    pub fn has_friend_request(&self, user_id: &str) -> Result<bool> {
        Ok(self
            .conn
            .prepare_cached("SELECT 1 FROM friend_requests WHERE user_id = ?1")?
            .query_row([user_id], |_| Ok(()))
            .optional()?
            .is_some())
    }

    /// Lời mời đã nhận, mới nhất trước. Người mời chưa có hồ sơ trong cache → tên là id.
    pub fn friend_requests(&self) -> Result<Vec<FriendRequest>> {
        type Raw = (String, String, i64, Option<User>);
        let mut stmt = self.conn.prepare_cached(
            "SELECT r.user_id, r.message, r.received_at_ms, u.id IS NOT NULL,
                    u.id, COALESCE(NULLIF(a.alias, ''), u.display_name), u.avatar_url, u.phone,
                    u.is_friend
             FROM friend_requests r
             LEFT JOIN users u   ON u.id = r.user_id
             LEFT JOIN aliases a ON a.user_id = r.user_id
             ORDER BY r.received_at_ms DESC, r.user_id",
        )?;
        let rows = stmt
            .query_map([], |r| {
                let known: bool = r.get(3)?;
                let user = if known {
                    Some(User {
                        id: r.get(4)?,
                        display_name: r.get(5)?,
                        avatar_url: r.get(6)?,
                        phone: r.get(7)?,
                        is_friend: r.get(8)?,
                    })
                } else {
                    None
                };
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, user))
            })?
            .collect::<rusqlite::Result<Vec<Raw>>>()?;
        rows.into_iter()
            .map(|(id, message, ms, user)| {
                Ok(FriendRequest {
                    user: user.unwrap_or_else(|| User {
                        display_name: id.clone(),
                        id,
                        avatar_url: None,
                        phone: None,
                        is_friend: false,
                    }),
                    message,
                    received_at: ms_to_ts(ms)?,
                })
            })
            .collect()
    }
}
