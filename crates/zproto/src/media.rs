//! Tải ảnh / tệp từ CDN của Zalo (URL `https://…` có trong tin nhắn).
//!
//! Dùng client **riêng, không cookie** (URL media của Zalo là link công khai có chữ ký; không
//! gửi cookie đăng nhập tới host bất kỳ do người khác gửi trong tin). Giới hạn dung lượng được
//! kiểm cả theo `Content-Length` lẫn khi đọc từng khúc.

use std::time::Duration;

use reqwest::Client;
use reqwest::header::{CONTENT_LENGTH, CONTENT_TYPE};
use url::Url;

use crate::{Error, Result};

/// User-Agent kiểu trình duyệt (CDN có thể chặn client lạ).
const MEDIA_USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:133.0) Gecko/20100101 Firefox/133.0";

/// `http://` hoặc `https://` có host.
pub fn is_http_url(s: &str) -> bool {
    Url::parse(s.trim())
        .ok()
        .is_some_and(|u| matches!(u.scheme(), "http" | "https") && u.host_str().is_some())
}

/// Kết quả một lần tải.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadInfo {
    /// Số byte đã nhận.
    pub size: u64,
    /// `Content-Type` (chữ thường, bỏ tham số) nếu có.
    pub content_type: Option<String>,
}

/// Client tải media (rẻ để nhân bản).
#[derive(Debug, Clone)]
pub struct MediaClient {
    http: Client,
}

impl MediaClient {
    pub fn new() -> Result<Self> {
        let http = Client::builder()
            .user_agent(MEDIA_USER_AGENT)
            .redirect(reqwest::redirect::Policy::limited(5))
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(60))
            .build()?;
        Ok(Self { http })
    }

    /// Tải `url`, đưa từng khúc cho `sink`. Lỗi nếu không phải http(s), HTTP khác 2xx, hoặc
    /// vượt `max_bytes` (khi đó `sink` có thể đã nhận một phần — người gọi tự dọn).
    pub async fn download_with(
        &self,
        url: &str,
        max_bytes: u64,
        mut sink: impl FnMut(&[u8]) -> std::io::Result<()>,
    ) -> Result<DownloadInfo> {
        if !is_http_url(url) {
            return Err(Error::InvalidInput("URL media không hợp lệ".into()));
        }
        let mut resp = self.http.get(url.trim()).send().await?;
        let status = resp.status();
        if !status.is_success() {
            return Err(Error::Http(format!("HTTP {status}")));
        }
        let too_big = || Error::InvalidInput(format!("tệp lớn hơn giới hạn {max_bytes} byte"));
        let declared = resp
            .headers()
            .get(CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<u64>().ok());
        if declared.is_some_and(|n| n > max_bytes) {
            return Err(too_big());
        }
        let content_type = resp
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(|v| {
                v.split(';')
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .to_ascii_lowercase()
            })
            .filter(|v| !v.is_empty());
        let mut size: u64 = 0;
        while let Some(chunk) = resp.chunk().await? {
            size += chunk.len() as u64;
            if size > max_bytes {
                return Err(too_big());
            }
            sink(&chunk).map_err(|e| Error::Http(format!("ghi tệp: {e}")))?;
        }
        Ok(DownloadInfo { size, content_type })
    }

    /// Tải toàn bộ vào bộ nhớ (≤ `max_bytes`).
    pub async fn download(&self, url: &str, max_bytes: u64) -> Result<(Vec<u8>, DownloadInfo)> {
        let mut buf = Vec::new();
        let info = self
            .download_with(url, max_bytes, |c| {
                buf.extend_from_slice(c);
                Ok(())
            })
            .await?;
        Ok((buf, info))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn http_url_check() {
        assert!(is_http_url("https://photo.example.invalid/a.jpg"));
        assert!(is_http_url(" http://x.example.invalid/b "));
        for bad in [
            "",
            "file:///C:/Windows/win.ini",
            "data:image/png;base64,AAAA",
            "/nhan-media/abc.jpg",
            "javascript:alert(1)",
            "https://",
        ] {
            assert!(!is_http_url(bad), "{bad}");
        }
    }

    #[tokio::test]
    async fn rejects_non_http_without_network() {
        let c = MediaClient::new().unwrap();
        let err = c.download("file:///etc/passwd", 10).await.unwrap_err();
        assert!(matches!(err, Error::InvalidInput(_)));
    }
}
