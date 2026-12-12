//! Ảnh đại diện (ảnh thật hoặc chữ cái đầu) và logo Nhắn.

use dioxus::prelude::*;

use crate::ICON;
use crate::icons::{I, Icon};

const AVATAR_COLORS: [&str; 8] = [
    "#0068ff", "#12b76a", "#f79009", "#7a5af8", "#ee46bc", "#06aed4", "#ef6820", "#2e90fa",
];

pub fn initials(name: &str) -> String {
    let words: Vec<&str> = name
        .split_whitespace()
        .filter(|w| w.chars().next().is_some_and(char::is_alphanumeric))
        .collect();
    match words.as_slice() {
        [] => name.chars().take(1).collect::<String>(),
        [one] => one.chars().take(1).collect(),
        [first, .., last] => first.chars().take(1).chain(last.chars().take(1)).collect(),
    }
    .to_uppercase()
}

fn color_of(key: &str) -> &'static str {
    // u32 cố định để màu giống nhau trên wasm32 và native.
    let hash = key
        .bytes()
        .fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b)));
    AVATAR_COLORS[hash as usize % AVATAR_COLORS.len()]
}

#[component]
pub fn Avatar(
    name: String,
    #[props(default)] url: Option<String>,
    #[props(default = 48)] size: u32,
    /// Nhóm: hiện biểu tượng nhóm nhỏ ở góc.
    #[props(default = false)]
    group: bool,
) -> Element {
    let font = size * 2 / 5;
    let color = color_of(&name);
    let badge = (size / 4).max(12);
    rsx! {
        div { class: "relative shrink-0", style: "width:{size}px;height:{size}px",
            match url {
                Some(u) => rsx! {
                    img { class: "h-full w-full rounded-full object-cover", src: "{u}", alt: "{name}" }
                },
                None => rsx! {
                    div {
                        class: "flex h-full w-full select-none items-center justify-center rounded-full font-semibold text-white",
                        style: "background:linear-gradient(135deg, {color}cc, {color});font-size:{font}px",
                        "{initials(&name)}"
                    }
                },
            }
            if group && size >= 40 {
                span {
                    class: "absolute -right-0.5 -bottom-0.5 flex items-center justify-center rounded-full border-2 border-white bg-gray-100 text-gray-600",
                    style: "width:{badge + 4}px;height:{badge + 4}px",
                    Icon { name: I::Users, size: badge - 4, stroke: 2.5 }
                }
            }
        }
    }
}

/// Logo Nhắn (ảnh `assets/icon.png`).
#[component]
pub fn Logo(#[props(default = 64)] size: u32) -> Element {
    rsx! {
        img {
            src: ICON,
            alt: "Nhắn",
            draggable: false,
            style: "width:{size}px;height:{size}px",
            class: "select-none",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::initials;

    #[test]
    fn initials_skip_emoji() {
        assert_eq!(initials("Nhóm Dự án Rust"), "NR");
        assert_eq!(initials("Gia đình 🏠"), "GĐ");
        assert_eq!(initials("Mẹ"), "M");
    }
}
