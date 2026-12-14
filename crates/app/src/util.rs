//! Tiện ích nhỏ dùng chung: hẹn giờ, múi giờ, base64 (mã hoá/giải mã), MIME, kích thước ảnh,
//! chuỗi JS an toàn, bỏ dấu tiếng Việt.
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

/// Độ lệch múi giờ của máy.
pub fn local_offset() -> UtcOffset {
    let secs = TZ_MINUTES.with(Cell::get) * 60;
    UtcOffset::from_whole_seconds(secs).unwrap_or(UtcOffset::UTC)
}

/// Đổi sang giờ địa phương.
pub fn local(ts: Timestamp) -> OffsetDateTime {
    ts.to_offset(local_offset())
}

/// Đọc giá trị của ô `datetime-local` ("YYYY-MM-DDTHH:MM", giờ địa phương) thành mốc thời gian.
pub fn parse_local_datetime(s: &str) -> Option<Timestamp> {
    let (date, time) = s.trim().split_once('T')?;
    let mut d = date.split('-').map(str::parse::<i32>);
    let (y, m, day) = (d.next()?.ok()?, d.next()?.ok()?, d.next()?.ok()?);
    let mut t = time.split(':').map(str::parse::<u8>);
    let (h, min) = (t.next()?.ok()?, t.next()?.ok()?);
    let month = time::Month::try_from(u8::try_from(m).ok()?).ok()?;
    let date = time::Date::from_calendar_date(y, month, u8::try_from(day).ok()?).ok()?;
    let clock = time::Time::from_hms(h, min, 0).ok()?;
    Some(time::PrimitiveDateTime::new(date, clock).assume_offset(local_offset()))
}

/// Chép chữ vào clipboard (qua JS).
pub fn copy_text(text: &str) {
    let _ = document::eval(&format!(
        "navigator.clipboard?.writeText({}).catch(() => {{}});",
        js_str(text)
    ));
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
    data_url("image/png", png)
}

/// `data:` URL từ bytes (xem trước ảnh / tệp ngay trên máy, không cần mạng).
pub fn data_url(mime: &str, bytes: &[u8]) -> String {
    format!("data:{mime};base64,{}", base64(bytes))
}

/// Giải mã base64 chuẩn (RFC 4648, có/không `=`; bỏ qua khoảng trắng). `None` nếu sai định dạng.
pub fn base64_decode(s: &str) -> Option<Vec<u8>> {
    fn val(c: u8) -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        } as u32)
    }
    let clean: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let body = match clean.iter().position(|&b| b == b'=') {
        Some(i) if clean[i..].iter().all(|&b| b == b'=') && clean.len() - i <= 2 => &clean[..i],
        Some(_) => return None,
        None => &clean[..],
    };
    if body.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(body.len() / 4 * 3 + 2);
    for chunk in body.chunks(4) {
        let mut n = 0u32;
        for (i, &c) in chunk.iter().enumerate() {
            n |= val(c)? << (18 - 6 * i);
        }
        out.push((n >> 16) as u8);
        if chunk.len() > 2 {
            out.push((n >> 8) as u8);
        }
        if chunk.len() > 3 {
            out.push(n as u8);
        }
    }
    Some(out)
}

/// Chuỗi JS an toàn (JSON string literal) để chèn vào mã `document::eval`.
pub fn js_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '<' => out.push_str("\\u003c"),
            c if (c as u32) < 0x20 || c == '\u{2028}' || c == '\u{2029}' => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Đoán MIME theo đuôi tên tệp (cho xem trước / khi trình duyệt không báo).
pub fn guess_mime(name: &str) -> Option<&'static str> {
    let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "svg" => "image/svg+xml",
        "mp4" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "m4v" => "video/mp4",
        "mp3" => "audio/mpeg",
        "m4a" | "aac" => "audio/mp4",
        "wav" => "audio/wav",
        "ogg" | "opus" => "audio/ogg",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        "txt" => "text/plain",
        "csv" => "text/csv",
        "json" => "application/json",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "ppt" => "application/vnd.ms-powerpoint",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        _ => return None,
    })
}

/// Kích thước (rộng, cao) của ảnh PNG / GIF / JPEG / WebP đọc từ phần đầu tệp.
pub fn image_size(b: &[u8]) -> Option<(u32, u32)> {
    let be16 = |i: usize| Some(u32::from(u16::from_be_bytes([*b.get(i)?, *b.get(i + 1)?])));
    let le16 = |i: usize| Some(u32::from(u16::from_le_bytes([*b.get(i)?, *b.get(i + 1)?])));
    let be32 = |i: usize| Some(u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?));
    let le24 = |i: usize| Some(u32::from(*b.get(i)?) | le16(i + 1)? << 8);
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some((be32(16)?, be32(20)?));
    }
    if b.starts_with(b"GIF8") {
        return Some((le16(6)?, le16(8)?));
    }
    if b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP") {
        return match b.get(12..16)? {
            b"VP8X" => Some((le24(24)? + 1, le24(27)? + 1)),
            b"VP8 " => Some((le16(26)? & 0x3fff, le16(28)? & 0x3fff)),
            b"VP8L" => {
                let n = u32::from_le_bytes(b.get(21..25)?.try_into().ok()?);
                Some(((n & 0x3fff) + 1, ((n >> 14) & 0x3fff) + 1))
            }
            _ => None,
        };
    }
    if b.starts_with(&[0xff, 0xd8]) {
        // Duyệt các segment tới SOFn.
        let mut i = 2;
        while i + 9 < b.len() {
            if b[i] != 0xff {
                return None;
            }
            let marker = b[i + 1];
            if marker == 0xff {
                i += 1;
                continue;
            }
            let len = be16(i + 2)? as usize;
            let sof = matches!(marker, 0xc0..=0xcf) && !matches!(marker, 0xc4 | 0xc8 | 0xcc);
            if sof {
                return Some((be16(i + 7)?, be16(i + 5)?));
            }
            i += 2 + len;
        }
    }
    None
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
    fn base64_roundtrip() {
        for data in [&b""[..], b"f", b"fo", b"foo", b"foob", b"fooba", b"foobar"] {
            assert_eq!(base64_decode(&base64(data)).as_deref(), Some(data));
        }
        let all: Vec<u8> = (0..=255).collect();
        assert_eq!(base64_decode(&base64(&all)), Some(all));
        assert_eq!(base64_decode("Zm9v\nYmFy"), Some(b"foobar".to_vec()));
        assert_eq!(base64_decode("Zg"), Some(b"f".to_vec()));
        assert_eq!(base64_decode("Z"), None);
        assert_eq!(base64_decode("Zm9v!"), None);
        assert_eq!(base64_decode("Zg==Zg=="), None);
    }

    #[test]
    fn parses_datetime_local() {
        let ts = parse_local_datetime("2026-12-18T20:30").expect("hợp lệ");
        let l = local(ts);
        assert_eq!((l.year(), u8::from(l.month()), l.day()), (2026, 12, 18));
        assert_eq!((l.hour(), l.minute()), (20, 30));
        assert!(parse_local_datetime("2026-13-01T10:00").is_none());
        assert!(parse_local_datetime("").is_none());
    }

    #[test]
    fn js_str_escapes() {
        assert_eq!(js_str("a\"b\\c\n</script>"), r#""a\"b\\c\n\u003c/script>""#);
    }

    #[test]
    fn mime_and_image_size() {
        assert_eq!(guess_mime("Anh.JPG"), Some("image/jpeg"));
        assert_eq!(guess_mime("baocao.pdf"), Some("application/pdf"));
        assert_eq!(guess_mime("noext"), None);
        // PNG 1×1 tối thiểu.
        let png = base64_decode(
            "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==",
        )
        .expect("base64");
        assert_eq!(image_size(&png), Some((1, 1)));
        let gif = b"GIF89a\x20\x00\x10\x00rest";
        assert_eq!(image_size(gif), Some((32, 16)));
        // JPEG: SOI, APP0 (len 4), SOF0 cao 600 rộng 800.
        let jpeg = [
            0xff, 0xd8, 0xff, 0xe0, 0x00, 0x04, 0x00, 0x00, 0xff, 0xc0, 0x00, 0x11, 0x08, 0x02,
            0x58, 0x03, 0x20, 0x03, 0x01, 0x22, 0x00,
        ];
        assert_eq!(image_size(&jpeg), Some((800, 600)));
        assert_eq!(image_size(b"not an image"), None);
    }

    #[test]
    fn fold_strips_vietnamese_marks() {
        assert_eq!(fold("Nhóm Dự Án Đẹp"), "nhom du an dep");
    }
}
