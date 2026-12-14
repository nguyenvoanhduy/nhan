//! Đọc thông tin video trước khi gửi (Phase 6.6): thời lượng, kích thước, ảnh JPEG khung hình đầu.
//!
//! Bytes của video đang ở Rust (đọc bằng `FileData::read_bytes`), nên chuyển sang JS theo từng
//! khúc base64 (`Eval::send`) → `Blob` → `URL.createObjectURL` → thẻ `<video>` ẩn đọc
//! `duration`/`videoWidth`/`videoHeight` → vẽ khung đầu lên `<canvas>` → JPEG base64 trả về Rust.
//! Video do `MediaRecorder` ghi (WebM) không có thời lượng trong header (`duration = Infinity`):
//! tua tới cuối để trình duyệt tính ra rồi tua lại đầu.

use dioxus::prelude::*;
use shared::model::OutgoingFile;

use crate::util::{base64, base64_decode, data_url};

/// Mỗi khúc gửi sang JS (byte, trước base64).
const CHUNK: usize = 1024 * 1024;
/// Cạnh dài nhất của ảnh thumbnail.
const THUMB_MAX: u32 = 720;
/// Quá thời gian này (ms) mà trình duyệt chưa đọc được video thì bỏ.
const PROBE_TIMEOUT_MS: u32 = 20_000;

/// Thông tin video đã đọc được.
#[derive(Clone, PartialEq, Debug)]
pub struct VideoInfo {
    /// Ảnh JPEG khung hình đầu.
    pub thumb: Vec<u8>,
    /// `data:` URL của `thumb` (xem trước trong khay).
    pub thumb_url: String,
    pub duration_ms: u64,
    pub width: u32,
    pub height: u32,
}

impl VideoInfo {
    pub fn thumb_file(&self, video_name: &str) -> OutgoingFile {
        let stem = video_name
            .rsplit_once('.')
            .map_or(video_name, |(s, _)| s)
            .to_string();
        OutgoingFile {
            name: format!("{stem}.jpg"),
            bytes: self.thumb.clone(),
            mime: Some("image/jpeg".into()),
        }
    }
}

/// Video gửi được dạng tin video (mp4 / mov / webm)?
pub fn is_video(f: &OutgoingFile) -> bool {
    let ext = f
        .name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    match f.mime.as_deref() {
        Some(m) if m.starts_with("video/") => {
            matches!(m, "video/mp4" | "video/quicktime" | "video/webm")
                || matches!(ext.as_str(), "mp4" | "mov" | "webm" | "m4v")
        }
        _ => matches!(ext.as_str(), "mp4" | "mov" | "webm" | "m4v"),
    }
}

/// MIME đưa cho trình duyệt khi đọc thử: `.mov` (thường là H.264) đọc như mp4 — Chromium/WebView2
/// không nhận "video/quicktime".
fn probe_mime(f: &OutgoingFile) -> &'static str {
    let webm =
        f.mime.as_deref() == Some("video/webm") || f.name.to_ascii_lowercase().ends_with(".webm");
    if webm { "video/webm" } else { "video/mp4" }
}

/// Đọc thông tin video; `None` nếu trình duyệt không mở được (định dạng lạ, hỏng...).
pub async fn probe(file: &OutgoingFile) -> Option<VideoInfo> {
    let js = format!(
        r#"
const parts = [];
while (true) {{
  const m = await dioxus.recv();
  if (m === null) break;
  const s = atob(m);
  const b = new Uint8Array(s.length);
  for (let i = 0; i < s.length; i++) b[i] = s.charCodeAt(i);
  parts.push(b);
}}
const url = URL.createObjectURL(new Blob(parts, {{ type: "{mime}" }}));
const v = document.createElement("video");
v.muted = true; v.playsInline = true; v.preload = "auto";
const once = (ev) => new Promise((ok) => v.addEventListener(ev, ok, {{ once: true }}));
const timeout = (ms) => new Promise((_, no) => setTimeout(() => no("timeout"), ms));
try {{
  v.src = url;
  await Promise.race([once("loadeddata"), timeout({PROBE_TIMEOUT_MS}),
    new Promise((_, no) => v.addEventListener("error", () => no("error"), {{ once: true }}))]);
  let d = v.duration;
  if (!isFinite(d) || d <= 0) {{
    const changed = once("durationchange");
    v.currentTime = 1e9;
    await Promise.race([changed, timeout(5000)]);
    d = v.duration;
  }}
  const seeked = once("seeked");
  v.currentTime = Math.min(0.05, isFinite(d) ? d / 2 : 0);
  await Promise.race([seeked, timeout(5000)]);
  const w = v.videoWidth, h = v.videoHeight;
  if (!w || !h) throw "no-size";
  const k = Math.min(1, {THUMB_MAX} / Math.max(w, h));
  const c = document.createElement("canvas");
  c.width = Math.max(1, Math.round(w * k)); c.height = Math.max(1, Math.round(h * k));
  c.getContext("2d").drawImage(v, 0, 0, c.width, c.height);
  const jpeg = c.toDataURL("image/jpeg", 0.82).split(",")[1] || "";
  return [Math.round((isFinite(d) ? d : 0) * 1000), w, h, jpeg];
}} catch (e) {{
  return null;
}} finally {{
  v.removeAttribute("src"); v.load();
  URL.revokeObjectURL(url);
}}
"#,
        mime = probe_mime(file),
    );
    let eval = document::eval(&js);
    for chunk in file.bytes.chunks(CHUNK) {
        eval.send(base64(chunk)).ok()?;
    }
    eval.send(Option::<String>::None).ok()?;
    let (duration_ms, width, height, jpeg) = eval
        .join::<Option<(u64, u32, u32, String)>>()
        .await
        .ok()??;
    let thumb = base64_decode(&jpeg).filter(|b| !b.is_empty())?;
    Some(VideoInfo {
        thumb_url: data_url("image/jpeg", &thumb),
        thumb,
        duration_ms,
        width,
        height,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(name: &str, mime: Option<&str>) -> OutgoingFile {
        OutgoingFile {
            name: name.into(),
            bytes: Vec::new(),
            mime: mime.map(Into::into),
        }
    }

    #[test]
    fn video_detection() {
        assert!(is_video(&f("clip.mp4", None)));
        assert!(is_video(&f("IMG_0001.MOV", Some("video/quicktime"))));
        assert!(is_video(&f("rec.webm", Some("video/webm"))));
        assert!(!is_video(&f("phim.avi", Some("video/x-msvideo"))));
        assert!(!is_video(&f("anh.png", Some("image/png"))));
        assert_eq!(
            probe_mime(&f("a.MOV", Some("video/quicktime"))),
            "video/mp4"
        );
        assert_eq!(probe_mime(&f("a.webm", None)), "video/webm");
        let info = VideoInfo {
            thumb: vec![1],
            thumb_url: String::new(),
            duration_ms: 1,
            width: 1,
            height: 1,
        };
        assert_eq!(info.thumb_file("chuyen di.mp4").name, "chuyen di.jpg");
    }
}
