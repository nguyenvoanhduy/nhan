//! Tin nhắn: sendMessage (chữ, trả lời, @nhắc tên), sendSticker, addReaction, undo (thu hồi),
//! deleteMessage (xoá phía mình), forwardMessage, getCloudMessage (lịch sử nhóm),
//! sendSeenEvent, sendDeliveredEvent, sendTypingEvent — `docs/protocol-notes.md` mục 6.4.
//!
//! Tham số mỗi API dựng bằng hàm thuần (`*_req`) để test được không cần mạng.
//! `getGroupChatHistory` (`/api/group/history`) không port: Zalo đã gỡ endpoint, zca-js 2.4.0
//! đánh dấu deprecated và dùng `getCloudMessage`. Lịch sử 1-1 không có API HTTP.
//!
//! Gửi ảnh/tệp: xem `upload.rs` (mục 7).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::Zalo;
use crate::login::now_ms;
use crate::types::{Mention, RawMessage, ThreadType, de_id, de_opt_id, parse_json_string};
use crate::{Error, Result};

/// `MAX_MESSAGES_PER_SEND` của zca-js (seen/delivered).
pub const MAX_MESSAGES_PER_SEND: usize = 50;

// ================================================================ kiểu công khai

/// Tham chiếu một tin nhắn: đủ để thả reaction, thu hồi, xoá.
///
/// `send_message`/`send_sticker` trả về kiểu này; lấy từ tin nhận được bằng `From<&RawMessage>`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageRef {
    /// ID toàn cục (`msgId` / `globalMsgId`).
    pub msg_id: String,
    /// ID phía client (`cliMsgId` = `clientId` lúc gửi, ms).
    pub cli_msg_id: String,
}

impl From<&RawMessage> for MessageRef {
    fn from(m: &RawMessage) -> Self {
        Self {
            msg_id: m.msg_id.clone(),
            cli_msg_id: m.cli_msg_id.clone(),
        }
    }
}

/// Kiểu chữ (`TextStyle` của zca-js).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextStyleKind {
    Bold,
    Italic,
    Underline,
    StrikeThrough,
    Red,
    Orange,
    Yellow,
    Green,
    Small,
    Big,
    UnorderedList,
    OrderedList,
    /// Thụt lề `n` mức (zca-js `indentSize`, mặc định 1) → `ind_<n>0`.
    Indent(u32),
}

impl TextStyleKind {
    /// Mã `st` gửi lên Zalo.
    pub fn code(self) -> String {
        match self {
            Self::Bold => "b".into(),
            Self::Italic => "i".into(),
            Self::Underline => "u".into(),
            Self::StrikeThrough => "s".into(),
            Self::Red => "c_db342e".into(),
            Self::Orange => "c_f27806".into(),
            Self::Yellow => "c_f7b503".into(),
            Self::Green => "c_15a85f".into(),
            Self::Small => "f_13".into(),
            Self::Big => "f_18".into(),
            Self::UnorderedList => "lst_1".into(),
            Self::OrderedList => "lst_2".into(),
            Self::Indent(n) => format!("ind_{n}0"),
        }
    }

    /// Ngược với [`Self::code`]: `"ind_20"` → `Indent(2)` (`ind_<n>0`; thiếu số 0 cuối vẫn nhận).
    /// Mã lạ → `None`.
    pub fn from_code(st: &str) -> Option<Self> {
        Some(match st.trim() {
            "b" => Self::Bold,
            "i" => Self::Italic,
            "u" => Self::Underline,
            "s" => Self::StrikeThrough,
            "c_db342e" => Self::Red,
            "c_f27806" => Self::Orange,
            "c_f7b503" => Self::Yellow,
            "c_15a85f" => Self::Green,
            "f_13" => Self::Small,
            "f_18" => Self::Big,
            "lst_1" => Self::UnorderedList,
            "lst_2" => Self::OrderedList,
            other => {
                let n = other.strip_prefix("ind_")?;
                let n = n.strip_suffix('0').filter(|x| !x.is_empty()).unwrap_or(n);
                Self::Indent(n.parse().ok().filter(|v| *v > 0)?)
            }
        })
    }
}

/// Một đoạn định dạng. `start`/`len` tính theo đơn vị UTF-16 (như JS `String.length`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextStyle {
    pub start: usize,
    pub len: usize,
    pub kind: TextStyleKind,
}

/// Mức khẩn (`Urgency` của zca-js).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Urgency {
    #[default]
    Default,
    /// Quan trọng.
    Important,
    /// Khẩn cấp.
    Urgent,
}

/// Nội dung tin chữ. Tạo bằng `MessageContent::new("...")` hoặc `"...".into()`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MessageContent {
    pub msg: String,
    /// `@nhắc tên` — chỉ áp dụng cho nhóm (1-1 bị bỏ qua như zca-js).
    /// `pos`/`len` theo đơn vị UTF-16; `kind` tự tính lại (`uid == "-1"` → @All).
    pub mentions: Vec<Mention>,
    pub styles: Vec<TextStyle>,
    pub urgency: Urgency,
    /// Tin tự huỷ sau `ttl` ms; 0 = không.
    pub ttl: i64,
}

impl MessageContent {
    pub fn new(msg: impl Into<String>) -> Self {
        Self {
            msg: msg.into(),
            ..Self::default()
        }
    }

    /// Thêm `@nhắc tên` (`uid = "-1"` là @All).
    pub fn mention(mut self, uid: impl Into<String>, pos: i64, len: i64) -> Self {
        self.mentions.push(Mention {
            uid: uid.into(),
            pos,
            len,
            kind: 0,
        });
        self
    }

    pub fn style(mut self, start: usize, len: usize, kind: TextStyleKind) -> Self {
        self.styles.push(TextStyle { start, len, kind });
        self
    }

    pub fn urgency(mut self, urgency: Urgency) -> Self {
        self.urgency = urgency;
        self
    }

    pub fn ttl(mut self, ttl: i64) -> Self {
        self.ttl = ttl;
        self
    }
}

impl From<&str> for MessageContent {
    fn from(s: &str) -> Self {
        Self::new(s)
    }
}

impl From<String> for MessageContent {
    fn from(s: String) -> Self {
        Self::new(s)
    }
}

/// Reaction: `icon` (`rIcon`), `r_type`, `source` (mục 6.6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReactionIcon {
    pub icon: String,
    pub r_type: i64,
    pub source: i64,
}

impl ReactionIcon {
    /// Icon trong bảng của zca-js (`Reactions`). Icon lạ → `rType = -1` như zca-js.
    pub fn new(icon: &str) -> Self {
        Self {
            icon: icon.to_owned(),
            r_type: reaction_type(icon),
            source: 6,
        }
    }

    /// Bỏ reaction (`Reactions.NONE`).
    pub fn none() -> Self {
        Self::new("")
    }

    /// Reaction tuỳ ý (`CustomReaction`).
    pub fn custom(icon: impl Into<String>, r_type: i64, source: i64) -> Self {
        Self {
            icon: icon.into(),
            r_type,
            source,
        }
    }
}

impl From<&str> for ReactionIcon {
    fn from(icon: &str) -> Self {
        Self::new(icon)
    }
}

/// `rIcon` → `rType` (bảng mục 6.6). Không có trong bảng → -1.
pub fn reaction_type(icon: &str) -> i64 {
    match icon {
        "/-heart" => 5,
        "/-strong" => 3,
        ":>" => 0,
        ":o" => 32,
        ":-((" => 2,
        ":-h" => 20,
        ":-*" => 8,
        ":')" => 7,
        "/-shit" => 66,
        "/-rose" => 120,
        "/-break" => 65,
        "/-weak" => 4,
        ";xx" => 29,
        ";-/" => 51,
        ";-)" => 45,
        "/-fade" => 121,
        "/-li" => 67,
        "/-bd" => 126,
        "/-bome" => 127,
        "/-ok" => 68,
        "/-v" => 69,
        "/-thanks" => 70,
        "/-punch" => 71,
        "/-share" => 72,
        "_()_" => 73,
        "/-no" => 131,
        "/-bad" => 132,
        "/-loveu" => 133,
        "--b" => 1,
        ":((" => 16,
        "x-)" => 21,
        "8-)" => 22,
        ";-d" => 23,
        "b-)" => 26,
        ":--|" => 30,
        "p-(" => 35,
        ":-bye" => 36,
        "|-)" => 38,
        ":wipe" => 39,
        ":-dig" => 42,
        "&-(" => 44,
        ":handclap" => 46,
        ">-|" => 47,
        ":-f" => 48,
        ":-l" => 49,
        ":-r" => 50,
        ";-x" => 52,
        ":-o" => 53,
        ";-s" => 54,
        ";-a" => 60,
        ":-<" => 61,
        ":))" => 62,
        "$-)" => 63,
        "/-beer" => 99,
        _ => -1,
    }
}

/// Đích của typing 1-1 (`DestType` của zca-js).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DestType {
    Group = 1,
    #[default]
    User = 3,
    Page = 5,
}

/// Tin cần chuyển tiếp (`ForwardMessagePayload`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ForwardPayload {
    pub message: String,
    pub ttl: i64,
    pub reference: Option<ForwardReference>,
}

/// Tin gốc được chuyển tiếp (`reference` của zca-js).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ForwardReference {
    pub id: String,
    pub ts: i64,
    pub log_src_type: i64,
    pub fw_lvl: i64,
}

/// Kết quả `forwardMessage`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ForwardResult {
    pub success: Vec<ForwardSuccess>,
    pub fail: Vec<ForwardFail>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ForwardSuccess {
    #[serde(deserialize_with = "de_id")]
    pub client_id: String,
    #[serde(deserialize_with = "de_id")]
    pub msg_id: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ForwardFail {
    #[serde(deserialize_with = "de_id")]
    pub client_id: String,
    #[serde(rename = "error_code", deserialize_with = "de_id")]
    pub error_code: String,
}

/// Một trang lịch sử nhóm (`GetCloudMessageResponse`).
///
/// `group_msgs` giữ nguyên dạng thô: `uidFrom == "0"` là chính mình (zca-js đổi sang uid).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CloudMessagePage {
    pub error: Option<i64>,
    pub group_msgs: Vec<RawMessage>,
    /// Con trỏ cho trang cũ hơn.
    #[serde(deserialize_with = "de_id")]
    pub last_msg_id: String,
    #[serde(deserialize_with = "de_id")]
    pub min_msg_id: String,
    #[serde(deserialize_with = "de_id")]
    pub max_msg_id: String,
    #[serde(deserialize_with = "de_opt_id")]
    pub msg_jump_id: Option<String>,
    /// 1 = còn tin cũ hơn.
    pub has_more: i64,
    /// 1 = trang sau phải lấy ở kho tin cũ (`getoldv2`); truyền lại vào `is_old`.
    pub is_old: i64,
    /// 1 và trang rỗng → dừng phân trang.
    pub is_filtered: i64,
    pub is_filtered_by_phase: Option<i64>,
    pub is_filtered_by_time_join: Option<i64>,
    #[serde(deserialize_with = "de_opt_id")]
    pub root_msg_id: Option<String>,
    pub is_root_del: Option<i64>,
    pub ts_join_group: Option<i64>,
}

// ================================================================ API

impl Zalo {
    /// `sendMessage` (chỉ chữ): gửi tin tới `thread_id`, có thể trả lời (`quote`) một tin.
    ///
    /// Trả về `msgId` của Zalo và `cliMsgId` (= `clientId` đã gửi).
    pub async fn send_message(
        &self,
        content: impl Into<MessageContent>,
        quote: Option<&RawMessage>,
        thread_id: &str,
        kind: ThreadType,
    ) -> Result<MessageRef> {
        self.send_message_with_client_id(content, quote, thread_id, kind, now_ms())
            .await
    }

    /// Như [`Self::send_message`] nhưng `clientId` do bên gọi chọn (ms), để hiển thị tin
    /// "đang gửi" trước và khớp với bản máy chủ gửi về qua WebSocket theo `cliMsgId`.
    pub async fn send_message_with_client_id(
        &self,
        content: impl Into<MessageContent>,
        quote: Option<&RawMessage>,
        thread_id: &str,
        kind: ThreadType,
        client_id: i64,
    ) -> Result<MessageRef> {
        let ctx = Ctx {
            now: client_id,
            ..self.ctx()
        };
        let req = send_text_req(&content.into(), quote, thread_id, kind, &ctx)?;
        let data = self.exec(req).await?;
        Ok(MessageRef {
            msg_id: parse_msg_id(&data)?,
            cli_msg_id: ctx.now.to_string(),
        })
    }

    /// `sendSticker`. `sticker_id`/`cate_id`/`sticker_type` lấy từ `getStickersDetail`.
    pub async fn send_sticker(
        &self,
        sticker_id: i64,
        cate_id: i64,
        sticker_type: i64,
        thread_id: &str,
        kind: ThreadType,
    ) -> Result<MessageRef> {
        self.send_sticker_with_client_id(
            sticker_id,
            cate_id,
            sticker_type,
            thread_id,
            kind,
            now_ms(),
        )
        .await
    }

    /// Như [`Self::send_sticker`] nhưng `clientId` (ms) do bên gọi chọn (hiện tin "đang gửi").
    pub async fn send_sticker_with_client_id(
        &self,
        sticker_id: i64,
        cate_id: i64,
        sticker_type: i64,
        thread_id: &str,
        kind: ThreadType,
        client_id: i64,
    ) -> Result<MessageRef> {
        let ctx = Ctx {
            now: client_id,
            ..self.ctx()
        };
        let req = sticker_req(sticker_id, cate_id, sticker_type, thread_id, kind, &ctx)?;
        let data = self.exec(req).await?;
        Ok(MessageRef {
            msg_id: parse_msg_id(&data)?,
            cli_msg_id: ctx.now.to_string(),
        })
    }

    /// `addReaction`: thả (hoặc bỏ, với [`ReactionIcon::none`]) reaction. Trả về `msgIds`.
    pub async fn add_reaction(
        &self,
        icon: impl Into<ReactionIcon>,
        target: &MessageRef,
        thread_id: &str,
        kind: ThreadType,
    ) -> Result<Vec<String>> {
        let req = reaction_req(&icon.into(), target, thread_id, kind, &self.ctx())?;
        Ok(parse_reaction_ids(self.exec(req).await?))
    }

    /// `undo`: thu hồi tin của mình (với mọi người).
    pub async fn undo(&self, target: &MessageRef, thread_id: &str, kind: ThreadType) -> Result<()> {
        let req = undo_req(target, thread_id, kind, &self.ctx())?;
        self.exec(req).await.map(drop)
    }

    /// `deleteMessage`: xoá tin. `owner_id` = người gửi tin (`uidFrom`; `"0"` = mình).
    ///
    /// 1-1 chỉ cho `only_me = true`; tin của mình muốn xoá với mọi người thì dùng [`Self::undo`].
    /// Nhóm + `only_me = false`: (trưởng/phó nhóm) xoá tin người khác với mọi người.
    pub async fn delete_message(
        &self,
        target: &MessageRef,
        owner_id: &str,
        thread_id: &str,
        kind: ThreadType,
        only_me: bool,
    ) -> Result<()> {
        let req = delete_req(target, owner_id, thread_id, kind, only_me, &self.ctx())?;
        self.exec(req).await.map(drop)
    }

    /// `forwardMessage`: chuyển tiếp một tin chữ tới nhiều hội thoại cùng loại.
    pub async fn forward_message(
        &self,
        payload: &ForwardPayload,
        thread_ids: &[String],
        kind: ThreadType,
    ) -> Result<ForwardResult> {
        let req = forward_req(payload, thread_ids, kind, &self.ctx())?;
        let data = self.exec(req).await?;
        serde_json::from_value(data).map_err(|e| Error::Decode(format!("forwardMessage: {e}")))
    }

    /// `getCloudMessage`: một trang (≤ 50 tin) lịch sử nhóm, mới nhất trước.
    ///
    /// Trang cũ hơn: truyền `last_msg_id` và `is_old` của trang trước. Dừng khi `has_more == 0`,
    /// hoặc trang rỗng và (`is_filtered == 1` hoặc `last_msg_id` không đổi); lỗi Zalo `-69` = hết.
    /// `is_oa = true` cho thread "Cloud của tôi" (`send2me_id`). `local_msg_ids`: ID đã có (`msgIds`).
    pub async fn get_cloud_message(
        &self,
        group_id: &str,
        last_msg_id: Option<&str>,
        is_old: bool,
        is_oa: bool,
        local_msg_ids: &[String],
    ) -> Result<CloudMessagePage> {
        let (path, params) = cloud_message_req(
            group_id,
            last_msg_id,
            is_old,
            is_oa,
            local_msg_ids,
            &self.ctx(),
        )?;
        let base = format!("{}{path}", self.session.service("group_cloud_message")?);
        // zca-js: makeURL(makeURL(base), {params, nretry: 0}) → zpw_ver, zpw_type, params, nretry.
        let base = self.make_url(&base, &[])?;
        let enc = self.encrypt_params(&params)?;
        let url = self.make_url(base.as_str(), &[("params", enc), ("nretry", "0".into())])?;
        let data = parse_json_string(self.get(url, true).await?);
        serde_json::from_value(data).map_err(|e| Error::Decode(format!("getCloudMessage: {e}")))
    }

    /// `sendSeenEvent`: báo đã xem (1–50 tin của cùng một hội thoại, do người khác gửi).
    pub async fn send_seen_event(&self, messages: &[RawMessage], kind: ThreadType) -> Result<()> {
        let req = seen_req(messages, kind, &self.ctx())?;
        self.exec(req).await.map(drop)
    }

    /// `sendDeliveredEvent`: báo đã nhận (1–50 tin; nhóm thì cùng một nhóm).
    pub async fn send_delivered_event(
        &self,
        is_seen: bool,
        messages: &[RawMessage],
        kind: ThreadType,
    ) -> Result<()> {
        let req = delivered_req(is_seen, messages, kind, &self.ctx())?;
        self.exec(req).await.map(drop)
    }

    /// `sendTypingEvent`: báo "đang soạn tin". `dest_type` chỉ dùng cho 1-1 (mặc định User).
    pub async fn send_typing_event(
        &self,
        thread_id: &str,
        kind: ThreadType,
        dest_type: Option<DestType>,
    ) -> Result<()> {
        let req = typing_req(thread_id, kind, dest_type.unwrap_or_default(), &self.ctx())?;
        self.exec(req).await.map(drop)
    }

    // ------------------------------------------------------------ nội bộ

    fn ctx(&self) -> Ctx<'_> {
        Ctx {
            imei: &self.session.imei,
            uid: &self.session.uid,
            now: now_ms(),
        }
    }

    /// POST `service[0] + path` (`?nretry=0` nếu cần), `params` mã hoá, response mã hoá.
    async fn exec(&self, req: Req) -> Result<Value> {
        let base = format!("{}{}", self.session.service(req.service)?, req.path);
        let extra: Vec<(&str, String)> = if req.nretry {
            vec![("nretry", "0".into())]
        } else {
            Vec::new()
        };
        let url = self.make_url(&base, &extra)?;
        self.post(url, &req.params, true).await
    }
}

// ================================================================ dựng tham số (thuần)

/// Phần phiên cần cho tham số; `now` = `Date.now()` lúc gọi (dùng làm `clientId`).
struct Ctx<'a> {
    imei: &'a str,
    uid: &'a str,
    now: i64,
}

/// Một request POST đã dựng (chưa mã hoá).
#[derive(Debug, Clone, PartialEq)]
struct Req {
    service: &'static str,
    path: &'static str,
    nretry: bool,
    params: Value,
}

fn invalid(msg: &str) -> Error {
    Error::InvalidInput(msg.to_owned())
}

fn need_thread(thread_id: &str) -> Result<()> {
    if thread_id.is_empty() {
        return Err(invalid("thiếu threadId"));
    }
    Ok(())
}

/// zca-js đổi `"0"` (chính mình) thành uid trong `UserMessage`/`GroupMessage`.
fn norm<'a>(id: &'a str, uid: &'a str) -> &'a str {
    if id == "0" { uid } else { id }
}

/// Số đơn vị UTF-16 (JS `String.length`).
fn js_len(s: &str) -> i64 {
    s.encode_utf16().count() as i64
}

/// `getClientMessageType`.
pub fn client_msg_type(msg_type: &str) -> i64 {
    match msg_type {
        "webchat" => 1,
        "chat.voice" => 31,
        "chat.photo" => 32,
        "chat.sticker" => 36,
        "chat.doodle" => 37,
        "chat.recommended" | "chat.link" => 38,
        "chat.video.msg" => 44,
        "share.file" => 46,
        "chat.gif" => 49,
        "chat.location.new" => 43,
        _ => 1,
    }
}

#[derive(Serialize)]
struct MentionOut<'a> {
    pos: i64,
    uid: &'a str,
    len: i64,
    #[serde(rename = "type")]
    kind: i64,
}

/// `handleMentions`: chỉ nhóm; lọc mention hỏng; tổng `len` không vượt độ dài tin.
pub(super) fn mention_info(
    msg: &str,
    mentions: &[Mention],
    kind: ThreadType,
) -> Result<Option<String>> {
    if kind != ThreadType::Group {
        return Ok(None);
    }
    let list: Vec<MentionOut> = mentions
        .iter()
        .filter(|m| m.pos >= 0 && !m.uid.is_empty() && m.len > 0)
        .map(|m| MentionOut {
            pos: m.pos,
            uid: &m.uid,
            len: m.len,
            kind: i64::from(m.uid == "-1"),
        })
        .collect();
    if list.iter().map(|m| m.len).sum::<i64>() > js_len(msg) {
        return Err(invalid(
            "mention không hợp lệ: tổng độ dài vượt độ dài tin nhắn",
        ));
    }
    if list.is_empty() {
        return Ok(None);
    }
    serde_json::to_string(&list)
        .map(Some)
        .map_err(|e| Error::Decode(e.to_string()))
}

#[derive(Serialize)]
struct StyleOut {
    start: usize,
    len: usize,
    st: String,
}

#[derive(Serialize)]
struct TextProps {
    styles: Vec<StyleOut>,
    ver: i64,
}

fn text_properties(styles: &[TextStyle]) -> String {
    let props = TextProps {
        styles: styles
            .iter()
            .map(|s| StyleOut {
                start: s.start,
                len: s.len,
                st: s.kind.code(),
            })
            .collect(),
        ver: 0,
    };
    serde_json::to_string(&props).unwrap_or_default()
}

/// `qmsgAttach` (`prepareQMSGAttach`). `None` = JS `undefined` (bỏ khoá).
fn quote_attach(q: &RawMessage) -> Option<String> {
    if q.content.is_string() {
        return q.property_ext.as_ref().map(Value::to_string);
    }
    if q.msg_type == "chat.todo" {
        return Some(
            r#"{"properties":{"color":0,"size":0,"type":0,"subType":0,"ext":"{\"shouldParseLinkOrContact\":0}"}}"#
                .to_owned(),
        );
    }
    let mut obj = q.content.as_object().cloned().unwrap_or_default();
    for (key, src) in [
        ("thumbUrl", "thumb"),
        ("oriUrl", "href"),
        ("normalUrl", "href"),
    ] {
        if let Some(v) = q.content.get(src) {
            obj.insert(key.to_owned(), v.clone());
        }
    }
    Some(Value::Object(obj).to_string())
}

/// `qmsg`: chữ của tin gốc; todo lấy `params.item.content`; còn lại `""`.
fn quote_text(q: &RawMessage) -> Option<Value> {
    if let Some(s) = q.content.as_str() {
        return Some(Value::String(s.to_owned()));
    }
    if q.msg_type == "chat.todo"
        && let Some(params) = q.content.get("params").and_then(Value::as_str)
    {
        let parsed: Value = serde_json::from_str(params).unwrap_or_default();
        return parsed.get("item").and_then(|i| i.get("content")).cloned();
    }
    Some(Value::String(String::new()))
}

/// `sendMessage` không đính kèm (`handleMessage`).
fn send_text_req(
    c: &MessageContent,
    quote: Option<&RawMessage>,
    thread_id: &str,
    kind: ThreadType,
    ctx: &Ctx,
) -> Result<Req> {
    if c.msg.is_empty() {
        return Err(invalid("thiếu nội dung tin nhắn"));
    }
    need_thread(thread_id)?;
    let group = kind == ThreadType::Group;
    let mention = mention_info(&c.msg, &c.mentions, kind)?;
    if let Some(q) = quote {
        if !q.content.is_string() && q.msg_type == "webchat" {
            return Err(invalid("không trả lời được tin `webchat` dạng này"));
        }
        if q.msg_type == "group.poll" {
            return Err(invalid("không trả lời được tin `group.poll`"));
        }
    }

    let mut p = Map::new();
    p.insert(if group { "grid" } else { "toid" }.into(), thread_id.into());
    p.insert("message".into(), c.msg.clone().into());
    p.insert("clientId".into(), ctx.now.into());
    if let Some(m) = &mention {
        p.insert("mentionInfo".into(), m.clone().into());
    }
    if group {
        p.insert("visibility".into(), 0.into());
    } else {
        p.insert("imei".into(), ctx.imei.into());
    }
    p.insert("ttl".into(), c.ttl.into());
    if let Some(q) = quote {
        p.insert("qmsgOwner".into(), norm(&q.uid_from, ctx.uid).into());
        p.insert("qmsgId".into(), q.msg_id.clone().into());
        p.insert("qmsgCliId".into(), q.cli_msg_id.clone().into());
        p.insert("qmsgType".into(), client_msg_type(&q.msg_type).into());
        p.insert("qmsgTs".into(), q.ts.clone().into());
        if let Some(text) = quote_text(q) {
            p.insert("qmsg".into(), text);
        }
        if group && let Some(attach) = quote_attach(q) {
            p.insert("qmsgAttach".into(), attach.into());
        }
        if let Some(ttl) = q.ttl {
            p.insert("qmsgTTL".into(), ttl.into());
        }
    }
    if !c.styles.is_empty() {
        p.insert("textProperties".into(), text_properties(&c.styles).into());
    }
    match c.urgency {
        Urgency::Default => {}
        Urgency::Important => {
            p.insert("metaData".into(), json!({ "urgency": 1 }));
        }
        Urgency::Urgent => {
            p.insert("metaData".into(), json!({ "urgency": 2 }));
        }
    }

    let (service, path) = match (group, quote.is_some(), mention.is_some()) {
        (false, true, _) => ("chat", "/api/message/quote"),
        (false, false, _) => ("chat", "/api/message/sms"),
        (true, true, _) => ("group", "/api/group/quote"),
        (true, false, true) => ("group", "/api/group/mention"),
        (true, false, false) => ("group", "/api/group/sendmsg"),
    };
    Ok(Req {
        service,
        path,
        nretry: true,
        params: Value::Object(p),
    })
}

fn sticker_req(
    sticker_id: i64,
    cate_id: i64,
    sticker_type: i64,
    thread_id: &str,
    kind: ThreadType,
    ctx: &Ctx,
) -> Result<Req> {
    need_thread(thread_id)?;
    if sticker_id == 0 {
        return Err(invalid("thiếu sticker id"));
    }
    if sticker_type == 0 {
        return Err(invalid("thiếu loại sticker"));
    }
    let group = kind == ThreadType::Group;
    let mut p = json!({
        "stickerId": sticker_id,
        "cateId": cate_id,
        "type": sticker_type,
        "clientId": ctx.now,
        "imei": ctx.imei,
        "zsource": 101,
    });
    p[if group { "grid" } else { "toid" }] = thread_id.into();
    Ok(Req {
        service: if group { "group" } else { "chat" },
        path: if group {
            "/api/group/sticker"
        } else {
            "/api/message/sticker"
        },
        nretry: true,
        params: p,
    })
}

#[derive(Serialize)]
#[allow(non_snake_case)] // tên trường đúng như Zalo
struct ReactMsgRef {
    gMsgID: i64,
    cMsgID: i64,
    msgType: i64,
}

#[derive(Serialize)]
#[allow(non_snake_case)]
struct ReactMessage<'a> {
    rMsg: [ReactMsgRef; 1],
    rIcon: &'a str,
    rType: i64,
    source: i64,
}

fn parse_int(s: &str, what: &str) -> Result<i64> {
    s.parse()
        .map_err(|_| Error::Decode(format!("{what} không phải số: {s:?}")))
}

fn reaction_req(
    icon: &ReactionIcon,
    target: &MessageRef,
    thread_id: &str,
    kind: ThreadType,
    ctx: &Ctx,
) -> Result<Req> {
    need_thread(thread_id)?;
    let message = ReactMessage {
        rMsg: [ReactMsgRef {
            gMsgID: parse_int(&target.msg_id, "msgId")?,
            cMsgID: parse_int(&target.cli_msg_id, "cliMsgId")?,
            msgType: 1,
        }],
        rIcon: &icon.icon,
        rType: icon.r_type,
        source: icon.source,
    };
    let message = serde_json::to_string(&message).map_err(|e| Error::Decode(e.to_string()))?;
    let mut p = json!({ "react_list": [{ "message": message, "clientId": ctx.now }] });
    let group = kind == ThreadType::Group;
    if group {
        p["grid"] = thread_id.into();
        p["imei"] = ctx.imei.into();
    } else {
        p["toid"] = thread_id.into();
    }
    Ok(Req {
        service: "reaction",
        path: if group {
            "/api/group/reaction"
        } else {
            "/api/message/reaction"
        },
        nretry: false,
        params: p,
    })
}

/// `{msgIds}` — có thể là chuỗi JSON.
fn parse_reaction_ids(data: Value) -> Vec<String> {
    let ids = data.get("msgIds").cloned().map(parse_json_string);
    match ids {
        Some(Value::Array(a)) => a
            .into_iter()
            .map(|v| match v {
                Value::String(s) => s,
                v => v.to_string(),
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn undo_req(target: &MessageRef, thread_id: &str, kind: ThreadType, ctx: &Ctx) -> Result<Req> {
    need_thread(thread_id)?;
    let mut p = json!({
        "msgId": target.msg_id,
        "clientId": ctx.now,
        "cliMsgIdUndo": target.cli_msg_id,
    });
    let group = kind == ThreadType::Group;
    if group {
        p["grid"] = thread_id.into();
        p["visibility"] = 0.into();
        p["imei"] = ctx.imei.into();
    } else {
        p["toid"] = thread_id.into();
    }
    Ok(Req {
        service: if group { "group" } else { "chat" },
        path: if group {
            "/api/group/undomsg"
        } else {
            "/api/message/undo"
        },
        nretry: false,
        params: p,
    })
}

fn delete_req(
    target: &MessageRef,
    owner_id: &str,
    thread_id: &str,
    kind: ThreadType,
    only_me: bool,
    ctx: &Ctx,
) -> Result<Req> {
    need_thread(thread_id)?;
    let group = kind == ThreadType::Group;
    let owner = norm(owner_id, ctx.uid);
    if owner == ctx.uid && !only_me {
        return Err(invalid(
            "muốn xoá tin của mình với mọi người thì dùng undo (thu hồi)",
        ));
    }
    if !group && !only_me {
        return Err(invalid(
            "không xoá được tin với mọi người trong hội thoại 1-1",
        ));
    }
    let mut p = json!({
        "cliMsgId": ctx.now,
        "msgs": [{
            "cliMsgId": target.cli_msg_id,
            "globalMsgId": target.msg_id,
            "ownerId": owner,
            "destId": thread_id,
        }],
        "onlyMe": i64::from(only_me),
    });
    if group {
        p["grid"] = thread_id.into();
    } else {
        p["toid"] = thread_id.into();
        p["imei"] = ctx.imei.into();
    }
    Ok(Req {
        service: if group { "group" } else { "chat" },
        path: if group {
            "/api/group/deletemsg"
        } else {
            "/api/message/delete"
        },
        nretry: false,
        params: p,
    })
}

#[derive(Serialize)]
struct FwMsgInfo<'a> {
    message: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    reference: Option<String>,
}

#[derive(Serialize)]
struct FwRefWrap {
    #[serde(rename = "type")]
    kind: i64,
    data: String,
}

#[derive(Serialize)]
struct FwPoint<'a> {
    st: i64,
    ts: i64,
    id: &'a str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FwDecor<'a> {
    pmsg: FwPoint<'a>,
    rmsg: FwPoint<'a>,
    fw_lvl: i64,
}

#[derive(Serialize)]
struct FwDecorLog<'a> {
    fw: FwDecor<'a>,
}

fn to_json<T: Serialize>(v: &T) -> Result<String> {
    serde_json::to_string(v).map_err(|e| Error::Decode(e.to_string()))
}

fn forward_req(
    payload: &ForwardPayload,
    thread_ids: &[String],
    kind: ThreadType,
    ctx: &Ctx,
) -> Result<Req> {
    if payload.message.is_empty() {
        return Err(invalid("thiếu nội dung tin nhắn"));
    }
    if thread_ids.is_empty() {
        return Err(invalid("thiếu danh sách hội thoại"));
    }
    let client_id = ctx.now.to_string();
    let reference = match &payload.reference {
        Some(r) => Some(to_json(&FwRefWrap {
            kind: 3,
            data: to_json(r)?,
        })?),
        None => None,
    };
    let msg_info = to_json(&FwMsgInfo {
        message: &payload.message,
        reference,
    })?;
    let decor_log = match &payload.reference {
        Some(r) => to_json(&FwDecorLog {
            fw: FwDecor {
                pmsg: FwPoint {
                    st: 1,
                    ts: r.ts,
                    id: &r.id,
                },
                rmsg: FwPoint {
                    st: 1,
                    ts: r.ts,
                    id: &r.id,
                },
                fw_lvl: r.fw_lvl,
            },
        })?,
        None => "null".to_owned(),
    };
    let group = kind == ThreadType::Group;
    let mut p = json!({
        "ttl": payload.ttl,
        "msgType": "1",
        "totalIds": thread_ids.len(),
        "msgInfo": msg_info,
        "decorLog": decor_log,
    });
    if group {
        p["grids"] = thread_ids
            .iter()
            .map(|id| json!({ "clientId": client_id, "grid": id, "ttl": payload.ttl }))
            .collect();
    } else {
        p["toIds"] = thread_ids
            .iter()
            .map(|id| json!({ "clientId": client_id, "toUid": id, "ttl": payload.ttl }))
            .collect();
        p["imei"] = ctx.imei.into();
    }
    Ok(Req {
        service: "file",
        path: if group {
            "/api/group/mforward"
        } else {
            "/api/message/mforward"
        },
        nretry: false,
        params: p,
    })
}

/// `getCloudMessage` → (path, params).
fn cloud_message_req(
    group_id: &str,
    last_msg_id: Option<&str>,
    is_old: bool,
    is_oa: bool,
    local_msg_ids: &[String],
    ctx: &Ctx,
) -> Result<(&'static str, Value)> {
    let group_id = group_id.strip_prefix('g').unwrap_or(group_id);
    if group_id.is_empty() {
        return Err(invalid("thiếu groupId"));
    }
    let last = last_msg_id.filter(|s| !s.is_empty());
    let mut p = json!({
        "groupId": group_id,
        "globalMsgId": last.unwrap_or("0"),
        "count": 50,
        "msgIds": local_msg_ids,
        "imei": ctx.imei,
        // CloudMessageSource: OVERFLOW = 1 (trang mới nhất), LOADMORE = 3.
        "src": if last.is_some() { 3 } else { 1 },
    });
    if is_oa {
        p["isOA"] = 1.into();
    }
    let path = if is_old {
        "/api/cm/getoldv2"
    } else {
        "/api/cm/getrecentv2"
    };
    Ok((path, p))
}

/// Thông tin tin nhắn cho seen/delivered (`MI`, mục 6.4).
#[derive(Serialize)]
struct MsgInfo<'a> {
    cmi: &'a str,
    gmi: &'a str,
    si: &'a str,
    di: &'a str,
    mt: &'a str,
    st: i64,
    at: i64,
    cmd: i64,
    ts: i64,
}

fn msg_info<'a>(m: &'a RawMessage, uid: &'a str) -> MsgInfo<'a> {
    // zca-js: `x || 0 === x ? 0 : -1` → có giá trị = 0, thiếu = -1.
    let flag = |v: Option<i64>| if v.is_some() { 0 } else { -1 };
    MsgInfo {
        cmi: &m.cli_msg_id,
        gmi: &m.msg_id,
        si: norm(&m.uid_from, uid),
        di: if m.id_to == "0" || m.id_to == uid {
            "0"
        } else {
            &m.id_to
        },
        mt: &m.msg_type,
        st: flag(m.st),
        at: flag(m.at),
        cmd: flag(m.cmd),
        ts: if m.ts.trim().parse::<f64>().is_ok() {
            0
        } else {
            -1
        },
    }
}

fn check_batch(messages: &[RawMessage]) -> Result<()> {
    if messages.is_empty() || messages.len() > MAX_MESSAGES_PER_SEND {
        return Err(invalid("cần từ 1 đến 50 tin nhắn"));
    }
    Ok(())
}

#[derive(Serialize)]
struct SeenInfos<'a> {
    data: Vec<MsgInfo<'a>>,
    #[serde(rename = "senderId", skip_serializing_if = "Option::is_none")]
    sender_id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    grid: Option<&'a str>,
}

fn seen_req(messages: &[RawMessage], kind: ThreadType, ctx: &Ctx) -> Result<Req> {
    check_batch(messages)?;
    let group = kind == ThreadType::Group;
    let thread_of = |m: &'_ RawMessage| -> String {
        if group {
            m.id_to.clone()
        } else {
            norm(&m.uid_from, ctx.uid).to_owned()
        }
    };
    let thread_id = thread_of(&messages[0]);
    if messages.iter().any(|m| thread_of(m) != thread_id) {
        return Err(invalid("mọi tin phải cùng một hội thoại"));
    }
    let infos = SeenInfos {
        data: messages.iter().map(|m| msg_info(m, ctx.uid)).collect(),
        sender_id: (!group).then_some(thread_id.as_str()),
        grid: group.then_some(thread_id.as_str()),
    };
    let mut p = json!({ "msgInfos": to_json(&infos)? });
    if group {
        p["imei"] = ctx.imei.into();
    }
    Ok(Req {
        service: if group { "group" } else { "chat" },
        path: if group {
            "/api/group/seenv2"
        } else {
            "/api/message/seenv2"
        },
        nretry: true,
        params: p,
    })
}

#[derive(Serialize)]
struct DeliveredInfos<'a> {
    seen: i64,
    data: Vec<MsgInfo<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    grid: Option<&'a str>,
}

fn delivered_req(
    is_seen: bool,
    messages: &[RawMessage],
    kind: ThreadType,
    ctx: &Ctx,
) -> Result<Req> {
    check_batch(messages)?;
    let group = kind == ThreadType::Group;
    let id_to = messages[0].id_to.as_str();
    if group && messages.iter().any(|m| m.id_to != id_to) {
        return Err(invalid("tin nhóm phải cùng một idTo"));
    }
    let infos = DeliveredInfos {
        seen: i64::from(is_seen),
        data: messages.iter().map(|m| msg_info(m, ctx.uid)).collect(),
        grid: group.then_some(id_to),
    };
    let mut p = json!({ "msgInfos": to_json(&infos)? });
    if group {
        p["imei"] = ctx.imei.into();
    }
    Ok(Req {
        service: if group { "group" } else { "chat" },
        path: if group {
            "/api/group/deliveredv2"
        } else {
            "/api/message/deliveredv2"
        },
        nretry: false,
        params: p,
    })
}

fn typing_req(thread_id: &str, kind: ThreadType, dest: DestType, ctx: &Ctx) -> Result<Req> {
    need_thread(thread_id)?;
    let group = kind == ThreadType::Group;
    let mut p = json!({ "imei": ctx.imei });
    if group {
        p["grid"] = thread_id.into();
    } else {
        p["toid"] = thread_id.into();
        p["destType"] = (dest as i64).into();
    }
    Ok(Req {
        service: if group { "group" } else { "chat" },
        path: if group {
            "/api/group/typing"
        } else {
            "/api/message/typing"
        },
        nretry: false,
        params: p,
    })
}

/// `{msgId}` của sendMessage/sendSticker.
pub(super) fn parse_msg_id(data: &Value) -> Result<String> {
    match data.get("msgId") {
        Some(Value::String(s)) if !s.is_empty() => Ok(s.clone()),
        Some(Value::Number(n)) => Ok(n.to_string()),
        _ => Err(invalid("response thiếu msgId")),
    }
}

// ================================================================ test

#[cfg(test)]
mod tests {
    use super::*;

    const IMEI: &str = "imei-gia";
    const ME: &str = "1000";
    const NOW: i64 = 1_700_000_000_000;

    fn ctx() -> Ctx<'static> {
        Ctx {
            imei: IMEI,
            uid: ME,
            now: NOW,
        }
    }

    fn raw(v: Value) -> RawMessage {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn style_codes_roundtrip() {
        for k in [
            TextStyleKind::Bold,
            TextStyleKind::Italic,
            TextStyleKind::Underline,
            TextStyleKind::StrikeThrough,
            TextStyleKind::Red,
            TextStyleKind::Orange,
            TextStyleKind::Yellow,
            TextStyleKind::Green,
            TextStyleKind::Small,
            TextStyleKind::Big,
            TextStyleKind::UnorderedList,
            TextStyleKind::OrderedList,
            TextStyleKind::Indent(1),
            TextStyleKind::Indent(3),
        ] {
            assert_eq!(TextStyleKind::from_code(&k.code()), Some(k));
        }
        assert_eq!(
            TextStyleKind::from_code("ind_2"),
            Some(TextStyleKind::Indent(2))
        );
        assert_eq!(TextStyleKind::from_code("c_000000"), None);
        assert_eq!(TextStyleKind::from_code("ind_0"), None);
        assert_eq!(TextStyleKind::from_code("ind_x0"), None);
    }

    #[test]
    fn text_user() {
        let r = send_text_req(&"chào".into(), None, "2000", ThreadType::User, &ctx()).unwrap();
        assert_eq!(
            (r.service, r.path, r.nretry),
            ("chat", "/api/message/sms", true)
        );
        assert_eq!(
            r.params,
            json!({"message": "chào", "clientId": NOW, "imei": IMEI, "ttl": 0, "toid": "2000"})
        );
    }

    #[test]
    fn text_group_mentions_styles_urgency() {
        let c = MessageContent::new("@All @Bé ơi")
            .mention("-1", 0, 4)
            .mention("3000", 5, 3)
            .mention("", 0, 1) // bị lọc
            .style(0, 4, TextStyleKind::Bold)
            .style(5, 3, TextStyleKind::Indent(2))
            .urgency(Urgency::Urgent);
        let r = send_text_req(&c, None, "9000", ThreadType::Group, &ctx()).unwrap();
        assert_eq!((r.service, r.path), ("group", "/api/group/mention"));
        assert_eq!(
            r.params,
            json!({
                "message": "@All @Bé ơi", "clientId": NOW,
                "mentionInfo": r#"[{"pos":0,"uid":"-1","len":4,"type":1},{"pos":5,"uid":"3000","len":3,"type":0}]"#,
                "ttl": 0, "visibility": 0, "grid": "9000",
                "textProperties": r#"{"styles":[{"start":0,"len":4,"st":"b"},{"start":5,"len":3,"st":"ind_20"}],"ver":0}"#,
                "metaData": {"urgency": 2},
            })
        );
        // Nhóm không mention → sendmsg; 1-1 bỏ mention.
        let r = send_text_req(&"x".into(), None, "9000", ThreadType::Group, &ctx()).unwrap();
        assert_eq!(r.path, "/api/group/sendmsg");
        let c = MessageContent::new("ab").mention("3000", 0, 2);
        let r = send_text_req(&c, None, "2000", ThreadType::User, &ctx()).unwrap();
        assert!(r.params.get("mentionInfo").is_none());
        // Tổng độ dài mention > độ dài tin.
        let c = MessageContent::new("ab").mention("3000", 0, 3);
        assert!(send_text_req(&c, None, "9000", ThreadType::Group, &ctx()).is_err());
        assert!(send_text_req(&"".into(), None, "9000", ThreadType::Group, &ctx()).is_err());
    }

    fn quoted_text() -> RawMessage {
        raw(json!({
            "msgId": "5001", "cliMsgId": "1699999999000", "msgType": "webchat",
            "uidFrom": "0", "idTo": "2000", "ts": "1699999999123", "content": "gốc",
            "ttl": 0, "propertyExt": {"color": 0}
        }))
    }

    #[test]
    fn quote_user_and_group() {
        let q = quoted_text();
        let r = send_text_req(
            &"trả lời".into(),
            Some(&q),
            "2000",
            ThreadType::User,
            &ctx(),
        )
        .unwrap();
        assert_eq!(
            (r.service, r.path, r.nretry),
            ("chat", "/api/message/quote", true)
        );
        assert_eq!(
            r.params,
            json!({
                "toid": "2000", "message": "trả lời", "clientId": NOW,
                "qmsgOwner": ME, "qmsgId": "5001", "qmsgCliId": "1699999999000", "qmsgType": 1,
                "qmsgTs": "1699999999123", "qmsg": "gốc", "imei": IMEI, "qmsgTTL": 0, "ttl": 0,
            })
        );
        let r = send_text_req(
            &"trả lời".into(),
            Some(&q),
            "9000",
            ThreadType::Group,
            &ctx(),
        )
        .unwrap();
        assert_eq!(r.path, "/api/group/quote");
        assert_eq!(r.params["visibility"], 0);
        assert_eq!(r.params["qmsgAttach"], r#"{"color":0}"#);
        assert!(r.params.get("imei").is_none());

        // Ảnh: qmsg rỗng, attach = content + thumbUrl/oriUrl/normalUrl.
        let photo = raw(json!({
            "msgId": "1", "cliMsgId": "2", "msgType": "chat.photo", "uidFrom": "3000", "ts": "4",
            "content": {"href": "https://h", "thumb": "https://t"}
        }));
        let r = send_text_req(
            &"ok".into(),
            Some(&photo),
            "9000",
            ThreadType::Group,
            &ctx(),
        )
        .unwrap();
        assert_eq!(r.params["qmsg"], "");
        assert_eq!(r.params["qmsgType"], 32);
        assert_eq!(r.params["qmsgOwner"], "3000");
        assert!(r.params.get("qmsgTTL").is_none());
        let attach: Value = serde_json::from_str(r.params["qmsgAttach"].as_str().unwrap()).unwrap();
        assert_eq!(
            attach,
            json!({"href": "https://h", "thumb": "https://t", "thumbUrl": "https://t",
                   "oriUrl": "https://h", "normalUrl": "https://h"})
        );

        // Todo: qmsg lấy từ params.item.content.
        let todo = raw(json!({
            "msgId": "1", "cliMsgId": "2", "msgType": "chat.todo", "uidFrom": "3000", "ts": "4",
            "content": {"params": "{\"item\":{\"content\":\"việc\"}}"}
        }));
        let r =
            send_text_req(&"ok".into(), Some(&todo), "9000", ThreadType::Group, &ctx()).unwrap();
        assert_eq!(r.params["qmsg"], "việc");
        assert!(
            r.params["qmsgAttach"]
                .as_str()
                .unwrap()
                .starts_with(r#"{"properties":{"color":0,"size":0,"type":0,"subType":0,"ext":"#)
        );

        let poll = raw(json!({"msgType": "group.poll", "content": {}}));
        assert!(
            send_text_req(&"x".into(), Some(&poll), "9000", ThreadType::Group, &ctx()).is_err()
        );
        let bad = raw(json!({"msgType": "webchat", "content": {"a": 1}}));
        assert!(send_text_req(&"x".into(), Some(&bad), "2000", ThreadType::User, &ctx()).is_err());
    }

    #[test]
    fn sticker() {
        let r = sticker_req(23339, 10425, 7, "2000", ThreadType::User, &ctx()).unwrap();
        assert_eq!(
            (r.service, r.path, r.nretry),
            ("chat", "/api/message/sticker", true)
        );
        assert_eq!(
            r.params,
            json!({"stickerId": 23339, "cateId": 10425, "type": 7, "clientId": NOW,
                   "imei": IMEI, "zsource": 101, "toid": "2000"})
        );
        let r = sticker_req(23339, 0, 7, "9000", ThreadType::Group, &ctx()).unwrap();
        assert_eq!((r.service, r.path), ("group", "/api/group/sticker"));
        assert_eq!(r.params["grid"], "9000");
        assert!(sticker_req(0, 1, 7, "9000", ThreadType::Group, &ctx()).is_err());
    }

    fn target() -> MessageRef {
        MessageRef {
            msg_id: "7300000001".into(),
            cli_msg_id: "1699999999000".into(),
        }
    }

    #[test]
    fn reaction() {
        assert_eq!(ReactionIcon::new("/-heart").r_type, 5);
        assert_eq!(ReactionIcon::new("/-beer").r_type, 99);
        assert_eq!(ReactionIcon::none().r_type, -1);
        let r = reaction_req(
            &"/-heart".into(),
            &target(),
            "2000",
            ThreadType::User,
            &ctx(),
        )
        .unwrap();
        assert_eq!(
            (r.service, r.path, r.nretry),
            ("reaction", "/api/message/reaction", false)
        );
        assert_eq!(
            r.params,
            json!({
                "react_list": [{
                    "message": r#"{"rMsg":[{"gMsgID":7300000001,"cMsgID":1699999999000,"msgType":1}],"rIcon":"/-heart","rType":5,"source":6}"#,
                    "clientId": NOW,
                }],
                "toid": "2000",
            })
        );
        let r = reaction_req(
            &ReactionIcon::none(),
            &target(),
            "9000",
            ThreadType::Group,
            &ctx(),
        )
        .unwrap();
        assert_eq!(r.path, "/api/group/reaction");
        assert_eq!(r.params["grid"], "9000");
        assert_eq!(r.params["imei"], IMEI);
        assert!(
            r.params["react_list"][0]["message"]
                .as_str()
                .unwrap()
                .ends_with(r#""rIcon":"","rType":-1,"source":6}"#)
        );

        assert_eq!(parse_reaction_ids(json!({"msgIds": "[1,2]"})), ["1", "2"]);
        assert_eq!(parse_reaction_ids(json!({"msgIds": [3]})), ["3"]);
        assert!(parse_reaction_ids(json!({})).is_empty());
    }

    #[test]
    fn undo() {
        let r = undo_req(&target(), "2000", ThreadType::User, &ctx()).unwrap();
        assert_eq!((r.service, r.path), ("chat", "/api/message/undo"));
        assert_eq!(
            r.params,
            json!({"msgId": "7300000001", "clientId": NOW, "cliMsgIdUndo": "1699999999000",
                   "toid": "2000"})
        );
        let r = undo_req(&target(), "9000", ThreadType::Group, &ctx()).unwrap();
        assert_eq!((r.service, r.path), ("group", "/api/group/undomsg"));
        assert_eq!(
            r.params,
            json!({"msgId": "7300000001", "clientId": NOW, "cliMsgIdUndo": "1699999999000",
                   "grid": "9000", "visibility": 0, "imei": IMEI})
        );
    }

    #[test]
    fn delete() {
        let r = delete_req(&target(), "0", "2000", ThreadType::User, true, &ctx()).unwrap();
        assert_eq!((r.service, r.path), ("chat", "/api/message/delete"));
        assert_eq!(
            r.params,
            json!({
                "toid": "2000", "cliMsgId": NOW,
                "msgs": [{"cliMsgId": "1699999999000", "globalMsgId": "7300000001",
                          "ownerId": ME, "destId": "2000"}],
                "onlyMe": 1, "imei": IMEI,
            })
        );
        let r = delete_req(&target(), "3000", "9000", ThreadType::Group, false, &ctx()).unwrap();
        assert_eq!((r.service, r.path), ("group", "/api/group/deletemsg"));
        assert_eq!(r.params["onlyMe"], 0);
        assert_eq!(r.params["grid"], "9000");
        assert!(r.params.get("imei").is_none());
        // Tin của mình với mọi người → undo; 1-1 với mọi người → không được.
        assert!(delete_req(&target(), ME, "9000", ThreadType::Group, false, &ctx()).is_err());
        assert!(delete_req(&target(), "3000", "2000", ThreadType::User, false, &ctx()).is_err());
    }

    #[test]
    fn forward() {
        let payload = ForwardPayload {
            message: "chuyển".into(),
            ttl: 0,
            reference: None,
        };
        let ids = ["2000".to_owned(), "2001".to_owned()];
        let r = forward_req(&payload, &ids, ThreadType::User, &ctx()).unwrap();
        assert_eq!((r.service, r.path), ("file", "/api/message/mforward"));
        assert_eq!(
            r.params,
            json!({
                "toIds": [{"clientId": NOW.to_string(), "toUid": "2000", "ttl": 0},
                          {"clientId": NOW.to_string(), "toUid": "2001", "ttl": 0}],
                "imei": IMEI, "ttl": 0, "msgType": "1", "totalIds": 2,
                "msgInfo": r#"{"message":"chuyển"}"#, "decorLog": "null",
            })
        );
        let payload = ForwardPayload {
            message: "chuyển".into(),
            ttl: 5,
            reference: Some(ForwardReference {
                id: "77".into(),
                ts: 123,
                log_src_type: 1,
                fw_lvl: 2,
            }),
        };
        let r = forward_req(&payload, &ids[..1], ThreadType::Group, &ctx()).unwrap();
        assert_eq!(r.path, "/api/group/mforward");
        assert_eq!(
            r.params,
            json!({
                "grids": [{"clientId": NOW.to_string(), "grid": "2000", "ttl": 5}],
                "ttl": 5, "msgType": "1", "totalIds": 1,
                "msgInfo": r#"{"message":"chuyển","reference":"{\"type\":3,\"data\":\"{\\\"id\\\":\\\"77\\\",\\\"ts\\\":123,\\\"logSrcType\\\":1,\\\"fwLvl\\\":2}\"}"}"#,
                "decorLog": r#"{"fw":{"pmsg":{"st":1,"ts":123,"id":"77"},"rmsg":{"st":1,"ts":123,"id":"77"},"fwLvl":2}}"#,
            })
        );
        assert!(forward_req(&payload, &[], ThreadType::User, &ctx()).is_err());
    }

    #[test]
    fn cloud_message() {
        let (path, p) = cloud_message_req("g9000", None, false, false, &[], &ctx()).unwrap();
        assert_eq!(path, "/api/cm/getrecentv2");
        assert_eq!(
            p,
            json!({"groupId": "9000", "globalMsgId": "0", "count": 50, "msgIds": [],
                   "imei": IMEI, "src": 1})
        );
        let local = ["11".to_owned()];
        let (path, p) =
            cloud_message_req("9000", Some("8800"), true, true, &local, &ctx()).unwrap();
        assert_eq!(path, "/api/cm/getoldv2");
        assert_eq!(
            p,
            json!({"groupId": "9000", "globalMsgId": "8800", "count": 50, "msgIds": ["11"],
                   "imei": IMEI, "isOA": 1, "src": 3})
        );

        let page: CloudMessagePage = serde_json::from_value(json!({
            "error": 0, "lastMsgId": 8700, "minMsgId": "8700", "maxMsgId": "8800",
            "msgJumpId": null, "hasMore": 1, "isOld": 0, "isFiltered": 0, "rootMsgId": null,
            "groupMsgs": [{"msgId": "8800", "cliMsgId": "1", "msgType": "webchat",
                           "uidFrom": "0", "idTo": "9000", "ts": "5", "content": "hi"}]
        }))
        .unwrap();
        assert_eq!(page.last_msg_id, "8700");
        assert_eq!(page.has_more, 1);
        assert_eq!(page.group_msgs[0].text(), Some("hi"));
        assert!(page.msg_jump_id.is_none());
    }

    fn incoming(from: &str, to: &str) -> RawMessage {
        raw(json!({
            "msgId": "8800", "cliMsgId": "1700", "msgType": "webchat", "uidFrom": from,
            "idTo": to, "ts": "1700000000001", "st": 3, "at": 5, "cmd": 501, "content": "hi"
        }))
    }

    #[test]
    fn seen_delivered() {
        let msgs = [incoming("2000", "0"), incoming("2000", ME)];
        let r = seen_req(&msgs, ThreadType::User, &ctx()).unwrap();
        assert_eq!(
            (r.service, r.path, r.nretry),
            ("chat", "/api/message/seenv2", true)
        );
        let mi = r#"{"cmi":"1700","gmi":"8800","si":"2000","di":"0","mt":"webchat","st":0,"at":0,"cmd":0,"ts":0}"#;
        assert_eq!(
            r.params,
            json!({ "msgInfos": format!(r#"{{"data":[{mi},{mi}],"senderId":"2000"}}"#) })
        );

        let mut g = incoming("3000", "9000");
        g.st = None;
        g.ts = String::new();
        let r = seen_req(std::slice::from_ref(&g), ThreadType::Group, &ctx()).unwrap();
        assert_eq!((r.service, r.path), ("group", "/api/group/seenv2"));
        assert_eq!(
            r.params,
            json!({
                "msgInfos": r#"{"data":[{"cmi":"1700","gmi":"8800","si":"3000","di":"9000","mt":"webchat","st":-1,"at":0,"cmd":0,"ts":-1}],"grid":"9000"}"#,
                "imei": IMEI,
            })
        );
        assert!(seen_req(&[], ThreadType::User, &ctx()).is_err());
        let mixed = [incoming("2000", "0"), incoming("2001", "0")];
        assert!(seen_req(&mixed, ThreadType::User, &ctx()).is_err());

        let r = delivered_req(true, &msgs[..1], ThreadType::User, &ctx()).unwrap();
        assert_eq!(
            (r.service, r.path, r.nretry),
            ("chat", "/api/message/deliveredv2", false)
        );
        assert_eq!(
            r.params,
            json!({ "msgInfos": format!(r#"{{"seen":1,"data":[{mi}]}}"#) })
        );
        let r = delivered_req(false, std::slice::from_ref(&g), ThreadType::Group, &ctx()).unwrap();
        assert_eq!(r.path, "/api/group/deliveredv2");
        assert!(
            r.params["msgInfos"]
                .as_str()
                .unwrap()
                .starts_with(r#"{"seen":0,"#)
        );
        assert!(
            r.params["msgInfos"]
                .as_str()
                .unwrap()
                .ends_with(r#""grid":"9000"}"#)
        );
        assert_eq!(r.params["imei"], IMEI);
    }

    #[test]
    fn typing() {
        let r = typing_req("2000", ThreadType::User, DestType::User, &ctx()).unwrap();
        assert_eq!((r.service, r.path), ("chat", "/api/message/typing"));
        assert_eq!(
            r.params,
            json!({"toid": "2000", "destType": 3, "imei": IMEI})
        );
        let r = typing_req("9000", ThreadType::Group, DestType::User, &ctx()).unwrap();
        assert_eq!((r.service, r.path), ("group", "/api/group/typing"));
        assert_eq!(r.params, json!({"grid": "9000", "imei": IMEI}));
        assert!(typing_req("", ThreadType::User, DestType::Page, &ctx()).is_err());
    }

    #[test]
    fn responses() {
        assert_eq!(
            parse_msg_id(&json!({"msgId": 7300000001u64})).unwrap(),
            "7300000001"
        );
        assert_eq!(parse_msg_id(&json!({"msgId": "42"})).unwrap(), "42");
        assert!(parse_msg_id(&json!({})).is_err());
        let fw: ForwardResult = serde_json::from_value(json!({
            "success": [{"clientId": "1700", "msgId": 99}],
            "fail": [{"clientId": 1701, "error_code": 112}]
        }))
        .unwrap();
        assert_eq!(fw.success[0].msg_id, "99");
        assert_eq!(fw.fail[0].error_code, "112");
        assert_eq!(client_msg_type("share.file"), 46);
        assert_eq!(client_msg_type("lạ"), 1);
    }
}
