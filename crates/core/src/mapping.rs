//! Chuyển kiểu thô của `zproto` sang mô hình `shared::model` của Nhắn.
//!
//! Toàn bộ là **hàm thuần** (không I/O, không panic với dữ liệu lạ): dữ liệu Zalo không đúng
//! hình dạng mong đợi được hạ xuống [`Content::Unsupported`] thay vì báo lỗi.
//!
//! - Tin nhắn: [`message_from_raw`], [`content_from_raw`], [`preview_text`], [`quote_preview`].
//! - Danh bạ / nhóm: [`user_from_profile`], [`user_from_zalo_user`], [`user_from_basic`],
//!   [`user_from_recomm`], [`group_from_info`].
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
    Content, Group, Mention, Message, MessageId, QuotePreview, SendStatus, StickerInfo, ThreadId,
    ThreadKind, User, UserId,
};
use zproto::ThreadType;
use zproto::api::MessageRef;
use zproto::types::event::{Event, FriendEventKind, GroupEventKind, Reaction as RawReaction};
use zproto::types::friend::{RecommDataInfo, User as ZaloUser, UserBasic};
use zproto::types::group::GroupInfo;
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
/// | `chat.recommended`, `chat.link` | `Link` (danh thiếp → `Unsupported`) |
/// | khác / hình dạng lạ / object thu hồi | `Unsupported { kind, summary }` |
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
        "chat.location.new" => {
            let detail = first_str(c, &["description", "title"]);
            unsupported(msg_type, labeled(label::LOCATION, detail))
        }
        "chat.doodle" => unsupported(msg_type, label::DOODLE.to_owned()),
        "group.poll" => {
            let params = params_of(c);
            let detail = str_field(c, "title").or_else(|| str_field(&params, "question"));
            unsupported(msg_type, labeled(label::POLL, detail))
        }
        "chat.todo" => {
            let params = params_of(c);
            let detail = params
                .get("item")
                .and_then(|i| str_field(i, "content"))
                .or_else(|| str_field(c, "title"));
            unsupported(msg_type, labeled(label::TODO, detail))
        }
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
            url,
            thumb_url: str_field(c, "thumb").or_else(|| str_field(&params, "thumbUrl")),
            duration_ms: num_field(&params, "duration"),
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
            duration_ms: num_field(&params, "duration"),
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
        return unsupported(kind, labeled(label::CARD, title));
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
    Message {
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
        content: content_from_raw(&raw.msg_type, &raw.content),
        quote: raw.quote.as_ref().map(|q| quote_preview(q, own_uid)),
        mentions: raw
            .mentions
            .as_deref()
            .map(mentions_from_raw)
            .unwrap_or_default(),
        reactions: Vec::new(),
        recalled: raw.undo().is_some(),
        status: SendStatus::Sent,
        sent_at: timestamp_from_ms(raw.ts_ms()),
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
        settings: None,
    }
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
                vec![Change::GroupUpdated {
                    group_id: g.thread_id.clone(),
                    kind: g.kind,
                    act: g.act.clone(),
                    is_self: g.is_self,
                }]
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
