//! Phase 6.5 (4): trang cá nhân, tên gợi nhớ, huỷ kết bạn, chặn, sửa hồ sơ & ảnh đại diện.

use shared::model::{Gender, OutgoingFile, UserProfile};
use zproto::Zalo;
use zproto::api::{ImageFormat, ProfileGender, image_info};

use super::{Core, PROFILE_ACTION_LIMIT_KEY, now};
use crate::bus::AppEvent;
use crate::mapping;
use crate::{Error, Result};

/// Số trang `getAliasList` tối đa mỗi lần đồng bộ (100 tên / trang).
const ALIAS_PAGES: u32 = 20;
const ALIAS_PAGE_SIZE: u32 = 100;
/// Độ dài tối đa tên gợi nhớ / tên hiển thị (ký tự).
const MAX_NAME_CHARS: usize = 50;
/// Độ dài tối đa lời giới thiệu (ký tự).
const MAX_BIO_CHARS: usize = 300;
/// Dung lượng tối đa ảnh đại diện.
const MAX_AVATAR_BYTES: usize = 10 * 1024 * 1024;

/// `"YYYY-MM-DD"` → ngày hợp lệ, không ở tương lai, năm ≥ 1900.
fn parse_dob(s: &str) -> Result<time::Date> {
    let bad = || Error::Data("ngày sinh không hợp lệ (dạng YYYY-MM-DD)".into());
    let s = s.trim();
    let parts: Vec<&str> = s.split('-').collect();
    let [y, m, d] = parts[..] else {
        return Err(bad());
    };
    if y.len() != 4 || m.len() != 2 || d.len() != 2 {
        return Err(bad());
    }
    let (y, m, d) = (
        y.parse::<i32>().map_err(|_| bad())?,
        m.parse::<u8>().map_err(|_| bad())?,
        d.parse::<u8>().map_err(|_| bad())?,
    );
    let month = time::Month::try_from(m).map_err(|_| bad())?;
    let date = time::Date::from_calendar_date(y, month, d).map_err(|_| bad())?;
    if y < 1900 || date > now().date() {
        return Err(bad());
    }
    Ok(date)
}

/// Ảnh đại diện: JPEG/PNG đọc được kích thước, không quá lớn.
pub(super) fn check_avatar(image: &OutgoingFile) -> Result<(u32, u32)> {
    if image.bytes.len() > MAX_AVATAR_BYTES {
        return Err(Error::Data("ảnh quá lớn (tối đa 10 MB)".into()));
    }
    match image_info(&image.bytes) {
        Some(i) if matches!(i.format, ImageFormat::Jpeg | ImageFormat::Png) => {
            Ok((i.width, i.height))
        }
        _ => Err(Error::Data("ảnh đại diện phải là JPEG hoặc PNG".into())),
    }
}

impl Core {
    /// Đồng bộ tên gợi nhớ (`getAliasList`, nhiều trang). Lỗi chỉ ghi log, giữ bản cũ.
    pub(super) async fn sync_aliases(&self, zalo: &Zalo) {
        let mut items = Vec::new();
        for page in 1..=ALIAS_PAGES {
            match zalo.get_alias_list(ALIAS_PAGE_SIZE, page).await {
                Ok(list) => {
                    let n = list.items.len();
                    items.extend(
                        list.items
                            .into_iter()
                            .filter(|a| !a.user_id.is_empty() && !a.alias.trim().is_empty())
                            .map(|a| (a.user_id, a.alias)),
                    );
                    if n < ALIAS_PAGE_SIZE as usize {
                        break;
                    }
                }
                Err(e) => {
                    tracing::warn!("không lấy được tên gợi nhớ: {e}");
                    return;
                }
            }
        }
        if let Err(e) = self.with_store(|s| s.replace_aliases(&items)) {
            tracing::warn!("lưu tên gợi nhớ lỗi: {e}");
        }
    }

    /// Trang cá nhân của `user_id` (mình hoặc người khác): `getUserInfo` + `lastOnline` +
    /// nhóm chung (`getRelatedFriendGroup` ∪ nhóm đã biết có người này) + lời mời đã gửi.
    /// `user.display_name` là **tên Zalo** (tên gợi nhớ ở `alias`).
    pub async fn user_profile(&self, user_id: &str) -> Result<UserProfile> {
        let user_id = user_id.trim();
        if user_id.is_empty() {
            return Err(Error::Data("thiếu người cần xem".into()));
        }
        let zalo = self.zalo()?;
        let is_self = zalo.own_id() == user_id;
        let info = zalo.get_user_info(&[user_id]).await?;
        let raw = info.profile(user_id).cloned();
        let known = self.with_store(|s| s.user(user_id))?;
        let mut user = match &raw {
            Some(u) => {
                let mut user = mapping::user_from_zalo_user(
                    u,
                    !is_self
                        && (mapping::is_friend_flag(u)
                            || known.as_ref().is_some_and(|k| k.is_friend)),
                );
                if user.phone.is_none() {
                    user.phone = known.as_ref().and_then(|k| k.phone.clone());
                }
                user
            }
            None => {
                let mut k = known
                    .clone()
                    .ok_or_else(|| Error::Data("không tìm thấy người này".into()))?;
                if let Some(name) = self.with_store(|s| s.user_zalo_name(user_id))? {
                    k.display_name = name;
                }
                k
            }
        };
        if let Some(u) = &raw {
            // Lưu hồ sơ mới; cờ bạn bè theo `isFr` nếu Zalo có gửi.
            let to_save = user.clone();
            self.with_store(|s| {
                s.upsert_users_keep_relation(std::slice::from_ref(&to_save))?;
                if !is_self && let Some(f) = u.is_fr {
                    s.set_friend(user_id, f != 0)?;
                }
                Ok(())
            })?;
            if !is_self && u.is_fr.is_some_and(|f| f != 0) {
                user.is_friend = true;
            }
        }
        let alias = self.with_store(|s| s.alias(user_id))?;

        let (mut last_online, mut request_sent, mut mutual) = (None, false, Vec::new());
        if !is_self {
            match zalo.last_online(user_id).await {
                Ok(l) => last_online = mapping::zalo_time(l.last_online),
                Err(e) => tracing::debug!("lastOnline lỗi: {e}"),
            }
            if !user.is_friend {
                match zalo.get_sent_friend_requests().await {
                    Ok(sent) => {
                        request_sent = sent.contains_key(user_id)
                            || sent.values().any(|r| r.user_id == user_id)
                    }
                    Err(e) => tracing::debug!("getSentFriendRequest lỗi: {e}"),
                }
            }
            match zalo.get_related_friend_group(&[user_id]).await {
                Ok(r) => mutual = r.group_relateds.get(user_id).cloned().unwrap_or_default(),
                Err(e) => tracing::debug!("getRelatedFriendGroup lỗi: {e}"),
            }
            // Bổ sung nhóm đã biết trên máy có người này (API chỉ trả cho bạn bè).
            for g in self.with_store(|s| s.groups())? {
                if g.member_ids.iter().any(|m| m == user_id) && !mutual.contains(&g.id) {
                    mutual.push(g.id);
                }
            }
        }

        let raw_ref = raw.as_ref();
        Ok(UserProfile {
            alias,
            gender: mapping::gender_from_raw(raw_ref.and_then(|u| u.gender)),
            dob: mapping::dob_from_raw(
                raw_ref.and_then(|u| u.sdob.as_deref()),
                raw_ref.and_then(|u| u.dob),
            ),
            bio: raw_ref
                .and_then(|u| u.status.clone())
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty()),
            cover_url: raw_ref
                .and_then(|u| u.cover.clone())
                .filter(|c| !c.trim().is_empty()),
            last_online,
            is_blocked: !is_self && raw_ref.and_then(|u| u.is_blocked).is_some_and(|b| b != 0),
            request_sent,
            mutual_group_ids: mutual,
            user,
        })
    }

    /// Huỷ kết bạn.
    pub async fn remove_friend(&self, user_id: &str) -> Result<()> {
        let zalo = self.zalo()?;
        if user_id.trim().is_empty() || zalo.own_id() == user_id {
            return Err(Error::Data("không huỷ kết bạn được với người này".into()));
        }
        self.inner.limiter.acquire(PROFILE_ACTION_LIMIT_KEY).await;
        zalo.remove_friend(user_id).await?;
        self.with_store(|s| s.set_friend(user_id, false))?;
        self.emit(AppEvent::ContactsChanged);
        self.emit(AppEvent::ConversationsChanged);
        Ok(())
    }

    /// Chặn / bỏ chặn nhắn tin.
    pub async fn set_blocked(&self, user_id: &str, blocked: bool) -> Result<()> {
        let zalo = self.zalo()?;
        if user_id.trim().is_empty() || zalo.own_id() == user_id {
            return Err(Error::Data("không chặn được người này".into()));
        }
        self.inner.limiter.acquire(PROFILE_ACTION_LIMIT_KEY).await;
        if blocked {
            zalo.block_user(user_id).await?;
        } else {
            zalo.unblock_user(user_id).await?;
        }
        self.emit(AppEvent::ContactsChanged);
        Ok(())
    }

    /// Đặt / xoá (`None` hoặc rỗng) tên gợi nhớ. Tên hiển thị khắp app (danh bạ, hội thoại, lời
    /// mời) đổi theo vì Store đọc tên gợi nhớ trước tên Zalo.
    pub async fn set_alias(&self, user_id: &str, alias: Option<&str>) -> Result<()> {
        let zalo = self.zalo()?;
        if user_id.trim().is_empty() || zalo.own_id() == user_id {
            return Err(Error::Data(
                "không đặt tên gợi nhớ cho người này được".into(),
            ));
        }
        let alias = alias.map(str::trim).filter(|a| !a.is_empty());
        if alias.is_some_and(|a| a.chars().count() > MAX_NAME_CHARS) {
            return Err(Error::Data(format!(
                "tên gợi nhớ tối đa {MAX_NAME_CHARS} ký tự"
            )));
        }
        self.inner.limiter.acquire(PROFILE_ACTION_LIMIT_KEY).await;
        match alias {
            Some(a) => zalo.change_friend_alias(a, user_id).await?,
            None => zalo.remove_friend_alias(user_id).await?,
        }
        self.with_store(|s| s.set_alias(user_id, alias))?;
        self.emit(AppEvent::ContactsChanged);
        self.emit(AppEvent::ConversationsChanged);
        Ok(())
    }

    /// Sửa hồ sơ của mình. `dob = None` giữ ngày sinh hiện tại; `Gender::Unknown` giữ giới tính
    /// hiện tại; `bio = Some(..)` đổi lời giới thiệu (rỗng = xoá), `None` giữ nguyên.
    pub async fn update_my_profile(
        &self,
        name: &str,
        dob: Option<&str>,
        gender: Gender,
        bio: Option<&str>,
    ) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            return Err(Error::Data("tên không được để trống".into()));
        }
        if name.chars().count() > MAX_NAME_CHARS {
            return Err(Error::Data(format!("tên tối đa {MAX_NAME_CHARS} ký tự")));
        }
        let bio = bio.map(str::trim);
        if bio.is_some_and(|b| b.chars().count() > MAX_BIO_CHARS) {
            return Err(Error::Data(format!(
                "lời giới thiệu tối đa {MAX_BIO_CHARS} ký tự"
            )));
        }
        let dob = match dob.map(str::trim).filter(|d| !d.is_empty()) {
            Some(d) => Some(parse_dob(d)?),
            None => None,
        };
        let zalo = self.zalo()?;
        let uid = zalo.own_id().to_owned();
        // Giá trị hiện tại cho trường không đổi (updateProfile bắt buộc đủ tên/ngày sinh/giới tính).
        let (cur_dob, cur_gender) = if dob.is_none() || gender == Gender::Unknown {
            let info = zalo.get_user_info(&[&uid]).await?;
            let me = info.profile(&uid);
            (
                mapping::dob_from_raw(me.and_then(|u| u.sdob.as_deref()), me.and_then(|u| u.dob)),
                mapping::gender_from_raw(me.and_then(|u| u.gender)),
            )
        } else {
            (None, Gender::Unknown)
        };
        let dob = match dob {
            Some(d) => mapping_date(d),
            None => cur_dob.ok_or_else(|| Error::Data("hãy nhập ngày sinh".into()))?,
        };
        let gender = match (gender, cur_gender) {
            (Gender::Female, _) | (Gender::Unknown, Gender::Female) => ProfileGender::Female,
            _ => ProfileGender::Male,
        };
        self.inner.limiter.acquire(PROFILE_ACTION_LIMIT_KEY).await;
        zalo.update_profile(name, &dob, gender).await?;
        if let Some(b) = bio {
            self.inner.limiter.acquire(PROFILE_ACTION_LIMIT_KEY).await;
            zalo.update_profile_bio(b).await?;
        }
        self.refresh_own_profile(&zalo).await;
        Ok(())
    }

    /// Đổi ảnh đại diện của mình (JPEG/PNG).
    pub async fn change_my_avatar(&self, image: OutgoingFile) -> Result<()> {
        let (w, h) = check_avatar(&image)?;
        let zalo = self.zalo()?;
        self.inner.limiter.acquire(PROFILE_ACTION_LIMIT_KEY).await;
        zalo.change_account_avatar(&image.bytes, w, h).await?;
        self.refresh_own_profile(&zalo).await;
        Ok(())
    }

    /// Tải lại hồ sơ của mình vào Store (lỗi chỉ ghi log) và báo giao diện.
    async fn refresh_own_profile(&self, zalo: &Zalo) {
        match zalo.fetch_account_info().await {
            Ok(p) => {
                let me = mapping::user_from_profile(&p, false);
                if let Err(e) = self.with_store(|s| s.upsert_users(std::slice::from_ref(&me))) {
                    tracing::warn!("lưu hồ sơ của mình lỗi: {e}");
                }
            }
            Err(e) => tracing::warn!("tải lại hồ sơ của mình lỗi: {e}"),
        }
        self.emit(AppEvent::ContactsChanged);
        self.emit(AppEvent::ConversationsChanged);
    }
}

fn mapping_date(d: time::Date) -> String {
    format!("{:04}-{:02}-{:02}", d.year(), u8::from(d.month()), d.day())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dob_validation() {
        assert_eq!(mapping_date(parse_dob("1990-01-31").unwrap()), "1990-01-31");
        assert_eq!(
            mapping_date(parse_dob(" 2000-02-29 ").unwrap()),
            "2000-02-29"
        );
        for bad in [
            "1990-02-30",
            "1990-13-01",
            "1990-1-1",
            "31/01/1990",
            "1800-01-01",
            "9999-01-01",
            "",
            "abcd-ef-gh",
        ] {
            assert!(parse_dob(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn avatar_check() {
        // PNG 1x1 tối thiểu (header đủ để đọc kích thước).
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x02\x08\x06\0\0\0".to_vec();
        let ok = OutgoingFile {
            name: "a.png".into(),
            bytes: png,
            mime: None,
        };
        assert_eq!(check_avatar(&ok).unwrap(), (1, 2));
        let gif = OutgoingFile {
            name: "a.gif".into(),
            bytes: b"GIF89a\x01\0\x01\0".to_vec(),
            mime: None,
        };
        assert!(check_avatar(&gif).is_err());
        let junk = OutgoingFile {
            name: "a.jpg".into(),
            bytes: b"not an image".to_vec(),
            mime: None,
        };
        assert!(check_avatar(&junk).is_err());
    }
}
