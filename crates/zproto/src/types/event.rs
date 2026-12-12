//! Sự kiện realtime từ WebSocket (`enum Event`), xem `docs/protocol-notes.md` mục 5.4.
//!
//! Event "self" (mình gửi từ thiết bị khác, `uidFrom == "0"`) **được giữ lại**; dùng các hàm
//! `is_self`/`thread_id` để biết hội thoại nào. Dữ liệu thô giữ ở dạng `Value` khi Zalo không
//! cố định cấu trúc (group event, friend event...).

use std::time::Duration;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use super::{RawMessage, ThreadType, UndoInfo, de_id, de_opt_id};
use crate::context::value_to_id;

/// Một sự kiện từ listener.
///
/// Listener kết thúc hẳn (không reconnect nữa) khi receiver trả `None`; ngay trước đó luôn có
/// một [`Event::Disconnected`] với `retry_in == None`.
#[derive(Debug, Clone)]
pub enum Event {
    /// Đã kết nối và nhận được cipher key (frame 1/1/1) — từ đây giải mã được event.
    Connected,
    /// Mất kết nối. `retry_in == Some(d)`: sẽ tự kết nối lại sau `d`; `None`: listener dừng hẳn.
    ///
    /// Code: `1000` đóng thủ công, `1006` bất thường/lỗi mạng, `3000` trùng kết nối, `3003` bị kick.
    Disconnected {
        code: u16,
        reason: String,
        retry_in: Option<Duration>,
    },
    /// Có phiên Zalo Web khác vừa mở (cmd 3000): Zalo chỉ cho **một** web listener mỗi tài khoản.
    /// Listener tự đóng (code 3000) và **không** tự kết nối lại.
    DuplicateConnection,
    /// Tin nhắn mới (cmd 501/551 cho 1-1, 521 cho nhóm). Gồm cả tin mình gửi từ thiết bị khác.
    Message {
        thread_type: ThreadType,
        msg: RawMessage,
    },
    /// Thu hồi tin (`content.deleteMsg`). `undo.global_msg_id` là tin bị thu hồi.
    Undo {
        thread_type: ThreadType,
        msg: RawMessage,
        undo: UndoInfo,
    },
    /// Trả lời `request_old_messages` (cmd 510/511).
    OldMessages {
        thread_type: ThreadType,
        msgs: Vec<RawMessage>,
    },
    /// Thả/gỡ cảm xúc realtime (cmd 612).
    Reaction {
        thread_type: ThreadType,
        reaction: Reaction,
    },
    /// Trả lời `request_old_reactions` (cmd 610/611).
    OldReactions {
        thread_type: ThreadType,
        reactions: Vec<Reaction>,
    },
    /// Đang soạn tin (cmd 602).
    Typing(Typing),
    /// Đã xem (cmd 502/522).
    Seen(Seen),
    /// Đã nhận (cmd 502/522).
    Delivered(Delivered),
    /// Sự kiện nhóm (cmd 601, `act_type == "group"`).
    Group(GroupEvent),
    /// Sự kiện bạn bè (cmd 601, `act_type == "fr"`).
    Friend(FriendEvent),
    /// Upload video/file xong (cmd 601, `act_type == "file_done"`), xem mục 7.
    FileDone { file_id: String, file_url: String },
    /// Điều khiển "đồng bộ từ thiết bị khác" (cmd 601, `act_type == "transfer_sync2"`; ngoài MVP).
    SyncAction { act: String, data: Value },
    /// Frame/control chưa hỗ trợ. `data` đã giải mã nếu được, ngược lại là JSON thô.
    Unknown { cmd: u16, sub_cmd: u8, data: Value },
    /// Frame của một cmd đã biết nhưng giải mã/parse thất bại (listener vẫn chạy tiếp).
    Error {
        cmd: u16,
        sub_cmd: u8,
        message: String,
    },
}

// ------------------------------------------------------------------ reaction

/// Một reaction (`TReaction` của zca-js).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Reaction {
    #[serde(deserialize_with = "de_opt_id")]
    pub action_id: Option<String>,
    #[serde(deserialize_with = "de_id")]
    pub msg_id: String,
    #[serde(deserialize_with = "de_id")]
    pub cli_msg_id: String,
    pub msg_type: String,
    /// Người thả; `"0"` = chính mình.
    #[serde(deserialize_with = "de_id")]
    pub uid_from: String,
    /// Người nhận (1-1) hoặc ID nhóm; `"0"` = mình.
    #[serde(deserialize_with = "de_id")]
    pub id_to: String,
    pub d_name: Option<String>,
    pub content: ReactionContent,
    #[serde(deserialize_with = "de_id")]
    pub ts: String,
    pub ttl: Option<i64>,
}

/// `content` của reaction (Zalo gửi dạng chuỗi JSON, listener đã parse).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ReactionContent {
    /// Tin được thả cảm xúc.
    #[serde(rename = "rMsg")]
    pub r_msg: Vec<ReactionTarget>,
    /// Biểu tượng, vd. `/-heart`; chuỗi rỗng = gỡ cảm xúc.
    #[serde(rename = "rIcon")]
    pub r_icon: String,
    #[serde(rename = "rType")]
    pub r_type: i64,
    pub source: i64,
}

/// Tin đích của reaction.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ReactionTarget {
    #[serde(rename = "gMsgID", deserialize_with = "de_id")]
    pub g_msg_id: String,
    #[serde(rename = "cMsgID", deserialize_with = "de_id")]
    pub c_msg_id: String,
    #[serde(rename = "msgType")]
    pub msg_type: i64,
}

impl Reaction {
    /// Parse một phần tử `reacts[]`/`reactGroups[]`; `content` chuỗi JSON được parse trước.
    pub fn from_value(mut v: Value) -> serde_json::Result<Self> {
        if let Some(c) = v.get_mut("content") {
            *c = super::parse_json_string(c.take());
        }
        serde_json::from_value(v)
    }

    /// Mình thả (từ thiết bị này hoặc thiết bị khác).
    pub fn is_self(&self, own_uid: &str) -> bool {
        self.uid_from == "0" || self.uid_from == own_uid
    }

    /// ID hội thoại: nhóm hoặc mình thả → `idTo`, ngược lại người thả.
    pub fn thread_id(&self, kind: ThreadType, own_uid: &str) -> &str {
        match kind {
            ThreadType::Group => &self.id_to,
            ThreadType::User if self.is_self(own_uid) => &self.id_to,
            ThreadType::User => &self.uid_from,
        }
    }
}

// ------------------------------------------------------------------ typing / seen / delivered

/// Đang soạn tin. Zalo không gửi typing của chính mình.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Typing {
    pub thread_type: ThreadType,
    /// 1-1: người đang soạn; nhóm: ID nhóm.
    pub thread_id: String,
    /// Người đang soạn.
    pub uid: String,
    /// Thời điểm, ms.
    pub ts: String,
    /// Soạn trên máy tính.
    pub is_pc: bool,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawTyping {
    #[serde(deserialize_with = "de_id")]
    uid: String,
    #[serde(deserialize_with = "de_id")]
    ts: String,
    #[serde(rename = "isPC")]
    is_pc: Value,
    #[serde(deserialize_with = "de_id")]
    gid: String,
}

impl Typing {
    /// `action.data` của cmd 602 (JSON **thiếu** dấu ngoặc ngoài) cho `act` = `typing`/`gtyping`.
    /// `act` khác → `Ok(None)`.
    pub fn parse(act: &str, data: &str) -> serde_json::Result<Option<Self>> {
        let thread_type = match act {
            "typing" => ThreadType::User,
            "gtyping" => ThreadType::Group,
            _ => return Ok(None),
        };
        let trimmed = data.trim();
        let raw: RawTyping = if trimmed.starts_with('{') {
            serde_json::from_str(trimmed)?
        } else {
            serde_json::from_str(&format!("{{{trimmed}}}"))?
        };
        let is_pc = match &raw.is_pc {
            Value::Bool(b) => *b,
            Value::Number(n) => n.as_i64().unwrap_or_default() != 0,
            Value::String(s) => s == "1" || s == "true",
            _ => false,
        };
        let thread_id = match thread_type {
            ThreadType::User => raw.uid.clone(),
            ThreadType::Group => raw.gid,
        };
        Ok(Some(Self {
            thread_type,
            thread_id,
            uid: raw.uid,
            ts: raw.ts,
            is_pc,
        }))
    }
}

/// Đã xem tin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen {
    pub thread_type: ThreadType,
    /// 1-1: `idTo`; nhóm: `groupId`.
    pub thread_id: String,
    pub msg_id: String,
    pub real_msg_id: Option<String>,
    /// Nhóm: những người đã xem (1-1 thì rỗng).
    pub seen_uids: Vec<String>,
    /// Nhóm: mình nằm trong `seen_uids`. 1-1 luôn `false` (như zca-js).
    pub is_self: bool,
}

/// Đã nhận tin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Delivered {
    pub thread_type: ThreadType,
    /// 1-1: `deliveredUids[0]`; nhóm: `groupId`.
    pub thread_id: String,
    pub msg_id: String,
    pub real_msg_id: Option<String>,
    pub delivered_uids: Vec<String>,
    pub seen_uids: Vec<String>,
    /// Đã xem luôn chưa (`seen`).
    pub seen: bool,
    /// `mSTs` (ms).
    pub m_sts: Option<i64>,
    /// Nhóm: mình nằm trong `delivered_uids`. 1-1 luôn `false`.
    pub is_self: bool,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawSeenDelivered {
    #[serde(deserialize_with = "de_id")]
    msg_id: String,
    #[serde(deserialize_with = "de_opt_id")]
    real_msg_id: Option<String>,
    #[serde(deserialize_with = "de_id")]
    id_to: String,
    #[serde(deserialize_with = "de_id")]
    group_id: String,
    #[serde(deserialize_with = "de_id_vec")]
    seen_uids: Vec<String>,
    #[serde(deserialize_with = "de_id_vec")]
    delivered_uids: Vec<String>,
    seen: Value,
    #[serde(rename = "mSTs")]
    m_sts: Option<Value>,
}

fn de_id_vec<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Array(items) => items.iter().filter_map(value_to_id).collect(),
        _ => Vec::new(),
    })
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty() && s != "0" && s != "false",
        _ => false,
    }
}

fn as_i64(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

impl Seen {
    /// Phần tử `seens[]` (1-1) hoặc `groupSeens[]` (nhóm).
    pub fn from_value(kind: ThreadType, v: Value, own_uid: &str) -> serde_json::Result<Self> {
        let raw: RawSeenDelivered = serde_json::from_value(v)?;
        Ok(match kind {
            ThreadType::User => Self {
                thread_type: kind,
                thread_id: raw.id_to,
                msg_id: raw.msg_id,
                real_msg_id: raw.real_msg_id,
                seen_uids: raw.seen_uids,
                is_self: false,
            },
            ThreadType::Group => Self {
                thread_type: kind,
                is_self: raw.seen_uids.iter().any(|u| u == own_uid),
                thread_id: raw.group_id,
                msg_id: raw.msg_id,
                real_msg_id: raw.real_msg_id,
                seen_uids: raw.seen_uids,
            },
        })
    }
}

impl Delivered {
    /// Phần tử `delivereds[]` của cmd 502 (1-1) hoặc 522 (nhóm).
    pub fn from_value(kind: ThreadType, v: Value, own_uid: &str) -> serde_json::Result<Self> {
        let raw: RawSeenDelivered = serde_json::from_value(v)?;
        let (thread_id, is_self) = match kind {
            ThreadType::User => (
                raw.delivered_uids.first().cloned().unwrap_or_default(),
                false,
            ),
            ThreadType::Group => (
                raw.group_id,
                raw.delivered_uids.iter().any(|u| u == own_uid),
            ),
        };
        Ok(Self {
            thread_type: kind,
            thread_id,
            msg_id: raw.msg_id,
            real_msg_id: raw.real_msg_id,
            seen: truthy(&raw.seen),
            m_sts: raw.m_sts.as_ref().and_then(as_i64),
            delivered_uids: raw.delivered_uids,
            seen_uids: raw.seen_uids,
            is_self,
        })
    }
}

// ------------------------------------------------------------------ group event

/// Loại sự kiện nhóm (`GroupEventType` của zca-js).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GroupEventKind {
    JoinRequest,
    Join,
    Leave,
    RemoveMember,
    BlockMember,
    UpdateSetting,
    UpdateAvatar,
    Update,
    NewLink,
    AddAdmin,
    RemoveAdmin,
    NewPinTopic,
    UpdatePinTopic,
    UpdateTopic,
    UpdateBoard,
    RemoveBoard,
    ReorderPinTopic,
    UnpinTopic,
    RemoveTopic,
    AcceptRemind,
    RejectRemind,
    RemindTopic,
    Unknown,
}

impl GroupEventKind {
    pub fn from_act(act: &str) -> Self {
        use GroupEventKind::*;
        match act {
            "join_request" => JoinRequest,
            "join" => Join,
            "leave" => Leave,
            "remove_member" => RemoveMember,
            "block_member" => BlockMember,
            "update_setting" => UpdateSetting,
            "update_avatar" => UpdateAvatar,
            "update" => Update,
            "new_link" => NewLink,
            "add_admin" => AddAdmin,
            "remove_admin" => RemoveAdmin,
            "new_pin_topic" => NewPinTopic,
            "update_pin_topic" => UpdatePinTopic,
            "update_topic" => UpdateTopic,
            "update_board" => UpdateBoard,
            "remove_board" => RemoveBoard,
            "reorder_pin_topic" => ReorderPinTopic,
            "unpin_topic" => UnpinTopic,
            "remove_topic" => RemoveTopic,
            "accept_remind" => AcceptRemind,
            "reject_remind" => RejectRemind,
            "remind_topic" => RemindTopic,
            _ => Unknown,
        }
    }
}

/// Sự kiện nhóm. `data` giữ nguyên JSON của Zalo (đã parse nếu là chuỗi JSON).
///
/// Trường hay gặp trong `data`: `groupId, creatorId, groupName, sourceId,
/// updateMembers[{id,dName,avatar,type}], groupSetting, groupTopic, time, avt, ...`.
#[derive(Debug, Clone)]
pub struct GroupEvent {
    pub kind: GroupEventKind,
    /// `act` gốc (giữ lại khi `kind == Unknown`).
    pub act: String,
    /// ID nhóm (`group_id` hoặc `groupId`).
    pub thread_id: String,
    /// Do mình gây ra / liên quan tới mình (quy tắc của zca-js).
    pub is_self: bool,
    pub data: Value,
}

/// Thành viên trong `updateMembers` của sự kiện nhóm.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct GroupEventMember {
    #[serde(deserialize_with = "de_id")]
    pub id: String,
    pub d_name: String,
    pub avatar: String,
    #[serde(rename = "type")]
    pub kind: i64,
}

fn field_id(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(value_to_id)
}

impl GroupEvent {
    /// Dựng từ `control.content.{act, data}` (data đã parse).
    pub fn new(act: &str, data: Value, own_uid: &str) -> Self {
        use GroupEventKind::*;
        let kind = GroupEventKind::from_act(act);
        let thread_id = field_id(&data, "group_id")
            .or_else(|| field_id(&data, "groupId"))
            .unwrap_or_default();
        let is = |key: &str| field_id(&data, key).is_some_and(|id| id == own_uid);
        let members = data.get("updateMembers").and_then(Value::as_array);
        let is_self = match kind {
            JoinRequest => false,
            NewPinTopic | UnpinTopic | UpdatePinTopic | ReorderPinTopic => is("actorId"),
            UpdateBoard | RemoveBoard => is("sourceId"),
            AcceptRemind | RejectRemind => members
                .is_some_and(|m| m.iter().any(|x| value_to_id(x).as_deref() == Some(own_uid))),
            RemindTopic => is("creatorId"),
            _ => {
                members.is_some_and(|m| {
                    m.iter()
                        .any(|x| x.get("id").and_then(value_to_id).as_deref() == Some(own_uid))
                }) || is("sourceId")
            }
        };
        Self {
            kind,
            act: act.to_owned(),
            thread_id,
            is_self,
            data,
        }
    }

    /// `data.updateMembers` dạng object (bỏ qua phần tử không parse được).
    pub fn update_members(&self) -> Vec<GroupEventMember> {
        self.data
            .get("updateMembers")
            .and_then(Value::as_array)
            .map(|m| {
                m.iter()
                    .filter(|x| x.is_object())
                    .filter_map(|x| serde_json::from_value(x.clone()).ok())
                    .collect()
            })
            .unwrap_or_default()
    }
}

// ------------------------------------------------------------------ friend event

/// Loại sự kiện bạn bè (`FriendEventType` của zca-js).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FriendEventKind {
    Add,
    Remove,
    /// Lời mời kết bạn (`req_v2`).
    Request,
    UndoRequest,
    RejectRequest,
    SeenFriendRequest,
    Block,
    Unblock,
    BlockCall,
    UnblockCall,
    PinUnpin,
    PinCreate,
    Unknown,
}

impl FriendEventKind {
    pub fn from_act(act: &str) -> Self {
        use FriendEventKind::*;
        match act {
            "add" => Add,
            "remove" => Remove,
            "req_v2" => Request,
            "reject" => RejectRequest,
            "undo_req" => UndoRequest,
            "seen_fr_req" => SeenFriendRequest,
            "block" => Block,
            "unblock" => Unblock,
            "block_call" => BlockCall,
            "unblock_call" => UnblockCall,
            "pin_unpin" => PinUnpin,
            "pin_create" => PinCreate,
            _ => Unknown,
        }
    }
}

/// Sự kiện bạn bè. `data`: uid (add/remove/block...), `{fromUid,toUid,...}` (lời mời),
/// `{topic, actorId, conversationId,...}` (ghim; `topic.params` đã parse)...
#[derive(Debug, Clone)]
pub struct FriendEvent {
    pub kind: FriendEventKind,
    pub act: String,
    /// Người kia (uid) hoặc hội thoại liên quan; rỗng nếu không xác định.
    pub thread_id: String,
    pub is_self: bool,
    pub data: Value,
}

impl FriendEvent {
    /// Dựng từ `control.content.{act, data}` (data đã parse).
    pub fn new(act: &str, mut data: Value, own_uid: &str) -> Self {
        use FriendEventKind::*;
        let kind = FriendEventKind::from_act(act);
        // pin_create: `topic.params` là chuỗi JSON.
        if let Some(p) = data.get_mut("topic").and_then(|t| t.get_mut("params")) {
            *p = super::parse_json_string(p.take());
        }
        let from_self = field_id(&data, "fromUid").is_some_and(|id| id == own_uid);
        let (thread_id, is_self) = match kind {
            Add | Remove => (value_to_id(&data).unwrap_or_default(), false),
            Block | Unblock | BlockCall | UnblockCall => {
                (value_to_id(&data).unwrap_or_default(), true)
            }
            // zca-js lấy `toUid`; ở đây lấy "người kia" cho hữu ích hơn.
            Request | RejectRequest | UndoRequest => {
                let other = if from_self { "toUid" } else { "fromUid" };
                let id = field_id(&data, other)
                    .or_else(|| field_id(&data, "toUid"))
                    .unwrap_or_default();
                (id, from_self)
            }
            SeenFriendRequest => (own_uid.to_owned(), true),
            PinCreate | PinUnpin => (
                field_id(&data, "conversationId").unwrap_or_default(),
                field_id(&data, "actorId").is_some_and(|id| id == own_uid),
            ),
            Unknown => (String::new(), false),
        };
        Self {
            kind,
            act: act.to_owned(),
            thread_id,
            is_self,
            data,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reaction_content_string_is_parsed() {
        let r = Reaction::from_value(json!({
            "actionId": 1, "msgId": "9", "cliMsgId": 8, "msgType": "reaction",
            "uidFrom": "0", "idTo": "222", "ts": 1700000000000u64, "ttl": 0,
            "content": "{\"rMsg\":[{\"gMsgID\":\"77\",\"cMsgID\":\"66\",\"msgType\":1}],\"rIcon\":\"/-heart\",\"rType\":5,\"source\":6}"
        }))
        .unwrap();
        assert_eq!(r.content.r_icon, "/-heart");
        assert_eq!(r.content.r_msg[0].g_msg_id, "77");
        assert_eq!(r.content.r_type, 5);
        assert!(r.is_self("555"));
        assert_eq!(r.thread_id(ThreadType::User, "555"), "222");
        assert_eq!(r.ts, "1700000000000");
    }

    #[test]
    fn typing_without_braces() {
        let t = Typing::parse("gtyping", r#""uid":"11","ts":"1700","isPC":1,"gid":"99""#)
            .unwrap()
            .unwrap();
        assert_eq!(t.thread_type, ThreadType::Group);
        assert_eq!(t.thread_id, "99");
        assert_eq!(t.uid, "11");
        assert!(t.is_pc);
        let u = Typing::parse("typing", r#""uid":"11","ts":1700,"isPC":0"#)
            .unwrap()
            .unwrap();
        assert_eq!(u.thread_id, "11");
        assert!(!u.is_pc);
        assert!(Typing::parse("other", "").unwrap().is_none());
        assert!(Typing::parse("typing", "rác").is_err());
    }

    #[test]
    fn group_seen_and_delivered_self() {
        let s = Seen::from_value(
            ThreadType::Group,
            json!({"msgId": 5, "groupId": "g1", "seenUids": ["1", 555]}),
            "555",
        )
        .unwrap();
        assert!(s.is_self);
        assert_eq!(s.thread_id, "g1");
        assert_eq!(s.seen_uids, ["1", "555"]);
        let d = Delivered::from_value(
            ThreadType::User,
            json!({"msgId": "5", "seen": 1, "deliveredUids": ["42"], "seenUids": [], "realMsgId": "6", "mSTs": 17}),
            "555",
        )
        .unwrap();
        assert_eq!(d.thread_id, "42");
        assert!(d.seen && !d.is_self);
        assert_eq!(d.m_sts, Some(17));
        assert_eq!(d.real_msg_id.as_deref(), Some("6"));
    }

    #[test]
    fn group_event_self_rules() {
        let e = GroupEvent::new(
            "join",
            json!({"groupId": "g", "sourceId": "1", "updateMembers": [{"id": "555", "dName": "A", "avatar": "", "type": 0}]}),
            "555",
        );
        assert_eq!(e.kind, GroupEventKind::Join);
        assert!(e.is_self);
        assert_eq!(e.thread_id, "g");
        assert_eq!(e.update_members()[0].id, "555");
        let e = GroupEvent::new(
            "remind_topic",
            json!({"group_id": "g2", "creatorId": "1"}),
            "555",
        );
        assert_eq!(e.thread_id, "g2");
        assert!(!e.is_self);
        let e = GroupEvent::new(
            "accept_remind",
            json!({"groupId": "g", "updateMembers": ["555"]}),
            "555",
        );
        assert!(e.is_self);
        let e = GroupEvent::new(
            "new_pin_topic",
            json!({"groupId": "g", "actorId": "555"}),
            "555",
        );
        assert!(e.is_self);
        let e = GroupEvent::new("la_lam", json!({"groupId": "g"}), "555");
        assert_eq!(e.kind, GroupEventKind::Unknown);
        assert_eq!(e.act, "la_lam");
    }

    #[test]
    fn friend_event_kinds() {
        let e = FriendEvent::new("add", json!("123"), "555");
        assert_eq!(
            (e.kind, e.thread_id.as_str(), e.is_self),
            (FriendEventKind::Add, "123", false)
        );
        let e = FriendEvent::new("block", json!(123), "555");
        assert_eq!((e.thread_id.as_str(), e.is_self), ("123", true));
        let e = FriendEvent::new(
            "req_v2",
            json!({"fromUid": "7", "toUid": "555", "message": "hi"}),
            "555",
        );
        assert_eq!(
            (e.kind, e.thread_id.as_str(), e.is_self),
            (FriendEventKind::Request, "7", false)
        );
        let e = FriendEvent::new("undo_req", json!({"fromUid": "555", "toUid": "7"}), "555");
        assert_eq!((e.thread_id.as_str(), e.is_self), ("7", true));
        let e = FriendEvent::new(
            "pin_create",
            json!({"conversationId": "c", "actorId": "555", "topic": {"params": "{\"title\":\"t\"}"}}),
            "555",
        );
        assert_eq!(e.data["topic"]["params"]["title"], "t");
        assert!(e.is_self);
        let e = FriendEvent::new("seen_fr_req", json!(["1"]), "555");
        assert_eq!((e.thread_id.as_str(), e.is_self), ("555", true));
        assert_eq!(
            FriendEvent::new("xyz", json!({}), "555").kind,
            FriendEventKind::Unknown
        );
    }
}
