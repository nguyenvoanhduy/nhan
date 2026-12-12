//! `@nhắc tên` trong ô soạn tin nhóm: tìm từ khoá sau `@` ở con trỏ, lọc thành viên, tính vị trí
//! (UTF-16, như Zalo) của các mention trên chữ cuối cùng khi gửi.

use shared::model::Mention;

use crate::util::fold;

/// `user_id` đặc biệt của "@Tất cả".
pub const ALL_ID: &str = "-1";
pub const ALL_NAME: &str = "Tất cả";
/// Từ khoá sau `@` dài hơn thế này thì coi như không còn gõ tên nữa.
const MAX_QUERY_CHARS: usize = 32;
/// Tên người Việt thường 2–4 chữ → cho phép tối đa 3 dấu cách trong từ khoá.
const MAX_QUERY_SPACES: usize = 3;

/// Một người có thể được nhắc tên.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub user_id: String,
    pub name: String,
}

impl Candidate {
    /// Chữ chèn vào ô soạn: `@Tên`.
    pub fn label(&self) -> String {
        format!("@{}", self.name)
    }
}

/// Đang gõ `@từ-khoá` tại con trỏ: (vị trí byte của `@`, từ khoá).
#[derive(Debug, Clone, PartialEq)]
pub struct Query {
    pub at: usize,
    pub caret: usize,
    pub text: String,
}

/// Tìm `@từ-khoá` kết thúc ở con trỏ (`caret` là vị trí byte). `@` phải ở đầu hoặc sau khoảng trắng.
pub fn active_query(text: &str, caret: usize) -> Option<Query> {
    let caret = caret.min(text.len());
    if !text.is_char_boundary(caret) {
        return None;
    }
    let before = &text[..caret];
    let at = before.rfind('@')?;
    let ok_start = before[..at]
        .chars()
        .next_back()
        .is_none_or(char::is_whitespace);
    let q = &before[at + 1..];
    if !ok_start
        || q.contains('\n')
        || q.starts_with(' ')
        || q.chars().count() > MAX_QUERY_CHARS
        || q.matches(' ').count() > MAX_QUERY_SPACES
    {
        return None;
    }
    Some(Query {
        at,
        caret,
        text: q.to_string(),
    })
}

/// Lọc người theo từ khoá (không dấu); ai có tên bắt đầu bằng từ khoá / một chữ trong tên
/// bắt đầu bằng từ khoá đứng trước.
pub fn filter(cands: &[Candidate], query: &str) -> Vec<Candidate> {
    let q = fold(query.trim());
    let mut scored: Vec<(u8, &Candidate)> = cands
        .iter()
        .filter_map(|c| {
            let name = fold(&c.name);
            if q.is_empty() || name.starts_with(&q) {
                Some((0, c))
            } else if name.split(' ').any(|w| w.starts_with(&q)) {
                Some((1, c))
            } else if name.contains(&q) {
                Some((2, c))
            } else {
                None
            }
        })
        .collect();
    scored.sort_by_key(|(s, _)| *s);
    scored.into_iter().map(|(_, c)| c.clone()).collect()
}

/// Chèn `label + " "` thay cho `@từ-khoá`; trả (chữ mới, vị trí con trỏ mới tính theo UTF-16).
pub fn insert(text: &str, q: &Query, label: &str) -> (String, u32) {
    let mut out = String::with_capacity(text.len() + label.len() + 1);
    out.push_str(&text[..q.at]);
    out.push_str(label);
    out.push(' ');
    let caret = utf16_len(&out);
    out.push_str(&text[q.caret.min(text.len())..]);
    (out, caret)
}

/// Các mention trên chữ cuối cùng: mọi chỗ xuất hiện của `@Tên` đã chọn (theo thứ tự, không chồng
/// lấn; tên dài được ưu tiên). Tên đã bị người dùng xoá/sửa thì tự rơi ra.
pub fn collect(text: &str, picked: &[Candidate]) -> Vec<Mention> {
    let mut found: Vec<(usize, usize, &str)> = Vec::new(); // (byte pos, byte len, user_id)
    for c in picked {
        let label = c.label();
        for (pos, _) in text.match_indices(&label) {
            let end = pos + label.len();
            // Không khớp nửa chừng một tên dài hơn ("@Minh" trong "@Minhh").
            if text[end..]
                .chars()
                .next()
                .is_some_and(char::is_alphanumeric)
            {
                continue;
            }
            found.push((pos, label.len(), &c.user_id));
        }
    }
    found.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
    let mut out = Vec::new();
    let mut until = 0;
    for (pos, len, uid) in found {
        if pos < until {
            continue;
        }
        until = pos + len;
        out.push(Mention {
            user_id: uid.to_string(),
            pos: utf16_len(&text[..pos]),
            len: utf16_len(&text[pos..pos + len]),
        });
    }
    out
}

pub fn utf16_len(s: &str) -> u32 {
    s.encode_utf16().count() as u32
}

/// Vị trí UTF-16 (vd `selectionStart` của textarea) → vị trí byte.
pub fn utf16_to_byte(s: &str, pos: u32) -> usize {
    let mut n = 0u32;
    for (i, ch) in s.char_indices() {
        if n >= pos {
            return i;
        }
        n += ch.len_utf16() as u32;
    }
    s.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cand(id: &str, name: &str) -> Candidate {
        Candidate {
            user_id: id.into(),
            name: name.into(),
        }
    }

    #[test]
    fn query_at_caret() {
        let q = active_query("Chào @Min", 10).unwrap();
        assert_eq!((q.at, q.text.as_str()), (6, "Min"));
        assert_eq!(active_query("@", 1).unwrap().text, "");
        // email / không sau khoảng trắng
        assert!(active_query("a@b", 3).is_none());
        // xuống dòng sau @
        assert!(active_query("@ab\ncd", 6).is_none());
        // con trỏ ở giữa: chỉ xét phần trước con trỏ
        let s = "@Lê Thu xem";
        let q = active_query(s, "@Lê".len()).unwrap();
        assert_eq!(q.text, "Lê");
    }

    #[test]
    fn filter_without_marks_prefers_prefix() {
        let cs = [
            cand("1", "Phạm Quốc Huy"),
            cand("2", "Hồ Mỹ Linh"),
            cand("3", "Minh Anh"),
        ];
        let r = filter(&cs, "h");
        assert_eq!(r[0].user_id, "2"); // "ho my linh" bắt đầu bằng h
        assert!(r.iter().any(|c| c.user_id == "1")); // chữ "huy"
        assert_eq!(filter(&cs, "linh")[0].user_id, "2");
        assert_eq!(filter(&cs, "").len(), 3);
        assert!(filter(&cs, "xyz").is_empty());
    }

    #[test]
    fn insert_replaces_query_and_reports_utf16_caret() {
        let text = "Ơ @mi nhé";
        let q = active_query(text, "Ơ @mi".len()).unwrap();
        let (out, caret) = insert(text, &q, "@Minh Anh");
        assert_eq!(out, "Ơ @Minh Anh  nhé");
        assert_eq!(caret, utf16_len("Ơ @Minh Anh "));
    }

    #[test]
    fn collect_positions_in_utf16() {
        let picked = [cand("3", "Minh Anh"), cand(ALL_ID, ALL_NAME)];
        let text = "😀 @Minh Anh và @Tất cả ơi, @Minh Anh!";
        let ms = collect(text, &picked);
        assert_eq!(ms.len(), 3);
        // "😀 " = 2 + 1 đơn vị UTF-16
        assert_eq!((ms[0].user_id.as_str(), ms[0].pos, ms[0].len), ("3", 3, 9));
        assert_eq!(ms[1].user_id, ALL_ID);
        assert_eq!(ms[1].len, utf16_len("@Tất cả"));
        let units: Vec<u16> = text.encode_utf16().collect();
        let m = &ms[2];
        assert_eq!(
            String::from_utf16_lossy(&units[m.pos as usize..(m.pos + m.len) as usize]),
            "@Minh Anh"
        );
    }

    #[test]
    fn collect_drops_edited_and_prefers_longer() {
        let picked = [cand("1", "Minh"), cand("2", "Minh Anh")];
        let ms = collect("@Minh Anh @Minhx @Min", &picked);
        assert_eq!(ms.len(), 1);
        assert_eq!(ms[0].user_id, "2");
    }

    #[test]
    fn utf16_byte_roundtrip() {
        let s = "a😀ê";
        assert_eq!(utf16_to_byte(s, 0), 0);
        assert_eq!(utf16_to_byte(s, 1), 1);
        assert_eq!(utf16_to_byte(s, 3), 5);
        assert_eq!(utf16_to_byte(s, 4), s.len());
        assert_eq!(utf16_to_byte(s, 99), s.len());
    }
}
