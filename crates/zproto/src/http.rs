//! HTTP chung: client có cookie jar, tự theo redirect và lưu `Set-Cookie` ở mỗi bước
//! (`docs/protocol-notes.md` mục 3.4).

use std::time::Duration;

use reqwest::header::{HeaderMap, HeaderValue, LOCATION, REFERER};
use reqwest::{Client, Response};
use serde_json::Value;

use crate::context::Jar;
use crate::{Error, Result};

const MAX_REDIRECTS: usize = 10;

pub(crate) fn build_client(jar: Jar, user_agent: &str) -> Result<Client> {
    Ok(Client::builder()
        .cookie_provider(jar)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(user_agent)
        .connect_timeout(Duration::from_secs(15))
        .build()?)
}

/// Theo `Location` bằng GET, header `Referer: https://id.zalo.me/`. Cookie mỗi bước
/// được cookie jar của client lưu tự động.
pub(crate) async fn follow_redirects(client: &Client, mut resp: Response) -> Result<Response> {
    for _ in 0..MAX_REDIRECTS {
        let Some(loc) = resp.headers().get(LOCATION) else {
            return Ok(resp);
        };
        let loc = loc
            .to_str()
            .map_err(|_| Error::Decode("Location không hợp lệ".into()))?;
        let next = resp
            .url()
            .join(loc)
            .map_err(|e| Error::Decode(format!("Location: {e}")))?;
        resp = client
            .get(next)
            .header(REFERER, "https://id.zalo.me/")
            .send()
            .await?;
    }
    Err(Error::Http("quá nhiều redirect".into()))
}

pub(crate) async fn json(resp: Response) -> Result<Value> {
    let status = resp.status();
    if !status.is_success() {
        return Err(Error::Http(format!("HTTP {status}")));
    }
    let text = resp.text().await?;
    serde_json::from_str(&text).map_err(|e| Error::Decode(format!("JSON: {e}")))
}

/// Header mặc định cho API sau đăng nhập (mục 4.1). Cookie do jar thêm.
pub(crate) fn api_headers() -> HeaderMap {
    let mut h = HeaderMap::new();
    h.insert(
        "accept",
        HeaderValue::from_static("application/json, text/plain, */*"),
    );
    h.insert(
        "accept-language",
        HeaderValue::from_static("en-US,en;q=0.9"),
    );
    h.insert(
        "content-type",
        HeaderValue::from_static("application/x-www-form-urlencoded"),
    );
    h.insert("origin", HeaderValue::from_static("https://chat.zalo.me"));
    h.insert("referer", HeaderValue::from_static("https://chat.zalo.me/"));
    h
}

/// Header kiểu trình duyệt cho các bước đăng nhập QR trên `id.zalo.me` (mục 3.3).
pub(crate) fn id_headers() -> HeaderMap {
    let mut h = HeaderMap::new();
    h.insert("accept", HeaderValue::from_static("*/*"));
    h.insert(
        "accept-language",
        HeaderValue::from_static("vi-VN,vi;q=0.9,en-US;q=0.6,en;q=0.5"),
    );
    h.insert(
        "content-type",
        HeaderValue::from_static("application/x-www-form-urlencoded"),
    );
    h.insert("origin", HeaderValue::from_static("https://id.zalo.me"));
    h.insert(
        "referer",
        HeaderValue::from_static(
            "https://id.zalo.me/account?continue=https%3A%2F%2Fchat.zalo.me%2F",
        ),
    );
    h.insert("sec-fetch-dest", HeaderValue::from_static("empty"));
    h.insert("sec-fetch-mode", HeaderValue::from_static("cors"));
    h.insert("sec-fetch-site", HeaderValue::from_static("same-origin"));
    h
}
