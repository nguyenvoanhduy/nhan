//! Chuyển kiểu thô của `zproto` sang mô hình `shared::model` của Nhắn.
//!
//! Toàn bộ là **hàm thuần** (không I/O, không panic với dữ liệu lạ): dữ liệu Zalo không đúng
//! hình dạng mong đợi được hạ xuống [`Content::Unsupported`] thay vì báo lỗi.
//!
//! - Tin nhắn: [`message_from_raw`], [`content_from_raw`], [`preview_text`], [`quote_preview`].
//! - Danh bạ / nhóm: [`user_from_profile`], [`user_from_zalo_user`], [`user_from_basic`],
//!   [`user_from_recomm`], [`group_from_info`], [`group_settings_from_raw`].
//! - Phase 6.5: [`poll_detail`], [`board_item`], [`labels_from_raw`], [`gender_from_raw`],
//!   [`dob_from_raw`].
//! - Phase 6.7: kiểu chữ / mức độ ([`styles_from_raw`], [`style_to_raw`], [`urgency_from_raw`],
//!   [`urgency_to_raw`]); id album (`groupLayoutId`) và cỡ video trong [`message_from_raw`].
//! - Reaction: [`reaction_emoji`], [`emoji_to_icon`], bảng [`REACTIONS`].
//! - Sự kiện realtime: [`changes_from_event`] → danh sách [`Change`] để lớp Sync áp vào Store
//!   và EventBus.
//!
//! Hình dạng `content` theo loại tin (tóm tắt từ zca-js, `docs/protocol-notes.md` mục 5.5):
//! object `{title, description, href, thumb, childnumber, action, params, type}`, trong đó
//! `params` là **chuỗi JSON** (vd. `{"width":..,"height":..}` cho ảnh, `{"fileSize":".."}` cho
//! tệp, `{"duration":..}` (ms) cho video/voice). Sticker: `{id, catId, type}`.

use serde_json::Value;
use shared::Timestamp;
use shared::model::{
    BoardItem, Content, Gender, Group, GroupInvite, GroupLinkInfo, GroupSettings, Label,
    LinkPreview, Mention, Message, MessageId, PollDetail, PollOption, QuickMessage, QuotePreview,
    ReminderItem, ReminderRepeat, SendStatus, StickerInfo, StyleKind, TextStyle, ThreadId,
    ThreadKind, Urgency, User, UserId,
};
use zproto::ThreadType;
use zproto::api::{MessageRef, TextStyleKind};
use zproto::types::board::{
    BoardEntry, Labels as RawLabels, PollDetail as RawPollDetail, TopicDetail, label_conv,
};
use zproto::types::conv::{GroupInvitation, LinkData, QuickMessageItem, Reminder as RawReminder};
use zproto::types::event::{Event, FriendEventKind, GroupEventKind, Reaction as RawReaction};
use zproto::types::friend::{RecommDataInfo, User as ZaloUser, UserBasic};
use zproto::types::group::{GroupInfo, GroupSetting, GroupSettingsUpdate};
use zproto::types::misc::StickerDetail;
use zproto::types::{Mention as RawMention, Profile, Quote, RawMessage, parse_json_string};

// ================================================================ nhãn hiển thị

/// Nhãn xem trước cho từng loại nội dung (danh sách hội thoại, trích dẫn).
pub mod label {
    pub const IMAGE: &str = "[Hình ảnh]";
    pub const STICKER: &str = "[Sticker]";
    pub const FILE: &str = "[Tệp]";
    pub const VIDEO: &str = "[Video]";
    pub const VOICE: &str = "[Tin nhắn thoại]";
    pub const GIF: &str = "[GIF]";
    pub const LINK: &str = "[Liên kết]";
    pub const LOCATION: &str = "[Vị trí]";
    pub const DOODLE: &str = "[Hình vẽ]";
    pub const POLL: &str = "[Bình chọn]";
    pub const TODO: &str = "[Công việc]";
    pub const CARD: &str = "[Danh thiếp]";
    pub const MESSAGE: &str = "[Tin nhắn]";
    pub const UNSUPPORTED: &str = "[Tin nhắn chưa hỗ trợ]";
    pub const RECALLED: &str = "Tin nhắn đã được thu hồi";
}

/// `kind` của [`Content::Unsupported`] cho tin đã thu hồi.
pub const KIND_RECALLED: &str = "chat.undo";

// ================================================================ tiện ích chung

/// `ThreadType` của zproto → `ThreadKind` của Nhắn.
pub fn thread_kind(t: ThreadType) -> ThreadKind {
    match t {
        ThreadType::User => ThreadKind::User,
        ThreadType::Group => ThreadKind::Group,
    }
}

/// `ThreadKind` của Nhắn → `ThreadType` của zproto (để gọi API).
pub fn thread_type(k: ThreadKind) -> ThreadType {
    match k {
        ThreadKind::User => ThreadType::User,
        ThreadKind::Group => ThreadType::Group,
    }
}

/// Tham chiếu để thả reaction / thu hồi / xoá một tin đã map.
pub fn message_ref(m: &Message) -> MessageRef {
    MessageRef {
        msg_id: m.id.clone(),
        cli_msg_id: m.client_id.clone(),
    }
}

/// Chi tiết sticker (`getStickersDetail`) → [`StickerInfo`]. Ảnh ưu tiên WebP (có thể động),
/// rồi PNG tĩnh. `None` nếu id/cate âm hoặc thiếu id.
pub fn sticker_info(d: &StickerDetail) -> Option<StickerInfo> {
    let non_empty = |s: &Option<String>| s.clone().filter(|u| !u.trim().is_empty());
    Some(StickerInfo {
        id: u64::try_from(d.id).ok().filter(|&id| id > 0)?,
        category_id: u64::try_from(d.cate_id).ok()?,
        kind: d.kind,
        url: non_empty(&d.sticker_webp_url).or_else(|| non_empty(&d.sticker_url)),
    })
}

/// Mili-giây Unix → thời điểm UTC. Ngoài phạm vi → `UNIX_EPOCH`.
pub fn timestamp_from_ms(ms: i64) -> Timestamp {
    Timestamp::from_unix_timestamp_nanos(i128::from(ms) * 1_000_000)
        .unwrap_or(Timestamp::UNIX_EPOCH)
}

/// Chuỗi ms (Zalo hay gửi dạng chuỗi) → thời điểm; không parse được → `UNIX_EPOCH`.
fn timestamp_from_str(ms: &str) -> Timestamp {
    timestamp_from_ms(ms.trim().parse().unwrap_or_default())
}

fn non_empty(s: &str) -> Option<String> {
    let t = s.trim();
    (!t.is_empty()).then(|| t.to_owned())
}

fn opt_non_empty(s: Option<&String>) -> Option<String> {
    s.and_then(|s| non_empty(s))
}

/// UID: `"0"` (Zalo dùng cho "chính mình") hoặc rỗng → `own_uid`.
fn resolve_uid(uid: &str, own_uid: &str) -> String {
    if uid.is_empty() || uid == "0" {
        own_uid.to_owned()
    } else {
        uid.to_owned()
    }
}

/// Trường chuỗi khác rỗng (số cũng nhận, đổi sang chuỗi).
fn str_field(v: &Value, key: &str) -> Option<String> {
    match v.get(key)? {
        Value::String(s) => non_empty(s),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// Trường chuỗi đầu tiên có giá trị trong danh sách `keys`.
fn first_str(v: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|k| str_field(v, k))
}

/// Trường số không âm: số nguyên, số thực (làm tròn xuống) hoặc chuỗi số.
fn num_field(v: &Value, key: &str) -> Option<u64> {
    match v.get(key)? {
        Value::Number(n) => n.as_u64().or_else(|| {
            n.as_f64()
                .filter(|f| f.is_finite() && *f >= 0.0)
                .map(|f| f as u64)
        }),
        Value::String(s) => {
            let s = s.trim();
            s.parse::<u64>().ok().or_else(|| {
                s.parse::<f64>()
                    .ok()
                    .filter(|f| f.is_finite() && *f >= 0.0)
                    .map(|f| f as u64)
            })
        }
        _ => None,
    }
}

fn first_num(v: &Value, keys: &[&str]) -> Option<u64> {
    keys.iter().find_map(|k| num_field(v, k))
}

fn u32_field(v: &Value, keys: &[&str]) -> Option<u32> {
    first_num(v, keys).and_then(|n| u32::try_from(n).ok())
}

/// `content.params` (chuỗi JSON hoặc object) → `Value` (`Null` nếu không có).
fn params_of(content: &Value) -> Value {
    content
        .get("params")
        .cloned()
        .map(parse_json_string)
        .unwrap_or(Value::Null)
}

/// `"<nhãn> <chi tiết>"` hoặc chỉ nhãn.
fn labeled(label: &str, detail: Option<String>) -> String {
    match detail {
        Some(d) => format!("{label} {d}"),
        None => label.to_owned(),
    }
}

fn unsupported(kind: &str, summary: String) -> Content {
    Content::Unsupported {
        kind: kind.to_owned(),
        summary,
    }
}

/// Chữ mô tả bất kỳ tìm được trong nội dung lạ.
fn any_text(content: &Value) -> Option<String> {
    match content {
        Value::String(s) => non_empty(s),
        v => first_str(v, &["title", "description", "msg", "text"]),
    }
}

// ================================================================ nội dung tin

/// Map `msgType` + `content` của Zalo sang [`Content`].
///
/// | `msgType` | Kết quả |
/// |---|---|
/// | `webchat` | `Text` |
/// | `chat.photo` | `Image` (`href`, `thumb`, `params.width/height`) |
/// | `share.file` | `File` (`href`, `title`, `params.fileSize`) |
/// | `chat.sticker` | `Sticker` (`id`, `catId`) |
/// | `chat.video.msg` | `Video` (`href`, `thumb`, `params.duration` ms) |
/// | `chat.voice` | `Voice` (`href`, `params.duration` ms) |
/// | `chat.gif` | `Gif` (`href`, `thumb`) |
/// | `chat.recommended`, `chat.link` | `Link`; danh thiếp (`action` "*.user") → `Contact` |
/// | `chat.location.new` | `Location` (`params.latitude/longitude`) |
/// | `group.poll` | `Poll` (`pollId` trong `params`, có thể lồng sâu) |
/// | `chat.todo`, loại có "remind" | `Reminder` (khi có tiêu đề) |
/// | khác / hình dạng lạ / thiếu dữ liệu / object thu hồi | `Unsupported { kind, summary }` |
pub fn content_from_raw(msg_type: &str, content: &Value) -> Content {
    // Nội dung không phải text đôi khi là chuỗi JSON.
    let parsed;
    let c = if msg_type != "webchat" && content.is_string() {
        parsed = parse_json_string(content.clone());
        &parsed
    } else {
        content
    };
    if c.get("deleteMsg").is_some() {
        return unsupported(KIND_RECALLED, label::RECALLED.to_owned());
    }
    match msg_type {
        "webchat" | "" => match c {
            Value::String(s) => Content::Text { text: s.clone() },
            other => match any_text(other) {
                Some(text) => Content::Text { text },
                None => unsupported(msg_type, label::UNSUPPORTED.to_owned()),
            },
        },
        "chat.photo" => photo(msg_type, c),
        "share.file" => file(msg_type, c),
        "chat.sticker" => sticker(msg_type, c),
        "chat.video.msg" => video(msg_type, c),
        "chat.voice" => voice(msg_type, c),
        "chat.gif" => gif(msg_type, c),
        "chat.recommended" | "chat.link" => link(msg_type, c),
        "chat.location.new" => location(msg_type, c),
        "chat.doodle" => unsupported(msg_type, label::DOODLE.to_owned()),
        "group.poll" => poll(msg_type, c),
        "chat.todo" => reminder(msg_type, c),
        // Đoán: nhắc hẹn có thể tới dưới một msgType chứa "remind" (zca-js không mô tả).
        t if t.contains("remind") => reminder(msg_type, c),
        _ => unsupported(
            msg_type,
            any_text(c).unwrap_or_else(|| label::UNSUPPORTED.to_owned()),
        ),
    }
}

fn photo(kind: &str, c: &Value) -> Content {
    let params = params_of(c);
    let thumb = str_field(c, "thumb").or_else(|| str_field(&params, "thumbUrl"));
    let url = str_field(c, "href")
        .or_else(|| first_str(&params, &["hd", "rawUrl", "normalUrl"]))
        .or_else(|| thumb.clone());
    match url {
        Some(url) => Content::Image {
            group_layout_id: None,
            url,
            thumb_url: thumb,
            width: u32_field(&params, &["width"]).or_else(|| u32_field(c, &["width"])),
            height: u32_field(&params, &["height"]).or_else(|| u32_field(c, &["height"])),
            caption: str_field(c, "title"),
        },
        None => unsupported(kind, label::IMAGE.to_owned()),
    }
}

fn file(kind: &str, c: &Value) -> Content {
    let params = params_of(c);
    let name = str_field(c, "title").or_else(|| str_field(&params, "fileName"));
    match str_field(c, "href").or_else(|| str_field(&params, "fileUrl")) {
        Some(url) => Content::File {
            name: name.unwrap_or_else(|| file_name_from_url(&url)),
            size: num_field(&params, "fileSize")
                .or_else(|| first_num(c, &["fileSize", "size"]))
                .unwrap_or(0),
            url,
        },
        None => unsupported(kind, labeled(label::FILE, name)),
    }
}

/// Tên tệp từ đoạn cuối của URL (bỏ query); rỗng → "tệp".
fn file_name_from_url(url: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    path.rsplit('/')
        .next()
        .and_then(non_empty)
        .unwrap_or_else(|| "tệp".to_owned())
}

fn sticker(kind: &str, c: &Value) -> Content {
    match first_num(c, &["id", "stickerId", "sticker_id"]) {
        Some(id) => Content::Sticker {
            id,
            category_id: first_num(c, &["catId", "cateId", "cat_id"]).unwrap_or(0),
            url: first_str(c, &["url", "stickerUrl", "href"]),
        },
        None => unsupported(kind, label::STICKER.to_owned()),
    }
}

fn video(kind: &str, c: &Value) -> Content {
    let params = params_of(c);
    match str_field(c, "href").or_else(|| str_field(&params, "videoUrl")) {
        Some(url) => Content::Video {
            // Đoán: cỡ khung hình nằm ở `params.width/height` như lúc gửi (`msgInfo`).
            width: u32_field(&params, &["width", "video_width"])
                .or_else(|| u32_field(c, &["width"]))
                .filter(|w| *w > 0),
            height: u32_field(&params, &["height", "video_height"])
                .or_else(|| u32_field(c, &["height"]))
                .filter(|h| *h > 0),
            url,
            thumb_url: str_field(c, "thumb").or_else(|| str_field(&params, "thumbUrl")),
            duration_ms: num_field(&params, "duration").or_else(|| num_field(c, "duration")),
            caption: str_field(c, "title"),
        },
        None => unsupported(kind, label::VIDEO.to_owned()),
    }
}

fn voice(kind: &str, c: &Value) -> Content {
    let params = params_of(c);
    match str_field(c, "href").or_else(|| first_str(&params, &["m4aUrl", "voiceUrl"])) {
        Some(url) => Content::Voice {
            url,
            duration_ms: num_field(&params, "duration").or_else(|| num_field(c, "duration")),
        },
        None => unsupported(kind, label::VOICE.to_owned()),
    }
}

fn gif(kind: &str, c: &Value) -> Content {
    let params = params_of(c);
    let thumb = str_field(c, "thumb").or_else(|| str_field(&params, "thumb"));
    match str_field(c, "href")
        .or_else(|| first_str(&params, &["url", "hdUrl"]))
        .or_else(|| thumb.clone())
    {
        Some(url) => Content::Gif {
            url,
            thumb_url: thumb,
        },
        None => unsupported(kind, label::GIF.to_owned()),
    }
}

fn link(kind: &str, c: &Value) -> Content {
    let title = str_field(c, "title");
    // Danh thiếp cũng là `chat.recommended`, `action` dạng "recommened.user" (Zalo viết sai).
    let action = str_field(c, "action").unwrap_or_default();
    if action.ends_with(".user") {
        return contact(kind, c, title);
    }
    let params = params_of(c);
    match str_field(c, "href").or_else(|| str_field(&params, "href")) {
        Some(url) => Content::Link {
            url,
            title,
            description: str_field(c, "description"),
            thumb_url: str_field(c, "thumb"),
        },
        None => unsupported(
            kind,
            labeled(label::LINK, title.or_else(|| str_field(c, "description"))),
        ),
    }
}

/// Danh thiếp. Hình dạng **đoán** (zca-js chỉ có phía gửi: `sendCard` gửi
/// `msgInfo = {contactUid, qrCodeUrl, phone?}`): uid lấy từ `params.contactUid` / `userId` /
/// `uid`, hoặc `description` nếu toàn chữ số; tên = `title`; ảnh = `thumb`; SĐT =
/// `params.phone`. Không có uid → `Unsupported` (không mở được trang cá nhân).
fn contact(kind: &str, c: &Value, title: Option<String>) -> Content {
    let params = params_of(c);
    let is_uid = |s: &String| !s.is_empty() && s.chars().all(|ch| ch.is_ascii_digit());
    let uid = first_str(&params, &["contactUid", "contactUID", "userId", "uid"])
        .filter(is_uid)
        .or_else(|| str_field(c, "description").filter(is_uid));
    let name = title.or_else(|| first_str(&params, &["displayName", "dName", "name"]));
    match uid {
        Some(user_id) => Content::Contact {
            name: name.unwrap_or_else(|| user_id.clone()),
            avatar_url: str_field(c, "thumb").or_else(|| str_field(&params, "avatar")),
            phone: first_str(&params, &["phone", "phoneNumber"]),
            user_id,
        },
        None => unsupported(kind, labeled(label::CARD, name)),
    }
}

/// Số thực từ số / chuỗi số; `None` nếu thiếu, lạ hoặc không hữu hạn.
fn f64_field(v: &Value, keys: &[&str]) -> Option<f64> {
    keys.iter().find_map(|k| {
        let f = match v.get(*k)? {
            Value::Number(n) => n.as_f64(),
            Value::String(s) => s.trim().parse::<f64>().ok(),
            _ => None,
        }?;
        f.is_finite().then_some(f)
    })
}

/// Vị trí: toạ độ ở `params.latitude/longitude` (hoặc `lat/lng`, cả ở `content`). Thiếu /
/// ngoài phạm vi / (0, 0) → `Unsupported` như cũ.
fn location(kind: &str, c: &Value) -> Content {
    let params = params_of(c);
    const LAT: &[&str] = &["latitude", "lat"];
    const LNG: &[&str] = &["longitude", "lng", "long", "lon"];
    let lat = f64_field(&params, LAT).or_else(|| f64_field(c, LAT));
    let lng = f64_field(&params, LNG).or_else(|| f64_field(c, LNG));
    let title = str_field(c, "title");
    let address = str_field(c, "description");
    match (lat, lng) {
        (Some(lat), Some(lng))
            if (-90.0..=90.0).contains(&lat)
                && (-180.0..=180.0).contains(&lng)
                && !(lat == 0.0 && lng == 0.0) =>
        {
            Content::Location {
                lat,
                lng,
                title,
                address,
            }
        }
        _ => unsupported(kind, labeled(label::LOCATION, address.or(title))),
    }
}

/// Tìm số dương ở khoá `keys` trong `v`, đi sâu vào object/mảng và chuỗi JSON lồng (tối đa
/// `depth` tầng).
fn deep_num(v: &Value, keys: &[&str], depth: u8) -> Option<u64> {
    match v {
        Value::Object(m) => keys
            .iter()
            .find_map(|k| num_field(v, k).filter(|n| *n > 0))
            .or_else(|| {
                (depth > 0)
                    .then(|| m.values().find_map(|x| deep_num(x, keys, depth - 1)))
                    .flatten()
            }),
        Value::Array(items) if depth > 0 => items.iter().find_map(|x| deep_num(x, keys, depth - 1)),
        Value::String(s) if depth > 0 && s.trim_start().starts_with(['{', '[']) => {
            deep_num(&parse_json_string(v.clone()), keys, depth - 1)
        }
        _ => None,
    }
}

/// Như [`deep_num`] cho chuỗi khác rỗng.
fn deep_str(v: &Value, keys: &[&str], depth: u8) -> Option<String> {
    match v {
        Value::Object(m) => first_str(v, keys).or_else(|| {
            (depth > 0)
                .then(|| m.values().find_map(|x| deep_str(x, keys, depth - 1)))
                .flatten()
        }),
        Value::Array(items) if depth > 0 => items.iter().find_map(|x| deep_str(x, keys, depth - 1)),
        Value::String(s) if depth > 0 && s.trim_start().starts_with(['{', '[']) => {
            deep_str(&parse_json_string(v.clone()), keys, depth - 1)
        }
        _ => None,
    }
}

/// Khoá chứa id bình chọn.
const POLL_ID_KEYS: &[&str] = &["pollId", "poll_id"];

/// Bình chọn: id **đoán** nằm đâu đó trong `params` (vd `{"pollId":..}` hoặc lồng trong
/// `actions[].data` dạng chuỗi JSON); câu hỏi = `title` hoặc `question`. Không có id →
/// `Unsupported` như cũ.
fn poll(kind: &str, c: &Value) -> Content {
    let params = params_of(c);
    let question = str_field(c, "title")
        .or_else(|| deep_str(&params, &["question", "title"], 4))
        .or_else(|| str_field(c, "description"));
    match deep_num(&params, POLL_ID_KEYS, 4).or_else(|| deep_num(c, POLL_ID_KEYS, 1)) {
        Some(poll_id) => Content::Poll {
            poll_id,
            question: question.unwrap_or_default(),
        },
        None => unsupported(kind, labeled(label::POLL, question)),
    }
}

/// Nhắc hẹn / công việc. `chat.todo`: tiêu đề ở `params.item.content` (protocol-notes 6.4),
/// thời điểm **đoán** ở `params.item.dueDate` / `remindTime` / `startTime` (ms). Loại khác:
/// `title` hoặc `params.title`, thời điểm `params.startTime`. Không có tiêu đề → `Unsupported`.
fn reminder(kind: &str, c: &Value) -> Content {
    let params = params_of(c);
    let item = params.get("item").cloned().map(parse_json_string);
    let item = item.as_ref().unwrap_or(&Value::Null);
    let title = str_field(item, "content")
        .or_else(|| str_field(c, "title"))
        .or_else(|| first_str(&params, &["title", "content"]));
    const TIME_KEYS: &[&str] = &["dueDate", "remindTime", "startTime", "time"];
    let at_ms = first_num(item, TIME_KEYS)
        .or_else(|| first_num(&params, TIME_KEYS))
        .and_then(|n| i64::try_from(n).ok());
    match title {
        Some(title) => Content::Reminder {
            title,
            at: zalo_time(at_ms),
        },
        None => unsupported(kind, label::TODO.to_owned()),
    }
}

/// Một dòng xem trước cho danh sách hội thoại / thông báo.
pub fn preview_text(content: &Content) -> String {
    match content {
        Content::Text { text } => {
            let one_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
            if one_line.is_empty() {
                label::MESSAGE.to_owned()
            } else {
                one_line
            }
        }
        Content::Image { .. } => label::IMAGE.to_owned(),
        Content::File { name, .. } => labeled(label::FILE, non_empty(name)),
        Content::Sticker { .. } => label::STICKER.to_owned(),
        Content::Video { .. } => label::VIDEO.to_owned(),
        Content::Voice { .. } => label::VOICE.to_owned(),
        Content::Gif { .. } => label::GIF.to_owned(),
        Content::Link { url, title, .. } => labeled(
            label::LINK,
            opt_non_empty(title.as_ref()).or_else(|| non_empty(url)),
        ),
        Content::Poll { question, .. } => labeled(label::POLL, non_empty(question)),
        Content::Contact { name, .. } => labeled(label::CARD, non_empty(name)),
        Content::Location { title, .. } => labeled(label::LOCATION, opt_non_empty(title.as_ref())),
        Content::Reminder { title, .. } => labeled(label::TODO, non_empty(title)),
        Content::Unsupported { summary, .. } => {
            non_empty(summary).unwrap_or_else(|| label::UNSUPPORTED.to_owned())
        }
    }
}

// ================================================================ tin nhắn

/// `cliMsgType` (trong quote) → `msgType` (ngược với `zproto::api::client_msg_type`).
fn msg_type_from_cli(t: i64) -> Option<&'static str> {
    Some(match t {
        1 => "webchat",
        31 => "chat.voice",
        32 => "chat.photo",
        36 => "chat.sticker",
        37 => "chat.doodle",
        38 => "chat.recommended",
        43 => "chat.location.new",
        44 => "chat.video.msg",
        46 => "share.file",
        49 => "chat.gif",
        _ => return None,
    })
}

/// Tin được trích dẫn → bản tóm tắt. `ownerId` `"0"` → `own_uid`.
///
/// Chữ: `quote.msg` nếu là tin chữ; tin media → nhãn xem trước dựng từ `quote.attach`
/// (vd. "[Hình ảnh]", "[Tệp] baocao.pdf").
pub fn quote_preview(q: &Quote, own_uid: &str) -> QuotePreview {
    let msg = non_empty(&q.msg);
    let text = match q.cli_msg_type.and_then(msg_type_from_cli) {
        None | Some("webchat") => msg
            .or_else(|| {
                let attach = parse_json_string(q.attach.clone());
                any_text(&attach)
            })
            .unwrap_or_else(|| label::MESSAGE.to_owned()),
        Some(kind) => {
            let attach = parse_json_string(q.attach.clone());
            match content_from_raw(kind, &attach) {
                // Link không có attach: dùng chữ của tin (thường chính là URL).
                Content::Unsupported { summary, .. } if kind == "chat.recommended" => msg
                    .map(|m| format!("{} {m}", label::LINK))
                    .unwrap_or(summary),
                c => preview_text(&c),
            }
        }
    };
    QuotePreview {
        message_id: q.global_msg_id.clone(),
        client_id: q.cli_msg_id.clone(),
        sender_id: resolve_uid(&q.owner_id, own_uid),
        sender_name: non_empty(&q.from_d),
        text,
    }
}

/// `mentions` thô → `Mention` (bỏ phần tử có `pos`/`len` âm hoặc `len == 0`).
pub fn mentions_from_raw(raw: &[RawMention]) -> Vec<Mention> {
    raw.iter()
        .filter_map(|m| {
            let pos = u32::try_from(m.pos).ok()?;
            let len = u32::try_from(m.len).ok().filter(|l| *l > 0)?;
            Some(Mention {
                user_id: m.uid.clone(),
                pos,
                len,
            })
        })
        .collect()
}

/// Tin thô → [`Message`].
///
/// - `sender_id`: `"0"` (mình gửi từ thiết bị khác) → `own_uid`.
/// - `thread_id`: 1-1 là người kia, nhóm là `idTo` (`RawMessage::thread_id`).
/// - Tin thu hồi (`content.deleteMsg`) → `recalled = true`, nội dung `Unsupported("chat.undo")`.
/// - `reactions` luôn rỗng (reaction đến qua event riêng).
pub fn message_from_raw(raw: &RawMessage, kind: ThreadType, own_uid: &str) -> Message {
    let is_self = raw.is_self(own_uid);
    let recalled = raw.undo().is_some();
    let mut content = content_from_raw(&raw.msg_type, &raw.content);
    if let Content::Image {
        group_layout_id, ..
    } = &mut content
    {
        *group_layout_id = raw.group_layout_id();
    }
    Message {
        styles: if recalled {
            Vec::new()
        } else {
            styles_from_raw(&raw.text_styles())
        },
        ttl_ms: raw
            .ttl
            .filter(|t| *t > 0)
            .and_then(|t| u64::try_from(t).ok()),
        urgency: urgency_from_raw(raw.urgency_level()),
        id: raw.msg_id.clone(),
        client_id: raw.cli_msg_id.clone(),
        thread_id: raw.thread_id(kind, own_uid).to_owned(),
        thread_kind: thread_kind(kind),
        sender_id: if is_self {
            own_uid.to_owned()
        } else {
            raw.uid_from.clone()
        },
        sender_name: non_empty(&raw.d_name),
        is_self,
        content,
        quote: raw.quote.as_ref().map(|q| quote_preview(q, own_uid)),
        mentions: raw
            .mentions
            .as_deref()
            .map(mentions_from_raw)
            .unwrap_or_default(),
        reactions: Vec::new(),
        recalled,
        status: SendStatus::Sent,
        sent_at: timestamp_from_ms(raw.ts_ms()),
    }
}

// ================================================================ Phase 6.7: kiểu chữ, mức độ

/// Mã `st` của Zalo → [`StyleKind`] (mã lạ → `None`).
pub fn style_kind_from_code(st: &str) -> Option<StyleKind> {
    Some(match TextStyleKind::from_code(st)? {
        TextStyleKind::Bold => StyleKind::Bold,
        TextStyleKind::Italic => StyleKind::Italic,
        TextStyleKind::Underline => StyleKind::Underline,
        TextStyleKind::StrikeThrough => StyleKind::Strike,
        TextStyleKind::Red => StyleKind::Red,
        TextStyleKind::Orange => StyleKind::Orange,
        TextStyleKind::Yellow => StyleKind::Yellow,
        TextStyleKind::Green => StyleKind::Green,
        TextStyleKind::Small => StyleKind::Small,
        TextStyleKind::Big => StyleKind::Big,
        TextStyleKind::UnorderedList => StyleKind::UnorderedList,
        TextStyleKind::OrderedList => StyleKind::OrderedList,
        TextStyleKind::Indent(n) => StyleKind::Indent(u8::try_from(n).ok()?),
    })
}

/// Kiểu chữ thô của tin nhận → [`TextStyle`] (bỏ đoạn có vị trí âm, độ dài 0 hoặc mã lạ).
pub fn styles_from_raw(raw: &[zproto::types::RawStyle]) -> Vec<TextStyle> {
    raw.iter()
        .filter_map(|s| {
            Some(TextStyle {
                start: u32::try_from(s.start).ok()?,
                len: u32::try_from(s.len).ok().filter(|l| *l > 0)?,
                kind: style_kind_from_code(&s.st)?,
            })
        })
        .collect()
}

/// [`TextStyle`] → kiểu chữ gửi đi của zproto.
pub fn style_to_raw(s: &TextStyle) -> zproto::api::TextStyle {
    let kind = match s.kind {
        StyleKind::Bold => TextStyleKind::Bold,
        StyleKind::Italic => TextStyleKind::Italic,
        StyleKind::Underline => TextStyleKind::Underline,
        StyleKind::Strike => TextStyleKind::StrikeThrough,
        StyleKind::Red => TextStyleKind::Red,
        StyleKind::Orange => TextStyleKind::Orange,
        StyleKind::Yellow => TextStyleKind::Yellow,
        StyleKind::Green => TextStyleKind::Green,
        StyleKind::Small => TextStyleKind::Small,
        StyleKind::Big => TextStyleKind::Big,
        StyleKind::UnorderedList => TextStyleKind::UnorderedList,
        StyleKind::OrderedList => TextStyleKind::OrderedList,
        StyleKind::Indent(n) => TextStyleKind::Indent(u32::from(n.max(1))),
    };
    zproto::api::TextStyle {
        start: s.start as usize,
        len: s.len as usize,
        kind,
    }
}

/// Mức độ thô (0/1/2) → [`Urgency`].
pub fn urgency_from_raw(level: i64) -> Urgency {
    match level {
        1 => Urgency::Important,
        2 => Urgency::Urgent,
        _ => Urgency::Normal,
    }
}

// ================================================================ Phase 6.7: dữ liệu phụ

/// Tin nhắn nhanh thô → [`QuickMessage`] (bỏ mục không có từ khoá hoặc nội dung).
pub fn quick_message_from_raw(q: &QuickMessageItem) -> Option<QuickMessage> {
    let keyword = q.keyword.trim().trim_start_matches('/').trim();
    let text = q.message.title.trim();
    (!keyword.is_empty() && !text.is_empty()).then(|| QuickMessage {
        id: q.id,
        keyword: keyword.to_owned(),
        text: text.to_owned(),
    })
}

/// `parseLink` → [`LinkPreview`]. Không có tiêu đề, mô tả lẫn ảnh → `None`. `url`: link gốc
/// (dùng `href` của Zalo nếu link gốc rỗng).
pub fn link_preview_from_raw(url: &str, d: &LinkData) -> Option<LinkPreview> {
    let title = non_empty(d.title.trim());
    let description = non_empty(d.desc.trim());
    let thumb_url = non_empty(d.thumb.trim());
    if title.is_none() && description.is_none() && thumb_url.is_none() {
        return None;
    }
    Some(LinkPreview {
        url: non_empty(url.trim()).unwrap_or_else(|| d.href.clone()),
        title,
        description,
        thumb_url,
        site: non_empty(d.src.trim()),
    })
}

/// Lời mời vào nhóm thô → [`GroupInvite`].
pub fn group_invite_from_raw(i: &GroupInvitation) -> Option<GroupInvite> {
    let g = &i.group_info;
    let group_id = non_empty(&g.group_id)?;
    let inviter = i
        .inviter_info
        .as_ref()
        .filter(|u| !u.id.is_empty())
        .map(|u| User {
            id: u.id.clone(),
            display_name: pick_name(&[u.d_name.as_ref(), u.zalo_name.as_ref()], &u.id),
            avatar_url: opt_non_empty(u.avatar.as_ref()),
            phone: None,
            is_friend: false,
        });
    let group = group_from_info(g);
    Some(GroupInvite {
        group_id,
        name: group.name,
        avatar_url: group.avatar_url,
        member_count: group.member_count,
        inviter,
        // Zalo chỉ cho hạn (`expiredTs`, ≤ 7 ngày sau lúc mời); không có thời điểm mời.
        invited_at: None,
    })
}

/// `getGroupLinkInfo` → [`GroupLinkInfo`]. `already_member`: bên gọi biết (Store) hoặc mình có
/// trong `currentMems`/`memberIds`.
pub fn group_link_info_from_raw(g: &GroupInfo, own_uid: &str, known_member: bool) -> GroupLinkInfo {
    let group = group_from_info(g);
    let listed = !own_uid.is_empty()
        && (group.member_ids.iter().any(|m| m == own_uid)
            || g.current_mems.iter().any(|m| m.id == own_uid));
    GroupLinkInfo {
        group_id: group.id,
        name: group.name,
        avatar_url: group.avatar_url,
        member_count: group.member_count,
        already_member: known_member || listed,
        needs_approval: g.setting.as_ref().is_some_and(|s| s.join_appr == 1),
    }
}

/// Lặp lại nhắc hẹn thô (0..3) → [`ReminderRepeat`].
pub fn reminder_repeat_from_raw(r: Option<i64>) -> ReminderRepeat {
    match r {
        Some(1) => ReminderRepeat::Daily,
        Some(2) => ReminderRepeat::Weekly,
        Some(3) => ReminderRepeat::Monthly,
        _ => ReminderRepeat::None,
    }
}

pub fn reminder_repeat_to_raw(r: ReminderRepeat) -> i64 {
    match r {
        ReminderRepeat::None => 0,
        ReminderRepeat::Daily => 1,
        ReminderRepeat::Weekly => 2,
        ReminderRepeat::Monthly => 3,
    }
}

/// Nhắc hẹn thô → [`ReminderItem`] (thiếu id hoặc thời điểm → `None`; thiếu tiêu đề → nhãn).
pub fn reminder_item_from_raw(r: &RawReminder) -> Option<ReminderItem> {
    let id = r.reminder_key()?.to_owned();
    let at = zalo_time(r.start_time)?;
    let title = r.title();
    Some(ReminderItem {
        id,
        title: if title.is_empty() {
            label::TODO.to_owned()
        } else {
            title
        },
        at,
        repeat: reminder_repeat_from_raw(r.repeat),
        creator_id: r.creator().map(str::to_owned),
    })
}

/// Sắp xếp nhắc hẹn: sắp tới trước (gần nhất trước), rồi các nhắc đã qua (mới nhất trước).
pub fn sort_reminders(items: &mut [ReminderItem], now: Timestamp) {
    items.sort_by(|a, b| {
        let (fa, fb) = (a.at >= now, b.at >= now);
        match (fa, fb) {
            (true, true) => a.at.cmp(&b.at),
            (false, false) => b.at.cmp(&a.at),
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
        }
        .then_with(|| a.id.cmp(&b.id))
    });
}

/// [`Urgency`] → mức độ gửi đi của zproto.
pub fn urgency_to_raw(u: Urgency) -> zproto::api::Urgency {
    match u {
        Urgency::Normal => zproto::api::Urgency::Default,
        Urgency::Important => zproto::api::Urgency::Important,
        Urgency::Urgent => zproto::api::Urgency::Urgent,
    }
}

// ================================================================ người dùng / nhóm

/// Tên hiển thị: tên đầu tiên khác rỗng, cuối cùng là uid.
fn pick_name(candidates: &[Option<&String>], id: &str) -> String {
    candidates
        .iter()
        .find_map(|c| opt_non_empty(*c))
        .unwrap_or_else(|| id.to_owned())
}

/// Hồ sơ (`fetchAccountInfo`...) → [`User`].
pub fn user_from_profile(p: &Profile, is_friend: bool) -> User {
    User {
        id: p.user_id.clone(),
        display_name: pick_name(
            &[
                Some(&p.display_name),
                p.zalo_name.as_ref(),
                p.username.as_ref(),
            ],
            &p.user_id,
        ),
        avatar_url: opt_non_empty(p.avatar.as_ref()),
        phone: opt_non_empty(p.phone_number.as_ref()),
        is_friend,
    }
}

/// Người dùng đầy đủ (`getAllFriends`, `getUserInfo`) → [`User`].
///
/// `getAllFriends` → `is_friend = true`; `getUserInfo` → `u.is_fr == Some(1)`
/// (hoặc [`is_friend_flag`]).
pub fn user_from_zalo_user(u: &ZaloUser, is_friend: bool) -> User {
    User {
        id: u.user_id.clone(),
        display_name: pick_name(
            &[
                Some(&u.display_name),
                u.zalo_name.as_ref(),
                u.username.as_ref(),
            ],
            &u.user_id,
        ),
        avatar_url: opt_non_empty(u.avatar.as_ref()),
        phone: opt_non_empty(u.phone_number.as_ref()),
        is_friend,
    }
}

/// Cờ `isFr` của Zalo (khác 0 là bạn bè).
pub fn is_friend_flag(u: &ZaloUser) -> bool {
    u.is_fr.is_some_and(|f| f != 0)
}

/// Hồ sơ rút gọn (`findUser`) → [`User`] (không biết quan hệ → `is_friend = false`).
pub fn user_from_basic(u: &UserBasic) -> User {
    User {
        id: u.uid.clone(),
        display_name: pick_name(&[u.display_name.as_ref(), u.zalo_name.as_ref()], &u.uid),
        avatar_url: opt_non_empty(u.avatar.as_ref()),
        phone: None,
        is_friend: false,
    }
}

/// Người trong gợi ý / lời mời kết bạn (`getFriendRecommendations`) → [`User`]
/// (không phải bạn; không lưu số điện thoại).
pub fn user_from_recomm(d: &RecommDataInfo) -> User {
    User {
        id: d.user_id.clone(),
        display_name: pick_name(&[d.display_name.as_ref(), d.zalo_name.as_ref()], &d.user_id),
        avatar_url: opt_non_empty(d.avatar.as_ref()),
        phone: None,
        is_friend: false,
    }
}

/// Thời điểm của Zalo (ms, hoặc giây nếu số nhỏ) → [`Timestamp`]; `None` nếu thiếu / lạ.
pub fn zalo_time(t: Option<i64>) -> Option<Timestamp> {
    let t = t.filter(|t| *t > 0)?;
    let ms = if t < 100_000_000_000 { t * 1000 } else { t };
    Timestamp::from_unix_timestamp_nanos(i128::from(ms) * 1_000_000).ok()
}

/// Thông tin nhóm (`getGroupInfo`) → [`Group`].
///
/// `member_ids`: `memberIds`, nếu rỗng thì lấy từ `memVerList` (`"<uid>_<ver>"`), rồi `currentMems`.
/// `member_count`: `totalMember`, thiếu thì bằng số `member_ids`.
pub fn group_from_info(g: &GroupInfo) -> Group {
    let mut member_ids: Vec<UserId> = if !g.member_ids.is_empty() {
        g.member_ids.clone()
    } else if !g.mem_ver_list.is_empty() {
        g.mem_ver_list
            .iter()
            .filter_map(|e| non_empty(e.split('_').next().unwrap_or_default()))
            .collect()
    } else {
        g.current_mems.iter().map(|m| m.id.clone()).collect()
    };
    let mut seen = std::collections::HashSet::new();
    member_ids.retain(|id| !id.is_empty() && seen.insert(id.clone()));
    let member_count = g
        .total_member
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| *n > 0)
        .unwrap_or(u32::try_from(member_ids.len()).unwrap_or(u32::MAX));
    Group {
        id: g.group_id.clone(),
        name: g.name.clone(),
        avatar_url: opt_non_empty(g.avt.as_ref()).or_else(|| opt_non_empty(g.full_avt.as_ref())),
        creator_id: opt_non_empty(g.creator_id.as_ref()),
        admin_ids: g.admin_ids.clone(),
        member_ids,
        member_count,
        settings: g.setting.as_ref().map(group_settings_from_raw),
    }
}

/// `setting` của `getGroupInfo` → [`GroupSettings`].
pub fn group_settings_from_raw(s: &GroupSetting) -> GroupSettings {
    GroupSettings {
        lock_rename: s.block_name != 0,
        sign_admin_msg: s.sign_admin_msg != 0,
        admin_only_pin: s.set_topic_only != 0,
        new_members_see_history: s.enable_msg_history != 0,
        join_approval: s.join_appr != 0,
        lock_create_note: s.lock_create_post != 0,
        lock_create_poll: s.lock_create_poll != 0,
        lock_send_msg: s.lock_send_msg != 0,
        lock_view_members: s.lock_view_member != 0,
    }
}

/// [`GroupSettings`] → tham số `updateGroupSettings`.
pub fn group_settings_update(s: &GroupSettings) -> GroupSettingsUpdate {
    GroupSettingsUpdate {
        block_name: s.lock_rename,
        sign_admin_msg: s.sign_admin_msg,
        set_topic_only: s.admin_only_pin,
        enable_msg_history: s.new_members_see_history,
        join_appr: s.join_approval,
        lock_create_post: s.lock_create_note,
        lock_create_poll: s.lock_create_poll,
        lock_send_msg: s.lock_send_msg,
        lock_view_member: s.lock_view_members,
    }
}

// ================================================================ Phase 6.5

/// `gender` của Zalo (0 nam, 1 nữ).
pub fn gender_from_raw(g: Option<i64>) -> Gender {
    match g {
        Some(0) => Gender::Male,
        Some(1) => Gender::Female,
        _ => Gender::Unknown,
    }
}

/// Ngày sinh `"YYYY-MM-DD"`: từ `sdob` (`"dd/mm/yyyy"`, live 2026-12-14), không có thì từ `dob`
/// (giây hoặc ms Unix; cộng 12 giờ để nửa đêm giờ địa phương ±12h vẫn ra đúng ngày).
/// Năm bị ẩn / dữ liệu lạ → `None`.
pub fn dob_from_raw(sdob: Option<&str>, dob: Option<i64>) -> Option<String> {
    if let Some(s) = sdob.map(str::trim).filter(|s| !s.is_empty()) {
        let parts: Vec<&str> = s.split(['/', '-']).collect();
        if let [d, m, y] = parts[..]
            && let (Ok(d), Ok(m), Ok(y)) = (d.parse::<u8>(), m.parse::<u8>(), y.parse::<i32>())
            && let Ok(month) = time::Month::try_from(m)
            && let Ok(date) = time::Date::from_calendar_date(y, month, d)
            && y > 1900
        {
            return Some(date_ymd(date));
        }
    }
    let t = dob.filter(|t| *t != 0)?;
    let secs = if t.abs() < 100_000_000_000 {
        t
    } else {
        t / 1000
    };
    let at = Timestamp::from_unix_timestamp(secs.checked_add(12 * 3600)?).ok()?;
    Some(date_ymd(at.date()))
}

fn date_ymd(d: time::Date) -> String {
    format!("{:04}-{:02}-{:02}", d.year(), u8::from(d.month()), d.day())
}

/// Chi tiết bình chọn thô → [`PollDetail`]. `closed` gồm cả hết hạn (`expired_time` ≤ `now_ms`).
/// `voted` của phương án: cờ của Zalo hoặc mình nằm trong `voters`.
pub fn poll_detail(p: &RawPollDetail, group_id: &str, own_uid: &str, now_ms: i64) -> PollDetail {
    let options: Vec<PollOption> = p
        .options
        .iter()
        .map(|o| PollOption {
            id: u64::try_from(o.option_id).unwrap_or_default(),
            text: o.content.clone(),
            votes: u32::try_from(o.votes.max(0)).unwrap_or(u32::MAX),
            voted: o.voted || o.voters.iter().any(|v| v == own_uid),
            voter_ids: o.voters.clone(),
        })
        .collect();
    let expired = p.expired_time.is_some_and(|t| t > 0 && t <= now_ms);
    let distinct_voters = {
        let mut ids: Vec<&String> = options.iter().flat_map(|o| &o.voter_ids).collect();
        ids.sort();
        ids.dedup();
        ids.len()
    };
    let total = p
        .num_vote
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(u32::try_from(distinct_voters).unwrap_or(u32::MAX));
    PollDetail {
        id: u64::try_from(p.poll_id).unwrap_or_default(),
        group_id: p
            .group_id
            .clone()
            .filter(|g| !g.is_empty())
            .unwrap_or_else(|| group_id.to_owned()),
        question: p.question.clone(),
        options,
        creator_id: non_empty(&p.creator),
        multi_choice: p.allow_multi_choices,
        allow_add_option: p.allow_add_new_option,
        anonymous: p.is_anonymous,
        closed: p.closed || expired,
        expires_at: zalo_time(p.expired_time),
        total_voters: total,
    }
}

/// `msg_type` (số, như `cliMsgType`) của tin ghim → nhãn xem trước.
fn pinned_preview(t: &TopicDetail) -> String {
    let title = t.param_str("title");
    let kind = t
        .param_str("msg_type")
        .and_then(|k| k.parse::<i64>().ok())
        .and_then(msg_type_from_cli);
    match kind {
        None | Some("webchat") => title.unwrap_or_else(|| label::MESSAGE.to_owned()),
        Some("share.file") => labeled(label::FILE, title),
        Some("chat.recommended") => labeled(label::LINK, title),
        Some(k) => {
            // Ảnh/video/thoại/GIF/sticker: nhãn loại (tiêu đề nếu có là chú thích).
            let base = preview_text(&content_from_raw(k, &Value::Null));
            match title {
                Some(t) => format!("{base} {t}"),
                None => base,
            }
        }
    }
}

/// Mục bảng tin → [`BoardItem`] kèm thời điểm tạo (ms, 0 nếu không biết) để sắp xếp.
pub fn board_item(e: &BoardEntry) -> Option<(BoardItem, i64)> {
    match e {
        BoardEntry::Note(t) => Some((
            BoardItem::Note {
                id: t.id.clone(),
                title: t.param_str("title").unwrap_or_default(),
                creator_id: t.creator_id.clone(),
                created_at: zalo_time(t.create_time),
            },
            t.create_time.unwrap_or_default(),
        )),
        BoardEntry::PinnedMessage(t) => Some((
            BoardItem::PinnedMessage {
                message_id: t.param_str("global_msg_id").unwrap_or_else(|| t.id.clone()),
                sender_id: t
                    .param_str("senderUid")
                    .or_else(|| t.creator_id.clone())
                    .unwrap_or_default(),
                preview: pinned_preview(t),
            },
            t.create_time.unwrap_or_default(),
        )),
        BoardEntry::Poll(p) => Some((
            BoardItem::Poll {
                poll_id: u64::try_from(p.poll_id).ok().filter(|id| *id > 0)?,
                question: p.question.clone(),
            },
            p.created_time.unwrap_or_default(),
        )),
        BoardEntry::Unknown { .. } => None,
    }
}

/// Thẻ phân loại thô → [`Label`] (id hội thoại bỏ tiền tố `g`/`u`; màu thêm `#` nếu thiếu).
pub fn labels_from_raw(l: &RawLabels) -> Vec<Label> {
    l.label_data
        .iter()
        .map(|d| {
            let color = d.color.trim();
            Label {
                id: d.id,
                text: d.text.clone(),
                color: if color.is_empty() || color.starts_with('#') {
                    color.to_owned()
                } else {
                    format!("#{color}")
                },
                emoji: non_empty(&d.emoji),
                thread_ids: d
                    .conversations
                    .iter()
                    .map(|c| label_conv::parse(c).0)
                    .filter(|id| !id.is_empty())
                    .collect(),
            }
        })
        .collect()
}

// ================================================================ reaction

/// Bảng `rIcon` của Zalo (`Reactions` của zca-js, protocol-notes mục 6.6) ↔ emoji Unicode.
///
/// Sáu mục đầu là bộ reaction nhanh mặc định. Không có trong bảng (vd. `:-f`, `:-l`, `:-r`,
/// `/-share` — chưa rõ nghĩa) → hiển thị nguyên mã.
pub const REACTIONS: &[(&str, &str)] = &[
    ("/-heart", "❤️"),
    ("/-strong", "👍"),
    (":>", "😆"),
    (":o", "😮"),
    (":-((", "😢"),
    (":-h", "😡"),
    (":-*", "😘"),
    (":')", "😂"),
    ("/-shit", "💩"),
    ("/-rose", "🌹"),
    ("/-break", "💔"),
    ("/-weak", "👎"),
    (";xx", "😍"),
    (";-/", "😕"),
    (";-)", "😉"),
    ("/-fade", "🥀"),
    ("/-li", "☀️"),
    ("/-bd", "🎂"),
    ("/-bome", "💣"),
    ("/-ok", "👌"),
    ("/-v", "✌️"),
    ("/-thanks", "🙇"),
    ("/-punch", "👊"),
    ("_()_", "🙏"),
    ("/-no", "🙅"),
    ("/-bad", "😖"),
    ("/-loveu", "🥰"),
    ("--b", "😓"),
    (":((", "😭"),
    ("x-)", "😏"),
    ("8-)", "🤓"),
    (";-d", "😁"),
    ("b-)", "😎"),
    (":--|", "😐"),
    ("p-(", "😔"),
    (":-bye", "👋"),
    ("|-)", "😴"),
    (":wipe", "😅"),
    (":-dig", "👃"),
    ("&-(", "😧"),
    (":handclap", "👏"),
    (">-|", "😠"),
    (";-x", "🤐"),
    (":-o", "😲"),
    (";-s", "😳"),
    (";-a", "😨"),
    (":-<", "☹️"),
    (":))", "🤣"),
    ("$-)", "🤑"),
    ("/-beer", "🍺"),
];

/// Số reaction nhanh ở đầu [`REACTIONS`].
pub const QUICK_REACTION_COUNT: usize = 6;

/// So khớp emoji bỏ qua variation selector U+FE0F ("❤" == "❤️").
fn same_emoji(a: &str, b: &str) -> bool {
    a.chars()
        .filter(|c| *c != '\u{FE0F}')
        .eq(b.chars().filter(|c| *c != '\u{FE0F}'))
}

/// `rIcon` của Zalo → emoji để hiển thị. Không có trong bảng → trả nguyên mã.
pub fn reaction_emoji(icon: &str) -> String {
    REACTIONS
        .iter()
        .find(|(i, _)| *i == icon)
        .map(|(_, e)| (*e).to_owned())
        .unwrap_or_else(|| icon.to_owned())
}

/// Emoji → `rIcon` để gửi. Không có trong bảng → trả nguyên chuỗi (nên mã lạ do
/// [`reaction_emoji`] trả về vẫn đi được hai chiều; zproto gán `rType = -1` cho icon lạ).
pub fn emoji_to_icon(emoji: &str) -> String {
    REACTIONS
        .iter()
        .find(|(_, e)| same_emoji(e, emoji))
        .map(|(i, _)| (*i).to_owned())
        .unwrap_or_else(|| emoji.to_owned())
}

// ================================================================ event → thay đổi

/// Ý nghĩa của một event realtime đối với dữ liệu của app. Lớp Sync áp từng `Change`
/// vào Store rồi phát lên EventBus.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// Tin mới (hoặc tin cũ tải lại) — chèn hoặc cập nhật theo `id`.
    Upsert(Box<Message>),
    /// Tin `message_id` bị thu hồi bởi `by`.
    Recall {
        thread_id: ThreadId,
        thread_kind: ThreadKind,
        message_id: MessageId,
        client_id: String,
        by: UserId,
    },
    /// `user_id` thả (`emoji = Some`) hoặc gỡ **mọi** reaction của mình (`None`) trên tin.
    Reaction {
        thread_id: ThreadId,
        thread_kind: ThreadKind,
        message_id: MessageId,
        client_id: String,
        user_id: UserId,
        emoji: Option<String>,
        at: Timestamp,
    },
    /// `user_id` đang soạn tin.
    Typing {
        thread_id: ThreadId,
        thread_kind: ThreadKind,
        user_id: UserId,
        at: Timestamp,
    },
    /// Đã xem tới tin `message_id`. 1-1: `user_ids = [thread_id]` (người kia).
    Seen {
        thread_id: ThreadId,
        thread_kind: ThreadKind,
        message_id: MessageId,
        user_ids: Vec<UserId>,
        /// Nhóm: mình nằm trong danh sách đã xem.
        by_self: bool,
    },
    /// Đã nhận tin `message_id`.
    Delivered {
        thread_id: ThreadId,
        thread_kind: ThreadKind,
        message_id: MessageId,
        user_ids: Vec<UserId>,
        /// Đã xem luôn.
        seen: bool,
        by_self: bool,
    },
    /// Nhóm thay đổi (thành viên, tên, ảnh, quyền...) — Sync nên tải lại `getGroupInfo`.
    GroupUpdated {
        group_id: ThreadId,
        kind: GroupEventKind,
        act: String,
        is_self: bool,
    },
    /// Bình chọn `poll_id` của nhóm có thay đổi (sự kiện bảng tin / ghim chủ đề bình chọn).
    PollUpdated { group_id: ThreadId, poll_id: u64 },
    /// Mình đã rời nhóm / bị mời ra khỏi nhóm (`leave`, `remove_member`, `block_member` có
    /// mình trong `updateMembers`) — Sync xoá hội thoại nhóm khỏi máy.
    GroupLeft { group_id: ThreadId },
    /// Quan hệ bạn bè thay đổi (kết bạn, huỷ, chặn, rút / từ chối lời mời...).
    FriendUpdated {
        user_id: UserId,
        kind: FriendEventKind,
        is_self: bool,
    },
    /// Người khác gửi lời mời kết bạn cho mình (`req_v2`, `fromUid != mình`).
    FriendRequestReceived {
        user_id: UserId,
        /// Lời nhắn kèm lời mời (`data.message`, có thể rỗng).
        message: String,
    },
}

/// Event realtime → các thay đổi dữ liệu (hàm thuần).
///
/// Không sinh thay đổi (trả rỗng), lớp Sync tự xử lý nếu cần: `Connected`, `Disconnected`,
/// `DuplicateConnection` (trạng thái kết nối), `FileDone` (thuộc luồng upload), `SyncAction`,
/// `Unknown`, `Error`; group/friend event không xác định được ID.
pub fn changes_from_event(event: &Event, own_uid: &str) -> Vec<Change> {
    match event {
        Event::Message { thread_type, msg } => vec![raw_message_change(msg, *thread_type, own_uid)],
        Event::OldMessages { thread_type, msgs } => msgs
            .iter()
            .map(|m| raw_message_change(m, *thread_type, own_uid))
            .collect(),
        Event::Undo {
            thread_type,
            msg,
            undo,
        } => vec![Change::Recall {
            thread_id: msg.thread_id(*thread_type, own_uid).to_owned(),
            thread_kind: thread_kind(*thread_type),
            message_id: undo.global_msg_id.clone(),
            client_id: undo.cli_msg_id.clone(),
            by: resolve_uid(&msg.uid_from, own_uid),
        }],
        Event::Reaction {
            thread_type,
            reaction,
        } => reaction_changes(reaction, *thread_type, own_uid),
        Event::OldReactions {
            thread_type,
            reactions,
        } => reactions
            .iter()
            .flat_map(|r| reaction_changes(r, *thread_type, own_uid))
            .collect(),
        Event::Typing(t) => vec![Change::Typing {
            thread_id: t.thread_id.clone(),
            thread_kind: thread_kind(t.thread_type),
            user_id: t.uid.clone(),
            at: timestamp_from_str(&t.ts),
        }],
        Event::Seen(s) => {
            let user_ids = if s.seen_uids.is_empty() && s.thread_type == ThreadType::User {
                vec![s.thread_id.clone()]
            } else {
                s.seen_uids.clone()
            };
            vec![Change::Seen {
                thread_id: s.thread_id.clone(),
                thread_kind: thread_kind(s.thread_type),
                message_id: s.msg_id.clone(),
                user_ids,
                by_self: s.is_self,
            }]
        }
        Event::Delivered(d) => vec![Change::Delivered {
            thread_id: d.thread_id.clone(),
            thread_kind: thread_kind(d.thread_type),
            message_id: d.msg_id.clone(),
            user_ids: d.delivered_uids.clone(),
            seen: d.seen,
            by_self: d.is_self,
        }],
        Event::Group(g) if !g.thread_id.is_empty() => {
            let removes_me = matches!(
                g.kind,
                GroupEventKind::Leave | GroupEventKind::RemoveMember | GroupEventKind::BlockMember
            ) && g.update_members().iter().any(|m| m.id == own_uid);
            if removes_me {
                vec![Change::GroupLeft {
                    group_id: g.thread_id.clone(),
                }]
            } else {
                let mut out = vec![Change::GroupUpdated {
                    group_id: g.thread_id.clone(),
                    kind: g.kind,
                    act: g.act.clone(),
                    is_self: g.is_self,
                }];
                if let Some(poll_id) = poll_id_in_group_event(&g.data) {
                    out.push(Change::PollUpdated {
                        group_id: g.thread_id.clone(),
                        poll_id,
                    });
                }
                out
            }
        }
        Event::Friend(f)
            if f.kind == FriendEventKind::Request && !f.is_self && !f.thread_id.is_empty() =>
        {
            vec![Change::FriendRequestReceived {
                user_id: f.thread_id.clone(),
                message: f
                    .data
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .trim()
                    .to_owned(),
            }]
        }
        Event::Friend(f) if !f.thread_id.is_empty() => vec![Change::FriendUpdated {
            user_id: f.thread_id.clone(),
            kind: f.kind,
            is_self: f.is_self,
        }],
        _ => Vec::new(),
    }
}

/// Id bình chọn trong sự kiện nhóm: `groupTopic` / `topic` (object hoặc chuỗi JSON) có
/// `params.pollId` (`GroupTopicPollParams` của zca-js, `type` 3).
fn poll_id_in_group_event(data: &Value) -> Option<u64> {
    ["groupTopic", "topic"].iter().find_map(|k| {
        let topic = parse_json_string(data.get(*k)?.clone());
        let params = topic.get("params").cloned().map(parse_json_string)?;
        deep_num(&params, POLL_ID_KEYS, 1)
    })
}

/// Tin thô (có thể là thu hồi, gặp trong `OldMessages`) → thay đổi.
fn raw_message_change(msg: &RawMessage, kind: ThreadType, own_uid: &str) -> Change {
    match msg.undo() {
        Some(undo) => Change::Recall {
            thread_id: msg.thread_id(kind, own_uid).to_owned(),
            thread_kind: thread_kind(kind),
            message_id: undo.global_msg_id,
            client_id: undo.cli_msg_id,
            by: resolve_uid(&msg.uid_from, own_uid),
        },
        None => Change::Upsert(Box::new(message_from_raw(msg, kind, own_uid))),
    }
}

/// Một reaction có thể nhắm nhiều tin (`rMsg[]`) → mỗi tin một `Change`.
fn reaction_changes(r: &RawReaction, kind: ThreadType, own_uid: &str) -> Vec<Change> {
    let thread_id = r.thread_id(kind, own_uid).to_owned();
    let user_id = resolve_uid(&r.uid_from, own_uid);
    let emoji = non_empty(&r.content.r_icon).map(|i| reaction_emoji(&i));
    let at = timestamp_from_str(&r.ts);
    r.content
        .r_msg
        .iter()
        .filter(|t| !t.g_msg_id.is_empty() || !t.c_msg_id.is_empty())
        .map(|t| Change::Reaction {
            thread_id: thread_id.clone(),
            thread_kind: thread_kind(kind),
            message_id: t.g_msg_id.clone(),
            client_id: t.c_msg_id.clone(),
            user_id: user_id.clone(),
            emoji: emoji.clone(),
            at,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn num_field_accepts_strings_and_floats() {
        let v = json!({"a": "12", "b": 3.9, "c": -1, "d": "x", "e": "4.5"});
        assert_eq!(num_field(&v, "a"), Some(12));
        assert_eq!(num_field(&v, "b"), Some(3));
        assert_eq!(num_field(&v, "c"), None);
        assert_eq!(num_field(&v, "d"), None);
        assert_eq!(num_field(&v, "e"), Some(4));
    }

    #[test]
    fn reaction_table_is_bijective() {
        for (i, (icon, emoji)) in REACTIONS.iter().enumerate() {
            assert_ne!(
                zproto::api::reaction_type(icon),
                -1,
                "{icon} không có rType"
            );
            for (icon2, emoji2) in &REACTIONS[i + 1..] {
                assert_ne!(icon, icon2);
                assert!(!same_emoji(emoji, emoji2), "{emoji} trùng");
            }
        }
    }

    #[test]
    fn file_name_fallback() {
        assert_eq!(
            file_name_from_url("https://f.example.invalid/a/b/bao-cao.pdf?x=1"),
            "bao-cao.pdf"
        );
        assert_eq!(file_name_from_url("https://f.example.invalid/"), "tệp");
    }

    #[test]
    fn timestamp_bounds() {
        assert_eq!(timestamp_from_ms(i64::MAX), Timestamp::UNIX_EPOCH);
        assert_eq!(timestamp_from_str("rác"), Timestamp::UNIX_EPOCH);
        assert_eq!(timestamp_from_ms(1_700_000_000_123).millisecond(), 123);
    }
}
