//! Kiểu chữ Zalo (`styles`) theo vị trí UTF-16:
//!
//! - **Mô hình soạn tin**: các đoạn kiểu chữ trên chữ thô của ô soạn tin, tự dời khi sửa chữ
//!   (`edit` / `apply_input`), bật/tắt trên một vùng (`toggle`), danh sách là tiền tố dòng
//!   ("• " / "1. ") trong chữ — khi gửi (`finalize`) tiền tố được bỏ và thành kiểu `lst_1`/`lst_2`.
//! - **Hiển thị**: chia chữ + kiểu + @nhắc tên + link thành các dòng / đoạn (`layout`).

use shared::model::{Mention, StyleKind, TextStyle};

/// Tiền tố dòng của danh sách gạch đầu dòng trong ô soạn tin.
pub const BULLET: &str = "• ";

/// Các kiểu chữ (không gồm danh sách / thụt lề) mà ô soạn tin bật/tắt được.
pub const CHAR_KINDS: [StyleKind; 10] = [
    StyleKind::Bold,
    StyleKind::Italic,
    StyleKind::Underline,
    StyleKind::Strike,
    StyleKind::Red,
    StyleKind::Orange,
    StyleKind::Yellow,
    StyleKind::Green,
    StyleKind::Small,
    StyleKind::Big,
];

pub fn u16len(s: &str) -> u32 {
    s.encode_utf16().count() as u32
}

/// Vị trí UTF-16 → vị trí byte (cắt ở biên ký tự gần nhất phía trước).
pub fn byte_at(s: &str, pos: u32) -> usize {
    let mut n = 0u32;
    for (i, ch) in s.char_indices() {
        if n >= pos {
            return i;
        }
        n += ch.len_utf16() as u32;
    }
    s.len()
}

/// Nhóm loại trừ nhau: một vùng chỉ có một màu, một cỡ, một kiểu danh sách, một mức thụt lề.
fn family(k: StyleKind) -> u8 {
    match k {
        StyleKind::Red | StyleKind::Orange | StyleKind::Yellow | StyleKind::Green => 1,
        StyleKind::Small | StyleKind::Big => 2,
        StyleKind::UnorderedList | StyleKind::OrderedList => 3,
        StyleKind::Indent(_) => 4,
        _ => 0,
    }
}

fn same_family(a: StyleKind, b: StyleKind) -> bool {
    let f = family(a);
    if f == 0 { a == b } else { f == family(b) }
}

/// Mã màu của kiểu màu Zalo.
pub fn color_hex(k: StyleKind) -> Option<&'static str> {
    match k {
        StyleKind::Red => Some("#db342e"),
        StyleKind::Orange => Some("#f27806"),
        StyleKind::Yellow => Some("#f7b503"),
        StyleKind::Green => Some("#15a85f"),
        _ => None,
    }
}

/// Gộp đoạn cùng kiểu chồng / liền nhau, bỏ đoạn rỗng, sắp theo vị trí.
pub fn normalize(spans: &mut Vec<TextStyle>) {
    spans.retain(|s| s.len > 0);
    spans.sort_by_key(|s| (format!("{:?}", s.kind), s.start));
    let mut out: Vec<TextStyle> = Vec::with_capacity(spans.len());
    for s in spans.drain(..) {
        if let Some(last) = out.last_mut()
            && last.kind == s.kind
            && s.start <= last.start + last.len
        {
            let end = (last.start + last.len).max(s.start + s.len);
            last.len = end - last.start;
            continue;
        }
        out.push(s);
    }
    out.sort_by_key(|s| (s.start, s.len));
    *spans = out;
}

/// Các kiểu phủ ký tự ở vị trí `pos`.
pub fn kinds_at(spans: &[TextStyle], pos: u32) -> Vec<StyleKind> {
    let mut v: Vec<StyleKind> = spans
        .iter()
        .filter(|s| s.start <= pos && pos < s.start + s.len)
        .map(|s| s.kind)
        .collect();
    v.dedup();
    v
}

/// `kind` phủ kín `[start, end)`?
pub fn covers(spans: &[TextStyle], kind: StyleKind, start: u32, end: u32) -> bool {
    if start >= end {
        return false;
    }
    let mut ranges: Vec<(u32, u32)> = spans
        .iter()
        .filter(|s| s.kind == kind)
        .map(|s| (s.start, s.start + s.len))
        .collect();
    ranges.sort();
    let mut at = start;
    for (s, e) in ranges {
        if s > at {
            break;
        }
        at = at.max(e);
        if at >= end {
            return true;
        }
    }
    false
}

/// Bỏ `kind` (hoặc cả họ của nó nếu `family_wide`) khỏi `[start, end)`.
fn cut(spans: &mut Vec<TextStyle>, pred: impl Fn(StyleKind) -> bool, start: u32, end: u32) {
    let mut out = Vec::with_capacity(spans.len() + 2);
    for s in spans.drain(..) {
        let (ss, se) = (s.start, s.start + s.len);
        if !pred(s.kind) || se <= start || ss >= end {
            out.push(s);
            continue;
        }
        if ss < start {
            out.push(TextStyle {
                start: ss,
                len: start - ss,
                kind: s.kind,
            });
        }
        if se > end {
            out.push(TextStyle {
                start: end,
                len: se - end,
                kind: s.kind,
            });
        }
    }
    *spans = out;
}

pub fn remove(spans: &mut Vec<TextStyle>, kind: StyleKind, start: u32, end: u32) {
    cut(spans, |k| k == kind, start, end);
    normalize(spans);
}

/// Thêm `kind` cho `[start, end)` (bỏ kiểu cùng họ — vd màu khác — ở vùng đó trước).
pub fn add(spans: &mut Vec<TextStyle>, kind: StyleKind, start: u32, end: u32) {
    if start >= end {
        return;
    }
    cut(spans, |k| same_family(k, kind), start, end);
    spans.push(TextStyle {
        start,
        len: end - start,
        kind,
    });
    normalize(spans);
}

/// Bật/tắt `kind` trên `[start, end)`: đã phủ kín → bỏ, chưa → thêm. Trả trạng thái mới.
pub fn toggle(spans: &mut Vec<TextStyle>, kind: StyleKind, start: u32, end: u32) -> bool {
    if covers(spans, kind, start, end) {
        remove(spans, kind, start, end);
        false
    } else {
        add(spans, kind, start, end);
        true
    }
}

/// Dời các đoạn khi chữ đổi: xoá `removed` đơn vị tại `at` rồi chèn `inserted` đơn vị. Chèn
/// hẳn bên trong một đoạn thì đoạn giãn ra; chèn ở mép thì không.
pub fn edit(spans: &mut Vec<TextStyle>, at: u32, removed: u32, inserted: u32) {
    let map_del = |p: u32| {
        if p <= at {
            p
        } else if p >= at + removed {
            p - removed
        } else {
            at
        }
    };
    for s in spans.iter_mut() {
        let (mut ss, mut se) = (map_del(s.start), map_del(s.start + s.len));
        if ss >= at {
            ss += inserted;
            se += inserted;
        } else if se > at {
            se += inserted;
        }
        s.start = ss;
        s.len = se - ss;
    }
    normalize(spans);
}

/// Chỗ khác nhau giữa hai chuỗi (UTF-16): (vị trí, số đơn vị bị xoá, số đơn vị chèn).
pub fn diff(old: &str, new: &str) -> (u32, u32, u32) {
    let a: Vec<u16> = old.encode_utf16().collect();
    let b: Vec<u16> = new.encode_utf16().collect();
    let mut p = 0;
    while p < a.len() && p < b.len() && a[p] == b[p] {
        p += 1;
    }
    let mut s = 0;
    while s < a.len() - p && s < b.len() - p && a[a.len() - 1 - s] == b[b.len() - 1 - s] {
        s += 1;
    }
    (p as u32, (a.len() - p - s) as u32, (b.len() - p - s) as u32)
}

/// Kiểu tạm chờ áp cho chữ gõ tiếp (bấm B/I/U... khi không bôi đen): (kiểu, bật?).
pub type Pending = Vec<(StyleKind, bool)>;

/// Kiểu chữ áp cho chữ gõ tại `at`: theo ký tự ngay trước (`spans` trước khi sửa), đè bằng `pending`.
pub fn typing_kinds(spans: &[TextStyle], at: u32, pending: &[(StyleKind, bool)]) -> Vec<StyleKind> {
    let mut kinds: Vec<StyleKind> = if at > 0 {
        kinds_at(spans, at - 1)
            .into_iter()
            .filter(|k| CHAR_KINDS.contains(k))
            .collect()
    } else {
        Vec::new()
    };
    for &(k, on) in pending {
        kinds.retain(|x| !same_family(*x, k));
        if on {
            kinds.push(k);
        }
    }
    kinds
}

/// Ô soạn tin đổi từ `old` thành `new`: dời đoạn kiểu chữ, chữ mới gõ mang kiểu của ký tự trước
/// (hoặc `pending`). Trả về vị trí + độ dài chữ vừa chèn (UTF-16).
pub fn apply_input(
    spans: &mut Vec<TextStyle>,
    old: &str,
    new: &str,
    pending: &[(StyleKind, bool)],
) -> (u32, u32) {
    let (at, removed, inserted) = diff(old, new);
    let kinds = typing_kinds(spans, at, pending);
    edit(spans, at, removed, inserted);
    if inserted > 0 {
        cut(spans, |_| true, at, at + inserted);
        for k in kinds {
            spans.push(TextStyle {
                start: at,
                len: inserted,
                kind: k,
            });
        }
        normalize(spans);
    }
    (at, inserted)
}

/// Thay `[at, at + removed)` (UTF-16) của `text` bằng `insert` (không mang kiểu), dời các đoạn.
pub fn splice(text: &mut String, spans: &mut Vec<TextStyle>, at: u32, removed: u32, insert: &str) {
    let (b0, b1) = (byte_at(text, at), byte_at(text, at + removed));
    text.replace_range(b0..b1, insert);
    let ins = u16len(insert);
    edit(spans, at, removed, ins);
    if ins > 0 {
        cut(spans, |_| true, at, at + ins);
        normalize(spans);
    }
}

/// Dời một vị trí (con trỏ) qua một lần `splice`.
pub fn map_pos(pos: u32, at: u32, removed: u32, inserted: u32) -> u32 {
    if pos <= at {
        pos
    } else if pos >= at + removed {
        pos - removed + inserted
    } else {
        at + inserted
    }
}

// ------------------------------------------------------------------ danh sách trong ô soạn tin

/// Loại tiền tố danh sách ở đầu một dòng: gạch đầu dòng / số thứ tự (độ dài tiền tố, UTF-16).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Prefix {
    Bullet,
    Number(u32),
}

/// Đọc tiền tố danh sách ở đầu dòng: (loại, độ dài UTF-16).
pub fn line_prefix(line: &str) -> Option<(Prefix, u32)> {
    if line.starts_with(BULLET) {
        return Some((Prefix::Bullet, u16len(BULLET)));
    }
    let digits: String = line.chars().take_while(char::is_ascii_digit).collect();
    if (1..=3).contains(&digits.len()) && line[digits.len()..].starts_with(". ") {
        let n = digits.parse().ok()?;
        return Some((Prefix::Number(n), digits.len() as u32 + 2));
    }
    None
}

/// Các dòng: (vị trí bắt đầu UTF-16, chữ của dòng không gồm `\n`).
pub fn lines_of(text: &str) -> Vec<(u32, &str)> {
    let mut out = Vec::new();
    let mut at = 0u32;
    for line in text.split('\n') {
        out.push((at, line));
        at += u16len(line) + 1;
    }
    out
}

/// Đánh lại số thứ tự 1, 2, 3... cho từng cụm dòng đánh số liền nhau. Trả `sel` đã dời.
pub fn renumber(text: &mut String, spans: &mut Vec<TextStyle>, sel: (u32, u32)) -> (u32, u32) {
    let mut sel = sel;
    loop {
        let mut changed = false;
        let mut n = 0u32;
        let lines: Vec<(u32, String)> = lines_of(text)
            .into_iter()
            .map(|(a, l)| (a, l.to_string()))
            .collect();
        for (start, line) in lines {
            match line_prefix(&line) {
                Some((Prefix::Number(cur), len)) => {
                    n += 1;
                    if cur != n {
                        let next = format!("{n}. ");
                        splice(text, spans, start, len, &next);
                        let ins = u16len(&next);
                        sel = (
                            map_pos(sel.0, start, len, ins),
                            map_pos(sel.1, start, len, ins),
                        );
                        changed = true;
                        break;
                    }
                }
                _ => n = 0,
            }
        }
        if !changed {
            return sel;
        }
    }
}

/// Bật/tắt danh sách (`ordered` = đánh số) cho các dòng chạm vùng chọn `[sel.0, sel.1]`.
/// Trả vùng chọn mới.
pub fn toggle_list(
    text: &mut String,
    spans: &mut Vec<TextStyle>,
    sel: (u32, u32),
    ordered: bool,
) -> (u32, u32) {
    let (a, b) = (sel.0.min(sel.1), sel.0.max(sel.1));
    let touched: Vec<(u32, String)> = lines_of(text)
        .into_iter()
        .filter(|(start, line)| {
            let end = start + u16len(line);
            *start <= b && end >= a
        })
        .map(|(s, l)| (s, l.to_string()))
        .collect();
    let is_target = |line: &str| match line_prefix(line) {
        Some((Prefix::Bullet, _)) => !ordered,
        Some((Prefix::Number(_), _)) => ordered,
        None => false,
    };
    let all_on = !touched.is_empty() && touched.iter().all(|(_, l)| is_target(l));
    let mut sel = (sel.0, sel.1);
    // Sửa từ dòng cuối lên để vị trí các dòng trên không đổi.
    for (start, line) in touched.iter().rev() {
        let old = line_prefix(line).map_or(0, |(_, len)| len);
        let new = if all_on {
            ""
        } else if ordered {
            "1. "
        } else {
            BULLET
        };
        splice(text, spans, *start, old, new);
        let ins = u16len(new);
        sel = (
            map_pos(sel.0, *start, old, ins),
            map_pos(sel.1, *start, old, ins),
        );
        // Con trỏ ở đầu dòng → đưa ra sau tiền tố mới.
        if sel.0 == *start && ins > 0 && sel.0 == sel.1 {
            sel = (start + ins, start + ins);
        }
    }
    renumber(text, spans, sel)
}

/// Vừa xuống dòng (chèn đúng một `\n` tại `at`) ngay sau một dòng danh sách: thêm tiền tố cho
/// dòng mới, hoặc — nếu dòng danh sách đó trống — bỏ tiền tố (thoát danh sách). Trả vị trí con
/// trỏ mới nếu có sửa.
pub fn continue_list(text: &mut String, spans: &mut Vec<TextStyle>, at: u32) -> Option<u32> {
    let lines = lines_of(text);
    // Dòng chứa `\n` vừa chèn (kết thúc tại `at`).
    let (start, line) = lines
        .iter()
        .find(|(s, l)| s + u16len(l) == at)
        .map(|(s, l)| (*s, l.to_string()))?;
    let (kind, len) = line_prefix(&line)?;
    if u16len(&line) == len {
        // Mục trống: bỏ tiền tố và dòng trống vừa tạo.
        splice(text, spans, start, len + 1, "");
        let caret = renumber(text, spans, (start, start)).0;
        return Some(caret);
    }
    let next = match kind {
        Prefix::Bullet => BULLET.to_string(),
        Prefix::Number(n) => format!("{}. ", n + 1),
    };
    splice(text, spans, at + 1, 0, &next);
    let caret = at + 1 + u16len(&next);
    Some(renumber(text, spans, (caret, caret)).0)
}

/// Chuẩn bị gửi: bỏ tiền tố danh sách (thành kiểu `lst_1`/`lst_2` phủ các dòng đó), cắt khoảng
/// trắng đầu/cuối. Trả (chữ, kiểu chữ).
pub fn finalize(text: &str, spans: &[TextStyle]) -> (String, Vec<TextStyle>) {
    let mut text = text.to_string();
    let mut spans = spans.to_vec();
    // Bỏ tiền tố từ dưới lên, nhớ các dòng danh sách (vị trí đầu dòng sau khi bỏ).
    let lines: Vec<(u32, String)> = lines_of(&text)
        .into_iter()
        .map(|(a, l)| (a, l.to_string()))
        .collect();
    let mut items: Vec<(u32, bool)> = Vec::new(); // (đầu dòng, đánh số)
    for (start, line) in lines.iter().rev() {
        if let Some((kind, len)) = line_prefix(line) {
            splice(&mut text, &mut spans, *start, len, "");
            for it in items.iter_mut() {
                it.0 -= len;
            }
            items.push((*start, matches!(kind, Prefix::Number(_))));
        }
    }
    items.reverse();
    // Mỗi dòng danh sách: đoạn phủ cả dòng (gồm `\n` cuối nếu dòng sau cùng loại).
    let line_ranges: Vec<(u32, u32)> = lines_of(&text)
        .into_iter()
        .map(|(a, l)| (a, a + u16len(l)))
        .collect();
    for (i, (start, ordered)) in items.iter().enumerate() {
        let Some(&(ls, le)) = line_ranges.iter().find(|(s, _)| s == start) else {
            continue;
        };
        let next_same = items
            .get(i + 1)
            .is_some_and(|(s, o)| *o == *ordered && *s == le + 1);
        let end = if next_same { le + 1 } else { le };
        let kind = if *ordered {
            StyleKind::OrderedList
        } else {
            StyleKind::UnorderedList
        };
        if end > ls {
            spans.push(TextStyle {
                start: ls,
                len: end - ls,
                kind,
            });
        }
    }
    normalize(&mut spans);
    // Cắt khoảng trắng đầu / cuối.
    let lead = u16len(&text[..text.len() - text.trim_start().len()]);
    if lead > 0 {
        splice(&mut text, &mut spans, 0, lead, "");
    }
    let total = u16len(&text);
    let keep = u16len(text.trim_end());
    if keep < total {
        splice(&mut text, &mut spans, keep, total - keep, "");
    }
    normalize(&mut spans);
    (text, spans)
}

// ------------------------------------------------------------------ hiển thị

/// Một đoạn chữ cùng kiểu.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Seg {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub color: Option<&'static str>,
    /// Cỡ chữ px (13 / 18), `None` = mặc định.
    pub size: Option<u32>,
    pub mention: bool,
    pub link: Option<String>,
}

impl Seg {
    /// `style` CSS cho đoạn (màu, gạch, cỡ).
    pub fn css(&self) -> String {
        let mut css = String::new();
        if let Some(c) = self.color {
            css.push_str(&format!("color:{c};"));
        }
        match (self.underline || self.link.is_some(), self.strike) {
            (true, true) => css.push_str("text-decoration-line:underline line-through;"),
            (true, false) => css.push_str("text-decoration-line:underline;"),
            (false, true) => css.push_str("text-decoration-line:line-through;"),
            _ => {}
        }
        if let Some(px) = self.size {
            css.push_str(&format!("font-size:{px}px;line-height:1.35;"));
        }
        css
    }
}

/// Dấu đầu dòng danh sách.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mark {
    Bullet,
    Number(u32),
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Line {
    pub segs: Vec<Seg>,
    pub mark: Option<Mark>,
    pub indent: u8,
}

/// Các URL `http(s)://` trong chữ: (byte đầu, byte cuối), bỏ dấu câu dính ở cuối.
pub fn find_links(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut from = 0;
    while from < text.len() {
        let rest = &text[from..];
        let Some(rel) = [rest.find("https://"), rest.find("http://")]
            .into_iter()
            .flatten()
            .min()
        else {
            break;
        };
        let start = from + rel;
        // URL phải đứng đầu hoặc sau khoảng trắng / dấu mở ngoặc.
        let ok_start = text[..start]
            .chars()
            .next_back()
            .is_none_or(|c| c.is_whitespace() || "([{\"'“".contains(c));
        let len = text[start..]
            .find(|c: char| c.is_whitespace())
            .unwrap_or(text.len() - start);
        let raw = &text[start..start + len];
        let url =
            raw.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '}', '"', '\'', '”']);
        if ok_start && url.len() > "https://".len() && !url.ends_with("://") {
            out.push((start, start + url.len()));
        }
        from = start + len.max(1);
    }
    out
}

/// URL đầu tiên trong chữ.
pub fn first_link(text: &str) -> Option<String> {
    find_links(text)
        .first()
        .map(|&(a, b)| text[a..b].to_string())
}

/// Link mời vào nhóm Zalo (`zalo.me/g/...`).
pub fn is_group_link(url: &str) -> bool {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let rest = rest.strip_prefix("www.").unwrap_or(rest);
    rest.starts_with("zalo.me/g/") && rest.len() > "zalo.me/g/".len()
}

/// Chia chữ thành dòng / đoạn theo kiểu chữ, @nhắc tên (đè lên link) và link. Vị trí sai (vượt
/// độ dài, chồng lấn) bị bỏ qua.
pub fn layout(text: &str, styles: &[TextStyle], mentions: &[Mention]) -> Vec<Line> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let n = units.len() as u32;
    let to_u16 = |byte: usize| u16len(&text[..byte]);
    // @nhắc tên hợp lệ, không chồng nhau.
    let mut ms: Vec<(u32, u32)> = mentions
        .iter()
        .map(|m| (m.pos, m.pos + m.len))
        .filter(|(s, e)| s < e && *e <= n)
        .collect();
    ms.sort();
    let mut mention_ranges: Vec<(u32, u32)> = Vec::new();
    for (s, e) in ms {
        if mention_ranges.last().is_none_or(|&(_, pe)| s >= pe) {
            mention_ranges.push((s, e));
        }
    }
    let links: Vec<(u32, u32, String)> = find_links(text)
        .into_iter()
        .map(|(a, b)| (to_u16(a), to_u16(b), text[a..b].to_string()))
        .filter(|(s, e, _)| !mention_ranges.iter().any(|&(ms, me)| ms < *e && *s < me))
        .collect();
    let styles: Vec<TextStyle> = styles
        .iter()
        .filter(|s| s.len > 0 && s.start < n)
        .map(|s| TextStyle {
            start: s.start,
            len: s.len.min(n - s.start),
            kind: s.kind,
        })
        .collect();

    let mut cuts: Vec<u32> = vec![0, n];
    for s in &styles {
        cuts.push(s.start);
        cuts.push(s.start + s.len);
    }
    for &(s, e) in &mention_ranges {
        cuts.push(s);
        cuts.push(e);
    }
    for (s, e, _) in &links {
        cuts.push(*s);
        cuts.push(*e);
    }
    for (i, u) in units.iter().enumerate() {
        if *u == u16::from(b'\n') {
            cuts.push(i as u32);
            cuts.push(i as u32 + 1);
        }
    }
    cuts.sort();
    cuts.dedup();

    let mut lines = vec![Line::default()];
    let mut line_starts = vec![0u32];
    for w in cuts.windows(2) {
        let (a, b) = (w[0], w[1]);
        if a >= b {
            continue;
        }
        if b - a == 1 && units[a as usize] == u16::from(b'\n') {
            lines.push(Line::default());
            line_starts.push(b);
            continue;
        }
        let kinds = kinds_at(&styles, a);
        let has = |k: StyleKind| kinds.contains(&k);
        let seg = Seg {
            text: String::from_utf16_lossy(&units[a as usize..b as usize]),
            bold: has(StyleKind::Bold),
            italic: has(StyleKind::Italic),
            underline: has(StyleKind::Underline),
            strike: has(StyleKind::Strike),
            color: kinds.iter().find_map(|k| color_hex(*k)),
            size: if has(StyleKind::Small) {
                Some(13)
            } else if has(StyleKind::Big) {
                Some(18)
            } else {
                None
            },
            mention: mention_ranges.iter().any(|&(s, e)| s <= a && b <= e),
            link: links
                .iter()
                .find(|(s, e, _)| *s <= a && b <= *e)
                .map(|(_, _, u)| u.clone()),
        };
        lines.last_mut().expect("có dòng").segs.push(seg);
    }

    // Danh sách / thụt lề theo dòng.
    let mut number = 0u32;
    for (i, line) in lines.iter_mut().enumerate() {
        let ls = line_starts[i];
        let le = ls + line.segs.iter().map(|s| u16len(&s.text)).sum::<u32>();
        let touches = |k: &TextStyle| k.start <= le && k.start + k.len > ls;
        let list = styles
            .iter()
            .filter(|s| touches(s))
            .find_map(|s| match s.kind {
                StyleKind::UnorderedList => Some(false),
                StyleKind::OrderedList => Some(true),
                _ => None,
            });
        line.mark = match list {
            Some(true) => {
                number += 1;
                Some(Mark::Number(number))
            }
            Some(false) => {
                number = 0;
                Some(Mark::Bullet)
            }
            None => {
                number = 0;
                None
            }
        };
        line.indent = styles
            .iter()
            .filter(|s| touches(s))
            .filter_map(|s| match s.kind {
                StyleKind::Indent(n) => Some(n),
                _ => None,
            })
            .max()
            .unwrap_or(0);
    }
    lines
}

/// Đoạn kiểu chữ cho lớp phủ của ô soạn tin: chữ giữ nguyên (`\n` nằm trong đoạn).
pub fn overlay_segments(text: &str, spans: &[TextStyle]) -> Vec<(String, Vec<StyleKind>)> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let n = units.len() as u32;
    let mut cuts = vec![0, n];
    for s in spans {
        cuts.push(s.start.min(n));
        cuts.push((s.start + s.len).min(n));
    }
    cuts.sort();
    cuts.dedup();
    cuts.windows(2)
        .filter(|w| w[0] < w[1])
        .map(|w| {
            (
                String::from_utf16_lossy(&units[w[0] as usize..w[1] as usize]),
                kinds_at(spans, w[0]),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use StyleKind::*;

    fn st(start: u32, len: u32, kind: StyleKind) -> TextStyle {
        TextStyle { start, len, kind }
    }

    #[test]
    fn diff_finds_edit() {
        assert_eq!(diff("abc", "abXc"), (2, 0, 1));
        assert_eq!(diff("abcd", "ad"), (1, 2, 0));
        assert_eq!(diff("😀a", "😀ba"), (2, 0, 1));
        assert_eq!(diff("", "x"), (0, 0, 1));
    }

    #[test]
    fn typing_inherits_and_pending_overrides() {
        let mut spans = vec![st(0, 3, Bold)];
        // gõ ở cuối đoạn đậm → đậm tiếp
        apply_input(&mut spans, "abc", "abcd", &[]);
        assert_eq!(spans, vec![st(0, 4, Bold)]);
        // tắt đậm rồi gõ → không đậm
        apply_input(&mut spans, "abcd", "abcde", &[(Bold, false)]);
        assert_eq!(spans, vec![st(0, 4, Bold)]);
        // gõ ở đầu (không có ký tự trước) → không kế thừa
        apply_input(&mut spans, "abcde", "Xabcde", &[]);
        assert_eq!(spans, vec![st(1, 4, Bold)]);
        // xoá giữa đoạn
        apply_input(&mut spans, "Xabcde", "Xade", &[]);
        assert_eq!(spans, vec![st(1, 2, Bold)]);
        // màu đỏ chờ sẵn đè màu cũ
        let mut s2 = vec![st(0, 2, Green)];
        apply_input(&mut s2, "ab", "abc", &[(Red, true)]);
        assert_eq!(s2, vec![st(0, 2, Green), st(2, 1, Red)]);
    }

    #[test]
    fn toggle_and_family() {
        let mut spans = Vec::new();
        assert!(toggle(&mut spans, Bold, 0, 5));
        assert!(!toggle(&mut spans, Bold, 1, 3));
        assert_eq!(spans, vec![st(0, 1, Bold), st(3, 2, Bold)]);
        add(&mut spans, Red, 0, 5);
        add(&mut spans, Green, 2, 4);
        let reds: Vec<_> = spans.iter().filter(|s| s.kind == Red).collect();
        assert_eq!(reds.len(), 2);
        assert!(covers(&spans, Green, 2, 4));
        assert!(!covers(&spans, Red, 2, 3));
    }

    #[test]
    fn lists_in_composer() {
        let mut text = "Mua sữa\nMua bánh".to_string();
        let mut spans = vec![st(4, 3, Bold)];
        let sel = toggle_list(&mut text, &mut spans, (0, 10), true);
        assert_eq!(text, "1. Mua sữa\n2. Mua bánh");
        assert_eq!(spans, vec![st(7, 3, Bold)]);
        assert_eq!(sel.1, 16);
        // xuống dòng sau mục 2 → "3. "
        text.push('\n');
        let at = u16len("1. Mua sữa\n2. Mua bánh");
        let caret = continue_list(&mut text, &mut spans, at).unwrap();
        assert_eq!(text, "1. Mua sữa\n2. Mua bánh\n3. ");
        assert_eq!(caret, u16len(&text));
        // xuống dòng ở mục trống → thoát danh sách
        text.push('\n');
        let at = u16len(&text) - 1;
        let caret = continue_list(&mut text, &mut spans, at).unwrap();
        assert_eq!(text, "1. Mua sữa\n2. Mua bánh\n");
        assert_eq!(caret, u16len(&text));
        // gửi: bỏ tiền tố → kiểu danh sách phủ hai dòng
        let (out, styles) = finalize(&text, &spans);
        assert_eq!(out, "Mua sữa\nMua bánh");
        assert!(styles.contains(&st(0, 16, OrderedList)));
        assert!(styles.contains(&st(4, 3, Bold)));
        // tắt danh sách
        let mut t2 = "• a\n• b".to_string();
        let mut s2 = Vec::new();
        toggle_list(&mut t2, &mut s2, (0, 5), false);
        assert_eq!(t2, "a\nb");
    }

    #[test]
    fn finalize_trims_and_keeps_offsets() {
        let (t, s) = finalize("  xin chào  ", &[st(2, 3, Italic)]);
        assert_eq!(t, "xin chào");
        assert_eq!(s, vec![st(0, 3, Italic)]);
    }

    #[test]
    fn layout_mixes_styles_mentions_links() {
        let text = "@Minh xem https://a.vn/x nhé\nhai";
        let styles = [st(0, 5, Bold), st(6, 3, Red), st(29, 3, UnorderedList)];
        let ms = [Mention {
            user_id: "1".into(),
            pos: 0,
            len: 5,
        }];
        let lines = layout(text, &styles, &ms);
        assert_eq!(lines.len(), 2);
        let l0 = &lines[0];
        assert_eq!(l0.segs[0].text, "@Minh");
        assert!(l0.segs[0].bold && l0.segs[0].mention);
        let xem = l0.segs.iter().find(|s| s.text == "xem").unwrap();
        assert_eq!(xem.color, Some("#db342e"));
        let link = l0.segs.iter().find(|s| s.link.is_some()).unwrap();
        assert_eq!(link.text, "https://a.vn/x");
        assert_eq!(l0.mark, None);
        assert_eq!(lines[1].mark, Some(Mark::Bullet));
    }

    #[test]
    fn layout_numbers_ordered_items() {
        let text = "a\nb\nc";
        let lines = layout(text, &[st(0, 5, OrderedList), st(4, 1, Indent(2))], &[]);
        let marks: Vec<_> = lines.iter().map(|l| l.mark).collect();
        assert_eq!(
            marks,
            [
                Some(Mark::Number(1)),
                Some(Mark::Number(2)),
                Some(Mark::Number(3))
            ]
        );
        assert_eq!(lines[2].indent, 2);
        // vị trí vượt độ dài bị cắt, không panic
        let l = layout("ab", &[st(1, 99, Bold), st(50, 2, Italic)], &[]);
        assert!(l[0].segs[1].bold);
    }

    #[test]
    fn links_and_group_links() {
        assert_eq!(
            find_links("xem https://zalo.me/g/abc, nhé (http://a.vn)."),
            vec![(4, 25), (33, 44)]
        );
        assert!(find_links("email a@https://x").is_empty());
        assert!(is_group_link("https://zalo.me/g/mockdocsach"));
        assert!(!is_group_link("https://zalo.me/0900"));
        assert_eq!(
            first_link("a http://x.vn b").as_deref(),
            Some("http://x.vn")
        );
    }
}
