//! Kiểu dữ liệu thô của Zalo (serde). Trường không chắc chắn để `Option`/`default`.
//!
//! File con: `message` (tin nhắn, dùng chung cho API và listener), `event` (sự kiện WS),
//! `friend`, `group`, `misc`, `board` (bình chọn, bảng tin, thẻ phân loại), `conv` (Phase 6.7: cờ
//! hội thoại, tin nhắn nhanh, link, lời mời nhóm, nhắc hẹn) — kiểu của từng nhóm API.

pub mod board;
pub mod conv;
pub mod event;
pub mod friend;
pub mod group;
pub mod message;
pub mod misc;

pub use message::*;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

/// Loại hội thoại (`ThreadType` của zca-js).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ThreadType {
    User = 0,
    Group = 1,
}

/// ID lúc là chuỗi, lúc là số → luôn `String`.
pub fn de_id<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::String(s) => s,
        Value::Number(n) => n.to_string(),
        Value::Null => String::new(),
        other => other.to_string(),
    })
}

/// Như [`de_id`] nhưng `null`/chuỗi rỗng → `None`.
pub fn de_opt_id<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let s = de_id(d)?;
    Ok((!s.is_empty()).then_some(s))
}

/// Chuỗi chứa JSON → parse; không parse được thì giữ nguyên chuỗi.
pub fn parse_json_string(v: Value) -> Value {
    match v {
        Value::String(s) => serde_json::from_str(&s).unwrap_or(Value::String(s)),
        v => v,
    }
}

/// Hồ sơ người dùng (`fetchAccountInfo`, `getUserInfo`...).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Profile {
    #[serde(deserialize_with = "de_id")]
    pub user_id: String,
    pub username: Option<String>,
    pub display_name: String,
    pub zalo_name: Option<String>,
    pub avatar: Option<String>,
    pub cover: Option<String>,
    pub phone_number: Option<String>,
    pub gender: Option<i64>,
    pub status: Option<String>,
}
