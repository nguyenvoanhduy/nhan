//! Danh bạ: getAllFriends, getUserInfo, findUser, sendFriendRequest, acceptFriendRequest,
//! getFriendRecommendations (lời mời đã nhận), getSentFriendRequest, getFriendOnlines,
//! lastOnline (`docs/protocol-notes.md` mục 6.2).
//!
//! File này cũng chứa vài hàm request dùng chung cho `group`/`misc`: tham số được dựng bằng
//! struct `Serialize` để JSON giữ **đúng thứ tự khoá** như `JSON.stringify` của zca-js
//! (`serde_json::Value` không bật `preserve_order` sẽ sắp xếp lại khoá).

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use url::Url;

use super::Zalo;
use crate::http::{self, api_headers};
use crate::types::friend::{
    AvatarSize, FriendOnlines, FriendRecommendations, LastOnline, SentFriendRequests, User,
    UserBasic, UserInfoResponse,
};
use crate::{Error, Result, crypto};

// ------------------------------------------------------------ request dùng chung

/// Struct tham số → JSON (giữ thứ tự khoá) → AES khoá phiên → base64.
pub(super) fn encrypt<T: Serialize>(z: &Zalo, params: &T) -> Result<String> {
    let plain = serde_json::to_string(params).map_err(|e| Error::Decode(format!("params: {e}")))?;
    crypto::encode_aes(&z.session.secret_key, &plain)
}

/// `serviceURL` của zca-js: `makeURL(base)` → `base?zpw_ver=..&zpw_type=..`.
pub(super) fn service_url(z: &Zalo, base: &str) -> Result<Url> {
    z.make_url(base, &[])
}

/// GET `base?zpw_ver&zpw_type&params=enc` (thứ tự query như zca-js), response mã hoá.
pub(super) async fn get_enc<T: Serialize>(z: &Zalo, base: &str, params: &T) -> Result<Value> {
    let svc = service_url(z, base)?;
    let url = z.make_url(svc.as_str(), &[("params", encrypt(z, params)?)])?;
    z.get(url, true).await
}

/// POST `base?zpw_ver&zpw_type`, body form `params=enc`, response mã hoá.
pub(super) async fn post_enc<T: Serialize>(z: &Zalo, base: &str, params: &T) -> Result<Value> {
    let url = service_url(z, base)?;
    let enc = encrypt(z, params)?;
    let resp = z
        .http
        .post(url)
        .headers(api_headers())
        .form(&[("params", enc)])
        .send()
        .await?;
    z.resolve(http::json(resp).await?, true)
}

/// POST mà `params` nằm trên **query**, body rỗng (`createGroup`).
pub(super) async fn post_query_enc<T: Serialize>(
    z: &Zalo,
    base: &str,
    params: &T,
) -> Result<Value> {
    let svc = service_url(z, base)?;
    let url = z.make_url(svc.as_str(), &[("params", encrypt(z, params)?)])?;
    let resp = z.http.post(url).headers(api_headers()).send().await?;
    z.resolve(http::json(resp).await?, true)
}

/// `data` đã giải mã → kiểu Rust; lỗi ghi kèm tên API.
pub(super) fn decode<T: DeserializeOwned>(api: &str, data: Value) -> Result<T> {
    serde_json::from_value(data).map_err(|e| Error::Decode(format!("{api}: {e}")))
}

/// Lỗi đầu vào giống các `throw new ZaloApiError("Missing ...")` của zca-js.
pub(super) fn missing(what: &str) -> Error {
    Error::InvalidInput(format!("thiếu {what}"))
}

/// URL đầy đủ `service[0] + path`.
pub(super) fn endpoint(z: &Zalo, service: &str, path: &str) -> Result<String> {
    Ok(format!("{}{path}", z.session.service(service)?))
}

// ------------------------------------------------------------ tham số (thứ tự như zca-js)

#[derive(Debug, Serialize)]
struct AllFriendsParams<'a> {
    #[serde(rename = "incInvalid")]
    inc_invalid: u8,
    page: u32,
    count: u32,
    avatar_size: u32,
    actiontime: u8,
    imei: &'a str,
}

#[derive(Debug, Serialize)]
struct UserInfoParams<'a> {
    /// `ctx.extraVer.phonebook`; thiếu thì bỏ khoá (như `undefined` trong JS).
    #[serde(skip_serializing_if = "Option::is_none")]
    phonebook_version: Option<Value>,
    friend_pversion_map: Vec<String>,
    avatar_size: u32,
    language: &'a str,
    show_online_status: u8,
    imei: &'a str,
}

#[derive(Debug, Serialize)]
struct FindUserParams<'a> {
    phone: String,
    avatar_size: u32,
    language: &'a str,
    imei: &'a str,
    #[serde(rename = "reqSrc")]
    req_src: u8,
}

#[derive(Debug, Serialize)]
struct FriendRequestParams<'a> {
    toid: &'a str,
    msg: &'a str,
    reqsrc: u8,
    imei: &'a str,
    language: &'a str,
    #[serde(rename = "srcParams")]
    src_params: String,
}

#[derive(Debug, Serialize)]
struct AcceptParams<'a> {
    fid: &'a str,
    language: &'a str,
}

#[derive(Debug, Serialize)]
struct ImeiParams<'a> {
    imei: &'a str,
}

#[derive(Debug, Serialize)]
struct LastOnlineParams<'a> {
    uid: &'a str,
    conv_type: u8,
    imei: &'a str,
}

/// `getUserInfo`: ID chưa có `_` thì thêm hậu tố `_0`.
fn pversion_map<S: AsRef<str>>(ids: &[S]) -> Vec<String> {
    ids.iter()
        .map(|id| {
            let id = id.as_ref();
            if id.contains('_') {
                id.to_owned()
            } else {
                format!("{id}_0")
            }
        })
        .collect()
}

/// `findUser`: ngôn ngữ `vi` và số bắt đầu bằng `0` → đổi thành `84...`.
fn normalize_phone(phone: &str, language: &str) -> String {
    match phone.strip_prefix('0') {
        Some(rest) if language == "vi" => format!("84{rest}"),
        _ => phone.to_owned(),
    }
}

fn friend_request_params<'a>(
    z_imei: &'a str,
    language: &'a str,
    user_id: &'a str,
    msg: &'a str,
) -> FriendRequestParams<'a> {
    FriendRequestParams {
        toid: user_id,
        msg,
        reqsrc: 30,
        imei: z_imei,
        language,
        src_params: serde_json::json!({ "uidTo": user_id }).to_string(),
    }
}

// ------------------------------------------------------------ API

impl Zalo {
    /// `getAllFriends`: toàn bộ bạn bè (trang 1, tối đa 20000, avatar 120px).
    pub async fn get_all_friends(&self) -> Result<Vec<User>> {
        self.get_friends_page(20000, 1, AvatarSize::Small).await
    }

    /// `getAllFriends` với tham số phân trang/kích thước avatar tuỳ chọn.
    pub async fn get_friends_page(
        &self,
        count: u32,
        page: u32,
        avatar_size: AvatarSize,
    ) -> Result<Vec<User>> {
        let base = endpoint(self, "profile", "/api/social/friend/getfriends")?;
        let params = AllFriendsParams {
            inc_invalid: 1,
            page,
            count,
            avatar_size: avatar_size.px(),
            actiontime: 0,
            imei: &self.session.imei,
        };
        let data = get_enc(self, &base, &params).await?;
        decode("getAllFriends", data)
    }

    /// `getUserInfo`: hồ sơ của một hoặc nhiều uid (avatar 120px).
    /// Tra kết quả bằng [`UserInfoResponse::profile`].
    pub async fn get_user_info<S: AsRef<str>>(&self, user_ids: &[S]) -> Result<UserInfoResponse> {
        if user_ids.is_empty() {
            return Err(missing("user id"));
        }
        let base = endpoint(self, "profile", "/api/social/friend/getprofiles/v2")?;
        let params = self.user_info_params(user_ids, AvatarSize::Small);
        let data = post_enc(self, &base, &params).await?;
        decode("getUserInfo", data)
    }

    fn user_info_params<S: AsRef<str>>(
        &self,
        user_ids: &[S],
        avatar_size: AvatarSize,
    ) -> UserInfoParams<'_> {
        UserInfoParams {
            phonebook_version: self
                .session
                .extra_ver
                .get("phonebook")
                .filter(|v| !v.is_null())
                .cloned(),
            friend_pversion_map: pversion_map(user_ids),
            avatar_size: avatar_size.px(),
            language: &self.session.language,
            show_online_status: 1,
            imei: &self.session.imei,
        }
    }

    /// `findUser`: tìm người dùng theo số điện thoại (avatar 240px).
    ///
    /// Không tìm thấy/bị ẩn: Zalo trả lỗi (có vẻ là mã `216`) → [`Error::Api`], giống zca-js.
    pub async fn find_user(&self, phone: &str) -> Result<UserBasic> {
        if phone.is_empty() {
            return Err(missing("số điện thoại"));
        }
        let base = endpoint(self, "friend", "/api/friend/profile/get")?;
        let params = FindUserParams {
            phone: normalize_phone(phone, &self.session.language),
            avatar_size: AvatarSize::Large.px(),
            language: &self.session.language,
            imei: &self.session.imei,
            req_src: 40,
        };
        let enc = encrypt(self, &params)?;
        // zca-js gắn `params` hai lần vào query (một lần thủ công, một lần qua makeURL);
        // giữ nguyên để giống hệt request của Zalo Web/zca-js.
        let mut first = service_url(self, &base)?;
        first.query_pairs_mut().append_pair("params", &enc);
        let url = self.make_url(first.as_str(), &[("params", enc)])?;
        let data = self.get(url, true).await?;
        decode("findUser", data)
    }

    /// `sendFriendRequest`: gửi lời mời kết bạn kèm lời nhắn.
    ///
    /// Mã lỗi zca-js ghi nhận: `225` đã là bạn, `215` có thể bị chặn, `222` người kia đã mời
    /// mình (khi đó coi như chấp nhận).
    pub async fn send_friend_request(&self, user_id: &str, msg: &str) -> Result<()> {
        let base = endpoint(self, "friend", "/api/friend/sendreq")?;
        let params =
            friend_request_params(&self.session.imei, &self.session.language, user_id, msg);
        post_enc(self, &base, &params).await?;
        Ok(())
    }

    /// `acceptFriendRequest`: chấp nhận lời mời kết bạn của `friend_id`.
    pub async fn accept_friend_request(&self, friend_id: &str) -> Result<()> {
        let base = endpoint(self, "friend", "/api/friend/accept")?;
        let params = AcceptParams {
            fid: friend_id,
            language: &self.session.language,
        };
        post_enc(self, &base, &params).await?;
        Ok(())
    }

    /// `getFriendRecommendations` (GET `friend[0]/api/friend/recommendsv2/list`, `{imei}`):
    /// gợi ý kết bạn và lời mời đã nhận — lọc bằng
    /// [`FriendRecommendations::received_requests`]. Chỉ đọc.
    pub async fn get_friend_recommendations(&self) -> Result<FriendRecommendations> {
        let base = endpoint(self, "friend", "/api/friend/recommendsv2/list")?;
        let params = ImeiParams {
            imei: &self.session.imei,
        };
        let data = get_enc(self, &base, &params).await?;
        decode("getFriendRecommendations", data)
    }

    /// `getSentFriendRequest` (GET `friend[0]/api/friend/requested/list`, `{imei}`): lời mời
    /// mình đã gửi, `uid → lời mời`. Zalo trả lỗi `112` khi không có lời mời nào → map rỗng.
    pub async fn get_sent_friend_requests(&self) -> Result<SentFriendRequests> {
        let base = endpoint(self, "friend", "/api/friend/requested/list")?;
        let params = ImeiParams {
            imei: &self.session.imei,
        };
        match get_enc(self, &base, &params).await {
            Ok(Value::Null) => Ok(SentFriendRequests::new()),
            Ok(data) => decode("getSentFriendRequest", data),
            Err(Error::Api { code: 112, .. }) => Ok(SentFriendRequests::new()),
            Err(e) => Err(e),
        }
    }

    /// `getFriendOnlines`: danh sách bạn đang online (status đã bóc khỏi chuỗi JSON lồng).
    pub async fn get_friend_onlines(&self) -> Result<FriendOnlines> {
        let base = endpoint(self, "profile", "/api/social/friend/onlines")?;
        let params = ImeiParams {
            imei: &self.session.imei,
        };
        let data = get_enc(self, &base, &params).await?;
        decode("getFriendOnlines", data)
    }

    /// `lastOnline`: lần online gần nhất của `uid`.
    pub async fn last_online(&self, uid: &str) -> Result<LastOnline> {
        let base = endpoint(self, "profile", "/api/social/profile/lastOnline")?;
        let params = LastOnlineParams {
            uid,
            conv_type: 1,
            imei: &self.session.imei,
        };
        let data = get_enc(self, &base, &params).await?;
        decode("lastOnline", data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_friends_params_order() {
        let p = AllFriendsParams {
            inc_invalid: 1,
            page: 1,
            count: 20000,
            avatar_size: AvatarSize::Small.px(),
            actiontime: 0,
            imei: "IMEI",
        };
        assert_eq!(
            serde_json::to_string(&p).unwrap(),
            r#"{"incInvalid":1,"page":1,"count":20000,"avatar_size":120,"actiontime":0,"imei":"IMEI"}"#
        );
    }

    #[test]
    fn user_info_params_suffix_and_order() {
        assert_eq!(
            pversion_map(&["111", "222_0", "333_5"]),
            vec!["111_0", "222_0", "333_5"]
        );
        let p = UserInfoParams {
            phonebook_version: Some(Value::from(1700000000)),
            friend_pversion_map: pversion_map(&["111"]),
            avatar_size: 120,
            language: "vi",
            show_online_status: 1,
            imei: "IMEI",
        };
        assert_eq!(
            serde_json::to_string(&p).unwrap(),
            r#"{"phonebook_version":1700000000,"friend_pversion_map":["111_0"],"avatar_size":120,"language":"vi","show_online_status":1,"imei":"IMEI"}"#
        );
        let p = UserInfoParams {
            phonebook_version: None,
            ..p
        };
        assert!(
            serde_json::to_string(&p)
                .unwrap()
                .starts_with(r#"{"friend_pversion_map""#)
        );
    }

    #[test]
    fn find_user_phone() {
        assert_eq!(normalize_phone("0901234567", "vi"), "84901234567");
        assert_eq!(normalize_phone("0901234567", "en"), "0901234567");
        assert_eq!(normalize_phone("84901234567", "vi"), "84901234567");
        let p = FindUserParams {
            phone: normalize_phone("0900000000", "vi"),
            avatar_size: 240,
            language: "vi",
            imei: "IMEI",
            req_src: 40,
        };
        assert_eq!(
            serde_json::to_string(&p).unwrap(),
            r#"{"phone":"84900000000","avatar_size":240,"language":"vi","imei":"IMEI","reqSrc":40}"#
        );
    }

    #[test]
    fn friend_request_params_json() {
        let p = friend_request_params("IMEI", "vi", "123", "Chào bạn");
        assert_eq!(
            serde_json::to_string(&p).unwrap(),
            r#"{"toid":"123","msg":"Chào bạn","reqsrc":30,"imei":"IMEI","language":"vi","srcParams":"{\"uidTo\":\"123\"}"}"#
        );
        let a = AcceptParams {
            fid: "123",
            language: "vi",
        };
        assert_eq!(
            serde_json::to_string(&a).unwrap(),
            r#"{"fid":"123","language":"vi"}"#
        );
    }

    #[test]
    fn small_params_json() {
        assert_eq!(
            serde_json::to_string(&ImeiParams { imei: "IMEI" }).unwrap(),
            r#"{"imei":"IMEI"}"#
        );
        let p = LastOnlineParams {
            uid: "123",
            conv_type: 1,
            imei: "IMEI",
        };
        assert_eq!(
            serde_json::to_string(&p).unwrap(),
            r#"{"uid":"123","conv_type":1,"imei":"IMEI"}"#
        );
    }
}
