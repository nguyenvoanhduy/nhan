//! Nhóm: getAllGroups, getGroupInfo, createGroup, addUserToGroup, removeUserFromGroup,
//! changeGroupName, leaveGroup (`docs/protocol-notes.md` mục 6.3); quản trị nhóm (Phase 6.5,
//! mục 6.7): addGroupDeputy, removeGroupDeputy, changeGroupOwner, updateGroupSettings,
//! changeGroupAvatar, getPendingGroupMembers, reviewPendingMemberRequest, getGroupLinkDetail,
//! enableGroupLink, disableGroupLink, disperseGroup.

use serde::Serialize;

use super::Zalo;
use super::friend::{decode, endpoint, get_enc, missing, post_enc, post_query_enc, service_url};
use super::profile::{clock_label, post_avatar};
use crate::Result;
use crate::login::now_ms;
use crate::types::group::{
    AddUserToGroupResponse, AllGroups, ChangeGroupNameResponse, ChangeGroupOwnerResponse,
    CreateGroupOptions, CreateGroupResponse, GroupInfoResponse, GroupLinkDetail,
    GroupSettingsUpdate, LeaveGroupResponse, PendingGroupMembers, RemoveUserFromGroupResponse,
    ReviewPendingResponse, parse_review_pending,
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

/// `addGroupDeputy` / `removeGroupDeputy`.
#[derive(Debug, Serialize)]
struct DeputyParams<'a> {
    grid: &'a str,
    members: Vec<String>,
    imei: &'a str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ChangeOwnerParams<'a> {
    grid: &'a str,
    new_admin_id: &'a str,
    imei: &'a str,
    language: &'a str,
}

/// `updateGroupSettings` (thứ tự khoá như zca-js; `addMemberOnly` không gửi).
#[derive(Debug, Serialize)]
struct GroupSettingsParams<'a> {
    #[serde(rename = "blockName")]
    block_name: u8,
    #[serde(rename = "signAdminMsg")]
    sign_admin_msg: u8,
    #[serde(rename = "setTopicOnly")]
    set_topic_only: u8,
    #[serde(rename = "enableMsgHistory")]
    enable_msg_history: u8,
    #[serde(rename = "joinAppr")]
    join_appr: u8,
    #[serde(rename = "lockCreatePost")]
    lock_create_post: u8,
    #[serde(rename = "lockCreatePoll")]
    lock_create_poll: u8,
    #[serde(rename = "lockSendMsg")]
    lock_send_msg: u8,
    #[serde(rename = "lockViewMember")]
    lock_view_member: u8,
    #[serde(rename = "bannFeature")]
    bann_feature: u8,
    #[serde(rename = "dirtyMedia")]
    dirty_media: u8,
    #[serde(rename = "banDuration")]
    ban_duration: u8,
    blocked_members: [String; 0],
    grid: &'a str,
    imei: &'a str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct GroupAvatarParams<'a> {
    grid: &'a str,
    avatar_size: u32,
    client_id: String,
    imei: &'a str,
    origin_width: u32,
    origin_height: u32,
}

/// `{grid, imei}`: getPendingGroupMembers, getGroupLinkDetail, enableGroupLink, disperseGroup.
#[derive(Debug, Serialize)]
struct GridImeiParams<'a> {
    grid: &'a str,
    imei: &'a str,
}

/// `{grid}`: disableGroupLink (zca-js không gửi imei).
#[derive(Debug, Serialize)]
struct GridParams<'a> {
    grid: &'a str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ReviewParams<'a> {
    grid: &'a str,
    members: Vec<String>,
    is_approve: u8,
}

fn group_settings_params<'a>(
    s: &GroupSettingsUpdate,
    grid: &'a str,
    imei: &'a str,
) -> GroupSettingsParams<'a> {
    GroupSettingsParams {
        block_name: u8::from(s.block_name),
        sign_admin_msg: u8::from(s.sign_admin_msg),
        set_topic_only: u8::from(s.set_topic_only),
        enable_msg_history: u8::from(s.enable_msg_history),
        join_appr: u8::from(s.join_appr),
        lock_create_post: u8::from(s.lock_create_post),
        lock_create_poll: u8::from(s.lock_create_poll),
        lock_send_msg: u8::from(s.lock_send_msg),
        lock_view_member: u8::from(s.lock_view_member),
        bann_feature: 0,
        dirty_media: 0,
        ban_duration: 0,
        blocked_members: [],
        grid,
        imei,
    }
}

fn group_avatar_params<'a>(
    grid: &'a str,
    now: i64,
    imei: &'a str,
    width: u32,
    height: u32,
) -> GroupAvatarParams<'a> {
    GroupAvatarParams {
        grid,
        avatar_size: 120,
        client_id: format!("g{grid}{}", clock_label(now)),
        imei,
        origin_width: if width == 0 { 1080 } else { width },
        origin_height: if height == 0 { 1080 } else { height },
    }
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

impl Zalo {
    async fn deputy_call<S: AsRef<str>>(
        &self,
        path: &str,
        group_id: &str,
        member_ids: &[S],
    ) -> Result<()> {
        if group_id.is_empty() || member_ids.is_empty() {
            return Err(missing("group id / member id"));
        }
        let base = endpoint(self, "group", path)?;
        let params = DeputyParams {
            grid: group_id,
            members: ids_vec(member_ids),
            imei: &self.session.imei,
        };
        get_enc(self, &base, &params).await?;
        Ok(())
    }

    /// `addGroupDeputy`: thêm phó nhóm (chỉ trưởng nhóm).
    pub async fn add_group_deputy<S: AsRef<str>>(
        &self,
        group_id: &str,
        member_ids: &[S],
    ) -> Result<()> {
        self.deputy_call("/api/group/admins/add", group_id, member_ids)
            .await
    }

    /// `removeGroupDeputy`: bỏ phó nhóm.
    pub async fn remove_group_deputy<S: AsRef<str>>(
        &self,
        group_id: &str,
        member_ids: &[S],
    ) -> Result<()> {
        self.deputy_call("/api/group/admins/remove", group_id, member_ids)
            .await
    }

    /// `changeGroupOwner`: chuyển quyền trưởng nhóm cho `member_id`.
    pub async fn change_group_owner(
        &self,
        group_id: &str,
        member_id: &str,
    ) -> Result<ChangeGroupOwnerResponse> {
        if group_id.is_empty() || member_id.is_empty() {
            return Err(missing("group id / member id"));
        }
        let base = endpoint(self, "group", "/api/group/change-owner")?;
        let params = ChangeOwnerParams {
            grid: group_id,
            new_admin_id: member_id,
            imei: &self.session.imei,
            language: &self.session.language,
        };
        let data = get_enc(self, &base, &params).await?;
        decode("changeGroupOwner", data)
    }

    /// `updateGroupSettings`: cập nhật cài đặt quyền của nhóm (gửi **toàn bộ** cờ).
    pub async fn update_group_settings(
        &self,
        group_id: &str,
        settings: &GroupSettingsUpdate,
    ) -> Result<()> {
        if group_id.is_empty() {
            return Err(missing("group id"));
        }
        let base = endpoint(self, "group", "/api/group/setting/update")?;
        let params = group_settings_params(settings, group_id, &self.session.imei);
        get_enc(self, &base, &params).await?;
        Ok(())
    }

    /// `changeGroupAvatar`: đổi ảnh nhóm (`image` JPEG/PNG, kích thước thật; 0 → 1080).
    pub async fn change_group_avatar(
        &self,
        group_id: &str,
        image: &[u8],
        width: u32,
        height: u32,
    ) -> Result<()> {
        if group_id.is_empty() || image.is_empty() {
            return Err(missing("group id / ảnh"));
        }
        let base = endpoint(self, "file", "/api/group/upavatar")?;
        let params = group_avatar_params(group_id, now_ms(), &self.session.imei, width, height);
        post_avatar(self, &base, &params, image).await?;
        Ok(())
    }

    /// `getPendingGroupMembers`: người đang chờ duyệt (cần quyền trưởng/phó). Chỉ đọc.
    pub async fn get_pending_group_members(&self, group_id: &str) -> Result<PendingGroupMembers> {
        let base = endpoint(self, "group", "/api/group/pending-mems/list")?;
        let params = GridImeiParams {
            grid: group_id,
            imei: &self.session.imei,
        };
        let data = get_enc(self, &base, &params).await?;
        decode("getPendingGroupMembers", data)
    }

    /// `reviewPendingMemberRequest`: duyệt / từ chối. Trả mã từng người
    /// ([`crate::types::group::review_status`]).
    pub async fn review_pending_member_request<S: AsRef<str>>(
        &self,
        group_id: &str,
        member_ids: &[S],
        approve: bool,
    ) -> Result<ReviewPendingResponse> {
        if group_id.is_empty() || member_ids.is_empty() {
            return Err(missing("group id / member id"));
        }
        let base = endpoint(self, "group", "/api/group/pending-mems/review")?;
        let params = ReviewParams {
            grid: group_id,
            members: ids_vec(member_ids),
            is_approve: u8::from(approve),
        };
        let data = get_enc(self, &base, &params).await?;
        Ok(parse_review_pending(data))
    }

    /// `getGroupLinkDetail`: link mời hiện tại. Chỉ đọc.
    pub async fn get_group_link_detail(&self, group_id: &str) -> Result<GroupLinkDetail> {
        let base = endpoint(self, "group", "/api/group/link/detail")?;
        let params = GridImeiParams {
            grid: group_id,
            imei: &self.session.imei,
        };
        let data = get_enc(self, &base, &params).await?;
        decode("getGroupLinkDetail", data)
    }

    /// `enableGroupLink`: bật / tạo link mời mới.
    pub async fn enable_group_link(&self, group_id: &str) -> Result<GroupLinkDetail> {
        let base = endpoint(self, "group", "/api/group/link/new")?;
        let params = GridImeiParams {
            grid: group_id,
            imei: &self.session.imei,
        };
        let data = get_enc(self, &base, &params).await?;
        decode("enableGroupLink", data)
    }

    /// `disableGroupLink`: tắt link mời.
    pub async fn disable_group_link(&self, group_id: &str) -> Result<()> {
        let base = endpoint(self, "group", "/api/group/link/disable")?;
        get_enc(self, &base, &GridParams { grid: group_id }).await?;
        Ok(())
    }

    /// `disperseGroup`: giải tán nhóm (chỉ trưởng nhóm).
    pub async fn disperse_group(&self, group_id: &str) -> Result<()> {
        if group_id.is_empty() {
            return Err(missing("group id"));
        }
        let base = endpoint(self, "group", "/api/group/disperse")?;
        let params = GridImeiParams {
            grid: group_id,
            imei: &self.session.imei,
        };
        post_enc(self, &base, &params).await?;
        Ok(())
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
    #[test]
    fn admin_params_json() {
        let d = DeputyParams {
            grid: "5",
            members: ids_vec(&["1"]),
            imei: "IMEI",
        };
        assert_eq!(
            serde_json::to_string(&d).unwrap(),
            r#"{"grid":"5","members":["1"],"imei":"IMEI"}"#
        );
        let o = ChangeOwnerParams {
            grid: "5",
            new_admin_id: "1",
            imei: "IMEI",
            language: "vi",
        };
        assert_eq!(
            serde_json::to_string(&o).unwrap(),
            r#"{"grid":"5","newAdminId":"1","imei":"IMEI","language":"vi"}"#
        );
        let s = GroupSettingsUpdate {
            block_name: true,
            join_appr: true,
            lock_view_member: true,
            ..Default::default()
        };
        assert_eq!(
            serde_json::to_string(&group_settings_params(&s, "5", "IMEI")).unwrap(),
            r#"{"blockName":1,"signAdminMsg":0,"setTopicOnly":0,"enableMsgHistory":0,"joinAppr":1,"lockCreatePost":0,"lockCreatePoll":0,"lockSendMsg":0,"lockViewMember":1,"bannFeature":0,"dirtyMedia":0,"banDuration":0,"blocked_members":[],"grid":"5","imei":"IMEI"}"#
        );
        let a = group_avatar_params("5", 1_700_000_000_000, "IMEI", 0, 600);
        assert_eq!(
            serde_json::to_string(&a).unwrap(),
            r#"{"grid":"5","avatarSize":120,"clientId":"g522:13 14/11/2023","imei":"IMEI","originWidth":1080,"originHeight":600}"#
        );
        let r = ReviewParams {
            grid: "5",
            members: ids_vec(&["1", "2"]),
            is_approve: 1,
        };
        assert_eq!(
            serde_json::to_string(&r).unwrap(),
            r#"{"grid":"5","members":["1","2"],"isApprove":1}"#
        );
        assert_eq!(
            serde_json::to_string(&GridImeiParams {
                grid: "5",
                imei: "IMEI"
            })
            .unwrap(),
            r#"{"grid":"5","imei":"IMEI"}"#
        );
        assert_eq!(
            serde_json::to_string(&GridParams { grid: "5" }).unwrap(),
            r#"{"grid":"5"}"#
        );
    }
}
