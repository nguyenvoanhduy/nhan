//! Đính kèm ảnh/tệp/video: chọn tệp, kéo-thả, dán ảnh → khay xem trước → gửi.
//!
//! Gửi một lượt (`Batch`): ảnh JPEG/PNG/WebP → `Backend::send_media` (≥ 2 ảnh = album, chữ đang
//! soạn thành chú thích kèm @nhắc tên), video mp4/mov/webm → `send_video` (UI tự đọc thời lượng,
//! kích thước, ảnh khung đầu — `video.rs`; đọc không được thì gửi như tệp), còn lại → `send_files`.
//!
//! Đường đi của bytes:
//! - Chọn tệp / kéo-thả: sự kiện của Dioxus (`FileData::read_bytes`). Bản web đọc `File` của
//!   trình duyệt; bản desktop đọc thẳng từ đĩa (Dioxus mở hộp thoại chọn tệp gốc và chuyển
//!   sự kiện thả tệp của Windows thành đường dẫn) — không đi qua JS, không phình base64.
//! - Dán ảnh (Ctrl+V): Dioxus không đưa tệp trong clipboard vào sự kiện, nên một listener JS
//!   đọc `clipboardData.files` bằng `FileReader` → base64 → `dioxus.send` → Rust giải mã
//!   (`util::base64_decode`).

use std::sync::atomic::{AtomicU64, Ordering};

use dioxus::html::FileData;
use dioxus::prelude::*;
use shared::model::{Mention, OutgoingFile, ThreadKind};

use super::video::{self, VideoInfo, is_video};
use crate::backend::SharedBackend;
use crate::icons::{I, Icon};
use crate::ui::format::{duration, file_ext, file_size};
use crate::ui::state::Ui;
use crate::util::{base64_decode, data_url, guess_mime};

/// Giới hạn mỗi tệp (Zalo giới hạn tuỳ loại; RealBackend kiểm tra lại).
pub const MAX_FILE_BYTES: u64 = 100 * 1024 * 1024;
/// Số tệp tối đa trong một lượt gửi.
pub const MAX_ATTACH: usize = 20;
/// Ảnh lớn hơn thế này không dựng ảnh xem trước (tránh `data:` URL quá nặng).
const MAX_PREVIEW_BYTES: usize = 20 * 1024 * 1024;

static NEXT_KEY: AtomicU64 = AtomicU64::new(1);

/// Trạng thái đọc thông tin một video trong khay.
#[derive(Clone, PartialEq, Debug)]
pub enum VideoProbe {
    Pending,
    Ready(VideoInfo),
    /// Trình duyệt không đọc được → gửi như tệp thường.
    Failed,
}

/// Một tệp đang chờ gửi trong khay.
#[derive(Clone, PartialEq, Debug)]
pub struct Attachment {
    pub key: u64,
    pub file: OutgoingFile,
    /// `data:` URL xem trước (ảnh không quá lớn; video: ảnh khung đầu khi đã đọc xong).
    pub preview: Option<String>,
    /// `Some` nếu là video (mp4/mov/webm).
    pub video: Option<VideoProbe>,
}

impl Attachment {
    pub fn new(name: String, bytes: Vec<u8>, mime: Option<String>) -> Self {
        let mime = mime
            .filter(|m| !m.trim().is_empty())
            .or_else(|| guess_mime(&name).map(str::to_string));
        let file = OutgoingFile { name, bytes, mime };
        let preview = (file.is_image() && file.bytes.len() <= MAX_PREVIEW_BYTES).then(|| {
            let mime = file.mime.as_deref().unwrap_or("image/png");
            data_url(mime, &file.bytes)
        });
        let video = is_video(&file).then_some(VideoProbe::Pending);
        Self {
            key: NEXT_KEY.fetch_add(1, Ordering::Relaxed),
            file,
            preview,
            video,
        }
    }
}

/// Ảnh gửi kiểu ảnh/album (`send_media`): JPEG, PNG, WebP. GIF, BMP, SVG… gửi như tệp.
pub fn is_photo(f: &OutgoingFile) -> bool {
    let mime = f
        .mime
        .clone()
        .or_else(|| guess_mime(&f.name).map(str::to_string))
        .unwrap_or_default();
    matches!(mime.as_str(), "image/jpeg" | "image/png" | "image/webp")
}

/// Chữ đang soạn sẽ thành chú thích của các tệp trong khay không (xem `Batch::takes_caption`)?
pub fn takes_caption(items: &[Attachment]) -> bool {
    let photos = items
        .iter()
        .filter(|a| a.video.is_none() && is_photo(&a.file))
        .count();
    let videos = items
        .iter()
        .filter(|a| matches!(a.video, Some(VideoProbe::Ready(_))))
        .count();
    photos > 0 || (videos == 1 && items.len() == 1)
}

/// Một lượt gửi đã chia theo cách gửi.
#[derive(Default, Debug, PartialEq)]
pub struct Batch {
    pub images: Vec<OutgoingFile>,
    pub videos: Vec<(OutgoingFile, VideoInfo)>,
    pub files: Vec<OutgoingFile>,
}

impl Batch {
    /// Chia các tệp trong khay. Video chưa đọc xong / đọc lỗi gửi như tệp.
    pub fn split(items: Vec<Attachment>) -> Self {
        let mut b = Batch::default();
        for a in items {
            match a.video {
                Some(VideoProbe::Ready(info)) => b.videos.push((a.file, info)),
                Some(_) => b.files.push(a.file),
                None if is_photo(&a.file) => b.images.push(a.file),
                None => b.files.push(a.file),
            }
        }
        b
    }

    pub fn is_empty(&self) -> bool {
        self.images.is_empty() && self.videos.is_empty() && self.files.is_empty()
    }

    /// Chữ đang soạn đi kèm làm chú thích được không: có ảnh (chú thích của ảnh/album), hoặc chỉ
    /// đúng một video.
    pub fn takes_caption(&self) -> bool {
        !self.images.is_empty() || (self.videos.len() == 1 && self.files.is_empty())
    }

    /// Gửi lần lượt: ảnh/album → video → tệp. `caption` (kèm @nhắc tên) gắn vào ảnh, không có ảnh
    /// thì vào video duy nhất. Lỗi báo bằng toast.
    pub async fn send(
        self,
        backend: SharedBackend,
        ui: Ui,
        thread_id: String,
        kind: ThreadKind,
        caption: Option<(String, Vec<Mention>)>,
    ) {
        let mut caption = caption.filter(|(c, _)| !c.trim().is_empty());
        if !self.images.is_empty() {
            let (text, mentions) = caption.take().unzip();
            let res = backend
                .send_media(
                    &thread_id,
                    kind,
                    self.images,
                    text,
                    mentions.unwrap_or_default(),
                )
                .await;
            super::scroll_to_bottom();
            if let Err(e) = res {
                ui.toast(e);
            }
        }
        for (file, info) in self.videos {
            let text = caption.take().map(|(c, _)| c);
            let thumb = info.thumb_file(&file.name);
            let res = backend
                .send_video(
                    &thread_id,
                    kind,
                    file,
                    thumb,
                    info.duration_ms,
                    info.width,
                    info.height,
                    text,
                )
                .await;
            super::scroll_to_bottom();
            if let Err(e) = res {
                ui.toast(e);
            }
        }
        if !self.files.is_empty() {
            let res = backend.send_files(&thread_id, kind, self.files).await;
            super::scroll_to_bottom();
            if let Err(e) = res {
                ui.toast(e);
            }
        }
    }
}

/// Đọc thông tin video rồi cập nhật mục `key` trong khay (nếu còn).
async fn probe_into(mut tray: Signal<Vec<Attachment>>, key: u64, file: OutgoingFile) {
    let res = video::probe(&file).await;
    let Ok(mut list) = tray.try_write() else {
        return;
    };
    if let Some(a) = list.iter_mut().find(|a| a.key == key) {
        match res {
            Some(info) => {
                a.preview = Some(info.thumb_url.clone());
                a.video = Some(VideoProbe::Ready(info));
            }
            None => a.video = Some(VideoProbe::Failed),
        }
    }
}

/// Đọc thông tin các video (chờ xong) — dùng khi gửi ngay không qua khay.
async fn probe_all(items: &mut [Attachment]) {
    for a in items.iter_mut().filter(|a| a.video.is_some()) {
        a.video = Some(match video::probe(&a.file).await {
            Some(info) => VideoProbe::Ready(info),
            None => VideoProbe::Failed,
        });
    }
}

fn too_big(name: &str) -> String {
    format!("“{name}” lớn hơn 100 MB — đã bỏ qua")
}

/// Thêm tệp vào khay (giới hạn số lượng), báo các cảnh báo bằng toast.
pub fn add(
    mut tray: Signal<Vec<Attachment>>,
    ui: Ui,
    items: Vec<Attachment>,
    warnings: Vec<String>,
) {
    let mut warnings = warnings;
    let mut probes = Vec::new();
    {
        let mut list = tray.write();
        for a in items {
            if list.len() >= MAX_ATTACH {
                warnings.push(format!("Mỗi lần gửi tối đa {MAX_ATTACH} tệp"));
                break;
            }
            if a.video.is_some() {
                probes.push((a.key, a.file.clone()));
            }
            list.push(a);
        }
    }
    for (key, file) in probes {
        spawn(probe_into(tray, key, file));
    }
    warnings.dedup();
    if !warnings.is_empty() {
        ui.toast(warnings.join(" · "));
    }
}

/// Đọc các tệp từ sự kiện chọn tệp / thả tệp của Dioxus rồi thêm vào khay.
pub async fn ingest(tray: Signal<Vec<Attachment>>, ui: Ui, files: Vec<FileData>) {
    let (items, warnings) = read_files(files).await;
    add(tray, ui, items, warnings);
}

/// Thả tệp vào khung tin nhắn: gửi ngay, không qua khay xem trước (nhiều ảnh → một album).
pub async fn send_now(
    backend: SharedBackend,
    ui: Ui,
    thread_id: String,
    kind: ThreadKind,
    files: Vec<FileData>,
) {
    let (items, warnings) = read_files(files).await;
    if !warnings.is_empty() {
        ui.toast(warnings.join(" · "));
    }
    if items.is_empty() {
        return;
    }
    let mut items = items;
    if items.len() > MAX_ATTACH {
        ui.toast(format!("Mỗi lần gửi tối đa {MAX_ATTACH} tệp — đã bỏ bớt."));
        items.truncate(MAX_ATTACH);
    }
    ui.spawn_app(async move {
        probe_all(&mut items).await;
        Batch::split(items)
            .send(backend, ui, thread_id, kind, None)
            .await;
    });
}

/// Đọc tệp được thả / chọn → (tệp hợp lệ, cảnh báo).
async fn read_files(files: Vec<FileData>) -> (Vec<Attachment>, Vec<String>) {
    let mut items = Vec::new();
    let mut warnings = Vec::new();
    for f in files {
        let name = f.name();
        if f.size() > MAX_FILE_BYTES {
            warnings.push(too_big(&name));
            continue;
        }
        match f.read_bytes().await {
            Ok(bytes) if bytes.len() as u64 > MAX_FILE_BYTES => warnings.push(too_big(&name)),
            Ok(bytes) => items.push(Attachment::new(name, bytes.to_vec(), f.content_type())),
            Err(_) => warnings.push(format!("Không đọc được “{name}”")),
        }
    }
    (items, warnings)
}

/// Gắn listener dán ảnh vào ô `input_id` và nhận tệp từ JS cho tới khi component bị huỷ.
/// Mỗi lần dán JS gửi `[[tên, mime, base64, cỡ, trạng thái], …]`.
pub async fn paste_loop(input_id: &'static str, tray: Signal<Vec<Attachment>>, ui: Ui) {
    let js = format!(
        r#"
const LIMIT = {MAX_FILE_BYTES};
const el = document.getElementById("{input_id}");
if (!el) return;
if (el.__nhanPaste) el.removeEventListener("paste", el.__nhanPaste);
const read = (f) => new Promise((ok) => {{
  const r = new FileReader();
  r.onload = () => ok(String(r.result).split(",")[1] || "");
  r.onerror = () => ok(null);
  r.readAsDataURL(f);
}});
el.__nhanPaste = async (e) => {{
  const files = Array.from((e.clipboardData && e.clipboardData.files) || []);
  if (!files.length) return;
  e.preventDefault();
  const out = [];
  for (const f of files) {{
    const big = f.size > LIMIT;
    const b64 = big ? "" : await read(f);
    out.push([f.name || "anh-dan.png", f.type || "", b64 || "", String(f.size),
              big ? "big" : (b64 === null ? "err" : "ok")]);
  }}
  dioxus.send(out);
}};
el.addEventListener("paste", el.__nhanPaste);
await new Promise(() => {{}});
"#
    );
    let mut eval = document::eval(&js);
    while let Ok(batch) = eval.recv::<Vec<Vec<String>>>().await {
        let mut items = Vec::new();
        let mut warnings = Vec::new();
        for row in batch {
            let [name, mime, b64, _size, state] = row.as_slice() else {
                continue;
            };
            match state.as_str() {
                "big" => warnings.push(too_big(name)),
                "ok" => match base64_decode(b64) {
                    Some(bytes) => {
                        items.push(Attachment::new(name.clone(), bytes, Some(mime.clone())))
                    }
                    None => warnings.push(format!("Không đọc được “{name}”")),
                },
                _ => warnings.push(format!("Không đọc được “{name}”")),
            }
        }
        add(tray, ui, items, warnings);
    }
}

/// Khay xem trước các tệp sắp gửi (ảnh: ô vuông; tệp: tên + dung lượng), nút "x" để bỏ.
#[component]
pub fn AttachTray(tray: Signal<Vec<Attachment>>) -> Element {
    let mut tray = tray;
    let list = tray.read().clone();
    if list.is_empty() {
        return rsx! {};
    }
    let total: u64 = list.iter().map(|a| a.file.bytes.len() as u64).sum();
    let n = list.len();
    let n_img = list
        .iter()
        .filter(|a| a.video.is_none() && is_photo(&a.file))
        .count();
    let summary = if n_img >= 2 && n_img == n {
        format!("Album {n} ảnh · {}", file_size(total))
    } else {
        format!("{n} tệp đính kèm · {}", file_size(total))
    };
    rsx! {
        div { class: "border-b border-line bg-gray-50/70 px-3 pt-2 pb-1.5", "data-testid": "attach-tray",
            div { class: "flex items-center justify-between px-1 text-[12.5px] text-gray-500",
                span { "{summary}" }
                button {
                    class: "rounded px-1.5 text-[12.5px] font-medium text-gray-600 hover:bg-gray-200",
                    onclick: move |_| tray.set(Vec::new()),
                    "Bỏ tất cả"
                }
            }
            div { class: "scroll-thin flex gap-2.5 overflow-x-auto px-0.5 pt-2 pb-1",
                for a in list {
                    {
                        let key = a.key;
                        let remove = move |_| tray.write().retain(|x| x.key != key);
                        let name = a.file.name.clone();
                        rsx! {
                            div { key: "{key}", class: "group/att relative shrink-0", title: "{name}",
                                if let Some(v) = a.video.clone() {
                                    VideoChip { name: name.clone(), size: a.file.bytes.len() as u64, probe: v }
                                } else if let Some(src) = a.preview.clone() {
                                    img {
                                        class: "h-[72px] w-[72px] rounded-lg border border-line bg-surface object-cover",
                                        src: "{src}",
                                        alt: "{name}",
                                    }
                                } else {
                                    FileChip { name: name.clone(), size: a.file.bytes.len() as u64 }
                                }
                                button {
                                    class: "absolute -top-1.5 -right-1.5 flex h-5 w-5 items-center justify-center rounded-full bg-gray-700 text-white shadow ring-2 ring-white hover:bg-gray-900",
                                    title: "Bỏ tệp này",
                                    onclick: remove,
                                    Icon { name: I::X, size: 12, stroke: 3.0 }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Ô xem trước video trong khay: ảnh khung đầu + thời lượng (đang đọc → vòng quay; đọc lỗi →
/// ghi chú "gửi dạng tệp").
#[component]
fn VideoChip(name: String, size: u64, probe: VideoProbe) -> Element {
    match probe {
        VideoProbe::Ready(info) => {
            // Giữ tỉ lệ trong khung cao 72px, rộng 56–128px.
            let w = (72 * info.width)
                .checked_div(info.height)
                .map_or(128, |w| w.clamp(56, 128));
            rsx! {
                div {
                    class: "relative h-[72px] overflow-hidden rounded-lg border border-line bg-black",
                    style: "width:{w}px",
                    "data-video-chip": "ready",
                    img { class: "h-full w-full object-cover", src: "{info.thumb_url}", alt: "{name}" }
                    span { class: "absolute inset-0 flex items-center justify-center",
                        span { class: "flex h-7 w-7 items-center justify-center rounded-full bg-black/55 pl-0.5 text-white ring-1 ring-white/60",
                            Icon { name: I::Play, size: 12 }
                        }
                    }
                    span { class: "absolute right-1 bottom-1 rounded bg-black/60 px-1 text-[10.5px] leading-4 font-medium tabular-nums text-white",
                        "{duration(info.duration_ms)}"
                    }
                }
            }
        }
        VideoProbe::Pending => rsx! {
            div { class: "flex h-[72px] w-[128px] flex-col items-center justify-center gap-1 rounded-lg border border-line bg-gray-100 text-gray-500",
                "data-video-chip": "pending",
                Icon { name: I::Spinner, size: 18 }
                span { class: "text-[11px]", "Đang đọc video…" }
            }
        },
        VideoProbe::Failed => rsx! {
            div { class: "relative", "data-video-chip": "failed",
                FileChip { name: name.clone(), size }
                span { class: "absolute right-1.5 bottom-1 text-[10.5px] text-amber-700 dark:text-amber-300", "Gửi dạng tệp" }
            }
        },
    }
}

#[component]
fn FileChip(name: String, size: u64) -> Element {
    let ext = file_ext(&name);
    let color = ext_color(&ext);
    let label = if ext.is_empty() {
        "FILE".to_string()
    } else {
        ext
    };
    rsx! {
        div { class: "flex h-[72px] w-[200px] items-center gap-2.5 rounded-lg border border-line bg-surface px-2.5",
            div { class: "flex h-10 w-8 shrink-0 items-end justify-center rounded pb-1 text-[9px] font-bold text-white", style: "background:{color}",
                "{label}"
            }
            div { class: "min-w-0 flex-1",
                div { class: "line-clamp-2 break-all text-[12.5px] font-medium leading-tight text-gray-900", "{name}" }
                div { class: "mt-0.5 text-[11.5px] text-gray-500", "{file_size(size)}" }
            }
        }
    }
}

/// Màu nhãn đuôi tệp (PDF đỏ, Word xanh…).
pub fn ext_color(ext: &str) -> &'static str {
    match ext {
        "PDF" => "#e5484d",
        "DOC" | "DOCX" | "TXT" | "RTF" => "#2f6fed",
        "XLS" | "XLSX" | "CSV" => "#1f9d55",
        "PPT" | "PPTX" => "#ef6820",
        "ZIP" | "RAR" | "7Z" | "TAR" | "GZ" => "#7a5af8",
        "MP4" | "MOV" | "AVI" | "MKV" => "#d6409f",
        "MP3" | "WAV" | "M4A" | "FLAC" => "#0e9384",
        "PNG" | "JPG" | "JPEG" | "GIF" | "WEBP" | "SVG" => "#f59e0b",
        _ => "#667085",
    }
}

/// Overlay "Thả tệp để gửi" khi kéo tệp vào khung chat.
#[component]
pub fn DropOverlay(compose: bool) -> Element {
    let (headline, hint) = if compose {
        (
            "Thả để đính kèm vào tin đang soạn",
            "Xem lại rồi nhấn Enter để gửi",
        )
    } else {
        (
            "Thả để gửi ngay",
            "Thả vào ô soạn tin nếu muốn soạn kèm trước khi gửi",
        )
    };
    let pad = if compose { "p-2" } else { "p-6" };
    rsx! {
        div { class: "pointer-events-none absolute inset-0 z-40 flex items-center justify-center bg-primary/10 {pad} backdrop-blur-[1px]",
            div { class: "flex h-full w-full flex-col items-center justify-center gap-3 rounded-2xl border-2 border-dashed border-primary bg-white/80 text-primary",
                span { class: "flex h-16 w-16 items-center justify-center rounded-full bg-primary-soft",
                    Icon { name: I::Paperclip, size: 30 }
                }
                div { class: "text-[18px] font-semibold", "{headline}" }
                div { class: "text-[13px] text-gray-500", "{hint} · tối đa 100 MB mỗi tệp" }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn att(name: &str, mime: &str, video: Option<VideoProbe>) -> Attachment {
        let mut a = Attachment::new(name.into(), vec![0; 4], Some(mime.into()));
        a.video = video;
        a
    }

    fn info() -> VideoInfo {
        VideoInfo {
            thumb: vec![1],
            thumb_url: String::new(),
            duration_ms: 1000,
            width: 640,
            height: 360,
        }
    }

    #[test]
    fn batch_split_and_caption() {
        let a = Attachment::new("clip.mp4".into(), vec![0; 4], None);
        assert_eq!(a.video, Some(VideoProbe::Pending));
        let items = vec![
            att("a.png", "image/png", None),
            att("b.jpg", "image/jpeg", None),
            att("c.gif", "image/gif", None),
            att("d.pdf", "application/pdf", None),
            att("e.mp4", "video/mp4", Some(VideoProbe::Ready(info()))),
            att("f.mov", "video/quicktime", Some(VideoProbe::Failed)),
        ];
        assert!(takes_caption(&items));
        let b = Batch::split(items);
        let names = |v: &[OutgoingFile]| v.iter().map(|f| f.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&b.images), ["a.png", "b.jpg"]);
        assert_eq!(names(&b.files), ["c.gif", "d.pdf", "f.mov"]);
        assert_eq!(b.videos.len(), 1);
        assert!(b.takes_caption());

        // Chỉ một video → chú thích vào video; video + tệp → tin chữ riêng.
        let one = vec![att("e.mp4", "video/mp4", Some(VideoProbe::Ready(info())))];
        assert!(takes_caption(&one));
        assert!(Batch::split(one).takes_caption());
        let mixed = vec![
            att("e.mp4", "video/mp4", Some(VideoProbe::Ready(info()))),
            att("d.pdf", "application/pdf", None),
        ];
        assert!(!takes_caption(&mixed));
        assert!(!Batch::split(mixed).takes_caption());
        let pending = vec![att("e.mp4", "video/mp4", Some(VideoProbe::Pending))];
        assert!(!takes_caption(&pending));
    }
}
