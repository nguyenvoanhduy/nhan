//! "Tìm trong hội thoại": thanh tìm ngay dưới header khung chat (qua `Backend::search_in`), danh
//! sách kết quả có tô đậm chỗ khớp; chọn một kết quả → khung chat nhảy tới tin đó.

use dioxus::prelude::*;
use shared::model::Message;

use crate::icons::{I, Icon};
use crate::ui::avatar::Avatar;
use crate::ui::conv_list::Highlight;
use crate::ui::format::{list_time, preview_text};
use crate::ui::state::use_backend;
use crate::util::fold;

const LIMIT: usize = 50;
const INPUT_ID: &str = "thread-search-input";
/// Kết quả dài: giữ chừng này ký tự trước chỗ khớp.
const CONTEXT_CHARS: usize = 24;

/// Cắt bớt đầu đoạn chữ để chỗ khớp luôn hiện trong một dòng.
fn snippet(text: &str, query: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let folded: Vec<char> = fold(&flat).chars().collect();
    let chars: Vec<char> = flat.chars().collect();
    let q: Vec<char> = fold(query.trim()).chars().collect();
    if q.is_empty() || folded.len() != chars.len() {
        return flat;
    }
    match folded.windows(q.len()).position(|w| w == q.as_slice()) {
        Some(p) if p > CONTEXT_CHARS => {
            let start = p - CONTEXT_CHARS;
            format!("…{}", chars[start..].iter().collect::<String>())
        }
        _ => flat,
    }
}

#[component]
pub fn ThreadSearch(id: String, open: Signal<bool>, on_jump: EventHandler<Message>) -> Element {
    let backend = use_backend();
    let mut open = open;
    let mut query = use_signal(String::new);
    // Danh sách kết quả đang mở (ẩn sau khi chọn; gõ tiếp thì hiện lại).
    let mut list_open = use_signal(|| true);
    let mut current = use_signal(|| None::<usize>);
    let q = query();
    let results: Vec<Message> = backend.search_in(&id, &q, LIMIT).unwrap_or_default();
    let n = results.len();
    let searching = !q.trim().is_empty();

    let pick = {
        let results = results.clone();
        move |i: usize| {
            if let Some(m) = results.get(i) {
                current.set(Some(i));
                list_open.set(false);
                on_jump.call(m.clone());
            }
        }
    };
    let mut pick_prev = pick.clone();
    let mut pick_next = pick.clone();
    let mut pick_key = pick.clone();
    let cur = current();
    // Kết quả mới nhất trước: "lên" = cũ hơn = chỉ số lớn hơn.
    let older = cur.map_or(0, |i| i + 1);
    let newer = cur.and_then(|i| i.checked_sub(1));
    let nav_btn = "rounded-md p-1 text-gray-600 hover:bg-gray-100 disabled:cursor-default disabled:text-gray-300 disabled:hover:bg-transparent";

    rsx! {
        div { class: "relative z-20 shrink-0 border-b border-line bg-surface px-4 py-2",
            div { class: "flex items-center gap-2",
                div { class: "flex h-8 flex-1 items-center gap-2 rounded-md bg-gray-100 px-2 text-gray-500 focus-within:bg-surface focus-within:ring-1 focus-within:ring-primary",
                    Icon { name: I::Search, size: 16 }
                    input {
                        id: INPUT_ID,
                        class: "w-full bg-transparent text-[14px] text-gray-900 outline-none placeholder:text-gray-500",
                        placeholder: "Tìm tin nhắn trong hội thoại",
                        autofocus: true,
                        value: "{q}",
                        oninput: move |e| {
                            query.set(e.value());
                            current.set(None);
                            list_open.set(true);
                        },
                        onkeydown: move |e| match e.key() {
                            Key::Escape => open.set(false),
                            Key::Enter if n > 0 => {
                                e.prevent_default();
                                pick_key(older.min(n - 1));
                            }
                            _ => {}
                        },
                    }
                }
                if searching {
                    span { class: "shrink-0 text-[12.5px] tabular-nums text-gray-500",
                        if n == 0 {
                            "Không có kết quả"
                        } else if let Some(i) = cur {
                            "{i + 1}/{n}"
                        } else if n >= LIMIT {
                            "{LIMIT}+ kết quả"
                        } else {
                            "{n} kết quả"
                        }
                    }
                    button {
                        class: nav_btn,
                        title: "Kết quả cũ hơn",
                        disabled: older >= n,
                        onclick: move |_| pick_prev(older),
                        Icon { name: I::ChevronUp, size: 18 }
                    }
                    button {
                        class: nav_btn,
                        title: "Kết quả mới hơn",
                        disabled: newer.is_none(),
                        onclick: move |_| {
                            if let Some(i) = newer {
                                pick_next(i);
                            }
                        },
                        Icon { name: I::ChevronDown, size: 18 }
                    }
                    button {
                        class: "rounded-md px-2 py-1 text-[12.5px] font-medium text-primary hover:bg-primary-soft",
                        onclick: move |_| list_open.toggle(),
                        if list_open() { "Ẩn danh sách" } else { "Danh sách" }
                    }
                }
                button {
                    class: "rounded-md px-2 py-1 text-[13px] font-medium text-gray-700 hover:bg-gray-100",
                    onclick: move |_| open.set(false),
                    "Đóng"
                }
            }
            if searching && list_open() && n > 0 {
                div { class: "scroll-thin absolute inset-x-0 top-full max-h-[340px] overflow-y-auto border-b border-line bg-surface py-1 shadow-lg",
                    for (i, m) in results.into_iter().enumerate() {
                        {
                            let who = if m.is_self { "Bạn".to_string() } else { m.sender_name.clone().unwrap_or_else(|| m.sender_id.clone()) };
                            let text = snippet(&preview_text(&m.content), &q);
                            let mut pick = pick.clone();
                            rsx! {
                                button {
                                    key: "{m.id}",
                                    "data-hit": "{i}",
                                    class: "flex w-full items-start gap-3 px-4 py-2 text-left",
                                    class: if cur == Some(i) { "bg-primary-soft" } else { "hover:bg-gray-100" },
                                    onclick: move |_| pick(i),
                                    Avatar { name: who.clone(), size: 32 }
                                    span { class: "min-w-0 flex-1",
                                        span { class: "flex items-baseline justify-between gap-2",
                                            span { class: "truncate text-[13px] font-medium text-gray-800", "{who}" }
                                            span { class: "shrink-0 text-[11.5px] text-gray-500", "{list_time(m.sent_at)}" }
                                        }
                                        span { class: "block truncate text-[13.5px] text-gray-600",
                                            Highlight {
                                                text,
                                                query: q.trim().to_string(),
                                                mark: "rounded-sm bg-[#ffe58f] px-px text-gray-900 dark:bg-[#7a5c00] dark:text-white",
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snippet_keeps_match_visible() {
        assert_eq!(snippet("ngắn thôi", "thoi"), "ngắn thôi");
        let long = format!("{} khớp ở đây", "a ".repeat(40));
        let s = snippet(&long, "KHOP");
        assert!(s.starts_with('…'));
        assert!(s.contains("khớp ở đây"));
    }
}
