//! Kiểu dữ liệu bình chọn, bảng tin nhóm, ghi chú và thẻ phân loại hội thoại:
//! `getPollDetail`, `votePoll`, `createPoll`, `getListBoard`, `createNote`, `getLabels`,
//! `updateLabels` (`docs/protocol-notes.md` mục 6.7). Hình dạng theo `models/Board.d.ts`,
//! `models/Label.d.ts` của zca-js.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

use super::friend::{de_bool, de_id_vec, de_null_default, de_num, de_opt_num};
use super::{de_id, de_opt_id, parse_json_string};

// ------------------------------------------------------------ bình chọn

/// Một phương án (`PollOptions`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct PollOption {
    #[serde(deserialize_with = "de_id")]
    pub content: String,
    #[serde(deserialize_with = "de_num")]
    pub votes: i64,
    #[serde(deserialize_with = "de_bool")]
    pub voted: bool,
    /// Người đã chọn (rỗng nếu ẩn danh).
    #[serde(deserialize_with = "de_id_vec")]
    pub voters: Vec<String>,
    #[serde(deserialize_with = "de_num")]
    pub option_id: i64,
}

/// Chi tiết bình chọn (`PollDetail`) — `getPollDetail`, `createPoll`, mục `Poll` của bảng tin.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct PollDetail {
    /// Người tạo.
    #[serde(deserialize_with = "de_id")]
    pub creator: String,
    #[serde(deserialize_with = "de_id")]
    pub question: String,
    #[serde(deserialize_with = "de_null_default")]
    pub options: Vec<PollOption>,
    /// Mình đã bỏ phiếu.
    #[serde(deserialize_with = "de_bool")]
    pub joined: bool,
    #[serde(deserialize_with = "de_bool")]
    pub closed: bool,
    #[serde(deserialize_with = "de_num")]
    pub poll_id: i64,
    #[serde(deserialize_with = "de_bool")]
    pub allow_multi_choices: bool,
    #[serde(deserialize_with = "de_bool")]
    pub allow_add_new_option: bool,
    #[serde(deserialize_with = "de_bool")]
    pub is_anonymous: bool,
    #[serde(deserialize_with = "de_opt_num")]
    pub poll_type: Option<i64>,
    #[serde(deserialize_with = "de_opt_num")]
    pub created_time: Option<i64>,
    #[serde(deserialize_with = "de_opt_num")]
    pub updated_time: Option<i64>,
    /// ms; `0` = không hết hạn.
    #[serde(deserialize_with = "de_opt_num")]
    pub expired_time: Option<i64>,
    #[serde(deserialize_with = "de_bool")]
    pub is_hide_vote_preview: bool,
    /// Số người đã bỏ phiếu.
    #[serde(deserialize_with = "de_opt_num")]
    pub num_vote: Option<i64>,
    /// Không có trong kiểu của zca-js — **đoán**: một số response có thể kèm id nhóm.
    #[serde(deserialize_with = "de_opt_id")]
    pub group_id: Option<String>,
}

/// Response `votePoll`: các phương án sau khi bỏ phiếu.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct VotePollResponse {
    #[serde(deserialize_with = "de_null_default")]
    pub options: Vec<PollOption>,
}

/// Tuỳ chọn `createPoll`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CreatePollOptions {
    pub question: String,
    pub options: Vec<String>,
    /// ms Unix; `0` = không hết hạn.
    pub expired_time: i64,
    pub allow_multi_choices: bool,
    pub allow_add_new_option: bool,
    pub hide_vote_preview: bool,
    pub is_anonymous: bool,
}

// ------------------------------------------------------------ bảng tin

/// `BoardType` của zca-js.
pub mod board_type {
    pub const NOTE: i64 = 1;
    pub const PINNED_MESSAGE: i64 = 2;
    pub const POLL: i64 = 3;
}

/// Ghi chú / tin ghim (`NoteDetail`, `PinnedMessageDetail`): cùng hình dạng, `params` khác nhau.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct TopicDetail {
    #[serde(deserialize_with = "de_id")]
    pub id: String,
    #[serde(rename = "type", deserialize_with = "de_opt_num")]
    pub kind: Option<i64>,
    #[serde(deserialize_with = "de_opt_num")]
    pub color: Option<i64>,
    pub emoji: Option<String>,
    #[serde(deserialize_with = "de_opt_num")]
    pub start_time: Option<i64>,
    #[serde(deserialize_with = "de_opt_num")]
    pub duration: Option<i64>,
    /// Zalo gửi **chuỗi JSON**; đã parse. Ghi chú: `{title, extra?}`. Tin ghim:
    /// `{senderUid, senderName, client_msg_id, global_msg_id, msg_type, title, thumb?...}`.
    #[serde(deserialize_with = "de_json_value")]
    pub params: Value,
    #[serde(deserialize_with = "de_opt_id")]
    pub creator_id: Option<String>,
    #[serde(deserialize_with = "de_opt_id")]
    pub editor_id: Option<String>,
    #[serde(deserialize_with = "de_opt_num")]
    pub create_time: Option<i64>,
    #[serde(deserialize_with = "de_opt_num")]
    pub edit_time: Option<i64>,
    #[serde(deserialize_with = "de_opt_num")]
    pub repeat: Option<i64>,
}

impl TopicDetail {
    /// Trường chuỗi trong `params` (số cũng nhận).
    pub fn param_str(&self, key: &str) -> Option<String> {
        match self.params.get(key)? {
            Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_owned()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        }
    }
}

/// Chuỗi JSON → `Value` (parse), giữ nguyên nếu đã là object.
fn de_json_value<'de, D: Deserializer<'de>>(d: D) -> Result<Value, D::Error> {
    Ok(parse_json_string(Value::deserialize(d)?))
}

/// Một mục thô của `getListBoard`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RawBoardItem {
    #[serde(deserialize_with = "de_num")]
    pub board_type: i64,
    pub data: Value,
}

/// Mục bảng tin đã phân loại.
#[derive(Debug, Clone, PartialEq)]
pub enum BoardEntry {
    Note(TopicDetail),
    PinnedMessage(TopicDetail),
    Poll(PollDetail),
    /// `boardType` lạ hoặc `data` không đọc được.
    Unknown {
        board_type: i64,
    },
}

impl RawBoardItem {
    pub fn entry(&self) -> BoardEntry {
        let topic = || serde_json::from_value::<TopicDetail>(self.data.clone()).ok();
        let parsed = match self.board_type {
            board_type::NOTE => topic().map(BoardEntry::Note),
            board_type::PINNED_MESSAGE => topic().map(BoardEntry::PinnedMessage),
            board_type::POLL => serde_json::from_value::<PollDetail>(self.data.clone())
                .ok()
                .map(BoardEntry::Poll),
            _ => None,
        };
        parsed.unwrap_or(BoardEntry::Unknown {
            board_type: self.board_type,
        })
    }
}

/// Response `getListBoard` (GET `group_board[0]/api/board/list`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ListBoard {
    #[serde(deserialize_with = "de_null_default")]
    pub items: Vec<RawBoardItem>,
    #[serde(deserialize_with = "de_opt_num")]
    pub count: Option<i64>,
}

// ------------------------------------------------------------ thẻ phân loại

/// Một thẻ phân loại (`LabelData`). Trường lạ được giữ trong `extra` để gửi lại nguyên vẹn khi
/// `updateLabels`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct LabelData {
    #[serde(deserialize_with = "de_num")]
    pub id: i64,
    #[serde(deserialize_with = "de_id")]
    pub text: String,
    #[serde(deserialize_with = "de_id")]
    pub text_key: String,
    /// Hội thoại gắn thẻ. **Đoán** (zca-js không mô tả; live 2026-12-14 tài khoản phụ không có
    /// hội thoại nào được gắn thẻ nên chưa kiểm chứng): 1-1 = `"<uid>"` (hoặc `"u<uid>"`),
    /// nhóm = `"g<gid>"`. Xem protocol-notes 6.7.
    #[serde(deserialize_with = "de_id_vec")]
    pub conversations: Vec<String>,
    /// Màu dạng `"#rrggbb"`.
    #[serde(deserialize_with = "de_id")]
    pub color: String,
    #[serde(deserialize_with = "de_num")]
    pub offset: i64,
    #[serde(deserialize_with = "de_id")]
    pub emoji: String,
    #[serde(deserialize_with = "de_num")]
    pub create_time: i64,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Response `getLabels` / `updateLabels`. `labelData` của Zalo là **chuỗi JSON** (đã parse).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Labels {
    #[serde(deserialize_with = "de_label_data")]
    pub label_data: Vec<LabelData>,
    /// Phiên bản; `updateLabels` phải gửi đúng phiên bản hiện tại.
    #[serde(deserialize_with = "de_num")]
    pub version: i64,
    #[serde(deserialize_with = "de_opt_num")]
    pub last_update_time: Option<i64>,
}

fn de_label_data<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<LabelData>, D::Error> {
    match parse_json_string(Value::deserialize(d)?) {
        Value::Null => Ok(Vec::new()),
        v => serde_json::from_value(v).map_err(serde::de::Error::custom),
    }
}

/// Id hội thoại trong `LabelData.conversations` ↔ id thô + loại.
pub mod label_conv {
    /// `"g<gid>"` → (gid, true); `"u<uid>"` hoặc `"<uid>"` → (uid, false).
    pub fn parse(s: &str) -> (String, bool) {
        if let Some(rest) = s.strip_prefix('g') {
            (rest.to_owned(), true)
        } else if let Some(rest) = s.strip_prefix('u') {
            (rest.to_owned(), false)
        } else {
            (s.to_owned(), false)
        }
    }

    /// Dạng gửi lên: nhóm `"g<gid>"`, 1-1 `"<uid>"`.
    pub fn format(id: &str, is_group: bool) -> String {
        if is_group {
            format!("g{id}")
        } else {
            id.to_owned()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn poll_json() -> Value {
        json!({
            "creator": "1000000000000000001", "question": "Đi ăn gì?",
            "options": [
                {"content": "Phở", "votes": 2, "voted": true, "voters": ["1", 2], "option_id": 11},
                {"content": "Bún", "votes": "0", "voted": false, "voters": [], "option_id": "12"}
            ],
            "joined": true, "closed": false, "poll_id": 777, "allow_multi_choices": false,
            "allow_add_new_option": true, "is_anonymous": false, "poll_type": 0,
            "created_time": 1700000000000u64, "updated_time": 1700000000001u64, "expired_time": 0,
            "is_hide_vote_preview": false, "num_vote": 2
        })
    }

    #[test]
    fn parse_poll_detail() {
        let p: PollDetail = serde_json::from_value(poll_json()).unwrap();
        assert_eq!(p.poll_id, 777);
        assert_eq!(p.question, "Đi ăn gì?");
        assert_eq!(p.options.len(), 2);
        assert_eq!(p.options[0].voters, vec!["1", "2"]);
        assert!(p.options[0].voted);
        assert_eq!(p.options[1].option_id, 12);
        assert_eq!(p.options[1].votes, 0);
        assert!(p.allow_add_new_option);
        assert_eq!(p.num_vote, Some(2));
        assert_eq!(p.group_id, None);
        // Cờ dạng 0/1 cũng nhận.
        let p: PollDetail =
            serde_json::from_value(json!({"poll_id": "5", "closed": 1, "options": null})).unwrap();
        assert!(p.closed);
        assert!(p.options.is_empty());
        let v: VotePollResponse =
            serde_json::from_value(json!({"options": poll_json()["options"].clone()})).unwrap();
        assert_eq!(v.options.len(), 2);
    }

    #[test]
    fn parse_board() {
        let v = json!({"count": 3, "items": [
            {"boardType": 1, "data": {"id": "n1", "type": 0, "color": -16777216, "emoji": "",
                "startTime": -1, "duration": -1, "params": "{\"title\":\"Họp lúc 9h\"}",
                "creatorId": "1", "editorId": "1", "createTime": 1700000000000u64,
                "editTime": 1700000000000u64, "repeat": 0}},
            {"boardType": 2, "data": {"id": "p1", "type": 2, "params":
                "{\"senderUid\":\"2\",\"senderName\":\"B\",\"client_msg_id\":\"100\",\"global_msg_id\":\"200\",\"msg_type\":1,\"title\":\"Nhớ mang áo\"}",
                "creatorId": "2", "createTime": 1700000000002u64}},
            {"boardType": 3, "data": poll_json()},
            {"boardType": 9, "data": {}}
        ]});
        let b: ListBoard = serde_json::from_value(v).unwrap();
        assert_eq!(b.items.len(), 4);
        match b.items[0].entry() {
            BoardEntry::Note(n) => {
                assert_eq!(n.param_str("title").as_deref(), Some("Họp lúc 9h"));
                assert_eq!(n.creator_id.as_deref(), Some("1"));
            }
            other => panic!("{other:?}"),
        }
        match b.items[1].entry() {
            BoardEntry::PinnedMessage(p) => {
                assert_eq!(p.param_str("global_msg_id").as_deref(), Some("200"));
                assert_eq!(p.param_str("msg_type").as_deref(), Some("1"));
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(b.items[2].entry(), BoardEntry::Poll(p) if p.poll_id == 777));
        assert_eq!(b.items[3].entry(), BoardEntry::Unknown { board_type: 9 });
        let empty: ListBoard = serde_json::from_value(json!({"items": null})).unwrap();
        assert!(empty.items.is_empty());
    }

    #[test]
    fn parse_labels_roundtrip_extra_fields() {
        let v = json!({
            "labelData": "[{\"id\":1,\"text\":\"Khách hàng\",\"textKey\":\"customer\",\"conversations\":[\"g500\",\"100\"],\"color\":\"#FF6905\",\"offset\":0,\"emoji\":\"\",\"createTime\":1700000000000,\"isPinned\":false}]",
            "version": 3, "lastUpdateTime": 1700000000001u64
        });
        let l: Labels = serde_json::from_value(v).unwrap();
        assert_eq!(l.version, 3);
        assert_eq!(l.label_data.len(), 1);
        let d = &l.label_data[0];
        assert_eq!(d.text, "Khách hàng");
        assert_eq!(d.conversations, vec!["g500", "100"]);
        assert_eq!(d.extra.get("isPinned"), Some(&Value::Bool(false)));
        // Gửi lại giữ trường lạ.
        let out = serde_json::to_value(d).unwrap();
        assert_eq!(out["isPinned"], Value::Bool(false));
        assert_eq!(out["textKey"], "customer");
        let empty: Labels =
            serde_json::from_value(json!({"labelData": "[]", "version": 0})).unwrap();
        assert!(empty.label_data.is_empty());
    }

    #[test]
    fn label_conversation_ids() {
        assert_eq!(label_conv::parse("g500"), ("500".to_owned(), true));
        assert_eq!(label_conv::parse("u100"), ("100".to_owned(), false));
        assert_eq!(label_conv::parse("100"), ("100".to_owned(), false));
        assert_eq!(label_conv::format("500", true), "g500");
        assert_eq!(label_conv::format("100", false), "100");
    }
}
