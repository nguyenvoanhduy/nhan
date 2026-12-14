//! Phần phụ của ô soạn tin: thanh định dạng chữ ("Aa"), lớp phủ vẽ kiểu chữ dưới ô nhập, popup
//! tin nhắn nhanh ("/từ khoá"), thẻ xem trước link, menu mức độ / tự huỷ và các chip đang bật.

use dioxus::prelude::*;
use shared::model::{LinkPreview, QuickMessage, StyleKind, TextStyle, Urgency};

use super::styles::{color_hex, overlay_segments};
use crate::icons::{I, Icon};
use crate::ui::format::{domain, span_label};
use crate::ui::media::media_src;
use crate::ui::state::use_backend;
use crate::util::fold;

/// Lựa chọn "Tin tự huỷ" khi gửi (ms).
pub const TTL_OPTIONS: [(Option<u64>, &str); 5] = [
    (None, "Tắt"),
    (Some(10_000), "10 giây"),
    (Some(60_000), "1 phút"),
    (Some(3_600_000), "1 giờ"),
    (Some(86_400_000), "1 ngày"),
];

pub fn urgency_label(u: Urgency) -> &'static str {
    match u {
        Urgency::Normal => "Thường",
        Urgency::Important => "Quan trọng",
        Urgency::Urgent => "Khẩn cấp",
    }
}

/// Lọc tin nhắn nhanh theo từ khoá đang gõ sau "/" (không dấu, khớp đầu từ khoá trước).
pub fn filter_quick(all: &[QuickMessage], q: &str) -> Vec<QuickMessage> {
    let q = fold(q.trim());
    let mut v: Vec<(u8, QuickMessage)> = all
        .iter()
        .filter_map(|m| {
            let k = fold(&m.keyword);
            if q.is_empty() || k.starts_with(&q) {
                Some((0, m.clone()))
            } else if k.contains(&q) || fold(&m.text).contains(&q) {
                Some((1, m.clone()))
            } else {
                None
            }
        })
        .collect();
    v.sort_by_key(|(s, _)| *s);
    v.into_iter().map(|(_, m)| m).collect()
}

/// Từ khoá tin nhắn nhanh đang gõ: chữ bắt đầu bằng "/" và chưa có khoảng trắng.
pub fn quick_query(draft: &str) -> Option<&str> {
    let rest = draft.strip_prefix('/')?;
    (!rest.contains(char::is_whitespace) && rest.chars().count() <= 30).then_some(rest)
}

const FMT_BTN: &str =
    "flex h-7 min-w-7 items-center justify-center rounded-md px-1 text-[14px] text-gray-700";

fn fmt_class(on: bool) -> String {
    if on {
        format!("{FMT_BTN} bg-primary-soft text-primary")
    } else {
        format!("{FMT_BTN} hover:bg-gray-100")
    }
}

/// Thanh định dạng: B / I / U / S, 4 màu, cỡ nhỏ / lớn, danh sách gạch đầu dòng / đánh số.
#[component]
pub fn FormatBar(
    /// Kiểu đang bật tại con trỏ / vùng chọn.
    active: Vec<StyleKind>,
    on_toggle: EventHandler<StyleKind>,
    /// `true` = danh sách đánh số.
    on_list: EventHandler<bool>,
    on_clear: EventHandler<()>,
) -> Element {
    let on = |k: StyleKind| active.contains(&k);
    let keep_focus = |e: MouseEvent| e.prevent_default();
    let colors = [
        (StyleKind::Red, "Đỏ"),
        (StyleKind::Orange, "Cam"),
        (StyleKind::Yellow, "Vàng"),
        (StyleKind::Green, "Xanh lá"),
    ];
    rsx! {
        div {
            class: "flex flex-wrap items-center gap-0.5 border-b border-line bg-gray-50 px-2 py-1",
            role: "toolbar",
            aria_label: "Định dạng chữ",
            "data-testid": "format-bar",
            button { class: fmt_class(on(StyleKind::Bold)), title: "Đậm (Ctrl+B)", aria_pressed: on(StyleKind::Bold), onmousedown: keep_focus, onclick: move |_| on_toggle.call(StyleKind::Bold),
                span { class: "font-bold", "B" }
            }
            button { class: fmt_class(on(StyleKind::Italic)), title: "Nghiêng (Ctrl+I)", aria_pressed: on(StyleKind::Italic), onmousedown: keep_focus, onclick: move |_| on_toggle.call(StyleKind::Italic),
                span { class: "font-serif italic", "I" }
            }
            button { class: fmt_class(on(StyleKind::Underline)), title: "Gạch chân (Ctrl+U)", aria_pressed: on(StyleKind::Underline), onmousedown: keep_focus, onclick: move |_| on_toggle.call(StyleKind::Underline),
                span { class: "underline", "U" }
            }
            button { class: fmt_class(on(StyleKind::Strike)), title: "Gạch ngang", aria_pressed: on(StyleKind::Strike), onmousedown: keep_focus, onclick: move |_| on_toggle.call(StyleKind::Strike),
                span { class: "line-through", "S" }
            }
            span { class: "mx-1 h-5 w-px bg-gray-300" }
            for (k, name) in colors {
                button {
                    key: "{name}",
                    class: fmt_class(on(k)),
                    title: "Chữ màu {name}",
                    aria_pressed: on(k),
                    onmousedown: keep_focus,
                    onclick: move |_| on_toggle.call(k),
                    span {
                        class: "h-4 w-4 rounded-full ring-2",
                        class: if on(k) { "ring-primary/60" } else { "ring-transparent" },
                        style: "background:{color_hex(k).unwrap_or_default()}",
                    }
                }
            }
            span { class: "mx-1 h-5 w-px bg-gray-300" }
            button { class: fmt_class(on(StyleKind::Small)), title: "Chữ nhỏ", aria_pressed: on(StyleKind::Small), onmousedown: keep_focus, onclick: move |_| on_toggle.call(StyleKind::Small),
                span { class: "text-[11px] font-semibold", "A" }
            }
            button { class: fmt_class(on(StyleKind::Big)), title: "Chữ lớn", aria_pressed: on(StyleKind::Big), onmousedown: keep_focus, onclick: move |_| on_toggle.call(StyleKind::Big),
                span { class: "text-[17px] font-semibold leading-none", "A" }
            }
            span { class: "mx-1 h-5 w-px bg-gray-300" }
            button { class: fmt_class(false), title: "Danh sách gạch đầu dòng", onmousedown: keep_focus, onclick: move |_| on_list.call(false),
                Icon { name: I::List, size: 16 }
            }
            button { class: fmt_class(false), title: "Danh sách đánh số", onmousedown: keep_focus, onclick: move |_| on_list.call(true),
                Icon { name: I::ListOrdered, size: 16 }
            }
            span { class: "flex-1" }
            button {
                class: "rounded-md px-2 py-1 text-[12.5px] text-gray-500 hover:bg-gray-100 hover:text-gray-800",
                title: "Bỏ mọi định dạng",
                onmousedown: keep_focus,
                onclick: move |_| on_clear.call(()),
                "Xoá định dạng"
            }
        }
    }
}

/// Lớp phủ nằm dưới ô nhập (chữ của ô nhập trong suốt) để thấy kiểu chữ khi soạn. Chỉ dùng kiểu
/// không đổi bề rộng chữ (đậm giả bằng viền chữ) để con trỏ khớp vị trí; cỡ chữ hiện bằng nền nhạt.
#[component]
pub fn StyledOverlay(id: String, text: String, spans: Vec<TextStyle>) -> Element {
    let segs = overlay_segments(&text, &spans);
    rsx! {
        div {
            id: "{id}",
            class: "scroll-thin pointer-events-none absolute inset-0 overflow-y-auto whitespace-pre-wrap break-words text-[15px] leading-6 text-gray-900",
            aria_hidden: "true",
            for (i, (t, kinds)) in segs.into_iter().enumerate() {
                {
                    let mut css = String::new();
                    let has = |k: StyleKind| kinds.contains(&k);
                    if let Some(c) = kinds.iter().find_map(|k| color_hex(*k)) {
                        css.push_str(&format!("color:{c};"));
                    }
                    if has(StyleKind::Bold) {
                        css.push_str("-webkit-text-stroke:0.55px currentColor;");
                    }
                    if has(StyleKind::Italic) {
                        css.push_str("font-style:italic;");
                    }
                    match (has(StyleKind::Underline), has(StyleKind::Strike)) {
                        (true, true) => css.push_str("text-decoration-line:underline line-through;"),
                        (true, false) => css.push_str("text-decoration-line:underline;"),
                        (false, true) => css.push_str("text-decoration-line:line-through;"),
                        _ => {}
                    }
                    if has(StyleKind::Big) {
                        css.push_str("background:rgba(0,104,255,.12);border-radius:3px;");
                    } else if has(StyleKind::Small) {
                        css.push_str("background:rgba(120,128,140,.18);border-radius:3px;");
                    }
                    rsx! {
                        span { key: "{i}", style: "{css}", "{t}" }
                    }
                }
            }
            // Dòng cuối trống vẫn giữ chiều cao như ô nhập.
            if text.ends_with('\n') {
                br {}
            }
        }
    }
}

/// Popup tin nhắn nhanh: từ khoá + xem trước nội dung.
#[component]
pub fn QuickPopup(
    items: Vec<QuickMessage>,
    active: usize,
    on_hover: EventHandler<usize>,
    on_pick: EventHandler<QuickMessage>,
    on_manage: EventHandler<()>,
) -> Element {
    rsx! {
        div {
            class: "absolute bottom-full left-3 z-30 mb-1 w-[360px] overflow-hidden rounded-lg border border-line bg-surface py-1 shadow-xl",
            role: "listbox",
            aria_label: "Tin nhắn nhanh",
            "data-testid": "quick-popup",
            div { class: "flex items-center justify-between px-3 pt-1 pb-1.5",
                span { class: "flex items-center gap-1.5 text-[12px] font-medium text-gray-500",
                    Icon { name: I::Zap, size: 13, class: "text-amber-500" }
                    "Tin nhắn nhanh"
                }
                button {
                    class: "rounded px-1.5 text-[12px] text-primary hover:bg-primary-soft",
                    onmousedown: move |e| e.prevent_default(),
                    onclick: move |_| on_manage.call(()),
                    "Quản lý"
                }
            }
            for (i, m) in items.into_iter().enumerate() {
                {
                    let m2 = m.clone();
                    rsx! {
                        button {
                            key: "{m.id}",
                            class: "flex w-full items-start gap-2 px-3 py-1.5 text-left",
                            class: if i == active { "bg-primary-soft" } else { "hover:bg-gray-100" },
                            role: "option",
                            aria_selected: i == active,
                            onmousedown: move |e| e.prevent_default(),
                            onmouseenter: move |_| on_hover.call(i),
                            onclick: move |_| on_pick.call(m2.clone()),
                            span { class: "shrink-0 rounded bg-gray-100 px-1.5 py-px font-mono text-[12.5px] font-semibold text-gray-800", "/{m.keyword}" }
                            span { class: "line-clamp-2 min-w-0 flex-1 text-[13.5px] leading-snug text-gray-700", "{m.text}" }
                        }
                    }
                }
            }
        }
    }
}

/// Thẻ xem trước link phía trên ô nhập (bỏ được).
#[component]
pub fn LinkCard(
    url: String,
    preview: Option<LinkPreview>,
    loading: bool,
    on_dismiss: EventHandler<()>,
) -> Element {
    let backend = use_backend();
    let site = preview
        .as_ref()
        .and_then(|p| p.site.clone())
        .unwrap_or_else(|| domain(&url).to_string());
    rsx! {
        div { class: "flex items-center gap-3 border-b border-line px-4 py-2", "data-testid": "link-preview",
            if let Some(p) = preview.clone() {
                if let Some(t) = p.thumb_url.clone() {
                    img { class: "h-14 w-14 shrink-0 rounded-md object-cover", src: "{media_src(&backend, &t)}", alt: "" }
                } else {
                    span { class: "flex h-14 w-14 shrink-0 items-center justify-center rounded-md bg-gray-100 text-gray-400",
                        Icon { name: I::Link, size: 22 }
                    }
                }
                div { class: "min-w-0 flex-1 border-l-2 border-primary pl-2.5",
                    div { class: "truncate text-[13.5px] font-semibold text-gray-900",
                        {p.title.clone().unwrap_or_else(|| url.clone())}
                    }
                    if let Some(d) = p.description.clone() {
                        div { class: "truncate text-[12.5px] text-gray-500", "{d}" }
                    }
                    div { class: "truncate text-[12px] text-primary", "{site}" }
                }
            } else if loading {
                span { class: "flex h-14 w-14 shrink-0 items-center justify-center rounded-md bg-gray-100 text-primary",
                    Icon { name: I::Spinner, size: 20 }
                }
                div { class: "min-w-0 flex-1 text-[13px] text-gray-500",
                    "Đang tải xem trước "
                    span { class: "text-primary", "{site}" }
                    "…"
                }
            }
            button {
                class: "shrink-0 rounded-full p-1 text-gray-500 hover:bg-gray-200",
                title: "Bỏ xem trước link",
                onclick: move |_| on_dismiss.call(()),
                Icon { name: I::X, size: 16 }
            }
        }
    }
}

/// Chip tuỳ chọn gửi đang bật (mức độ, tự huỷ).
#[component]
pub fn OptionChips(
    urgency: Urgency,
    ttl: Option<u64>,
    on_clear_urgency: EventHandler<()>,
    on_clear_ttl: EventHandler<()>,
) -> Element {
    if urgency == Urgency::Normal && ttl.is_none() {
        return rsx! {};
    }
    let tone = match urgency {
        Urgency::Urgent => "bg-red-50 text-red-600 dark:text-red-300",
        _ => "bg-amber-50 text-amber-800",
    };
    rsx! {
        div { class: "flex flex-wrap gap-1.5 px-4 pt-2", "data-testid": "send-options",
            if urgency != Urgency::Normal {
                span { class: "flex items-center gap-1 rounded-full py-0.5 pr-1 pl-2 text-[12px] font-semibold {tone}",
                    Icon { name: I::Flag, size: 12 }
                    "{urgency_label(urgency)}"
                    button { class: "rounded-full p-0.5 hover:bg-black/10", title: "Bỏ", onclick: move |_| on_clear_urgency.call(()),
                        Icon { name: I::X, size: 11 }
                    }
                }
            }
            if let Some(ms) = ttl {
                span { class: "flex items-center gap-1 rounded-full bg-gray-100 py-0.5 pr-1 pl-2 text-[12px] font-semibold text-gray-700",
                    Icon { name: I::Hourglass, size: 12 }
                    "Tự huỷ sau {span_label(ms)}"
                    button { class: "rounded-full p-0.5 hover:bg-black/10", title: "Bỏ", onclick: move |_| on_clear_ttl.call(()),
                        Icon { name: I::X, size: 11 }
                    }
                }
            }
        }
    }
}

/// Menu chọn mức độ / thời gian tự huỷ (mở từ nút trên thanh công cụ).
#[component]
pub fn OptionMenu(
    urgency: Urgency,
    ttl: Option<u64>,
    on_urgency: EventHandler<Urgency>,
    on_ttl: EventHandler<Option<u64>>,
    on_close: EventHandler<()>,
) -> Element {
    let row = "flex w-full items-center gap-2.5 px-3 py-1.5 text-left text-[13.5px] text-gray-800 hover:bg-gray-100";
    rsx! {
        div { class: "fixed inset-0 z-30", onclick: move |_| on_close.call(()) }
        div {
            class: "absolute bottom-full left-2 z-40 mb-1 w-60 overflow-hidden rounded-lg border border-line bg-surface py-1 shadow-xl",
            role: "menu",
            "data-testid": "send-option-menu",
            div { class: "px-3 pt-1 pb-1 text-[12px] font-medium text-gray-500", "Mức độ tin nhắn" }
            for u in [Urgency::Normal, Urgency::Important, Urgency::Urgent] {
                button {
                    key: "{urgency_label(u)}",
                    class: row,
                    role: "menuitemradio",
                    aria_checked: urgency == u,
                    onclick: move |_| on_urgency.call(u),
                    Icon {
                        name: I::Flag,
                        size: 15,
                        class: match u {
                            Urgency::Urgent => "text-red-600",
                            Urgency::Important => "text-amber-500",
                            Urgency::Normal => "text-gray-400",
                        },
                    }
                    span { class: "flex-1", "{urgency_label(u)}" }
                    if urgency == u {
                        Icon { name: I::Check, size: 14, class: "text-primary" }
                    }
                }
            }
            div { class: "mt-1 border-t border-line px-3 pt-2 pb-1 text-[12px] font-medium text-gray-500", "Tin tự huỷ sau khi gửi" }
            for (v, label) in TTL_OPTIONS {
                button {
                    key: "{label}",
                    class: row,
                    role: "menuitemradio",
                    aria_checked: ttl == v,
                    onclick: move |_| on_ttl.call(v),
                    Icon { name: I::Hourglass, size: 15, class: "text-gray-400" }
                    span { class: "flex-1", "{label}" }
                    if ttl == v {
                        Icon { name: I::Check, size: 14, class: "text-primary" }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn qm(id: i64, k: &str, t: &str) -> QuickMessage {
        QuickMessage {
            id,
            keyword: k.into(),
            text: t.into(),
        }
    }

    #[test]
    fn quick_query_and_filter() {
        assert_eq!(quick_query("/cha"), Some("cha"));
        assert_eq!(quick_query("/"), Some(""));
        assert_eq!(quick_query("/cha o"), None);
        assert_eq!(quick_query("chao"), None);
        let all = [
            qm(1, "chao", "Chào bạn"),
            qm(2, "diachi", "Số 12 Nguyễn Thị Minh Khai"),
            qm(3, "camon", "Cảm ơn bạn"),
        ];
        assert_eq!(filter_quick(&all, "").len(), 3);
        assert_eq!(filter_quick(&all, "c")[0].keyword, "chao");
        assert_eq!(filter_quick(&all, "minh")[0].keyword, "diachi");
        assert!(filter_quick(&all, "xyz").is_empty());
    }
}
