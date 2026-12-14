//! Kiểu dữ liệu nhóm: `getAllGroups`, `getGroupInfo`, `createGroup`, `addUserToGroup`,
//! `removeUserFromGroup`, `changeGroupName`, `leaveGroup` (`docs/protocol-notes.md` mục 6.3).

use std::collections::HashMap;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use super::de_id;
use super::friend::{de_id_vec, de_null_default, de_num, de_opt_num};

/// Map `id → phiên bản` mà giá trị lúc là chuỗi, lúc là số → luôn `String`.
fn de_id_map<'de, D: Deserializer<'de>>(d: D) -> Result<HashMap<String, String>, D::Error> {
    let m: Option<HashMap<String, Value>> = Option::deserialize(d)?;
    Ok(m.unwrap_or_default()
        .into_iter()
        .map(|(k, v)| {
            let v = match v {
                Value::String(s) => s,
                Value::Null => String::new(),
                other => other.to_string(),
            };
            (k, v)
        })
        .collect())
}

/// Response `getAllGroups`: ID mọi nhóm mình tham gia kèm phiên bản.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AllGroups {
    #[serde(deserialize_with = "de_id")]
    pub version: String,
    #[serde(deserialize_with = "de_id_map")]
    pub grid_ver_map: HashMap<String, String>,
}

impl AllGroups {
    /// Danh sách ID nhóm (thứ tự không xác định).
    pub fn group_ids(&self) -> Vec<String> {
        self.grid_ver_map.keys().cloned().collect()
    }
}

/// Cài đặt nhóm (`GroupSetting`), các cờ `0/1`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GroupSetting {
    #[serde(deserialize_with = "de_num")]
    pub block_name: i64,
    #[serde(deserialize_with = "de_num")]
    pub sign_admin_msg: i64,
    #[serde(deserialize_with = "de_num")]
    pub add_member_only: i64,
    #[serde(deserialize_with = "de_num")]
    pub set_topic_only: i64,
    #[serde(deserialize_with = "de_num")]
    pub enable_msg_history: i64,
    #[serde(deserialize_with = "de_num")]
    pub join_appr: i64,
    #[serde(deserialize_with = "de_num")]
    pub lock_create_post: i64,
    #[serde(deserialize_with = "de_num")]
    pub lock_create_poll: i64,
    #[serde(deserialize_with = "de_num")]
    pub lock_send_msg: i64,
    #[serde(deserialize_with = "de_num")]
    pub lock_view_member: i64,
    #[serde(deserialize_with = "de_num")]
    pub bann_feature: i64,
    #[serde(deserialize_with = "de_num")]
    pub dirty_media: i64,
    #[serde(deserialize_with = "de_num")]
    pub ban_duration: i64,
}

/// Thành viên kèm hồ sơ rút gọn trong `currentMems`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GroupCurrentMem {
    #[serde(deserialize_with = "de_id")]
    pub id: String,
    pub d_name: Option<String>,
    pub zalo_name: Option<String>,
    pub avatar: Option<String>,
    #[serde(rename = "avatar_25")]
    pub avatar_25: Option<String>,
    #[serde(deserialize_with = "de_opt_num")]
    pub account_status: Option<i64>,
    #[serde(rename = "type", deserialize_with = "de_opt_num")]
    pub kind: Option<i64>,
}

/// Yêu cầu tham gia đang chờ duyệt.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GroupPendingApprove {
    #[serde(deserialize_with = "de_opt_num")]
    pub time: Option<i64>,
    #[serde(deserialize_with = "de_id_vec")]
    pub uids: Vec<String>,
}

/// Thông tin nhóm (`GroupInfo` + `memVerList`, `pendingApprove`) — `getGroupInfo`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GroupInfo {
    #[serde(deserialize_with = "de_id")]
    pub group_id: String,
    #[serde(deserialize_with = "de_id")]
    pub name: String,
    pub desc: Option<String>,
    /// 1 = nhóm, 2 = cộng đồng.
    #[serde(rename = "type", deserialize_with = "de_opt_num")]
    pub kind: Option<i64>,
    #[serde(deserialize_with = "super::de_opt_id")]
    pub creator_id: Option<String>,
    #[serde(deserialize_with = "super::de_opt_id")]
    pub version: Option<String>,
    pub avt: Option<String>,
    pub full_avt: Option<String>,
    #[serde(deserialize_with = "de_id_vec")]
    pub member_ids: Vec<String>,
    #[serde(deserialize_with = "de_id_vec")]
    pub admin_ids: Vec<String>,
    #[serde(deserialize_with = "de_null_default")]
    pub current_mems: Vec<GroupCurrentMem>,
    #[serde(deserialize_with = "de_null_default")]
    pub update_mems: Vec<Value>,
    #[serde(deserialize_with = "de_null_default")]
    pub admins: Vec<Value>,
    #[serde(deserialize_with = "de_opt_num")]
    pub has_more_member: Option<i64>,
    #[serde(deserialize_with = "de_opt_num")]
    pub sub_type: Option<i64>,
    #[serde(deserialize_with = "de_opt_num")]
    pub total_member: Option<i64>,
    #[serde(deserialize_with = "de_opt_num")]
    pub max_member: Option<i64>,
    /// `None` khi Zalo không gửi (vd nhóm chưa đổi) — khác với "mọi cờ = 0".
    pub setting: Option<GroupSetting>,
    #[serde(deserialize_with = "de_opt_num")]
    pub created_time: Option<i64>,
    #[serde(deserialize_with = "de_opt_num")]
    pub visibility: Option<i64>,
    #[serde(deserialize_with = "super::de_opt_id")]
    pub global_id: Option<String>,
    /// 1 = bật mã hoá đầu cuối.
    #[serde(deserialize_with = "de_opt_num")]
    pub e2ee: Option<i64>,
    pub extra_info: Option<Value>,
    /// Phần tử dạng `"<uid>_<phiên bản>"`.
    #[serde(deserialize_with = "de_id_vec")]
    pub mem_ver_list: Vec<String>,
    pub pending_approve: Option<GroupPendingApprove>,
}

/// Response `getGroupInfo`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GroupInfoResponse {
    #[serde(deserialize_with = "de_id_vec")]
    pub removeds_group: Vec<String>,
    #[serde(deserialize_with = "de_id_vec")]
    pub unchangeds_group: Vec<String>,
    #[serde(deserialize_with = "de_null_default")]
    pub grid_info_map: HashMap<String, GroupInfo>,
}

/// Tuỳ chọn `createGroup`. (Ảnh đại diện nhóm — `changeGroupAvatar` — chưa hỗ trợ.)
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CreateGroupOptions {
    /// Tên nhóm; `None`/rỗng → Zalo đặt tên theo thời điểm tạo (`nameChanged = 0`).
    pub name: Option<String>,
    /// ID thành viên (ít nhất 1).
    pub members: Vec<String>,
}

/// Response `createGroup`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CreateGroupResponse {
    #[serde(deserialize_with = "de_opt_num")]
    pub group_type: Option<i64>,
    /// Zalo viết sai chính tả `sucessMembers` — giữ nguyên.
    #[serde(rename = "sucessMembers", deserialize_with = "de_id_vec")]
    pub success_members: Vec<String>,
    #[serde(deserialize_with = "de_id")]
    pub group_id: String,
    #[serde(deserialize_with = "de_id_vec")]
    pub error_members: Vec<String>,
    #[serde(rename = "error_data")]
    pub error_data: Option<Value>,
}

/// Response `addUserToGroup`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AddUserToGroupResponse {
    #[serde(deserialize_with = "de_id_vec")]
    pub error_members: Vec<String>,
    /// `Record<string, string[]>` theo zca-js — giữ thô.
    #[serde(rename = "error_data")]
    pub error_data: Option<Value>,
}

/// Response `removeUserFromGroup`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RemoveUserFromGroupResponse {
    #[serde(deserialize_with = "de_id_vec")]
    pub error_members: Vec<String>,
}

/// Response `changeGroupName`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ChangeGroupNameResponse {
    #[serde(deserialize_with = "de_opt_num")]
    pub status: Option<i64>,
}

/// Response `leaveGroup`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LeaveGroupResponse {
    #[serde(deserialize_with = "de_null_default")]
    pub member_error: Vec<Value>,
}

// ------------------------------------------------------------ Phase 6.5: quản trị nhóm

/// Người chờ duyệt vào nhóm (`getPendingGroupMembers`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PendingGroupMember {
    #[serde(deserialize_with = "de_id")]
    pub uid: String,
    /// Tên hiển thị.
    pub dpn: Option<String>,
    pub avatar: Option<String>,
    pub user_submit: Option<Value>,
}

/// Response `getPendingGroupMembers` (GET `group[0]/api/group/pending-mems/list`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PendingGroupMembers {
    #[serde(deserialize_with = "de_opt_num")]
    pub time: Option<i64>,
    #[serde(deserialize_with = "de_null_default")]
    pub users: Vec<PendingGroupMember>,
}

/// Mã kết quả từng người của `reviewPendingMemberRequest`.
pub mod review_status {
    pub const SUCCESS: i64 = 0;
    pub const NOT_IN_PENDING_LIST: i64 = 170;
    pub const ALREADY_IN_GROUP: i64 = 178;
    pub const INSUFFICIENT_PERMISSION: i64 = 166;
}

/// Response `reviewPendingMemberRequest`: `uid → mã` ([`review_status`]).
pub type ReviewPendingResponse = HashMap<String, i64>;

/// `reviewPendingMemberRequest`: map `uid → mã` (số hoặc chuỗi số; lạ → `-1`).
pub fn parse_review_pending(v: Value) -> ReviewPendingResponse {
    match v {
        Value::Object(m) => m
            .into_iter()
            .map(|(k, v)| {
                let code = match v {
                    Value::Number(n) => n.as_i64().unwrap_or(-1),
                    Value::String(s) => s.trim().parse().unwrap_or(-1),
                    _ => -1,
                };
                (k, code)
            })
            .collect(),
        _ => HashMap::new(),
    }
}

/// Response `getGroupLinkDetail` / `enableGroupLink`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GroupLinkDetail {
    pub link: Option<String>,
    #[serde(deserialize_with = "de_opt_num")]
    pub expiration_date: Option<i64>,
    /// 1 = đang bật, 0 = tắt.
    #[serde(deserialize_with = "de_num")]
    pub enabled: i64,
}

impl GroupLinkDetail {
    /// Link khi đang bật và khác rỗng.
    pub fn active_link(&self) -> Option<&str> {
        self.link
            .as_deref()
            .map(str::trim)
            .filter(|l| self.enabled != 0 && !l.is_empty())
    }
}

/// Response `changeGroupOwner`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ChangeGroupOwnerResponse {
    #[serde(deserialize_with = "de_opt_num")]
    pub time: Option<i64>,
}

/// Tham số `updateGroupSettings` (cờ bật/tắt). `addMemberOnly`, `bannFeature`, `dirtyMedia`,
/// `banDuration` luôn gửi `0` như zca-js.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GroupSettingsUpdate {
    pub block_name: bool,
    pub sign_admin_msg: bool,
    pub set_topic_only: bool,
    pub enable_msg_history: bool,
    pub join_appr: bool,
    pub lock_create_post: bool,
    pub lock_create_poll: bool,
    pub lock_send_msg: bool,
    pub lock_view_member: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_all_groups() {
        let v = json!({ "version": "17", "gridVerMap": { "5000000000000000001": "3", "5000000000000000002": 7 } });
        let r: AllGroups = serde_json::from_value(v).unwrap();
        assert_eq!(r.version, "17");
        assert_eq!(r.grid_ver_map.len(), 2);
        assert_eq!(r.grid_ver_map["5000000000000000002"], "7");
        let mut ids = r.group_ids();
        ids.sort();
        assert_eq!(ids, vec!["5000000000000000001", "5000000000000000002"]);

        let r: AllGroups =
            serde_json::from_value(json!({ "version": 1, "gridVerMap": null })).unwrap();
        assert!(r.grid_ver_map.is_empty());
    }

    #[test]
    fn parse_group_info() {
        let v = json!({
            "removedsGroup": [],
            "unchangedsGroup": ["5000000000000000009"],
            "gridInfoMap": {
                "5000000000000000001": {
                    "groupId": "5000000000000000001", "name": "Nhóm thử", "desc": "",
                    "type": 1, "creatorId": "1", "version": "3", "avt": "", "fullAvt": "",
                    "memberIds": [], "adminIds": ["2"],
                    "currentMems": [
                        { "id": "1", "dName": "A", "zaloName": "A", "avatar": "", "avatar_25": "",
                          "accountStatus": 0, "type": 0 }
                    ],
                    "updateMems": [], "admins": [], "hasMoreMember": 0, "subType": 0,
                    "totalMember": 3, "maxMember": 1000,
                    "setting": { "blockName": 1, "signAdminMsg": 0, "addMemberOnly": 0,
                                 "setTopicOnly": 0, "enableMsgHistory": 1, "joinAppr": 0,
                                 "lockCreatePost": 0, "lockCreatePoll": 0, "lockSendMsg": 0,
                                 "lockViewMember": 0, "bannFeature": 0, "dirtyMedia": 0,
                                 "banDuration": 0 },
                    "createdTime": 1700000000000u64, "visibility": 0, "globalId": "GG1",
                    "e2ee": 0, "extraInfo": { "enable_media_store": 1 },
                    "memVerList": ["1_0", "2_0", "3_0"],
                    "pendingApprove": { "time": 0, "uids": null }
                }
            }
        });
        let r: GroupInfoResponse = serde_json::from_value(v).unwrap();
        assert_eq!(r.unchangeds_group, vec!["5000000000000000009"]);
        let g = &r.grid_info_map["5000000000000000001"];
        assert_eq!(g.name, "Nhóm thử");
        assert_eq!(g.kind, Some(1));
        assert_eq!(g.total_member, Some(3));
        assert_eq!(g.admin_ids, vec!["2"]);
        assert_eq!(g.current_mems[0].d_name.as_deref(), Some("A"));
        let setting = g.setting.as_ref().unwrap();
        assert_eq!(setting.block_name, 1);
        assert_eq!(setting.enable_msg_history, 1);
        assert_eq!(g.mem_ver_list.len(), 3);
        assert!(g.pending_approve.as_ref().unwrap().uids.is_empty());
    }

    #[test]
    fn parse_create_group() {
        let v = json!({
            "groupType": 1, "sucessMembers": ["1", "2"], "groupId": "5000000000000000003",
            "errorMembers": ["3"], "error_data": { "x": ["3"] }
        });
        let r: CreateGroupResponse = serde_json::from_value(v).unwrap();
        assert_eq!(r.group_id, "5000000000000000003");
        assert_eq!(r.success_members, vec!["1", "2"]);
        assert_eq!(r.error_members, vec!["3"]);
        assert_eq!(r.group_type, Some(1));
    }

    #[test]
    fn parse_member_changes() {
        let a: AddUserToGroupResponse =
            serde_json::from_value(json!({ "errorMembers": [], "error_data": {} })).unwrap();
        assert!(a.error_members.is_empty());
        let r: RemoveUserFromGroupResponse =
            serde_json::from_value(json!({ "errorMembers": [4] })).unwrap();
        assert_eq!(r.error_members, vec!["4"]);
        let c: ChangeGroupNameResponse = serde_json::from_value(json!({ "status": 0 })).unwrap();
        assert_eq!(c.status, Some(0));
        let l: LeaveGroupResponse = serde_json::from_value(json!({ "memberError": [] })).unwrap();
        assert!(l.member_error.is_empty());
    }
    #[test]
    fn parse_admin_responses() {
        let v = json!({"time": 1700000000000u64, "users": [
            {"uid": "1000000000000000007", "dpn": "Người chờ", "avatar": "https://a.example.invalid/x.jpg", "user_submit": null}
        ]});
        let r: PendingGroupMembers = serde_json::from_value(v).unwrap();
        assert_eq!(r.users.len(), 1);
        assert_eq!(r.users[0].uid, "1000000000000000007");
        assert_eq!(r.users[0].dpn.as_deref(), Some("Người chờ"));
        let r: PendingGroupMembers = serde_json::from_value(json!({"users": null})).unwrap();
        assert!(r.users.is_empty());

        let m = parse_review_pending(json!({"1": 0, "2": "170", "3": 178, "4": null}));
        assert_eq!(m["1"], review_status::SUCCESS);
        assert_eq!(m["2"], review_status::NOT_IN_PENDING_LIST);
        assert_eq!(m["3"], review_status::ALREADY_IN_GROUP);
        assert_eq!(m["4"], -1);
        assert!(parse_review_pending(json!("")).is_empty());

        let l: GroupLinkDetail = serde_json::from_value(
            json!({"link": "https://zalo.me/g/abcdef", "expiration_date": 0, "enabled": 1}),
        )
        .unwrap();
        assert_eq!(l.active_link(), Some("https://zalo.me/g/abcdef"));
        let off: GroupLinkDetail = serde_json::from_value(json!({"enabled": 0})).unwrap();
        assert_eq!(off.active_link(), None);
        let off: GroupLinkDetail =
            serde_json::from_value(json!({"link": "https://zalo.me/g/x", "enabled": "0"})).unwrap();
        assert_eq!(off.active_link(), None);

        let o: ChangeGroupOwnerResponse = serde_json::from_value(json!({"time": 5})).unwrap();
        assert_eq!(o.time, Some(5));
    }

    #[test]
    fn group_info_without_setting() {
        let r: GroupInfo =
            serde_json::from_value(json!({"groupId": "1", "setting": null})).unwrap();
        assert!(r.setting.is_none());
        let r: GroupInfo = serde_json::from_value(json!({"groupId": "1"})).unwrap();
        assert!(r.setting.is_none());
    }
}
