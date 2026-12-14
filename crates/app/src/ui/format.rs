//! Định dạng hiển thị: xem trước tin nhắn, thời gian tương đối, dung lượng, thời lượng.

use shared::Timestamp;
use shared::model::{Content, Conversation, Message, ThreadKind};

use crate::util::{fold, local, now};

/// Mô tả ngắn một nội dung (dùng cho danh sách hội thoại, trích dẫn, kết quả tìm kiếm).
pub fn preview_text(content: &Content) -> String {
    match content {
        Content::Text { text } => text.replace('\n', " "),
        Content::Image { caption, .. } => with_caption("[Hình ảnh]", caption),
        Content::File { name, .. } => format!("[File] {name}"),
        Content::Sticker { .. } => "[Sticker]".into(),
        Content::Video { caption, .. } => with_caption("[Video]", caption),
        Content::Voice { .. } => "[Tin nhắn thoại]".into(),
        Content::Gif { .. } => "[GIF]".into(),
        Content::Link { url, title, .. } => format!("[Link] {}", title.as_deref().unwrap_or(url)),
        Content::Poll { question, .. } => format!("[Bình chọn] {question}"),
        Content::Contact { name, .. } => format!("[Danh thiếp] {name}"),
        Content::Location { title, .. } => match title {
            Some(t) if !t.is_empty() => format!("[Vị trí] {t}"),
            _ => "[Vị trí]".into(),
        },
        Content::Reminder { title, .. } => format!("[Nhắc hẹn] {title}"),
        Content::Unsupported { summary, .. } => summary.clone(),
    }
}

fn with_caption(tag: &str, caption: &Option<String>) -> String {
    match caption.as_deref().map(str::trim) {
        Some(c) if !c.is_empty() => format!("{tag} {c}"),
        _ => tag.to_string(),
    }
}

/// Dòng xem trước của một hội thoại: "Bạn: ...", "Tên: ..." (nhóm).
pub fn conversation_preview(c: &Conversation) -> String {
    let Some(m) = &c.last_message else {
        return String::new();
    };
    let body = if m.recalled {
        "Tin nhắn đã được thu hồi".to_string()
    } else {
        preview_text(&m.content)
    };
    if matches!(m.content, Content::Unsupported { .. }) && !m.recalled {
        return body;
    }
    if m.is_self {
        format!("Bạn: {body}")
    } else if c.kind == ThreadKind::Group {
        match m.sender_name.as_deref() {
            Some(n) => format!("{}: {body}", short_name(n)),
            None => body,
        }
    } else {
        body
    }
}

/// Tên gọi ngắn (từ cuối) cho nhóm: "Trần Bảo" → "Bảo".
pub fn short_name(name: &str) -> &str {
    name.split_whitespace().last().unwrap_or(name)
}

pub fn sender_label(m: &Message) -> String {
    if m.is_self {
        "Bạn".into()
    } else {
        m.sender_name.clone().unwrap_or_else(|| m.sender_id.clone())
    }
}

fn same_day(a: Timestamp, b: Timestamp) -> bool {
    local(a).date() == local(b).date()
}

fn is_yesterday(ts: Timestamp, today: Timestamp) -> bool {
    local(today)
        .date()
        .previous_day()
        .is_some_and(|d| d == local(ts).date())
}

/// Giờ:phút địa phương.
pub fn clock(ts: Timestamp) -> String {
    let t = local(ts);
    format!("{:02}:{:02}", t.hour(), t.minute())
}

/// Thời gian ở danh sách hội thoại: "14:05" hôm nay, "Hôm qua", "dd/MM", năm khác "dd/MM/yy".
pub fn list_time(ts: Timestamp) -> String {
    let today = now();
    if same_day(ts, today) {
        return clock(ts);
    }
    if is_yesterday(ts, today) {
        return "Hôm qua".into();
    }
    let t = local(ts);
    if t.year() == local(today).year() {
        format!("{:02}/{:02}", t.day(), u8::from(t.month()))
    } else {
        format!(
            "{:02}/{:02}/{:02}",
            t.day(),
            u8::from(t.month()),
            t.year() % 100
        )
    }
}

/// Nhãn ngăn cách ngày trong khung chat.
pub fn day_label(ts: Timestamp) -> String {
    let today = now();
    if same_day(ts, today) {
        return "Hôm nay".into();
    }
    if is_yesterday(ts, today) {
        return "Hôm qua".into();
    }
    let t = local(ts);
    format!(
        "{}, {:02}/{:02}/{}",
        weekday(t.weekday()),
        t.day(),
        u8::from(t.month()),
        t.year()
    )
}

fn weekday(w: time::Weekday) -> &'static str {
    match w {
        time::Weekday::Monday => "Thứ Hai",
        time::Weekday::Tuesday => "Thứ Ba",
        time::Weekday::Wednesday => "Thứ Tư",
        time::Weekday::Thursday => "Thứ Năm",
        time::Weekday::Friday => "Thứ Sáu",
        time::Weekday::Saturday => "Thứ Bảy",
        time::Weekday::Sunday => "Chủ Nhật",
    }
}

/// Một thời điểm đầy đủ (nhắc hẹn, hạn bình chọn): "Hôm nay lúc 20:00", "Ngày mai lúc 18:00",
/// "Thứ Năm, 18/12/2026 lúc 18:00".
pub fn when_label(ts: Timestamp) -> String {
    let today = now();
    let (t, d) = (local(ts), local(today).date());
    let day = if t.date() == d {
        "Hôm nay".to_string()
    } else if d.next_day() == Some(t.date()) {
        "Ngày mai".to_string()
    } else if d.previous_day() == Some(t.date()) {
        "Hôm qua".to_string()
    } else {
        format!(
            "{}, {:02}/{:02}/{}",
            weekday(t.weekday()),
            t.day(),
            u8::from(t.month()),
            t.year()
        )
    };
    format!("{day} lúc {}", clock(ts))
}

/// "Truy cập 5 phút trước" / "Vừa truy cập" / "Truy cập 12/11/2026".
pub fn last_seen(ts: Timestamp) -> String {
    let mins = (now() - ts).whole_minutes().max(0);
    match mins {
        0..5 => "Vừa truy cập".into(),
        5..60 => format!("Truy cập {mins} phút trước"),
        60..1440 => format!("Truy cập {} giờ trước", mins / 60),
        1440..10_080 => format!("Truy cập {} ngày trước", mins / 1440),
        _ => {
            let t = local(ts);
            format!(
                "Truy cập {:02}/{:02}/{}",
                t.day(),
                u8::from(t.month()),
                t.year()
            )
        }
    }
}

/// Ngày sinh "YYYY-MM-DD" → "12/05/1998" (giữ nguyên nếu sai dạng).
pub fn dob_label(dob: &str) -> String {
    match dob.split('-').collect::<Vec<_>>().as_slice() {
        [y, m, d] => format!("{d}/{m}/{y}"),
        _ => dob.to_string(),
    }
}

/// Giá trị cho ô `datetime-local` theo giờ địa phương ("YYYY-MM-DDTHH:MM").
pub fn datetime_local_value(ts: Timestamp) -> String {
    let t = local(ts);
    format!(
        "{}-{:02}-{:02}T{:02}:{:02}",
        t.year(),
        u8::from(t.month()),
        t.day(),
        t.hour(),
        t.minute()
    )
}

pub fn same_local_day(a: Timestamp, b: Timestamp) -> bool {
    same_day(a, b)
}

/// "1,2 MB" (dấu phẩy thập phân kiểu Việt).
pub fn file_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{bytes} B")
    } else {
        format!("{v:.1} {}", UNITS[i]).replace('.', ",")
    }
}

/// Đang tắt thông báo thật sự (tắt có hạn mà đã hết hạn → coi như đang bật).
pub fn is_muted(c: &Conversation) -> bool {
    c.muted && c.flags.muted_until.is_none_or(|t| t > now())
}

/// Thời gian còn lại của "tắt thông báo": "Còn 3 giờ 20 phút", "Đến 08:00 sáng mai",
/// "Đến khi mở lại".
pub fn mute_label(c: &Conversation) -> String {
    let Some(until) = c.flags.muted_until else {
        return "Đến khi mở lại".into();
    };
    let mins = (until - now()).whole_minutes().max(0);
    let t = local(until);
    if mins >= 6 * 60 {
        let day = if t.date() == local(now()).date() {
            "hôm nay"
        } else {
            "mai"
        };
        let part = if t.hour() < 12 { "sáng" } else { "chiều" };
        return format!("Đến {} {part} {day}", clock(until));
    }
    match (mins / 60, mins % 60) {
        (0, 0) => "Còn chưa tới 1 phút".into(),
        (0, m) => format!("Còn {m} phút"),
        (h, 0) => format!("Còn {h} giờ"),
        (h, m) => format!("Còn {h} giờ {m} phút"),
    }
}

/// "sau 1 ngày" / "sau 7 ngày" cho tin tự xoá của hội thoại.
pub fn auto_delete_label(ms: u64) -> String {
    format!("sau {}", span_label(ms))
}

/// Khoảng thời gian gọn: "10 giây", "1 phút", "1 giờ", "7 ngày".
pub fn span_label(ms: u64) -> String {
    let s = ms / 1000;
    match s {
        0..60 => format!("{} giây", s.max(1)),
        60..3600 => format!("{} phút", s / 60),
        3600..86_400 => format!("{} giờ", s / 3600),
        _ => format!("{} ngày", s / 86_400),
    }
}

/// Thời gian còn lại của tin tự huỷ: "45 giây", "12 phút", "3 giờ", "1 ngày".
pub fn ttl_left(m: &Message) -> Option<String> {
    let ttl = m.ttl_ms?;
    let elapsed = (now() - m.sent_at).whole_milliseconds().max(0) as u64;
    let left = ttl.saturating_sub(elapsed);
    // Làm tròn lên để "còn 1 phút" không thành "còn 59 giây" ngay khi vừa gửi.
    let up = |unit: u64| left.div_ceil(unit) * unit;
    Some(match left / 1000 {
        0..60 => span_label(up(1000)),
        60..3600 => span_label(up(60_000)),
        3600..86_400 => span_label(up(3_600_000)),
        _ => span_label(up(86_400_000)),
    })
}

/// "m:ss".
pub fn duration(ms: u64) -> String {
    let s = ms / 1000;
    format!("{}:{:02}", s / 60, s % 60)
}

/// Phần mở rộng file viết hoa ("PDF"), rỗng nếu không có.
pub fn file_ext(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((_, ext)) if ext.len() <= 5 => ext.to_uppercase(),
        _ => String::new(),
    }
}

/// Tên miền của URL để hiện ở thẻ link.
pub fn domain(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    host.strip_prefix("www.").unwrap_or(host)
}

/// Khoá sắp xếp tên kiểu danh bạ: không dấu trước (để "Đức" nằm cạnh "Dũng"), có dấu sau để
/// thứ tự ổn định.
pub fn name_sort_key(name: &str) -> (String, String) {
    (fold(name.trim()), name.trim().to_lowercase())
}

/// Chữ cái đầu mục A–Z của danh bạ ("Đỗ Lan" → 'D'); không phải chữ cái → '#'.
pub fn index_letter(name: &str) -> char {
    fold(name.trim())
        .chars()
        .next()
        .filter(char::is_ascii_alphabetic)
        .map_or('#', |c| c.to_ascii_uppercase())
}

/// Tiêu đề cửa sổ (và tooltip khay) theo số tin chưa đọc: `Nhắn (N)`.
pub fn badge_title(unread: u32) -> String {
    match unread {
        0 => "Nhắn".to_string(),
        n if n > 99 => "Nhắn (99+)".to_string(),
        n => format!("Nhắn ({n})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badge_title_caps_at_99() {
        assert_eq!(badge_title(0), "Nhắn");
        assert_eq!(badge_title(7), "Nhắn (7)");
        assert_eq!(badge_title(150), "Nhắn (99+)");
    }

    #[test]
    fn contact_index_and_order() {
        assert_eq!(index_letter("Đỗ Ngọc Lan"), 'D');
        assert_eq!(index_letter("  ánh"), 'A');
        assert_eq!(index_letter("123"), '#');
        assert_eq!(index_letter("😀 Vui"), '#');
        let mut names = vec!["Đức", "Bảo", "Dũng", "An", "Ánh"];
        names.sort_by_key(|n| name_sort_key(n));
        assert_eq!(names, ["An", "Ánh", "Bảo", "Đức", "Dũng"]);
    }

    #[test]
    fn time_labels() {
        assert_eq!(dob_label("1998-05-12"), "12/05/1998");
        assert_eq!(dob_label("?"), "?");
        let t = now();
        assert!(when_label(t).starts_with("Hôm nay lúc "));
        assert!(when_label(t + time::Duration::days(1)).starts_with("Ngày mai lúc "));
        assert_eq!(last_seen(t), "Vừa truy cập");
        assert_eq!(
            last_seen(t - time::Duration::minutes(90)),
            "Truy cập 1 giờ trước"
        );
        let v = datetime_local_value(t);
        assert_eq!(
            crate::util::parse_local_datetime(&v).map(clock),
            Some(clock(t))
        );
    }

    #[test]
    fn sizes_and_durations() {
        assert_eq!(file_size(512), "512 B");
        assert_eq!(file_size(2_457_600), "2,3 MB");
        assert_eq!(duration(74_000), "1:14");
        assert_eq!(
            domain("https://www.rust-lang.org/vi/learn"),
            "rust-lang.org"
        );
        assert_eq!(file_ext("BaoCao.pdf"), "PDF");
    }
}
