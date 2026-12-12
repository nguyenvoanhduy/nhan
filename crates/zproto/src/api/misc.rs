//! Tiện ích: getStickers, getStickersDetail, getPinConversations, setPinnedConversations,
//! setMute (`docs/protocol-notes.md` mục 6.5).

use serde::Serialize;

use super::Zalo;
use super::friend::{decode, endpoint, get_enc, missing, post_enc};
use crate::Result;
use crate::login::now_ms;
use crate::types::ThreadType;
use crate::types::misc::{
    MuteAction, MuteDuration, PinConversations, StickerDetail, StickerSuggestions, pinned_key,
};

// ------------------------------------------------------------ tham số (thứ tự như zca-js)

#[derive(Debug, Serialize)]
struct StickerSuggestParams<'a> {
    keyword: &'a str,
    gif: u8,
    guggy: u8,
    imei: &'a str,
}

#[derive(Debug, Serialize)]
struct StickerDetailParams {
    sid: i64,
}

#[derive(Debug, Serialize)]
struct ImeiParams<'a> {
    imei: &'a str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct PinParams {
    action_type: u8,
    conversations: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct MuteParams<'a> {
    toid: &'a str,
    duration: i64,
    action: u8,
    start_time: i64,
    mute_type: u8,
    imei: &'a str,
}

fn pin_params<S: AsRef<str>>(pinned: bool, ids: &[S], kind: ThreadType) -> PinParams {
    PinParams {
        action_type: if pinned { 1 } else { 2 },
        conversations: ids.iter().map(|id| pinned_key(kind, id.as_ref())).collect(),
    }
}

/// `setMute`: bỏ tắt (`Unmute`) hoặc tắt mãi mãi → `duration = -1`; `startTime` tính bằng giây.
fn mute_params<'a>(
    thread_id: &'a str,
    kind: ThreadType,
    action: MuteAction,
    duration: MuteDuration,
    now_ms: i64,
    imei: &'a str,
) -> MuteParams<'a> {
    MuteParams {
        toid: thread_id,
        duration: match action {
            MuteAction::Unmute => -1,
            MuteAction::Mute => duration.seconds(),
        },
        action: action as u8,
        start_time: now_ms / 1000,
        mute_type: match kind {
            ThreadType::User => 1,
            ThreadType::Group => 2,
        },
        imei,
    }
}

// ------------------------------------------------------------ API

impl Zalo {
    /// `getStickers`: tìm sticker theo từ khoá → danh sách `sticker_id` (như zca-js).
    /// Cần `cateId`/`type` để gửi thì dùng [`Zalo::get_sticker_suggestions`] hoặc
    /// [`Zalo::get_stickers_detail`].
    pub async fn get_stickers(&self, keyword: &str) -> Result<Vec<i64>> {
        Ok(self.get_sticker_suggestions(keyword).await?.sticker_ids())
    }

    /// Cùng request với `getStickers` nhưng trả nguyên response (kèm `cate_id`, `type`).
    pub async fn get_sticker_suggestions(&self, keyword: &str) -> Result<StickerSuggestions> {
        if keyword.is_empty() {
            return Err(missing("từ khoá"));
        }
        // zca-js dùng `${zpwServiceMap.sticker}` (cả mảng); với mảng 1 phần tử bằng `[0]`.
        let base = endpoint(self, "sticker", "/api/message/sticker/suggest/stickers")?;
        let params = StickerSuggestParams {
            keyword,
            gif: 1,
            guggy: 0,
            imei: &self.session.imei,
        };
        let data = get_enc(self, &base, &params).await?;
        decode("getStickers", data)
    }

    /// `getStickersDetail`: chi tiết từng sticker (mỗi sticker một request, tuần tự).
    /// Sticker lỗi bị bỏ qua (như `Promise.allSettled` của zca-js).
    pub async fn get_stickers_detail(&self, sticker_ids: &[i64]) -> Result<Vec<StickerDetail>> {
        if sticker_ids.is_empty() {
            return Err(missing("sticker id"));
        }
        let base = endpoint(self, "sticker", "/api/message/sticker/sticker_detail")?;
        let mut out = Vec::with_capacity(sticker_ids.len());
        for &sid in sticker_ids {
            let detail = async {
                let data = get_enc(self, &base, &StickerDetailParams { sid }).await?;
                decode::<StickerDetail>("getStickersDetail", data)
            };
            if let Ok(d) = detail.await {
                out.push(d);
            }
        }
        Ok(out)
    }

    /// `getPinConversations`: các hội thoại đang ghim (`"u<id>"`/`"g<id>"`, xem
    /// [`PinConversations::threads`]).
    pub async fn get_pin_conversations(&self) -> Result<PinConversations> {
        let base = endpoint(self, "conversation", "/api/pinconvers/list")?;
        let params = ImeiParams {
            imei: &self.session.imei,
        };
        let data = get_enc(self, &base, &params).await?;
        decode("getPinConversations", data)
    }

    /// `setPinnedConversations`: ghim (`pinned = true`) hoặc bỏ ghim các hội thoại cùng loại.
    pub async fn set_pinned_conversations<S: AsRef<str>>(
        &self,
        pinned: bool,
        thread_ids: &[S],
        kind: ThreadType,
    ) -> Result<()> {
        if thread_ids.is_empty() {
            return Err(missing("thread id"));
        }
        let base = endpoint(self, "conversation", "/api/pinconvers/updatev2")?;
        post_enc(self, &base, &pin_params(pinned, thread_ids, kind)).await?;
        Ok(())
    }

    /// `setMute`: tắt/bật lại thông báo của một hội thoại.
    pub async fn set_mute(
        &self,
        thread_id: &str,
        kind: ThreadType,
        action: MuteAction,
        duration: MuteDuration,
    ) -> Result<()> {
        let base = endpoint(self, "profile", "/api/social/profile/setmute")?;
        let params = mute_params(
            thread_id,
            kind,
            action,
            duration,
            now_ms(),
            &self.session.imei,
        );
        post_enc(self, &base, &params).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sticker_params_json() {
        let p = StickerSuggestParams {
            keyword: "hi",
            gif: 1,
            guggy: 0,
            imei: "IMEI",
        };
        assert_eq!(
            serde_json::to_string(&p).unwrap(),
            r#"{"keyword":"hi","gif":1,"guggy":0,"imei":"IMEI"}"#
        );
        assert_eq!(
            serde_json::to_string(&StickerDetailParams { sid: 23339 }).unwrap(),
            r#"{"sid":23339}"#
        );
    }

    #[test]
    fn pin_params_json() {
        let p = pin_params(true, &["1", "2"], ThreadType::User);
        assert_eq!(
            serde_json::to_string(&p).unwrap(),
            r#"{"actionType":1,"conversations":["u1","u2"]}"#
        );
        let p = pin_params(false, &["5"], ThreadType::Group);
        assert_eq!(
            serde_json::to_string(&p).unwrap(),
            r#"{"actionType":2,"conversations":["g5"]}"#
        );
    }

    #[test]
    fn mute_params_json() {
        let p = mute_params(
            "123",
            ThreadType::Group,
            MuteAction::Mute,
            MuteDuration::OneHour,
            1_700_000_000_999,
            "IMEI",
        );
        assert_eq!(
            serde_json::to_string(&p).unwrap(),
            r#"{"toid":"123","duration":3600,"action":1,"startTime":1700000000,"muteType":2,"imei":"IMEI"}"#
        );
        // Bật lại thông báo: duration luôn -1, bỏ qua thời lượng truyền vào.
        let p = mute_params(
            "123",
            ThreadType::User,
            MuteAction::Unmute,
            MuteDuration::FourHours,
            0,
            "IMEI",
        );
        assert_eq!((p.duration, p.action, p.mute_type), (-1, 3, 1));
        let p = mute_params(
            "1",
            ThreadType::User,
            MuteAction::Mute,
            MuteDuration::Forever,
            0,
            "IMEI",
        );
        assert_eq!(p.duration, -1);
    }
}
