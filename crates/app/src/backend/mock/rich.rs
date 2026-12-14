//! MockBackend — Phase 6.6: album ảnh + chú thích, tin video, tin nhắn thoại, thêm phương án bình
//! chọn. Giống `send_files`: tin "đang gửi" phát ngay (URL rỗng), "tải lên" xong phát lại cùng id
//! cục bộ với `data:` URL dựng từ chính bytes, rồi `MessageConfirmed`. Tên tệp chứa `loi` giả lập
//! lỗi mạng.

use std::rc::Rc;

use shared::model::{
    Content, GroupRole, Mention, Message, OutgoingFile, PollDetail, PollOption, ThreadKind,
};

use super::data::ME;
use super::{AppEvent, BResult, Inner, MAX_FILE_BYTES, MAX_INLINE_BYTES};
use crate::util::{data_url, fold, guess_mime, image_size, sleep};

/// Giống giới hạn của bản thật (album Zalo tối đa ~ 50 ảnh; giữ nhỏ cho chống spam).
const MAX_ALBUM: usize = 20;
const MAX_POLL_OPTIONS: usize = 30;
const OPTION_MAX_CHARS: usize = 100;

fn mime_of(f: &OutgoingFile, fallback: &str) -> String {
    f.mime
        .clone()
        .filter(|m| !m.is_empty())
        .or_else(|| guess_mime(&f.name).map(str::to_string))
        .unwrap_or_else(|| fallback.to_string())
}

/// URL "đã tải lên": `data:` URL (tệp nhỏ) hoặc URL giả.
fn uploaded_url(f: &OutgoingFile, fallback_mime: &str) -> String {
    if f.bytes.len() <= MAX_INLINE_BYTES {
        data_url(&mime_of(f, fallback_mime), &f.bytes)
    } else {
        format!("https://example.com/files/{}", f.name.replace(' ', "%20"))
    }
}

fn should_fail(f: &OutgoingFile) -> bool {
    fold(&f.name).contains("loi")
}

impl Inner {
    /// Phát lại tin cục bộ với nội dung "đã tải lên", chờ chút rồi xác nhận.
    async fn finish_upload(&self, pending: &Message, content: Content) -> BResult<Message> {
        let uploaded = self.with_msg(&pending.thread_id, &pending.id, |m| {
            m.content = content;
            m.clone()
        });
        if let Some(m) = uploaded {
            self.emit(AppEvent::MessageUpserted(Box::new(m)));
        }
        sleep(200).await;
        self.confirm(pending)
    }

    pub(super) async fn send_media(
        self: Rc<Self>,
        thread_id: String,
        kind: ThreadKind,
        images: Vec<OutgoingFile>,
        caption: Option<String>,
        mentions: Vec<Mention>,
    ) -> BResult<Vec<Message>> {
        if images.is_empty() {
            return Ok(Vec::new());
        }
        if images.len() > MAX_ALBUM {
            return Err(format!("Mỗi album tối đa {MAX_ALBUM} ảnh"));
        }
        if let Some(f) = images.iter().find(|f| {
            !matches!(
                mime_of(f, "").as_str(),
                "image/jpeg" | "image/png" | "image/webp"
            )
        }) {
            return Err(format!("“{}” không phải ảnh JPEG/PNG/WebP", f.name));
        }
        if let Some(f) = images.iter().find(|f| f.bytes.len() > MAX_FILE_BYTES) {
            return Err(format!("Ảnh “{}” vượt quá 100 MB", f.name));
        }
        let caption = caption.filter(|c| !c.trim().is_empty());
        // Album (≥ 2 ảnh) mang chung một `group_layout_id`, như Zalo.
        let layout = (images.len() > 1).then(|| format!("album-{}", self.next()));
        // Chú thích (+ @nhắc tên) nằm ở ảnh đầu của album — UI hiển thị dưới cả lưới.
        let pending: Vec<(Message, &OutgoingFile)> = images
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let (width, height) = image_size(&f.bytes).unzip();
                let content = Content::Image {
                    group_layout_id: layout.clone(),
                    url: String::new(),
                    thumb_url: None,
                    width,
                    height,
                    caption: if i == 0 { caption.clone() } else { None },
                };
                let ms = if i == 0 { mentions.clone() } else { Vec::new() };
                (self.push_pending(&thread_id, kind, content, None, ms), f)
            })
            .collect();
        let mut sent = Vec::new();
        let mut failed = 0usize;
        for (i, (msg, f)) in pending.into_iter().enumerate() {
            sleep(500 + (f.bytes.len() / (256 * 1024)).min(1500) as u32).await;
            if should_fail(f) {
                self.fail(&msg);
                failed += 1;
                continue;
            }
            let (width, height) = image_size(&f.bytes).unzip();
            let content = Content::Image {
                group_layout_id: layout.clone(),
                url: uploaded_url(f, "image/jpeg"),
                thumb_url: None,
                width,
                height,
                caption: if i == 0 { caption.clone() } else { None },
            };
            sent.push(self.finish_upload(&msg, content).await?);
        }
        self.emit(AppEvent::ConversationsChanged);
        match failed {
            0 => Ok(sent),
            1 => Err("Không gửi được 1 ảnh (giả lập lỗi mạng)".into()),
            n => Err(format!("Không gửi được {n} ảnh (giả lập lỗi mạng)")),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) async fn send_video(
        self: Rc<Self>,
        thread_id: String,
        kind: ThreadKind,
        video: OutgoingFile,
        thumb: OutgoingFile,
        duration_ms: u64,
        width: u32,
        height: u32,
        caption: Option<String>,
    ) -> BResult<Message> {
        if video.bytes.len() > MAX_FILE_BYTES {
            return Err(format!("Video “{}” vượt quá 100 MB", video.name));
        }
        if width == 0 || height == 0 {
            return Err("Không đọc được kích thước video".into());
        }
        let thumb_url = Some(data_url(&mime_of(&thumb, "image/jpeg"), &thumb.bytes));
        let caption = caption.filter(|c| !c.trim().is_empty());
        let pending = self.push_pending(
            &thread_id,
            kind,
            Content::Video {
                height: Some(height),
                width: Some(width),
                url: String::new(),
                thumb_url: thumb_url.clone(),
                duration_ms: Some(duration_ms),
                caption: caption.clone(),
            },
            None,
            Vec::new(),
        );
        sleep(900 + (video.bytes.len() / (256 * 1024)).min(2500) as u32).await;
        if should_fail(&video) {
            self.fail(&pending);
            return Err(format!(
                "Không gửi được video “{}” (giả lập lỗi mạng)",
                video.name
            ));
        }
        let content = Content::Video {
            height: Some(height),
            width: Some(width),
            url: uploaded_url(&video, "video/mp4"),
            thumb_url,
            duration_ms: Some(duration_ms),
            caption,
        };
        let sent = self.finish_upload(&pending, content).await?;
        self.emit(AppEvent::ConversationsChanged);
        Ok(sent)
    }

    pub(super) async fn send_voice(
        self: Rc<Self>,
        thread_id: String,
        kind: ThreadKind,
        audio: OutgoingFile,
        duration_ms: u64,
    ) -> BResult<Message> {
        if audio.bytes.is_empty() {
            return Err("Bản ghi âm trống".into());
        }
        let pending = self.push_pending(
            &thread_id,
            kind,
            Content::Voice {
                url: String::new(),
                duration_ms: Some(duration_ms),
            },
            None,
            Vec::new(),
        );
        sleep(600).await;
        if should_fail(&audio) {
            self.fail(&pending);
            return Err("Không gửi được tin nhắn thoại (giả lập lỗi mạng)".into());
        }
        let content = Content::Voice {
            url: uploaded_url(&audio, "audio/mp4"),
            duration_ms: Some(duration_ms),
        };
        let sent = self.finish_upload(&pending, content).await?;
        self.emit(AppEvent::ConversationsChanged);
        Ok(sent)
    }

    pub(super) async fn add_poll_options(
        self: Rc<Self>,
        id: u64,
        options: Vec<String>,
    ) -> BResult<PollDetail> {
        let options: Vec<String> = options
            .iter()
            .map(|o| o.trim().to_string())
            .filter(|o| !o.is_empty())
            .collect();
        if options.is_empty() {
            return Err("Hãy nhập nội dung phương án".into());
        }
        if options.iter().any(|o| o.chars().count() > OPTION_MAX_CHARS) {
            return Err(format!("Mỗi phương án tối đa {OPTION_MAX_CHARS} ký tự"));
        }
        let (gid, creator, allow) = {
            let polls = self.polls.borrow();
            let p = polls
                .iter()
                .find(|p| p.id == id)
                .ok_or_else(|| "Bình chọn không còn tồn tại".to_string())?;
            if p.closed || p.expires_at.is_some_and(|t| t < crate::util::now()) {
                return Err("Bình chọn đã khoá".into());
            }
            (p.group_id.clone(), p.creator_id.clone(), p.allow_add_option)
        };
        let (role, _) = self.perms(&gid)?;
        if !allow && creator.as_deref() != Some(ME) && role == GroupRole::Member {
            return Err("Bình chọn này không cho thêm phương án".into());
        }
        sleep(350).await;
        {
            let mut polls = self.polls.borrow_mut();
            let p = polls
                .iter_mut()
                .find(|p| p.id == id)
                .ok_or_else(|| "Bình chọn không còn tồn tại".to_string())?;
            for text in options {
                if p.options.iter().any(|o| fold(&o.text) == fold(&text)) {
                    return Err(format!("Phương án “{text}” đã có"));
                }
                if p.options.len() >= MAX_POLL_OPTIONS {
                    return Err(format!("Bình chọn tối đa {MAX_POLL_OPTIONS} phương án"));
                }
                let next = p.options.iter().map(|o| o.id).max().unwrap_or(0) + 1;
                p.options.push(PollOption {
                    id: next,
                    text,
                    votes: 0,
                    voted: false,
                    voter_ids: Vec::new(),
                });
            }
        }
        self.emit(AppEvent::PollChanged { poll_id: id });
        self.poll_view(id)
    }
}
