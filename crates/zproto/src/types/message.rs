//! Tin nhắn thô (`TMessage` / `TGroupMessage` của zca-js, `docs/protocol-notes.md` mục 5.5).
//! Dùng chung cho listener (cmd 501/521/510/511) và API lịch sử (`getCloudMessage`...).

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{ThreadType, de_id, de_opt_id};

/// Một tin nhắn như Zalo gửi về. 1-1 và nhóm dùng chung cấu trúc.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RawMessage {
    #[serde(deserialize_with = "de_opt_id")]
    pub action_id: Option<String>,
    /// ID toàn cục (`globalMsgId`).
    #[serde(deserialize_with = "de_id")]
    pub msg_id: String,
    /// ID phía client gửi (ms lúc gửi).
    #[serde(deserialize_with = "de_id")]
    pub cli_msg_id: String,
    /// `webchat` (text), `chat.photo`, `chat.sticker`, `share.file`, `chat.video.msg`, ...
    pub msg_type: String,
    /// Người gửi; `"0"` = chính mình (gửi từ thiết bị khác).
    #[serde(deserialize_with = "de_id")]
    pub uid_from: String,
    /// Người nhận (1-1) hoặc ID nhóm; `"0"` = gửi tới mình.
    #[serde(deserialize_with = "de_id")]
    pub id_to: String,
    pub d_name: String,
    /// Thời điểm gửi, ms (Zalo gửi dạng chuỗi).
    #[serde(deserialize_with = "de_id")]
    pub ts: String,
    pub status: Option<i64>,
    /// Chuỗi (text) hoặc object (ảnh, file, link, sticker, thu hồi...).
    pub content: Value,
    pub ttl: Option<i64>,
    pub cmd: Option<i64>,
    pub st: Option<i64>,
    pub at: Option<i64>,
    #[serde(deserialize_with = "de_opt_id")]
    pub real_msg_id: Option<String>,
    pub quote: Option<Quote>,
    pub property_ext: Option<Value>,
    pub mentions: Option<Vec<Mention>>,
}

/// Tin được trích dẫn (trả lời).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Quote {
    #[serde(deserialize_with = "de_id")]
    pub owner_id: String,
    #[serde(deserialize_with = "de_id")]
    pub cli_msg_id: String,
    #[serde(deserialize_with = "de_id")]
    pub global_msg_id: String,
    pub cli_msg_type: Option<i64>,
    #[serde(deserialize_with = "de_id")]
    pub ts: String,
    pub msg: String,
    pub attach: Value,
    pub from_d: String,
    pub ttl: Option<i64>,
}

/// `@nhắc tên` trong nhóm. `kind == 1` và `uid == "-1"` là @All.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Mention {
    #[serde(deserialize_with = "de_id")]
    pub uid: String,
    pub pos: i64,
    pub len: i64,
    #[serde(rename = "type")]
    pub kind: i64,
}

/// Thông tin thu hồi (`content.deleteMsg`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UndoInfo {
    /// ID toàn cục của tin bị thu hồi.
    #[serde(deserialize_with = "de_id")]
    pub global_msg_id: String,
    #[serde(deserialize_with = "de_id")]
    pub cli_msg_id: String,
    pub delete_msg: Value,
    #[serde(deserialize_with = "de_id")]
    pub src_id: String,
    #[serde(deserialize_with = "de_id")]
    pub dest_id: String,
}

impl RawMessage {
    /// Mình gửi (từ thiết bị này hoặc thiết bị khác).
    pub fn is_self(&self, own_uid: &str) -> bool {
        self.uid_from == "0" || self.uid_from == own_uid
    }

    /// ID hội thoại: 1-1 là người kia, nhóm là `idTo`.
    pub fn thread_id(&self, kind: ThreadType, own_uid: &str) -> &str {
        match kind {
            ThreadType::Group => &self.id_to,
            ThreadType::User if self.is_self(own_uid) => &self.id_to,
            ThreadType::User => &self.uid_from,
        }
    }

    /// Nội dung chữ (tin `webchat`).
    pub fn text(&self) -> Option<&str> {
        self.content.as_str()
    }

    /// Tin này là sự kiện thu hồi?
    pub fn undo(&self) -> Option<UndoInfo> {
        let c = self.content.as_object()?;
        c.contains_key("deleteMsg")
            .then(|| serde_json::from_value(self.content.clone()).ok())
            .flatten()
    }

    /// Thời điểm gửi (ms).
    pub fn ts_ms(&self) -> i64 {
        self.ts.parse().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_text_message() {
        let m: RawMessage = serde_json::from_value(json!({
            "actionId": "123", "msgId": 7300000000000000001u64, "cliMsgId": "1700000000000",
            "msgType": "webchat", "uidFrom": "0", "idTo": "999", "dName": "Tôi",
            "ts": "1700000000123", "status": 1, "content": "xin chào", "ttl": 0,
            "quote": {"ownerId": 42, "cliMsgId": 1, "globalMsgId": "2", "msg": "a", "ts": 5},
            "mentions": [{"uid": "-1", "pos": 0, "len": 4, "type": 1}],
            "unknownField": true
        }))
        .unwrap();
        assert_eq!(m.msg_id, "7300000000000000001");
        assert_eq!(m.text(), Some("xin chào"));
        assert!(m.is_self("555"));
        assert_eq!(m.thread_id(ThreadType::User, "555"), "999");
        assert_eq!(m.quote.as_ref().unwrap().owner_id, "42");
        assert_eq!(m.mentions.as_ref().unwrap()[0].kind, 1);
        assert_eq!(m.ts_ms(), 1_700_000_000_123);
        assert!(m.undo().is_none());
    }

    #[test]
    fn parse_undo() {
        let m: RawMessage = serde_json::from_value(json!({
            "msgId": "8", "uidFrom": "111", "idTo": "0", "msgType": "chat.undo",
            "content": {"globalMsgId": 7, "cliMsgId": "6", "deleteMsg": 1, "srcId": "111", "destId": "0"}
        }))
        .unwrap();
        assert_eq!(m.thread_id(ThreadType::User, "555"), "111");
        assert_eq!(m.undo().unwrap().global_msg_id, "7");
    }
}
