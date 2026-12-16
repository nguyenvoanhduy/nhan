//! Kiểm tra bản Nhắn mới qua GitHub Releases (tuỳ chọn, tắt được trong Cài đặt).
//!
//! Chỉ gửi một yêu cầu GET tới `api.github.com` (User-Agent `Nhan/<phiên bản>`), không kèm dữ
//! liệu tài khoản. Không ghi nội dung phản hồi ra log.

use std::cmp::Ordering;
use std::time::Duration;

use serde::Deserialize;
use shared::model::UpdateInfo;

/// API "bản phát hành mới nhất" của kho Nhắn.
pub const LATEST_URL: &str = "https://api.github.com/repos/nguyenvoanhduy/nhan/releases/latest";
/// Trang các bản phát hành (dùng khi `html_url` không hợp lệ).
const RELEASES_URL: &str = "https://github.com/nguyenvoanhduy/nhan/releases/latest";
const TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    #[error("không kết nối được tới GitHub")]
    Network(#[source] reqwest::Error),
    #[error("GitHub tạm giới hạn số lần hỏi, hãy thử lại sau")]
    RateLimited,
    #[error("GitHub trả mã lỗi {0}")]
    Status(u16),
    #[error("dữ liệu phát hành không hợp lệ ({0})")]
    Parse(String),
}

/// Phiên bản dạng `MAJOR.MINOR.PATCH[-pre][+build]`, cho phép tiền tố `v`.
#[derive(Debug, PartialEq, Eq)]
struct Version<'a> {
    core: [u64; 3],
    /// Các định danh pre-release (rỗng = bản chính thức).
    pre: Vec<&'a str>,
}

impl<'a> Version<'a> {
    fn parse(s: &'a str) -> Option<Self> {
        let s = s.trim();
        let s = s.strip_prefix(['v', 'V']).unwrap_or(s);
        // Bỏ build metadata (không ảnh hưởng thứ tự).
        let s = s.split_once('+').map_or(s, |(v, _)| v);
        let (core, pre) = match s.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (s, None),
        };
        let mut nums = core.split('.');
        let mut out = [0u64; 3];
        for slot in &mut out {
            let part = nums.next()?;
            if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            *slot = part.parse().ok()?;
        }
        if nums.next().is_some() {
            return None;
        }
        let pre = match pre {
            None => Vec::new(),
            Some(p) => {
                let ids: Vec<&str> = p.split('.').collect();
                if ids.iter().any(|id| {
                    id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                }) {
                    return None;
                }
                ids
            }
        };
        Some(Self { core: out, pre })
    }
}

impl Ord for Version<'_> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.core.cmp(&other.core).then_with(|| {
            match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                // Bản pre-release thấp hơn bản chính thức cùng số.
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => cmp_pre(&self.pre, &other.pre),
            }
        })
    }
}

impl PartialOrd for Version<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// So sánh pre-release theo SemVer: số so theo giá trị, số < chữ, chữ so theo ASCII, ngắn hơn
/// (khi phần đầu bằng nhau) thì thấp hơn.
fn cmp_pre(a: &[&str], b: &[&str]) -> Ordering {
    for (x, y) in a.iter().zip(b) {
        let ord = match (x.parse::<u64>(), y.parse::<u64>()) {
            (Ok(m), Ok(n)) => m.cmp(&n),
            (Ok(_), Err(_)) => Ordering::Less,
            (Err(_), Ok(_)) => Ordering::Greater,
            (Err(_), Err(_)) => x.cmp(y),
        };
        if ord != Ordering::Equal {
            return ord;
        }
    }
    a.len().cmp(&b.len())
}

/// `latest` mới hơn `current`? Phiên bản không đọc được → `false`.
pub fn is_newer(current: &str, latest: &str) -> bool {
    match (Version::parse(current), Version::parse(latest)) {
        (Some(c), Some(l)) => l > c,
        _ => false,
    }
}

/// Các trường cần của JSON "latest release" (GitHub REST).
#[derive(Deserialize)]
struct Release {
    tag_name: String,
    html_url: Option<String>,
    published_at: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
}

/// Đọc JSON "latest release"; `Some` chỉ khi là bản chính thức mới hơn `current`.
pub fn parse_latest(json: &str, current: &str) -> Result<Option<UpdateInfo>, UpdateError> {
    let r: Release = serde_json::from_str(json).map_err(|e| UpdateError::Parse(e.to_string()))?;
    if r.draft || r.prerelease || !is_newer(current, &r.tag_name) {
        return Ok(None);
    }
    let tag = r.tag_name.trim();
    let version = tag.strip_prefix(['v', 'V']).unwrap_or(tag).to_owned();
    // Chỉ nhận link về GitHub; còn lại dùng trang phát hành của kho.
    let url = r
        .html_url
        .filter(|u| u.starts_with("https://github.com/"))
        .unwrap_or_else(|| RELEASES_URL.to_owned());
    Ok(Some(UpdateInfo {
        version,
        url,
        published_at: r.published_at,
    }))
}

/// Hỏi GitHub bản phát hành mới nhất. `Ok(None)` = đang dùng bản mới nhất (hoặc kho chưa có
/// bản phát hành nào — GitHub trả 404).
pub async fn check_latest(current: &str) -> Result<Option<UpdateInfo>, UpdateError> {
    let client = reqwest::Client::builder()
        .timeout(TIMEOUT)
        .user_agent(format!("Nhan/{current}"))
        .build()
        .map_err(UpdateError::Network)?;
    let resp = client
        .get(LATEST_URL)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .send()
        .await
        .map_err(UpdateError::Network)?;
    let status = resp.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if status == reqwest::StatusCode::FORBIDDEN || status == reqwest::StatusCode::TOO_MANY_REQUESTS
    {
        return Err(UpdateError::RateLimited);
    }
    if !status.is_success() {
        return Err(UpdateError::Status(status.as_u16()));
    }
    let body = resp.text().await.map_err(UpdateError::Network)?;
    parse_latest(&body, current)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_is_not_newer() {
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("v0.1.0", "0.1.0"));
        assert!(!is_newer("0.1.0", "v0.1.0+build.5"));
    }

    #[test]
    fn newer_patch_minor_major() {
        assert!(is_newer("0.1.0", "0.1.1"));
        assert!(is_newer("0.1.9", "0.2.0"));
        assert!(is_newer("0.9.9", "1.0.0"));
        assert!(is_newer("1.2.3", "1.10.0"), "so theo số, không theo chữ");
    }

    #[test]
    fn older_is_not_newer() {
        assert!(!is_newer("0.2.0", "0.1.9"));
        assert!(!is_newer("1.0.0", "0.99.99"));
        assert!(!is_newer("0.1.1", "0.1.0"));
    }

    #[test]
    fn v_prefix() {
        assert!(is_newer("v0.1.0", "v0.1.1"));
        assert!(is_newer("0.1.0", "v0.2.0"));
        assert!(is_newer("v0.1.0", "0.2.0"));
        assert!(is_newer("0.1.0", " V0.1.1 "));
    }

    #[test]
    fn pre_release_ordering() {
        // Bản pre-release thấp hơn bản chính thức cùng số.
        assert!(is_newer("0.2.0-beta.1", "0.2.0"));
        assert!(!is_newer("0.2.0", "0.2.0-beta.1"));
        // Pre-release của bản cao hơn vẫn mới hơn bản cũ.
        assert!(is_newer("0.1.0", "0.2.0-rc.1"));
        // Giữa các pre-release.
        assert!(is_newer("0.2.0-alpha", "0.2.0-beta"));
        assert!(is_newer("0.2.0-beta.2", "0.2.0-beta.11"));
        assert!(is_newer("0.2.0-beta", "0.2.0-beta.1"));
        assert!(is_newer("0.2.0-1", "0.2.0-alpha"));
        assert!(!is_newer("0.2.0-rc.1", "0.2.0-rc.1"));
    }

    #[test]
    fn garbage_is_never_newer() {
        for bad in [
            "",
            "v",
            "latest",
            "1",
            "1.2",
            "1.2.3.4",
            "1.x.0",
            "1..0",
            "-1.0.0",
            "1.0.0-",
            "1.0.0-be..ta",
            "1.0.0-bê",
            "99999999999999999999999.0.0",
        ] {
            assert!(!is_newer("0.1.0", bad), "{bad:?}");
            assert!(!is_newer(bad, "9.9.9"), "{bad:?}");
        }
    }

    fn release(tag: &str, draft: bool, prerelease: bool) -> String {
        format!(
            r#"{{
                "url": "https://api.github.com/repos/nguyenvoanhduy/nhan/releases/1",
                "html_url": "https://github.com/nguyenvoanhduy/nhan/releases/tag/{tag}",
                "id": 1,
                "tag_name": "{tag}",
                "name": "Nhắn {tag}",
                "draft": {draft},
                "prerelease": {prerelease},
                "created_at": "2026-12-01T08:00:00Z",
                "published_at": "2026-12-01T09:00:00Z",
                "assets": [{{"name": "Nhan_setup.exe", "size": 10485760}}],
                "body": "Ghi chú phát hành"
            }}"#
        )
    }

    #[test]
    fn parse_newer_release() {
        let got = parse_latest(&release("v0.2.0", false, false), "0.1.0").unwrap();
        assert_eq!(
            got,
            Some(UpdateInfo {
                version: "0.2.0".into(),
                url: "https://github.com/nguyenvoanhduy/nhan/releases/tag/v0.2.0".into(),
                published_at: Some("2026-12-01T09:00:00Z".into()),
            })
        );
    }

    #[test]
    fn parse_same_or_older_release() {
        assert_eq!(
            parse_latest(&release("v0.1.0", false, false), "0.1.0").unwrap(),
            None
        );
        assert_eq!(
            parse_latest(&release("v0.0.9", false, false), "0.1.0").unwrap(),
            None
        );
    }

    #[test]
    fn parse_ignores_draft_and_prerelease() {
        assert_eq!(
            parse_latest(&release("v0.3.0", true, false), "0.1.0").unwrap(),
            None
        );
        assert_eq!(
            parse_latest(&release("v0.3.0-beta.1", false, true), "0.1.0").unwrap(),
            None
        );
    }

    #[test]
    fn parse_minimal_and_odd_fields() {
        // Thiếu draft/prerelease/published_at; link lạ → trang phát hành của kho.
        let json = r#"{"tag_name": "1.0.0", "html_url": "http://example.com/x"}"#;
        let got = parse_latest(json, "0.1.0").unwrap().unwrap();
        assert_eq!(got.version, "1.0.0");
        assert_eq!(got.url, RELEASES_URL);
        assert_eq!(got.published_at, None);
        // Thẻ không phải phiên bản → không báo.
        let json = r#"{"tag_name": "nightly", "html_url": null}"#;
        assert_eq!(parse_latest(json, "0.1.0").unwrap(), None);
    }

    #[test]
    fn parse_rejects_bad_json() {
        assert!(matches!(
            parse_latest("not json", "0.1.0"),
            Err(UpdateError::Parse(_))
        ));
        assert!(matches!(
            parse_latest(r#"{"message": "Not Found"}"#, "0.1.0"),
            Err(UpdateError::Parse(_))
        ));
    }
}
