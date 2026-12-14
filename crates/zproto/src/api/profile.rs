//! Trang cá nhân & quan hệ: getAliasList, changeFriendAlias, removeFriendAlias, removeFriend,
//! blockUser, unblockUser, getRelatedFriendGroup, updateProfile, updateProfileBio,
//! changeAccountAvatar (`docs/protocol-notes.md` mục 6.7).

use reqwest::header::{CONTENT_TYPE, HeaderValue};
use serde::Serialize;
use serde_json::Value;

use super::Zalo;
use super::friend::{decode, encrypt, endpoint, get_enc, missing, post_enc, service_url};
use super::upload::{multipart_body_typed, new_boundary};
use crate::http::{self, api_headers};
use crate::login::now_ms;
use crate::types::friend::{AliasList, RelatedFriendGroups};
use crate::{Error, Result};

// ------------------------------------------------------------ tham số (thứ tự như zca-js)

#[derive(Debug, Serialize)]
struct AliasListParams<'a> {
    page: u32,
    count: u32,
    imei: &'a str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AliasUpdateParams<'a> {
    friend_id: &'a str,
    alias: &'a str,
    imei: &'a str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AliasRemoveParams<'a> {
    friend_id: &'a str,
}

/// `removeFriend`, `blockUser`, `unblockUser`.
#[derive(Debug, Serialize)]
struct FidParams<'a> {
    fid: &'a str,
    imei: &'a str,
}

#[derive(Debug, Serialize)]
struct RelatedGroupParams<'a> {
    /// Chuỗi JSON `["<uid>", ...]`.
    friend_ids: String,
    imei: &'a str,
}

#[derive(Debug, Serialize)]
struct ProfileInner<'a> {
    name: &'a str,
    dob: &'a str,
    gender: i64,
}

#[derive(Debug, Serialize)]
struct UpdateProfileParams<'a> {
    /// Chuỗi JSON `{name, dob, gender}`.
    profile: String,
    /// Chuỗi JSON `{}`: zca-js luôn gửi object `biz` mà mọi trường `undefined` bị
    /// `JSON.stringify` bỏ đi (không dùng hồ sơ doanh nghiệp).
    biz: String,
    language: &'a str,
}

#[derive(Debug, Serialize)]
struct BioParams<'a> {
    status: &'a str,
}

#[derive(Debug, Serialize)]
struct AvatarSizeWh {
    width: u32,
    height: u32,
}

#[derive(Debug, Serialize)]
struct AvatarProcessed {
    width: u32,
    height: u32,
    size: u64,
}

#[derive(Debug, Serialize)]
struct AvatarMeta {
    origin: AvatarSizeWh,
    processed: AvatarProcessed,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AccountAvatarParams<'a> {
    avatar_size: u32,
    client_id: String,
    language: &'a str,
    /// Chuỗi JSON [`AvatarMeta`].
    meta_data: String,
}

/// Giới tính gửi cho `updateProfile` (`Gender` của zca-js).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileGender {
    Male = 0,
    Female = 1,
}

/// `HH:MM DD/MM/YYYY` của thời điểm `ms` (zca-js `formatTime("%H:%M %d/%m/%Y")` /
/// `getFullTimeFromMillisecond`). zca-js dùng giờ địa phương; ở đây dùng UTC vì chuỗi chỉ để
/// làm `clientId` (Zalo không kiểm tra).
pub(super) fn clock_label(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (h, m) = (rem / 3600, (rem % 3600) / 60);
    // civil_from_days (Howard Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(mo <= 2);
    format!("{h:02}:{m:02} {d:02}/{mo:02}/{y}")
}

/// POST ảnh đại diện: `params` mã hoá trên query (`base?zpw_ver&zpw_type&params`), thân
/// `multipart/form-data` trường `fileContent`, tên `blob`, `image/jpeg` (như zca-js).
pub(super) async fn post_avatar<T: Serialize>(
    z: &Zalo,
    base: &str,
    params: &T,
    image: &[u8],
) -> Result<Value> {
    let svc = service_url(z, base)?;
    let url = z.make_url(svc.as_str(), &[("params", encrypt(z, params)?)])?;
    let boundary = new_boundary();
    let body = multipart_body_typed(&boundary, "fileContent", "blob", "image/jpeg", image);
    let mut headers = api_headers();
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_str(&format!("multipart/form-data; boundary={boundary}"))
            .map_err(|e| Error::Decode(e.to_string()))?,
    );
    let resp = z.http.post(url).headers(headers).body(body).send().await?;
    z.resolve(http::json(resp).await?, true)
}

/// Kiểm tra `dob` dạng `YYYY-MM-DD` (chỉ hình thức; ngày thật do tầng trên kiểm).
fn valid_dob_format(dob: &str) -> bool {
    let b = dob.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

fn update_profile_params<'a>(
    name: &str,
    dob: &str,
    gender: ProfileGender,
    language: &'a str,
) -> Result<UpdateProfileParams<'a>> {
    let profile = serde_json::to_string(&ProfileInner {
        name,
        dob,
        gender: gender as i64,
    })
    .map_err(|e| Error::Decode(e.to_string()))?;
    Ok(UpdateProfileParams {
        profile,
        biz: "{}".to_owned(),
        language,
    })
}

fn account_avatar_params<'a>(
    uid: &str,
    now: i64,
    language: &'a str,
    width: u32,
    height: u32,
    size: u64,
) -> Result<AccountAvatarParams<'a>> {
    let (w, h) = (
        if width == 0 { 1080 } else { width },
        if height == 0 { 1080 } else { height },
    );
    let meta_data = serde_json::to_string(&AvatarMeta {
        origin: AvatarSizeWh {
            width: w,
            height: h,
        },
        processed: AvatarProcessed {
            width: w,
            height: h,
            size,
        },
    })
    .map_err(|e| Error::Decode(e.to_string()))?;
    Ok(AccountAvatarParams {
        avatar_size: 120,
        client_id: format!("{uid}{}", clock_label(now)),
        language,
        meta_data,
    })
}

// ------------------------------------------------------------ API

impl Zalo {
    /// `getAliasList`: tên gợi nhớ mình đặt (một trang, `count` tối đa 100 như zca-js mặc định).
    pub async fn get_alias_list(&self, count: u32, page: u32) -> Result<AliasList> {
        let base = endpoint(self, "alias", "/api/alias/list")?;
        let params = AliasListParams {
            page,
            count,
            imei: &self.session.imei,
        };
        let data = get_enc(self, &base, &params).await?;
        decode("getAliasList", data)
    }

    /// `changeFriendAlias`: đặt tên gợi nhớ cho `friend_id`.
    pub async fn change_friend_alias(&self, alias: &str, friend_id: &str) -> Result<()> {
        if friend_id.is_empty() {
            return Err(missing("user id"));
        }
        let base = endpoint(self, "alias", "/api/alias/update")?;
        let params = AliasUpdateParams {
            friend_id,
            alias,
            imei: &self.session.imei,
        };
        get_enc(self, &base, &params).await?;
        Ok(())
    }

    /// `removeFriendAlias`: xoá tên gợi nhớ (zca-js không gửi `imei`).
    pub async fn remove_friend_alias(&self, friend_id: &str) -> Result<()> {
        if friend_id.is_empty() {
            return Err(missing("user id"));
        }
        let base = endpoint(self, "alias", "/api/alias/remove")?;
        get_enc(self, &base, &AliasRemoveParams { friend_id }).await?;
        Ok(())
    }

    async fn fid_call(&self, path: &str, user_id: &str) -> Result<()> {
        if user_id.is_empty() {
            return Err(missing("user id"));
        }
        let base = endpoint(self, "friend", path)?;
        let params = FidParams {
            fid: user_id,
            imei: &self.session.imei,
        };
        post_enc(self, &base, &params).await?;
        Ok(())
    }

    /// `removeFriend`: huỷ kết bạn.
    pub async fn remove_friend(&self, user_id: &str) -> Result<()> {
        self.fid_call("/api/friend/remove", user_id).await
    }

    /// `blockUser`: chặn nhắn tin.
    pub async fn block_user(&self, user_id: &str) -> Result<()> {
        self.fid_call("/api/friend/block", user_id).await
    }

    /// `unblockUser`: bỏ chặn.
    pub async fn unblock_user(&self, user_id: &str) -> Result<()> {
        self.fid_call("/api/friend/unblock", user_id).await
    }

    /// `getRelatedFriendGroup`: nhóm chung với từng người trong `user_ids`. Chỉ đọc.
    pub async fn get_related_friend_group<S: AsRef<str>>(
        &self,
        user_ids: &[S],
    ) -> Result<RelatedFriendGroups> {
        if user_ids.is_empty() {
            return Err(missing("user id"));
        }
        let ids: Vec<&str> = user_ids.iter().map(AsRef::as_ref).collect();
        let base = endpoint(self, "friend", "/api/friend/group/related")?;
        let params = RelatedGroupParams {
            friend_ids: serde_json::to_string(&ids).map_err(|e| Error::Decode(e.to_string()))?,
            imei: &self.session.imei,
        };
        let data = post_enc(self, &base, &params).await?;
        decode("getRelatedFriendGroup", data)
    }

    /// `updateProfile`: đổi tên, ngày sinh (`YYYY-MM-DD`), giới tính của mình.
    pub async fn update_profile(&self, name: &str, dob: &str, gender: ProfileGender) -> Result<()> {
        if name.trim().is_empty() {
            return Err(missing("tên"));
        }
        if !valid_dob_format(dob) {
            return Err(Error::InvalidInput(
                "ngày sinh phải có dạng YYYY-MM-DD".into(),
            ));
        }
        let base = endpoint(self, "profile", "/api/social/profile/update")?;
        let params = update_profile_params(name, dob, gender, &self.session.language)?;
        post_enc(self, &base, &params).await?;
        Ok(())
    }

    /// `updateProfileBio`: đổi lời giới thiệu. zca-js gửi `params` **cả trên query lẫn trong
    /// body** — giữ nguyên.
    pub async fn update_profile_bio(&self, status: &str) -> Result<()> {
        let base = endpoint(self, "profile", "/api/social/profile/status")?;
        let enc = encrypt(self, &BioParams { status })?;
        let svc = service_url(self, &base)?;
        let url = self.make_url(svc.as_str(), &[("params", enc.clone())])?;
        let resp = self
            .http
            .post(url)
            .headers(api_headers())
            .form(&[("params", enc)])
            .send()
            .await?;
        self.resolve(http::json(resp).await?, true)?;
        Ok(())
    }

    /// `changeAccountAvatar`: đổi ảnh đại diện của mình. `image` là JPEG/PNG (Zalo nhận như
    /// `image/jpeg`), `width`/`height` là kích thước thật (0 → 1080 như zca-js).
    pub async fn change_account_avatar(&self, image: &[u8], width: u32, height: u32) -> Result<()> {
        if image.is_empty() {
            return Err(missing("ảnh"));
        }
        let base = endpoint(self, "file", "/api/profile/upavatar")?;
        let params = account_avatar_params(
            &self.session.uid,
            now_ms(),
            &self.session.language,
            width,
            height,
            image.len() as u64,
        )?;
        post_avatar(self, &base, &params, image).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_label_matches_js_format() {
        // 2023-11-14T22:13:20Z
        assert_eq!(clock_label(1_700_000_000_000), "22:13 14/11/2023");
        assert_eq!(clock_label(0), "00:00 01/01/1970");
        // 2024-02-29T01:02:00Z (năm nhuận)
        assert_eq!(clock_label(1_709_168_520_000), "01:02 29/02/2024");
    }

    #[test]
    fn alias_params_json() {
        let p = AliasListParams {
            page: 1,
            count: 100,
            imei: "IMEI",
        };
        assert_eq!(
            serde_json::to_string(&p).unwrap(),
            r#"{"page":1,"count":100,"imei":"IMEI"}"#
        );
        let u = AliasUpdateParams {
            friend_id: "1",
            alias: "Anh Hai",
            imei: "IMEI",
        };
        assert_eq!(
            serde_json::to_string(&u).unwrap(),
            r#"{"friendId":"1","alias":"Anh Hai","imei":"IMEI"}"#
        );
        assert_eq!(
            serde_json::to_string(&AliasRemoveParams { friend_id: "1" }).unwrap(),
            r#"{"friendId":"1"}"#
        );
    }

    #[test]
    fn friend_action_params_json() {
        let p = FidParams {
            fid: "1",
            imei: "IMEI",
        };
        assert_eq!(
            serde_json::to_string(&p).unwrap(),
            r#"{"fid":"1","imei":"IMEI"}"#
        );
        let r = RelatedGroupParams {
            friend_ids: serde_json::to_string(&["1", "2"]).unwrap(),
            imei: "IMEI",
        };
        assert_eq!(
            serde_json::to_string(&r).unwrap(),
            r#"{"friend_ids":"[\"1\",\"2\"]","imei":"IMEI"}"#
        );
    }

    #[test]
    fn update_profile_params_json() {
        let p =
            update_profile_params("Tên Mới", "1990-01-31", ProfileGender::Female, "vi").unwrap();
        assert_eq!(
            serde_json::to_string(&p).unwrap(),
            r#"{"profile":"{\"name\":\"Tên Mới\",\"dob\":\"1990-01-31\",\"gender\":1}","biz":"{}","language":"vi"}"#
        );
        assert_eq!(
            serde_json::to_string(&BioParams {
                status: "Xin chào"
            })
            .unwrap(),
            r#"{"status":"Xin chào"}"#
        );
        assert!(valid_dob_format("1990-01-31"));
        for bad in ["1990-1-31", "31/01/1990", "", "1990-01-3a"] {
            assert!(!valid_dob_format(bad), "{bad}");
        }
    }

    #[test]
    fn account_avatar_params_json() {
        let p = account_avatar_params("123", 1_700_000_000_000, "vi", 640, 480, 2048).unwrap();
        assert_eq!(
            serde_json::to_string(&p).unwrap(),
            r#"{"avatarSize":120,"clientId":"12322:13 14/11/2023","language":"vi","metaData":"{\"origin\":{\"width\":640,\"height\":480},\"processed\":{\"width\":640,\"height\":480,\"size\":2048}}"}"#
        );
        let p = account_avatar_params("1", 0, "vi", 0, 0, 1).unwrap();
        assert!(p.meta_data.contains("\"width\":1080"));
    }
}
