//! Trang Danh bạ (mở từ nav rail): cột trái chọn mục — bạn bè A–Z, nhóm, lời mời kết bạn
//! (đã nhận: đồng ý / từ chối; đã gửi: thu hồi), lời mời vào nhóm —
//! và vùng nội dung bên phải. Bấm một người / nhóm → về trang tin nhắn với hội thoại đó.

use dioxus::prelude::*;
use shared::model::{FriendRequest, Group, GroupInvite, ThreadKind, User};

use super::avatar::Avatar;
use super::format::{index_letter, list_time, name_sort_key};
use super::invites::GroupInvitesList;
use super::people::{BTN_PRIMARY, BTN_SECONDARY, sort_people};
use super::state::{Dialog, use_backend, use_ui};
use crate::icons::{I, Icon};
use crate::util::fold;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tab {
    Friends,
    Groups,
    Requests,
    Invites,
}

impl Tab {
    fn title(self) -> &'static str {
        match self {
            Tab::Friends => "Danh sách bạn bè",
            Tab::Groups => "Danh sách nhóm",
            Tab::Requests => "Lời mời kết bạn",
            Tab::Invites => "Lời mời vào nhóm",
        }
    }
    fn icon(self) -> I {
        match self {
            Tab::Friends => I::Contacts,
            Tab::Groups => I::Users,
            Tab::Requests => I::UserPlus,
            Tab::Invites => I::LogIn,
        }
    }
}

#[component]
pub fn ContactsPage() -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut tab = use_signal(|| Tab::Friends);
    let mut dialog = ui.dialog;
    // Đọc lại khi danh bạ / nhóm đổi.
    let _ = (ui.conv_rev)();
    let requests: Vec<FriendRequest> = backend.friend_requests();
    let n_requests = requests.len();
    let current = tab();
    // Lời mời vào nhóm: tải khi mở trang, tải lại sau khi trả lời / khi danh bạ đổi.
    let mut invites_rev = use_signal(|| 0u64);
    let invites = use_resource({
        let backend = backend.clone();
        move || {
            let backend = backend.clone();
            let _ = (ui.conv_rev)();
            let _ = invites_rev();
            async move { backend.group_invites().await }
        }
    });
    let invites: Option<Result<Vec<GroupInvite>, String>> = invites.read().clone();
    let n_invites = match &invites {
        Some(Ok(v)) => v.len(),
        _ => 0,
    };

    rsx! {
        aside { class: "flex w-[344px] shrink-0 flex-col border-r border-line bg-surface",
            div { class: "flex h-[68px] shrink-0 items-center gap-2 border-b border-line px-4",
                span { class: "flex-1 text-[17px] font-semibold text-gray-900", "Danh bạ" }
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
            nav { class: "flex flex-col py-2",
                for t in [Tab::Friends, Tab::Groups, Tab::Requests, Tab::Invites] {
                    button {
                        key: "{t:?}",
                        class: "flex h-12 items-center gap-3 px-4 text-left text-[15px]",
                        class: if current == t { "bg-primary-soft font-semibold text-primary" } else { "text-gray-800 hover:bg-gray-100" },
                        onclick: move |_| tab.set(t),
                        Icon { name: t.icon(), size: 20 }
                        span { class: "flex-1", "{t.title()}" }
                        if let Some(n) = match t {
                            Tab::Requests if n_requests > 0 => Some(n_requests),
                            Tab::Invites if n_invites > 0 => Some(n_invites),
                            _ => None,
                        }
                        {
                            span { class: "min-w-[20px] rounded-full bg-[#fa3e3e] px-1.5 text-center text-[11.5px] font-semibold leading-5 text-white",
                                "{n}"
                            }
                        }
                    }
                }
            }
        }
        main { class: "flex min-w-0 flex-1 flex-col bg-chat-bg",
            header { class: "flex h-[68px] shrink-0 items-center gap-3 border-b border-line bg-surface px-5",
                Icon { name: current.icon(), size: 22, class: "text-gray-700" }
                span { class: "text-[16px] font-semibold text-gray-900", "{current.title()}" }
            }
            div { class: "scroll-thin min-h-0 flex-1 overflow-y-auto px-5 py-4",
                match current {
                    Tab::Friends => rsx! { FriendsList {} },
                    Tab::Groups => rsx! { GroupsList {} },
                    Tab::Requests => rsx! { RequestsList { requests } },
                    Tab::Invites => rsx! {
                        GroupInvitesList { invites, on_changed: move |_| invites_rev += 1 }
                    },
                }
            }
        }
    }
}

/// Ô tìm trong trang danh bạ.
#[component]
fn FilterBox(placeholder: String, query: Signal<String>) -> Element {
    let mut query = query;
    rsx! {
        div { class: "flex h-8 w-72 items-center gap-2 rounded-md border border-line bg-surface px-2 text-gray-500 focus-within:border-primary",
            Icon { name: I::Search, size: 15 }
            input {
                class: "w-full bg-transparent text-[14px] text-gray-900 outline-none placeholder:text-gray-500",
                placeholder: "{placeholder}",
                value: "{query}",
                oninput: move |e| query.set(e.value()),
                onkeydown: move |e| {
                    if e.key() == Key::Escape {
                        query.set(String::new());
                    }
                },
            }
            if !query().is_empty() {
                button {
                    class: "rounded-full p-0.5 hover:bg-gray-100",
                    title: "Xoá",
                    onclick: move |_| query.set(String::new()),
                    Icon { name: I::X, size: 13 }
                }
            }
        }
    }
}

#[component]
fn FriendsList() -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let query = use_signal(String::new);
    let mut friends: Vec<User> = backend.friends().unwrap_or_default();
    let total = friends.len();
    let q = fold(query().trim());
    friends.retain(|u| q.is_empty() || fold(&u.display_name).contains(&q));
    sort_people(&mut friends);
    // Gom theo chữ cái đầu.
    let mut sections: Vec<(char, Vec<User>)> = Vec::new();
    for u in friends {
        let l = index_letter(&u.display_name);
        match sections.last_mut() {
            Some((last, v)) if *last == l => v.push(u),
            _ => sections.push((l, vec![u])),
        }
    }

    rsx! {
        div { class: "mb-3 text-[14px] font-semibold text-gray-800", "Bạn bè ({total})" }
        div { class: "rounded-lg bg-surface shadow-[0_1px_2px_rgba(0,0,0,0.06)]",
            div { class: "flex items-center gap-3 border-b border-line p-4",
                FilterBox { placeholder: "Tìm bạn", query }
            }
            if sections.is_empty() {
                div { class: "px-6 py-12 text-center text-[13px] text-gray-500",
                    if total == 0 { "Bạn chưa có bạn bè nào" } else { "Không tìm thấy bạn bè phù hợp" }
                }
            }
            for (letter, people) in sections {
                div { key: "{letter}", class: "pb-1",
                    div { class: "px-4 pt-3 pb-1 text-[14px] font-semibold text-gray-800", "{letter}" }
                    for u in people {
                        {
                            let backend = backend.clone();
                            let id = u.id.clone();
                            rsx! {
                                div {
                                    key: "{u.id}",
                                    class: "group flex h-[60px] cursor-pointer items-center gap-3 px-4 hover:bg-gray-50",
                                    title: "Nhắn tin với {u.display_name}",
                                    onclick: move |_| ui.chat_with(&backend, &id, ThreadKind::User),
                                    button {
                                        class: "rounded-full",
                                        title: "Xem trang cá nhân",
                                        onclick: {
                                            let id = u.id.clone();
                                            move |e: MouseEvent| {
                                                e.stop_propagation();
                                                ui.open_profile(&id);
                                            }
                                        },
                                        Avatar { name: u.display_name.clone(), url: u.avatar_url.clone(), size: 44 }
                                    }
                                    span { class: "flex-1 truncate text-[15px] text-gray-900", "{u.display_name}" }
                                    button {
                                        class: "flex items-center gap-1 rounded-md px-2 py-1 text-[13px] font-medium text-gray-600 opacity-0 transition group-hover:opacity-100 hover:bg-gray-100",
                                        title: "Xem trang cá nhân",
                                        onclick: {
                                            let id = u.id.clone();
                                            move |e: MouseEvent| {
                                                e.stop_propagation();
                                                ui.open_profile(&id);
                                            }
                                        },
                                        Icon { name: I::User, size: 15 }
                                        "Hồ sơ"
                                    }
                                    span { class: "flex items-center gap-1 rounded-md px-2 py-1 text-[13px] font-medium text-primary opacity-0 transition group-hover:opacity-100",
                                        Icon { name: I::Chat, size: 15 }
                                        "Nhắn tin"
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
fn GroupsList() -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let query = use_signal(String::new);
    let mut groups: Vec<Group> = backend.groups().unwrap_or_default();
    let total = groups.len();
    let q = fold(query().trim());
    groups.retain(|g| q.is_empty() || fold(&g.name).contains(&q));
    groups.sort_by_cached_key(|g| name_sort_key(&g.name));
    let mut dialog = ui.dialog;

    rsx! {
        div { class: "mb-3 text-[14px] font-semibold text-gray-800", "Nhóm ({total})" }
        div { class: "rounded-lg bg-surface shadow-[0_1px_2px_rgba(0,0,0,0.06)]",
            div { class: "flex items-center justify-between gap-3 border-b border-line p-4",
                FilterBox { placeholder: "Tìm nhóm", query }
                button {
                    class: "flex h-8 items-center gap-1.5 rounded-md bg-primary-soft px-3 text-[13px] font-semibold text-primary hover:brightness-95",
                    onclick: move |_| dialog.set(Some(Dialog::CreateGroup)),
                    Icon { name: I::UsersPlus, size: 16 }
                    "Tạo nhóm"
                }
            }
            if groups.is_empty() {
                div { class: "px-6 py-12 text-center text-[13px] text-gray-500",
                    if total == 0 { "Bạn chưa tham gia nhóm nào" } else { "Không tìm thấy nhóm phù hợp" }
                }
            }
            div { class: "py-1",
                for g in groups {
                    {
                        let backend = backend.clone();
                        let id = g.id.clone();
                        rsx! {
                            div {
                                key: "{g.id}",
                                class: "flex h-[64px] cursor-pointer items-center gap-3 px-4 hover:bg-gray-50",
                                onclick: move |_| ui.chat_with(&backend, &id, ThreadKind::Group),
                                Avatar { name: g.name.clone(), url: g.avatar_url.clone(), size: 44, group: true }
                                div { class: "min-w-0 flex-1",
                                    div { class: "truncate text-[15px] text-gray-900", "{g.name}" }
                                    div { class: "flex items-center gap-1 text-[13px] text-gray-500",
                                        Icon { name: I::Users, size: 13 }
                                        "{g.member_count} thành viên"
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
fn RequestsList(requests: Vec<FriendRequest>) -> Element {
    let ui = use_ui();
    let backend = use_backend();
    // Lời mời đã gửi: lấy từ máy chủ, gộp với những lời mời vừa gửi trong phiên.
    let server_sent = use_resource(move || {
        let backend = backend.clone();
        let _ = (ui.sent_requests)();
        async move { backend.sent_friend_requests().await.unwrap_or_default() }
    });
    let mut sent = (ui.sent_requests)();
    if let Some(list) = server_sent.read().as_ref() {
        for u in list {
            if !sent.iter().any(|s| s.id == u.id) {
                sent.push(u.clone());
            }
        }
    }
    rsx! {
        div { class: "mb-3 text-[14px] font-semibold text-gray-800", "Lời mời đã nhận ({requests.len()})" }
        if requests.is_empty() {
            div { class: "flex flex-col items-center gap-2 rounded-lg bg-surface px-6 py-14 text-center text-[13px] text-gray-500 shadow-[0_1px_2px_rgba(0,0,0,0.06)]",
                Icon { name: I::UserCheck, size: 40, class: "text-gray-300" }
                "Không có lời mời kết bạn nào"
            }
        }
        div { class: "grid grid-cols-[repeat(auto-fill,minmax(300px,1fr))] gap-3",
            for r in requests {
                RequestCard { key: "{r.user.id}", req: r }
            }
        }
        div { class: "mt-6 mb-3 text-[14px] font-semibold text-gray-800", "Lời mời đã gửi ({sent.len()})" }
        if sent.is_empty() {
            div { class: "rounded-lg bg-surface px-6 py-8 text-center text-[13px] text-gray-500 shadow-[0_1px_2px_rgba(0,0,0,0.06)]",
                "Chưa có lời mời kết bạn nào đang chờ"
            }
        }
        div { class: "grid grid-cols-[repeat(auto-fill,minmax(300px,1fr))] gap-3", "data-testid": "sent-requests",
            for u in sent {
                SentCard { key: "{u.id}", user: u }
            }
        }
    }
}

/// Một lời mời kết bạn mình đã gửi: "Thu hồi".
#[component]
fn SentCard(user: User) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut busy = use_signal(|| false);
    let undo = {
        let (backend, id) = (backend.clone(), user.id.clone());
        move |_: MouseEvent| {
            if *busy.peek() {
                return;
            }
            busy.set(true);
            let (backend, id) = (backend.clone(), id.clone());
            spawn(async move {
                let res = backend.undo_friend_request(&id).await;
                if let Ok(mut b) = busy.try_write() {
                    *b = false;
                }
                match res {
                    Ok(()) => {
                        let mut sent = ui.sent_requests;
                        sent.write().retain(|u| u.id != id);
                        ui.notice("Đã thu hồi lời mời kết bạn");
                    }
                    Err(e) => ui.toast(format!("Không thu hồi được lời mời: {e}")),
                }
            });
        }
    };
    rsx! {
        div { class: "flex items-center gap-3 rounded-lg bg-surface p-4 shadow-[0_1px_2px_rgba(0,0,0,0.06)]", "data-sent": "{user.id}",
            button {
                class: "rounded-full",
                title: "Xem trang cá nhân",
                onclick: {
                    let id = user.id.clone();
                    move |_| ui.open_profile(&id)
                },
                Avatar { name: user.display_name.clone(), url: user.avatar_url.clone(), size: 44 }
            }
            div { class: "min-w-0 flex-1",
                div { class: "truncate text-[15px] font-semibold text-gray-900", "{user.display_name}" }
                div { class: "text-[12.5px] text-gray-500", "Đang chờ đồng ý" }
            }
            button { class: BTN_SECONDARY, disabled: busy(), onclick: undo,
                if busy() {
                    Icon { name: I::Spinner, size: 16 }
                }
                "Thu hồi"
            }
        }
    }
}

#[component]
fn RequestCard(req: FriendRequest) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut busy = use_signal(|| false);
    let u = req.user.clone();
    let accept = {
        let (backend, id, name) = (backend.clone(), u.id.clone(), u.display_name.clone());
        move |_: MouseEvent| {
            if *busy.peek() {
                return;
            }
            busy.set(true);
            let (backend, id, name) = (backend.clone(), id.clone(), name.clone());
            spawn(async move {
                let res = backend.accept_friend_request(&id).await;
                if let Ok(mut b) = busy.try_write() {
                    *b = false;
                }
                match res {
                    Ok(()) => ui.notice(format!("Bạn và {name} đã trở thành bạn bè")),
                    Err(e) => ui.toast(format!("Không đồng ý được lời mời: {e}")),
                }
            });
        }
    };
    let reject = {
        let (backend, id) = (backend.clone(), u.id.clone());
        move |_: MouseEvent| {
            if *busy.peek() {
                return;
            }
            busy.set(true);
            let (backend, id) = (backend.clone(), id.clone());
            spawn(async move {
                let res = backend.reject_friend_request(&id).await;
                if let Ok(mut b) = busy.try_write() {
                    *b = false;
                }
                match res {
                    Ok(()) => ui.notice("Đã từ chối lời mời kết bạn"),
                    Err(e) => ui.toast(format!("Không từ chối được lời mời: {e}")),
                }
            });
        }
    };

    rsx! {
        div { class: "flex flex-col rounded-lg bg-surface p-4 shadow-[0_1px_2px_rgba(0,0,0,0.06)]",
            div { class: "flex items-center gap-3",
                button {
                    class: "rounded-full",
                    title: "Xem trang cá nhân",
                    onclick: {
                        let id = u.id.clone();
                        move |_| ui.open_profile(&id)
                    },
                    Avatar { name: u.display_name.clone(), url: u.avatar_url.clone(), size: 48 }
                }
                div { class: "min-w-0 flex-1",
                    div { class: "truncate text-[15px] font-semibold text-gray-900", "{u.display_name}" }
                    div { class: "text-[12.5px] text-gray-500", "{list_time(req.received_at)} · Muốn kết bạn" }
                }
            }
            if !req.message.trim().is_empty() {
                div { class: "mt-3 line-clamp-3 rounded-md border border-line bg-gray-50 px-3 py-2 text-[13.5px] leading-snug text-gray-700",
                    "{req.message}"
                }
            }
            div { class: "mt-3 flex gap-2",
                button {
                    class: "{BTN_SECONDARY} flex-1",
                    disabled: busy(),
                    onclick: reject,
                    "Từ chối"
                }
                button { class: "{BTN_PRIMARY} flex-1", disabled: busy(), onclick: accept,
                    if busy() {
                        Icon { name: I::Spinner, size: 16 }
                    }
                    "Đồng ý"
                }
            }
        }
    }
}
