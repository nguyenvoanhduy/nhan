//! Kiểu dữ liệu thô của Zalo (serde). Trường không chắc chắn để `Option`/`default`.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

/// ID lúc là chuỗi, lúc là số → luôn `String`.
pub fn de_id<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::String(s) => s,
        Value::Number(n) => n.to_string(),
        Value::Null => String::new(),
        other => other.to_string(),
    })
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
