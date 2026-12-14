//! Bình chọn, bảng tin nhóm, ghi chú, thẻ phân loại hội thoại: getPollDetail, votePoll,
//! createPoll, lockPoll, addPollOptions, getListBoard, createNote, getLabels, updateLabels
//! (`docs/protocol-notes.md` mục 6.7).

use serde::Serialize;

use super::Zalo;
use super::friend::{decode, endpoint, get_enc, missing, post_enc};
use crate::types::board::{
    CreatePollOptions, LabelData, Labels, ListBoard, PollDetail, TopicDetail, VotePollResponse,
};
use crate::{Error, Result};

// ------------------------------------------------------------ tham số (thứ tự như zca-js)

#[derive(Debug, Serialize)]
struct PollIdParams<'a> {
    poll_id: i64,
    imei: &'a str,
}

#[derive(Debug, Serialize)]
struct VoteParams<'a> {
    poll_id: i64,
    /// Rỗng = rút phiếu.
    option_ids: &'a [i64],
    imei: &'a str,
}

/// Một phương án mới của `addPollOptions` (`{voted, content}`).
#[derive(Debug, Serialize)]
struct NewPollOption<'a> {
    voted: bool,
    content: &'a str,
}

/// `addPollOptions` — **không** có `imei` (như zca-js).
#[derive(Debug, Serialize)]
struct AddPollOptionsParams<'a> {
    poll_id: i64,
    /// Chuỗi JSON `[{voted, content}]`.
    new_options: String,
    /// Phương án mình đang chọn (giữ nguyên phiếu).
    voted_option_ids: &'a [i64],
}

fn add_poll_options_params<'a>(
    poll_id: i64,
    options: &[String],
    voted_option_ids: &'a [i64],
) -> Result<AddPollOptionsParams<'a>> {
    let list: Vec<NewPollOption> = options
        .iter()
        .map(|c| NewPollOption {
            voted: false,
            content: c,
        })
        .collect();
    Ok(AddPollOptionsParams {
        poll_id,
        new_options: serde_json::to_string(&list).map_err(|e| Error::Decode(e.to_string()))?,
        voted_option_ids,
    })
}

#[derive(Debug, Serialize)]
struct CreatePollParams<'a> {
    group_id: &'a str,
    question: &'a str,
    options: &'a [String],
    expired_time: i64,
    #[serde(rename = "pinAct")]
    pin_act: bool,
    allow_multi_choices: bool,
    allow_add_new_option: bool,
    is_hide_vote_preview: bool,
    is_anonymous: bool,
    poll_type: u8,
    src: u8,
    imei: &'a str,
}

#[derive(Debug, Serialize)]
struct ListBoardParams<'a> {
    group_id: &'a str,
    board_type: u8,
    page: u32,
    count: u32,
    last_id: u8,
    last_type: u8,
    imei: &'a str,
}

#[derive(Debug, Serialize)]
struct NoteTitle<'a> {
    title: &'a str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct CreateNoteParams<'a> {
    grid: &'a str,
    #[serde(rename = "type")]
    kind: u8,
    color: i64,
    emoji: &'a str,
    start_time: i64,
    duration: i64,
    /// Chuỗi JSON `{"title": ...}`.
    params: String,
    repeat: u8,
    src: u8,
    imei: &'a str,
    pin_act: u8,
}

#[derive(Debug, Serialize)]
struct ImeiOnly<'a> {
    imei: &'a str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct UpdateLabelsParams<'a> {
    /// Chuỗi JSON `[LabelData...]`.
    label_data: String,
    version: i64,
    imei: &'a str,
}

fn create_poll_params<'a>(
    group_id: &'a str,
    o: &'a CreatePollOptions,
    imei: &'a str,
) -> CreatePollParams<'a> {
    CreatePollParams {
        group_id,
        question: &o.question,
        options: &o.options,
        expired_time: o.expired_time.max(0),
        pin_act: false,
        allow_multi_choices: o.allow_multi_choices,
        allow_add_new_option: o.allow_add_new_option,
        is_hide_vote_preview: o.hide_vote_preview,
        is_anonymous: o.is_anonymous,
        poll_type: 0,
        src: 1,
        imei,
    }
}

fn create_note_params<'a>(
    group_id: &'a str,
    title: &str,
    pin: bool,
    imei: &'a str,
) -> Result<CreateNoteParams<'a>> {
    Ok(CreateNoteParams {
        grid: group_id,
        kind: 0,
        color: -16_777_216,
        emoji: "",
        start_time: -1,
        duration: -1,
        params: serde_json::to_string(&NoteTitle { title })
            .map_err(|e| Error::Decode(e.to_string()))?,
        repeat: 0,
        src: 1,
        imei,
        pin_act: u8::from(pin),
    })
}

// ------------------------------------------------------------ API

impl Zalo {
    /// `getPollDetail` (POST `group[0]/api/poll/detail`). Chỉ đọc.
    pub async fn get_poll_detail(&self, poll_id: i64) -> Result<PollDetail> {
        if poll_id <= 0 {
            return Err(missing("poll id"));
        }
        let base = endpoint(self, "group", "/api/poll/detail")?;
        let params = PollIdParams {
            poll_id,
            imei: &self.session.imei,
        };
        let data = post_enc(self, &base, &params).await?;
        decode("getPollDetail", data)
    }

    /// `votePoll` (GET `group[0]/api/poll/vote`): `option_ids` là toàn bộ lựa chọn của mình
    /// (rỗng = rút phiếu).
    pub async fn vote_poll(&self, poll_id: i64, option_ids: &[i64]) -> Result<VotePollResponse> {
        if poll_id <= 0 {
            return Err(missing("poll id"));
        }
        let base = endpoint(self, "group", "/api/poll/vote")?;
        let params = VoteParams {
            poll_id,
            option_ids,
            imei: &self.session.imei,
        };
        let data = get_enc(self, &base, &params).await?;
        decode("votePoll", data)
    }

    /// `createPoll` (POST `group[0]/api/poll/create`).
    pub async fn create_poll(
        &self,
        group_id: &str,
        opts: &CreatePollOptions,
    ) -> Result<PollDetail> {
        if group_id.is_empty() || opts.question.trim().is_empty() || opts.options.is_empty() {
            return Err(missing("group id / câu hỏi / phương án"));
        }
        let base = endpoint(self, "group", "/api/poll/create")?;
        let params = create_poll_params(group_id, opts, &self.session.imei);
        let data = post_enc(self, &base, &params).await?;
        decode("createPoll", data)
    }

    /// `lockPoll` (POST `group[0]/api/poll/end`): khoá bình chọn.
    pub async fn lock_poll(&self, poll_id: i64) -> Result<()> {
        if poll_id <= 0 {
            return Err(missing("poll id"));
        }
        let base = endpoint(self, "group", "/api/poll/end")?;
        let params = PollIdParams {
            poll_id,
            imei: &self.session.imei,
        };
        post_enc(self, &base, &params).await?;
        Ok(())
    }

    /// `addPollOptions` (GET `group[0]/api/poll/option/add`): thêm phương án (chưa ai chọn) vào
    /// bình chọn. `voted_option_ids` = các phương án mình đang chọn (zca-js gửi kèm để giữ
    /// phiếu). Trả danh sách phương án mới.
    pub async fn add_poll_options(
        &self,
        poll_id: i64,
        options: &[String],
        voted_option_ids: &[i64],
    ) -> Result<VotePollResponse> {
        if poll_id <= 0 || options.is_empty() {
            return Err(missing("poll id / phương án"));
        }
        let base = endpoint(self, "group", "/api/poll/option/add")?;
        let params = add_poll_options_params(poll_id, options, voted_option_ids)?;
        let data = get_enc(self, &base, &params).await?;
        decode("addPollOptions", data)
    }

    /// `getListBoard` (GET `group_board[0]/api/board/list`): tin ghim, ghi chú, bình chọn của
    /// nhóm. Chỉ đọc.
    pub async fn get_list_board(&self, group_id: &str, page: u32, count: u32) -> Result<ListBoard> {
        if group_id.is_empty() {
            return Err(missing("group id"));
        }
        let base = endpoint(self, "group_board", "/api/board/list")?;
        let params = ListBoardParams {
            group_id,
            board_type: 0,
            page: page.max(1),
            count: count.max(1),
            last_id: 0,
            last_type: 0,
            imei: &self.session.imei,
        };
        let data = get_enc(self, &base, &params).await?;
        decode("getListBoard", data)
    }

    /// `createNote` (POST `group_board[0]/api/board/topic/createv2`). `pin` = ghim lên đầu.
    pub async fn create_note(&self, group_id: &str, title: &str, pin: bool) -> Result<TopicDetail> {
        if group_id.is_empty() || title.trim().is_empty() {
            return Err(missing("group id / nội dung ghi chú"));
        }
        let base = endpoint(self, "group_board", "/api/board/topic/createv2")?;
        let params = create_note_params(group_id, title, pin, &self.session.imei)?;
        let data = post_enc(self, &base, &params).await?;
        decode("createNote", data)
    }

    /// `getLabels` (GET `label[0]/api/convlabel/get`). Chỉ đọc.
    pub async fn get_labels(&self) -> Result<Labels> {
        let base = endpoint(self, "label", "/api/convlabel/get")?;
        let data = get_enc(
            self,
            &base,
            &ImeiOnly {
                imei: &self.session.imei,
            },
        )
        .await?;
        decode("getLabels", data)
    }

    /// `updateLabels` (POST `label[0]/api/convlabel/update`): ghi **toàn bộ** danh sách thẻ.
    /// `version` phải là phiên bản hiện tại (từ [`Self::get_labels`]); trả danh sách mới.
    pub async fn update_labels(&self, labels: &[LabelData], version: i64) -> Result<Labels> {
        let base = endpoint(self, "label", "/api/convlabel/update")?;
        let params = UpdateLabelsParams {
            label_data: serde_json::to_string(labels).map_err(|e| Error::Decode(e.to_string()))?,
            version,
            imei: &self.session.imei,
        };
        let data = post_enc(self, &base, &params).await?;
        decode("updateLabels", data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn poll_params_json() {
        let p = PollIdParams {
            poll_id: 7,
            imei: "IMEI",
        };
        assert_eq!(
            serde_json::to_string(&p).unwrap(),
            r#"{"poll_id":7,"imei":"IMEI"}"#
        );
        let v = VoteParams {
            poll_id: 7,
            option_ids: &[1, 2],
            imei: "IMEI",
        };
        assert_eq!(
            serde_json::to_string(&v).unwrap(),
            r#"{"poll_id":7,"option_ids":[1,2],"imei":"IMEI"}"#
        );
        let v = VoteParams {
            poll_id: 7,
            option_ids: &[],
            imei: "IMEI",
        };
        assert!(
            serde_json::to_string(&v)
                .unwrap()
                .contains(r#""option_ids":[]"#)
        );
        let o = CreatePollOptions {
            question: "Đi đâu?".into(),
            options: vec!["A".into(), "B".into()],
            expired_time: 0,
            allow_multi_choices: true,
            allow_add_new_option: false,
            hide_vote_preview: false,
            is_anonymous: true,
        };
        assert_eq!(
            serde_json::to_string(&create_poll_params("5", &o, "IMEI")).unwrap(),
            r#"{"group_id":"5","question":"Đi đâu?","options":["A","B"],"expired_time":0,"pinAct":false,"allow_multi_choices":true,"allow_add_new_option":false,"is_hide_vote_preview":false,"is_anonymous":true,"poll_type":0,"src":1,"imei":"IMEI"}"#
        );
    }

    #[test]
    fn add_poll_options_json() {
        let p =
            add_poll_options_params(7, &["Đà Lạt".into(), "Nói \"không\"".into()], &[3]).unwrap();
        assert_eq!(
            serde_json::to_string(&p).unwrap(),
            r#"{"poll_id":7,"new_options":"[{\"voted\":false,\"content\":\"Đà Lạt\"},{\"voted\":false,\"content\":\"Nói \\\"không\\\"\"}]","voted_option_ids":[3]}"#
        );
        let p = add_poll_options_params(7, &["A".into()], &[]).unwrap();
        assert!(
            serde_json::to_string(&p)
                .unwrap()
                .ends_with(r#""voted_option_ids":[]}"#)
        );
    }

    #[test]
    fn board_params_json() {
        let p = ListBoardParams {
            group_id: "5",
            board_type: 0,
            page: 1,
            count: 20,
            last_id: 0,
            last_type: 0,
            imei: "IMEI",
        };
        assert_eq!(
            serde_json::to_string(&p).unwrap(),
            r#"{"group_id":"5","board_type":0,"page":1,"count":20,"last_id":0,"last_type":0,"imei":"IMEI"}"#
        );
        let n = create_note_params("5", "Họp \"9h\"", true, "IMEI").unwrap();
        assert_eq!(
            serde_json::to_string(&n).unwrap(),
            r#"{"grid":"5","type":0,"color":-16777216,"emoji":"","startTime":-1,"duration":-1,"params":"{\"title\":\"Họp \\\"9h\\\"\"}","repeat":0,"src":1,"imei":"IMEI","pinAct":1}"#
        );
    }

    #[test]
    fn labels_params_json() {
        let l = LabelData {
            id: 1,
            text: "Khách".into(),
            text_key: String::new(),
            conversations: vec!["g5".into()],
            color: "#FF6905".into(),
            offset: 0,
            emoji: String::new(),
            create_time: 1,
            extra: Default::default(),
        };
        let p = UpdateLabelsParams {
            label_data: serde_json::to_string(&[l]).unwrap(),
            version: 3,
            imei: "IMEI",
        };
        assert_eq!(
            serde_json::to_string(&p).unwrap(),
            r##"{"labelData":"[{\"id\":1,\"text\":\"Khách\",\"textKey\":\"\",\"conversations\":[\"g5\"],\"color\":\"#FF6905\",\"offset\":0,\"emoji\":\"\",\"createTime\":1}]","version":3,"imei":"IMEI"}"##
        );
    }
}
