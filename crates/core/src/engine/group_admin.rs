//! Phase 6.5 (5): quản trị nhóm — phó nhóm, chuyển trưởng nhóm, cài đặt quyền, ảnh nhóm,
//! duyệt thành viên, link mời, giải tán. Quyền được kiểm tra trên máy trước khi gọi Zalo
//! (trưởng nhóm = `creator_id`, phó nhóm = `admin_ids`).

use shared::model::{Group, GroupRole, GroupSettings, OutgoingFile, User};
use zproto::types::group::review_status;

use super::profile::check_avatar;
use super::{Core, GROUP_ACTION_LIMIT_KEY};
use crate::bus::AppEvent;
use crate::mapping;
use crate::{Error, Result};

impl Core {
    /// Nhóm đã biết + vai trò của mình trong nhóm.
    pub(super) fn my_group_role(&self, group_id: &str) -> Result<(Group, GroupRole)> {
        let uid = self.own_id().ok_or(Error::NotLoggedIn)?;
        let g = self
            .with_store(|s| s.group(group_id))?
            .ok_or_else(|| Error::Data("không tìm thấy nhóm này trên máy".into()))?;
        let role = g.role_of(&uid);
        Ok((g, role))
    }

    /// Lỗi nếu mình không phải trưởng hoặc phó nhóm. `action`: "đổi cài đặt nhóm"...
    pub(super) fn require_admin(&self, group_id: &str, action: &str) -> Result<Group> {
        match self.my_group_role(group_id)? {
            (g, GroupRole::Owner | GroupRole::Deputy) => Ok(g),
            _ => Err(Error::Data(format!(
                "chỉ trưởng hoặc phó nhóm mới được {action}"
            ))),
        }
    }

    /// Lỗi nếu mình không phải trưởng nhóm.
    pub(super) fn require_owner(&self, group_id: &str, action: &str) -> Result<Group> {
        match self.my_group_role(group_id)? {
            (g, GroupRole::Owner) => Ok(g),
            _ => Err(Error::Data(format!("chỉ trưởng nhóm mới được {action}"))),
        }
    }

    /// Sau thay đổi quản trị: tải lại nhóm (hoặc sửa tạm bằng `patch`) và báo giao diện.
    async fn after_admin_change(
        &self,
        group_id: &str,
        patch: impl FnOnce(&mut Group),
    ) -> Result<()> {
        let zalo = self.zalo()?;
        self.after_group_change(&zalo, group_id, patch).await?;
        self.emit(AppEvent::GroupChanged {
            group_id: group_id.to_owned(),
        });
        Ok(())
    }

    /// Thêm (`deputy = true`) / bỏ phó nhóm. Chỉ trưởng nhóm.
    pub async fn set_group_deputy(
        &self,
        group_id: &str,
        user_id: &str,
        deputy: bool,
    ) -> Result<()> {
        let g = self.require_owner(group_id, "chỉ định phó nhóm")?;
        if g.creator_id.as_deref() == Some(user_id) {
            return Err(Error::Data("trưởng nhóm không thể là phó nhóm".into()));
        }
        if !g.member_ids.is_empty() && !g.member_ids.iter().any(|m| m == user_id) {
            return Err(Error::Data("người này không còn trong nhóm".into()));
        }
        if g.admin_ids.iter().any(|a| a == user_id) == deputy {
            return Ok(()); // đã đúng trạng thái
        }
        let zalo = self.zalo()?;
        self.inner.limiter.acquire(GROUP_ACTION_LIMIT_KEY).await;
        if deputy {
            zalo.add_group_deputy(group_id, &[user_id]).await?;
        } else {
            zalo.remove_group_deputy(group_id, &[user_id]).await?;
        }
        self.after_admin_change(group_id, |g| {
            g.admin_ids.retain(|a| a != user_id);
            if deputy {
                g.admin_ids.push(user_id.to_owned());
            }
        })
        .await
    }

    /// Chuyển quyền trưởng nhóm cho `user_id` (mình thành thành viên thường).
    pub async fn transfer_group_owner(&self, group_id: &str, user_id: &str) -> Result<()> {
        let g = self.require_owner(group_id, "chuyển quyền trưởng nhóm")?;
        if g.creator_id.as_deref() == Some(user_id) {
            return Err(Error::Data("người này đã là trưởng nhóm".into()));
        }
        if user_id.trim().is_empty()
            || (!g.member_ids.is_empty() && !g.member_ids.iter().any(|m| m == user_id))
        {
            return Err(Error::Data("người này không còn trong nhóm".into()));
        }
        let zalo = self.zalo()?;
        self.inner.limiter.acquire(GROUP_ACTION_LIMIT_KEY).await;
        zalo.change_group_owner(group_id, user_id).await?;
        self.after_admin_change(group_id, |g| {
            g.creator_id = Some(user_id.to_owned());
            g.admin_ids.retain(|a| a != user_id);
        })
        .await
    }

    /// Cập nhật cài đặt quyền của nhóm. Trưởng hoặc phó nhóm.
    pub async fn update_group_settings(
        &self,
        group_id: &str,
        settings: GroupSettings,
    ) -> Result<()> {
        self.require_admin(group_id, "đổi cài đặt nhóm")?;
        let zalo = self.zalo()?;
        self.inner.limiter.acquire(GROUP_ACTION_LIMIT_KEY).await;
        zalo.update_group_settings(group_id, &mapping::group_settings_update(&settings))
            .await?;
        self.after_group_change(&zalo, group_id, |_| {}).await?;
        // `getGroupInfo` ngay sau đó có thể chưa kịp có cài đặt mới → ghi bản mình vừa đặt.
        self.with_store(|s| {
            if let Some(mut g) = s.group(group_id)? {
                g.settings = Some(settings);
                s.upsert_groups(std::slice::from_ref(&g))?;
            }
            Ok(())
        })?;
        self.emit(AppEvent::GroupChanged {
            group_id: group_id.to_owned(),
        });
        Ok(())
    }

    /// Đổi ảnh nhóm (JPEG/PNG). Nhóm khoá đổi tên & ảnh → chỉ trưởng/phó.
    pub async fn change_group_avatar(&self, group_id: &str, image: OutgoingFile) -> Result<()> {
        let (g, role) = self.my_group_role(group_id)?;
        if role == GroupRole::Member && g.settings.is_some_and(|s| s.lock_rename) {
            return Err(Error::Data(
                "nhóm chỉ cho trưởng hoặc phó nhóm đổi ảnh nhóm".into(),
            ));
        }
        let (w, h) = check_avatar(&image)?;
        let zalo = self.zalo()?;
        self.inner.limiter.acquire(GROUP_ACTION_LIMIT_KEY).await;
        zalo.change_group_avatar(group_id, &image.bytes, w, h)
            .await?;
        self.after_admin_change(group_id, |_| {}).await
    }

    /// Người đang chờ duyệt vào nhóm. Trưởng hoặc phó nhóm.
    pub async fn pending_members(&self, group_id: &str) -> Result<Vec<User>> {
        self.require_admin(group_id, "xem danh sách chờ duyệt")?;
        let zalo = self.zalo()?;
        let res = zalo.get_pending_group_members(group_id).await?;
        let users: Vec<User> = res
            .users
            .iter()
            .filter(|u| !u.uid.is_empty())
            .map(|u| User {
                id: u.uid.clone(),
                display_name: u
                    .dpn
                    .clone()
                    .map(|n| n.trim().to_owned())
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| u.uid.clone()),
                avatar_url: u.avatar.clone().filter(|a| !a.trim().is_empty()),
                phone: None,
                is_friend: false,
            })
            .collect();
        // Lưu hồ sơ để giao diện tra tên/ảnh; giữ quan hệ đã biết.
        self.with_store(|s| s.upsert_users_keep_relation(&users))?;
        let ids: Vec<&str> = users.iter().map(|u| u.id.as_str()).collect();
        self.with_store(|s| s.users_by_ids(ids))
    }

    /// Duyệt (`approve = true`) hoặc từ chối người chờ vào nhóm. Trưởng hoặc phó nhóm.
    pub async fn review_pending_members(
        &self,
        group_id: &str,
        user_ids: &[String],
        approve: bool,
    ) -> Result<()> {
        self.require_admin(group_id, "duyệt thành viên")?;
        let ids = super::clean_ids(user_ids, None);
        if ids.is_empty() {
            return Err(Error::Data("hãy chọn ít nhất một người".into()));
        }
        let zalo = self.zalo()?;
        self.inner.limiter.acquire(GROUP_ACTION_LIMIT_KEY).await;
        let res = zalo
            .review_pending_member_request(group_id, &ids, approve)
            .await?;
        // Đã xử lý ở nơi khác (không còn chờ / đã vào nhóm) coi như xong.
        let denied = res
            .values()
            .filter(|c| **c == review_status::INSUFFICIENT_PERMISSION)
            .count();
        let failed = res
            .values()
            .filter(|c| {
                !matches!(
                    **c,
                    review_status::SUCCESS
                        | review_status::NOT_IN_PENDING_LIST
                        | review_status::ALREADY_IN_GROUP
                        | review_status::INSUFFICIENT_PERMISSION
                )
            })
            .count();
        self.after_admin_change(group_id, |_| {}).await?;
        if denied > 0 {
            return Err(Error::Data(
                "không đủ quyền duyệt thành viên (cần trưởng hoặc phó nhóm)".into(),
            ));
        }
        if failed > 0 {
            return Err(Error::Data(format!("{failed} yêu cầu chưa xử lý được")));
        }
        Ok(())
    }

    /// Link mời vào nhóm (`None` = đang tắt).
    pub async fn group_link(&self, group_id: &str) -> Result<Option<String>> {
        self.my_group_role(group_id)?;
        let zalo = self.zalo()?;
        let d = zalo.get_group_link_detail(group_id).await?;
        Ok(d.active_link().map(str::to_owned))
    }

    /// Bật (tạo link mới) / tắt link mời. Trưởng hoặc phó nhóm. Trả link khi bật.
    pub async fn set_group_link(&self, group_id: &str, enabled: bool) -> Result<Option<String>> {
        self.require_admin(group_id, "đổi link mời")?;
        let zalo = self.zalo()?;
        self.inner.limiter.acquire(GROUP_ACTION_LIMIT_KEY).await;
        let link = if enabled {
            let d = zalo.enable_group_link(group_id).await?;
            match d.active_link() {
                Some(l) => Some(l.to_owned()),
                // Response thiếu link → hỏi lại chi tiết.
                None => zalo
                    .get_group_link_detail(group_id)
                    .await?
                    .active_link()
                    .map(str::to_owned),
            }
        } else {
            zalo.disable_group_link(group_id).await?;
            None
        };
        self.emit(AppEvent::GroupChanged {
            group_id: group_id.to_owned(),
        });
        Ok(link)
    }

    /// Giải tán nhóm (chỉ trưởng nhóm); hội thoại biến khỏi máy như khi rời nhóm.
    pub async fn disperse_group(&self, group_id: &str) -> Result<()> {
        self.require_owner(group_id, "giải tán nhóm")?;
        let zalo = self.zalo()?;
        self.inner.limiter.acquire(GROUP_ACTION_LIMIT_KEY).await;
        zalo.disperse_group(group_id).await?;
        self.forget_group(group_id)
    }
}
