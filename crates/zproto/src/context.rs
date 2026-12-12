//! Trạng thái phiên đăng nhập (zca-js `ContextSession`), xem `docs/protocol-notes.md` mục 2.

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use cookie_store::CookieStore;
use reqwest_cookie_store::CookieStoreMutex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Error, Result};

/// User-Agent mặc định khi đăng nhập QR (giống zca-js).
pub const DEFAULT_USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:133.0) Gecko/20100101 Firefox/133.0";
pub const DEFAULT_LANGUAGE: &str = "vi";
/// `zpw_type` mặc định khi không dò được từ Zalo Web.
pub const DEFAULT_API_TYPE: i32 = 30;
/// `zpw_ver` mặc định khi không dò được từ Zalo Web.
pub const DEFAULT_API_VERSION: i32 = 695;

/// Thứ cần lưu (qua keyring) để đăng nhập lại mà không quét QR.
///
/// `Debug` không in cookie/imei.
#[derive(Clone, Serialize, Deserialize)]
pub struct Credentials {
    pub imei: String,
    pub user_agent: String,
    pub language: String,
    /// Cookie jar dạng JSON của crate `cookie_store` (kể cả cookie phiên).
    pub cookies: String,
}

impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Credentials")
            .field("imei", &"<ẩn>")
            .field("user_agent", &self.user_agent)
            .field("language", &self.language)
            .field("cookies", &"<ẩn>")
            .finish()
    }
}

/// Phiên đã đăng nhập: khoá phiên, uid, service map...
///
/// `Debug` không in khoá bí mật.
#[derive(Clone)]
pub struct Session {
    pub imei: String,
    pub user_agent: String,
    pub language: String,
    pub uid: String,
    /// `loginInfo.send2me_id`: thread "Cloud của tôi" (gửi tin cho chính mình).
    pub send2me_id: Option<String>,
    /// `zpw_enk` (base64) — khoá AES cho mọi tham số/response sau đăng nhập.
    pub(crate) secret_key: String,
    pub api_type: i32,
    pub api_version: i32,
    pub service_map: HashMap<String, Vec<String>>,
    pub ws_urls: Vec<String>,
    /// `setttings`/`settings` của getServerInfo.
    pub settings: Value,
    pub extra_ver: Value,
}

impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Session")
            .field("uid", &self.uid)
            .field("api_type", &self.api_type)
            .field("api_version", &self.api_version)
            .field("services", &self.service_map.keys().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

impl Session {
    /// URL gốc của một service (`zpw_service_map_v3[name][0]`).
    pub fn service(&self, name: &str) -> Result<&str> {
        self.service_map
            .get(name)
            .and_then(|v| v.first())
            .map(String::as_str)
            .ok_or_else(|| Error::Decode(format!("service map thiếu '{name}'")))
    }
}

pub(crate) type Jar = Arc<CookieStoreMutex>;

pub(crate) fn new_jar() -> Jar {
    Arc::new(CookieStoreMutex::new(CookieStore::new()))
}

pub(crate) fn jar_from_json(json: &str) -> Result<Jar> {
    let store = cookie_store::serde::json::load_all(json.as_bytes())
        .map_err(|e| Error::Decode(format!("cookie jar: {e}")))?;
    Ok(Arc::new(CookieStoreMutex::new(store)))
}

pub(crate) fn jar_to_json(jar: &Jar) -> Result<String> {
    let store = jar
        .lock()
        .map_err(|_| Error::Decode("cookie jar bị khoá hỏng".into()))?;
    let mut out = Vec::new();
    cookie_store::serde::json::save_incl_expired_and_nonpersistent(&store, &mut out)
        .map_err(|e| Error::Decode(format!("cookie jar: {e}")))?;
    String::from_utf8(out).map_err(|e| Error::Decode(e.to_string()))
}

/// Chuỗi hoặc số JSON → `String` (ID của Zalo lúc là số, lúc là chuỗi).
pub(crate) fn value_to_id(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jar_roundtrip_keeps_session_cookies() {
        let jar = new_jar();
        let url = url::Url::parse("https://chat.zalo.me/").unwrap();
        jar.lock().unwrap().parse("a=1; Path=/", &url).unwrap();
        jar.lock()
            .unwrap()
            .parse("b=2; Domain=zalo.me; Path=/; Max-Age=3600", &url)
            .unwrap();
        let json = jar_to_json(&jar).unwrap();
        let back = jar_from_json(&json).unwrap();
        let store = back.lock().unwrap();
        let mut got: Vec<_> = store
            .get_request_values(&url::Url::parse("https://chat.zalo.me/x").unwrap())
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        got.sort();
        assert_eq!(got, ["a=1", "b=2"]);
        // cookie domain .zalo.me áp dụng cho subdomain khác
        let other = url::Url::parse("https://id.zalo.me/").unwrap();
        assert_eq!(store.get_request_values(&other).count(), 1);
    }

    #[test]
    fn debug_hides_secrets() {
        let c = Credentials {
            imei: "imei-bi-mat".into(),
            user_agent: "UA".into(),
            language: "vi".into(),
            cookies: "cookie-bi-mat".into(),
        };
        let s = format!("{c:?}");
        assert!(!s.contains("bi-mat"));
    }
}
