//! Dữ liệu giả (tiếng Việt) cho MockBackend: ~12 hội thoại với đủ loại nội dung.

use shared::Timestamp;
use shared::model::{
    Content, Conversation, FriendRequest, Group, Mention, Message, QuotePreview, Reaction,
    SendStatus, ThreadKind, User,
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

    let group = |id: &str, name: &str, members: &[&str], total: u32| Group {
        id: id.into(),
        name: name.into(),
        avatar_url: None,
        creator_id: members.get(1).map(|m| (*m).to_string()),
        admin_ids: members
            .get(1)
            .map(|m| vec![(*m).to_string()])
            .unwrap_or_default(),
        member_ids: members.iter().map(|m| (*m).to_string()).collect(),
        member_count: total,
        settings: None,
    };
    let rust_members = [ME, "1002", "1001", "1004", "1012"];
    let family = [ME, "1009", "1010", "1011"];
    let class = [ME, "1014", "1003", "1005", "1006", "1013"];
    let badminton = [ME, "1006", "1013", "1002"];
    let groups = vec![
        group("9001", "Nhóm Dự án Rust", &rust_members, 5),
        group("9002", "Gia đình 🏠", &family, 4),
        group("9003", "Lớp K62 CNTT", &class, 48),
        group("9004", "CLB Cầu lông Q.7", &badminton, 16),
    ];

    let mut threads = Vec::new();
    let day = 24 * 60;

    // ---- Nhóm Dự án Rust: đủ loại nội dung
    let mut b = B::new(now, "9001", ThreadKind::Group);
    b.filler(&rust_members, 3 * day, 45, 23, &DEV_LINES);
    b.text(
        "1002",
        95,
        "Mọi người ơi, mình vừa đẩy bản build mới lên nhánh dev 🚀",
    );
    b.text("1001", 93, "Để mình kéo về chạy thử");
    b.image("1004", 90, 0, Some("Màn hình đăng nhập mới nè"))
        .reactions = vec![react("❤️", &["1001", "1002"]), react("👍", &[ME])];
    let img = b.last_quote();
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
            url: "https://example.com/voice.m4a".into(),
            duration_ms: Some(14_000),
        },
    );
    b.at(
        "1002",
        40,
        Content::Video {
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
        "1002",
        25,
        Content::Unsupported {
            kind: "poll".into(),
            summary: "Trần Bảo đã tạo bình chọn “Họp vào thứ mấy?”".into(),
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
    b.text("1001", 3, "Cuối tuần này đi cà phê không?");
    b.text("1001", 2, "Mình biết một quán mới mở ở Quận 3 ☕");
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
    b.image("1010", 150, 2, Some("Vườn rau nhà mình năm nay tốt lắm"));
    b.image("1010", 149, 1, None);
    b.text("1009", 100, "Nam ơi nhớ mua bánh cho bà nhé");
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
    b.image("1003", 129, 1, None);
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

    Seed {
        users,
        groups,
        threads,
    }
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
