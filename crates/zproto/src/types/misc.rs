//! Kiểu dữ liệu sticker, ghim hội thoại, tắt thông báo (`docs/protocol-notes.md` mục 6.5).

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::ThreadType;
use super::friend::{de_id_vec, de_null_default, de_num, de_opt_num};

/// Một gợi ý sticker (`StickerBasic`) trong `sugg_sticker`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct StickerBasic {
    #[serde(rename = "type", deserialize_with = "de_num")]
    pub kind: i64,
    #[serde(deserialize_with = "de_num")]
    pub cate_id: i64,
    #[serde(deserialize_with = "de_num")]
    pub sticker_id: i64,
}

/// Response thô của `getStickers` (gợi ý theo từ khoá).
/// zca-js chỉ dùng `sugg_sticker`; `sugg_guggy`/`sugg_gif` giữ thô.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct StickerSuggestions {
    #[serde(deserialize_with = "de_null_default")]
    pub sugg_sticker: Vec<StickerBasic>,
    pub sugg_guggy: Option<Value>,
    pub sugg_gif: Option<Value>,
}

impl StickerSuggestions {
    /// Danh sách `sticker_id` (kết quả `getStickers` của zca-js).
    pub fn sticker_ids(&self) -> Vec<i64> {
        self.sugg_sticker.iter().map(|s| s.sticker_id).collect()
    }
}

/// Chi tiết sticker (`StickerDetail`) — `getStickersDetail`. Dùng `id`, `cate_id`, `kind`
/// khi gửi sticker.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StickerDetail {
    #[serde(deserialize_with = "de_num")]
    pub id: i64,
    #[serde(deserialize_with = "de_num")]
    pub cate_id: i64,
    #[serde(rename = "type", deserialize_with = "de_num")]
    pub kind: i64,
    pub text: Option<String>,
    pub uri: Option<String>,
    #[serde(deserialize_with = "de_opt_num")]
    pub fkey: Option<i64>,
    #[serde(deserialize_with = "de_opt_num")]
    pub status: Option<i64>,
    pub sticker_url: Option<String>,
    pub sticker_sprite_url: Option<String>,
    pub sticker_webp_url: Option<String>,
    #[serde(deserialize_with = "de_opt_num")]
    pub total_frames: Option<i64>,
    #[serde(deserialize_with = "de_opt_num")]
    pub duration: Option<i64>,
    #[serde(deserialize_with = "de_opt_num")]
    pub effect_id: Option<i64>,
    pub checksum: Option<String>,
    #[serde(deserialize_with = "de_opt_num")]
    pub ext: Option<i64>,
    #[serde(deserialize_with = "de_opt_num")]
    pub source: Option<i64>,
    pub fss: Option<Value>,
    pub fss_info: Option<Value>,
    #[serde(deserialize_with = "de_opt_num")]
    pub version: Option<i64>,
    pub ext_info: Option<Value>,
}

/// Response `getPinConversations`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PinConversations {
    /// Dạng `"u<uid>"` (người) hoặc `"g<gid>"` (nhóm).
    #[serde(deserialize_with = "de_id_vec")]
    pub conversations: Vec<String>,
    #[serde(deserialize_with = "de_opt_num")]
    pub version: Option<i64>,
}

impl PinConversations {
    /// Tách tiền tố `u`/`g` → `(loại, ID thô)`. Mục không có tiền tố hợp lệ bị bỏ qua.
    pub fn threads(&self) -> Vec<(ThreadType, String)> {
        self.conversations
            .iter()
            .filter_map(|c| parse_pinned(c))
            .collect()
    }
}

/// `"u123"` → `(User, "123")`, `"g456"` → `(Group, "456")`.
pub fn parse_pinned(conv: &str) -> Option<(ThreadType, String)> {
    let (kind, id) = match conv.as_bytes().first()? {
        b'u' => (ThreadType::User, &conv[1..]),
        b'g' => (ThreadType::Group, &conv[1..]),
        _ => return None,
    };
    (!id.is_empty()).then(|| (kind, id.to_owned()))
}

/// `"u<id>"`/`"g<id>"` theo loại hội thoại (dùng cho `setPinnedConversations`).
pub fn pinned_key(kind: ThreadType, id: &str) -> String {
    match kind {
        ThreadType::User => format!("u{id}"),
        ThreadType::Group => format!("g{id}"),
    }
}

/// Hành động của `setMute` (`MuteAction`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MuteAction {
    /// Tắt thông báo.
    #[default]
    Mute = 1,
    /// Bật lại thông báo.
    Unmute = 3,
}

/// Thời lượng tắt thông báo (`MuteDuration`).
///
/// zca-js có thêm `UNTIL_8AM` (tính đến 8 giờ sáng **giờ máy**); crate này không xử lý múi
/// giờ — bên gọi tự tính số giây đến 8 giờ sáng rồi dùng [`MuteDuration::Seconds`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MuteDuration {
    OneHour,
    FourHours,
    /// Đến khi bật lại (`-1`).
    #[default]
    Forever,
    Seconds(i64),
}

impl MuteDuration {
    /// Số giây gửi lên Zalo (`-1` = mãi mãi).
    pub fn seconds(self) -> i64 {
        match self {
            MuteDuration::OneHour => 3600,
            MuteDuration::FourHours => 14400,
            MuteDuration::Forever => -1,
            MuteDuration::Seconds(s) => s,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_sticker_suggestions() {
        let v = json!({
            "sugg_sticker": [
                { "type": 7, "cate_id": 10425, "sticker_id": 23339 },
                { "type": "7", "cate_id": 10425, "sticker_id": "23340" }
            ],
            "sugg_guggy": [],
            "sugg_gif": null
        });
        let r: StickerSuggestions = serde_json::from_value(v).unwrap();
        assert_eq!(r.sticker_ids(), vec![23339, 23340]);
        assert_eq!(r.sugg_sticker[1].kind, 7);

        let r: StickerSuggestions =
            serde_json::from_value(json!({ "sugg_sticker": null })).unwrap();
        assert!(r.sticker_ids().is_empty());
    }

    #[test]
    fn parse_sticker_detail() {
        let v = json!({
            "id": 23339, "cateId": 10425, "type": 7, "text": "", "uri": "",
            "fkey": 0, "status": 1, "stickerUrl": "https://example.invalid/s.png",
            "stickerSpriteUrl": "https://example.invalid/s-sprite.png", "stickerWebpUrl": null,
            "totalFrames": 1, "duration": 0, "effectId": 0, "checksum": "abc", "ext": 0,
            "source": 0, "fss": null, "fssInfo": null, "version": 0, "extInfo": null
        });
        let d: StickerDetail = serde_json::from_value(v).unwrap();
        assert_eq!((d.id, d.cate_id, d.kind), (23339, 10425, 7));
        assert!(d.sticker_webp_url.is_none());
        assert_eq!(d.total_frames, Some(1));
    }

    #[test]
    fn parse_pin_conversations() {
        let v = json!({ "conversations": ["u1000000000000000001", "g5000000000000000001", "x", "u"], "version": 3 });
        let r: PinConversations = serde_json::from_value(v).unwrap();
        assert_eq!(r.version, Some(3));
        let t = r.threads();
        assert_eq!(t.len(), 2);
        assert_eq!(t[0], (ThreadType::User, "1000000000000000001".to_owned()));
        assert_eq!(t[1], (ThreadType::Group, "5000000000000000001".to_owned()));
        assert_eq!(pinned_key(ThreadType::Group, "5"), "g5");
        assert_eq!(pinned_key(ThreadType::User, "1"), "u1");
    }

    #[test]
    fn mute_duration_seconds() {
        assert_eq!(MuteDuration::OneHour.seconds(), 3600);
        assert_eq!(MuteDuration::FourHours.seconds(), 14400);
        assert_eq!(MuteDuration::Forever.seconds(), -1);
        assert_eq!(MuteDuration::Seconds(90).seconds(), 90);
    }
}
