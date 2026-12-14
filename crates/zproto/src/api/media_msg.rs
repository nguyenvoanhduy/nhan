//! Tin video (`sendVideo`) và tin nhắn thoại (`sendVoice`) — `docs/protocol-notes.md` mục 7.5.
//!
//! Cả hai chỉ **gửi URL** đã có: bên gọi tải tệp lên trước bằng [`Zalo::upload_attachment`]
//! (video `.mp4` / âm thanh `.m4a` đi đường `asyncfile/upload`, URL tới qua `file_done`) và ảnh
//! thu nhỏ của video như một ảnh (`photo_original/upload`). Rồi POST
//! `file[0]/api/{message|group}/forward` với `msgType` 5 (video) / 3 (thoại).
//!
//! zca-js lấy `fileSize` bằng một request HEAD tới URL; Nhắn đã biết cỡ tệp nên truyền thẳng.

use serde::Serialize;

use super::Zalo;
use super::friend::{encrypt, missing};
use super::message::{MessageRef, parse_msg_id};
use super::upload::attachment_url;
use crate::http::{self, api_headers};
use crate::types::ThreadType;
use crate::{Error, Result};

// ================================================================ định dạng âm thanh

/// Định dạng bản ghi âm nhận ra từ header (không giải mã).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioFormat {
    /// MP4/M4A chứa AAC (`mp4a`) — điện thoại Zalo phát được.
    M4aAac,
    /// MP4 chứa Opus (Chromium `MediaRecorder` với "audio/mp4" mặc định có thể ra dạng này).
    Mp4Opus,
    /// MP4 không rõ codec (không tìm thấy `moov`/sample entry).
    Mp4Unknown,
    /// WebM/Matroska (thường là Opus).
    WebM,
    /// Ogg (Opus/Vorbis).
    Ogg,
    Unknown,
}

impl AudioFormat {
    /// Tin thoại gửi được (điện thoại phát được): chỉ AAC trong MP4/M4A.
    pub fn is_voice_playable(self) -> bool {
        self == Self::M4aAac
    }

    /// Tên ngắn cho thông báo lỗi.
    pub fn label(self) -> &'static str {
        match self {
            Self::M4aAac => "M4A (AAC)",
            Self::Mp4Opus => "MP4 (Opus)",
            Self::Mp4Unknown => "MP4",
            Self::WebM => "WebM",
            Self::Ogg => "Ogg",
            Self::Unknown => "không rõ",
        }
    }
}

/// Đọc định dạng bản ghi âm từ header: MP4 (`ftyp`, rồi tìm sample entry `mp4a`/`Opus` trong
/// `moov`), WebM (EBML), Ogg.
pub fn audio_format(b: &[u8]) -> AudioFormat {
    if b.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        return AudioFormat::WebM;
    }
    if b.starts_with(b"OggS") {
        return AudioFormat::Ogg;
    }
    if !is_mp4(b) {
        return AudioFormat::Unknown;
    }
    let Some(moov) = mp4_box(b, b"moov") else {
        return AudioFormat::Mp4Unknown;
    };
    let aac = find(moov, b"mp4a");
    let opus = find(moov, b"Opus");
    match (aac, opus) {
        (Some(a), Some(o)) if o < a => AudioFormat::Mp4Opus,
        (Some(_), _) => AudioFormat::M4aAac,
        (None, Some(_)) => AudioFormat::Mp4Opus,
        (None, None) => AudioFormat::Mp4Unknown,
    }
}

/// Tệp có box đầu `ftyp` (MP4/M4A/MOV).
pub fn is_mp4(b: &[u8]) -> bool {
    b.get(4..8) == Some(b"ftyp")
}

/// Nội dung box cấp cao nhất `kind` (bỏ header). Box cỡ `0` = tới hết tệp; cỡ `1` = 64 bit.
fn mp4_box<'a>(b: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    let mut i = 0usize;
    while i + 8 <= b.len() {
        let size32 = u32::from_be_bytes(b[i..i + 4].try_into().ok()?) as u64;
        let typ = &b[i + 4..i + 8];
        let (header, size) = match size32 {
            0 => (8u64, (b.len() - i) as u64),
            1 => {
                let big = u64::from_be_bytes(b.get(i + 8..i + 16)?.try_into().ok()?);
                (16, big)
            }
            n => (8, n),
        };
        if size < header {
            return None;
        }
        let end = i.checked_add(usize::try_from(size).ok()?)?.min(b.len());
        let start = i + header as usize;
        if typ == kind {
            return b.get(start..end);
        }
        i = end;
    }
    None
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

// ================================================================ tham số (thuần)

/// `properties` trong `msgInfo` của video (hằng số của zca-js).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct VideoProps {
    color: i32,
    size: i32,
    #[serde(rename = "type")]
    kind: i32,
    sub_type: i32,
    ext: VideoPropsExt,
}

#[derive(Debug, Serialize)]
struct VideoPropsExt {
    #[serde(rename = "sSrcType")]
    s_src_type: i32,
    #[serde(rename = "sSrcStr")]
    s_src_str: &'static str,
    msg_warning_type: i32,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct VideoMsgInfo<'a> {
    video_url: &'a str,
    thumb_url: &'a str,
    duration: u64,
    width: u32,
    height: u32,
    file_size: u64,
    properties: VideoProps,
    title: &'a str,
}

/// Tin video: URL video (từ `file_done`), URL ảnh thu nhỏ, thời lượng, kích thước.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoMessage {
    pub video_url: String,
    pub thumb_url: String,
    /// Thời lượng (ms).
    pub duration_ms: u64,
    /// `0` → mặc định zca-js 1280.
    pub width: u32,
    /// `0` → mặc định zca-js 720.
    pub height: u32,
    /// Cỡ tệp video (byte).
    pub file_size: u64,
    /// Chú thích (`title`); rỗng = không có. zca-js chưa hỗ trợ @nhắc tên cho video.
    pub caption: String,
}

/// Tin thoại: URL tệp âm thanh (từ `file_done`) và cỡ tệp.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoiceMessage {
    pub voice_url: String,
    pub file_size: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct VoiceMsgInfo<'a> {
    voice_url: &'a str,
    m4a_url: &'a str,
    file_size: u64,
}

/// Params `sendVideo` (thứ tự khoá như zca-js).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct VideoParams<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    to_id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    grid: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    visibility: Option<u8>,
    client_id: String,
    ttl: i64,
    zsource: i32,
    msg_type: u8,
    msg_info: String,
    imei: &'a str,
}

/// Params `sendVoice` (thứ tự khoá như zca-js: `clientId` sau `msgType`).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct VoiceParams<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    to_id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    grid: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    visibility: Option<u8>,
    ttl: i64,
    zsource: i32,
    msg_type: u8,
    client_id: String,
    msg_info: String,
    imei: &'a str,
}

fn json_string<T: Serialize>(v: &T) -> Result<String> {
    serde_json::to_string(v).map_err(|e| Error::Decode(e.to_string()))
}

fn video_params<'a>(
    v: &VideoMessage,
    thread_id: &'a str,
    kind: ThreadType,
    client_id: i64,
    imei: &'a str,
) -> Result<VideoParams<'a>> {
    let group = kind == ThreadType::Group;
    let info = VideoMsgInfo {
        video_url: &v.video_url,
        thumb_url: &v.thumb_url,
        duration: v.duration_ms,
        width: if v.width == 0 { 1280 } else { v.width },
        height: if v.height == 0 { 720 } else { v.height },
        file_size: v.file_size,
        properties: VideoProps {
            color: -1,
            size: -1,
            kind: 1003,
            sub_type: 0,
            ext: VideoPropsExt {
                s_src_type: -1,
                s_src_str: "",
                msg_warning_type: 0,
            },
        },
        title: &v.caption,
    };
    Ok(VideoParams {
        to_id: (!group).then_some(thread_id),
        grid: group.then_some(thread_id),
        visibility: group.then_some(0),
        client_id: client_id.to_string(),
        ttl: 0,
        zsource: 704,
        msg_type: 5,
        msg_info: json_string(&info)?,
        imei,
    })
}

fn voice_params<'a>(
    v: &VoiceMessage,
    thread_id: &'a str,
    kind: ThreadType,
    client_id: i64,
    imei: &'a str,
) -> Result<VoiceParams<'a>> {
    let group = kind == ThreadType::Group;
    let info = VoiceMsgInfo {
        voice_url: &v.voice_url,
        m4a_url: &v.voice_url,
        file_size: v.file_size,
    };
    Ok(VoiceParams {
        to_id: (!group).then_some(thread_id),
        grid: group.then_some(thread_id),
        visibility: group.then_some(0),
        ttl: 0,
        zsource: -1,
        msg_type: 3,
        client_id: client_id.to_string(),
        msg_info: json_string(&info)?,
        imei,
    })
}

// ================================================================ API

impl Zalo {
    /// `sendVideo`: gửi tin video (xem được ngay trên điện thoại) từ URL đã tải lên.
    /// `client_id` (ms) thành `cliMsgId` của tin.
    pub async fn send_video(
        &self,
        video: &VideoMessage,
        thread_id: &str,
        kind: ThreadType,
        client_id: i64,
    ) -> Result<MessageRef> {
        if thread_id.is_empty() {
            return Err(missing("threadId"));
        }
        if video.video_url.is_empty() || video.thumb_url.is_empty() {
            return Err(missing("videoUrl / thumbUrl"));
        }
        let params = video_params(video, thread_id, kind, client_id, &self.session.imei)?;
        self.post_forward(kind, &params, client_id).await
    }

    /// `sendVoice`: gửi tin nhắn thoại từ URL tệp âm thanh đã tải lên (nên là M4A/AAC).
    pub async fn send_voice(
        &self,
        voice: &VoiceMessage,
        thread_id: &str,
        kind: ThreadType,
        client_id: i64,
    ) -> Result<MessageRef> {
        if thread_id.is_empty() {
            return Err(missing("threadId"));
        }
        if voice.voice_url.is_empty() {
            return Err(missing("voiceUrl"));
        }
        let params = voice_params(voice, thread_id, kind, client_id, &self.session.imei)?;
        self.post_forward(kind, &params, client_id).await
    }

    /// POST `file[0]/api/{message|group}/forward?zpw_ver&zpw_type`, body form `params=enc`.
    async fn post_forward<T: Serialize>(
        &self,
        kind: ThreadType,
        params: &T,
        client_id: i64,
    ) -> Result<MessageRef> {
        let base = attachment_url(self.session.service("file")?, kind, "forward");
        let url = self.make_url(&base, &[])?;
        let enc = encrypt(self, params)?;
        let resp = self
            .http
            .post(url)
            .headers(api_headers())
            .form(&[("params", enc)])
            .send()
            .await?;
        let data = self.resolve(http::json(resp).await?, true)?;
        Ok(MessageRef {
            msg_id: parse_msg_id(&data)?,
            cli_msg_id: client_id.to_string(),
        })
    }
}

// ================================================================ test

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn video() -> VideoMessage {
        VideoMessage {
            video_url: "https://v/x.mp4".into(),
            thumb_url: "https://t/x.jpg".into(),
            duration_ms: 5500,
            width: 720,
            height: 1280,
            file_size: 12345,
            caption: "phim".into(),
        }
    }

    #[test]
    fn video_json_user() {
        let p = video_params(&video(), "123", ThreadType::User, 1700, "IMEI").unwrap();
        assert_eq!(
            serde_json::to_string(&p).unwrap(),
            r#"{"toId":"123","clientId":"1700","ttl":0,"zsource":704,"msgType":5,"msgInfo":"{\"videoUrl\":\"https://v/x.mp4\",\"thumbUrl\":\"https://t/x.jpg\",\"duration\":5500,\"width\":720,\"height\":1280,\"fileSize\":12345,\"properties\":{\"color\":-1,\"size\":-1,\"type\":1003,\"subType\":0,\"ext\":{\"sSrcType\":-1,\"sSrcStr\":\"\",\"msg_warning_type\":0}},\"title\":\"phim\"}","imei":"IMEI"}"#
        );
    }

    #[test]
    fn video_json_group_defaults() {
        let v = VideoMessage {
            width: 0,
            height: 0,
            caption: String::new(),
            ..video()
        };
        let p = video_params(&v, "9", ThreadType::Group, 1, "I").unwrap();
        let s = serde_json::to_string(&p).unwrap();
        assert!(
            s.starts_with(r#"{"grid":"9","visibility":0,"clientId":"1","ttl":0,"#),
            "{s}"
        );
        let j: Value = serde_json::from_str(&s).unwrap();
        assert!(j.get("toId").is_none());
        let info: Value = serde_json::from_str(j["msgInfo"].as_str().unwrap()).unwrap();
        assert_eq!(
            (info["width"].as_u64(), info["height"].as_u64()),
            (Some(1280), Some(720))
        );
        assert_eq!(info["title"], "");
    }

    #[test]
    fn voice_json() {
        let v = VoiceMessage {
            voice_url: "https://f/a.m4a".into(),
            file_size: 4096,
        };
        let p = voice_params(&v, "123", ThreadType::User, 1700, "IMEI").unwrap();
        assert_eq!(
            serde_json::to_string(&p).unwrap(),
            r#"{"toId":"123","ttl":0,"zsource":-1,"msgType":3,"clientId":"1700","msgInfo":"{\"voiceUrl\":\"https://f/a.m4a\",\"m4aUrl\":\"https://f/a.m4a\",\"fileSize\":4096}","imei":"IMEI"}"#
        );
        let p = voice_params(&v, "9", ThreadType::Group, 1, "I").unwrap();
        assert!(serde_json::to_string(&p).unwrap().starts_with(
            r#"{"grid":"9","visibility":0,"ttl":0,"zsource":-1,"msgType":3,"clientId":"1","#
        ));
    }

    fn boxed(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut b = ((payload.len() + 8) as u32).to_be_bytes().to_vec();
        b.extend(kind);
        b.extend(payload);
        b
    }

    fn mp4(sample_entry: &[u8; 4]) -> Vec<u8> {
        let mut f = boxed(b"ftyp", b"M4A \0\0\0\0isomiso2");
        // moov > trak > mdia > minf > stbl > stsd > <entry> (rút gọn: chỉ cần có tên entry).
        let stsd = boxed(b"stsd", &boxed(sample_entry, &[0; 8]));
        f.extend(boxed(b"moov", &boxed(b"trak", &stsd)));
        f.extend(boxed(b"mdat", b"Opus mp4a random data"));
        f
    }

    #[test]
    fn audio_formats() {
        assert_eq!(audio_format(&mp4(b"mp4a")), AudioFormat::M4aAac);
        assert!(AudioFormat::M4aAac.is_voice_playable());
        // `Opus` trong mdat không làm nhầm; chỉ xét moov.
        assert_eq!(audio_format(&mp4(b"Opus")), AudioFormat::Mp4Opus);
        assert!(!AudioFormat::Mp4Opus.is_voice_playable());
        assert_eq!(audio_format(&mp4(b"abcd")), AudioFormat::Mp4Unknown);
        // Chỉ có ftyp (cụt).
        assert_eq!(
            audio_format(&boxed(b"ftyp", b"isom")),
            AudioFormat::Mp4Unknown
        );
        assert_eq!(
            audio_format(&[0x1A, 0x45, 0xDF, 0xA3, 1, 2]),
            AudioFormat::WebM
        );
        assert_eq!(audio_format(b"OggS\0\x02"), AudioFormat::Ogg);
        assert_eq!(audio_format(b"ID3\x04"), AudioFormat::Unknown);
        assert_eq!(audio_format(&[]), AudioFormat::Unknown);
        // Box cỡ hỏng không gây panic.
        let mut bad = boxed(b"ftyp", b"isom");
        bad.extend([0, 0, 0, 3, b'm', b'o', b'o', b'v']);
        assert_eq!(audio_format(&bad), AudioFormat::Mp4Unknown);
        let mut huge = boxed(b"ftyp", b"isom");
        huge.extend([
            0xFF, 0xFF, 0xFF, 0xFF, b'm', b'o', b'o', b'v', b'm', b'p', b'4', b'a',
        ]);
        assert_eq!(audio_format(&huge), AudioFormat::M4aAac);
        assert!(is_mp4(&mp4(b"mp4a")));
        assert!(!is_mp4(b"RIFF"));
    }
}
