//! Kiểu dữ liệu danh bạ: `getAllFriends`, `getUserInfo`, `findUser`, `getFriendOnlines`,
//! `lastOnline` (`docs/protocol-notes.md` mục 6.2).
//!
//! Ngoài ra có vài hàm deserialize "dễ tính" dùng chung cho `group`/`misc`: Zalo hay trả số
//! dạng chuỗi, cờ dạng `bool` lẫn `0/1`, mảng/map là `null`.

use std::collections::HashMap;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use super::de_id;

// ------------------------------------------------------------ deserialize dễ tính

/// Số nguyên từ số / chuỗi số / bool (`true` → 1). `null` hoặc kiểu lạ → `None`.
pub fn de_opt_num<'de, D: Deserializer<'de>>(d: D) -> Result<Option<i64>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Value::String(s) => s.trim().parse().ok(),
        Value::Bool(b) => Some(b as i64),
        _ => None,
    })
}

/// Như [`de_opt_num`] nhưng thiếu/`null` → `0`.
pub fn de_num<'de, D: Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
    Ok(de_opt_num(d)?.unwrap_or_default())
}

/// Bool từ `true/false`, số (khác 0 là `true`) hoặc chuỗi `"1"`/`"true"`.
pub fn de_opt_bool<'de, D: Deserializer<'de>>(d: D) -> Result<Option<bool>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Bool(b) => Some(b),
        Value::Number(n) => n.as_f64().map(|f| f != 0.0),
        Value::String(s) => match s.as_str() {
            "1" | "true" => Some(true),
            "0" | "false" => Some(false),
            _ => None,
        },
        _ => None,
    })
}

/// Như [`de_opt_bool`] nhưng thiếu/`null`/lạ → `false`.
pub fn de_bool<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(de_opt_bool(d)?.unwrap_or_default())
}

/// `null` → giá trị mặc định (mảng rỗng, map rỗng...).
pub fn de_null_default<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

/// Mảng ID (chuỗi hoặc số) → `Vec<String>`; `null` → rỗng.
pub fn de_id_vec<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    let items: Option<Vec<Value>> = Option::deserialize(d)?;
    Ok(items
        .unwrap_or_default()
        .into_iter()
        .filter_map(|v| match v {
            Value::String(s) => Some(s),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        })
        .collect())
}

// ------------------------------------------------------------ kiểu chung

/// Kích thước avatar (`AvatarSize` của zca-js).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AvatarSize {
    #[default]
    Small = 120,
    /// zca-js ghi chú: thử nghiệm.
    Medium = 160,
    Large = 240,
}

impl AvatarSize {
    pub fn px(self) -> u32 {
        self as u32
    }
}

/// Người dùng đầy đủ (`User` của zca-js) — `getAllFriends`, `getUserInfo`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct User {
    #[serde(deserialize_with = "de_id")]
    pub user_id: String,
    pub username: Option<String>,
    #[serde(deserialize_with = "de_id")]
    pub display_name: String,
    pub zalo_name: Option<String>,
    pub avatar: Option<String>,
    pub bgavatar: Option<String>,
    pub cover: Option<String>,
    /// 0 = nam, 1 = nữ.
    #[serde(deserialize_with = "de_opt_num")]
    pub gender: Option<i64>,
    #[serde(deserialize_with = "de_opt_num")]
    pub dob: Option<i64>,
    pub sdob: Option<String>,
    pub status: Option<String>,
    pub phone_number: Option<String>,
    #[serde(deserialize_with = "de_opt_num")]
    pub is_fr: Option<i64>,
    #[serde(deserialize_with = "de_opt_num")]
    pub is_blocked: Option<i64>,
    #[serde(deserialize_with = "de_opt_num")]
    pub last_action_time: Option<i64>,
    #[serde(deserialize_with = "de_opt_num")]
    pub last_update_time: Option<i64>,
    #[serde(deserialize_with = "de_opt_num")]
    pub is_active: Option<i64>,
    #[serde(deserialize_with = "de_opt_num")]
    pub key: Option<i64>,
    #[serde(rename = "type", deserialize_with = "de_opt_num")]
    pub kind: Option<i64>,
    #[serde(rename = "isActivePC", deserialize_with = "de_opt_num")]
    pub is_active_pc: Option<i64>,
    #[serde(deserialize_with = "de_opt_num")]
    pub is_active_web: Option<i64>,
    #[serde(deserialize_with = "de_opt_num")]
    pub is_valid: Option<i64>,
    pub user_key: Option<String>,
    #[serde(deserialize_with = "de_opt_num")]
    pub account_status: Option<i64>,
    pub oa_info: Option<Value>,
    #[serde(rename = "user_mode", deserialize_with = "de_opt_num")]
    pub user_mode: Option<i64>,
    #[serde(deserialize_with = "super::de_opt_id")]
    pub global_id: Option<String>,
    pub biz_pkg: Option<Value>,
    #[serde(deserialize_with = "de_opt_num")]
    pub created_ts: Option<i64>,
    #[serde(rename = "oa_status")]
    pub oa_status: Option<Value>,
}

/// Hồ sơ rút gọn (`UserBasic`) — `findUser`. Tên trường trộn snake/camel như Zalo trả.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UserBasic {
    #[serde(deserialize_with = "de_id")]
    pub uid: String,
    pub zalo_name: Option<String>,
    pub display_name: Option<String>,
    pub avatar: Option<String>,
    pub cover: Option<String>,
    pub status: Option<String>,
    #[serde(deserialize_with = "de_opt_num")]
    pub gender: Option<i64>,
    #[serde(deserialize_with = "de_opt_num")]
    pub dob: Option<i64>,
    pub sdob: Option<String>,
    #[serde(rename = "globalId", deserialize_with = "super::de_opt_id")]
    pub global_id: Option<String>,
    #[serde(rename = "bizPkg")]
    pub biz_pkg: Option<Value>,
}

/// Một mục trong `unchanged_profiles` (`Partial<UnchangedProfileInfo>`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UnchangedProfile {
    #[serde(rename = "oa_status")]
    pub oa_status: Option<Value>,
    #[serde(deserialize_with = "de_opt_num")]
    pub is_fr: Option<i64>,
    /// zca-js khai báo `boolean`, có nơi trả `0/1` → nhận cả hai.
    #[serde(deserialize_with = "de_opt_bool")]
    pub is_blocked: Option<bool>,
    #[serde(deserialize_with = "de_opt_num")]
    pub last_action_time: Option<i64>,
}

/// Response `getUserInfo`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UserInfoResponse {
    #[serde(deserialize_with = "de_null_default")]
    pub changed_profiles: HashMap<String, User>,
    #[serde(deserialize_with = "de_null_default")]
    pub unchanged_profiles: HashMap<String, UnchangedProfile>,
    #[serde(deserialize_with = "de_opt_num")]
    pub phonebook_version: Option<i64>,
}

impl UserInfoResponse {
    /// Hồ sơ của `uid` trong `changed_profiles`. Key có thể là `uid` hoặc `uid_0` (chưa rõ,
    /// xem protocol-notes mục 8.14) → thử cả hai.
    pub fn profile(&self, uid: &str) -> Option<&User> {
        let bare = uid.split('_').next().unwrap_or(uid);
        self.changed_profiles
            .get(uid)
            .or_else(|| self.changed_profiles.get(bare))
            .or_else(|| self.changed_profiles.get(&format!("{bare}_0")))
    }
}

/// Response `getFriendOnlines`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FriendOnlines {
    #[serde(deserialize_with = "de_null_default")]
    pub predefine: Vec<String>,
    pub owner_status: Option<String>,
    #[serde(deserialize_with = "de_null_default")]
    pub onlines: Vec<FriendOnline>,
}

/// Một bạn đang online.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FriendOnline {
    #[serde(deserialize_with = "de_id")]
    pub user_id: String,
    /// Zalo gửi chuỗi JSON `{"status": "..."}`; zca-js lấy `.status` bên trong.
    #[serde(deserialize_with = "de_online_status")]
    pub status: String,
}

/// `status` của `getFriendOnlines`: chuỗi JSON có `.status` là chuỗi → lấy giá trị đó,
/// ngược lại giữ nguyên chuỗi gốc.
fn de_online_status<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let raw = de_id(d)?;
    let inner = serde_json::from_str::<Value>(&raw)
        .ok()
        .and_then(|v| v.get("status").and_then(Value::as_str).map(str::to_owned));
    Ok(inner.unwrap_or(raw))
}

/// Response `lastOnline`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LastOnline {
    pub settings: LastOnlineSettings,
    /// Thời điểm online gần nhất (ms; 0/thiếu nếu người đó ẩn trạng thái).
    #[serde(deserialize_with = "de_opt_num")]
    pub last_online: Option<i64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LastOnlineSettings {
    #[serde(deserialize_with = "de_opt_bool")]
    pub show_online_status: Option<bool>,
}

// ------------------------------------------------------------ lời mời kết bạn

/// `recommType` của một mục gợi ý là **lời mời kết bạn đã nhận**
/// (`FriendRecommendationsType.ReceivedFriendRequest` của zca-js).
pub const RECOMM_TYPE_RECEIVED_REQUEST: i64 = 2;

/// Response `getFriendRecommendations` (`recommendsv2/list`): gợi ý kết bạn **và** lời mời đã
/// nhận, phân biệt bằng `dataInfo.recommType`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FriendRecommendations {
    #[serde(deserialize_with = "de_opt_num")]
    pub expired_duration: Option<i64>,
    #[serde(deserialize_with = "de_null_default")]
    pub recomm_items: Vec<RecommItem>,
}

impl FriendRecommendations {
    /// Chỉ các lời mời kết bạn đã nhận (bỏ gợi ý "có thể bạn biết").
    pub fn received_requests(&self) -> impl Iterator<Item = &RecommDataInfo> {
        self.recomm_items.iter().map(|i| &i.data_info).filter(|d| {
            d.recomm_type == Some(RECOMM_TYPE_RECEIVED_REQUEST) && !d.user_id.is_empty()
        })
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RecommItem {
    #[serde(deserialize_with = "de_opt_num")]
    pub recomm_item_type: Option<i64>,
    pub data_info: RecommDataInfo,
}

/// Người trong một mục gợi ý / lời mời.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RecommDataInfo {
    #[serde(deserialize_with = "de_id")]
    pub user_id: String,
    pub zalo_name: Option<String>,
    pub display_name: Option<String>,
    pub avatar: Option<String>,
    pub phone_number: Option<String>,
    pub status: Option<String>,
    #[serde(deserialize_with = "de_opt_num")]
    pub gender: Option<i64>,
    #[serde(rename = "type", deserialize_with = "de_opt_num")]
    pub kind: Option<i64>,
    /// [`RECOMM_TYPE_RECEIVED_REQUEST`] = lời mời đã nhận; `1` = gợi ý kết bạn.
    #[serde(deserialize_with = "de_opt_num")]
    pub recomm_type: Option<i64>,
    #[serde(deserialize_with = "de_opt_num")]
    pub recomm_src: Option<i64>,
    /// Thời điểm (Zalo không ghi đơn vị; thường là ms).
    #[serde(deserialize_with = "de_opt_num")]
    pub recomm_time: Option<i64>,
    pub recomm_info: Option<RecommInfo>,
    #[serde(deserialize_with = "de_opt_bool")]
    pub is_seen_friend_req: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RecommInfo {
    #[serde(deserialize_with = "de_opt_num")]
    pub suggest_way: Option<i64>,
    #[serde(deserialize_with = "de_opt_num")]
    pub source: Option<i64>,
    /// Lời nhắn kèm lời mời.
    pub message: Option<String>,
    pub custom_text: Option<String>,
}

/// Một lời mời kết bạn **mình đã gửi** (`getSentFriendRequest`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SentFriendRequest {
    #[serde(deserialize_with = "de_id")]
    pub user_id: String,
    pub zalo_name: Option<String>,
    pub display_name: Option<String>,
    pub avatar: Option<String>,
    #[serde(deserialize_with = "super::de_opt_id")]
    pub global_id: Option<String>,
    pub f_req_info: Option<SentFriendRequestInfo>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SentFriendRequestInfo {
    pub message: Option<String>,
    #[serde(deserialize_with = "de_opt_num")]
    pub src: Option<i64>,
    #[serde(deserialize_with = "de_opt_num")]
    pub time: Option<i64>,
}

/// Response `getSentFriendRequest`: `uid → lời mời`.
pub type SentFriendRequests = HashMap<String, SentFriendRequest>;

// ------------------------------------------------------------ Phase 6.5: tên gợi nhớ, nhóm chung

/// Một tên gợi nhớ (`getAliasList`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct AliasItem {
    #[serde(deserialize_with = "de_id")]
    pub user_id: String,
    #[serde(deserialize_with = "de_id")]
    pub alias: String,
}

/// Response `getAliasList` (GET `alias[0]/api/alias/list`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AliasList {
    #[serde(deserialize_with = "de_null_default")]
    pub items: Vec<AliasItem>,
    #[serde(deserialize_with = "super::de_opt_id")]
    pub update_time: Option<String>,
}

/// Response `getRelatedFriendGroup`: `uid bạn → [id nhóm chung]`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RelatedFriendGroups {
    #[serde(deserialize_with = "de_related_map")]
    pub group_relateds: HashMap<String, Vec<String>>,
}

/// `{uid: [gid...]}`; id nhóm là chuỗi hoặc số, `null` → rỗng.
fn de_related_map<'de, D: Deserializer<'de>>(
    d: D,
) -> Result<HashMap<String, Vec<String>>, D::Error> {
    let m: Option<HashMap<String, Value>> = Option::deserialize(d)?;
    Ok(m.unwrap_or_default()
        .into_iter()
        .map(|(k, v)| {
            let ids = match v {
                Value::Array(items) => items
                    .into_iter()
                    .filter_map(|v| match v {
                        Value::String(s) if !s.is_empty() => Some(s),
                        Value::Number(n) => Some(n.to_string()),
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            };
            (k, ids)
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_friend_recommendations() {
        let v = json!({
            "expiredDuration": 3600,
            "collapseMsgListConfig": {"collapseId": 1, "collapseXItem": 2, "collapseYItem": 3},
            "recommItems": [
                {"recommItemType": 1, "dataInfo": {
                    "userId": "1000000000000000005", "zaloName": "E", "displayName": "Bạn E",
                    "avatar": "", "recommType": 2, "recommTime": 1700000000000u64,
                    "recommInfo": {"suggestWay": 0, "source": 1, "message": "Chào bạn", "customText": null},
                    "isSeenFriendReq": false
                }},
                {"recommItemType": 1, "dataInfo": {
                    "userId": 1000000000000000006u64, "displayName": "Gợi ý", "recommType": "1"
                }}
            ]
        });
        let r: FriendRecommendations = serde_json::from_value(v).unwrap();
        assert_eq!(r.recomm_items.len(), 2);
        let req: Vec<_> = r.received_requests().collect();
        assert_eq!(req.len(), 1);
        assert_eq!(req[0].user_id, "1000000000000000005");
        assert_eq!(req[0].recomm_time, Some(1_700_000_000_000));
        assert_eq!(
            req[0].recomm_info.as_ref().unwrap().message.as_deref(),
            Some("Chào bạn")
        );
        assert_eq!(r.recomm_items[1].data_info.user_id, "1000000000000000006");
        let empty: FriendRecommendations =
            serde_json::from_value(json!({"recommItems": null})).unwrap();
        assert_eq!(empty.received_requests().count(), 0);
    }

    #[test]
    fn parse_sent_friend_requests() {
        let v = json!({
            "1000000000000000007": {
                "userId": "1000000000000000007", "zaloName": "G", "displayName": "Bạn G",
                "avatar": "", "globalId": "G7", "bizPkg": {"pkgId": 0},
                "fReqInfo": {"message": "Xin chào", "src": 30, "time": 1700000000}
            }
        });
        let r: SentFriendRequests = serde_json::from_value(v).unwrap();
        let g = &r["1000000000000000007"];
        assert_eq!(g.user_id, "1000000000000000007");
        assert_eq!(g.f_req_info.as_ref().unwrap().src, Some(30));
    }

    #[test]
    fn parse_all_friends() {
        let v = json!([
            {
                "userId": "1000000000000000001", "username": "", "displayName": "Bạn A",
                "zaloName": "A", "avatar": "https://example.invalid/a.jpg", "bgavatar": "",
                "cover": null, "gender": 0, "dob": 0, "sdob": "", "status": "",
                "phoneNumber": "", "isFr": 1, "isBlocked": 0, "lastActionTime": 1700000000000u64,
                "lastUpdateTime": 1700000000, "isActive": 1, "key": 0, "type": 1,
                "isActivePC": 0, "isActiveWeb": 1, "isValid": 1, "userKey": "k",
                "accountStatus": 0, "oaInfo": null, "user_mode": 0, "globalId": "G1",
                "bizPkg": {"pkgId": 0}, "createdTs": 0, "oa_status": null, "lạ": true
            },
            { "userId": 1000000000000000002u64, "displayName": "Bạn B", "isFr": "1" }
        ]);
        let users: Vec<User> = serde_json::from_value(v).unwrap();
        assert_eq!(users.len(), 2);
        assert_eq!(users[0].user_id, "1000000000000000001");
        assert_eq!(users[0].kind, Some(1));
        assert_eq!(users[0].is_active_pc, Some(0));
        assert_eq!(users[0].global_id.as_deref(), Some("G1"));
        assert_eq!(users[1].user_id, "1000000000000000002");
        assert_eq!(users[1].is_fr, Some(1));
        assert!(users[1].avatar.is_none());
    }

    #[test]
    fn parse_user_info() {
        let v = json!({
            "changed_profiles": {
                "111_0": { "userId": "111", "displayName": "Tôi", "zaloName": "Tôi" }
            },
            "unchanged_profiles": {
                "222": { "isFr": 1, "isBlocked": false, "lastActionTime": 5, "oa_status": {"blocked": 0} },
                "333": { "isBlocked": 1 }
            },
            "phonebook_version": 1700000000
        });
        let r: UserInfoResponse = serde_json::from_value(v).unwrap();
        assert_eq!(r.profile("111").unwrap().display_name, "Tôi");
        assert_eq!(r.profile("111_0").unwrap().user_id, "111");
        assert!(r.profile("999").is_none());
        assert_eq!(r.unchanged_profiles["222"].is_blocked, Some(false));
        assert_eq!(r.unchanged_profiles["333"].is_blocked, Some(true));
        assert_eq!(r.phonebook_version, Some(1700000000));

        let empty: UserInfoResponse =
            serde_json::from_value(json!({"changed_profiles": null})).unwrap();
        assert!(empty.changed_profiles.is_empty());
    }

    #[test]
    fn parse_find_user() {
        let v = json!({
            "avatar": "https://example.invalid/b.jpg", "cover": "", "status": "",
            "gender": 1, "dob": 0, "sdob": "01/01", "globalId": "G2",
            "bizPkg": {"label": null, "pkgId": 0},
            "uid": "1000000000000000003", "zalo_name": "C", "display_name": "Bạn C"
        });
        let u: UserBasic = serde_json::from_value(v).unwrap();
        assert_eq!(u.uid, "1000000000000000003");
        assert_eq!(u.display_name.as_deref(), Some("Bạn C"));
        assert_eq!(u.zalo_name.as_deref(), Some("C"));
        assert_eq!(u.global_id.as_deref(), Some("G2"));
        assert_eq!(u.gender, Some(1));
    }

    #[test]
    fn parse_friend_onlines_nested_status() {
        let v = json!({
            "predefine": ["Đang bận"],
            "ownerStatus": "",
            "onlines": [
                { "userId": "1", "status": "{\"status\":\"Đang rảnh\"}" },
                { "userId": 2, "status": "không phải JSON" },
                { "userId": "3", "status": "{\"khac\":1}" }
            ]
        });
        let r: FriendOnlines = serde_json::from_value(v).unwrap();
        assert_eq!(r.predefine, vec!["Đang bận"]);
        assert_eq!(r.onlines.len(), 3);
        assert_eq!(r.onlines[0].status, "Đang rảnh");
        assert_eq!(r.onlines[1].user_id, "2");
        assert_eq!(r.onlines[1].status, "không phải JSON");
        assert_eq!(r.onlines[2].status, "{\"khac\":1}");

        let empty: FriendOnlines = serde_json::from_value(json!({"onlines": null})).unwrap();
        assert!(empty.onlines.is_empty());
    }

    #[test]
    fn parse_last_online() {
        let v =
            json!({ "settings": { "show_online_status": true }, "lastOnline": 1700000000000u64 });
        let r: LastOnline = serde_json::from_value(v).unwrap();
        assert_eq!(r.settings.show_online_status, Some(true));
        assert_eq!(r.last_online, Some(1700000000000));

        let r: LastOnline =
            serde_json::from_value(json!({ "settings": { "show_online_status": 0 } })).unwrap();
        assert_eq!(r.settings.show_online_status, Some(false));
        assert_eq!(r.last_online, None);
    }

    #[test]
    fn lenient_helpers() {
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct T {
            #[serde(deserialize_with = "de_num")]
            n: i64,
            #[serde(deserialize_with = "de_id_vec")]
            ids: Vec<String>,
        }
        let t: T = serde_json::from_value(json!({"n": "42", "ids": [1, "2", null]})).unwrap();
        assert_eq!(t.n, 42);
        assert_eq!(t.ids, vec!["1", "2"]);
        let t: T = serde_json::from_value(json!({"n": null, "ids": null})).unwrap();
        assert_eq!(t.n, 0);
        assert!(t.ids.is_empty());
    }
    #[test]
    fn parse_alias_list_and_related_groups() {
        let v = json!({"items": [{"userId": "1000000000000000001", "alias": "Anh Hai"},
                                 {"userId": 1000000000000000002u64, "alias": ""}],
                       "updateTime": "1700000000000"});
        let r: AliasList = serde_json::from_value(v).unwrap();
        assert_eq!(r.items.len(), 2);
        assert_eq!(r.items[0].alias, "Anh Hai");
        assert_eq!(r.items[1].user_id, "1000000000000000002");
        assert_eq!(r.update_time.as_deref(), Some("1700000000000"));
        let r: AliasList = serde_json::from_value(json!({"items": null})).unwrap();
        assert!(r.items.is_empty());

        let v = json!({"groupRelateds": {"1000000000000000001": ["5000000000000000001", 5000000000000000002u64],
                                          "1000000000000000003": null}});
        let r: RelatedFriendGroups = serde_json::from_value(v).unwrap();
        assert_eq!(
            r.group_relateds["1000000000000000001"],
            vec!["5000000000000000001", "5000000000000000002"]
        );
        assert!(r.group_relateds["1000000000000000003"].is_empty());
    }
}
