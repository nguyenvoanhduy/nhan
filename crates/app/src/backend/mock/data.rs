//! Dữ liệu giả (tiếng Việt) cho MockBackend: ~12 hội thoại với đủ loại nội dung.

use shared::Timestamp;
use std::collections::HashMap;

use shared::model::{
    BoardItem, Content, Conversation, FriendRequest, Gender, Group, GroupSettings, Label, Mention,
    Message, PollDetail, PollOption, QuotePreview, Reaction, SendStatus, ThreadKind, User,
};
use time::Duration;

use crate::ui::format::preview_text;

pub(super) const ME: &str = "1000";
pub(super) const ME_NAME: &str = "Hoàng Nam";

const PEOPLE: [(&str, &str); 14] = [
    ("1001", "Minh Anh"),
    ("1002", "Trần Bảo"),
    ("1003", "Lê Thu Hà"),
    ("1004", "Phạm Quốc Huy"),
    ("1005", "Đỗ Ngọc Lan"),
    ("1006", "Vũ Hải Đăng"),
    ("1007", "Bùi Thanh Tâm"),
    ("1008", "Ngô Quỳnh"),
    ("1009", "Mẹ"),
    ("1010", "Bố"),
    ("1011", "Chị Hương"),
    ("1012", "Lý Gia Khang"),
    ("1013", "Hồ Mỹ Linh"),
    ("1014", "Đinh Công Minh"),
];

/// Người chưa kết bạn: ba người đã gửi lời mời cho mình, và một người tìm được qua SĐT.
const STRANGERS: [(&str, &str); 4] = [
    ("2001", "Nguyễn Thảo Vy"),
    ("2002", "Trịnh Khôi"),
    ("2003", "Phan Gia Bảo"),
    ("3001", "Lâm Khánh Linh"),
];

/// SĐT giả cho "Thêm bạn": người lạ / bạn đã có.
pub(super) const PHONE_STRANGER: &str = "0900000001";
pub(super) const PHONE_FRIEND: &str = "0900000002";
pub(super) const STRANGER_ID: &str = "3001";
pub(super) const FRIEND_BY_PHONE_ID: &str = "1001";

/// Người dùng chưa là bạn (theo id).
pub(super) fn stranger(id: &str) -> Option<User> {
    STRANGERS
        .iter()
        .find(|(sid, _)| *sid == id)
        .map(|(sid, name)| User {
            id: (*sid).into(),
            display_name: (*name).into(),
            avatar_url: None,
            phone: (*sid == STRANGER_ID).then(|| PHONE_STRANGER.into()),
            is_friend: false,
        })
}

/// Lời mời kết bạn đang chờ (mới nhất trước).
pub(super) fn friend_requests(now: Timestamp) -> Vec<FriendRequest> {
    [
        (
            "2001",
            25,
            "Chào bạn, mình là Vy — học cùng lớp tiếng Anh tối thứ 3 nè 😊",
        ),
        (
            "2002",
            6 * 60,
            "Mình thấy bạn trong nhóm CLB Cầu lông Q.7, kết bạn nhé!",
        ),
        ("2003", 3 * 24 * 60, "Xin chào, mình là Bảo."),
    ]
    .into_iter()
    .filter_map(|(id, mins, msg)| {
        Some(FriendRequest {
            user: stranger(id)?,
            message: msg.into(),
            received_at: now - Duration::minutes(mins),
        })
    })
    .collect()
}

pub(super) struct Thread {
    /// `last_message` được tính lại từ `msgs` khi đọc.
    pub conv: Conversation,
    pub msgs: Vec<Message>,
}

pub(super) struct Seed {
    pub users: Vec<User>,
    pub groups: Vec<Group>,
    pub threads: Vec<Thread>,
    pub polls: Vec<PollDetail>,
    pub boards: HashMap<String, Vec<BoardItem>>,
    pub pending: HashMap<String, Vec<String>>,
    pub links: HashMap<String, String>,
}

pub(super) fn name_of(id: &str) -> Option<String> {
    if id == ME {
        return Some(ME_NAME.into());
    }
    PEOPLE
        .iter()
        .chain(STRANGERS.iter())
        .find(|(pid, _)| *pid == id)
        .map(|(_, n)| (*n).to_string())
}

pub(super) fn quote_of(m: &Message) -> QuotePreview {
    QuotePreview {
        message_id: m.id.clone(),
        client_id: m.client_id.clone(),
        sender_id: m.sender_id.clone(),
        sender_name: m.sender_name.clone(),
        text: preview_text(&m.content),
    }
}

pub(super) fn svg_url(svg: &str) -> String {
    format!(
        "data:image/svg+xml;charset=utf-8,{}",
        svg.replace('#', "%23")
            .replace('<', "%3C")
            .replace('>', "%3E")
    )
}

/// Ảnh phong cảnh giả bằng SVG (không cần mạng).
pub(super) fn photo(seed: usize, w: u32, h: u32) -> String {
    const PAL: [(&str, &str, &str); 5] = [
        ("#ffb88c", "#de6262", "#3d2c5e"),
        ("#a1c4fd", "#c2e9fb", "#2f6b4f"),
        ("#f6d365", "#fda085", "#7b4a2d"),
        ("#89f7fe", "#66a6ff", "#1e3a5f"),
        ("#d4fc79", "#96e6a1", "#2d5a27"),
    ];
    let (c1, c2, c3) = PAL[seed % PAL.len()];
    let f = |num: u32, den: u32| w * num / den;
    let g = |num: u32, den: u32| h * num / den;
    let svg = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{w}' height='{h}' viewBox='0 0 {w} {h}'>\
         <defs><linearGradient id='g' x1='0' y1='0' x2='0' y2='1'>\
         <stop offset='0' stop-color='{c1}'/><stop offset='1' stop-color='{c2}'/></linearGradient></defs>\
         <rect width='{w}' height='{h}' fill='url(#g)'/>\
         <circle cx='{}' cy='{}' r='{}' fill='#ffffff' opacity='0.55'/>\
         <path d='M0 {h} L0 {} L{} {} L{} {} L{} {} L{w} {} L{w} {h} Z' fill='{c3}' opacity='0.6'/>\
         <path d='M0 {h} L0 {} L{} {} L{w} {} L{w} {h} Z' fill='{c3}'/></svg>",
        f(7 - (seed as u32 % 3), 10),
        g(1, 4),
        g(1, 9),
        g(3, 5),
        f(1, 4),
        g(2, 5),
        f(1, 2),
        g(3, 5),
        f(3, 4),
        g(9, 20),
        g(13, 20),
        g(4, 5),
        f(3, 5),
        g(7, 10),
        g(17, 20),
    );
    svg_url(&svg)
}

/// Sticker giả: mặt cười tròn.
pub(super) fn sticker(variant: u64) -> String {
    let (face, edge) = if variant.is_multiple_of(2) {
        ("#ffd54f", "#f4a300")
    } else {
        ("#ffab91", "#e64a19")
    };
    let eyes = if variant.is_multiple_of(2) {
        "<ellipse cx='45' cy='56' rx='7' ry='10' fill='#4e342e'/>\
         <ellipse cx='85' cy='56' rx='7' ry='10' fill='#4e342e'/>"
    } else {
        "<path d='M36 58 Q45 46 54 58' stroke='#4e342e' stroke-width='6' fill='none' stroke-linecap='round'/>\
         <ellipse cx='85' cy='56' rx='7' ry='10' fill='#4e342e'/>"
    };
    let svg = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='130' height='130' viewBox='0 0 130 130'>\
         <circle cx='65' cy='66' r='54' fill='{face}' stroke='{edge}' stroke-width='4'/>{eyes}\
         <path d='M38 80 Q65 108 92 80' stroke='#4e342e' stroke-width='6' fill='none' stroke-linecap='round'/>\
         <circle cx='30' cy='78' r='9' fill='#ff5252' opacity='0.35'/>\
         <circle cx='100' cy='78' r='9' fill='#ff5252' opacity='0.35'/></svg>"
    );
    svg_url(&svg)
}

/// Độ dài tin thoại mẫu (`chime_wav`).
pub(super) const CHIME_MS: u64 = 3420;

/// Tin thoại mẫu phát được: giai điệu ngắn ~3,4 giây, WAV 8 kHz 8-bit mono (`data:` URL ~45 KB).
pub(super) fn chime_wav() -> String {
    const RATE: u32 = 8000;
    const NOTES: [f32; 9] = [
        523.25, 659.25, 783.99, 659.25, 587.33, 698.46, 880.0, 783.99, 523.25,
    ];
    let note_len = (RATE as f32 * 0.38) as usize;
    let tau = std::f32::consts::TAU;
    let mut pcm = Vec::with_capacity(NOTES.len() * note_len);
    for f in NOTES {
        for i in 0..note_len {
            let t = i as f32 / RATE as f32;
            let env = (1.0 - i as f32 / note_len as f32).powf(1.6) * (i as f32 / 80.0).min(1.0);
            let v = ((t * f * tau).sin() * 0.45 + (t * f * 2.0 * tau).sin() * 0.12) * env;
            pcm.push((128.0 + v * 127.0).round().clamp(0.0, 255.0) as u8);
        }
    }
    let data_len = pcm.len() as u32;
    let mut wav = Vec::with_capacity(44 + pcm.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&RATE.to_le_bytes());
    wav.extend_from_slice(&RATE.to_le_bytes()); // byte/giây
    wav.extend_from_slice(&1u16.to_le_bytes()); // block align
    wav.extend_from_slice(&8u16.to_le_bytes()); // bit/mẫu
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    wav.extend_from_slice(&pcm);
    crate::util::data_url("audio/wav", &wav)
}

fn react(emoji: &str, users: &[&str]) -> Reaction {
    Reaction {
        emoji: emoji.into(),
        user_ids: users.iter().map(|u| (*u).to_string()).collect(),
    }
}

/// Bộ dựng tin cho một hội thoại; gọi theo thứ tự cũ → mới.
struct B {
    now: Timestamp,
    thread: String,
    kind: ThreadKind,
    msgs: Vec<Message>,
}

impl B {
    fn new(now: Timestamp, thread: &str, kind: ThreadKind) -> Self {
        Self {
            now,
            thread: thread.into(),
            kind,
            msgs: Vec::new(),
        }
    }

    fn at(&mut self, from: &str, mins_ago: i64, content: Content) -> &mut Message {
        let id = format!("{}-{}", self.thread, self.msgs.len() + 1);
        self.msgs.push(Message {
            styles: Vec::new(),
            ttl_ms: None,
            urgency: Default::default(),
            client_id: format!("c{id}"),
            id,
            thread_id: self.thread.clone(),
            thread_kind: self.kind,
            sender_id: from.into(),
            sender_name: name_of(from),
            is_self: from == ME,
            content,
            quote: None,
            mentions: Vec::new(),
            reactions: Vec::new(),
            recalled: false,
            status: SendStatus::Sent,
            sent_at: self.now - Duration::minutes(mins_ago),
        });
        self.msgs.last_mut().expect("vừa thêm")
    }

    fn text(&mut self, from: &str, mins_ago: i64, text: &str) -> &mut Message {
        self.at(from, mins_ago, Content::Text { text: text.into() })
    }

    fn image(
        &mut self,
        from: &str,
        mins_ago: i64,
        seed: usize,
        caption: Option<&str>,
    ) -> &mut Message {
        let (w, h) = if seed.is_multiple_of(2) {
            (1280, 853)
        } else {
            (900, 1200)
        };
        self.at(
            from,
            mins_ago,
            Content::Image {
                group_layout_id: None,
                url: photo(seed, w / 4, h / 4),
                thumb_url: Some(photo(seed, w / 4, h / 4)),
                width: Some(w),
                height: Some(h),
                caption: caption.map(Into::into),
            },
        )
    }

    fn last_quote(&self) -> QuotePreview {
        quote_of(self.msgs.last().expect("có tin"))
    }

    /// Tin "đệm" xen kẽ giữa các thành viên, để thử cuộn vô hạn.
    fn filler(
        &mut self,
        members: &[&str],
        from_mins: i64,
        count: usize,
        step: i64,
        lines: &[&str],
    ) {
        for i in 0..count {
            let who = members[(i * 7 / 3) % members.len()];
            let line = lines[i % lines.len()];
            self.text(who, from_mins - step * i as i64, line);
        }
    }

    fn finish(mut self, conv: Conversation) -> Thread {
        self.msgs.sort_by_key(|m| m.sent_at);
        Thread {
            conv,
            msgs: self.msgs,
        }
    }
}

fn conv(
    id: &str,
    kind: ThreadKind,
    title: &str,
    unread: u32,
    pinned: bool,
    muted: bool,
) -> Conversation {
    Conversation {
        flags: Default::default(),
        id: id.into(),
        kind,
        title: title.into(),
        avatar_url: None,
        last_message: None,
        unread_count: unread,
        pinned,
        muted,
        last_activity: None,
    }
}

const CHAT_LINES: [&str; 12] = [
    "Hôm nay bạn thế nào?",
    "Mình vẫn ổn, đang bận chút việc ở công ty 😅",
    "Tối nay rảnh không?",
    "Chắc tầm 8h mình mới xong",
    "Ok, xong thì nhắn mình nha",
    "Bạn xem phim mới chưa? Nghe nói hay lắm",
    "Chưa, cuối tuần đi xem cùng không?",
    "Được đó! Để mình đặt vé",
    "Nhớ mang theo áo khoác, dạo này trời lạnh",
    "Haha biết rồi mà",
    "Gửi mình địa chỉ quán hôm trước với",
    "Số 12 Nguyễn Thị Minh Khai nhé",
];

const DEV_LINES: [&str; 10] = [
    "Mình vừa sửa xong lỗi đăng nhập QR",
    "PR #42 ai review giúp với",
    "Test trên Windows ổn rồi nhé",
    "Còn phần đồng bộ tin nhắn cũ thì sao?",
    "Để mai mình làm tiếp, giờ buồn ngủ quá 😴",
    "Clippy báo 3 warning, mình sửa luôn",
    "Ok, merge vào dev đi",
    "Nhớ cập nhật PLAN.md nha",
    "Build wasm mất 40 giây, hơi lâu",
    "Bật cache sccache thử xem",
];

pub(super) fn seed(now: Timestamp) -> Seed {
    let users: Vec<User> = PEOPLE
        .iter()
        .map(|(id, name)| User {
            id: (*id).into(),
            display_name: (*name).into(),
            avatar_url: None,
            phone: None,
            is_friend: true,
        })
        .collect();

    // Vai trò của mình: trưởng nhóm "Dự án Rust", phó nhóm "Lớp K62", thành viên thường ở
    // "CLB Cầu lông" (nhóm này khoá đổi tên, tạo ghi chú, tạo bình chọn với thành viên).
    let group = |id: &str,
                 name: &str,
                 members: &[&str],
                 total: u32,
                 owner: &str,
                 deputies: &[&str],
                 settings: Option<GroupSettings>| Group {
        id: id.into(),
        name: name.into(),
        avatar_url: None,
        creator_id: Some(owner.into()),
        admin_ids: deputies.iter().map(|m| (*m).to_string()).collect(),
        member_ids: members.iter().map(|m| (*m).to_string()).collect(),
        member_count: total,
        settings,
    };
    let rust_members = [ME, "1002", "1001", "1004", "1012"];
    let family = [ME, "1009", "1010", "1011"];
    let class = [ME, "1014", "1003", "1005", "1006", "1013"];
    let badminton = [ME, "1006", "1013", "1002"];
    let groups = vec![
        group(
            "9001",
            "Nhóm Dự án Rust",
            &rust_members,
            5,
            ME,
            &["1002"],
            Some(GroupSettings {
                join_approval: true,
                new_members_see_history: true,
                sign_admin_msg: true,
                ..GroupSettings::default()
            }),
        ),
        group("9002", "Gia đình 🏠", &family, 4, "1010", &[], None),
        group(
            "9003",
            "Lớp K62 CNTT",
            &class,
            48,
            "1014",
            &[ME, "1003"],
            Some(GroupSettings {
                join_approval: true,
                admin_only_pin: true,
                ..GroupSettings::default()
            }),
        ),
        group(
            "9004",
            "CLB Cầu lông Q.7",
            &badminton,
            16,
            "1006",
            &["1013"],
            Some(GroupSettings {
                lock_rename: true,
                admin_only_pin: true,
                lock_create_note: true,
                lock_create_poll: true,
                ..GroupSettings::default()
            }),
        ),
    ];

    let mut threads = Vec::new();
    let day = 24 * 60;

    // ---- Nhóm Dự án Rust: đủ loại nội dung
    let mut b = B::new(now, "9001", ThreadKind::Group);
    b.filler(&rust_members, 3 * day, 45, 23, &DEV_LINES);
    // Tin cũ được ghim (nhảy tới phải tải thêm trang).
    let old_pin = b.msgs[7].clone();
    b.at(
        ME,
        2 * day + 30,
        Content::Poll {
            poll_id: 503,
            question: "Đặt tên cho bản phát hành 0.1?".into(),
        },
    );
    b.text(
        "1002",
        95,
        "Mọi người ơi, mình vừa đẩy bản build mới lên nhánh dev 🚀",
    );
    b.text("1001", 93, "Để mình kéo về chạy thử");
    // Album 2 ảnh có chú thích (ảnh đầu mang chú thích + reaction).
    b.image("1004", 90, 0, Some("Màn hình đăng nhập mới nè"))
        .reactions = vec![react("❤️", &["1001", "1002"]), react("👍", &[ME])];
    let img = b.last_quote();
    b.image("1004", 90, 3, None);
    b.text(ME, 85, "Đẹp quá! Logo nhìn gọn hơn hẳn").quote = Some(img);
    b.at(
        "1012",
        80,
        Content::File {
            url: "https://example.com/BaoCao_Sprint12.pdf".into(),
            name: "BaoCao_Sprint12.pdf".into(),
            size: 2_457_600,
        },
    );
    b.text("1012", 79, "@Hoàng Nam xem giúp mình mục 3 nhé")
        .mentions = vec![Mention {
        user_id: ME.into(),
        pos: 0,
        len: 10,
    }];
    b.text(ME, 70, "Ok để tối mình xem");
    let ok = b.last_quote();
    b.at(
        "1002",
        60,
        Content::Link {
            url: "https://dioxuslabs.com/learn/0.7/".into(),
            title: Some("Dioxus | Fullstack crossplatform app framework for Rust".into()),
            description: Some(
                "Build web, desktop, and mobile apps with a single Rust codebase.".into(),
            ),
            thumb_url: Some(photo(3, 160, 160)),
        },
    );
    b.at(
        "1001",
        55,
        Content::Sticker {
            id: 2,
            category_id: 10,
            url: Some(sticker(0)),
        },
    )
    .reactions = vec![react("😆", &["1002", "1004", ME])];
    b.text("1004", 50, "Ảnh này gửi nhầm nhóm 😅").recalled = true;
    b.at(
        "1001",
        45,
        Content::Voice {
            url: chime_wav(),
            duration_ms: Some(CHIME_MS),
        },
    );
    b.at(
        "1002",
        40,
        Content::Video {
            height: None,
            width: None,
            url: "https://example.com/demo.mp4".into(),
            thumb_url: Some(photo(1, 320, 180)),
            duration_ms: Some(42_000),
            caption: Some("Demo cuộn vô hạn".into()),
        },
    );
    b.at(
        "1004",
        30,
        Content::Gif {
            url: photo(4, 200, 150),
            thumb_url: Some(photo(4, 200, 150)),
        },
    );
    b.at(
        "1001",
        35,
        Content::Poll {
            poll_id: 502,
            question: "Trưa nay cả team ăn gì?".into(),
        },
    );
    b.at(
        "1002",
        25,
        Content::Poll {
            poll_id: 501,
            question: "Họp sprint 13 vào thứ mấy?".into(),
        },
    );
    b.at(
        "1001",
        8,
        Content::Reminder {
            title: "Họp online sprint review".into(),
            at: Some(at_local(now, 0, 20, 0)),
        },
    );
    b.text("1012", 12, "Cảm ơn bạn nhiều 🙏").quote = Some(ok);
    b.msgs.last_mut().expect("có tin").reactions = vec![react("❤️", &[ME])];
    b.text("1001", 6, "@Tất cả Tối nay họp online lúc 20:00 nhé")
        .mentions = vec![Mention {
        user_id: "-1".into(),
        pos: 0,
        len: 7,
    }];
    let meeting_pin = b.msgs.last().expect("có tin").clone();
    threads.push(b.finish(conv(
        "9001",
        ThreadKind::Group,
        "Nhóm Dự án Rust",
        5,
        true,
        false,
    )));

    // ---- Minh Anh: lịch sử dài để thử phân trang
    let mut b = B::new(now, "1001", ThreadKind::User);
    b.filler(&[ME, "1001"], 5 * day, 90, 70, &CHAT_LINES);
    b.text(ME, 40, "Cuối tuần này bạn có rảnh không?");
    b.text("1001", 31, "Bạn mình nè, đang tìm người đánh cầu lông cùng");
    b.at(
        "1001",
        30,
        Content::Contact {
            user_id: STRANGER_ID.into(),
            name: "Lâm Khánh Linh".into(),
            avatar_url: None,
            phone: Some(PHONE_STRANGER.into()),
        },
    );
    b.text("1001", 3, "Cuối tuần này đi cà phê không?");
    b.text("1001", 2, "Mình biết một quán mới mở ở Quận 3 ☕");
    b.at(
        "1001",
        1,
        Content::Location {
            lat: 10.779_783,
            lng: 106.686_404,
            title: Some("Cà phê Góc Phố".into()),
            address: Some("25 Trần Quốc Thảo, Phường Võ Thị Sáu, Quận 3, TP. Hồ Chí Minh".into()),
        },
    );
    threads.push(b.finish(conv("1001", ThreadKind::User, "Minh Anh", 2, true, false)));

    // ---- Trần Bảo: tin của mình đang gửi / lỗi
    let mut b = B::new(now, "1002", ThreadKind::User);
    b.text("1002", 300, "Bản thiết kế xong chưa bạn?");
    b.text(ME, 290, "Mình để trong Drive rồi nha");
    b.text("1002", 280, "Không thấy đâu cả 🤔");
    b.text(ME, 20, "Gửi file thiết kế cho bạn đây").status = SendStatus::Failed;
    b.text(ME, 18, "Alo, nhận được chưa?").status = SendStatus::Pending;
    threads.push(b.finish(conv("1002", ThreadKind::User, "Trần Bảo", 0, false, false)));

    // ---- Gia đình (tắt thông báo, nhiều chưa đọc)
    let mut b = B::new(now, "9002", ThreadKind::Group);
    b.text("1009", 200, "Cuối tuần các con về ăn cơm nhé");
    b.text("1011", 190, "Dạ con về ạ");
    // Album 3 ảnh có chú thích.
    b.image("1010", 150, 2, Some("Vườn rau nhà mình năm nay tốt lắm"));
    b.image("1010", 150, 1, None);
    b.image("1010", 150, 4, None);
    b.text("1009", 100, "Nam ơi nhớ mua bánh cho bà nhé");
    b.at(
        "1011",
        90,
        Content::Reminder {
            title: "Sinh nhật bà nội 🎂".into(),
            at: Some(at_local(now, 3, 18, 0)),
        },
    );
    b.text("1011", 80, "Mẹ ơi con mua rồi");
    b.text("1009", 75, "Tốt quá ❤️");
    threads.push(b.finish(conv(
        "9002",
        ThreadKind::Group,
        "Gia đình 🏠",
        12,
        false,
        true,
    )));

    // ---- Lê Thu Hà: ảnh
    let mut b = B::new(now, "1003", ThreadKind::User);
    b.text(ME, 160, "Hà ơi gửi mình ảnh hôm đi Đà Lạt với");
    b.text("1003", 130, "Đây nè");
    // Album 6 ảnh (lưới 2×2, ô cuối "+2").
    for seed in [1, 2, 3, 4, 0, 5] {
        b.image("1003", 129, seed, None);
    }
    b.at(
        "1003",
        127,
        Content::Video {
            height: None,
            width: None,
            url: "https://example.com/thac-datanla.mp4".into(),
            thumb_url: Some(photo(3, 320, 180)),
            duration_ms: Some(27_000),
            caption: Some("Thác Datanla nè, nước mát lắm".into()),
        },
    );
    b.at(
        "1003",
        126,
        Content::Voice {
            url: chime_wav(),
            duration_ms: Some(CHIME_MS),
        },
    );
    b.text(ME, 100, "Gửi mình liên hệ của anh Đăng với");
    b.at(
        "1003",
        98,
        Content::Contact {
            user_id: "1006".into(),
            name: "Vũ Hải Đăng".into(),
            avatar_url: None,
            phone: Some("0912 345 006".into()),
        },
    );
    threads.push(b.finish(conv("1003", ThreadKind::User, "Lê Thu Hà", 1, false, false)));

    // ---- Phạm Quốc Huy: sticker hôm qua
    let mut b = B::new(now, "1004", ThreadKind::User);
    b.text(ME, day + 120, "Cảm ơn ông đã giúp hôm qua nhé");
    b.at(
        "1004",
        day + 100,
        Content::Sticker {
            id: 5,
            category_id: 10,
            url: Some(sticker(1)),
        },
    );
    threads.push(b.finish(conv(
        "1004",
        ThreadKind::User,
        "Phạm Quốc Huy",
        0,
        false,
        false,
    )));

    // ---- Đỗ Ngọc Lan: tin thoại
    let mut b = B::new(now, "1005", ThreadKind::User);
    b.text("1005", day + 400, "Chị gửi em ghi âm buổi họp nhé");
    b.at(
        "1005",
        day + 399,
        Content::Voice {
            url: "https://example.com/hop.m4a".into(),
            duration_ms: Some(74_000),
        },
    );
    threads.push(b.finish(conv(
        "1005",
        ThreadKind::User,
        "Đỗ Ngọc Lan",
        0,
        false,
        false,
    )));

    // ---- Lớp K62 (tắt thông báo)
    let mut b = B::new(now, "9003", ThreadKind::Group);
    b.text(
        "1014",
        2 * day + 200,
        "Thông báo: họp lớp vào 20/12 tại nhà hàng Sen",
    );
    b.text("1013", 2 * day + 180, "Mình đăng ký 2 người nhé");
    b.text("1006", 2 * day + 170, "+1");
    threads.push(b.finish(conv(
        "9003",
        ThreadKind::Group,
        "Lớp K62 CNTT",
        3,
        false,
        true,
    )));

    // ---- Vũ Hải Đăng: link
    let mut b = B::new(now, "1006", ThreadKind::User);
    b.text("1006", 3 * day + 30, "Đọc bài này hay nè");
    b.at(
        "1006",
        3 * day + 29,
        Content::Link {
            url: "https://www.rust-lang.org/vi".into(),
            title: Some("Ngôn ngữ lập trình Rust".into()),
            description: Some(
                "Một ngôn ngữ giúp mọi người xây dựng phần mềm tin cậy và hiệu quả.".into(),
            ),
            thumb_url: Some(photo(2, 160, 160)),
        },
    );
    threads.push(b.finish(conv(
        "1006",
        ThreadKind::User,
        "Vũ Hải Đăng",
        0,
        false,
        false,
    )));

    // ---- Bùi Thanh Tâm: file
    let mut b = B::new(now, "1007", ThreadKind::User);
    b.text(ME, 5 * day + 20, "Anh gửi em hợp đồng nhé");
    b.at(
        ME,
        5 * day + 19,
        Content::File {
            url: "https://example.com/HopDong_ThueNha_2027.docx".into(),
            name: "HopDong_ThueNha_2027.docx".into(),
            size: 184_320,
        },
    );
    threads.push(b.finish(conv(
        "1007",
        ThreadKind::User,
        "Bùi Thanh Tâm",
        0,
        false,
        false,
    )));

    // ---- CLB Cầu lông: tin cuối bị thu hồi
    let mut b = B::new(now, "9004", ThreadKind::Group);
    b.text("1006", 6 * day + 60, "Thứ 7 này sân số 3 nha mọi người");
    let court_pin = b.msgs.last().expect("có tin").clone();
    b.text("1013", 6 * day + 50, "Ok anh");
    b.text("1002", 6 * day + 40, "Mình đến trễ 15 phút")
        .recalled = true;
    threads.push(b.finish(conv(
        "9004",
        ThreadKind::Group,
        "CLB Cầu lông Q.7",
        0,
        false,
        false,
    )));

    // ---- Ngô Quỳnh: cũ
    let mut b = B::new(now, "1008", ThreadKind::User);
    b.text(ME, 20 * day, "Chúc mừng sinh nhật nha! 🎂")
        .reactions = vec![react("❤️", &["1008"])];
    b.text("1008", 20 * day - 10, "Cảm ơn Nam nhiều nhé 🥰");
    threads.push(b.finish(conv("1008", ThreadKind::User, "Ngô Quỳnh", 0, false, false)));

    // ---- Hồ Mỹ Linh: tin hệ thống/không hỗ trợ
    let mut b = B::new(now, "1013", ThreadKind::User);
    b.at(
        "1013",
        9 * day,
        Content::Unsupported {
            kind: "call".into(),
            summary: "Cuộc gọi thoại nhỡ".into(),
        },
    );
    threads.push(b.finish(conv(
        "1013",
        ThreadKind::User,
        "Hồ Mỹ Linh",
        0,
        false,
        false,
    )));

    let pin = |m: &Message| BoardItem::PinnedMessage {
        message_id: m.id.clone(),
        sender_id: m.sender_id.clone(),
        preview: preview_text(&m.content),
    };
    let note = |id: &str, title: &str, creator: &str, mins_ago: i64| BoardItem::Note {
        id: id.into(),
        title: title.into(),
        creator_id: Some(creator.into()),
        created_at: Some(now - Duration::minutes(mins_ago)),
    };
    let board_poll = |id: u64, q: &str| BoardItem::Poll {
        poll_id: id,
        question: q.into(),
    };
    let boards = HashMap::from([
        (
            "9001".to_string(),
            vec![
                pin(&meeting_pin),
                board_poll(501, "Họp sprint 13 vào thứ mấy?"),
                board_poll(502, "Trưa nay cả team ăn gì?"),
                note(
                    "n1",
                    "Quy ước nhánh: feat/… cho tính năng, fix/… cho sửa lỗi. Mỗi PR cần ít nhất 1 người duyệt.",
                    "1002",
                    day + 300,
                ),
                board_poll(503, "Đặt tên cho bản phát hành 0.1?"),
                pin(&old_pin),
            ],
        ),
        (
            "9003".to_string(),
            vec![note(
                "n2",
                "Họp lớp 20/12 tại nhà hàng Sen — đóng 300.000đ/người trước ngày 15/12",
                "1014",
                2 * day + 210,
            )],
        ),
        (
            "9004".to_string(),
            vec![
                pin(&court_pin),
                note(
                    "n3",
                    "Lịch cố định: thứ 7 hằng tuần, 7h–9h sáng, sân số 3. Quỹ nhóm 100.000đ/tháng.",
                    "1006",
                    10 * day,
                ),
            ],
        ),
    ]);
    let pending = HashMap::from([
        ("9001".to_string(), vec!["3001".into(), "2002".into()]),
        ("9003".to_string(), vec!["2003".into()]),
    ]);
    let links = HashMap::from([
        ("9001".to_string(), "https://zalo.me/g/mockrust01".into()),
        ("9004".to_string(), "https://zalo.me/g/mockcaulong7".into()),
    ]);

    Seed {
        users,
        groups,
        threads,
        polls: polls(now),
        boards,
        pending,
        links,
    }
}

/// Mốc giờ địa phương `hour:minute` của ngày (hôm nay + `days`).
pub(super) fn at_local(now: Timestamp, days: i64, hour: u8, minute: u8) -> Timestamp {
    let t = crate::util::local(now + Duration::days(days));
    let clock = time::Time::from_hms(hour, minute, 0).unwrap_or(time::Time::MIDNIGHT);
    t.replace_time(clock).to_offset(time::UtcOffset::UTC)
}

/// Bình chọn trong "Nhóm Dự án Rust": nhiều lựa chọn (mình đã chọn), ẩn danh, đã khoá.
/// `voter_ids` luôn đầy đủ ở đây; `MockBackend::poll` giấu đi nếu ẩn danh.
fn polls(now: Timestamp) -> Vec<PollDetail> {
    let opt = |id: u64, text: &str, voters: &[&str]| PollOption {
        id,
        text: text.into(),
        votes: voters.len() as u32,
        voted: voters.contains(&ME),
        voter_ids: voters.iter().map(|v| (*v).to_string()).collect(),
    };
    let mut v = vec![
        PollDetail {
            id: 501,
            group_id: "9001".into(),
            question: "Họp sprint 13 vào thứ mấy?".into(),
            options: vec![
                opt(1, "Thứ Hai, 20:00", &[ME, "1001", "1004"]),
                opt(2, "Thứ Tư, 20:00", &["1002", "1012"]),
                opt(3, "Thứ Sáu, 21:00", &["1001"]),
            ],
            creator_id: Some("1002".into()),
            multi_choice: true,
            allow_add_option: true,
            anonymous: false,
            closed: false,
            expires_at: Some(at_local(now, 2, 23, 0)),
            total_voters: 0,
        },
        PollDetail {
            id: 502,
            group_id: "9001".into(),
            question: "Trưa nay cả team ăn gì?".into(),
            options: vec![
                opt(1, "Cơm tấm", &["1002", "1004", "1012"]),
                opt(2, "Bún bò Huế", &["1001"]),
                opt(3, "Phở", &[]),
            ],
            creator_id: Some("1001".into()),
            multi_choice: false,
            allow_add_option: false,
            anonymous: true,
            closed: false,
            expires_at: None,
            total_voters: 0,
        },
        PollDetail {
            id: 503,
            group_id: "9001".into(),
            question: "Đặt tên cho bản phát hành 0.1?".into(),
            options: vec![
                opt(1, "Bình Minh", &[ME, "1002", "1004"]),
                opt(2, "Sông Hàn", &["1001", "1012"]),
            ],
            creator_id: Some(ME.into()),
            multi_choice: false,
            allow_add_option: false,
            anonymous: false,
            closed: true,
            expires_at: Some(now - Duration::days(1)),
            total_voters: 0,
        },
    ];
    for p in &mut v {
        p.total_voters = total_voters(p);
    }
    v
}

/// Số người đã bình chọn (không trùng).
pub(super) fn total_voters(p: &PollDetail) -> u32 {
    let mut all: Vec<&String> = p.options.iter().flat_map(|o| &o.voter_ids).collect();
    all.sort();
    all.dedup();
    all.len() as u32
}

/// Thẻ phân loại hội thoại.
pub(super) fn labels() -> Vec<Label> {
    let label = |id: i64, text: &str, color: &str, emoji: &str, threads: &[&str]| Label {
        id,
        text: text.into(),
        color: color.into(),
        emoji: Some(emoji.into()),
        thread_ids: threads.iter().map(|t| (*t).to_string()).collect(),
    };
    vec![
        label(1, "Công việc", "#2e90fa", "💼", &["9001", "1002", "1007"]),
        label(2, "Gia đình", "#12b76a", "🏠", &["9002"]),
        label(3, "Bạn thân", "#ee46bc", "💖", &["1001", "1003"]),
    ]
}

/// Phần trang cá nhân mà MockBackend tự giữ (tên gốc nằm ở `PEOPLE`/`STRANGERS`).
#[derive(Clone, Debug, Default)]
pub(super) struct ProfileExtra {
    pub alias: Option<String>,
    pub gender: Gender,
    pub dob: Option<String>,
    pub bio: Option<String>,
    pub cover: Option<usize>,
    /// Hoạt động lần cuối: số phút trước.
    pub last_online_mins: Option<i64>,
    pub blocked: bool,
}

/// Trang cá nhân giả theo id (tên gợi nhớ, giới tính, ngày sinh, giới thiệu...).
pub(super) fn profile_extras() -> HashMap<String, ProfileExtra> {
    use Gender::{Female as F, Male as M};
    /// (id, giới tính, ngày sinh, giới thiệu, phút từ lần hoạt động cuối).
    type Row = (
        &'static str,
        Gender,
        Option<&'static str>,
        Option<&'static str>,
        Option<i64>,
    );
    let rows: [Row; 18] = [
        (
            "1001",
            F,
            Some("1999-03-08"),
            Some("Cà phê sáng, code chiều, cầu lông tối ☕🏸"),
            Some(2),
        ),
        (
            "1002",
            M,
            Some("1997-11-20"),
            Some("Rustacean 🦀"),
            Some(14),
        ),
        (
            "1003",
            F,
            None,
            Some("Thích đi Đà Lạt và chụp ảnh phim"),
            Some(60),
        ),
        ("1004", M, Some("1996-07-01"), None, Some(3 * 60)),
        (
            "1005",
            F,
            Some("1994-01-15"),
            Some("Quản lý dự án — gọi trước khi họp nhé"),
            Some(26 * 60),
        ),
        (
            "1006",
            M,
            Some("1995-09-09"),
            Some("Đánh cầu thứ 7 hằng tuần"),
            Some(5),
        ),
        ("1007", F, None, None, Some(3 * 24 * 60)),
        ("1008", F, Some("2000-12-02"), Some("🎂 02/12"), Some(40)),
        ("1009", F, None, None, Some(90)),
        ("1010", M, None, None, Some(8 * 60)),
        ("1011", F, None, Some("Yêu bếp, yêu nhà"), Some(30)),
        (
            "1012",
            M,
            Some("1998-04-30"),
            Some("Backend dev · Sài Gòn"),
            Some(1),
        ),
        ("1013", F, None, None, Some(9 * 24 * 60)),
        (
            "1014",
            M,
            Some("1997-02-14"),
            Some("Lớp trưởng K62 CNTT"),
            Some(20),
        ),
        ("2001", F, None, Some("Học tiếng Anh mỗi tối"), Some(15)),
        ("2002", M, None, None, Some(4 * 60)),
        ("2003", M, None, None, None),
        (
            "3001",
            F,
            Some("2001-06-21"),
            Some("Tìm bạn đánh cầu lông quận 7 🏸"),
            Some(45),
        ),
    ];
    let mut map: HashMap<String, ProfileExtra> = rows
        .into_iter()
        .enumerate()
        .map(|(i, (id, gender, dob, bio, last))| {
            (
                id.to_string(),
                ProfileExtra {
                    alias: None,
                    gender,
                    dob: dob.map(Into::into),
                    bio: bio.map(Into::into),
                    cover: (i % 3 != 2).then_some(i),
                    last_online_mins: last,
                    blocked: false,
                },
            )
        })
        .collect();
    // Một tên gợi nhớ có sẵn và một người đã bị chặn.
    if let Some(p) = map.get_mut("1012") {
        p.alias = Some("Khang (team Rust)".into());
    }
    if let Some(p) = map.get_mut("1013") {
        p.blocked = true;
    }
    map.insert(
        ME.into(),
        ProfileExtra {
            gender: M,
            dob: Some("1998-05-12".into()),
            bio: Some("Thích code Rust và đánh cầu lông 🏸".into()),
            cover: Some(3),
            ..ProfileExtra::default()
        },
    );
    map
}

/// Câu trả lời tự động của "người kia".
pub(super) fn auto_reply(text: &str, n: u64) -> &'static str {
    const REPLIES: [&str; 6] = [
        "Ok bạn 👍",
        "Haha đúng rồi",
        "Để mình xem rồi báo lại nhé",
        "Tuyệt vời!",
        "Mình đồng ý",
        "Chút nữa mình gọi lại nha",
    ];
    if text.trim_end().ends_with('?') {
        "Để mình suy nghĩ chút nhé 🤔"
    } else {
        REPLIES[n as usize % REPLIES.len()]
    }
}
