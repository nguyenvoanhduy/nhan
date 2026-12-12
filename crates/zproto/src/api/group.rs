//! Nhóm: getAllGroups, getGroupInfo, createGroup, addUserToGroup, removeUserFromGroup,
//! changeGroupName, leaveGroup (`docs/protocol-notes.md` mục 6.3).

use serde::Serialize;

use super::Zalo;
use super::friend::{decode, endpoint, missing, post_enc, post_query_enc, service_url};
use crate::Result;
use crate::login::now_ms;
use crate::types::group::{
    AddUserToGroupResponse, AllGroups, ChangeGroupNameResponse, CreateGroupOptions,
    CreateGroupResponse, GroupInfoResponse, LeaveGroupResponse, RemoveUserFromGroupResponse,
};

// ------------------------------------------------------------ tham số (thứ tự như zca-js)

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct GroupInfoParams {
    /// Chuỗi JSON `{"<gid>":0,...}` (giá trị là **chuỗi**, không phải object).
    grid_ver_map: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct CreateGroupParams<'a> {
    client_id: i64,
    gname: String,
    /// Luôn `null` (zca-js gửi `gdesc: null`).
    gdesc: Option<String>,
    members: &'a [String],
    members_types: Vec<i8>,
    name_changed: u8,
    create_link: u8,
    client_lang: &'a str,
    imei: &'a str,
    zsource: u32,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct InviteParams<'a> {
    grid: &'a str,
    members: Vec<String>,
    member_types: Vec<i8>,
    imei: &'a str,
    client_lang: &'a str,
}

#[derive(Debug, Serialize)]
struct KickParams<'a> {
    grid: &'a str,
    members: Vec<String>,
    imei: &'a str,
}

#[derive(Debug, Serialize)]
struct RenameParams<'a> {
    grid: &'a str,
    gname: String,
    imei: &'a str,
}

#[derive(Debug, Serialize)]
struct LeaveParams<'a> {
    grids: [&'a str; 1],
    imei: &'a str,
    silent: u8,
    language: &'a str,
}

/// `gridVerMap` của getGroupInfo: object `{id: 0}` (giữ thứ tự đầu vào, bỏ ID trùng như
/// object JS) → chuỗi JSON.
fn grid_ver_map<S: AsRef<str>>(ids: &[S]) -> String {
    let mut seen = std::collections::HashSet::new();
    let body = ids
        .iter()
        .map(AsRef::as_ref)
        .filter(|id| seen.insert(*id))
        .map(|id| format!("{}:0", serde_json::Value::from(id)))
        .collect::<Vec<_>>()
        .join(",");
    format!("{{{body}}}")
}

fn create_group_params<'a>(
    opts: &'a CreateGroupOptions,
    now: i64,
    language: &'a str,
    imei: &'a str,
) -> CreateGroupParams<'a> {
    let name = opts.name.as_deref().filter(|n| !n.is_empty());
    CreateGroupParams {
        client_id: now,
        gname: name.map_or_else(|| now.to_string(), str::to_owned),
        gdesc: None,
        members: &opts.members,
        members_types: vec![-1; opts.members.len()],
        name_changed: u8::from(name.is_some()),
        create_link: 1,
        client_lang: language,
        imei,
        zsource: 601,
    }
}

fn ids_vec<S: AsRef<str>>(ids: &[S]) -> Vec<String> {
    ids.iter().map(|s| s.as_ref().to_owned()).collect()
}

/// `changeGroupName`: tên rỗng → `String(Date.now())` như zca-js.
fn group_name_or_now(name: &str, now: i64) -> String {
    if name.is_empty() {
        now.to_string()
    } else {
        name.to_owned()
    }
}

// ------------------------------------------------------------ API

impl Zalo {
    /// `getAllGroups`: ID mọi nhóm đang tham gia (kèm phiên bản). Không có tham số.
    pub async fn get_all_groups(&self) -> Result<AllGroups> {
        let base = endpoint(self, "group_poll", "/api/group/getlg/v4")?;
        let data = self.get(service_url(self, &base)?, true).await?;
        decode("getAllGroups", data)
    }

    /// `getGroupInfo`: thông tin chi tiết của một hoặc nhiều nhóm.
    pub async fn get_group_info<S: AsRef<str>>(
        &self,
        group_ids: &[S],
    ) -> Result<GroupInfoResponse> {
        if group_ids.is_empty() {
            return Err(missing("group id"));
        }
        let base = endpoint(self, "group", "/api/group/getmg-v2")?;
        let params = GroupInfoParams {
            grid_ver_map: grid_ver_map(group_ids),
        };
        let data = post_enc(self, &base, &params).await?;
        decode("getGroupInfo", data)
    }

    /// `createGroup`: tạo nhóm mới. `params` nằm trên query, body rỗng (đặc thù của Zalo).
    /// Chưa hỗ trợ đặt ảnh đại diện lúc tạo.
    pub async fn create_group(&self, opts: &CreateGroupOptions) -> Result<CreateGroupResponse> {
        if opts.members.is_empty() {
            return Err(missing("thành viên (nhóm cần ít nhất một thành viên)"));
        }
        let base = endpoint(self, "group", "/api/group/create/v2")?;
        let params =
            create_group_params(opts, now_ms(), &self.session.language, &self.session.imei);
        let data = post_query_enc(self, &base, &params).await?;
        decode("createGroup", data)
    }

    /// `addUserToGroup`: mời/thêm thành viên vào nhóm.
    pub async fn add_user_to_group<S: AsRef<str>>(
        &self,
        group_id: &str,
        member_ids: &[S],
    ) -> Result<AddUserToGroupResponse> {
        let base = endpoint(self, "group", "/api/group/invite/v2")?;
        let params = InviteParams {
            grid: group_id,
            members: ids_vec(member_ids),
            member_types: vec![-1; member_ids.len()],
            imei: &self.session.imei,
            client_lang: &self.session.language,
        };
        let data = post_enc(self, &base, &params).await?;
        decode("addUserToGroup", data)
    }

    /// `removeUserFromGroup`: mời thành viên ra khỏi nhóm.
    pub async fn remove_user_from_group<S: AsRef<str>>(
        &self,
        group_id: &str,
        member_ids: &[S],
    ) -> Result<RemoveUserFromGroupResponse> {
        let base = endpoint(self, "group", "/api/group/kickout")?;
        let params = KickParams {
            grid: group_id,
            members: ids_vec(member_ids),
            imei: &self.session.imei,
        };
        let data = post_enc(self, &base, &params).await?;
        decode("removeUserFromGroup", data)
    }

    /// `changeGroupName`: đổi tên nhóm (tên rỗng → dùng thời điểm hiện tại, như zca-js).
    pub async fn change_group_name(
        &self,
        group_id: &str,
        name: &str,
    ) -> Result<ChangeGroupNameResponse> {
        let base = endpoint(self, "group", "/api/group/updateinfo")?;
        let params = RenameParams {
            grid: group_id,
            gname: group_name_or_now(name, now_ms()),
            imei: &self.session.imei,
        };
        let data = post_enc(self, &base, &params).await?;
        decode("changeGroupName", data)
    }

    /// `leaveGroup`: rời nhóm. `silent = true` → không báo cho nhóm.
    pub async fn leave_group(&self, group_id: &str, silent: bool) -> Result<LeaveGroupResponse> {
        let base = endpoint(self, "group", "/api/group/leave")?;
        let params = LeaveParams {
            grids: [group_id],
            imei: &self.session.imei,
            silent: u8::from(silent),
            language: &self.session.language,
        };
        let data = post_enc(self, &base, &params).await?;
        decode("leaveGroup", data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_info_params_nested_json_string() {
        assert_eq!(grid_ver_map(&["5", "3", "5"]), r#"{"5":0,"3":0}"#);
        let p = GroupInfoParams {
            grid_ver_map: grid_ver_map(&["5"]),
        };
        assert_eq!(
            serde_json::to_string(&p).unwrap(),
            r#"{"gridVerMap":"{\"5\":0}"}"#
        );
    }

    #[test]
    fn create_group_params_named_and_unnamed() {
        let named = CreateGroupOptions {
            name: Some("Nhóm A".into()),
            members: vec!["1".into(), "2".into()],
        };
        let p = create_group_params(&named, 1700000000000, "vi", "IMEI");
        assert_eq!(
            serde_json::to_string(&p).unwrap(),
            r#"{"clientId":1700000000000,"gname":"Nhóm A","gdesc":null,"members":["1","2"],"membersTypes":[-1,-1],"nameChanged":1,"createLink":1,"clientLang":"vi","imei":"IMEI","zsource":601}"#
        );
        let unnamed = CreateGroupOptions {
            name: Some(String::new()),
            members: vec!["1".into()],
        };
        let p = create_group_params(&unnamed, 42, "vi", "IMEI");
        assert_eq!(p.gname, "42");
        assert_eq!(p.name_changed, 0);
        assert_eq!(p.members_types, vec![-1]);
    }

    #[test]
    fn member_params_json() {
        let p = InviteParams {
            grid: "5",
            members: ids_vec(&["1", "2"]),
            member_types: vec![-1; 2],
            imei: "IMEI",
            client_lang: "vi",
        };
        assert_eq!(
            serde_json::to_string(&p).unwrap(),
            r#"{"grid":"5","members":["1","2"],"memberTypes":[-1,-1],"imei":"IMEI","clientLang":"vi"}"#
        );
        let k = KickParams {
            grid: "5",
            members: ids_vec(&["1"]),
            imei: "IMEI",
        };
        assert_eq!(
            serde_json::to_string(&k).unwrap(),
            r#"{"grid":"5","members":["1"],"imei":"IMEI"}"#
        );
    }

    #[test]
    fn rename_and_leave_params_json() {
        assert_eq!(group_name_or_now("", 99), "99");
        assert_eq!(group_name_or_now("Mới", 99), "Mới");
        let r = RenameParams {
            grid: "5",
            gname: "Mới".into(),
            imei: "IMEI",
        };
        assert_eq!(
            serde_json::to_string(&r).unwrap(),
            r#"{"grid":"5","gname":"Mới","imei":"IMEI"}"#
        );
        let l = LeaveParams {
            grids: ["5"],
            imei: "IMEI",
            silent: 1,
            language: "vi",
        };
        assert_eq!(
            serde_json::to_string(&l).unwrap(),
            r#"{"grids":["5"],"imei":"IMEI","silent":1,"language":"vi"}"#
        );
    }
}
