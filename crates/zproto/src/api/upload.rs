//! Gửi ảnh/tệp: `uploadAttachment` + gửi tin đính kèm (`docs/protocol-notes.md` mục 7).
//!
//! Luồng (mỗi tệp một tin):
//! 1. [`Zalo::upload_attachment`] tải tệp lên theo chunk (tuần tự; zca-js bắn song song).
//!    - Ảnh (`jpg|jpeg|png|webp`) → [`Uploaded::Image`] có ngay URL.
//!    - Tệp khác (kể cả `mp4`, `gif`) → [`Uploaded::File`] chứa [`PendingFile`]: Zalo chỉ trả
//!      `fileId`, URL tới **sau** qua WebSocket (`cmd 601`, `act_type == "file_done"`,
//!      [`crate::Event::FileDone`]). Bên gọi phải có listener đang chạy, đưa mọi `FileDone`
//!      vào một [`FileDoneWaiters`] rồi `wait(file_id)` (có timeout) → [`PendingFile::complete`].
//! 2. [`Zalo::send_image`] / [`Zalo::send_image_with`] / [`Zalo::send_file`] gửi tin cho phần
//!    đã tải lên. Album (≥ 2 ảnh gửi cùng lúc) = mỗi ảnh một tin mang cùng `groupLayoutId`
//!    ([`AlbumSlot`]); chú thích một ảnh đơn nằm ở `desc` (+ `mentionInfo` trong nhóm).
//!
//! Giới hạn kích thước/chunk/đuôi cấm lấy từ `settings.features.sharefile`
//! ([`ShareFileLimits`]). Kích thước ảnh đọc từ header PNG/JPEG/GIF/WebP ([`image_info`]),
//! không giải mã ảnh. Chưa làm: GIF động (mục 7.4) — GIF được gửi như tệp.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use md5::{Digest, Md5};
use rand::Rng;
use reqwest::header::{CONTENT_TYPE, HeaderValue};
use serde::{Serialize, Serializer};
use serde_json::Value;
use tokio::sync::oneshot;

use super::Zalo;
use super::friend::{encrypt, missing};
use super::message::{MessageRef, mention_info, parse_msg_id};
use crate::context::value_to_id;
use crate::http::{self, api_headers};
use crate::types::{Mention, ThreadType};
use crate::{Error, Result};

/// zca-js giữ callback `file_done` 5 phút.
pub const FILE_DONE_TIMEOUT: Duration = Duration::from_secs(300);

// ================================================================ giới hạn

/// Giới hạn gửi tệp (`settings.features.sharefile`, mục 7.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShareFileLimits {
    /// `max_file`: số tệp tối đa mỗi lần gửi.
    pub max_file: usize,
    /// `max_size_share_file_v3` (MB) đổi ra byte.
    pub max_size: u64,
    /// `chunk_size_file` (byte).
    pub chunk_size: usize,
    /// `restricted_ext_file`: đuôi cấm (chữ thường, không dấu chấm).
    pub restricted_ext: Vec<String>,
}

impl Default for ShareFileLimits {
    /// Dùng khi settings thiếu trường (zca-js sẽ lỗi; Nhắn chọn giá trị an toàn).
    fn default() -> Self {
        Self {
            max_file: 10,
            max_size: 100 * 1024 * 1024,
            chunk_size: 3 * 1024 * 1024,
            restricted_ext: Vec::new(),
        }
    }
}

impl ShareFileLimits {
    /// Đọc từ toàn bộ object settings của phiên (`Session::settings`).
    pub fn from_settings(settings: &Value) -> Self {
        let d = Self::default();
        let Some(sf) = settings.pointer("/features/sharefile") else {
            return d;
        };
        let num = |k: &str| {
            sf.get(k).and_then(|v| {
                v.as_u64()
                    .or_else(|| v.as_f64().map(|f| f as u64))
                    .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
            })
        };
        Self {
            max_file: num("max_file")
                .filter(|&n| n > 0)
                .map_or(d.max_file, |n| n as usize),
            max_size: num("max_size_share_file_v3")
                .filter(|&n| n > 0)
                .map_or(d.max_size, |mb| mb * 1024 * 1024),
            chunk_size: num("chunk_size_file")
                .filter(|&n| n > 0)
                .map_or(d.chunk_size, |n| n as usize),
            restricted_ext: sf
                .get("restricted_ext_file")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(|s| s.trim_start_matches('.').to_ascii_lowercase())
                        .collect()
                })
                .unwrap_or_default(),
        }
    }

    /// Số tệp một lần gửi có vượt `max_file` không.
    pub fn check_count(&self, count: usize) -> Result<()> {
        if count == 0 {
            return Err(missing("tệp"));
        }
        if count > self.max_file {
            return Err(Error::InvalidInput(format!(
                "mỗi lần gửi tối đa {} tệp",
                self.max_file
            )));
        }
        Ok(())
    }

    /// Kiểm tra một tệp: không rỗng, không quá cỡ, đuôi không bị cấm.
    pub fn check_file(&self, file_name: &str, size: u64) -> Result<()> {
        if file_name.is_empty() {
            return Err(missing("tên tệp"));
        }
        if size == 0 {
            return Err(Error::InvalidInput(format!("tệp {file_name} rỗng")));
        }
        if size > self.max_size {
            return Err(Error::InvalidInput(format!(
                "tệp {file_name} vượt quá {} MB",
                self.max_size / (1024 * 1024)
            )));
        }
        let ext = file_extension(file_name);
        if self.restricted_ext.contains(&ext) {
            return Err(Error::InvalidInput(format!(
                "Zalo không cho gửi tệp đuôi .{ext}"
            )));
        }
        Ok(())
    }
}

// ================================================================ phân loại, chunk

/// Đuôi tệp (chữ thường, không dấu chấm) như `path.extname(name).slice(1)`:
/// `"a.tar.gz"` → `"gz"`, `".bashrc"`/`"README"` → `""`.
pub fn file_extension(file_name: &str) -> String {
    let base = file_name.rsplit(['/', '\\']).next().unwrap_or(file_name);
    match base.rfind('.') {
        Some(i) if i > 0 => base[i + 1..].to_ascii_lowercase(),
        _ => String::new(),
    }
}

/// Loại đính kèm theo đuôi tệp (mục 7.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachmentKind {
    /// `jpg|jpeg|png|webp` → `photo_original/upload`.
    Image,
    /// `mp4` → `asyncfile/upload` (gửi như tệp).
    Video,
    /// Còn lại → `asyncfile/upload`.
    Other,
}

impl AttachmentKind {
    pub fn from_file_name(file_name: &str) -> Self {
        match file_extension(file_name).as_str() {
            "jpg" | "jpeg" | "png" | "webp" => Self::Image,
            "mp4" => Self::Video,
            _ => Self::Other,
        }
    }

    fn upload_path(self) -> &'static str {
        match self {
            Self::Image => "photo_original/upload",
            Self::Video | Self::Other => "asyncfile/upload",
        }
    }
}

/// Số chunk `ceil(size / chunk_size)`.
pub fn chunk_count(size: usize, chunk_size: usize) -> usize {
    size.div_ceil(chunk_size.max(1))
}

/// Khoảng byte của chunk thứ `index` (từ 0).
pub fn chunk_range(index: usize, size: usize, chunk_size: usize) -> Range<usize> {
    let chunk_size = chunk_size.max(1);
    let start = (index * chunk_size).min(size);
    start..(start + chunk_size).min(size)
}

/// md5 hex của toàn bộ tệp (`checksum` khi gửi tệp).
pub fn md5_hex(bytes: &[u8]) -> String {
    hex::encode(Md5::digest(bytes))
}

// ================================================================ kích thước ảnh

/// Định dạng ảnh nhận ra từ header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    Png,
    Jpeg,
    Gif,
    Webp,
}

impl ImageFormat {
    /// Đuôi tệp chuẩn.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Gif => "gif",
            Self::Webp => "webp",
        }
    }
}

/// Định dạng + kích thước (px) đọc từ header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageInfo {
    pub format: ImageFormat,
    pub width: u32,
    pub height: u32,
}

/// Đọc định dạng và kích thước ảnh PNG/JPEG/GIF/WebP từ header (không giải mã ảnh).
/// `None` nếu không nhận ra hoặc header hỏng. Không xét hướng xoay EXIF (giống zca-js).
pub fn image_info(b: &[u8]) -> Option<ImageInfo> {
    let (format, width, height) = if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        if b.get(12..16)? != b"IHDR" {
            return None;
        }
        (ImageFormat::Png, be32(b, 16)?, be32(b, 20)?)
    } else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        (
            ImageFormat::Gif,
            u32::from(le16(b, 6)?),
            u32::from(le16(b, 8)?),
        )
    } else if b.starts_with(&[0xFF, 0xD8]) {
        let (w, h) = jpeg_size(b)?;
        (ImageFormat::Jpeg, w, h)
    } else if b.get(0..4)? == b"RIFF" && b.get(8..12)? == b"WEBP" {
        let (w, h) = webp_size(b)?;
        (ImageFormat::Webp, w, h)
    } else {
        return None;
    };
    (width > 0 && height > 0).then_some(ImageInfo {
        format,
        width,
        height,
    })
}

fn be16(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_be_bytes(b.get(i..i + 2)?.try_into().ok()?))
}

fn be32(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?))
}

fn le16(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?))
}

fn le24(b: &[u8], i: usize) -> Option<u32> {
    let s = b.get(i..i + 3)?;
    Some(u32::from(s[0]) | u32::from(s[1]) << 8 | u32::from(s[2]) << 16)
}

fn le32(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?))
}

/// Duyệt marker tới SOFn (trừ DHT `C4`, JPG `C8`, DAC `CC`).
fn jpeg_size(b: &[u8]) -> Option<(u32, u32)> {
    let mut i = 2;
    loop {
        // Bỏ byte đệm 0xFF.
        while *b.get(i)? != 0xFF {
            i += 1;
        }
        while *b.get(i)? == 0xFF {
            i += 1;
        }
        let marker = *b.get(i)?;
        i += 1;
        match marker {
            0x01 | 0xD0..=0xD8 => continue,
            0xD9 | 0xDA => return None,
            _ => {}
        }
        let len = usize::from(be16(b, i)?);
        if len < 2 {
            return None;
        }
        if matches!(marker, 0xC0..=0xCF) && !matches!(marker, 0xC4 | 0xC8 | 0xCC) {
            let h = be16(b, i + 3)?;
            let w = be16(b, i + 5)?;
            return Some((u32::from(w), u32::from(h)));
        }
        i += len;
    }
}

fn webp_size(b: &[u8]) -> Option<(u32, u32)> {
    let fourcc = b.get(12..16)?;
    let d = 20;
    match fourcc {
        b"VP8 " => {
            if b.get(d + 3..d + 6)? != [0x9D, 0x01, 0x2A] {
                return None;
            }
            Some((
                u32::from(le16(b, d + 6)? & 0x3FFF),
                u32::from(le16(b, d + 8)? & 0x3FFF),
            ))
        }
        b"VP8L" => {
            if *b.get(d)? != 0x2F {
                return None;
            }
            let bits = le32(b, d + 1)?;
            Some(((bits & 0x3FFF) + 1, ((bits >> 14) & 0x3FFF) + 1))
        }
        b"VP8X" => Some((le24(b, d + 4)? + 1, le24(b, d + 7)? + 1)),
        _ => None,
    }
}

// ================================================================ kết quả upload

/// Ảnh đã tải lên (đủ để [`Zalo::send_image`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadedImage {
    pub photo_id: String,
    pub normal_url: String,
    pub hd_url: String,
    pub thumb_url: String,
    pub client_file_id: String,
    pub width: u32,
    pub height: u32,
    pub total_size: u64,
}

/// Tệp đã tải lên nhưng chưa có URL: chờ `file_done` có cùng `file_id`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingFile {
    pub file_id: String,
    pub client_file_id: String,
    pub file_name: String,
    pub total_size: u64,
    /// md5 hex toàn bộ tệp.
    pub checksum: String,
}

impl PendingFile {
    /// Gắn URL nhận từ `file_done`.
    pub fn complete(self, file_url: impl Into<String>) -> UploadedFile {
        UploadedFile {
            file_id: self.file_id,
            file_url: file_url.into(),
            client_file_id: self.client_file_id,
            file_name: self.file_name,
            total_size: self.total_size,
            checksum: self.checksum,
        }
    }
}

/// Tệp đã tải lên và có URL (đủ để [`Zalo::send_file`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadedFile {
    pub file_id: String,
    pub file_url: String,
    pub client_file_id: String,
    pub file_name: String,
    pub total_size: u64,
    pub checksum: String,
}

/// Kết quả [`Zalo::upload_attachment`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Uploaded {
    Image(UploadedImage),
    File(PendingFile),
}

// ================================================================ chờ file_done

/// Nơi gặp nhau giữa luồng upload và event `file_done` của listener (zca-js `uploadCallbacks`).
///
/// Listener (hoặc vòng event của bên gọi) gọi [`Self::notify`] cho mỗi
/// [`crate::Event::FileDone`]; luồng gửi gọi [`Self::wait`] với `file_id` vừa nhận. `file_done`
/// tới **trước** khi kịp `wait` vẫn được giữ lại (tối đa 5 phút) nên không bị lỡ.
#[derive(Debug, Default)]
pub struct FileDoneWaiters {
    state: Mutex<WaitState>,
}

#[derive(Debug, Default)]
struct WaitState {
    waiting: HashMap<String, oneshot::Sender<String>>,
    early: HashMap<String, (String, Instant)>,
}

/// Số `file_done` "tới sớm" giữ lại tối đa.
const EARLY_CAP: usize = 64;

impl FileDoneWaiters {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, WaitState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Báo `file_done`. Trả `true` nếu có luồng đang chờ `file_id` này.
    pub fn notify(&self, file_id: &str, file_url: &str) -> bool {
        let mut st = self.lock();
        if let Some(tx) = st.waiting.remove(file_id)
            && tx.send(file_url.to_owned()).is_ok()
        {
            return true;
        }
        let now = Instant::now();
        st.early
            .retain(|_, (_, at)| now.duration_since(*at) < FILE_DONE_TIMEOUT);
        if st.early.len() >= EARLY_CAP
            && let Some(oldest) = st
                .early
                .iter()
                .min_by_key(|(_, (_, at))| *at)
                .map(|(k, _)| k.clone())
        {
            st.early.remove(&oldest);
        }
        st.early
            .insert(file_id.to_owned(), (file_url.to_owned(), now));
        false
    }

    /// Chờ URL của `file_id` (tối đa `timeout`).
    pub async fn wait(&self, file_id: &str, timeout: Duration) -> Result<String> {
        let rx = {
            let mut st = self.lock();
            if let Some((url, _)) = st.early.remove(file_id) {
                return Ok(url);
            }
            let (tx, rx) = oneshot::channel();
            st.waiting.insert(file_id.to_owned(), tx);
            rx
        };
        let res = tokio::time::timeout(timeout, rx).await;
        self.lock().waiting.remove(file_id);
        match res {
            Ok(Ok(url)) if !url.is_empty() => Ok(url),
            Ok(Ok(_)) => Err(Error::Decode("file_done thiếu URL".into())),
            Ok(Err(_)) => Err(Error::WebSocket("ngừng chờ file_done".into())),
            Err(_) => Err(Error::WebSocket(
                "quá thời gian chờ Zalo xử lý tệp (listener có đang chạy?)".into(),
            )),
        }
    }
}

// ================================================================ tham số (thuần)

/// ID dạng số nếu được, ngược lại chuỗi (zca-js gửi lại `clientFileId` dạng số).
struct NumOrStr<'a>(&'a str);

impl Serialize for NumOrStr<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        match self.0.parse::<i64>() {
            Ok(n) if n.to_string() == self.0 => s.serialize_i64(n),
            _ => s.serialize_str(self.0),
        }
    }
}

/// Tham số mỗi chunk upload (thứ tự khoá như zca-js: `toid|grid` trước).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct UploadParams<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    grid: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    toid: Option<&'a str>,
    total_chunk: usize,
    file_name: &'a str,
    client_id: i64,
    total_size: u64,
    imei: &'a str,
    #[serde(rename = "isE2EE")]
    is_e2ee: u8,
    jxl: u8,
    chunk_id: usize,
}

#[allow(clippy::too_many_arguments)]
fn upload_params<'a>(
    thread_id: &'a str,
    kind: ThreadType,
    file_name: &'a str,
    total_size: u64,
    chunk_size: usize,
    client_id: i64,
    imei: &'a str,
) -> UploadParams<'a> {
    let group = kind == ThreadType::Group;
    UploadParams {
        grid: group.then_some(thread_id),
        toid: (!group).then_some(thread_id),
        total_chunk: chunk_count(total_size as usize, chunk_size),
        file_name,
        client_id,
        total_size,
        imei,
        is_e2ee: 0,
        jxl: 0,
        chunk_id: 1,
    }
}

/// `type` trên query khi upload: nhóm `"11"`, 1-1 `"2"`.
fn upload_type_param(kind: ThreadType) -> &'static str {
    match kind {
        ThreadType::Group => "11",
        ThreadType::User => "2",
    }
}

/// `file[0]/api/{message|group}/<path>`.
pub(super) fn attachment_url(file_service: &str, kind: ThreadType, path: &str) -> String {
    let scope = match kind {
        ThreadType::Group => "group",
        ThreadType::User => "message",
    };
    format!("{file_service}/api/{scope}/{path}")
}

/// Boundary kiểu thư viện `form-data`: 26 dấu `-` + 24 chữ số ngẫu nhiên.
pub(super) fn new_boundary() -> String {
    let mut rng = rand::rng();
    let digits: String = (0..24)
        .map(|_| char::from(b'0' + rng.random_range(0..10u8)))
        .collect();
    format!("{}{digits}", "-".repeat(26))
}

/// Thân `multipart/form-data` một trường tệp (`Content-Type: application/octet-stream`).
/// Tên tệp giữ nguyên UTF-8; `"`, CR, LF được percent-encode như trình duyệt.
fn multipart_body(boundary: &str, field: &str, file_name: &str, data: &[u8]) -> Vec<u8> {
    multipart_body_typed(boundary, field, file_name, "application/octet-stream", data)
}

/// Như [`multipart_body`] với `Content-Type` của phần tệp tuỳ chọn (vd `image/jpeg`).
pub(super) fn multipart_body_typed(
    boundary: &str,
    field: &str,
    file_name: &str,
    content_type: &str,
    data: &[u8],
) -> Vec<u8> {
    let safe = file_name
        .replace('"', "%22")
        .replace('\r', "%0D")
        .replace('\n', "%0A");
    let mut out = Vec::with_capacity(data.len() + 256);
    out.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"{field}\"; \
             filename=\"{safe}\"\r\nContent-Type: {content_type}\r\n\r\n"
        )
        .as_bytes(),
    );
    out.extend_from_slice(data);
    out.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    out
}

/// Phần cần đọc từ response mỗi chunk. `-1` (số hoặc chuỗi) = chưa có.
#[derive(Debug, Default, Clone, PartialEq)]
struct ChunkReply {
    photo_id: Option<String>,
    file_id: Option<String>,
    normal_url: String,
    hd_url: String,
    thumb_url: String,
    client_file_id: Option<String>,
}

impl ChunkReply {
    fn parse(data: &Value) -> Self {
        let id = |k: &str| {
            data.get(k)
                .and_then(value_to_id)
                .filter(|s| !s.is_empty() && s != "-1")
        };
        let s = |k: &str| {
            data.get(k)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        Self {
            photo_id: id("photoId"),
            file_id: id("fileId"),
            normal_url: s("normalUrl"),
            hd_url: s("hdUrl"),
            thumb_url: s("thumbUrl"),
            client_file_id: data.get("clientFileId").and_then(value_to_id),
        }
    }
}

/// Vị trí một ảnh trong album (zca-js `handleAttachment` khi gửi > 1 ảnh): mọi ảnh của album
/// mang cùng `groupLayoutId`, `idInGroup` từ 0, `totalItemInGroup` = số ảnh.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlbumSlot {
    /// zca-js: `Date.now().toString()` lúc gửi.
    pub group_layout_id: String,
    pub index: u32,
    pub total: u32,
}

/// Tuỳ chọn gửi ảnh ([`Zalo::send_image_with`]).
#[derive(Debug, Clone, Copy, Default)]
pub struct ImageSendOptions<'a> {
    /// Chú thích (`desc`); rỗng = không có.
    pub caption: &'a str,
    /// `@nhắc tên` trong chú thích (vị trí UTF-16). Như zca-js: chỉ dùng cho **nhóm** và **ảnh
    /// đơn** (album bỏ qua — zca-js gửi chú thích album thành tin chữ riêng).
    pub mentions: &'a [Mention],
    /// `Some` = ảnh thuộc album.
    pub album: Option<&'a AlbumSlot>,
}

/// Params gửi một ảnh (`photo_original/send`, mục 7.3).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ImageSendParams<'a> {
    photo_id: &'a str,
    client_id: String,
    desc: &'a str,
    width: u32,
    height: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    toid: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    grid: Option<&'a str>,
    raw_url: &'a str,
    hd_url: &'a str,
    thumb_url: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    ori_url: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    normal_url: Option<&'a str>,
    hd_size: String,
    zsource: i32,
    ttl: i64,
    jcp: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    group_layout_id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    is_group_layout: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    id_in_group: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    total_item_in_group: Option<u32>,
    /// `{"groupMediaMsg":{"groupLayoutId":"<id>"}}` (chuỗi JSON).
    #[serde(skip_serializing_if = "Option::is_none")]
    ext_msg_prop: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mention_info: Option<String>,
}

fn image_send_params<'a>(
    img: &'a UploadedImage,
    opts: &ImageSendOptions<'a>,
    thread_id: &'a str,
    kind: ThreadType,
    client_id: i64,
) -> Result<ImageSendParams<'a>> {
    let group = kind == ThreadType::Group;
    let album = opts.album;
    // zca-js: `isMentionsValid && canBeDesc && !quote` — nhóm, đúng một ảnh.
    let mention_info = match album {
        Some(_) => None,
        None => mention_info(opts.caption, opts.mentions, kind)?,
    };
    Ok(ImageSendParams {
        photo_id: &img.photo_id,
        client_id: client_id.to_string(),
        desc: opts.caption,
        width: img.width,
        height: img.height,
        toid: (!group).then_some(thread_id),
        grid: group.then_some(thread_id),
        raw_url: &img.normal_url,
        hd_url: &img.hd_url,
        thumb_url: &img.thumb_url,
        ori_url: group.then_some(img.normal_url.as_str()),
        normal_url: (!group).then_some(img.normal_url.as_str()),
        hd_size: img.total_size.to_string(),
        zsource: -1,
        ttl: 0,
        jcp: r#"{"convertible":"jxl"}"#,
        group_layout_id: album.map(|a| a.group_layout_id.as_str()),
        is_group_layout: album.map(|_| 1),
        id_in_group: album.map(|a| a.index),
        total_item_in_group: album.map(|a| a.total),
        ext_msg_prop: album.map(|a| {
            format!(
                r#"{{"groupMediaMsg":{{"groupLayoutId":"{}"}}}}"#,
                a.group_layout_id
            )
        }),
        mention_info,
    })
}

/// Params gửi một tệp (`asyncfile/msg`, mục 7.3). `extention` đúng chính tả của Zalo.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FileSendParams<'a> {
    file_id: &'a str,
    checksum: &'a str,
    checksum_sha: &'static str,
    extention: String,
    total_size: u64,
    file_name: &'a str,
    client_id: NumOrStr<'a>,
    f_type: u8,
    file_count: u8,
    fdata: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    toid: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    grid: Option<&'a str>,
    file_url: &'a str,
    zsource: i32,
    ttl: i64,
}

fn file_send_params<'a>(
    file: &'a UploadedFile,
    thread_id: &'a str,
    kind: ThreadType,
) -> FileSendParams<'a> {
    let group = kind == ThreadType::Group;
    FileSendParams {
        file_id: &file.file_id,
        checksum: &file.checksum,
        checksum_sha: "",
        extention: file_extension(&file.file_name),
        total_size: file.total_size,
        file_name: &file.file_name,
        client_id: NumOrStr(&file.client_file_id),
        f_type: 1,
        file_count: 0,
        fdata: "{}",
        toid: (!group).then_some(thread_id),
        grid: group.then_some(thread_id),
        file_url: &file.file_url,
        zsource: -1,
        ttl: 0,
    }
}

// ================================================================ API

impl Zalo {
    /// Giới hạn gửi tệp của phiên này.
    pub fn share_file_limits(&self) -> ShareFileLimits {
        ShareFileLimits::from_settings(&self.session.settings)
    }

    /// `uploadAttachment` cho **một** tệp. `client_id` (ms) thành `clientId` của upload —
    /// với tệp, Zalo trả lại nó làm `clientFileId` và [`Self::send_file`] dùng làm `cliMsgId`.
    ///
    /// Ảnh cần đuôi `jpg|jpeg|png|webp` và header đọc được ([`image_info`]).
    /// Tệp khác trả [`Uploaded::File`]: chờ `file_done` (xem [`FileDoneWaiters`]).
    pub async fn upload_attachment(
        &self,
        file_name: &str,
        bytes: &[u8],
        thread_id: &str,
        kind: ThreadType,
        client_id: i64,
    ) -> Result<Uploaded> {
        if thread_id.is_empty() {
            return Err(missing("threadId"));
        }
        let limits = self.share_file_limits();
        let size = bytes.len() as u64;
        limits.check_file(file_name, size)?;
        let att = AttachmentKind::from_file_name(file_name);
        let image = match att {
            AttachmentKind::Image => Some(image_info(bytes).ok_or_else(|| {
                Error::InvalidInput(format!("không đọc được kích thước ảnh {file_name}"))
            })?),
            _ => None,
        };

        let base = attachment_url(self.session.service("file")?, kind, att.upload_path());
        let mut params = upload_params(
            thread_id,
            kind,
            file_name,
            size,
            limits.chunk_size,
            client_id,
            &self.session.imei,
        );
        let mut got: Option<ChunkReply> = None;
        for i in 0..params.total_chunk {
            params.chunk_id = i + 1;
            let url = self.make_url(
                &base,
                &[
                    ("type", upload_type_param(kind).to_owned()),
                    ("params", encrypt(self, &params)?),
                ],
            )?;
            let boundary = new_boundary();
            let range = chunk_range(i, bytes.len(), limits.chunk_size);
            let body = multipart_body(&boundary, "chunkContent", file_name, &bytes[range]);
            let mut headers = api_headers();
            headers.insert(
                CONTENT_TYPE,
                HeaderValue::from_str(&format!("multipart/form-data; boundary={boundary}"))
                    .map_err(|e| Error::Decode(e.to_string()))?,
            );
            let resp = self
                .http
                .post(url)
                .headers(headers)
                .body(body)
                .send()
                .await?;
            let data = self.resolve(http::json(resp).await?, true)?;
            let reply = ChunkReply::parse(&data);
            let done = match att {
                AttachmentKind::Image => reply.photo_id.is_some(),
                _ => reply.file_id.is_some(),
            };
            if done {
                got = Some(reply);
            }
        }
        let reply =
            got.ok_or_else(|| Error::Decode("upload: Zalo không trả photoId/fileId".into()))?;
        let client_file_id = reply
            .client_file_id
            .clone()
            .unwrap_or_else(|| client_id.to_string());
        Ok(match image {
            Some(info) => Uploaded::Image(UploadedImage {
                photo_id: reply.photo_id.unwrap_or_default(),
                normal_url: reply.normal_url,
                hd_url: reply.hd_url,
                thumb_url: reply.thumb_url,
                client_file_id,
                width: info.width,
                height: info.height,
                total_size: size,
            }),
            None => Uploaded::File(PendingFile {
                file_id: reply.file_id.unwrap_or_default(),
                client_file_id,
                file_name: file_name.to_owned(),
                total_size: size,
                checksum: md5_hex(bytes),
            }),
        })
    }

    /// Gửi tin ảnh đã tải lên, `caption` (có thể rỗng) làm chú thích. `client_id` (ms) thành
    /// `cliMsgId` của tin.
    pub async fn send_image(
        &self,
        image: &UploadedImage,
        caption: &str,
        thread_id: &str,
        kind: ThreadType,
        client_id: i64,
    ) -> Result<MessageRef> {
        let opts = ImageSendOptions {
            caption,
            ..ImageSendOptions::default()
        };
        self.send_image_with(image, &opts, thread_id, kind, client_id)
            .await
    }

    /// Như [`Self::send_image`] kèm `@nhắc tên` trong chú thích và/hoặc vị trí trong album.
    /// Album: gọi lần lượt cho từng ảnh với cùng [`AlbumSlot::group_layout_id`].
    pub async fn send_image_with(
        &self,
        image: &UploadedImage,
        opts: &ImageSendOptions<'_>,
        thread_id: &str,
        kind: ThreadType,
        client_id: i64,
    ) -> Result<MessageRef> {
        if thread_id.is_empty() {
            return Err(missing("threadId"));
        }
        let params = image_send_params(image, opts, thread_id, kind, client_id)?;
        let base = attachment_url(self.session.service("file")?, kind, "photo_original/send");
        let data = self.post_attachment(&base, &params).await?;
        Ok(MessageRef {
            msg_id: parse_msg_id(&data)?,
            cli_msg_id: client_id.to_string(),
        })
    }

    /// Gửi tin tệp đã tải lên (sau `file_done`). `cliMsgId` = `client_file_id`.
    pub async fn send_file(
        &self,
        file: &UploadedFile,
        thread_id: &str,
        kind: ThreadType,
    ) -> Result<MessageRef> {
        if thread_id.is_empty() {
            return Err(missing("threadId"));
        }
        if file.file_url.is_empty() {
            return Err(missing("fileUrl"));
        }
        let params = file_send_params(file, thread_id, kind);
        let base = attachment_url(self.session.service("file")?, kind, "asyncfile/msg");
        let data = self.post_attachment(&base, &params).await?;
        Ok(MessageRef {
            msg_id: parse_msg_id(&data)?,
            cli_msg_id: file.client_file_id.clone(),
        })
    }

    /// POST `base?nretry=0&zpw_ver&zpw_type`, body form `params=enc`.
    async fn post_attachment<T: Serialize>(&self, base: &str, params: &T) -> Result<Value> {
        let url = self.make_url(base, &[("nretry", "0".to_owned())])?;
        let enc = encrypt(self, params)?;
        let resp = self
            .http
            .post(url)
            .headers(api_headers())
            .form(&[("params", enc)])
            .send()
            .await?;
        self.resolve(http::json(resp).await?, true)
    }
}

// ================================================================ test

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn to_json<T: Serialize>(v: &T) -> String {
        serde_json::to_string(v).unwrap()
    }

    #[test]
    fn limits_from_settings() {
        let s = json!({"features": {"sharefile": {
            "max_file": 50, "max_size_share_file_v3": 1024, "chunk_size_file": 3_145_728,
            "restricted_ext_file": ["exe", ".APK"]
        }}});
        let l = ShareFileLimits::from_settings(&s);
        assert_eq!(l.max_file, 50);
        assert_eq!(l.max_size, 1024 * 1024 * 1024);
        assert_eq!(l.chunk_size, 3_145_728);
        assert_eq!(l.restricted_ext, ["exe", "apk"]);
        assert!(l.check_file("a.EXE", 10).is_err());
        assert!(l.check_file("a.apk", 10).is_err());
        assert!(l.check_file("a.txt", 10).is_ok());
        assert!(l.check_file("a.txt", 0).is_err());
        assert!(l.check_file("a.txt", l.max_size + 1).is_err());
        assert!(l.check_count(0).is_err());
        assert!(l.check_count(50).is_ok());
        assert!(l.check_count(51).is_err());
        assert_eq!(
            ShareFileLimits::from_settings(&Value::Null),
            ShareFileLimits::default()
        );
    }

    #[test]
    fn extension_and_kind() {
        assert_eq!(file_extension("a.tar.GZ"), "gz");
        assert_eq!(file_extension(".bashrc"), "");
        assert_eq!(file_extension("README"), "");
        assert_eq!(file_extension("thư mục/ảnh.JPG"), "jpg");
        assert_eq!(
            AttachmentKind::from_file_name("x.webp"),
            AttachmentKind::Image
        );
        assert_eq!(
            AttachmentKind::from_file_name("x.mp4"),
            AttachmentKind::Video
        );
        assert_eq!(
            AttachmentKind::from_file_name("x.gif"),
            AttachmentKind::Other
        );
        assert_eq!(AttachmentKind::from_file_name("x"), AttachmentKind::Other);
    }

    #[test]
    fn chunk_math() {
        assert_eq!(chunk_count(0, 10), 0);
        assert_eq!(chunk_count(1, 10), 1);
        assert_eq!(chunk_count(10, 10), 1);
        assert_eq!(chunk_count(11, 10), 2);
        assert_eq!(chunk_count(5, 0), 5);
        assert_eq!(chunk_range(0, 25, 10), 0..10);
        assert_eq!(chunk_range(2, 25, 10), 20..25);
        assert_eq!(chunk_range(3, 25, 10), 25..25);
        let total: usize = (0..chunk_count(25, 10))
            .map(|i| chunk_range(i, 25, 10).len())
            .sum();
        assert_eq!(total, 25);
    }

    #[test]
    fn upload_params_json() {
        let p = upload_params("123", ThreadType::User, "a.png", 100, 64, 1700, "IMEI");
        assert_eq!(
            to_json(&p),
            r#"{"toid":"123","totalChunk":2,"fileName":"a.png","clientId":1700,"totalSize":100,"imei":"IMEI","isE2EE":0,"jxl":0,"chunkId":1}"#
        );
        let p = upload_params("9", ThreadType::Group, "b.txt", 5, 64, 1, "I");
        assert!(to_json(&p).starts_with(r#"{"grid":"9","totalChunk":1,"#));
        assert_eq!(upload_type_param(ThreadType::Group), "11");
        assert_eq!(upload_type_param(ThreadType::User), "2");
        assert_eq!(
            attachment_url("https://f", ThreadType::User, "asyncfile/upload"),
            "https://f/api/message/asyncfile/upload"
        );
        assert_eq!(
            attachment_url("https://f", ThreadType::Group, "photo_original/send"),
            "https://f/api/group/photo_original/send"
        );
    }

    #[test]
    fn multipart() {
        let b = new_boundary();
        assert_eq!(b.len(), 50);
        assert!(b.starts_with("--------------------------"));
        let body = multipart_body("XYZ", "chunkContent", "tệp \"1\".txt", b"abc");
        let expected = "--XYZ\r\nContent-Disposition: form-data; name=\"chunkContent\"; \
                        filename=\"tệp %221%22.txt\"\r\nContent-Type: application/octet-stream\
                        \r\n\r\nabc\r\n--XYZ--\r\n";
        assert_eq!(String::from_utf8(body).unwrap(), expected);
    }

    #[test]
    fn chunk_reply() {
        let r = ChunkReply::parse(&json!({"finished": 0, "photoId": -1, "fileId": "-1"}));
        assert_eq!((r.photo_id, r.file_id), (None, None));
        let r = ChunkReply::parse(&json!({
            "finished": 1, "photoId": 777, "normalUrl": "https://n", "hdUrl": "https://h",
            "thumbUrl": "https://t", "clientFileId": 1700, "chunkId": 1
        }));
        assert_eq!(r.photo_id.as_deref(), Some("777"));
        assert_eq!(r.client_file_id.as_deref(), Some("1700"));
        assert_eq!(r.hd_url, "https://h");
        let r = ChunkReply::parse(&json!({"fileId": "555", "clientFileId": "1700"}));
        assert_eq!(r.file_id.as_deref(), Some("555"));
    }

    fn image() -> UploadedImage {
        UploadedImage {
            photo_id: "777".into(),
            normal_url: "https://n".into(),
            hd_url: "https://h".into(),
            thumb_url: "https://t".into(),
            client_file_id: "1700".into(),
            width: 64,
            height: 32,
            total_size: 100,
        }
    }

    #[test]
    fn image_send_json() {
        let img = image();
        let cap = ImageSendOptions {
            caption: "chú thích",
            ..Default::default()
        };
        let p = image_send_params(&img, &cap, "123", ThreadType::User, 1800).unwrap();
        assert_eq!(
            to_json(&p),
            r#"{"photoId":"777","clientId":"1800","desc":"chú thích","width":64,"height":32,"toid":"123","rawUrl":"https://n","hdUrl":"https://h","thumbUrl":"https://t","normalUrl":"https://n","hdSize":"100","zsource":-1,"ttl":0,"jcp":"{\"convertible\":\"jxl\"}"}"#
        );
        let p = image_send_params(&img, &Default::default(), "9", ThreadType::Group, 1).unwrap();
        let v: Value = serde_json::from_str(&to_json(&p)).unwrap();
        assert_eq!(v["grid"], "9");
        assert_eq!(v["oriUrl"], "https://n");
        assert!(v.get("toid").is_none() && v.get("normalUrl").is_none());
        assert_eq!(v["desc"], "");
        assert!(v.get("mentionInfo").is_none() && v.get("groupLayoutId").is_none());
    }

    fn mention(uid: &str, pos: i64, len: i64) -> Mention {
        Mention {
            uid: uid.into(),
            pos,
            len,
            kind: 0,
        }
    }

    #[test]
    fn image_caption_mentions() {
        let img = image();
        let mentions = [mention("3000", 0, 4), mention("-1", 5, 4)];
        let opts = ImageSendOptions {
            caption: "@Lan @All xem ảnh",
            mentions: &mentions,
            album: None,
        };
        // Nhóm + ảnh đơn → mentionInfo sau jcp (thứ tự khoá như zca-js).
        let p = image_send_params(&img, &opts, "9", ThreadType::Group, 1).unwrap();
        let s = to_json(&p);
        assert!(s.ends_with(
            r#""jcp":"{\"convertible\":\"jxl\"}","mentionInfo":"[{\"pos\":0,\"uid\":\"3000\",\"len\":4,\"type\":0},{\"pos\":5,\"uid\":\"-1\",\"len\":4,\"type\":1}]"}"#
        ), "{s}");
        // 1-1: bỏ mention (zca-js `handleMentions` chỉ nhóm).
        let p = image_send_params(&img, &opts, "123", ThreadType::User, 1).unwrap();
        assert!(!to_json(&p).contains("mentionInfo"));
        // Tổng độ dài mention vượt chú thích → lỗi.
        let bad = [mention("3000", 0, 40)];
        let opts = ImageSendOptions {
            caption: "ngắn",
            mentions: &bad,
            album: None,
        };
        assert!(image_send_params(&img, &opts, "9", ThreadType::Group, 1).is_err());
    }

    #[test]
    fn image_album_json() {
        let img = image();
        let slot = AlbumSlot {
            group_layout_id: "1700000000000".into(),
            index: 1,
            total: 3,
        };
        let mentions = [mention("3000", 0, 2)];
        let opts = ImageSendOptions {
            caption: "",
            mentions: &mentions,
            album: Some(&slot),
        };
        let p = image_send_params(&img, &opts, "9", ThreadType::Group, 1801).unwrap();
        assert_eq!(
            to_json(&p),
            r#"{"photoId":"777","clientId":"1801","desc":"","width":64,"height":32,"grid":"9","rawUrl":"https://n","hdUrl":"https://h","thumbUrl":"https://t","oriUrl":"https://n","hdSize":"100","zsource":-1,"ttl":0,"jcp":"{\"convertible\":\"jxl\"}","groupLayoutId":"1700000000000","isGroupLayout":1,"idInGroup":1,"totalItemInGroup":3,"extMsgProp":"{\"groupMediaMsg\":{\"groupLayoutId\":\"1700000000000\"}}"}"#
        );
    }

    #[test]
    fn file_send_json() {
        let f = PendingFile {
            file_id: "555".into(),
            client_file_id: "1700".into(),
            file_name: "ghi chú.TXT".into(),
            total_size: 1024,
            checksum: md5_hex(b"abc"),
        }
        .complete("https://f/x");
        let p = file_send_params(&f, "123", ThreadType::User);
        assert_eq!(
            to_json(&p),
            r#"{"fileId":"555","checksum":"900150983cd24fb0d6963f7d28e17f72","checksumSha":"","extention":"txt","totalSize":1024,"fileName":"ghi chú.TXT","clientId":1700,"fType":1,"fileCount":0,"fdata":"{}","toid":"123","fileUrl":"https://f/x","zsource":-1,"ttl":0}"#
        );
        let p = file_send_params(&f, "9", ThreadType::Group);
        let v: Value = serde_json::from_str(&to_json(&p)).unwrap();
        assert_eq!(v["grid"], "9");
        assert!(v.get("toid").is_none());
        assert_eq!(to_json(&NumOrStr("abc")), r#""abc""#);
        assert_eq!(to_json(&NumOrStr("007")), r#""007""#);
    }

    // ------------------------------------------------------------ header ảnh

    fn png_header(w: u32, h: u32) -> Vec<u8> {
        let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        b.extend(w.to_be_bytes());
        b.extend(h.to_be_bytes());
        b.extend([8, 2, 0, 0, 0]);
        b
    }

    #[test]
    fn png_gif() {
        let i = image_info(&png_header(640, 480)).unwrap();
        assert_eq!((i.format, i.width, i.height), (ImageFormat::Png, 640, 480));
        let mut gif = b"GIF89a".to_vec();
        gif.extend(300u16.to_le_bytes());
        gif.extend(200u16.to_le_bytes());
        let i = image_info(&gif).unwrap();
        assert_eq!((i.format, i.width, i.height), (ImageFormat::Gif, 300, 200));
        assert!(image_info(&png_header(0, 5)).is_none());
        assert!(image_info(b"\x89PNG\r\n\x1a\n").is_none());
        assert!(image_info(b"hello world").is_none());
        assert!(image_info(&[]).is_none());
    }

    #[test]
    fn jpeg() {
        // SOI, APP0 (len 16), DQT ngắn (len 4), byte đệm, SOF2 (progressive) 1920x1080.
        let mut b = vec![0xFF, 0xD8];
        b.extend([0xFF, 0xE0, 0x00, 0x10]);
        b.extend(b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0");
        b.extend([0xFF, 0xDB, 0x00, 0x04, 0x00, 0x00]);
        b.extend([0xFF, 0xFF, 0xC2, 0x00, 0x11, 0x08]);
        b.extend(1080u16.to_be_bytes());
        b.extend(1920u16.to_be_bytes());
        b.extend([0x03; 10]);
        let i = image_info(&b).unwrap();
        assert_eq!(
            (i.format, i.width, i.height),
            (ImageFormat::Jpeg, 1920, 1080)
        );
        // DHT (C4) không phải SOF; gặp SOS trước SOF → None.
        let b = [0xFF, 0xD8, 0xFF, 0xC4, 0x00, 0x02, 0xFF, 0xDA, 0x00, 0x02];
        assert!(image_info(&b).is_none());
        // Cụt giữa chừng.
        assert!(image_info(&[0xFF, 0xD8, 0xFF, 0xC0, 0x00]).is_none());
    }

    fn riff(fourcc: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut b = b"RIFF\0\0\0\0WEBP".to_vec();
        b.extend(fourcc);
        b.extend((payload.len() as u32).to_le_bytes());
        b.extend(payload);
        b
    }

    #[test]
    fn webp() {
        // Lossy: frame tag (3), start code, w/h 14 bit.
        let mut p = vec![0, 0, 0, 0x9D, 0x01, 0x2A];
        p.extend(400u16.to_le_bytes());
        p.extend(300u16.to_le_bytes());
        let i = image_info(&riff(b"VP8 ", &p)).unwrap();
        assert_eq!((i.format, i.width, i.height), (ImageFormat::Webp, 400, 300));
        // Lossless: (w-1) 14 bit | (h-1) 14 bit.
        let bits: u32 = (99) | (49 << 14);
        let mut p = vec![0x2F];
        p.extend(bits.to_le_bytes());
        let i = image_info(&riff(b"VP8L", &p)).unwrap();
        assert_eq!((i.width, i.height), (100, 50));
        // Extended: canvas (w-1, h-1) 24 bit.
        let mut p = vec![0x10, 0, 0, 0];
        p.extend(&1023u32.to_le_bytes()[..3]);
        p.extend(&767u32.to_le_bytes()[..3]);
        let i = image_info(&riff(b"VP8X", &p)).unwrap();
        assert_eq!((i.width, i.height), (1024, 768));
        assert!(image_info(&riff(b"ABCD", &[0; 10])).is_none());
    }

    #[tokio::test]
    async fn file_done_waiters() {
        let w = FileDoneWaiters::new();
        // Tới sớm: giữ lại cho lần wait sau.
        assert!(!w.notify("1", "https://f/1"));
        assert_eq!(
            w.wait("1", Duration::from_millis(10)).await.unwrap(),
            "https://f/1"
        );
        // Chờ trước, notify sau.
        let w = std::sync::Arc::new(w);
        let w2 = w.clone();
        let h = tokio::spawn(async move { w2.wait("2", Duration::from_secs(5)).await });
        tokio::task::yield_now().await;
        for _ in 0..100 {
            if w.notify("2", "https://f/2") {
                break;
            }
            w.state.lock().unwrap().early.clear();
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(h.await.unwrap().unwrap(), "https://f/2");
        // Hết giờ.
        assert!(w.wait("3", Duration::from_millis(5)).await.is_err());
        assert!(w.state.lock().unwrap().waiting.is_empty());
    }
}
