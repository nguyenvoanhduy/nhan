//! Kiểu dữ liệu Phase 6.7 — tiện ích hội thoại: đánh dấu chưa đọc, lưu trữ, ẩn trò chuyện,
//! tin tự xoá, tắt thông báo (`getMute`), tin nhắn nhanh, xem trước link, lời mời vào nhóm,
//! nhắc hẹn (`docs/protocol-notes.md` mục 6.8).
//!
//! Nguồn: `apis/*.d.ts` + `models/{QuickMessage,Reminder}.d.ts` của zca-js 2.4.0. Trường nào
//! zca-js để `unknown` hoặc chưa có mẫu live thì đọc "dễ tính" và ghi rõ là **đoán**.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

use super::friend::{de_bool, de_null_default, de_num, de_opt_num};
use super::group::GroupInfo;
use super::misc::parse_pinned;
use super::{ThreadType, de_id, de_opt_id, parse_json_string};

/// Giá trị có thể là chuỗi JSON → parse.
fn de_json_value<'de, D: Deserializer<'de>>(d: D) -> Result<Value, D::Error> {
    Ok(parse_json_string(Value::deserialize(d)?))
}

fn kind_of(is_group: bool) -> ThreadType {
    if is_group {
        ThreadType::Group
    } else {
        ThreadType::User
    }
}

// ------------------------------------------------------------ đánh dấu chưa đọc

/// Một hội thoại được đánh dấu chưa đọc (`UnreadMark`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UnreadMark {
    #[serde(deserialize_with = "de_id")]
    pub id: String,
    #[serde(deserialize_with = "de_opt_id")]
    pub cli_msg_id: Option<String>,
    #[serde(deserialize_with = "de_opt_id")]
    pub from_uid: Option<String>,
    /// ms lúc đánh dấu.
    #[serde(deserialize_with = "de_opt_num")]
    pub ts: Option<i64>,
}

/// `data` của `getUnreadMark` (Zalo gửi **chuỗi JSON** lồng trong `data.data`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UnreadMarks {
    #[serde(deserialize_with = "de_null_default")]
    pub convs_group: Vec<UnreadMark>,
    #[serde(deserialize_with = "de_null_default")]
    pub convs_user: Vec<UnreadMark>,
}

impl UnreadMarks {
    /// Response đã giải mã `{data: <chuỗi JSON | object>, status}` → danh sách. Nhận cả khi
    /// Zalo trả thẳng `{convsGroup, convsUser}`.
    pub fn from_response(v: Value) -> Result<Self, serde_json::Error> {
        let inner = match v.get("data") {
            Some(d) => parse_json_string(d.clone()),
            None => v,
        };
        if inner.is_null() {
            return Ok(Self::default());
        }
        serde_json::from_value(inner)
    }

    /// `(loại, id)` của mọi hội thoại được đánh dấu.
    pub fn threads(&self) -> Vec<(ThreadType, String)> {
        let users = self.convs_user.iter().map(|m| (ThreadType::User, &m.id));
        let groups = self.convs_group.iter().map(|m| (ThreadType::Group, &m.id));
        users
            .chain(groups)
            .filter(|(_, id)| !id.is_empty())
            .map(|(k, id)| (k, id.clone()))
            .collect()
    }
}

// ------------------------------------------------------------ lưu trữ

/// Response `getArchivedChatList`. zca-js khai `items: unknown[]` — hình dạng phần tử **đoán**
/// (xem [`ArchivedChatList::threads`]).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ArchivedChatList {
    #[serde(deserialize_with = "de_null_default")]
    pub items: Vec<Value>,
    #[serde(deserialize_with = "de_opt_num")]
    pub version: Option<i64>,
}

impl ArchivedChatList {
    /// Hội thoại lưu trữ. Nhận các dạng (**đoán**): chuỗi `"u<id>"`/`"g<id>"`, object
    /// `{id|threadId|thread_id|convId, type (0 người / 1 nhóm) | is_group | isGroup}`
    /// (như tham số `updateArchivedChatList`), hoặc object có `id` dạng `"g<id>"`.
    pub fn threads(&self) -> Vec<(ThreadType, String)> {
        self.items.iter().filter_map(archived_item).collect()
    }
}

fn archived_item(v: &Value) -> Option<(ThreadType, String)> {
    let id_of = |v: &Value| -> Option<String> {
        ["id", "threadId", "thread_id", "convId", "conv_id"]
            .iter()
            .find_map(|k| match v.get(*k)? {
                Value::String(s) if !s.is_empty() => Some(s.clone()),
                Value::Number(n) => Some(n.to_string()),
                _ => None,
            })
    };
    match v {
        Value::String(s) => parse_pinned(s),
        Value::Object(_) => {
            let id = id_of(v)?;
            let flag = ["type", "is_group", "isGroup"]
                .iter()
                .find_map(|k| match v.get(*k)? {
                    Value::Number(n) => n.as_i64(),
                    Value::Bool(b) => Some(*b as i64),
                    Value::String(s) => s.parse().ok(),
                    _ => None,
                });
            match flag {
                Some(f) => Some((kind_of(f == 1), id)),
                // Không có cờ loại: thử tiền tố u/g.
                None => parse_pinned(&id).or(Some((ThreadType::User, id))),
            }
        }
        _ => None,
    }
}

/// Response `updateArchivedChatList`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UpdateArchivedResponse {
    #[serde(deserialize_with = "de_bool")]
    pub need_resync: bool,
    #[serde(deserialize_with = "de_opt_num")]
    pub version: Option<i64>,
}

// ------------------------------------------------------------ ẩn trò chuyện

/// Một hội thoại ẩn.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HiddenThread {
    /// 1 = nhóm, 0 = người.
    #[serde(deserialize_with = "de_num")]
    pub is_group: i64,
    #[serde(deserialize_with = "de_id")]
    pub thread_id: String,
}

/// Response `getHiddenConversations`. `pin` = MD5 hex (chữ thường) của mã PIN 4 số (zca-js
/// `encryptPin`); rỗng = chưa đặt PIN. **Không in `pin`** — `Debug` đã che.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HiddenConversations {
    #[serde(deserialize_with = "de_id")]
    pub pin: String,
    #[serde(deserialize_with = "de_null_default")]
    pub threads: Vec<HiddenThread>,
}

impl std::fmt::Debug for HiddenConversations {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HiddenConversations")
            .field("pin_set", &self.pin_set())
            .field("threads", &self.threads.len())
            .finish()
    }
}

impl HiddenConversations {
    /// Đã đặt mã PIN chưa.
    pub fn pin_set(&self) -> bool {
        !self.pin.trim().is_empty()
    }

    pub fn thread_list(&self) -> Vec<(ThreadType, String)> {
        self.threads
            .iter()
            .filter(|t| !t.thread_id.is_empty())
            .map(|t| (kind_of(t.is_group == 1), t.thread_id.clone()))
            .collect()
    }
}

/// Mã PIN trò chuyện ẩn hợp lệ: đúng 4 chữ số (`/^\d{4}$/` của zca-js).
pub fn is_valid_pin(pin: &str) -> bool {
    pin.len() == 4 && pin.bytes().all(|b| b.is_ascii_digit())
}

/// `encryptPin`: MD5 hex chữ thường của mã PIN.
pub fn pin_hash(pin: &str) -> String {
    crate::api::md5_hex(pin.as_bytes())
}

/// `validatePin`: so mã PIN với hash từ `getHiddenConversations` (không gọi mạng).
pub fn validate_pin(hash: &str, pin: &str) -> bool {
    if hash.is_empty() || !is_valid_pin(pin) {
        return false;
    }
    let mine = pin_hash(pin);
    let theirs = hash.trim().to_ascii_lowercase();
    // So không dừng sớm (cho có lệ — PIN 4 số vốn dễ dò).
    mine.len() == theirs.len()
        && mine
            .bytes()
            .zip(theirs.bytes())
            .fold(0u8, |acc, (a, b)| acc | (a ^ b))
            == 0
}

// ------------------------------------------------------------ tin tự xoá

/// Thời gian tự xoá tin (`ChatTTL`, ms).
pub mod chat_ttl {
    pub const NO_DELETE: i64 = 0;
    pub const ONE_DAY: i64 = 86_400_000;
    pub const SEVEN_DAYS: i64 = 604_800_000;
    pub const FOURTEEN_DAYS: i64 = 1_209_600_000;

    /// Giá trị Zalo nhận.
    pub fn is_valid(ttl: i64) -> bool {
        matches!(ttl, NO_DELETE | ONE_DAY | SEVEN_DAYS | FOURTEEN_DAYS)
    }
}

/// Một hội thoại bật tin tự xoá.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AutoDeleteConv {
    #[serde(deserialize_with = "de_id")]
    pub dest_id: String,
    #[serde(deserialize_with = "de_bool")]
    pub is_group: bool,
    /// ms (xem [`chat_ttl`]).
    #[serde(deserialize_with = "de_num")]
    pub ttl: i64,
    #[serde(deserialize_with = "de_opt_num")]
    pub created_at: Option<i64>,
}

/// Response `getAutoDeleteChat`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoDeleteChats {
    #[serde(deserialize_with = "de_null_default")]
    pub convers: Vec<AutoDeleteConv>,
}

impl AutoDeleteChats {
    /// `(loại, id, ttl ms)` của hội thoại có `ttl > 0`.
    pub fn threads(&self) -> Vec<(ThreadType, String, i64)> {
        self.convers
            .iter()
            .filter(|c| !c.dest_id.is_empty() && c.ttl > 0)
            .map(|c| (kind_of(c.is_group), c.dest_id.clone(), c.ttl))
            .collect()
    }
}

// ------------------------------------------------------------ tắt thông báo

/// Một hội thoại đang tắt thông báo (`MuteEntriesInfo`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MuteEntry {
    #[serde(deserialize_with = "de_id")]
    pub id: String,
    /// Giây; `-1` = tới khi bật lại.
    #[serde(deserialize_with = "de_num")]
    pub duration: i64,
    /// Giây (như `startTime` của `setMute`).
    #[serde(deserialize_with = "de_opt_num")]
    pub start_time: Option<i64>,
    #[serde(deserialize_with = "de_opt_num")]
    pub system_time: Option<i64>,
    #[serde(deserialize_with = "de_opt_num")]
    pub current_time: Option<i64>,
    #[serde(deserialize_with = "de_opt_num")]
    pub mute_mode: Option<i64>,
}

impl MuteEntry {
    /// Hết hạn tắt (ms); `None` = mãi mãi (hoặc thiếu dữ liệu). **Đoán**: `startTime` và
    /// `duration` tính bằng giây như tham số `setMute`; `startTime` lớn bất thường (> 1e11)
    /// coi là ms.
    pub fn until_ms(&self) -> Option<i64> {
        if self.duration < 0 {
            return None;
        }
        let start = self.start_time.filter(|s| *s > 0)?;
        let start_ms = if start > 100_000_000_000 {
            start
        } else {
            start * 1000
        };
        Some(start_ms + self.duration * 1000)
    }
}

/// Response `getMute`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MuteList {
    #[serde(deserialize_with = "de_null_default")]
    pub chat_entries: Vec<MuteEntry>,
    #[serde(deserialize_with = "de_null_default")]
    pub group_chat_entries: Vec<MuteEntry>,
}

impl MuteList {
    pub fn entries(&self) -> impl Iterator<Item = (ThreadType, &MuteEntry)> {
        let users = self.chat_entries.iter().map(|e| (ThreadType::User, e));
        let groups = self
            .group_chat_entries
            .iter()
            .map(|e| (ThreadType::Group, e));
        users.chain(groups).filter(|(_, e)| !e.id.is_empty())
    }
}

// ------------------------------------------------------------ tin nhắn nhanh

/// Nội dung chữ của tin nhắn nhanh.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuickMessageBody {
    #[serde(deserialize_with = "de_id")]
    pub title: String,
    pub params: Option<Value>,
}

/// Một tin nhắn nhanh (`models/QuickMessage`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct QuickMessageItem {
    #[serde(deserialize_with = "de_num")]
    pub id: i64,
    #[serde(deserialize_with = "de_id")]
    pub keyword: String,
    /// 0 = chữ, 1 = có ảnh.
    #[serde(rename = "type", deserialize_with = "de_num")]
    pub kind: i64,
    #[serde(deserialize_with = "de_opt_num")]
    pub created_time: Option<i64>,
    #[serde(deserialize_with = "de_opt_num")]
    pub last_modified: Option<i64>,
    pub message: QuickMessageBody,
    pub media: Option<Value>,
}

/// Response `getQuickMessageList`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct QuickMessageList {
    #[serde(deserialize_with = "de_opt_num")]
    pub cursor: Option<i64>,
    #[serde(deserialize_with = "de_opt_num")]
    pub version: Option<i64>,
    #[serde(deserialize_with = "de_null_default")]
    pub items: Vec<QuickMessageItem>,
}

/// Response `addQuickMessage` / `updateQuickMessage`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct QuickMessageSaved {
    pub item: QuickMessageItem,
    #[serde(deserialize_with = "de_opt_num")]
    pub version: Option<i64>,
}

// ------------------------------------------------------------ xem trước link

/// `data` của `parseLink`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LinkData {
    #[serde(deserialize_with = "de_id")]
    pub thumb: String,
    #[serde(deserialize_with = "de_id")]
    pub title: String,
    #[serde(deserialize_with = "de_id")]
    pub desc: String,
    /// Tên miền / nguồn hiển thị.
    #[serde(deserialize_with = "de_id")]
    pub src: String,
    #[serde(deserialize_with = "de_id")]
    pub href: String,
    /// `{type, count, mediaTitle, artist, streamUrl, stream_icon}` — gửi lại nguyên dạng
    /// (chuỗi JSON) trong `sendLink`.
    pub media: Value,
    #[serde(deserialize_with = "de_id")]
    pub stream_icon: String,
}

/// Response `parseLink`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ParsedLink {
    pub data: LinkData,
    #[serde(deserialize_with = "de_null_default")]
    pub error_maps: Map<String, Value>,
}

// ------------------------------------------------------------ lời mời vào nhóm

/// Người mời / người tạo nhóm trong hộp lời mời.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InviteUser {
    #[serde(deserialize_with = "de_id")]
    pub id: String,
    pub d_name: Option<String>,
    pub zalo_name: Option<String>,
    pub avatar: Option<String>,
}

/// Một lời mời vào nhóm.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GroupInvitation {
    pub group_info: GroupInfo,
    pub inviter_info: Option<InviteUser>,
    pub gr_creator_info: Option<InviteUser>,
    /// Hết hạn (ms, tối đa 7 ngày) — Zalo gửi dạng chuỗi.
    #[serde(deserialize_with = "de_opt_num")]
    pub expired_ts: Option<i64>,
    #[serde(rename = "type", deserialize_with = "de_opt_num")]
    pub kind: Option<i64>,
}

/// Response `getGroupInviteBoxList`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GroupInviteBoxList {
    #[serde(deserialize_with = "de_null_default")]
    pub invitations: Vec<GroupInvitation>,
    #[serde(deserialize_with = "de_opt_num")]
    pub total: Option<i64>,
    #[serde(deserialize_with = "de_bool")]
    pub has_more: bool,
}

/// Response `deleteGroupInviteBox`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DeleteGroupInviteResponse {
    #[serde(
        rename = "delInvitaionIds",
        deserialize_with = "super::friend::de_id_vec"
    )]
    pub deleted: Vec<String>,
    #[serde(deserialize_with = "de_null_default")]
    pub err_map: Map<String, Value>,
}

// ------------------------------------------------------------ nhắc hẹn

/// Lặp lại nhắc hẹn (`ReminderRepeatMode`).
pub mod reminder_repeat {
    pub const NONE: i64 = 0;
    pub const DAILY: i64 = 1;
    pub const WEEKLY: i64 = 2;
    pub const MONTHLY: i64 = 3;
}

/// Nhắc hẹn: gộp `ReminderUser` (1-1: `reminderId`, `creatorUid`, `toUid`) và `ReminderGroup`
/// (nhóm: `id`, `creatorId`, `groupId`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Reminder {
    #[serde(deserialize_with = "de_opt_id")]
    pub reminder_id: Option<String>,
    #[serde(deserialize_with = "de_opt_id")]
    pub id: Option<String>,
    #[serde(deserialize_with = "de_opt_id")]
    pub creator_uid: Option<String>,
    #[serde(deserialize_with = "de_opt_id")]
    pub creator_id: Option<String>,
    #[serde(deserialize_with = "de_opt_id")]
    pub to_uid: Option<String>,
    #[serde(deserialize_with = "de_opt_id")]
    pub group_id: Option<String>,
    pub emoji: Option<String>,
    #[serde(deserialize_with = "de_opt_num")]
    pub color: Option<i64>,
    /// ms.
    #[serde(deserialize_with = "de_opt_num")]
    pub start_time: Option<i64>,
    #[serde(deserialize_with = "de_opt_num")]
    pub end_time: Option<i64>,
    #[serde(deserialize_with = "de_opt_num")]
    pub create_time: Option<i64>,
    #[serde(deserialize_with = "de_opt_num")]
    pub edit_time: Option<i64>,
    /// Xem [`reminder_repeat`].
    #[serde(deserialize_with = "de_opt_num")]
    pub repeat: Option<i64>,
    /// `{title, setTitle?}` (có thể là chuỗi JSON → đã parse).
    #[serde(deserialize_with = "de_json_value")]
    pub params: Value,
    #[serde(rename = "type", deserialize_with = "de_opt_num")]
    pub kind: Option<i64>,
}

impl Reminder {
    /// Id dùng cho `removeReminder` (`reminderId` 1-1 / `id` nhóm).
    pub fn reminder_key(&self) -> Option<&str> {
        self.reminder_id
            .as_deref()
            .or(self.id.as_deref())
            .filter(|s| !s.is_empty())
    }

    pub fn creator(&self) -> Option<&str> {
        self.creator_uid
            .as_deref()
            .or(self.creator_id.as_deref())
            .filter(|s| !s.is_empty() && *s != "0")
    }

    pub fn title(&self) -> String {
        match self.params.get("title") {
            Some(Value::String(s)) => s.trim().to_owned(),
            Some(Value::Number(n)) => n.to_string(),
            _ => String::new(),
        }
    }
}

/// `getListReminder` trả **mảng** (sau khi parse chuỗi JSON); nhận cả `{items|reminders: [...]}`.
pub fn parse_reminder_list(v: Value) -> Result<Vec<Reminder>, serde_json::Error> {
    let v = parse_json_string(v);
    let arr = match v {
        Value::Array(a) => a,
        Value::Null => Vec::new(),
        Value::Object(ref m) => match ["items", "reminders", "data"]
            .iter()
            .find_map(|k| m.get(*k).cloned().map(parse_json_string))
        {
            Some(Value::Array(a)) => a,
            _ => Vec::new(),
        },
        _ => Vec::new(),
    };
    arr.into_iter().map(serde_json::from_value).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn unread_marks_nested_string() {
        let v = json!({
            "data": r#"{"convsGroup":[{"id":123,"cliMsgId":1,"fromUid":0,"ts":5}],"convsUser":[{"id":"9","cliMsgId":"2","fromUid":"0","ts":6}]}"#,
            "status": 0
        });
        let m = UnreadMarks::from_response(v).unwrap();
        assert_eq!(
            m.threads(),
            vec![
                (ThreadType::User, "9".to_owned()),
                (ThreadType::Group, "123".to_owned())
            ]
        );
        let empty = UnreadMarks::from_response(json!({"data": null, "status": 0})).unwrap();
        assert!(empty.threads().is_empty());
        let direct = UnreadMarks::from_response(json!({"convsUser": [], "convsGroup": null}));
        assert!(direct.unwrap().threads().is_empty());
    }

    #[test]
    fn archived_items_tolerant() {
        let l: ArchivedChatList = serde_json::from_value(json!({
            "items": ["u1", "g2", {"id": "3", "type": 1}, {"threadId": 4, "is_group": 0},
                      {"id": "g5"}, {"nothing": true}, 7],
            "version": 3
        }))
        .unwrap();
        assert_eq!(
            l.threads(),
            vec![
                (ThreadType::User, "1".into()),
                (ThreadType::Group, "2".into()),
                (ThreadType::Group, "3".into()),
                (ThreadType::User, "4".into()),
                (ThreadType::Group, "5".into()),
            ]
        );
        assert_eq!(l.version, Some(3));
    }

    #[test]
    fn hidden_and_pin() {
        let h: HiddenConversations = serde_json::from_value(json!({
            "pin": "81dc9bdb52d04dc20036dbd8313ed055",
            "threads": [{"is_group": 1, "thread_id": "77"}, {"is_group": 0, "thread_id": 8}]
        }))
        .unwrap();
        assert!(h.pin_set());
        assert_eq!(
            h.thread_list(),
            vec![
                (ThreadType::Group, "77".into()),
                (ThreadType::User, "8".into())
            ]
        );
        // md5("1234")
        assert_eq!(pin_hash("1234"), "81dc9bdb52d04dc20036dbd8313ed055");
        assert!(validate_pin(&h.pin, "1234"));
        assert!(validate_pin("81DC9BDB52D04DC20036DBD8313ED055", "1234"));
        assert!(!validate_pin(&h.pin, "1235"));
        assert!(!validate_pin("", "1234"));
        assert!(!validate_pin(&h.pin, "12345"));
        assert!(!is_valid_pin("12a4"));
        // Debug không lộ hash.
        let dbg = format!("{h:?}");
        assert!(!dbg.contains("81dc"));
        let none: HiddenConversations =
            serde_json::from_value(json!({"pin": "", "threads": null})).unwrap();
        assert!(!none.pin_set());
    }

    #[test]
    fn auto_delete_and_mute() {
        let a: AutoDeleteChats = serde_json::from_value(json!({
            "convers": [{"destId": "1", "isGroup": false, "ttl": 86400000, "createdAt": 1},
                        {"destId": 2, "isGroup": 1, "ttl": 0}]
        }))
        .unwrap();
        assert_eq!(
            a.threads(),
            vec![(ThreadType::User, "1".into(), 86_400_000)]
        );
        assert!(chat_ttl::is_valid(chat_ttl::SEVEN_DAYS) && !chat_ttl::is_valid(5));

        let m: MuteList = serde_json::from_value(json!({
            "chatEntries": [{"id": "5", "duration": 3600, "startTime": 1700000000, "systemTime": 1,
                             "currentTime": 2, "muteMode": 1}],
            "groupChatEntries": [{"id": 6, "duration": -1, "startTime": 1700000000}]
        }))
        .unwrap();
        let e: Vec<_> = m.entries().collect();
        assert_eq!(e.len(), 2);
        assert_eq!(e[0].1.until_ms(), Some(1_700_003_600_000));
        assert_eq!(e[1].0, ThreadType::Group);
        assert_eq!(e[1].1.until_ms(), None);
    }

    #[test]
    fn quick_messages_and_link() {
        let q: QuickMessageList = serde_json::from_value(json!({
            "cursor": 0, "version": 2,
            "items": [{"id": 11, "keyword": "chao", "type": 0, "createdTime": 1, "lastModified": 2,
                       "message": {"title": "Xin chào!", "params": null}, "media": null}]
        }))
        .unwrap();
        assert_eq!(q.items[0].id, 11);
        assert_eq!(q.items[0].message.title, "Xin chào!");

        let l: ParsedLink = serde_json::from_value(json!({
            "data": {"thumb": "t", "title": "Rust", "desc": "d", "src": "rust-lang.org",
                     "href": "https://www.rust-lang.org/", "media": {"type": 0, "count": 0},
                     "stream_icon": ""},
            "error_maps": {}
        }))
        .unwrap();
        assert_eq!(l.data.src, "rust-lang.org");
        assert_eq!(l.data.media["type"], 0);
    }

    #[test]
    fn invites_and_reminders() {
        let l: GroupInviteBoxList = serde_json::from_value(json!({
            "invitations": [{
                "groupInfo": {"groupId": "g1", "name": "Nhóm", "totalMember": 3, "avt": "a"},
                "inviterInfo": {"id": "9", "dName": "An", "avatar": "x"},
                "grCreatorInfo": null, "expiredTs": "1700000000000", "type": 0
            }],
            "total": 1, "hasMore": false
        }))
        .unwrap();
        assert_eq!(l.invitations[0].group_info.group_id, "g1");
        assert_eq!(l.invitations[0].expired_ts, Some(1_700_000_000_000));
        assert_eq!(l.invitations[0].inviter_info.as_ref().unwrap().id, "9");

        let r = parse_reminder_list(json!(
            r#"[{"creatorUid":"1","toUid":"2","emoji":"⏰","color":-16245706,"reminderId":"r1","createTime":1,"repeat":1,"startTime":1700000000000,"editTime":0,"endTime":0,"params":{"title":"Họp"},"type":0},
                {"editorId":"1","creatorId":"3","groupId":"9","id":"t2","params":"{\"title\":\"Nộp bài\"}","repeat":0,"startTime":5}]"#
        ))
        .unwrap();
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].reminder_key(), Some("r1"));
        assert_eq!(r[0].title(), "Họp");
        assert_eq!(r[0].creator(), Some("1"));
        assert_eq!(r[1].reminder_key(), Some("t2"));
        assert_eq!(r[1].title(), "Nộp bài");
        assert_eq!(r[1].creator(), Some("3"));
        assert!(parse_reminder_list(Value::Null).unwrap().is_empty());
    }
}
