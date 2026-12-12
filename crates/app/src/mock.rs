//! Dữ liệu giả cho Phase 0 — xoá khi nối API thật (Phase 3).

#[derive(Clone, PartialEq)]
pub struct Msg {
    pub mine: bool,
    pub sender: String,
    pub text: String,
    pub time: String,
}

#[derive(Clone, PartialEq)]
pub struct Convo {
    pub id: usize,
    pub name: String,
    pub is_group: bool,
    pub online: bool,
    pub unread: u32,
    pub time: String,
    pub messages: Vec<Msg>,
}

impl Convo {
    pub fn preview(&self) -> String {
        match self.messages.last() {
            Some(m) if m.mine => format!("Bạn: {}", m.text),
            Some(m) if self.is_group => format!("{}: {}", m.sender, m.text),
            Some(m) => m.text.clone(),
            None => String::new(),
        }
    }
}

fn msg(mine: bool, sender: &str, text: &str, time: &str) -> Msg {
    Msg {
        mine,
        sender: sender.into(),
        text: text.into(),
        time: time.into(),
    }
}

pub fn conversations() -> Vec<Convo> {
    vec![
        Convo {
            id: 0,
            name: "Minh Anh".into(),
            is_group: false,
            online: true,
            unread: 2,
            time: "5 phút".into(),
            messages: vec![
                msg(
                    false,
                    "Minh Anh",
                    "Chào bạn, chiều nay họp lúc mấy giờ nhỉ?",
                    "14:02",
                ),
                msg(true, "Tôi", "3 giờ nhé, phòng họp tầng 2", "14:03"),
                msg(false, "Minh Anh", "Ok, mình sẽ mang laptop", "14:05"),
                msg(false, "Minh Anh", "Nhớ gửi tài liệu trước nha 📄", "14:05"),
            ],
        },
        Convo {
            id: 1,
            name: "Nhóm Dự án Rust".into(),
            is_group: true,
            online: false,
            unread: 5,
            time: "12 phút".into(),
            messages: vec![
                msg(false, "Hùng", "Đã merge PR websocket hub", "13:40"),
                msg(false, "Lan", "Tuyệt, để mình test lại", "13:42"),
                msg(true, "Tôi", "Mình đang làm phần giao diện chat", "13:50"),
                msg(false, "Hùng", "Nhớ dùng màu #0068ff nhé", "13:51"),
            ],
        },
        Convo {
            id: 2,
            name: "Trần Bảo".into(),
            is_group: false,
            online: false,
            unread: 0,
            time: "1 giờ".into(),
            messages: vec![msg(true, "Tôi", "Cảm ơn bạn nhiều!", "12:10")],
        },
        Convo {
            id: 3,
            name: "Gia đình".into(),
            is_group: true,
            online: false,
            unread: 0,
            time: "Hôm qua".into(),
            messages: vec![msg(false, "Mẹ", "Cuối tuần về ăn cơm nhé con", "20:15")],
        },
        Convo {
            id: 4,
            name: "Phạm Thu Hà".into(),
            is_group: false,
            online: true,
            unread: 0,
            time: "2 ngày".into(),
            messages: vec![msg(false, "Phạm Thu Hà", "Hẹn gặp lại 👋", "09:30")],
        },
    ]
}
