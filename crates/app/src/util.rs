//! Tiện ích nhỏ dùng chung: hẹn giờ, múi giờ, base64, bỏ dấu tiếng Việt.
//!
//! Hẹn giờ và múi giờ đi qua `document::eval` (JS) để chạy giống nhau trên web và desktop
//! (webview) mà không cần thêm phụ thuộc.

use std::cell::Cell;

use dioxus::prelude::*;
use shared::Timestamp;
use time::{OffsetDateTime, UtcOffset};

thread_local! {
    /// Độ lệch múi giờ máy (phút). Mặc định giờ Việt Nam cho tới khi đọc được từ trình duyệt.
    static TZ_MINUTES: Cell<i32> = const { Cell::new(7 * 60) };
}

/// Chờ `ms` mili giây (setTimeout). Phải gọi trong một task của Dioxus.
pub async fn sleep(ms: u32) {
    let _ = document::eval(&format!(
        "await new Promise(r => setTimeout(r, {ms})); return true;"
    ))
    .await;
}

/// Đọc múi giờ + bề rộng cửa sổ từ trình duyệt/webview. Trả về bề rộng (px).
pub async fn init_env() -> f64 {
    let tz = document::eval("return -new Date().getTimezoneOffset();")
        .join::<i32>()
        .await;
    if let Ok(min) = tz {
        TZ_MINUTES.with(|c| c.set(min));
    }
    document::eval("return window.innerWidth;")
        .join::<f64>()
        .await
        .unwrap_or(1440.0)
}

/// Cửa sổ ứng dụng đang được focus (và hiện, không ẩn xuống khay)?
pub async fn window_focused() -> bool {
    #[cfg(feature = "desktop")]
    {
        let w = dioxus::desktop::window();
        w.is_visible() && w.is_focused()
    }
    #[cfg(not(feature = "desktop"))]
    {
        document::eval("return document.hasFocus() && document.visibilityState === 'visible';")
            .join::<bool>()
            .await
            .unwrap_or(true)
    }
}

pub fn now() -> Timestamp {
    OffsetDateTime::now_utc()
}

/// Đổi sang giờ địa phương.
pub fn local(ts: Timestamp) -> OffsetDateTime {
    let secs = TZ_MINUTES.with(Cell::get) * 60;
    let offset = UtcOffset::from_whole_seconds(secs).unwrap_or(UtcOffset::UTC);
    ts.to_offset(offset)
}

/// Mili giây Unix (để so thời gian, vd. throttle "đang soạn tin").
pub fn now_ms() -> i64 {
    (now().unix_timestamp_nanos() / 1_000_000) as i64
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn base64(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(B64[(n >> 18) as usize & 63] as char);
        out.push(B64[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            B64[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            B64[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

pub fn png_data_url(png: &[u8]) -> String {
    format!("data:image/png;base64,{}", base64(png))
}

const FOLD: [(&str, char); 7] = [
    ("àáảãạăằắẳẵặâầấẩẫậ", 'a'),
    ("èéẻẽẹêềếểễệ", 'e'),
    ("ìíỉĩị", 'i'),
    ("òóỏõọôồốổỗộơờớởỡợ", 'o'),
    ("ùúủũụưừứửữự", 'u'),
    ("ỳýỷỹỵ", 'y'),
    ("đ", 'd'),
];

/// Chữ thường + bỏ dấu tiếng Việt, để tìm kiếm không phân biệt dấu.
pub fn fold(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .map(|c| {
            if c.is_ascii() {
                return c;
            }
            FOLD.iter()
                .find(|(set, _)| set.contains(c))
                .map_or(c, |(_, base)| *base)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_rfc4648() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn fold_strips_vietnamese_marks() {
        assert_eq!(fold("Nhóm Dự Án Đẹp"), "nhom du an dep");
    }
}

/// Nhật ký chẩn đoán (chỉ bản desktop): `%LOCALAPPDATA%\Nhan\logs\app.log`.
/// Chỉ ghi sự kiện vòng đời / lỗi — KHÔNG ghi nội dung tin, cookie, khoá.
pub fn app_log(msg: &str) {
    #[cfg(feature = "desktop")]
    {
        use std::io::Write;
        let Some(base) = std::env::var_os("LOCALAPPDATA") else {
            return;
        };
        let dir = std::path::PathBuf::from(base).join("Nhan").join("logs");
        if std::fs::create_dir_all(&dir).is_err() {
            return;
        }
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("app.log"))
        {
            let _ = writeln!(f, "{} {msg}", now_ms());
        }
    }
    #[cfg(not(feature = "desktop"))]
    let _ = msg;
}
