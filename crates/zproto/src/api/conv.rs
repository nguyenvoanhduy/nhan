//! Phase 6.7 — tiện ích hội thoại (`docs/protocol-notes.md` mục 6.8): deleteChat,
//! add/remove/getUnreadMark, get/updateArchivedChatList, get/setHiddenConversations,
//! update/resetHiddenConversPin, get/updateAutoDeleteChat, getMute, tin nhắn nhanh
//! (get/add/update/removeQuickMessage), parseLink, sendLink, lời mời vào nhóm
//! (getGroupInviteBoxList, joinGroupInviteBox, deleteGroupInviteBox), getGroupLinkInfo,
//! joinGroupLink, rejectFriendRequest, undoFriendRequest, nhắc hẹn (getListReminder,
//! createReminder, removeReminder).
//!
//! Tham số dựng bằng struct `Serialize` để giữ thứ tự khoá như `JSON.stringify` của zca-js.

use serde::Serialize;
use serde_json::{Map, Value};

use super::Zalo;
use super::friend::{decode, encrypt, endpoint, get_enc, missing, post_enc};
use super::message::{MessageRef, parse_msg_id};
use crate::http::{self, api_headers};
use crate::login::now_ms;
use crate::types::ThreadType;
use crate::types::conv::{
    ArchivedChatList, AutoDeleteChats, DeleteGroupInviteResponse, GroupInviteBoxList,
    HiddenConversations, LinkData, MuteList, ParsedLink, QuickMessageList, QuickMessageSaved,
    Reminder, UnreadMarks, UpdateArchivedResponse, chat_ttl, is_valid_pin, parse_reminder_list,
    pin_hash,
};
use crate::types::group::GroupInfo;
use crate::{Error, Result};

/// Mã lỗi `joinGroupLink`: nhóm bật duyệt thành viên → đã gửi yêu cầu, chờ duyệt.
pub const JOIN_LINK_NEEDS_APPROVAL: i64 = 240;
/// Mã lỗi `joinGroupLink` / `joinGroupInviteBox`: đã là thành viên.
pub const ALREADY_MEMBER: i64 = 178;

fn invalid(msg: &str) -> Error {
    Error::InvalidInput(msg.to_owned())
}

fn need(v: &str, what: &str) -> Result<()> {
    if v.trim().is_empty() {
        return Err(missing(what));
    }
    Ok(())
}

fn to_json<T: Serialize>(v: &T) -> Result<String> {
    serde_json::to_string(v).map_err(|e| Error::Decode(format!("params: {e}")))
}

fn is_group(kind: ThreadType) -> bool {
    kind == ThreadType::Group
}

// ================================================================ tham số (thứ tự như zca-js)

/// Tin mới nhất của hội thoại — `deleteChat` xoá mọi tin **tới** tin này (`DeleteChatLastMessage`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatLastMessage {
    /// Người gửi tin cuối (uid; tin của mình dùng uid của mình).
    pub owner_id: String,
    pub cli_msg_id: String,
    pub global_msg_id: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct DeleteChatParams<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    toid: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    grid: Option<&'a str>,
    cli_msg_id: String,
    conver: &'a ChatLastMessage,
    only_me: u8,
    imei: &'a str,
}

fn delete_chat_params<'a>(
    last: &'a ChatLastMessage,
    thread_id: &'a str,
    kind: ThreadType,
    now: i64,
    imei: &'a str,
) -> DeleteChatParams<'a> {
    let g = is_group(kind);
    DeleteChatParams {
        toid: (!g).then_some(thread_id),
        grid: g.then_some(thread_id),
        cli_msg_id: now.to_string(),
        conver: last,
        only_me: 1,
        imei,
    }
}

/// Phần tử `convsUser`/`convsGroup` của `addUnreadMark`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct MarkItem<'a> {
    id: &'a str,
    cli_msg_id: String,
    from_uid: &'a str,
    ts: i64,
}

/// `param` (chuỗi JSON) của `addUnreadMark`: khoá của loại hội thoại đi trước.
fn add_unread_param(thread_id: &str, kind: ThreadType, now: i64, imei: &str) -> Result<String> {
    let item = [MarkItem {
        id: thread_id,
        cli_msg_id: now.to_string(),
        from_uid: "0",
        ts: now,
    }];
    let empty: [MarkItem; 0] = [];
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct UserFirst<'a> {
        convs_user: &'a [MarkItem<'a>],
        convs_group: &'a [MarkItem<'a>],
        imei: &'a str,
    }
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct GroupFirst<'a> {
        convs_group: &'a [MarkItem<'a>],
        convs_user: &'a [MarkItem<'a>],
        imei: &'a str,
    }
    if is_group(kind) {
        to_json(&GroupFirst {
            convs_group: &item,
            convs_user: &empty,
            imei,
        })
    } else {
        to_json(&UserFirst {
            convs_user: &item,
            convs_group: &empty,
            imei,
        })
    }
}

#[derive(Debug, Serialize)]
struct MarkData<'a> {
    id: &'a str,
    ts: i64,
}

/// `param` (chuỗi JSON) của `removeUnreadMark`.
fn remove_unread_param(thread_id: &str, kind: ThreadType, now: i64) -> Result<String> {
    let ids = [thread_id];
    let no_ids: [&str; 0] = [];
    let data = [MarkData {
        id: thread_id,
        ts: now,
    }];
    let no_data: [MarkData; 0] = [];
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct UserFirst<'a> {
        convs_user: &'a [&'a str],
        convs_group: &'a [&'a str],
        convs_user_data: &'a [MarkData<'a>],
        convs_group_data: &'a [MarkData<'a>],
    }
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct GroupFirst<'a> {
        convs_group: &'a [&'a str],
        convs_user: &'a [&'a str],
        convs_group_data: &'a [MarkData<'a>],
        convs_user_data: &'a [MarkData<'a>],
    }
    if is_group(kind) {
        to_json(&GroupFirst {
            convs_group: &ids,
            convs_user: &no_ids,
            convs_group_data: &data,
            convs_user_data: &no_data,
        })
    } else {
        to_json(&UserFirst {
            convs_user: &ids,
            convs_group: &no_ids,
            convs_user_data: &data,
            convs_group_data: &no_data,
        })
    }
}

#[derive(Debug, Serialize)]
struct ParamWrap {
    param: String,
}

#[derive(Debug, Serialize)]
struct VersionImei<'a> {
    version: i64,
    imei: &'a str,
}

#[derive(Debug, Serialize)]
struct ImeiOnly<'a> {
    imei: &'a str,
}

/// Mục của `updateArchivedChatList` (`{id, type}`, `type` 0 người / 1 nhóm).
#[derive(Debug, Serialize)]
struct ArchiveTarget<'a> {
    id: &'a str,
    #[serde(rename = "type")]
    kind: u8,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct UpdateArchivedParams<'a> {
    /// 0 = lưu trữ, 1 = bỏ lưu trữ.
    action_type: u8,
    ids: Vec<ArchiveTarget<'a>>,
    imei: &'a str,
    version: i64,
}

#[derive(Debug, Serialize)]
struct HiddenThreadOut<'a> {
    thread_id: &'a str,
    is_group: u8,
}

#[derive(Debug, Serialize)]
struct HiddenAddFirst<'a> {
    add_threads: String,
    del_threads: &'a str,
    imei: &'a str,
}

#[derive(Debug, Serialize)]
struct HiddenDelFirst<'a> {
    del_threads: String,
    add_threads: &'a str,
    imei: &'a str,
}

/// `setHiddenConversations`: khoá của hành động đi trước (`add_threads` khi ẩn).
#[derive(Debug, Serialize)]
#[serde(untagged)]
enum HiddenParams<'a> {
    Add(HiddenAddFirst<'a>),
    Del(HiddenDelFirst<'a>),
}

fn hidden_params<'a, S: AsRef<str>>(
    hidden: bool,
    thread_ids: &[S],
    kind: ThreadType,
    imei: &'a str,
) -> Result<HiddenParams<'a>> {
    let list: Vec<HiddenThreadOut> = thread_ids
        .iter()
        .map(|id| HiddenThreadOut {
            thread_id: id.as_ref(),
            is_group: u8::from(is_group(kind)),
        })
        .collect();
    let list = to_json(&list)?;
    Ok(if hidden {
        HiddenParams::Add(HiddenAddFirst {
            add_threads: list,
            del_threads: "[]",
            imei,
        })
    } else {
        HiddenParams::Del(HiddenDelFirst {
            del_threads: list,
            add_threads: "[]",
            imei,
        })
    })
}

#[derive(Debug, Serialize)]
struct NewPinParams<'a> {
    new_pin: String,
    imei: &'a str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AutoDeleteParams<'a> {
    thread_id: &'a str,
    is_group: u8,
    ttl: i64,
    client_lang: &'a str,
}

#[derive(Debug, Serialize)]
struct QuickListParams<'a> {
    version: i64,
    lang: i64,
    imei: &'a str,
}

#[derive(Debug, Serialize)]
struct QuickBodyOut<'a> {
    title: &'a str,
    params: &'a str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct QuickAddParams<'a> {
    keyword: &'a str,
    message: QuickBodyOut<'a>,
    #[serde(rename = "type")]
    kind: u8,
    imei: &'a str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct QuickUpdateParams<'a> {
    item_id: i64,
    keyword: &'a str,
    message: QuickBodyOut<'a>,
    #[serde(rename = "type")]
    kind: u8,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct QuickRemoveParams<'a> {
    item_ids: &'a [i64],
}

#[derive(Debug, Serialize)]
struct ParseLinkParams<'a> {
    link: &'a str,
    version: u8,
    imei: &'a str,
}

/// `sendLink`. 1-1: `toId` (chữ I hoa) + `mentionInfo: ""`; nhóm: `grid` + `imei`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SendLinkParams<'a> {
    msg: String,
    href: &'a str,
    src: &'a str,
    title: &'a str,
    desc: &'a str,
    thumb: &'a str,
    #[serde(rename = "type")]
    kind: u8,
    media: String,
    ttl: i64,
    client_id: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    grid: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    imei: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    to_id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mention_info: Option<&'a str>,
}

/// `msg` của `sendLink`: lời nhắn (đã có link thì giữ, chưa có thì nối `" " + link`) hoặc link.
pub fn link_message_text(link: &str, msg: Option<&str>) -> String {
    match msg.filter(|m| !m.trim().is_empty()) {
        Some(m) if m.contains(link) => m.to_owned(),
        Some(m) => format!("{m} {link}"),
        None => link.to_owned(),
    }
}

#[allow(clippy::too_many_arguments)]
fn send_link_params<'a>(
    link: &str,
    msg: Option<&str>,
    data: &'a LinkData,
    ttl: i64,
    thread_id: &'a str,
    kind: ThreadType,
    client_id: i64,
    imei: &'a str,
) -> SendLinkParams<'a> {
    let g = is_group(kind);
    SendLinkParams {
        msg: link_message_text(link, msg),
        href: &data.href,
        src: &data.src,
        title: &data.title,
        desc: &data.desc,
        thumb: &data.thumb,
        kind: 2,
        media: data.media.to_string(),
        ttl,
        client_id,
        grid: g.then_some(thread_id),
        imei: g.then_some(imei),
        to_id: (!g).then_some(thread_id),
        mention_info: (!g).then_some(""),
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct InviteBoxListParams {
    mpage: u32,
    page: u32,
    inv_per_page: u32,
    mcount: u32,
    last_group_id: Option<String>,
    #[serde(rename = "avatar_size")]
    avatar_size: u32,
    #[serde(rename = "member_avatar_size")]
    member_avatar_size: u32,
}

#[derive(Debug, Serialize)]
struct InviteJoinParams<'a> {
    grid: &'a str,
    lang: &'a str,
}

#[derive(Debug, Serialize)]
struct InviteDeleteParams {
    invitations: String,
    block: u8,
}

#[derive(Debug, Serialize)]
struct GridOut<'a> {
    grid: &'a str,
}

#[derive(Debug, Serialize)]
struct LinkInfoParams<'a> {
    link: &'a str,
    avatar_size: u32,
    member_avatar_size: u32,
    mpage: u32,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct LinkJoinParams<'a> {
    link: &'a str,
    client_lang: &'a str,
}

#[derive(Debug, Serialize)]
struct FidParams<'a> {
    fid: &'a str,
}

/// Tham số tạo nhắc hẹn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReminderOptions {
    pub title: String,
    /// Mặc định `"⏰"` như zca-js.
    pub emoji: Option<String>,
    /// ms.
    pub start_time: i64,
    /// Xem `types::conv::reminder_repeat`.
    pub repeat: i64,
}

#[derive(Debug, Serialize)]
struct TitleOut<'a> {
    title: &'a str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct UserReminderObject<'a> {
    to_uid: &'a str,
    #[serde(rename = "type")]
    kind: u8,
    color: i64,
    emoji: &'a str,
    start_time: i64,
    duration: i64,
    params: TitleOut<'a>,
    need_pin: bool,
    repeat: i64,
    creator_uid: &'a str,
    src: u8,
}

#[derive(Debug, Serialize)]
struct ObjectDataImei<'a> {
    #[serde(rename = "objectData")]
    object_data: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    imei: Option<&'a str>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct GroupReminderParams<'a> {
    grid: &'a str,
    #[serde(rename = "type")]
    kind: u8,
    color: i64,
    emoji: &'a str,
    start_time: i64,
    duration: i64,
    params: String,
    repeat: i64,
    src: u8,
    imei: &'a str,
    pin_act: u8,
}

/// Màu mặc định của nhắc hẹn (zca-js `createReminder`).
const REMINDER_COLOR: i64 = -16_245_706;
const REMINDER_EMOJI: &str = "⏰";

#[derive(Debug, Serialize)]
#[serde(untagged)]
enum CreateReminderParams<'a> {
    User(ObjectDataImei<'a>),
    Group(GroupReminderParams<'a>),
}

fn create_reminder_params<'a>(
    opts: &'a ReminderOptions,
    thread_id: &'a str,
    kind: ThreadType,
    uid: &'a str,
    imei: &'a str,
) -> Result<CreateReminderParams<'a>> {
    let emoji = opts.emoji.as_deref().unwrap_or(REMINDER_EMOJI);
    Ok(if is_group(kind) {
        CreateReminderParams::Group(GroupReminderParams {
            grid: thread_id,
            kind: 0,
            color: REMINDER_COLOR,
            emoji,
            start_time: opts.start_time,
            duration: -1,
            params: to_json(&TitleOut { title: &opts.title })?,
            repeat: opts.repeat,
            src: 1,
            imei,
            pin_act: 0,
        })
    } else {
        let object = UserReminderObject {
            to_uid: thread_id,
            kind: 0,
            color: REMINDER_COLOR,
            emoji,
            start_time: opts.start_time,
            duration: -1,
            params: TitleOut { title: &opts.title },
            need_pin: false,
            repeat: opts.repeat,
            creator_uid: uid,
            src: 1,
        };
        CreateReminderParams::User(ObjectDataImei {
            object_data: to_json(&object)?,
            imei: Some(imei),
        })
    })
}

#[derive(Debug, Serialize)]
struct UserReminderList<'a> {
    uid: &'a str,
    board_type: u8,
    page: u32,
    count: u32,
    last_id: u8,
    last_type: u8,
}

#[derive(Debug, Serialize)]
struct GroupReminderList<'a> {
    group_id: &'a str,
    board_type: u8,
    page: u32,
    count: u32,
    last_id: u8,
    last_type: u8,
}

fn list_reminder_params<'a>(
    thread_id: &str,
    kind: ThreadType,
    page: u32,
    count: u32,
    imei: &'a str,
) -> Result<ObjectDataImei<'a>> {
    Ok(if is_group(kind) {
        ObjectDataImei {
            object_data: to_json(&GroupReminderList {
                group_id: thread_id,
                board_type: 1,
                page,
                count,
                last_id: 0,
                last_type: 0,
            })?,
            imei: Some(imei),
        }
    } else {
        ObjectDataImei {
            object_data: to_json(&UserReminderList {
                uid: thread_id,
                board_type: 1,
                page,
                count,
                last_id: 0,
                last_type: 0,
            })?,
            imei: None,
        }
    })
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct RemoveUserReminder<'a> {
    uid: &'a str,
    reminder_id: &'a str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct RemoveGroupReminder<'a> {
    grid: &'a str,
    topic_id: &'a str,
    imei: &'a str,
}

// ================================================================ API

impl Zalo {
    /// POST `base?nretry=0&zpw_ver&zpw_type`, body `params=enc` (struct, giữ thứ tự khoá).
    async fn post_enc_nretry<T: Serialize>(&self, base: &str, params: &T) -> Result<Value> {
        let url = self.make_url(base, &[("nretry", "0".into())])?;
        let enc = encrypt(self, params)?;
        let resp = self
            .http
            .post(url)
            .headers(api_headers())
            .form(&[("params", enc)])
            .send()
            .await?;
        self.resolve(http::json(resp).await?, true)
    }

    // ------------------------------------------------------------ xoá hội thoại

    /// `deleteChat`: xoá hội thoại ở phía mình (`onlyMe: 1`), mọi tin tới `last`.
    pub async fn delete_chat(
        &self,
        last: &ChatLastMessage,
        thread_id: &str,
        kind: ThreadType,
    ) -> Result<()> {
        need(thread_id, "threadId")?;
        need(&last.global_msg_id, "tin cuối")?;
        let base = if is_group(kind) {
            endpoint(self, "group", "/api/group/deleteconver")?
        } else {
            endpoint(self, "chat", "/api/message/deleteconver")?
        };
        let params = delete_chat_params(last, thread_id, kind, now_ms(), &self.session.imei);
        self.post_enc_nretry(&base, &params).await?;
        Ok(())
    }

    // ------------------------------------------------------------ đánh dấu chưa đọc

    /// `getUnreadMark`.
    pub async fn get_unread_marks(&self) -> Result<UnreadMarks> {
        let base = endpoint(self, "conversation", "/api/conv/getUnreadMark")?;
        let data = get_enc(self, &base, &Map::new()).await?;
        UnreadMarks::from_response(data).map_err(|e| Error::Decode(format!("getUnreadMark: {e}")))
    }

    /// `addUnreadMark` / `removeUnreadMark`.
    pub async fn set_unread_mark(
        &self,
        thread_id: &str,
        kind: ThreadType,
        marked: bool,
    ) -> Result<()> {
        need(thread_id, "threadId")?;
        let now = now_ms();
        let (path, param) = if marked {
            (
                "/api/conv/addUnreadMark",
                add_unread_param(thread_id, kind, now, &self.session.imei)?,
            )
        } else {
            (
                "/api/conv/removeUnreadMark",
                remove_unread_param(thread_id, kind, now)?,
            )
        };
        let base = endpoint(self, "conversation", path)?;
        post_enc(self, &base, &ParamWrap { param }).await?;
        Ok(())
    }

    // ------------------------------------------------------------ lưu trữ

    /// `getArchivedChatList`.
    pub async fn get_archived_chat_list(&self) -> Result<ArchivedChatList> {
        let base = endpoint(self, "label", "/api/archivedchat/list")?;
        let params = VersionImei {
            version: 1,
            imei: &self.session.imei,
        };
        decode("getArchivedChatList", get_enc(self, &base, &params).await?)
    }

    /// `updateArchivedChatList`: lưu trữ (`archived = true`) / bỏ lưu trữ.
    pub async fn update_archived_chat_list(
        &self,
        archived: bool,
        thread_id: &str,
        kind: ThreadType,
    ) -> Result<UpdateArchivedResponse> {
        need(thread_id, "threadId")?;
        let base = endpoint(self, "label", "/api/archivedchat/update")?;
        let params = UpdateArchivedParams {
            action_type: if archived { 0 } else { 1 },
            ids: vec![ArchiveTarget {
                id: thread_id,
                kind: u8::from(is_group(kind)),
            }],
            imei: &self.session.imei,
            version: now_ms(),
        };
        let data = post_enc(self, &base, &params).await?;
        Ok(serde_json::from_value(data).unwrap_or_default())
    }

    // ------------------------------------------------------------ ẩn trò chuyện

    /// `getHiddenConversations` (kèm hash mã PIN — không in ra).
    pub async fn get_hidden_conversations(&self) -> Result<HiddenConversations> {
        let base = endpoint(self, "conversation", "/api/hiddenconvers/get-all")?;
        let params = ImeiOnly {
            imei: &self.session.imei,
        };
        decode(
            "getHiddenConversations",
            get_enc(self, &base, &params).await?,
        )
    }

    /// `setHiddenConversations`: ẩn / bỏ ẩn các hội thoại cùng loại.
    pub async fn set_hidden_conversations<S: AsRef<str>>(
        &self,
        hidden: bool,
        thread_ids: &[S],
        kind: ThreadType,
    ) -> Result<()> {
        if thread_ids.is_empty() {
            return Err(missing("threadId"));
        }
        let base = endpoint(self, "conversation", "/api/hiddenconvers/add-remove")?;
        let params = hidden_params(hidden, thread_ids, kind, &self.session.imei)?;
        post_enc(self, &base, &params).await?;
        Ok(())
    }

    /// `updateHiddenConversPin`: đặt / đổi mã PIN 4 số (gửi MD5 hex, không gửi PIN thô).
    pub async fn update_hidden_convers_pin(&self, pin: &str) -> Result<()> {
        if !is_valid_pin(pin) {
            return Err(invalid("mã PIN phải gồm đúng 4 chữ số"));
        }
        let base = endpoint(self, "conversation", "/api/hiddenconvers/update-pin")?;
        let params = NewPinParams {
            new_pin: pin_hash(pin),
            imei: &self.session.imei,
        };
        get_enc(self, &base, &params).await?;
        Ok(())
    }

    /// `resetHiddenConversPin`: xoá mã PIN (Zalo bỏ ẩn mọi hội thoại).
    pub async fn reset_hidden_convers_pin(&self) -> Result<()> {
        let base = endpoint(self, "conversation", "/api/hiddenconvers/reset")?;
        get_enc(self, &base, &Map::new()).await?;
        Ok(())
    }

    // ------------------------------------------------------------ tin tự xoá

    /// `getAutoDeleteChat`.
    pub async fn get_auto_delete_chat(&self) -> Result<AutoDeleteChats> {
        let base = endpoint(self, "conversation", "/api/conv/autodelete/getConvers")?;
        decode(
            "getAutoDeleteChat",
            get_enc(self, &base, &Map::new()).await?,
        )
    }

    /// `updateAutoDeleteChat`: `ttl` ms ∈ {0, 1 ngày, 7 ngày, 14 ngày} (`types::conv::chat_ttl`).
    pub async fn update_auto_delete_chat(
        &self,
        ttl: i64,
        thread_id: &str,
        kind: ThreadType,
    ) -> Result<()> {
        need(thread_id, "threadId")?;
        if !chat_ttl::is_valid(ttl) {
            return Err(invalid("thời gian tự xoá chỉ được 1, 7 hoặc 14 ngày"));
        }
        let base = endpoint(self, "conversation", "/api/conv/autodelete/updateConvers")?;
        let params = AutoDeleteParams {
            thread_id,
            is_group: u8::from(is_group(kind)),
            ttl,
            client_lang: &self.session.language,
        };
        post_enc(self, &base, &params).await?;
        Ok(())
    }

    // ------------------------------------------------------------ tắt thông báo

    /// `getMute`: các hội thoại đang tắt thông báo.
    pub async fn get_mute(&self) -> Result<MuteList> {
        let base = endpoint(self, "profile", "/api/social/profile/getmute")?;
        let params = ImeiOnly {
            imei: &self.session.imei,
        };
        decode("getMute", get_enc(self, &base, &params).await?)
    }

    // ------------------------------------------------------------ tin nhắn nhanh

    /// `getQuickMessageList`.
    pub async fn get_quick_message_list(&self) -> Result<QuickMessageList> {
        let base = endpoint(self, "quick_message", "/api/quickmessage/list")?;
        let params = QuickListParams {
            version: 0,
            lang: 0,
            imei: &self.session.imei,
        };
        decode("getQuickMessageList", get_enc(self, &base, &params).await?)
    }

    /// `addQuickMessage` (chỉ chữ; Zalo có thể trả 821 khi quá số lượng).
    pub async fn add_quick_message(&self, keyword: &str, text: &str) -> Result<QuickMessageSaved> {
        need(keyword, "từ khoá")?;
        need(text, "nội dung")?;
        let base = endpoint(self, "quick_message", "/api/quickmessage/create")?;
        let params = QuickAddParams {
            keyword,
            message: QuickBodyOut {
                title: text,
                params: "",
            },
            kind: 0,
            imei: &self.session.imei,
        };
        decode("addQuickMessage", get_enc(self, &base, &params).await?)
    }

    /// `updateQuickMessage` (chỉ chữ; 212 = không còn tin này).
    pub async fn update_quick_message(
        &self,
        item_id: i64,
        keyword: &str,
        text: &str,
    ) -> Result<QuickMessageSaved> {
        need(keyword, "từ khoá")?;
        need(text, "nội dung")?;
        let base = endpoint(self, "quick_message", "/api/quickmessage/update")?;
        let params = QuickUpdateParams {
            item_id,
            keyword,
            message: QuickBodyOut {
                title: text,
                params: "",
            },
            kind: 0,
        };
        decode("updateQuickMessage", get_enc(self, &base, &params).await?)
    }

    /// `removeQuickMessage`.
    pub async fn remove_quick_message(&self, item_ids: &[i64]) -> Result<()> {
        if item_ids.is_empty() {
            return Err(missing("id tin nhắn nhanh"));
        }
        let base = endpoint(self, "quick_message", "/api/quickmessage/delete")?;
        get_enc(self, &base, &QuickRemoveParams { item_ids }).await?;
        Ok(())
    }

    // ------------------------------------------------------------ link

    /// `parseLink`: tiêu đề / mô tả / ảnh của một URL (Zalo tải trang hộ).
    pub async fn parse_link(&self, link: &str) -> Result<ParsedLink> {
        need(link, "link")?;
        let base = endpoint(self, "file", "/api/message/parselink")?;
        let params = ParseLinkParams {
            link,
            version: 1,
            imei: &self.session.imei,
        };
        decode("parseLink", get_enc(self, &base, &params).await?)
    }

    /// `sendLink` với kết quả `parseLink` có sẵn (`data`). `msg` = lời nhắn tuỳ chọn.
    #[allow(clippy::too_many_arguments)]
    pub async fn send_link_with(
        &self,
        link: &str,
        msg: Option<&str>,
        data: &LinkData,
        ttl: i64,
        thread_id: &str,
        kind: ThreadType,
        client_id: i64,
    ) -> Result<MessageRef> {
        need(link, "link")?;
        need(thread_id, "threadId")?;
        let base = if is_group(kind) {
            endpoint(self, "group", "/api/group/sendlink")?
        } else {
            endpoint(self, "chat", "/api/message/link")?
        };
        let params = send_link_params(
            link,
            msg,
            data,
            ttl,
            thread_id,
            kind,
            client_id,
            &self.session.imei,
        );
        let data = self.post_enc_nretry(&base, &params).await?;
        Ok(MessageRef {
            msg_id: parse_msg_id(&data)?,
            cli_msg_id: client_id.to_string(),
        })
    }

    // ------------------------------------------------------------ lời mời vào nhóm

    /// `getGroupInviteBoxList` (trang `page` từ 0, 12 lời mời/trang).
    pub async fn get_group_invite_box_list(&self, page: u32) -> Result<GroupInviteBoxList> {
        let base = endpoint(self, "group", "/api/group/inv-box/list")?;
        let params = InviteBoxListParams {
            mpage: 1,
            page,
            inv_per_page: 12,
            mcount: 10,
            last_group_id: None,
            avatar_size: 120,
            member_avatar_size: 120,
        };
        decode(
            "getGroupInviteBoxList",
            get_enc(self, &base, &params).await?,
        )
    }

    /// `joinGroupInviteBox`: đồng ý lời mời vào nhóm.
    pub async fn join_group_invite_box(&self, group_id: &str) -> Result<()> {
        need(group_id, "groupId")?;
        let base = endpoint(self, "group", "/api/group/inv-box/join")?;
        let params = InviteJoinParams {
            grid: group_id,
            lang: &self.session.language,
        };
        get_enc(self, &base, &params).await?;
        Ok(())
    }

    /// `deleteGroupInviteBox`: từ chối lời mời (`block` = chặn lời mời sau này từ nhóm đó).
    pub async fn delete_group_invite_box<S: AsRef<str>>(
        &self,
        group_ids: &[S],
        block: bool,
    ) -> Result<DeleteGroupInviteResponse> {
        if group_ids.is_empty() {
            return Err(missing("groupId"));
        }
        let base = endpoint(self, "group", "/api/group/inv-box/mdel-inv")?;
        let list: Vec<GridOut> = group_ids
            .iter()
            .map(|g| GridOut { grid: g.as_ref() })
            .collect();
        let params = InviteDeleteParams {
            invitations: to_json(&list)?,
            block: u8::from(block),
        };
        let data = get_enc(self, &base, &params).await?;
        Ok(serde_json::from_value(data).unwrap_or_default())
    }

    /// `getGroupLinkInfo`: xem trước nhóm từ link mời.
    pub async fn get_group_link_info(&self, link: &str) -> Result<GroupInfo> {
        need(link, "link")?;
        let base = endpoint(self, "group", "/api/group/link/ginfo")?;
        let params = LinkInfoParams {
            link,
            avatar_size: 120,
            member_avatar_size: 120,
            mpage: 1,
        };
        decode("getGroupLinkInfo", get_enc(self, &base, &params).await?)
    }

    /// `joinGroupLink`. Lỗi [`JOIN_LINK_NEEDS_APPROVAL`] (240) = đã gửi yêu cầu chờ duyệt,
    /// [`ALREADY_MEMBER`] (178) = đã ở trong nhóm.
    pub async fn join_group_link(&self, link: &str) -> Result<()> {
        need(link, "link")?;
        let base = endpoint(self, "group", "/api/group/link/join")?;
        let params = LinkJoinParams {
            link,
            client_lang: &self.session.language,
        };
        get_enc(self, &base, &params).await?;
        Ok(())
    }

    // ------------------------------------------------------------ lời mời kết bạn

    /// `rejectFriendRequest`: từ chối lời mời kết bạn của `friend_id`.
    pub async fn reject_friend_request(&self, friend_id: &str) -> Result<()> {
        need(friend_id, "friendId")?;
        let base = endpoint(self, "friend", "/api/friend/reject")?;
        post_enc(self, &base, &FidParams { fid: friend_id }).await?;
        Ok(())
    }

    /// `undoFriendRequest`: thu hồi lời mời mình đã gửi cho `friend_id`.
    pub async fn undo_friend_request(&self, friend_id: &str) -> Result<()> {
        need(friend_id, "friendId")?;
        let base = endpoint(self, "friend", "/api/friend/undo")?;
        post_enc(self, &base, &FidParams { fid: friend_id }).await?;
        Ok(())
    }

    // ------------------------------------------------------------ nhắc hẹn

    /// `getListReminder` (trang từ 1).
    pub async fn get_list_reminder(
        &self,
        thread_id: &str,
        kind: ThreadType,
        page: u32,
        count: u32,
    ) -> Result<Vec<Reminder>> {
        need(thread_id, "threadId")?;
        let base = if is_group(kind) {
            endpoint(self, "group_board", "/api/board/listReminder")?
        } else {
            endpoint(self, "group_board", "/api/board/oneone/list")?
        };
        let params = list_reminder_params(thread_id, kind, page, count, &self.session.imei)?;
        let data = get_enc(self, &base, &params).await?;
        parse_reminder_list(data).map_err(|e| Error::Decode(format!("getListReminder: {e}")))
    }

    /// `createReminder`.
    pub async fn create_reminder(
        &self,
        opts: &ReminderOptions,
        thread_id: &str,
        kind: ThreadType,
    ) -> Result<Reminder> {
        need(thread_id, "threadId")?;
        need(&opts.title, "tiêu đề")?;
        let base = if is_group(kind) {
            endpoint(self, "group_board", "/api/board/topic/createv2")?
        } else {
            endpoint(self, "group_board", "/api/board/oneone/create")?
        };
        let params =
            create_reminder_params(opts, thread_id, kind, &self.session.uid, &self.session.imei)?;
        let data = post_enc(self, &base, &params).await?;
        Ok(serde_json::from_value(data).unwrap_or_default())
    }

    /// `removeReminder`.
    pub async fn remove_reminder(
        &self,
        reminder_id: &str,
        thread_id: &str,
        kind: ThreadType,
    ) -> Result<()> {
        need(reminder_id, "reminderId")?;
        need(thread_id, "threadId")?;
        if is_group(kind) {
            let base = endpoint(self, "group_board", "/api/board/topic/remove")?;
            let params = RemoveGroupReminder {
                grid: thread_id,
                topic_id: reminder_id,
                imei: &self.session.imei,
            };
            post_enc(self, &base, &params).await?;
        } else {
            let base = endpoint(self, "group_board", "/api/board/oneone/remove")?;
            let params = RemoveUserReminder {
                uid: thread_id,
                reminder_id,
            };
            post_enc(self, &base, &params).await?;
        }
        Ok(())
    }
}

// ================================================================ test

#[cfg(test)]
mod tests {
    use super::*;

    fn s<T: Serialize>(v: &T) -> String {
        serde_json::to_string(v).unwrap()
    }

    #[test]
    fn delete_chat_json() {
        let last = ChatLastMessage {
            owner_id: "5".into(),
            cli_msg_id: "6".into(),
            global_msg_id: "7".into(),
        };
        assert_eq!(
            s(&delete_chat_params(
                &last,
                "9",
                ThreadType::User,
                100,
                "IMEI"
            )),
            r#"{"toid":"9","cliMsgId":"100","conver":{"ownerId":"5","cliMsgId":"6","globalMsgId":"7"},"onlyMe":1,"imei":"IMEI"}"#
        );
        assert_eq!(
            s(&delete_chat_params(
                &last,
                "9",
                ThreadType::Group,
                100,
                "IMEI"
            )),
            r#"{"grid":"9","cliMsgId":"100","conver":{"ownerId":"5","cliMsgId":"6","globalMsgId":"7"},"onlyMe":1,"imei":"IMEI"}"#
        );
    }

    #[test]
    fn unread_mark_json() {
        assert_eq!(
            add_unread_param("9", ThreadType::User, 100, "IMEI").unwrap(),
            r#"{"convsUser":[{"id":"9","cliMsgId":"100","fromUid":"0","ts":100}],"convsGroup":[],"imei":"IMEI"}"#
        );
        assert_eq!(
            add_unread_param("9", ThreadType::Group, 100, "IMEI").unwrap(),
            r#"{"convsGroup":[{"id":"9","cliMsgId":"100","fromUid":"0","ts":100}],"convsUser":[],"imei":"IMEI"}"#
        );
        assert_eq!(
            remove_unread_param("9", ThreadType::User, 100).unwrap(),
            r#"{"convsUser":["9"],"convsGroup":[],"convsUserData":[{"id":"9","ts":100}],"convsGroupData":[]}"#
        );
        assert_eq!(
            remove_unread_param("9", ThreadType::Group, 100).unwrap(),
            r#"{"convsGroup":["9"],"convsUser":[],"convsGroupData":[{"id":"9","ts":100}],"convsUserData":[]}"#
        );
        assert_eq!(s(&ParamWrap { param: "{}".into() }), r#"{"param":"{}"}"#);
    }

    #[test]
    fn archive_hidden_autodelete_json() {
        let p = UpdateArchivedParams {
            action_type: 0,
            ids: vec![ArchiveTarget { id: "9", kind: 1 }],
            imei: "IMEI",
            version: 100,
        };
        assert_eq!(
            s(&p),
            r#"{"actionType":0,"ids":[{"id":"9","type":1}],"imei":"IMEI","version":100}"#
        );
        assert_eq!(
            s(&hidden_params(true, &["1", "2"], ThreadType::Group, "IMEI").unwrap()),
            r#"{"add_threads":"[{\"thread_id\":\"1\",\"is_group\":1},{\"thread_id\":\"2\",\"is_group\":1}]","del_threads":"[]","imei":"IMEI"}"#
        );
        assert_eq!(
            s(&hidden_params(false, &["1"], ThreadType::User, "IMEI").unwrap()),
            r#"{"del_threads":"[{\"thread_id\":\"1\",\"is_group\":0}]","add_threads":"[]","imei":"IMEI"}"#
        );
        assert_eq!(
            s(&AutoDeleteParams {
                thread_id: "9",
                is_group: 0,
                ttl: chat_ttl::ONE_DAY,
                client_lang: "vi"
            }),
            r#"{"threadId":"9","isGroup":0,"ttl":86400000,"clientLang":"vi"}"#
        );
        assert_eq!(
            s(&NewPinParams {
                new_pin: pin_hash("0000"),
                imei: "IMEI"
            }),
            r#"{"new_pin":"4a7d1ed414474e4033ac29ccb8653d9b","imei":"IMEI"}"#
        );
    }

    #[test]
    fn quick_and_link_json() {
        assert_eq!(
            s(&QuickAddParams {
                keyword: "chao",
                message: QuickBodyOut {
                    title: "Xin chào",
                    params: ""
                },
                kind: 0,
                imei: "IMEI"
            }),
            r#"{"keyword":"chao","message":{"title":"Xin chào","params":""},"type":0,"imei":"IMEI"}"#
        );
        assert_eq!(
            s(&QuickUpdateParams {
                item_id: 5,
                keyword: "k",
                message: QuickBodyOut {
                    title: "t",
                    params: ""
                },
                kind: 0
            }),
            r#"{"itemId":5,"keyword":"k","message":{"title":"t","params":""},"type":0}"#
        );
        assert_eq!(
            s(&QuickRemoveParams { item_ids: &[1, 2] }),
            r#"{"itemIds":[1,2]}"#
        );
        assert_eq!(link_message_text("https://a.b", None), "https://a.b");
        assert_eq!(link_message_text("https://a.b", Some("  ")), "https://a.b");
        assert_eq!(
            link_message_text("https://a.b", Some("xem https://a.b nhé")),
            "xem https://a.b nhé"
        );
        assert_eq!(
            link_message_text("https://a.b", Some("xem")),
            "xem https://a.b"
        );
        let data = LinkData {
            thumb: "t".into(),
            title: "T".into(),
            desc: "d".into(),
            src: "a.b".into(),
            href: "https://a.b/".into(),
            media: serde_json::json!({"type": 0}),
            stream_icon: String::new(),
        };
        assert_eq!(
            s(&send_link_params(
                "https://a.b",
                None,
                &data,
                0,
                "9",
                ThreadType::User,
                100,
                "IMEI"
            )),
            r#"{"msg":"https://a.b","href":"https://a.b/","src":"a.b","title":"T","desc":"d","thumb":"t","type":2,"media":"{\"type\":0}","ttl":0,"clientId":100,"toId":"9","mentionInfo":""}"#
        );
        assert_eq!(
            s(&send_link_params(
                "https://a.b",
                Some("hi"),
                &data,
                0,
                "9",
                ThreadType::Group,
                100,
                "IMEI"
            )),
            r#"{"msg":"hi https://a.b","href":"https://a.b/","src":"a.b","title":"T","desc":"d","thumb":"t","type":2,"media":"{\"type\":0}","ttl":0,"clientId":100,"grid":"9","imei":"IMEI"}"#
        );
    }

    #[test]
    fn invite_json() {
        assert_eq!(
            s(&InviteBoxListParams {
                mpage: 1,
                page: 0,
                inv_per_page: 12,
                mcount: 10,
                last_group_id: None,
                avatar_size: 120,
                member_avatar_size: 120
            }),
            r#"{"mpage":1,"page":0,"invPerPage":12,"mcount":10,"lastGroupId":null,"avatar_size":120,"member_avatar_size":120}"#
        );
        let list = [GridOut { grid: "1" }, GridOut { grid: "2" }];
        assert_eq!(
            s(&InviteDeleteParams {
                invitations: to_json(&list).unwrap(),
                block: 0
            }),
            r#"{"invitations":"[{\"grid\":\"1\"},{\"grid\":\"2\"}]","block":0}"#
        );
        assert_eq!(
            s(&LinkJoinParams {
                link: "https://zalo.me/g/abc",
                client_lang: "vi"
            }),
            r#"{"link":"https://zalo.me/g/abc","clientLang":"vi"}"#
        );
    }

    #[test]
    fn reminder_json() {
        let opts = ReminderOptions {
            title: "Họp".into(),
            emoji: None,
            start_time: 1_700_000_000_000,
            repeat: 2,
        };
        assert_eq!(
            s(&create_reminder_params(&opts, "9", ThreadType::User, "1", "IMEI").unwrap()),
            r#"{"objectData":"{\"toUid\":\"9\",\"type\":0,\"color\":-16245706,\"emoji\":\"⏰\",\"startTime\":1700000000000,\"duration\":-1,\"params\":{\"title\":\"Họp\"},\"needPin\":false,\"repeat\":2,\"creatorUid\":\"1\",\"src\":1}","imei":"IMEI"}"#
        );
        assert_eq!(
            s(&create_reminder_params(&opts, "9", ThreadType::Group, "1", "IMEI").unwrap()),
            r#"{"grid":"9","type":0,"color":-16245706,"emoji":"⏰","startTime":1700000000000,"duration":-1,"params":"{\"title\":\"Họp\"}","repeat":2,"src":1,"imei":"IMEI","pinAct":0}"#
        );
        assert_eq!(
            s(&list_reminder_params("9", ThreadType::User, 1, 20, "IMEI").unwrap()),
            r#"{"objectData":"{\"uid\":\"9\",\"board_type\":1,\"page\":1,\"count\":20,\"last_id\":0,\"last_type\":0}"}"#
        );
        assert_eq!(
            s(&list_reminder_params("9", ThreadType::Group, 1, 20, "IMEI").unwrap()),
            r#"{"objectData":"{\"group_id\":\"9\",\"board_type\":1,\"page\":1,\"count\":20,\"last_id\":0,\"last_type\":0}","imei":"IMEI"}"#
        );
        assert_eq!(
            s(&RemoveUserReminder {
                uid: "9",
                reminder_id: "r"
            }),
            r#"{"uid":"9","reminderId":"r"}"#
        );
        assert_eq!(
            s(&RemoveGroupReminder {
                grid: "9",
                topic_id: "r",
                imei: "IMEI"
            }),
            r#"{"grid":"9","topicId":"r","imei":"IMEI"}"#
        );
    }
}
