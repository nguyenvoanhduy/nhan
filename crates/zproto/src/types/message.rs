//! Tin nhắn thô (`TMessage` / `TGroupMessage` của zca-js, `docs/protocol-notes.md` mục 5.5).
//! Dùng chung cho listener (cmd 501/521/510/511) và API lịch sử (`getCloudMessage`...).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::{ThreadType, de_id, de_opt_id, parse_json_string};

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
    /// Các trường khác (Phase 6.7 tìm kiểu chữ / mức độ / album ở đây — xem
    /// [`RawMessage::text_styles`]).
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Một đoạn kiểu chữ thô (`{start, len, st}` trong `textProperties.styles`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct RawStyle {
    pub start: i64,
    pub len: i64,
    pub st: String,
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

    /// Nơi có thể chứa thuộc tính phụ của tin: các trường lạ ở gốc, `content` (object) và
    /// `propertyExt`.
    fn prop_sources(&self) -> [Value; 3] {
        [
            Value::Object(self.extra.clone()),
            if self.content.is_object() {
                self.content.clone()
            } else {
                Value::Null
            },
            self.property_ext.clone().unwrap_or(Value::Null),
        ]
    }

    /// Kiểu chữ của tin nhận. **Đoán** (zca-js chỉ mô tả phía gửi: `textProperties =
    /// JSON{"styles":[{start,len,st}],"ver":0}`): tìm khoá `textProperties` (hoặc mảng `styles`
    /// có phần tử `st`) ở gốc tin, trong `content` (kể cả `params` dạng chuỗi JSON) và
    /// `propertyExt` (kể cả `ext` dạng chuỗi JSON), sâu tối đa 3 tầng.
    pub fn text_styles(&self) -> Vec<RawStyle> {
        for src in self.prop_sources() {
            if let Some(tp) = deep_find(&src, &["textProperties", "text_properties"], 3) {
                let styles = tp.get("styles").cloned().map(parse_json_string);
                if let Some(list) = styles.as_ref().and_then(parse_styles) {
                    return list;
                }
            }
            if let Some(list) = deep_find(&src, &["styles"], 3)
                .as_ref()
                .and_then(parse_styles)
            {
                return list;
            }
        }
        Vec::new()
    }

    /// Mức độ tin: 0 thường, 1 quan trọng, 2 khẩn cấp. **Đoán**: khoá `urgency` (gửi đi nằm trong
    /// `metaData`) ở gốc tin / `content` / `propertyExt`.
    pub fn urgency_level(&self) -> i64 {
        self.prop_sources()
            .iter()
            .find_map(|src| deep_find(src, &["urgency"], 3))
            .and_then(|v| match v {
                Value::Number(n) => n.as_i64(),
                Value::String(s) => s.trim().parse().ok(),
                _ => None,
            })
            .filter(|u| (1..=2).contains(u))
            .unwrap_or(0)
    }

    /// Id album (`groupLayoutId`) của tin ảnh. **Đoán**: gửi đi nằm ở `groupLayoutId` và
    /// `extMsgProp = "{\"groupMediaMsg\":{\"groupLayoutId\":..}}"`; tìm khoá này ở gốc tin,
    /// `content` (kể cả `params`) và `propertyExt`, sâu tối đa 4 tầng.
    pub fn group_layout_id(&self) -> Option<String> {
        self.prop_sources()
            .iter()
            .find_map(|src| deep_find(src, &["groupLayoutId", "group_layout_id"], 4))
            .and_then(|v| match v {
                Value::String(s) if !s.trim().is_empty() && s != "0" => Some(s),
                Value::Number(n) if n.as_i64() != Some(0) => Some(n.to_string()),
                _ => None,
            })
    }
}

/// Mảng `[{start, len, st}]` hợp lệ (ít nhất một phần tử có `st`).
fn parse_styles(v: &Value) -> Option<Vec<RawStyle>> {
    let arr = v.as_array()?;
    let out: Vec<RawStyle> = arr
        .iter()
        .filter(|x| x.get("st").is_some())
        .filter_map(|x| serde_json::from_value(x.clone()).ok())
        .collect();
    (!out.is_empty() || arr.is_empty()).then_some(out)
}

/// Giá trị của khoá đầu tiên trong `keys` tìm thấy trong `v` (đi sâu vào object / mảng / chuỗi
/// JSON lồng, tối đa `depth` tầng). Giá trị dạng chuỗi JSON được parse sẵn.
pub fn deep_find(v: &Value, keys: &[&str], depth: u8) -> Option<Value> {
    match v {
        Value::Object(m) => keys
            .iter()
            .find_map(|k| m.get(*k))
            .filter(|x| !x.is_null())
            .map(|x| parse_json_string(x.clone()))
            .or_else(|| {
                (depth > 0)
                    .then(|| m.values().find_map(|x| deep_find(x, keys, depth - 1)))
                    .flatten()
            }),
        Value::Array(items) if depth > 0 => {
            items.iter().find_map(|x| deep_find(x, keys, depth - 1))
        }
        Value::String(s) if depth > 0 && s.trim_start().starts_with(['{', '[']) => {
            deep_find(&parse_json_string(v.clone()), keys, depth - 1)
        }
        _ => None,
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
    fn styles_urgency_layout_guesses() {
        // Gốc tin: textProperties (chuỗi JSON) + metaData.urgency.
        let m: RawMessage = serde_json::from_value(json!({
            "msgId": "1", "msgType": "webchat", "content": "Xin chào bạn",
            "textProperties": r#"{"styles":[{"start":0,"len":3,"st":"b"},{"start":4,"len":4,"st":"c_db342e"}],"ver":0}"#,
            "metaData": {"urgency": 2}
        }))
        .unwrap();
        assert_eq!(
            m.text_styles(),
            vec![
                RawStyle {
                    start: 0,
                    len: 3,
                    st: "b".into()
                },
                RawStyle {
                    start: 4,
                    len: 4,
                    st: "c_db342e".into()
                }
            ]
        );
        assert_eq!(m.urgency_level(), 2);
        assert!(m.group_layout_id().is_none());

        // Ảnh album: extMsgProp chuỗi JSON lồng.
        let p: RawMessage = serde_json::from_value(json!({
            "msgId": "2", "msgType": "chat.photo",
            "content": {"href": "h", "params": r#"{"width":10}"#},
            "extMsgProp": r#"{"groupMediaMsg":{"groupLayoutId":"1700000000000"}}"#
        }))
        .unwrap();
        assert_eq!(p.group_layout_id().as_deref(), Some("1700000000000"));
        assert!(p.text_styles().is_empty());
        assert_eq!(p.urgency_level(), 0);

        // groupLayoutId trong content.params.
        let q: RawMessage = serde_json::from_value(json!({
            "msgId": "3", "msgType": "chat.photo",
            "content": {"href": "h", "params": r#"{"groupLayoutId":123,"idInGroup":1}"#}
        }))
        .unwrap();
        assert_eq!(q.group_layout_id().as_deref(), Some("123"));

        // Kiểu chữ trong propertyExt.ext.
        let r: RawMessage = serde_json::from_value(json!({
            "msgId": "4", "msgType": "webchat", "content": "abc",
            "propertyExt": {"color": 0, "ext": r#"{"styles":[{"start":0,"len":1,"st":"i"}]}"#}
        }))
        .unwrap();
        assert_eq!(r.text_styles().len(), 1);

        // Round-trip giữ trường lạ.
        let v = serde_json::to_value(&m).unwrap();
        assert!(v.get("textProperties").is_some());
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
