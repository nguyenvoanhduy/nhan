//! Bộ sticker giả cho MockBackend: mặt cười vẽ bằng SVG (không cần mạng), có từ khoá để tìm.

use shared::model::StickerInfo;

use super::data::svg_url;
use crate::util::fold;

/// Mã bộ sticker giả.
pub(super) const CATEGORY: u64 = 10;

#[derive(Clone, Copy)]
enum Face {
    Smile,
    Laugh,
    Love,
    Sad,
    Angry,
    Wow,
    Sleepy,
    Cool,
    Wink,
}

/// (biểu cảm, bảng màu, từ khoá không dấu)
const CATALOG: [(Face, usize, &str); 16] = [
    (Face::Smile, 0, "cuoi vui hi chao smile"),
    (Face::Laugh, 0, "haha cuoi lol vui"),
    (Face::Love, 1, "yeu thuong tim love"),
    (Face::Wink, 0, "nhay mat ok hihi"),
    (Face::Sad, 2, "buon khoc huhu sad"),
    (Face::Angry, 3, "gian tuc buc angry"),
    (Face::Wow, 0, "wow ngac nhien bat ngo"),
    (Face::Cool, 4, "ngau cool chat"),
    (Face::Sleepy, 2, "ngu met buon ngu zzz"),
    (Face::Laugh, 1, "haha cuoi xiu"),
    (Face::Love, 0, "yeu thuong thich"),
    (Face::Smile, 4, "chao hello cam on"),
    (Face::Sad, 1, "buon tiec sorry xin loi"),
    (Face::Wow, 3, "wow sock oi"),
    (Face::Angry, 1, "gian hon doi"),
    (Face::Cool, 0, "ngau ok tot"),
];

/// Số sticker gợi ý khi chưa gõ từ khoá.
const DEFAULT_COUNT: usize = 12;

const PALETTE: [(&str, &str); 5] = [
    ("#ffd54f", "#f4a300"),
    ("#ffab91", "#e64a19"),
    ("#b3e5fc", "#0288d1"),
    ("#ef9a9a", "#c62828"),
    ("#c5e1a5", "#558b2f"),
];

const INK: &str = "#4e342e";

fn draw(face: Face, palette: usize) -> String {
    let (fill, edge) = PALETTE[palette % PALETTE.len()];
    let eye = |cx: u32| format!("<ellipse cx='{cx}' cy='56' rx='7' ry='10' fill='{INK}'/>");
    let arc = |cx: u32| {
        format!(
            "<path d='M{} 58 Q{cx} 46 {} 58' stroke='{INK}' stroke-width='6' fill='none' stroke-linecap='round'/>",
            cx - 9,
            cx + 9
        )
    };
    let heart = |cx: u32| {
        format!(
            "<path d='M{cx} 66 l-11 -11 a6.5 6.5 0 0 1 11 -7 a6.5 6.5 0 0 1 11 7 z' fill='#e53935'/>"
        )
    };
    let smile = format!(
        "<path d='M38 80 Q65 108 92 80' stroke='{INK}' stroke-width='6' fill='none' stroke-linecap='round'/>"
    );
    let cheeks = "<circle cx='30' cy='80' r='9' fill='#ff5252' opacity='0.3'/>\
                  <circle cx='100' cy='80' r='9' fill='#ff5252' opacity='0.3'/>";
    let inner = match face {
        Face::Smile => format!("{}{}{smile}{cheeks}", eye(45), eye(85)),
        Face::Laugh => format!(
            "{}{}<path d='M36 76 Q65 120 94 76 Z' fill='{INK}'/>\
             <path d='M48 96 Q65 108 82 96 Q65 100 48 96' fill='#ff7043'/>{cheeks}",
            arc(45),
            arc(85)
        ),
        Face::Love => format!("{}{}{smile}", heart(45), heart(85)),
        Face::Wink => format!("{}{}{smile}{cheeks}", arc(45), eye(85)),
        Face::Sad => format!(
            "{}{}<path d='M42 94 Q65 74 88 94' stroke='{INK}' stroke-width='6' fill='none' stroke-linecap='round'/>\
             <path d='M38 68 q-6 12 0 16 q6 -4 0 -16' fill='#29b6f6'/>",
            eye(45),
            eye(85)
        ),
        Face::Angry => format!(
            "<path d='M32 40 L56 50' stroke='{INK}' stroke-width='6' stroke-linecap='round'/>\
             <path d='M98 40 L74 50' stroke='{INK}' stroke-width='6' stroke-linecap='round'/>{}{}\
             <path d='M44 92 Q65 80 86 92' stroke='{INK}' stroke-width='6' fill='none' stroke-linecap='round'/>",
            eye(45),
            eye(85)
        ),
        Face::Wow => format!(
            "{}{}<ellipse cx='65' cy='88' rx='11' ry='14' fill='{INK}'/>",
            eye(45),
            eye(85)
        ),
        Face::Sleepy => format!(
            "<path d='M36 58 Q45 64 54 58' stroke='{INK}' stroke-width='5' fill='none' stroke-linecap='round'/>\
             <path d='M76 58 Q85 64 94 58' stroke='{INK}' stroke-width='5' fill='none' stroke-linecap='round'/>\
             <ellipse cx='65' cy='88' rx='8' ry='6' fill='{INK}'/>\
             <text x='92' y='30' font-family='Arial' font-weight='700' font-size='22' fill='{edge}'>z</text>\
             <text x='106' y='18' font-family='Arial' font-weight='700' font-size='16' fill='{edge}'>z</text>"
        ),
        Face::Cool => format!(
            "<path d='M26 48 H104 V56 Q100 72 84 72 Q70 72 68 58 H62 Q60 72 46 72 Q30 72 26 56 Z' fill='#263238'/>{smile}"
        ),
    };
    let svg = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='130' height='130' viewBox='0 0 130 130'>\
         <circle cx='65' cy='66' r='54' fill='{fill}' stroke='{edge}' stroke-width='4'/>{inner}</svg>"
    );
    svg_url(&svg)
}

fn info(i: usize) -> StickerInfo {
    let (face, palette, _) = CATALOG[i];
    StickerInfo {
        id: 100 + i as u64,
        category_id: CATEGORY,
        kind: 7,
        url: Some(draw(face, palette)),
    }
}

/// Tìm sticker theo từ khoá (không dấu); rỗng → bộ gợi ý mặc định.
pub(super) fn search(keyword: &str) -> Vec<StickerInfo> {
    let q = fold(keyword.trim());
    if q.is_empty() {
        return (0..DEFAULT_COUNT).map(info).collect();
    }
    CATALOG
        .iter()
        .enumerate()
        .filter(|(_, (_, _, tags))| {
            tags.contains(q.as_str()) || tags.split(' ').any(|t| q.contains(t) && t.len() >= 3)
        })
        .map(|(i, _)| info(i))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_by_keyword() {
        assert_eq!(search("").len(), DEFAULT_COUNT);
        let haha = search("haha");
        assert!(haha.len() >= 2);
        assert!(haha.iter().all(|s| s.category_id == CATEGORY));
        assert!(!search("Yêu").is_empty());
        assert!(search("xyzxyz").is_empty());
    }
}
