//! Phase 6.6: gửi album ảnh + chú thích, tin video, tin nhắn thoại.
//!
//! Theo đúng cách zca-js 2.4.0 (`sendMessage` `handleAttachment`, `sendVideo`, `sendVoice`):
//! - **Album** (≥ 2 ảnh): chú thích (kèm @nhắc tên) được gửi **trước** thành một tin chữ riêng,
//!   rồi mỗi ảnh một tin `photo_original/send` mang chung `groupLayoutId`. Ảnh đơn: chú thích ở
//!   `desc`, @nhắc tên ở `mentionInfo` (chỉ nhóm).
//! - **Video**: tải ảnh thu nhỏ (như ảnh) + tệp `.mp4` (`asyncfile`, URL qua `file_done`), rồi
//!   `sendVideo` (`msgType` 5).
//! - **Tin thoại**: tải tệp `.m4a` (AAC) rồi `sendVoice` (`msgType` 3). Bản ghi WebM/Ogg/Opus bị
//!   từ chối vì điện thoại Zalo không phát được (xem `docs/protocol-notes.md` mục 7.5).

use shared::model::{Content, Mention, Message, OutgoingFile, ThreadKind};
use zproto::api::{
    AlbumSlot, AudioFormat, ImageFormat, ImageSendOptions, MessageRef, Uploaded, UploadedImage,
    VideoMessage, VoiceMessage, audio_format, image_info, is_mp4,
};
use zproto::{ThreadType, Zalo};

use super::{Core, MAX_FILES_PER_SEND, PreparedFile, now_ms, pending_message, raw_mentions};
use crate::mapping;
use crate::{Error, Result};

/// Chú thích sau khi bỏ khoảng trắng cuối (giữ đầu để không lệch vị trí @nhắc tên); rỗng → `None`.
fn clean_caption(caption: Option<String>) -> Option<String> {
    caption
        .map(|c| c.trim_end().to_owned())
        .filter(|c| !c.trim().is_empty())
}

/// Tên tệp video gửi lên: phải là MP4 (box `ftyp`); đuôi luôn `.mp4` để Zalo coi là video.
fn video_upload_name(video: &OutgoingFile) -> Result<String> {
    if !is_mp4(&video.bytes) {
        return Err(Error::Data(
            "chỉ gửi được video MP4 dạng tin video — hãy gửi video này dưới dạng tệp".into(),
        ));
    }
    let name = video.name.trim();
    let stem = match name.rfind('.') {
        Some(i) if i > 0 => &name[..i],
        _ => name,
    };
    let stem = if stem.is_empty() { "video" } else { stem };
    Ok(format!("{stem}.mp4"))
}

/// Kiểm tra bản ghi âm: chỉ M4A/AAC (điện thoại Zalo phát được). Trả tên tệp gửi lên.
fn voice_upload_name(audio: &OutgoingFile, client_ms: i64) -> Result<String> {
    let fmt = audio_format(&audio.bytes);
    if !fmt.is_voice_playable() {
        return Err(Error::Data(match fmt {
            AudioFormat::WebM | AudioFormat::Ogg | AudioFormat::Mp4Opus => format!(
                "bản ghi âm ở định dạng {} (Opus) — điện thoại Zalo không phát được. \
                 Cần ghi âm dạng M4A (AAC)",
                fmt.label()
            ),
            _ => "không nhận ra định dạng bản ghi âm — cần M4A (AAC)".to_owned(),
        }));
    }
    Ok(format!("ghi-am-{client_ms}.m4a"))
}

impl Core {
    /// Gửi ảnh kèm chú thích: 1 ảnh → chú thích + @nhắc tên gắn vào ảnh; ≥ 2 ảnh → chú thích là
    /// một tin chữ riêng gửi trước, rồi các ảnh thành một album (`groupLayoutId`).
    ///
    /// Kiểm tra trước (số ảnh, cỡ, chỉ ảnh JPG/PNG/WebP): sai thì trả lỗi, không gửi gì. Mỗi ảnh
    /// hiện ngay bản "đang gửi", được tải lên hết rồi mới gửi (để album về liền nhau). Ảnh lỗi bị
    /// đánh dấu lỗi, ảnh còn lại vẫn gửi; trả lỗi đầu tiên nếu có (tin thành công có qua event).
    pub async fn send_media(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        images: Vec<OutgoingFile>,
        caption: Option<String>,
        mentions: Vec<Mention>,
    ) -> Result<Vec<Message>> {
        let zalo = self.zalo()?;
        let limits = zalo.share_file_limits();
        if images.is_empty() {
            return Err(Error::Data("chưa chọn ảnh".into()));
        }
        if images.len() > MAX_FILES_PER_SEND {
            return Err(Error::Data(format!(
                "mỗi lần gửi tối đa {MAX_FILES_PER_SEND} ảnh"
            )));
        }
        limits.check_count(images.len())?;
        let prepared: Vec<PreparedFile> = images.into_iter().map(PreparedFile::new).collect();
        for f in &prepared {
            if f.image.is_none() {
                return Err(Error::Data(format!(
                    "{} không phải ảnh JPG/PNG/WebP gửi được",
                    f.name
                )));
            }
            limits.check_file(&f.name, f.bytes.len() as u64)?;
        }
        let caption = clean_caption(caption);
        let single = prepared.len() == 1;
        let mentions = if kind == ThreadKind::Group {
            mentions
        } else {
            Vec::new()
        };

        let mut sent = Vec::new();
        let mut first_err = None;
        // Album: chú thích đi trước thành tin chữ riêng (zca-js: `!canBeDesc && msg` → handleMessage).
        if !single && let Some(text) = &caption {
            match self
                .send_message(thread_id, kind, text, None, &mentions)
                .await
            {
                Ok(m) => sent.push(m),
                Err(e) => {
                    tracing::warn!("gửi chú thích album lỗi: {e}");
                    first_err = Some(e);
                }
            }
        }

        let uid = zalo.own_id().to_owned();
        let tt = mapping::thread_type(kind);
        // Một album là một thao tác của người dùng: một lượt giới hạn tốc độ (zca-js gửi song song).
        self.inner.limiter.acquire(thread_id).await;
        let mut items = Vec::with_capacity(prepared.len());
        for f in prepared {
            let client_ms = self.next_client_ms();
            let (w, h) = f.image.unwrap_or_default();
            let content = Content::Image {
                group_layout_id: None,
                url: String::new(),
                thumb_url: None,
                width: Some(w),
                height: Some(h),
                caption: if single { caption.clone() } else { None },
            };
            let mut pending = pending_message(thread_id, kind, &uid, client_ms, content);
            if single {
                pending.mentions = mentions.clone();
            }
            self.show_pending(&pending)?;
            items.push((f, pending, client_ms));
        }

        // Tải lên hết trước.
        let mut uploaded: Vec<(UploadedImage, Message, i64)> = Vec::with_capacity(items.len());
        for (f, mut pending, client_ms) in items {
            match self
                .upload_photo(&zalo, &f, &mut pending, tt, client_ms)
                .await
            {
                Ok(img) => uploaded.push((img, pending, client_ms)),
                Err(e) => {
                    if let Err(e) = self.finish_send(pending, Err(e)) {
                        tracing::warn!("tải ảnh lên lỗi: {e}");
                        first_err.get_or_insert(e);
                    }
                }
            }
        }

        // Gửi: ≥ 2 ảnh tải lên được → album.
        let total = uploaded.len();
        let layout_id = (total > 1).then(|| now_ms().to_string());
        let raw = raw_mentions(&mentions);
        for (i, (img, mut pending, client_ms)) in uploaded.into_iter().enumerate() {
            let slot = layout_id.as_ref().map(|id| AlbumSlot {
                group_layout_id: id.clone(),
                index: i as u32,
                total: total as u32,
            });
            // Ảnh của mình cũng mang id album (Phase 6.7) để giao diện gom ngay.
            if let Some(id) = &layout_id
                && let Content::Image {
                    group_layout_id, ..
                } = &pending.content
                && group_layout_id.is_none()
            {
                let mut content = pending.content.clone();
                if let Content::Image {
                    group_layout_id, ..
                } = &mut content
                {
                    *group_layout_id = Some(id.clone());
                }
                if let Err(e) = self.update_pending(&mut pending, content) {
                    tracing::warn!("gắn id album lỗi: {e}");
                }
            }
            let opts = ImageSendOptions {
                caption: if single {
                    caption.as_deref().unwrap_or("")
                } else {
                    ""
                },
                mentions: if single { &raw } else { &[] },
                album: slot.as_ref(),
            };
            let r = zalo
                .send_image_with(&img, &opts, thread_id, tt, client_ms)
                .await
                .map_err(Into::into);
            match self.finish_send(pending, r) {
                Ok(m) => sent.push(m),
                Err(e) => {
                    tracing::warn!("gửi ảnh lỗi: {e}");
                    first_err.get_or_insert(e);
                }
            }
        }
        match first_err {
            Some(e) => Err(e),
            None => Ok(sent),
        }
    }

    /// Tải một ảnh lên và gắn URL vào tin "đang gửi".
    async fn upload_photo(
        &self,
        zalo: &Zalo,
        f: &PreparedFile,
        pending: &mut Message,
        tt: ThreadType,
        client_ms: i64,
    ) -> Result<UploadedImage> {
        let up = zalo
            .upload_attachment(&f.name, &f.bytes, &pending.thread_id, tt, client_ms)
            .await?;
        let Uploaded::Image(img) = up else {
            return Err(Error::Data(format!("Zalo không nhận {} là ảnh", f.name)));
        };
        self.show_uploaded_image(pending, &img)?;
        Ok(img)
    }

    /// Gửi video dạng tin video. `thumb`: ảnh khung hình đầu (JPEG/PNG/WebP); `width`/`height`
    /// = 0 thì lấy theo ảnh thu nhỏ. Cần realtime đang kết nối (URL video tới qua `file_done`).
    #[allow(clippy::too_many_arguments)]
    pub async fn send_video(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        video: OutgoingFile,
        thumb: OutgoingFile,
        duration_ms: u64,
        width: u32,
        height: u32,
        caption: Option<String>,
    ) -> Result<Message> {
        let zalo = self.zalo()?;
        let limits = zalo.share_file_limits();
        let video_name = video_upload_name(&video)?;
        limits.check_file(&video_name, video.bytes.len() as u64)?;
        let info = image_info(&thumb.bytes)
            .filter(|i| i.format != ImageFormat::Gif)
            .ok_or_else(|| Error::Data("ảnh thu nhỏ của video không hợp lệ".into()))?;
        let thumb_name = format!("video-thumb.{}", info.format.extension());
        limits.check_file(&thumb_name, thumb.bytes.len() as u64)?;
        if !self.is_online() {
            return Err(Error::Data(
                "chưa kết nối realtime nên chưa gửi được video, thử lại sau".into(),
            ));
        }
        let (width, height) = if width > 0 && height > 0 {
            (width, height)
        } else {
            (info.width, info.height)
        };
        let caption = clean_caption(caption);

        let uid = zalo.own_id().to_owned();
        self.inner.limiter.acquire(thread_id).await;
        let client_ms = self.next_client_ms();
        let mut pending = pending_message(
            thread_id,
            kind,
            &uid,
            client_ms,
            Content::Video {
                height: Some(height).filter(|h| *h > 0),
                width: Some(width).filter(|w| *w > 0),
                url: String::new(),
                thumb_url: None,
                duration_ms: (duration_ms > 0).then_some(duration_ms),
                caption: caption.clone(),
            },
        );
        self.show_pending(&pending)?;
        let r = self
            .upload_and_send_video(
                &zalo,
                &mut pending,
                (&video_name, &video.bytes),
                (&thumb_name, &thumb.bytes),
                (duration_ms, width, height),
                caption.as_deref().unwrap_or(""),
                client_ms,
            )
            .await;
        self.finish_send(pending, r)
    }

    #[allow(clippy::too_many_arguments)]
    async fn upload_and_send_video(
        &self,
        zalo: &Zalo,
        pending: &mut Message,
        (video_name, video): (&str, &[u8]),
        (thumb_name, thumb): (&str, &[u8]),
        (duration_ms, width, height): (u64, u32, u32),
        caption: &str,
        client_ms: i64,
    ) -> Result<MessageRef> {
        let thread_id = pending.thread_id.clone();
        let tt = mapping::thread_type(pending.thread_kind);
        // 1. Ảnh thu nhỏ (như ảnh thường; không gửi tin ảnh).
        let up = zalo
            .upload_attachment(thumb_name, thumb, &thread_id, tt, self.next_client_ms())
            .await?;
        let Uploaded::Image(t) = up else {
            return Err(Error::Data("Zalo không nhận ảnh thu nhỏ của video".into()));
        };
        let thumb_url = [&t.normal_url, &t.hd_url, &t.thumb_url]
            .into_iter()
            .find(|u| !u.is_empty())
            .cloned()
            .ok_or_else(|| Error::Data("Zalo không trả URL ảnh thu nhỏ".into()))?;
        self.set_video_urls(pending, None, Some(&thumb_url))?;
        // 2. Tệp video → URL qua `file_done`.
        let up = zalo
            .upload_attachment(video_name, video, &thread_id, tt, self.next_client_ms())
            .await?;
        let Uploaded::File(p) = up else {
            return Err(Error::Data("Zalo không nhận tệp video".into()));
        };
        let video_url = self.wait_file_url(&p.file_id).await?;
        self.set_video_urls(pending, Some(&video_url), None)?;
        // 3. Tin video.
        let msg = VideoMessage {
            video_url,
            thumb_url,
            duration_ms,
            width,
            height,
            file_size: video.len() as u64,
            caption: caption.to_owned(),
        };
        Ok(zalo.send_video(&msg, &thread_id, tt, client_ms).await?)
    }

    fn set_video_urls(
        &self,
        pending: &mut Message,
        url: Option<&str>,
        thumb: Option<&str>,
    ) -> Result<()> {
        let Content::Video {
            url: old_url,
            thumb_url,
            duration_ms,
            caption,
            width,
            height,
        } = pending.content.clone()
        else {
            return Ok(());
        };
        let content = Content::Video {
            height,
            width,
            url: url.map_or(old_url, str::to_owned),
            thumb_url: thumb.map(str::to_owned).or(thumb_url),
            duration_ms,
            caption,
        };
        self.update_pending(pending, content)
    }

    /// Gửi tin nhắn thoại. Chỉ nhận M4A/AAC (MediaRecorder "audio/mp4" với codec AAC); WebM/Ogg/
    /// MP4-Opus bị từ chối với lỗi rõ ràng. Cần realtime đang kết nối (URL tới qua `file_done`).
    pub async fn send_voice(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        audio: OutgoingFile,
        duration_ms: u64,
    ) -> Result<Message> {
        let zalo = self.zalo()?;
        let limits = zalo.share_file_limits();
        let client_ms = self.next_client_ms();
        let name = voice_upload_name(&audio, client_ms)?;
        limits.check_file(&name, audio.bytes.len() as u64)?;
        if !self.is_online() {
            return Err(Error::Data(
                "chưa kết nối realtime nên chưa gửi được tin thoại, thử lại sau".into(),
            ));
        }
        let uid = zalo.own_id().to_owned();
        self.inner.limiter.acquire(thread_id).await;
        let duration_ms = (duration_ms > 0).then_some(duration_ms);
        let mut pending = pending_message(
            thread_id,
            kind,
            &uid,
            client_ms,
            Content::Voice {
                url: String::new(),
                duration_ms,
            },
        );
        self.show_pending(&pending)?;
        let r = async {
            let tt = mapping::thread_type(kind);
            let up = zalo
                .upload_attachment(&name, &audio.bytes, thread_id, tt, self.next_client_ms())
                .await?;
            let Uploaded::File(p) = up else {
                return Err(Error::Data("Zalo không nhận tệp ghi âm".into()));
            };
            let url = self.wait_file_url(&p.file_id).await?;
            self.update_pending(
                &mut pending,
                Content::Voice {
                    url: url.clone(),
                    duration_ms,
                },
            )?;
            let msg = VoiceMessage {
                voice_url: url,
                file_size: audio.bytes.len() as u64,
            };
            Ok(zalo.send_voice(&msg, thread_id, tt, client_ms).await?)
        }
        .await;
        self.finish_send(pending, r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, bytes: &[u8]) -> OutgoingFile {
        OutgoingFile {
            name: name.into(),
            bytes: bytes.to_vec(),
            mime: None,
        }
    }

    fn boxed(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut b = ((payload.len() + 8) as u32).to_be_bytes().to_vec();
        b.extend(kind);
        b.extend(payload);
        b
    }

    fn m4a(entry: &[u8; 4]) -> Vec<u8> {
        let mut f = boxed(b"ftyp", b"M4A \0\0\0\0isom");
        f.extend(boxed(b"moov", &boxed(b"stsd", &boxed(entry, &[0; 8]))));
        f
    }

    #[test]
    fn captions() {
        assert_eq!(clean_caption(None), None);
        assert_eq!(clean_caption(Some("  \n".into())), None);
        assert_eq!(
            clean_caption(Some(" @A xem  \n".into())).as_deref(),
            Some(" @A xem")
        );
    }

    #[test]
    fn video_names() {
        let mp4 = boxed(b"ftyp", b"isom");
        assert_eq!(
            video_upload_name(&file("Quay phim.MOV", &mp4)).unwrap(),
            "Quay phim.mp4"
        );
        assert_eq!(video_upload_name(&file("", &mp4)).unwrap(), "video.mp4");
        assert_eq!(video_upload_name(&file("a.mp4", &mp4)).unwrap(), "a.mp4");
        assert!(video_upload_name(&file("a.webm", &[0x1A, 0x45, 0xDF, 0xA3])).is_err());
    }

    #[test]
    fn voice_names() {
        assert_eq!(
            voice_upload_name(&file("x.m4a", &m4a(b"mp4a")), 42).unwrap(),
            "ghi-am-42.m4a"
        );
        let e = voice_upload_name(&file("x.webm", &[0x1A, 0x45, 0xDF, 0xA3]), 1).unwrap_err();
        assert!(e.to_string().contains("WebM"), "{e}");
        assert!(voice_upload_name(&file("x.mp4", &m4a(b"Opus")), 1).is_err());
        assert!(voice_upload_name(&file("x.bin", b"abc"), 1).is_err());
    }
}
