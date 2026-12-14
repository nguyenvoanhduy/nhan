//! Cột danh sách hội thoại: tìm kiếm, bộ lọc Tất cả / Chưa đọc / theo thẻ phân loại, mục hội
//! thoại (kèm thẻ màu), menu ghim / tắt thông báo / phân loại.

use dioxus::prelude::*;
use shared::model::{Conversation, Label, Message, ThreadKind, User};

use super::avatar::Avatar;
use super::format::{conversation_preview, list_time, preview_text};
use super::state::{Dialog, OpenThread, use_backend, use_convs, use_ui};
use crate::icons::{I, Icon};
use crate::util::fold;

/// Bộ lọc danh sách hội thoại.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Filter {
    All,
    Unread,
    Label(i64),
}

/// Thẻ phân loại của một hội thoại (mỗi hội thoại tối đa một thẻ).
fn label_of<'a>(labels: &'a [Label], thread_id: &str) -> Option<&'a Label> {
    labels
        .iter()
        .find(|l| l.thread_ids.iter().any(|t| t == thread_id))
}

/// Màu "#rrggbb" an toàn để chèn vào style (sai dạng → xám).
fn safe_color(c: &str) -> &str {
    let ok = c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|x| x.is_ascii_hexdigit());
    if ok { c } else { "#8e96a1" }
}

#[component]
pub fn ConversationList() -> Element {
    let convs = use_convs();
    let backend = use_backend();
    let ui = use_ui();
    let mut dialog = ui.dialog;
    let mut query = use_signal(String::new);
    let mut filter = use_signal(|| Filter::All);
    // Menu ngữ cảnh đang mở (thread id) — chỉ một menu một lúc.
    let menu = use_signal(|| None::<String>);
    // Thẻ phân loại (đọc lại khi danh sách hội thoại / thẻ đổi).
    let labels = use_memo(move || {
        (ui.conv_rev)();
        backend.labels()
    });

    let q = query();
    let searching = !q.trim().is_empty();
    let current = match filter() {
        // Thẻ vừa bị xoá → về "Tất cả".
        Filter::Label(id) if !labels.read().iter().any(|l| l.id == id) => Filter::All,
        f => f,
    };
    let items: Vec<Conversation> = convs
        .read()
        .iter()
        .filter(|c| match current {
            Filter::All => true,
            Filter::Unread => c.unread_count > 0,
            Filter::Label(id) => label_of(&labels.read(), &c.id).is_some_and(|l| l.id == id),
        })
        .cloned()
        .collect();
    let chip = |active: bool| {
        if active {
            "flex h-7 shrink-0 items-center gap-1.5 rounded-full bg-primary-soft px-3 font-semibold text-primary"
        } else {
            "flex h-7 shrink-0 items-center gap-1.5 rounded-full bg-gray-100 px-3 text-gray-600 hover:bg-gray-200 hover:text-gray-800"
        }
    };
    let empty_text = match current {
        Filter::All => "Chưa có hội thoại nào".to_string(),
        Filter::Unread => "Không có hội thoại chưa đọc".to_string(),
        Filter::Label(id) => {
            let name = labels
                .read()
                .iter()
                .find(|l| l.id == id)
                .map(|l| l.text.clone())
                .unwrap_or_default();
            format!("Chưa có hội thoại nào trong thẻ “{name}”")
        }
    };

    rsx! {
        aside { class: "flex w-[344px] shrink-0 flex-col border-r border-line bg-surface",
            div { class: "flex items-center gap-2 px-4 pt-4 pb-3",
                div { class: "flex h-8 flex-1 items-center gap-2 rounded-md bg-gray-100 px-2 text-gray-500 focus-within:bg-surface focus-within:ring-1 focus-within:ring-primary",
                    Icon { name: I::Search, size: 16 }
                    input {
                        class: "w-full bg-transparent text-[14px] text-gray-900 outline-none placeholder:text-gray-500",
                        placeholder: "Tìm kiếm",
                        value: "{q}",
                        oninput: move |e| query.set(e.value()),
                        onkeydown: move |e| {
                            if e.key() == Key::Escape {
                                query.set(String::new());
                            }
                        },
                    }
                    if searching {
                        button {
                            class: "rounded-full p-0.5 text-gray-500 hover:bg-gray-200",
                            title: "Xoá",
                            onclick: move |_| query.set(String::new()),
                            Icon { name: I::X, size: 14 }
                        }
                    }
                }
                button {
                    class: "rounded-md p-1.5 text-gray-600 hover:bg-gray-100 hover:text-primary",
                    title: "Thêm bạn",
                    onclick: move |_| dialog.set(Some(Dialog::AddFriend)),
                    Icon { name: I::UserPlus, size: 18 }
                }
                button {
                    class: "rounded-md p-1.5 text-gray-600 hover:bg-gray-100 hover:text-primary",
                    title: "Tạo nhóm",
                    onclick: move |_| dialog.set(Some(Dialog::CreateGroup)),
                    Icon { name: I::UsersPlus, size: 18 }
                }
            }
            if searching {
                SearchResults { query: q.clone(), on_pick: move |_| query.set(String::new()) }
            } else {
                div {
                    class: "scroll-thin flex gap-1.5 overflow-x-auto border-b border-line px-4 pb-2.5 text-[13px]",
                    role: "tablist",
                    aria_label: "Lọc hội thoại",
                    button { class: chip(current == Filter::All), role: "tab", aria_selected: current == Filter::All, onclick: move |_| filter.set(Filter::All), "Tất cả" }
                    button { class: chip(current == Filter::Unread), role: "tab", aria_selected: current == Filter::Unread, onclick: move |_| filter.set(Filter::Unread), "Chưa đọc" }
                    for l in labels() {
                        {
                            let active = current == Filter::Label(l.id);
                            let color = safe_color(&l.color).to_string();
                            rsx! {
                                button {
                                    key: "{l.id}",
                                    class: chip(active),
                                    role: "tab",
                                    aria_selected: active,
                                    "data-label": "{l.id}",
                                    onclick: move |_| filter.set(Filter::Label(l.id)),
                                    span { class: "h-2 w-2 rounded-full", style: "background:{color}" }
                                    "{l.text}"
                                }
                            }
                        }
                    }
                }
                div { class: "scroll-thin flex-1 overflow-y-auto",
                    if items.is_empty() {
                        div { class: "px-6 py-10 text-center text-[13px] text-gray-500", "{empty_text}" }
                    }
                    for c in items {
                        {
                            let label = label_of(&labels.read(), &c.id).cloned();
                            rsx! {
                                ConversationItem { key: "{c.id}", conv: c, label, labels: labels(), menu }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn ConversationItem(
    conv: Conversation,
    label: Option<Label>,
    labels: Vec<Label>,
    menu: Signal<Option<String>>,
) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut menu = menu;
    // Menu con "Phân loại" đang mở.
    let mut picking = use_signal(|| false);
    let active = (ui.open)().is_some_and(|t| t.id == conv.id);
    let typing = (ui.typing)().get(&conv.id).cloned();
    let menu_open = menu().as_deref() == Some(conv.id.as_str());
    let unread = conv.unread_count;

    let bg = if active {
        "bg-primary-soft"
    } else {
        "hover:bg-gray-100"
    };
    let title_class = if unread > 0 {
        "font-semibold text-gray-900"
    } else {
        "text-gray-900"
    };
    let preview_class = if unread > 0 && !conv.muted {
        "font-medium text-gray-900"
    } else {
        "text-gray-500"
    };
    let badge = if conv.muted {
        "bg-gray-400"
    } else {
        "bg-[#fa3e3e]"
    };
    let time = conv.last_activity.map(list_time).unwrap_or_default();
    let preview = conversation_preview(&conv);
    let unread_text = if unread > 99 {
        "99+".to_string()
    } else {
        unread.to_string()
    };

    let open = {
        let backend = backend.clone();
        let id = conv.id.clone();
        let kind = conv.kind;
        move |_: MouseEvent| {
            ui.open_thread(
                &backend,
                Some(OpenThread {
                    id: id.clone(),
                    kind,
                }),
            );
        }
    };
    let toggle_pin = {
        let backend = backend.clone();
        let id = conv.id.clone();
        let kind = conv.kind;
        let pinned = conv.pinned;
        move |e: MouseEvent| {
            e.stop_propagation();
            menu.set(None);
            let backend = backend.clone();
            let id = id.clone();
            spawn(async move {
                if let Err(err) = backend.set_pinned(&id, kind, !pinned).await {
                    ui.toast(err);
                }
            });
        }
    };
    let toggle_mute = {
        let backend = backend.clone();
        let id = conv.id.clone();
        let kind = conv.kind;
        let muted = conv.muted;
        move |e: MouseEvent| {
            e.stop_propagation();
            menu.set(None);
            let backend = backend.clone();
            let id = id.clone();
            spawn(async move {
                match backend.set_muted(&id, kind, !muted).await {
                    Ok(()) if muted => ui.notice("Đã bật thông báo"),
                    Ok(()) => ui.notice("Đã tắt thông báo"),
                    Err(err) => ui.toast(err),
                }
            });
        }
    };
    let set_label = {
        let backend = backend.clone();
        let id = conv.id.clone();
        move |label_id: Option<i64>, name: Option<String>| {
            menu.set(None);
            picking.set(false);
            let backend = backend.clone();
            let id = id.clone();
            spawn(async move {
                match backend.set_conversation_label(&id, label_id).await {
                    Ok(()) => ui.notice(match name {
                        Some(n) => format!("Đã phân loại vào “{n}”"),
                        None => "Đã bỏ phân loại".to_string(),
                    }),
                    Err(err) => ui.toast(format!("Không phân loại được: {err}")),
                }
            });
        }
    };
    let id_for_menu = conv.id.clone();
    let id_for_ctx = conv.id.clone();
    let current_label = label.as_ref().map(|l| l.id);

    rsx! {
        div {
            class: "group relative flex h-[72px] cursor-pointer items-center gap-3 px-4 {bg}",
            onclick: open,
            oncontextmenu: move |e| {
                e.prevent_default();
                menu.set(Some(id_for_ctx.clone()));
            },
            Avatar {
                name: conv.title.clone(),
                url: conv.avatar_url.clone(),
                group: conv.kind == ThreadKind::Group,
            }
            div { class: "min-w-0 flex-1",
                div { class: "flex items-center justify-between gap-2",
                    div { class: "flex min-w-0 items-center gap-1",
                        if let Some(l) = &label {
                            span {
                                class: "h-2.5 w-2.5 shrink-0 rounded-full",
                                style: "background:{safe_color(&l.color)}",
                                title: "Thẻ: {l.text}",
                                "data-conv-label": "{l.id}",
                            }
                        }
                        span { class: "truncate text-[15px] {title_class}", "{conv.title}" }
                        if conv.muted {
                            span { title: "Đã tắt thông báo",
                                Icon { name: I::BellOff, size: 13, class: "text-gray-400" }
                            }
                        }
                    }
                    span { class: "shrink-0 text-xs text-gray-500 group-hover:invisible", "{time}" }
                }
                div { class: "mt-1 flex items-center justify-between gap-2",
                    if let Some(t) = typing {
                        span { class: "truncate text-[13px] italic text-primary", "{t.name} đang soạn tin…" }
                    } else {
                        span { class: "truncate text-[13px] {preview_class}", "{preview}" }
                    }
                    div { class: "flex shrink-0 items-center gap-1",
                        if conv.pinned {
                            span { title: "Đã ghim",
                                Icon { name: I::Pin, size: 14, class: "text-gray-400" }
                            }
                        }
                        if unread > 0 {
                            span { class: "min-w-[18px] rounded-full {badge} px-1.5 text-center text-[11px] font-semibold leading-[18px] text-white",
                                "{unread_text}"
                            }
                        }
                    }
                }
            }
            // Nút "..." khi rê chuột (thay chỗ giờ).
            button {
                class: "absolute top-2 right-3 hidden rounded-md p-1 text-gray-600 hover:bg-gray-200 group-hover:block",
                class: if menu_open { "!block bg-gray-200" },
                title: "Thêm",
                onclick: move |e| {
                    e.stop_propagation();
                    let open_now = menu.peek().as_deref() == Some(id_for_menu.as_str());
                    menu.set(if open_now { None } else { Some(id_for_menu.clone()) });
                },
                Icon { name: I::More, size: 16 }
            }
            if menu_open {
                div {
                    class: "fixed inset-0 z-40 cursor-default",
                    onclick: move |e| {
                        e.stop_propagation();
                        menu.set(None);
                        picking.set(false);
                    },
                    oncontextmenu: move |e| {
                        e.prevent_default();
                        menu.set(None);
                        picking.set(false);
                    },
                }
                div {
                    class: "absolute top-9 right-3 z-50 w-52 overflow-hidden rounded-lg border border-line bg-surface py-1 shadow-xl",
                    onclick: move |e| e.stop_propagation(),
                    button {
                        class: "flex w-full items-center gap-3 px-3 py-2 text-left text-[14px] text-gray-800 hover:bg-gray-100",
                        onclick: toggle_pin,
                        Icon { name: if conv.pinned { I::PinOff } else { I::Pin }, size: 16 }
                        if conv.pinned { "Bỏ ghim hội thoại" } else { "Ghim hội thoại" }
                    }
                    button {
                        class: "flex w-full items-center gap-3 px-3 py-2 text-left text-[14px] text-gray-800 hover:bg-gray-100",
                        onclick: toggle_mute,
                        Icon { name: if conv.muted { I::Bell } else { I::BellOff }, size: 16 }
                        if conv.muted { "Bật thông báo" } else { "Tắt thông báo" }
                    }
                    if !labels.is_empty() {
                        button {
                            class: "flex w-full items-center gap-3 border-t border-line px-3 py-2 text-left text-[14px] text-gray-800 hover:bg-gray-100",
                            aria_expanded: picking(),
                            onclick: move |_| picking.toggle(),
                            Icon { name: I::Tag, size: 16 }
                            span { class: "flex-1", "Phân loại" }
                            Icon { name: I::ChevronDown, size: 14, class: if picking() { "rotate-180 text-gray-500" } else { "text-gray-500" } }
                        }
                        if picking() {
                            div { class: "pb-1", role: "menu",
                                for l in labels.clone() {
                                    {
                                        let mut set_label = set_label.clone();
                                        let on = current_label == Some(l.id);
                                        let (lid, name) = (l.id, l.text.clone());
                                        rsx! {
                                            button {
                                                key: "{l.id}",
                                                class: "flex w-full items-center gap-2.5 py-1.5 pr-3 pl-9 text-left text-[13.5px] text-gray-800 hover:bg-gray-100",
                                                role: "menuitemradio",
                                                aria_checked: on,
                                                onclick: move |_| set_label(Some(lid), Some(name.clone())),
                                                span { class: "h-2.5 w-2.5 shrink-0 rounded-full", style: "background:{safe_color(&l.color)}" }
                                                span { class: "flex-1 truncate", "{l.text}" }
                                                if on {
                                                    Icon { name: I::Check, size: 14, class: "text-primary" }
                                                }
                                            }
                                        }
                                    }
                                }
                                if current_label.is_some() {
                                    {
                                        let mut set_label = set_label.clone();
                                        rsx! {
                                            button {
                                                class: "flex w-full items-center gap-2.5 py-1.5 pr-3 pl-9 text-left text-[13.5px] text-gray-600 hover:bg-gray-100",
                                                onclick: move |_| set_label(None, None),
                                                Icon { name: I::X, size: 12 }
                                                "Bỏ phân loại"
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

/// Kết quả tìm kiếm: hội thoại theo tên + tin nhắn (qua `Backend::search`).
#[component]
fn SearchResults(query: String, on_pick: EventHandler<()>) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let convs = use_convs();
    let q = fold(query.trim());
    let matched: Vec<Conversation> = convs
        .read()
        .iter()
        .filter(|c| fold(&c.title).contains(&q))
        .cloned()
        .collect();
    // Bạn bè chưa có hội thoại (mở hội thoại 1-1 mới).
    let contacts: Vec<User> = backend
        .friends()
        .unwrap_or_default()
        .into_iter()
        .filter(|u| fold(&u.display_name).contains(&q))
        .filter(|u| !convs.read().iter().any(|c| c.id == u.id))
        .take(10)
        .collect();
    let messages: Vec<Message> = backend.search(query.trim(), 30).unwrap_or_default();
    let titles = convs.read().clone();
    let title_of = move |id: &str| {
        titles
            .iter()
            .find(|c| c.id == id)
            .map(|c| (c.title.clone(), c.avatar_url.clone()))
    };

    let open = move |id: String, kind: ThreadKind| {
        let backend = backend.clone();
        move |_: MouseEvent| {
            ui.open_thread(
                &backend,
                Some(OpenThread {
                    id: id.clone(),
                    kind,
                }),
            );
            on_pick.call(());
        }
    };
    let head = "px-4 pt-3 pb-1.5 text-[13px] font-semibold text-gray-800";

    rsx! {
        div { class: "scroll-thin flex-1 overflow-y-auto border-t border-line",
            if matched.is_empty() && contacts.is_empty() && messages.is_empty() {
                div { class: "flex flex-col items-center gap-2 px-6 py-12 text-center text-[13px] text-gray-500",
                    Icon { name: I::Search, size: 32, class: "text-gray-300" }
                    "Không tìm thấy kết quả cho “{query}”"
                }
            }
            if !matched.is_empty() {
                div { class: head, "Hội thoại ({matched.len()})" }
                for c in matched {
                    div {
                        key: "c-{c.id}",
                        class: "flex h-14 cursor-pointer items-center gap-3 px-4 hover:bg-gray-100",
                        onclick: open(c.id.clone(), c.kind),
                        Avatar { name: c.title.clone(), url: c.avatar_url.clone(), size: 36 }
                        span { class: "truncate text-[14px]", "{c.title}" }
                    }
                }
            }
            if !contacts.is_empty() {
                div { class: head, "Danh bạ ({contacts.len()})" }
                for u in contacts {
                    div {
                        key: "u-{u.id}",
                        class: "flex h-14 cursor-pointer items-center gap-3 px-4 hover:bg-gray-100",
                        onclick: open(u.id.clone(), ThreadKind::User),
                        Avatar { name: u.display_name.clone(), url: u.avatar_url.clone(), size: 36 }
                        span { class: "truncate text-[14px]", "{u.display_name}" }
                    }
                }
            }
            if !messages.is_empty() {
                div { class: head, "Tin nhắn ({messages.len()})" }
                for m in messages {
                    {
                        let (title, avatar) = title_of(&m.thread_id).unwrap_or_else(|| (m.thread_id.clone(), None));
                        let who = if m.is_self { "Bạn".to_string() } else { m.sender_name.clone().unwrap_or_default() };
                        let snippet = preview_text(&m.content);
                        let when = list_time(m.sent_at);
                        rsx! {
                            div {
                                key: "m-{m.id}",
                                class: "flex cursor-pointer items-center gap-3 px-4 py-2.5 hover:bg-gray-100",
                                onclick: open(m.thread_id.clone(), m.thread_kind),
                                Avatar { name: title.clone(), url: avatar, size: 36 }
                                div { class: "min-w-0 flex-1",
                                    div { class: "flex items-baseline justify-between gap-2",
                                        span { class: "truncate text-[14px] font-medium", "{title}" }
                                        span { class: "shrink-0 text-[11px] text-gray-500", "{when}" }
                                    }
                                    div { class: "truncate text-[13px] text-gray-500",
                                        if m.thread_kind == ThreadKind::Group || m.is_self {
                                            "{who}: "
                                        }
                                        Highlight { text: snippet, query: query.trim().to_string() }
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

/// Tô đậm đoạn khớp (so khớp không dấu).
#[component]
pub(super) fn Highlight(
    text: String,
    query: String,
    #[props(default = "font-semibold text-gray-900".to_string())] mark: String,
) -> Element {
    let folded: Vec<char> = fold(&text).chars().collect();
    let chars: Vec<char> = text.chars().collect();
    let q: Vec<char> = fold(&query).chars().collect();
    // `fold` giữ nguyên số ký tự với chữ tiếng Việt thông thường; nếu lệch thì bỏ tô đậm.
    let pos = if folded.len() == chars.len() && !q.is_empty() {
        folded.windows(q.len()).position(|w| w == q.as_slice())
    } else {
        None
    };
    match pos {
        Some(p) => {
            let before: String = chars[..p].iter().collect();
            let hit: String = chars[p..p + q.len()].iter().collect();
            let after: String = chars[p + q.len()..].iter().collect();
            rsx! {
                "{before}"
                span { class: "{mark}", "{hit}" }
                "{after}"
            }
        }
        None => rsx! { "{text}" },
    }
}
