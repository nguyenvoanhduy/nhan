//! MockBackend — Phase 6.7: kiểu chữ / mức độ / tự huỷ khi gửi, cờ hội thoại (lưu trữ, ẩn + mã
//! PIN, đánh dấu chưa đọc, tin tự xoá, tắt thông báo có thời hạn), xoá hội thoại, tin nhắn nhanh,
//! xem trước link + gửi thẻ link, lời mời vào nhóm, vào nhóm bằng link, từ chối / thu hồi lời mời
//! kết bạn, nhắc hẹn.
//!
//! Dữ liệu mẫu (`seed_extras`): tin có kiểu chữ + danh sách (Dự án Rust), tin "khẩn cấp" (Trần
//! Bảo) và "quan trọng" (Dự án Rust), tin tự huỷ (Minh Anh — một tin đã hết hạn nên bị ẩn), hai
//! album cùng phút tách nhau bằng `group_layout_id` + video dọc (Lê Thu Hà), link mời nhóm
//! `zalo.me/g/mockdocsach` (Vũ Hải Đăng). Cờ: lưu trữ Bùi Thanh Tâm + Ngô Quỳnh, ẩn Đỗ Ngọc Lan
//! (mã PIN "1234"), đánh dấu chưa đọc Phạm Quốc Huy, tin tự xoá 7 ngày ở Trần Bảo, Lớp K62 tắt
//! thông báo 4 giờ. Link mời: `mockdocsach` (vào ngay), `mockduyet` (cần duyệt), link của nhóm
//! mình đã ở (đã là thành viên). URL chứa `khongco` → không có bản xem trước.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use shared::Timestamp;
use shared::model::{
    Content, Conversation, Group, GroupInvite, GroupLinkInfo, LinkPreview, Mention, Message,
    MuteFor, NewReminder, QuickMessage, QuotePreview, ReminderItem, ReminderRepeat, SendOptions,
    SendStatus, StyleKind, TextStyle, ThreadKind, Urgency, User,
};
use time::Duration;

use super::data::{ME, Thread, at_local, name_of, photo};
use super::{AppEvent, BResult, Inner};
use crate::util::{now, sleep};

/// Mã PIN mẫu của trò chuyện ẩn.
const DEMO_PIN: &str = "1234";
const DAY_MS: u64 = 24 * 60 * 60 * 1000;
const MAX_QUICK: usize = 100;

/// Trạng thái riêng của Phase 6.7.
pub(super) struct State {
    pin: Option<String>,
    quick: Vec<QuickMessage>,
    quick_seq: i64,
    invites: Vec<GroupInvite>,
    reminders: HashMap<String, Vec<ReminderItem>>,
    reminder_seq: u64,
    /// Link mời đã gửi yêu cầu (chờ duyệt).
    requested: HashSet<String>,
}

/// Nhóm mở bằng link mời giả: mã → (id nhóm, tên, số thành viên, cần duyệt).
const LINK_GROUPS: [(&str, &str, &str, u32, bool); 2] = [
    ("mockdocsach", "9005", "CLB Đọc sách Chủ nhật", 23, false),
    ("mockduyet", "9006", "Hội Nhiếp ảnh Sài Gòn", 412, true),
];

pub(super) fn state(now: Timestamp) -> State {
    let user = |id: &str| User {
        id: id.into(),
        display_name: name_of(id).unwrap_or_default(),
        avatar_url: None,
        phone: None,
        is_friend: true,
    };
    let reminder = |id: &str, title: &str, at, repeat, creator: &str| ReminderItem {
        id: id.into(),
        title: title.into(),
        at,
        repeat,
        creator_id: Some(creator.into()),
    };
    State {
        pin: Some(DEMO_PIN.into()),
        quick: vec![
            QuickMessage {
                id: 1,
                keyword: "chao".into(),
                text: "Chào bạn, mình là Nam. Mình có thể giúp gì cho bạn?".into(),
            },
            QuickMessage {
                id: 2,
                keyword: "diachi".into(),
                text:
                    "Địa chỉ văn phòng: 12 Nguyễn Thị Minh Khai, Quận 1, TP. Hồ Chí Minh (tầng 3)"
                        .into(),
            },
            QuickMessage {
                id: 3,
                keyword: "camon".into(),
                text: "Cảm ơn bạn nhiều nhé! 🙏".into(),
            },
        ],
        quick_seq: 3,
        invites: vec![
            GroupInvite {
                group_id: "9007".into(),
                name: "Hội Chạy bộ Thủ Đức".into(),
                avatar_url: None,
                member_count: 37,
                inviter: Some(user("1005")),
                invited_at: Some(now - Duration::minutes(40)),
            },
            GroupInvite {
                group_id: "9008".into(),
                name: "Nhóm Ôn thi IELTS 7.0".into(),
                avatar_url: None,
                member_count: 128,
                inviter: Some(user("1003")),
                invited_at: Some(now - Duration::days(2)),
            },
        ],
        reminders: HashMap::from([
            (
                "9001".to_string(),
                vec![
                    reminder(
                        "r1",
                        "Họp online sprint review",
                        at_local(now, 0, 20, 0),
                        ReminderRepeat::None,
                        "1001",
                    ),
                    reminder(
                        "r2",
                        "Demo bản build cho khách hàng",
                        at_local(now, 2, 9, 30),
                        ReminderRepeat::Weekly,
                        ME,
                    ),
                ],
            ),
            (
                "9002".to_string(),
                vec![reminder(
                    "r3",
                    "Sinh nhật bà nội 🎂",
                    at_local(now, 3, 18, 0),
                    ReminderRepeat::None,
                    "1011",
                )],
            ),
            (
                "1001".to_string(),
                vec![reminder(
                    "r4",
                    "Đi cà phê Góc Phố với Minh Anh",
                    at_local(now, 4, 9, 0),
                    ReminderRepeat::None,
                    ME,
                )],
            ),
        ]),
        reminder_seq: 4,
        requested: HashSet::new(),
    }
}

/// Kiểu chữ phủ lần xuất hiện đầu của `needle` trong `text` (vị trí UTF-16).
fn style_of(text: &str, needle: &str, kind: StyleKind) -> TextStyle {
    let byte = text.find(needle).unwrap_or(0);
    TextStyle {
        start: text[..byte].encode_utf16().count() as u32,
        len: needle.encode_utf16().count() as u32,
        kind,
    }
}

fn msg(thread: &str, kind: ThreadKind, id: &str, from: &str, at: Timestamp, c: Content) -> Message {
    Message {
        styles: Vec::new(),
        ttl_ms: None,
        urgency: Urgency::Normal,
        id: id.into(),
        client_id: format!("c{id}"),
        thread_id: thread.into(),
        thread_kind: kind,
        sender_id: from.into(),
        sender_name: name_of(from),
        is_self: from == ME,
        content: c,
        quote: None,
        mentions: Vec::new(),
        reactions: Vec::new(),
        recalled: false,
        status: SendStatus::Sent,
        sent_at: at,
    }
}

fn text(s: &str) -> Content {
    Content::Text { text: s.into() }
}

/// Thêm tin + cờ mẫu của Phase 6.7 vào dữ liệu có sẵn.
pub(super) fn seed_extras(threads: &mut [Thread], now: Timestamp) {
    let ago = |mins: i64| now - Duration::minutes(mins);
    let find = |threads: &mut [Thread], id: &str| -> Option<usize> {
        threads.iter().position(|t| t.conv.id == id)
    };
    let g = ThreadKind::Group;
    let u = ThreadKind::User;

    // Dự án Rust: tin có kiểu chữ + danh sách, tin "quan trọng".
    if let Some(i) = find(threads, "9001") {
        let t = &mut threads[i];
        let s = "Checklist phát hành 0.1:\nCập nhật CHANGELOG\nChạy clippy toàn bộ\nGắn tag v0.1";
        let mut m = msg("9001", g, "9001-s1", "1012", ago(22), text(s));
        let list_start = s.find('\n').map_or(0, |b| b + 1);
        m.styles = vec![
            style_of(s, "Checklist phát hành 0.1:", StyleKind::Bold),
            style_of(s, "Checklist phát hành 0.1:", StyleKind::Big),
            TextStyle {
                start: s[..list_start].encode_utf16().count() as u32,
                len: s[list_start..].encode_utf16().count() as u32,
                kind: StyleKind::UnorderedList,
            },
        ];
        t.msgs.push(m);
        let s = "Lỗi màu đỏ là ưu tiên cao, màu cam là trung bình, màu xanh là đã xong. Nhớ test kỹ trên Windows (bỏ qua bản cũ nhé), ghi chú nhỏ: không push thẳng lên main.";
        let mut m = msg("9001", g, "9001-s2", ME, ago(21), text(s));
        m.styles = vec![
            style_of(s, "màu đỏ", StyleKind::Red),
            style_of(s, "màu cam", StyleKind::Orange),
            style_of(s, "màu xanh", StyleKind::Green),
            style_of(s, "test kỹ", StyleKind::Bold),
            style_of(s, "test kỹ", StyleKind::Underline),
            style_of(s, "Windows", StyleKind::Italic),
            style_of(s, "bỏ qua bản cũ nhé", StyleKind::Strike),
            style_of(
                s,
                "ghi chú nhỏ: không push thẳng lên main.",
                StyleKind::Small,
            ),
        ];
        t.msgs.push(m);
        let s = "Các bước review:\nĐọc mô tả PR\nChạy test\nKiểm tra trên web\nDuyệt và merge";
        let mut m = msg("9001", g, "9001-s3", "1002", ago(20), text(s));
        let lines: Vec<&str> = s.split('\n').collect();
        let head = lines[0].encode_utf16().count() as u32 + 1;
        m.styles = vec![
            style_of(s, "Các bước review:", StyleKind::Bold),
            TextStyle {
                start: head,
                len: s.encode_utf16().count() as u32 - head,
                kind: StyleKind::OrderedList,
            },
            style_of(s, "Kiểm tra trên web", StyleKind::Indent(1)),
            style_of(s, "Kiểm tra trên web", StyleKind::Yellow),
        ];
        t.msgs.push(m);
        let mut m = msg(
            "9001",
            g,
            "9001-i1",
            "1002",
            ago(19),
            text("Hạn chót nộp báo cáo sprint là 17:00 hôm nay, mọi người nhớ nhé"),
        );
        m.urgency = Urgency::Important;
        t.msgs.push(m);
    }

    // Trần Bảo: tin "khẩn cấp"; hội thoại bật tin tự xoá 7 ngày.
    if let Some(i) = find(threads, "1002") {
        let t = &mut threads[i];
        let mut m = msg(
            "1002",
            u,
            "1002-u1",
            "1002",
            ago(15),
            text("Gọi lại cho mình gấp nhé, khách đang chờ bản thiết kế!"),
        );
        m.urgency = Urgency::Urgent;
        t.msgs.push(m);
        t.conv.flags.auto_delete_ms = Some(7 * DAY_MS);
        t.conv.unread_count = 1;
    }

    // Minh Anh: tin tự huỷ (một tin còn ~58 phút, một tin đã hết hạn → ẩn).
    if let Some(i) = find(threads, "1001") {
        let t = &mut threads[i];
        let mut m = msg(
            "1001",
            u,
            "1001-t0",
            "1001",
            ago(10),
            text("Tin này đã tự huỷ, không được hiện"),
        );
        m.ttl_ms = Some(60_000);
        t.msgs.push(m);
        let mut m = msg(
            "1001",
            u,
            "1001-t1",
            "1001",
            now - Duration::seconds(90),
            text("Mật khẩu wifi quán: gocpho2026 (tin này tự huỷ sau 1 giờ)"),
        );
        m.ttl_ms = Some(60 * 60 * 1000);
        t.msgs.push(m);
    }

    // Lê Thu Hà: hai album cùng phút, tách theo `group_layout_id`; video dọc.
    if let Some(i) = find(threads, "1003") {
        let t = &mut threads[i];
        let img =
            |seed: usize, w: u32, h: u32, layout: u64, caption: Option<&str>| Content::Image {
                group_layout_id: Some(layout.to_string()),
                url: photo(seed, w / 4, h / 4),
                thumb_url: Some(photo(seed, w / 4, h / 4)),
                width: Some(w),
                height: Some(h),
                caption: caption.map(Into::into),
            };
        let at = ago(60);
        for (k, (seed, w, h, layout, cap)) in [
            (0, 1280, 853, 7101, Some("Album 1: Hồ Xuân Hương")),
            (2, 1280, 853, 7101, None),
            (5, 900, 1200, 7102, Some("Album 2: chợ đêm")),
            (1, 900, 1200, 7102, None),
            (3, 1280, 853, 7102, None),
        ]
        .into_iter()
        .enumerate()
        {
            t.msgs.push(msg(
                "1003",
                u,
                &format!("1003-a{k}"),
                "1003",
                at,
                img(seed, w, h, layout, cap),
            ));
        }
        t.msgs.push(msg(
            "1003",
            u,
            "1003-v2",
            "1003",
            ago(58),
            Content::Video {
                url: "https://example.com/doi-che.mp4".into(),
                thumb_url: Some(photo(4, 180, 320)),
                duration_ms: Some(15_000),
                caption: Some("Video dọc quay đồi chè".into()),
                width: Some(720),
                height: Some(1280),
            },
        ));
    }

    // Vũ Hải Đăng: link mời vào nhóm.
    if let Some(i) = find(threads, "1006") {
        let t = &mut threads[i];
        t.msgs.push(msg(
            "1006",
            u,
            "1006-g1",
            "1006",
            ago(3 * 24 * 60),
            text("Vào nhóm đọc sách với mình nhé: https://zalo.me/g/mockdocsach"),
        ));
    }

    // Cờ hội thoại.
    for t in threads.iter_mut() {
        match t.conv.id.as_str() {
            "1007" | "1008" => t.conv.flags.archived = true,
            "1005" => t.conv.flags.hidden = true,
            "1004" => t.conv.flags.marked_unread = true,
            "9003" => {
                t.conv.muted = true;
                t.conv.flags.muted_until = Some(now + Duration::hours(4));
            }
            _ => {}
        }
        t.msgs.sort_by_key(|m| m.sent_at);
    }
}

/// Mã trong link mời `zalo.me/g/<mã>`.
fn link_code(link: &str) -> Option<String> {
    let rest = link.split("zalo.me/g/").nth(1)?;
    let code: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    (!code.is_empty()).then_some(code)
}

/// Mốc "8 giờ sáng" sắp tới (giờ địa phương).
fn next_8am(now: Timestamp) -> Timestamp {
    if crate::util::local(now).hour() < 8 {
        at_local(now, 0, 8, 0)
    } else {
        at_local(now, 1, 8, 0)
    }
}

impl Inner {
    fn with_conv<R>(&self, id: &str, f: impl FnOnce(&mut Conversation) -> R) -> BResult<R> {
        let mut threads = self.threads.borrow_mut();
        let t = threads
            .iter_mut()
            .find(|t| t.conv.id == id)
            .ok_or_else(|| "Hội thoại không tồn tại".to_string())?;
        Ok(f(&mut t.conv))
    }

    /// Sửa cờ hội thoại rồi báo danh sách đổi.
    async fn conv_flag(&self, id: &str, f: impl FnOnce(&mut Conversation)) -> BResult<()> {
        sleep(150).await;
        self.with_conv(id, f)?;
        self.emit(AppEvent::ConversationsChanged);
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) async fn send_with(
        self: Rc<Self>,
        thread_id: String,
        kind: ThreadKind,
        text: String,
        quote: Option<QuotePreview>,
        mentions: Vec<Mention>,
        opts: SendOptions,
    ) -> BResult<Message> {
        // Hội thoại bật tin tự xoá → tin mới mang thời hạn đó (trừ khi đã chọn tự huỷ riêng).
        let auto = self
            .threads
            .borrow()
            .iter()
            .find(|t| t.conv.id == thread_id)
            .and_then(|t| t.conv.flags.auto_delete_ms);
        let pending = self.push_pending(
            &thread_id,
            kind,
            Content::Text { text: text.clone() },
            quote,
            mentions,
        );
        let styled = self.with_msg(&thread_id, &pending.id, |m| {
            m.styles = opts.styles.clone();
            m.urgency = opts.urgency;
            m.ttl_ms = opts.ttl_ms.or(auto);
            m.clone()
        });
        let pending = match styled {
            Some(m) => {
                self.emit(AppEvent::MessageUpserted(Box::new(m.clone())));
                m
            }
            None => pending,
        };
        sleep(450).await;
        if text.contains("/loi") {
            self.fail(&pending);
            return Err("Không gửi được tin nhắn (giả lập lỗi mạng)".into());
        }
        let sent = self.confirm(&pending)?;
        dioxus::core::spawn_forever(self.clone().auto_reply(thread_id, kind, text));
        Ok(sent)
    }

    pub(super) async fn delete_conversation(self: Rc<Self>, id: String) -> BResult<()> {
        sleep(250).await;
        let removed = {
            let mut threads = self.threads.borrow_mut();
            let before = threads.len();
            threads.retain(|t| t.conv.id != id);
            before != threads.len()
        };
        if !removed {
            return Err("Hội thoại không tồn tại".into());
        }
        self.emit(AppEvent::ConversationsChanged);
        Ok(())
    }

    pub(super) async fn set_marked_unread(self: Rc<Self>, id: String, marked: bool) -> BResult<()> {
        self.conv_flag(&id, |c| c.flags.marked_unread = marked)
            .await
    }

    pub(super) async fn set_archived(self: Rc<Self>, id: String, archived: bool) -> BResult<()> {
        self.conv_flag(&id, |c| c.flags.archived = archived).await
    }

    pub(super) async fn set_hidden(self: Rc<Self>, id: String, hidden: bool) -> BResult<()> {
        if hidden && self.p67.borrow().pin.is_none() {
            return Err("Hãy đặt mã PIN trước khi ẩn trò chuyện".into());
        }
        self.conv_flag(&id, |c| c.flags.hidden = hidden).await
    }

    pub(super) fn hidden_pin_set(&self) -> bool {
        self.p67.borrow().pin.is_some()
    }

    pub(super) async fn set_hidden_pin(self: Rc<Self>, pin: String) -> BResult<()> {
        sleep(200).await;
        if pin.len() != 4 || !pin.chars().all(|c| c.is_ascii_digit()) {
            return Err("Mã PIN gồm đúng 4 chữ số".into());
        }
        self.p67.borrow_mut().pin = Some(pin);
        Ok(())
    }

    pub(super) async fn reset_hidden_pin(self: Rc<Self>) -> BResult<()> {
        sleep(200).await;
        self.p67.borrow_mut().pin = None;
        for t in self.threads.borrow_mut().iter_mut() {
            t.conv.flags.hidden = false;
        }
        self.emit(AppEvent::ConversationsChanged);
        Ok(())
    }

    pub(super) fn verify_hidden_pin(&self, pin: &str) -> bool {
        self.p67.borrow().pin.as_deref() == Some(pin)
    }

    pub(super) async fn set_auto_delete(
        self: Rc<Self>,
        id: String,
        ttl: Option<u64>,
    ) -> BResult<()> {
        if ttl.is_some_and(|t| ![DAY_MS, 7 * DAY_MS, 14 * DAY_MS].contains(&t)) {
            return Err("Thời hạn tự xoá không hợp lệ".into());
        }
        self.conv_flag(&id, |c| c.flags.auto_delete_ms = ttl).await
    }

    pub(super) async fn mute_for(self: Rc<Self>, id: String, d: MuteFor) -> BResult<()> {
        let t = now();
        let until = match d {
            MuteFor::OneHour => Some(t + Duration::hours(1)),
            MuteFor::FourHours => Some(t + Duration::hours(4)),
            MuteFor::Until8Am => Some(next_8am(t)),
            MuteFor::Forever => None,
        };
        self.conv_flag(&id, |c| {
            c.muted = true;
            c.flags.muted_until = until;
        })
        .await
    }

    pub(super) fn quick_messages(&self) -> Vec<QuickMessage> {
        self.p67.borrow().quick.clone()
    }

    pub(super) async fn save_quick_message(
        self: Rc<Self>,
        id: Option<i64>,
        keyword: String,
        text: String,
    ) -> BResult<()> {
        sleep(250).await;
        let (keyword, text) = (keyword.trim().to_string(), text.trim().to_string());
        if keyword.is_empty() || keyword.contains(char::is_whitespace) {
            return Err("Từ khoá không hợp lệ".into());
        }
        if text.is_empty() {
            return Err("Nội dung trống".into());
        }
        let mut st = self.p67.borrow_mut();
        if st
            .quick
            .iter()
            .any(|m| Some(m.id) != id && m.keyword == keyword)
        {
            return Err("Từ khoá này đã có".into());
        }
        match id {
            Some(id) => {
                let m = st
                    .quick
                    .iter_mut()
                    .find(|m| m.id == id)
                    .ok_or_else(|| "Tin nhắn nhanh không tồn tại".to_string())?;
                m.keyword = keyword;
                m.text = text;
            }
            None => {
                if st.quick.len() >= MAX_QUICK {
                    return Err("Tối đa 100 tin nhắn nhanh".into());
                }
                st.quick_seq += 1;
                let id = st.quick_seq;
                st.quick.push(QuickMessage { id, keyword, text });
            }
        }
        Ok(())
    }

    pub(super) async fn remove_quick_message(self: Rc<Self>, id: i64) -> BResult<()> {
        sleep(200).await;
        self.p67.borrow_mut().quick.retain(|m| m.id != id);
        Ok(())
    }

    pub(super) async fn link_preview(self: Rc<Self>, url: String) -> BResult<Option<LinkPreview>> {
        sleep(500).await;
        if !(url.starts_with("http://") || url.starts_with("https://")) || url.contains("khongco") {
            return Ok(None);
        }
        let site = url
            .split("://")
            .nth(1)
            .unwrap_or_default()
            .split(['/', '?', '#'])
            .next()
            .unwrap_or_default()
            .trim_start_matches("www.")
            .to_string();
        let seed = url.bytes().map(usize::from).sum::<usize>();
        let (title, description) = match site.as_str() {
            "rust-lang.org" => (
                "Ngôn ngữ lập trình Rust".to_string(),
                "Một ngôn ngữ giúp mọi người xây dựng phần mềm tin cậy và hiệu quả.".to_string(),
            ),
            "dioxuslabs.com" => (
                "Dioxus | Fullstack crossplatform app framework for Rust".to_string(),
                "Build web, desktop, and mobile apps with a single Rust codebase.".to_string(),
            ),
            _ => (
                format!("{site} — trang mẫu"),
                "Bản xem trước giả lập của MockBackend: tiêu đề, mô tả ngắn và ảnh thu nhỏ của trang."
                    .to_string(),
            ),
        };
        Ok(Some(LinkPreview {
            url,
            title: Some(title),
            description: Some(description),
            thumb_url: Some(photo(seed % 6, 160, 160)),
            site: Some(site),
        }))
    }

    pub(super) async fn send_link(
        self: Rc<Self>,
        thread_id: String,
        kind: ThreadKind,
        url: String,
        text: Option<String>,
    ) -> BResult<Message> {
        let preview = self.clone().link_preview(url.clone()).await?;
        let (title, description, thumb_url) = match preview {
            Some(p) => (p.title, p.description, p.thumb_url),
            None => (None, None, None),
        };
        // Lời nhắn kèm (khác chính URL) đi trước thẻ link, như Zalo.
        if let Some(t) = text.filter(|t| !t.trim().is_empty() && t.trim() != url) {
            let pending = self.push_pending(
                &thread_id,
                kind,
                Content::Text { text: t },
                None,
                Vec::new(),
            );
            sleep(200).await;
            self.confirm(&pending)?;
        }
        let pending = self.push_pending(
            &thread_id,
            kind,
            Content::Link {
                url,
                title,
                description,
                thumb_url,
            },
            None,
            Vec::new(),
        );
        sleep(450).await;
        let sent = self.confirm(&pending)?;
        self.emit(AppEvent::ConversationsChanged);
        Ok(sent)
    }

    /// Thêm mình vào một nhóm mới (vào bằng link / đồng ý lời mời).
    fn join_group(&self, id: &str, name: &str, total: u32, via: &str) {
        if self.groups.borrow().iter().any(|g| g.id == id) {
            return;
        }
        self.groups.borrow_mut().push(Group {
            id: id.into(),
            name: name.into(),
            avatar_url: None,
            creator_id: Some("1006".into()),
            admin_ids: Vec::new(),
            member_ids: vec![ME.into(), "1006".into(), "1005".into()],
            member_count: total + 1,
            settings: None,
        });
        self.threads.borrow_mut().push(Thread {
            conv: Conversation {
                flags: Default::default(),
                id: id.into(),
                kind: ThreadKind::Group,
                title: name.into(),
                avatar_url: None,
                last_message: None,
                unread_count: 0,
                pinned: false,
                muted: false,
                last_activity: None,
            },
            msgs: Vec::new(),
        });
        self.system_msg(id, ThreadKind::Group, format!("Bạn đã tham gia nhóm {via}"));
        self.contacts_changed();
    }

    pub(super) async fn group_invites(self: Rc<Self>) -> BResult<Vec<GroupInvite>> {
        sleep(350).await;
        Ok(self.p67.borrow().invites.clone())
    }

    pub(super) async fn respond_group_invite(
        self: Rc<Self>,
        group_id: String,
        accept: bool,
    ) -> BResult<()> {
        sleep(400).await;
        let inv = {
            let mut st = self.p67.borrow_mut();
            let i = st
                .invites
                .iter()
                .position(|v| v.group_id == group_id)
                .ok_or_else(|| "Lời mời không còn hiệu lực".to_string())?;
            st.invites.remove(i)
        };
        if accept {
            self.join_group(&inv.group_id, &inv.name, inv.member_count, "theo lời mời");
        } else {
            self.emit(AppEvent::ContactsChanged);
        }
        Ok(())
    }

    pub(super) async fn group_link_info(self: Rc<Self>, link: String) -> BResult<GroupLinkInfo> {
        sleep(450).await;
        let code = link_code(&link).ok_or_else(|| "Link mời không hợp lệ".to_string())?;
        // Link của nhóm mình đang ở.
        let own = self
            .links
            .borrow()
            .iter()
            .find(|(_, l)| link_code(l).as_deref() == Some(code.as_str()))
            .map(|(gid, _)| gid.clone());
        if let Some(gid) = own
            && let Some(g) = self.groups.borrow().iter().find(|g| g.id == gid)
        {
            return Ok(GroupLinkInfo {
                group_id: g.id.clone(),
                name: g.name.clone(),
                avatar_url: g.avatar_url.clone(),
                member_count: g.member_count,
                already_member: true,
                needs_approval: g.settings.is_some_and(|s| s.join_approval),
            });
        }
        let (_, gid, name, total, approval) = LINK_GROUPS
            .iter()
            .find(|(c, ..)| *c == code)
            .copied()
            .ok_or_else(|| "Link mời không tồn tại hoặc đã bị tắt".to_string())?;
        let member = self.groups.borrow().iter().any(|g| g.id == gid);
        Ok(GroupLinkInfo {
            group_id: gid.into(),
            name: name.into(),
            avatar_url: None,
            member_count: total + u32::from(member),
            already_member: member,
            needs_approval: approval,
        })
    }

    pub(super) async fn join_group_link(self: Rc<Self>, link: String) -> BResult<bool> {
        let info = self.clone().group_link_info(link.clone()).await?;
        if info.already_member {
            return Ok(true);
        }
        sleep(300).await;
        if info.needs_approval {
            self.p67.borrow_mut().requested.insert(info.group_id);
            return Ok(false);
        }
        self.join_group(
            &info.group_id,
            &info.name,
            info.member_count,
            "bằng link mời",
        );
        Ok(true)
    }

    pub(super) async fn reject_friend_request(self: Rc<Self>, user_id: String) -> BResult<()> {
        sleep(300).await;
        let removed = {
            let mut reqs = self.requests.borrow_mut();
            let before = reqs.len();
            reqs.retain(|r| r.user.id != user_id);
            before != reqs.len()
        };
        if !removed {
            return Err("Lời mời không còn hiệu lực".into());
        }
        self.emit(AppEvent::ContactsChanged);
        Ok(())
    }

    pub(super) async fn undo_friend_request(self: Rc<Self>, user_id: String) -> BResult<()> {
        sleep(300).await;
        self.sent_requests.borrow_mut().retain(|id| *id != user_id);
        self.emit(AppEvent::ContactsChanged);
        Ok(())
    }

    pub(super) async fn reminders(self: Rc<Self>, thread_id: String) -> BResult<Vec<ReminderItem>> {
        sleep(250).await;
        let mut v = self
            .p67
            .borrow()
            .reminders
            .get(&thread_id)
            .cloned()
            .unwrap_or_default();
        v.sort_by_key(|r| r.at);
        Ok(v)
    }

    pub(super) async fn create_reminder(
        self: Rc<Self>,
        thread_id: String,
        kind: ThreadKind,
        r: NewReminder,
    ) -> BResult<()> {
        sleep(350).await;
        let title = r.title.trim().to_string();
        if title.is_empty() {
            return Err("Nội dung nhắc hẹn trống".into());
        }
        if r.at <= now() {
            return Err("Thời điểm nhắc phải ở tương lai".into());
        }
        {
            let mut st = self.p67.borrow_mut();
            st.reminder_seq += 1;
            let id = format!("r{}", st.reminder_seq);
            st.reminders
                .entry(thread_id.clone())
                .or_default()
                .push(ReminderItem {
                    id,
                    title: title.clone(),
                    at: r.at,
                    repeat: r.repeat,
                    creator_id: Some(ME.into()),
                });
        }
        // Như Zalo: tạo nhắc hẹn sinh một tin nhắc hẹn trong hội thoại.
        let pending = self.push_pending(
            &thread_id,
            kind,
            Content::Reminder {
                title,
                at: Some(r.at),
            },
            None,
            Vec::new(),
        );
        self.confirm(&pending)?;
        self.emit(AppEvent::ConversationsChanged);
        Ok(())
    }

    pub(super) async fn remove_reminder(
        self: Rc<Self>,
        thread_id: String,
        reminder_id: String,
    ) -> BResult<()> {
        sleep(250).await;
        let mut st = self.p67.borrow_mut();
        let list = st.reminders.entry(thread_id).or_default();
        let before = list.len();
        list.retain(|r| r.id != reminder_id);
        if before == list.len() {
            return Err("Nhắc hẹn không tồn tại".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styles_use_utf16_offsets() {
        let s = "Lỗi màu đỏ 😀 xanh";
        let st = style_of(s, "xanh", StyleKind::Green);
        assert_eq!(st.start, 14); // emoji = 2 đơn vị UTF-16
        assert_eq!(st.len, 4);
    }

    #[test]
    fn invite_link_codes() {
        assert_eq!(
            link_code("https://zalo.me/g/mockdocsach").as_deref(),
            Some("mockdocsach")
        );
        assert_eq!(link_code("zalo.me/g/abc_1?x=1").as_deref(), Some("abc_1"));
        assert_eq!(link_code("https://example.com"), None);
    }
}
