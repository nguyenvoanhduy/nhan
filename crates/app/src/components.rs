//! Các vùng giao diện chính: nav rail, danh sách hội thoại, khung chat, panel thông tin.

use dioxus::prelude::*;

use crate::{
    UiState,
    icons::{I, Icon},
    mock::Msg,
};

const AVATAR_COLORS: [&str; 6] = [
    "#0068ff", "#12b76a", "#f79009", "#7a5af8", "#ee46bc", "#06aed4",
];

#[component]
pub fn Avatar(
    name: String,
    #[props(default = 48)] size: u32,
    #[props(default = false)] online: bool,
) -> Element {
    // Chữ cái đầu của từ đầu tiên + từ cuối cùng: "Nhóm Dự án Rust" -> "NR".
    let words: Vec<&str> = name.split_whitespace().collect();
    let initials: String = match words.as_slice() {
        [] => String::new(),
        [one] => one.chars().take(1).collect(),
        [first, .., last] => first.chars().take(1).chain(last.chars().take(1)).collect(),
    }
    .to_uppercase();
    // u32 cố định để màu giống nhau trên wasm32 và native.
    let hash = name
        .bytes()
        .fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b)));
    let color = AVATAR_COLORS[hash as usize % AVATAR_COLORS.len()];
    let font = size * 2 / 5;
    rsx! {
        div { class: "relative shrink-0", style: "width:{size}px;height:{size}px",
            div {
                class: "flex h-full w-full items-center justify-center rounded-full font-semibold text-white",
                style: "background:{color};font-size:{font}px",
                "{initials}"
            }
            if online {
                span { class: "absolute bottom-0 right-0 h-3 w-3 rounded-full border-2 border-white bg-green-500" }
            }
        }
    }
}

#[component]
pub fn NavRail() -> Element {
    let item =
        "flex h-12 w-12 items-center justify-center rounded-lg text-white/90 hover:bg-primary-dark";
    rsx! {
        nav { class: "flex w-16 shrink-0 flex-col items-center gap-2 bg-primary py-4",
            div { class: "mb-4 rounded-full ring-2 ring-white/60",
                Avatar { name: "Tôi", size: 44 }
            }
            button { class: "{item} bg-primary-dark", title: "Tin nhắn", Icon { name: I::Chat, size: 26 } }
            button { class: "{item}", title: "Danh bạ", Icon { name: I::Contacts, size: 26 } }
            div { class: "flex-1" }
            button { class: "{item}", title: "Cài đặt", Icon { name: I::Settings, size: 26 } }
        }
    }
}

#[component]
pub fn ConversationList() -> Element {
    let ui = use_context::<UiState>();
    let mut selected = ui.selected;
    let mut conversations = ui.conversations;
    let mut query = use_signal(String::new);
    let mut only_unread = use_signal(|| false);

    let q = query().to_lowercase();
    let items: Vec<_> = conversations
        .read()
        .iter()
        .filter(|c| q.is_empty() || c.name.to_lowercase().contains(&q))
        .filter(|c| !only_unread() || c.unread > 0)
        .cloned()
        .collect();
    let tab = |active: bool| {
        if active {
            "border-b-2 border-primary pb-2 font-semibold text-primary"
        } else {
            "border-b-2 border-transparent pb-2 text-gray-500 hover:text-gray-800"
        }
    };

    rsx! {
        aside { class: "flex w-[344px] shrink-0 flex-col border-r border-line",
            div { class: "flex items-center gap-2 px-4 pt-4 pb-3",
                div { class: "flex h-8 flex-1 items-center gap-2 rounded-md bg-gray-100 px-2 text-gray-500",
                    Icon { name: I::Search, size: 16 }
                    input {
                        class: "w-full bg-transparent text-sm outline-none",
                        placeholder: "Tìm kiếm",
                        value: "{query}",
                        oninput: move |e| query.set(e.value()),
                    }
                }
                button { class: "rounded-md p-1.5 text-gray-600 hover:bg-gray-100", title: "Thêm bạn",
                    Icon { name: I::UserPlus, size: 18 }
                }
                button { class: "rounded-md p-1.5 text-gray-600 hover:bg-gray-100", title: "Tạo nhóm",
                    Icon { name: I::UsersPlus, size: 18 }
                }
            }
            div { class: "flex gap-4 border-b border-line px-4 text-[13px]",
                button { class: tab(!only_unread()), onclick: move |_| only_unread.set(false), "Tất cả" }
                button { class: tab(only_unread()), onclick: move |_| only_unread.set(true), "Chưa đọc" }
            }
            div { class: "scroll-thin flex-1 overflow-y-auto",
                for c in items {
                    {
                        let active = selected() == c.id;
                        let bg = if active { "bg-[#e5efff]" } else { "hover:bg-gray-100" };
                        let id = c.id;
                        let name_class = if c.unread > 0 { "font-semibold" } else { "" };
                        let preview_class = if c.unread > 0 { "text-gray-900 font-medium" } else { "text-gray-500" };
                        rsx! {
                            div {
                                key: "{c.id}",
                                class: "flex h-[72px] cursor-pointer items-center gap-3 px-4 {bg}",
                                onclick: move |_| {
                                    selected.set(id);
                                    if let Some(c) = conversations.write().iter_mut().find(|c| c.id == id) {
                                        c.unread = 0;
                                    }
                                },
                                Avatar { name: c.name.clone(), online: c.online }
                                div { class: "min-w-0 flex-1",
                                    div { class: "flex items-baseline justify-between gap-2",
                                        span { class: "truncate text-[15px] {name_class}", "{c.name}" }
                                        span { class: "shrink-0 text-xs text-gray-500", "{c.time}" }
                                    }
                                    div { class: "mt-1 flex items-center justify-between gap-2",
                                        span { class: "truncate text-[13px] {preview_class}", "{c.preview()}" }
                                        if c.unread > 0 {
                                            span { class: "shrink-0 rounded-full bg-red-500 px-1.5 text-[11px] font-semibold leading-[18px] text-white",
                                                "{c.unread}"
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

#[component]
pub fn ChatPane() -> Element {
    let ui = use_context::<UiState>();
    let selected = ui.selected;
    let mut conversations = ui.conversations;
    let mut show_info = ui.show_info;
    let mut draft = use_signal(String::new);

    let Some(convo) = conversations
        .read()
        .iter()
        .find(|c| c.id == selected())
        .cloned()
    else {
        return rsx! { main { class: "flex flex-1 items-center justify-center bg-chat-bg text-gray-500", "Chọn một hội thoại" } };
    };
    let status = if convo.is_group {
        "Nhóm".to_string()
    } else if convo.online {
        "Vừa truy cập".to_string()
    } else {
        "Truy cập 1 giờ trước".to_string()
    };

    let mut send = move || {
        let text = draft().trim().to_string();
        if text.is_empty() {
            return;
        }
        if let Some(c) = conversations
            .write()
            .iter_mut()
            .find(|c| c.id == selected())
        {
            c.messages.push(Msg {
                mine: true,
                sender: "Tôi".into(),
                text,
                time: "Bây giờ".into(),
            });
            c.time = "Vừa xong".into();
        }
        draft.set(String::new());
    };

    let header_btn = "rounded-md p-2 text-gray-600 hover:bg-gray-100";
    let tool_btn = "rounded-md p-1.5 text-gray-600 hover:bg-gray-100";

    rsx! {
        main { class: "flex min-w-0 flex-1 flex-col bg-chat-bg",
            header { class: "flex h-[68px] shrink-0 items-center gap-3 border-b border-line bg-white px-4",
                Avatar { name: convo.name.clone(), online: convo.online }
                div { class: "min-w-0 flex-1",
                    div { class: "truncate text-base font-semibold", "{convo.name}" }
                    div { class: "text-xs text-gray-500", "{status}" }
                }
                button { class: header_btn, title: "Gọi thoại", Icon { name: I::Phone } }
                button { class: header_btn, title: "Gọi video", Icon { name: I::Video } }
                button {
                    class: if show_info() { "rounded-md bg-[#e5efff] p-2 text-primary" } else { header_btn },
                    title: "Thông tin hội thoại",
                    onclick: move |_| show_info.toggle(),
                    Icon { name: I::PanelRight }
                }
            }
            div { class: "scroll-thin flex flex-1 flex-col gap-1 overflow-y-auto px-4 py-4",
                div { class: "my-2 self-center rounded-full bg-black/20 px-3 py-0.5 text-xs text-white", "Hôm nay" }
                for (i, m) in convo.messages.iter().enumerate() {
                    {
                        let first_of_group = i == 0 || convo.messages[i - 1].mine != m.mine || convo.messages[i - 1].sender != m.sender;
                        rsx! { Bubble { key: "{i}", msg: m.clone(), show_sender: convo.is_group && !m.mine && first_of_group } }
                    }
                }
            }
            footer { class: "shrink-0 border-t border-line bg-white",
                div { class: "flex items-center gap-1 border-b border-line px-2 py-1",
                    button { class: tool_btn, title: "Emoji", Icon { name: I::Smile } }
                    button { class: tool_btn, title: "Gửi ảnh", Icon { name: I::Image } }
                    button { class: tool_btn, title: "Đính kèm file", Icon { name: I::Paperclip } }
                }
                div { class: "flex items-end gap-2 px-4 py-3",
                    textarea {
                        class: "max-h-32 min-h-[24px] flex-1 resize-none bg-transparent text-[15px] outline-none",
                        rows: "1",
                        placeholder: "Nhập @, tin nhắn tới {convo.name}",
                        value: "{draft}",
                        oninput: move |e| draft.set(e.value()),
                        onkeydown: move |e| {
                            if e.key() == Key::Enter && !e.modifiers().shift() {
                                e.prevent_default();
                                send();
                            }
                        },
                    }
                    button {
                        class: "rounded-md px-3 py-1.5 font-semibold text-primary hover:bg-[#e5efff] disabled:text-gray-400",
                        disabled: draft().trim().is_empty(),
                        onclick: move |_| send(),
                        Icon { name: I::Send }
                    }
                }
            }
        }
    }
}

#[component]
fn Bubble(msg: Msg, show_sender: bool) -> Element {
    let (row, bubble) = if msg.mine {
        ("justify-end", "bg-bubble-mine border-[#c7dcff]")
    } else {
        ("justify-start", "bg-white border-line")
    };
    rsx! {
        div { class: "flex {row} gap-2",
            if !msg.mine {
                div { class: "w-8 shrink-0",
                    if show_sender {
                        Avatar { name: msg.sender.clone(), size: 32 }
                    }
                }
            }
            div { class: "max-w-[60%] rounded-lg border px-3 py-2 shadow-sm {bubble}",
                if show_sender {
                    div { class: "mb-0.5 text-xs text-gray-500", "{msg.sender}" }
                }
                div { class: "whitespace-pre-wrap break-words text-[15px] leading-snug", "{msg.text}" }
                div { class: "mt-1 text-[11px] text-gray-500", "{msg.time}" }
            }
        }
    }
}

#[component]
pub fn InfoPanel() -> Element {
    let ui = use_context::<UiState>();
    let convo = ui
        .conversations
        .read()
        .iter()
        .find(|c| c.id == (ui.selected)())
        .cloned();
    let Some(convo) = convo else { return rsx! {} };
    let section = "border-b-8 border-gray-100 px-4 py-3";
    rsx! {
        // Màn hình hẹp (< 1280px) tự ẩn panel để nhường chỗ cho khung chat.
        aside { class: "scroll-thin hidden w-[344px] shrink-0 flex-col overflow-y-auto border-l border-line bg-white xl:flex",
            div { class: "flex h-[68px] shrink-0 items-center justify-center border-b border-line text-base font-semibold",
                if convo.is_group { "Thông tin nhóm" } else { "Thông tin hội thoại" }
            }
            div { class: "flex flex-col items-center gap-2 {section}",
                Avatar { name: convo.name.clone(), size: 56 }
                div { class: "text-base font-semibold", "{convo.name}" }
            }
            div { class: section,
                div { class: "mb-2 font-semibold", "Ảnh/Video" }
                div { class: "grid grid-cols-4 gap-1",
                    for i in 0..8 {
                        div { key: "{i}", class: "aspect-square rounded bg-gray-200" }
                    }
                }
            }
            div { class: section,
                div { class: "mb-2 font-semibold", "File" }
                div { class: "text-[13px] text-gray-500", "Chưa có file nào được chia sẻ" }
            }
        }
    }
}
