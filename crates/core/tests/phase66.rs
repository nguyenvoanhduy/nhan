//! Phase 6.6: tin nhận được của album / video / tin thoại map đúng.
//! Dữ liệu giả; hình dạng tin nhận **đoán** theo các trường zca-js gửi đi (ghi chú ở từng test).

use nhan_core::mapping::{content_from_raw, preview_text};
use nhan_core::model::Content;
use serde_json::json;

#[test]
fn album_photo_is_plain_image() {
    // Đoán: ảnh trong album vẫn là `chat.photo`, `params` mang thêm groupLayoutId/idInGroup…
    // `content_from_raw` chỉ dựng ảnh; id album gắn ở `message_from_raw` (Phase 6.7, xem phase67.rs).
    let c = json!({
        "title": "", "href": "https://img.example.invalid/a.jpg",
        "thumb": "https://img.example.invalid/a_t.jpg",
        "params": "{\"width\":640,\"height\":480,\"groupLayoutId\":\"1700000000000\",\"idInGroup\":1,\"totalItemInGroup\":3}"
    });
    assert_eq!(
        content_from_raw("chat.photo", &c),
        Content::Image {
            group_layout_id: None,
            url: "https://img.example.invalid/a.jpg".into(),
            thumb_url: Some("https://img.example.invalid/a_t.jpg".into()),
            width: Some(640),
            height: Some(480),
            caption: None,
        }
    );
}

#[test]
fn photo_caption() {
    let c = json!({"title": "@Lan xem nè", "href": "https://img.example.invalid/b.jpg"});
    let got = content_from_raw("chat.photo", &c);
    assert!(matches!(&got, Content::Image { caption: Some(t), .. } if t == "@Lan xem nè"));
}

#[test]
fn video_message() {
    // `params.duration` (ms) như tin video đã có; dự phòng `duration` ở gốc (msgInfo của sendVideo).
    let c = json!({
        "title": "phim", "href": "https://v.example.invalid/x.mp4",
        "thumb": "https://v.example.invalid/x.jpg",
        "params": "{\"duration\":5500,\"video_width\":720,\"video_height\":1280}"
    });
    let got = content_from_raw("chat.video.msg", &c);
    assert_eq!(
        got,
        Content::Video {
            // Phase 6.7: cỡ khung hình đọc từ `params.video_width/video_height` (đoán).
            height: Some(1280),
            width: Some(720),
            url: "https://v.example.invalid/x.mp4".into(),
            thumb_url: Some("https://v.example.invalid/x.jpg".into()),
            duration_ms: Some(5500),
            caption: Some("phim".into()),
        }
    );
    assert_eq!(preview_text(&got), "[Video]");
    let c = json!({"videoUrl": "x", "href": "https://v.example.invalid/y.mp4", "duration": 1200});
    assert!(matches!(
        content_from_raw("chat.video.msg", &c),
        Content::Video {
            duration_ms: Some(1200),
            ..
        }
    ));
}

#[test]
fn voice_message() {
    let c = json!({
        "href": "https://f.example.invalid/a.m4a",
        "params": "{\"duration\":3000}"
    });
    assert_eq!(
        content_from_raw("chat.voice", &c),
        Content::Voice {
            url: "https://f.example.invalid/a.m4a".into(),
            duration_ms: Some(3000),
        }
    );
    // Chỉ có m4aUrl trong params (như msgInfo của sendVoice).
    let c = json!({"params": {"m4aUrl": "https://f.example.invalid/b.m4a"}});
    assert!(matches!(
        content_from_raw("chat.voice", &c),
        Content::Voice { url, duration_ms: None } if url == "https://f.example.invalid/b.m4a"
    ));
}
