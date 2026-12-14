//! Media trên máy: nguồn hiển thị ảnh qua cache (`Backend::media_src`), "Lưu về máy"
//! (`save_media`) kèm thông báo "Mở thư mục" (`reveal_path`).

use dioxus::html::FileData;
use shared::model::{Content, Message, OutgoingFile, SendStatus};

use super::state::{ToastAction, Ui};
use crate::backend::SharedBackend;
use crate::util::local;

/// Nguồn hiển thị cho ảnh / ảnh nhỏ của video: bản trong cache nếu đã có. Chỉ hỏi backend với
/// URL mạng (`data:` / rỗng giữ nguyên). Component gọi hàm này nên đọc `ui.media_rev` để vẽ lại
/// khi có `AppEvent::MediaCached`.
pub fn media_src(backend: &SharedBackend, url: &str) -> String {
    if url.starts_with("http://") || url.starts_with("https://") {
        backend.media_src(url)
    } else {
        url.to_string()
    }
}

/// Tên tệp cuối của một đường dẫn (Windows hoặc Unix).
pub fn file_name_of(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Đuôi tệp theo MIME của `data:` URL.
fn ext_of_mime(mime: &str) -> &'static str {
    match mime {
        "image/png" => "png",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/svg+xml" => "svg",
        "video/mp4" => "mp4",
        "video/webm" => "webm",
        "audio/mp4" | "audio/aac" | "audio/x-m4a" => "m4a",
        "audio/webm" => "webm",
        "audio/ogg" => "ogg",
        "audio/wav" => "wav",
        _ => "jpg",
    }
}

/// Tên tệp khi lưu ảnh/video: lấy từ URL nếu có đuôi, không thì `<stem>.<ext>`.
pub fn media_file_name(url: &str, stem: &str, default_ext: &str) -> String {
    if let Some(rest) = url.strip_prefix("data:") {
        let mime = rest.split([';', ',']).next().unwrap_or("");
        return format!("{stem}.{}", ext_of_mime(mime));
    }
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let path = path.split_once("://").map_or(path, |(_, p)| p);
    let last = path.rsplit('/').next().unwrap_or("");
    match last.rsplit_once('.') {
        Some((s, ext)) if !s.is_empty() && (1..=5).contains(&ext.len()) && path.contains('/') => {
            last.to_string()
        }
        _ => format!("{stem}.{default_ext}"),
    }
}

/// Tệp lưu được của một tin (ảnh, GIF, video, tệp): `(url, tên tệp)`.
pub fn saveable(m: &Message) -> Option<(String, String)> {
    if m.recalled || m.status != SendStatus::Sent {
        return None;
    }
    let t = local(m.sent_at);
    let stem = format!(
        "Nhan_{}{:02}{:02}_{:02}{:02}{:02}",
        t.year(),
        u8::from(t.month()),
        t.day(),
        t.hour(),
        t.minute(),
        t.second()
    );
    let (url, name) = match &m.content {
        Content::Image { url, .. } => (url.clone(), media_file_name(url, &stem, "jpg")),
        Content::Gif { url, .. } => (url.clone(), media_file_name(url, &stem, "gif")),
        Content::Video { url, .. } => (url.clone(), media_file_name(url, &stem, "mp4")),
        Content::Voice { url, .. } => (url.clone(), media_file_name(url, &stem, "m4a")),
        Content::File { url, name, .. } => (url.clone(), name.clone()),
        _ => return None,
    };
    (!url.is_empty()).then_some((url, name))
}

/// Ảnh đại diện tối đa (giới hạn của Zalo).
const MAX_AVATAR_BYTES: u64 = 10 * 1024 * 1024;

/// Đọc ảnh JPEG/PNG đầu tiên người dùng chọn làm ảnh đại diện (lỗi là câu tiếng Việt).
pub async fn read_avatar(files: Vec<FileData>) -> Result<OutgoingFile, String> {
    let f = files
        .into_iter()
        .next()
        .ok_or_else(|| "Chưa chọn ảnh".to_string())?;
    let name = f.name();
    let mime = f
        .content_type()
        .filter(|m| !m.trim().is_empty())
        .or_else(|| crate::util::guess_mime(&name).map(str::to_string));
    if !matches!(mime.as_deref(), Some("image/jpeg" | "image/png")) {
        return Err("Chỉ dùng được ảnh JPEG hoặc PNG".into());
    }
    if f.size() > MAX_AVATAR_BYTES {
        return Err("Ảnh lớn hơn 10 MB".into());
    }
    let bytes = f
        .read_bytes()
        .await
        .map_err(|_| format!("Không đọc được “{name}”"))?;
    Ok(OutgoingFile {
        name,
        bytes: bytes.to_vec(),
        mime,
    })
}

/// Bấm vào ô chọn tệp ẩn `input_id` (mở hộp thoại chọn tệp).
pub fn open_picker(input_id: &str) {
    let _ = dioxus::prelude::document::eval(&format!(
        "document.getElementById({})?.click();",
        crate::util::js_str(input_id)
    ));
}

/// Đặt lại ô chọn tệp (chọn lại cùng tệp vẫn nhận).
pub fn reset_picker(input_id: &str) {
    let _ = dioxus::prelude::document::eval(&format!(
        "const el = document.getElementById({}); if (el) el.value = '';",
        crate::util::js_str(input_id)
    ));
}

/// Lưu `url` về thư mục Tải về → "Đã lưu vào <tên tệp>" + nút "Mở thư mục".
pub fn save_to_disk(backend: SharedBackend, ui: Ui, url: String, name: String) {
    ui.spawn_app(async move {
        match backend.save_media(&url, &name).await {
            Ok(path) => ui.notice_action(
                format!("Đã lưu vào {}", file_name_of(&path)),
                ToastAction::Reveal(path),
            ),
            Err(e) => ui.toast(format!("Không lưu được tệp: {e}")),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_from_urls() {
        assert_eq!(
            media_file_name(
                "https://cdn.example.com/a/b/anh-goc.jpg?x=1",
                "Nhan_1",
                "jpg"
            ),
            "anh-goc.jpg"
        );
        assert_eq!(
            media_file_name("https://cdn.example.com/a/b/xyz", "Nhan_1", "jpg"),
            "Nhan_1.jpg"
        );
        assert_eq!(
            media_file_name("data:image/png;base64,AAAA", "Nhan_2", "jpg"),
            "Nhan_2.png"
        );
        assert_eq!(media_file_name("https://example.com", "N", "mp4"), "N.mp4");
        assert_eq!(
            file_name_of("C:\\Users\\a\\Downloads\\x (1).pdf"),
            "x (1).pdf"
        );
        assert_eq!(file_name_of("/home/a/Downloads/y.png"), "y.png");
    }
}
