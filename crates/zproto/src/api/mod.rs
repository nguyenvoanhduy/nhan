//! Client API sau đăng nhập (`docs/protocol-notes.md` mục 4 và 6).
//!
//! Mỗi nhóm API nằm trong một file con với `impl Zalo { ... }` riêng:
//! `friend` (danh bạ), `group` (nhóm + quản trị nhóm), `message` (tin nhắn), `misc` (sticker,
//! ghim, tắt thông báo), `upload` (gửi ảnh/tệp/album), `media_msg` (tin video, tin thoại),
//! `profile` (tên gợi nhớ, chặn, sửa hồ sơ, ảnh đại diện), `board` (bình chọn, bảng tin, ghi
//! chú, thẻ phân loại), `conv` (Phase 6.7: xoá / đánh dấu / lưu trữ / ẩn hội thoại, tin tự xoá,
//! tin nhắn nhanh, link, lời mời nhóm, từ chối / thu hồi lời mời kết bạn, nhắc hẹn).

mod board;
mod conv;
mod friend;
mod group;
mod media_msg;
mod message;
mod misc;
mod profile;
mod upload;

pub use conv::{
    ALREADY_MEMBER, ChatLastMessage, JOIN_LINK_NEEDS_APPROVAL, ReminderOptions, link_message_text,
};
pub use media_msg::{AudioFormat, VideoMessage, VoiceMessage, audio_format, is_mp4};
pub use message::{
    CloudMessagePage, DestType, ForwardFail, ForwardPayload, ForwardReference, ForwardResult,
    ForwardSuccess, MAX_MESSAGES_PER_SEND, MessageContent, MessageRef, ReactionIcon, TextStyle,
    TextStyleKind, Urgency, client_msg_type, reaction_type,
};
pub use profile::ProfileGender;
pub use upload::{
    AlbumSlot, AttachmentKind, FILE_DONE_TIMEOUT, FileDoneWaiters, ImageFormat, ImageInfo,
    ImageSendOptions, PendingFile, ShareFileLimits, Uploaded, UploadedFile, UploadedImage,
    chunk_count, chunk_range, file_extension, image_info, md5_hex,
};

use reqwest::Client;
use serde_json::{Value, json};
use url::Url;

use crate::context::{Credentials, Jar, Session, jar_to_json};
use crate::http::{self, api_headers};
use crate::types::Profile;
use crate::{Error, Result, crypto, login};

/// Phiên Zalo đã đăng nhập. Tạo bằng [`crate::login_cookie`].
pub struct Zalo {
    pub(crate) http: Client,
    pub(crate) jar: Jar,
    pub session: Session,
}

impl std::fmt::Debug for Zalo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Zalo")
            .field("session", &self.session)
            .finish()
    }
}

impl Zalo {
    pub(crate) fn new(http: Client, jar: Jar, session: Session) -> Self {
        Self { http, jar, session }
    }

    /// `getOwnId`: uid của tài khoản đang đăng nhập.
    pub fn own_id(&self) -> &str {
        &self.session.uid
    }

    /// Thông tin để lưu lại (cookie hiện tại có thể đã được Zalo gia hạn).
    pub fn credentials(&self) -> Result<Credentials> {
        Ok(Credentials {
            imei: self.session.imei.clone(),
            user_agent: self.session.user_agent.clone(),
            language: self.session.language.clone(),
            cookies: jar_to_json(&self.jar)?,
        })
    }

    /// `fetchAccountInfo`: hồ sơ của mình.
    pub async fn fetch_account_info(&self) -> Result<Profile> {
        let url = self.make_url(
            &format!(
                "{}/api/social/profile/me-v2",
                self.session.service("profile")?
            ),
            &[],
        )?;
        let data = self.get(url, true).await?;
        let profile = data.get("profile").cloned().unwrap_or(data);
        serde_json::from_value(profile).map_err(|e| Error::Decode(format!("profile: {e}")))
    }

    /// `keepAlive`: giữ phiên sống. Response không mã hoá.
    pub async fn keep_alive(&self) -> Result<Value> {
        let base = format!("{}/keepalive", self.session.service("chat")?);
        let params = self.encrypt_params(&json!({ "imei": self.session.imei }))?;
        let url = self.make_url(&base, &[("params", params)])?;
        self.get(url, false).await
    }

    /// Đăng xuất khỏi Zalo trên thiết bị này. Sau đó phải đăng nhập QR lại.
    pub async fn logout(self) -> Result<()> {
        login::logout(&self.http, &self.jar).await
    }

    // ------------------------------------------------------------ nội bộ

    /// `makeURL`: thêm tham số, rồi `zpw_ver`/`zpw_type` nếu chưa có.
    pub(crate) fn make_url(&self, base: &str, extra: &[(&str, String)]) -> Result<Url> {
        let mut url = Url::parse(base).map_err(|e| Error::Decode(format!("URL: {e}")))?;
        let has = |u: &Url, k: &str| u.query_pairs().any(|(key, _)| key == k);
        let need_ver = !has(&url, "zpw_ver");
        let need_type = !has(&url, "zpw_type");
        {
            let mut q = url.query_pairs_mut();
            for (k, v) in extra {
                q.append_pair(k, v);
            }
            if need_ver {
                q.append_pair("zpw_ver", &self.session.api_version.to_string());
            }
            if need_type {
                q.append_pair("zpw_type", &self.session.api_type.to_string());
            }
        }
        Ok(url)
    }

    /// JSON → AES (khoá phiên) → base64.
    pub(crate) fn encrypt_params(&self, params: &Value) -> Result<String> {
        crypto::encode_aes(&self.session.secret_key, &params.to_string())
    }

    pub(crate) async fn get(&self, url: Url, encrypted: bool) -> Result<Value> {
        let resp = self.http.get(url).headers(api_headers()).send().await?;
        self.resolve(http::json(resp).await?, encrypted)
    }

    #[allow(dead_code)] // dùng từ Phase 2 (gửi tin...)
    pub(crate) async fn post(&self, url: Url, params: &Value, encrypted: bool) -> Result<Value> {
        let enc = self.encrypt_params(params)?;
        let resp = self
            .http
            .post(url)
            .headers(api_headers())
            .form(&[("params", enc)])
            .send()
            .await?;
        self.resolve(http::json(resp).await?, encrypted)
    }

    /// `handleZaloResponse` (mục 4.4).
    fn resolve(&self, outer: Value, encrypted: bool) -> Result<Value> {
        check_code(&outer)?;
        let inner = if encrypted {
            let data = outer
                .get("data")
                .and_then(Value::as_str)
                .ok_or_else(|| Error::Decode("response thiếu data mã hoá".into()))?;
            let text = crypto::decode_aes(&self.session.secret_key, data)?;
            serde_json::from_str(&text).map_err(|e| Error::Decode(format!("response: {e}")))?
        } else {
            outer
        };
        check_code(&inner)?;
        Ok(match inner.get("data").cloned().unwrap_or(Value::Null) {
            // Có API trả data là chuỗi JSON lồng.
            Value::String(s) => serde_json::from_str(&s).unwrap_or(Value::String(s)),
            v => v,
        })
    }
}

fn check_code(v: &Value) -> Result<()> {
    match v.get("error_code").and_then(Value::as_i64) {
        None | Some(0) => Ok(()),
        Some(code) => Err(Error::Api {
            code,
            message: v
                .get("error_message")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
        }),
    }
}
