//! Hộp thoại về người & nhóm: "Thêm bạn" (tìm theo SĐT → nhắn tin / kết bạn), "Tạo nhóm",
//! "Thêm thành viên", bộ chọn bạn bè (tìm + đánh dấu), hộp xác nhận dùng chung.

use dioxus::prelude::*;
use shared::model::{FoundUser, ThreadKind, User};

use super::avatar::Avatar;
use super::format::{index_letter, name_sort_key};
use super::state::{use_backend, use_ui};
use crate::icons::{I, Icon};
use crate::util::fold;

/// Zalo: nhóm cần ít nhất 2 thành viên ngoài mình.
pub const MIN_GROUP_MEMBERS: usize = 2;
/// Giới hạn lời nhắn kèm lời mời kết bạn (như Zalo).
const GREETING_MAX: usize = 150;
const PHONE_INPUT_ID: &str = "add-friend-phone";

/// Nút chính / phụ dùng trong các hộp thoại.
pub const BTN_PRIMARY: &str = "flex h-9 items-center justify-center gap-1.5 rounded-md bg-primary px-4 text-[14px] font-semibold text-white hover:bg-primary-dark disabled:cursor-default disabled:opacity-50 disabled:hover:bg-primary";
pub const BTN_SECONDARY: &str = "flex h-9 items-center justify-center gap-1.5 rounded-md bg-gray-100 px-4 text-[14px] font-medium text-gray-800 hover:bg-gray-200 disabled:cursor-default disabled:opacity-60";
pub const BTN_DANGER: &str = "flex h-9 items-center justify-center gap-1.5 rounded-md bg-red-600 px-4 text-[14px] font-semibold text-white hover:bg-red-700 disabled:cursor-default disabled:opacity-60";

/// Sắp xếp người theo tên kiểu danh bạ (không dấu).
pub fn sort_people(v: &mut [User]) {
    v.sort_by_cached_key(|u| name_sort_key(&u.display_name));
}

/// Khung hộp thoại: nền mờ, tiêu đề + nút đóng, Esc để đóng.
#[component]
pub fn Modal(
    title: String,
    #[props(default = 440)] width: u32,
    on_close: EventHandler<()>,
    children: Element,
) -> Element {
    rsx! {
        div {
            class: "fixed inset-0 z-[65] flex items-center justify-center bg-black/40 dark:bg-black/60",
            onclick: move |_| on_close.call(()),
            div {
                class: "flex max-h-[86vh] flex-col overflow-hidden rounded-xl bg-surface shadow-2xl dark:ring-1 dark:ring-white/10",
                style: "width: {width}px",
                role: "dialog",
                aria_label: "{title}",
                onclick: move |e| e.stop_propagation(),
                onkeydown: move |e| {
                    if e.key() == Key::Escape {
                        on_close.call(());
                    }
                },
                div { class: "flex h-12 shrink-0 items-center justify-between border-b border-line pr-2 pl-4",
                    span { class: "text-[16px] font-semibold text-gray-900", "{title}" }
                    button {
                        class: "rounded-md p-1.5 text-gray-500 hover:bg-gray-100",
                        title: "Đóng",
                        onclick: move |_| on_close.call(()),
                        Icon { name: I::X, size: 18 }
                    }
                }
                {children}
            }
        }
    }
}

/// Hộp xác nhận (vd xoá thành viên, rời nhóm).
#[component]
pub fn ConfirmDialog(
    title: String,
    message: String,
    confirm_label: String,
    #[props(default = false)] danger: bool,
    #[props(default = false)] busy: bool,
    on_confirm: EventHandler<()>,
    on_cancel: EventHandler<()>,
) -> Element {
    let close = move |_| {
        if !busy {
            on_cancel.call(());
        }
    };
    rsx! {
        Modal { title: title.clone(), width: 400, on_close: close,
            div { class: "px-5 pt-4 pb-2 text-[14px] leading-relaxed text-gray-700", "{message}" }
            div { class: "flex justify-end gap-2 px-5 pt-3 pb-4",
                button { class: BTN_SECONDARY, disabled: busy, onclick: move |_| on_cancel.call(()), "Huỷ" }
                button {
                    class: if danger { BTN_DANGER } else { BTN_PRIMARY },
                    disabled: busy,
                    autofocus: true,
                    onclick: move |_| on_confirm.call(()),
                    if busy {
                        Icon { name: I::Spinner, size: 16 }
                    }
                    "{confirm_label}"
                }
            }
        }
    }
}

// ------------------------------------------------------------------ Thêm bạn

#[derive(Clone, PartialEq, Debug)]
enum Lookup {
    Idle,
    Searching,
    NotFound(String),
    Found(FoundUser),
    Error(String),
}

/// "Thêm bạn": nhập SĐT → `find_user` → thẻ kết quả (Nhắn tin / Kết bạn kèm lời nhắn).
#[component]
pub fn AddFriendDialog() -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut dialog = ui.dialog;
    let mut phone = use_signal(String::new);
    let mut lookup = use_signal(|| Lookup::Idle);
    let mut composing = use_signal(|| false);
    let mut sending = use_signal(|| false);
    let me = backend
        .own_id()
        .and_then(|id| backend.user(&id))
        .map(|u| u.display_name)
        .unwrap_or_else(|| "…".into());
    let greeting = use_signal(move || format!("Xin chào, mình là {me}. Kết bạn với mình nhé!"));

    let search = {
        let backend = backend.clone();
        move || {
            let q = phone.peek().trim().to_string();
            if q.is_empty() || *lookup.peek() == Lookup::Searching {
                return;
            }
            lookup.set(Lookup::Searching);
            composing.set(false);
            let backend = backend.clone();
            spawn(async move {
                let res = backend.find_user(&q).await;
                lookup.set(match res {
                    Ok(Some(f)) => Lookup::Found(f),
                    Ok(None) => Lookup::NotFound(q),
                    Err(e) => Lookup::Error(e),
                });
            });
        }
    };
    let mut search_key = search.clone();
    let mut search_click = search;

    let send_request = {
        let backend = backend.clone();
        move |_: MouseEvent| {
            let Lookup::Found(f) = lookup.peek().clone() else {
                return;
            };
            if *sending.peek() {
                return;
            }
            sending.set(true);
            let backend = backend.clone();
            let text = greeting.peek().trim().to_string();
            spawn(async move {
                let res = backend.send_friend_request(&f.user.id, &text).await;
                sending.set(false);
                match res {
                    Ok(()) => {
                        composing.set(false);
                        super::profile::remember_sent(ui, &f.user);
                        lookup.set(Lookup::Found(FoundUser {
                            request_sent: true,
                            ..f
                        }));
                        ui.notice("Đã gửi lời mời kết bạn");
                    }
                    Err(e) => ui.toast(format!("Không gửi được lời mời: {e}")),
                }
            });
        }
    };
    let message_user = {
        let backend = backend.clone();
        move |id: String| {
            let backend = backend.clone();
            move |_: MouseEvent| {
                dialog.set(None);
                ui.chat_with(&backend, &id, ThreadKind::User);
            }
        }
    };

    let state = lookup();
    let searching = state == Lookup::Searching;
    let n_greeting = greeting().chars().count();

    rsx! {
        Modal { title: "Thêm bạn", width: 400, on_close: move |_| dialog.set(None),
            div { class: "px-4 pt-4 pb-3",
                div { class: "flex h-10 items-center gap-2 rounded-md border border-line px-3 focus-within:border-primary",
                    Icon { name: I::Phone, size: 16, class: "text-gray-500" }
                    span { class: "text-[14px] font-medium text-gray-600", "+84" }
                    span { class: "h-4 w-px bg-gray-300" }
                    input {
                        id: PHONE_INPUT_ID,
                        r#type: "tel",
                        inputmode: "tel",
                        class: "w-full bg-transparent text-[15px] text-gray-900 outline-none placeholder:text-gray-400",
                        placeholder: "Số điện thoại",
                        autofocus: true,
                        value: "{phone}",
                        oninput: move |e| {
                            phone.set(e.value());
                            if !matches!(*lookup.peek(), Lookup::Idle | Lookup::Searching) {
                                lookup.set(Lookup::Idle);
                            }
                        },
                        onkeydown: move |e| {
                            if e.key() == Key::Enter {
                                e.prevent_default();
                                search_key();
                            }
                        },
                    }
                }
            }
            div { class: "min-h-[180px] px-4 pb-2",
                match state.clone() {
                    Lookup::Idle => rsx! {
                        div { class: "flex flex-col items-center gap-2 px-6 py-8 text-center text-[13px] text-gray-500",
                            Icon { name: I::UserPlus, size: 36, class: "text-gray-300" }
                            "Nhập số điện thoại để tìm bạn trên Zalo"
                        }
                    },
                    Lookup::Searching => rsx! {
                        div { class: "flex items-center justify-center gap-2 py-12 text-[13px] text-gray-500",
                            Icon { name: I::Spinner, size: 18, class: "text-primary" }
                            "Đang tìm…"
                        }
                    },
                    Lookup::NotFound(q) => rsx! {
                        div { class: "flex flex-col items-center gap-2 px-6 py-8 text-center",
                            Icon { name: I::Search, size: 36, class: "text-gray-300" }
                            div { class: "text-[14px] font-medium text-gray-800", "Không tìm thấy người dùng" }
                            div { class: "text-[13px] leading-relaxed text-gray-500",
                                "Số “{q}” chưa đăng ký tài khoản hoặc không cho phép tìm kiếm bằng số điện thoại."
                            }
                        }
                    },
                    Lookup::Error(e) => rsx! {
                        div { class: "flex flex-col items-center gap-2 px-6 py-8 text-center",
                            Icon { name: I::Alert, size: 32, class: "text-red-500" }
                            div { class: "text-[13px] text-gray-600", "{e}" }
                        }
                    },
                    Lookup::Found(f) => rsx! {
                        FoundCard {
                            found: f.clone(),
                            composing,
                            greeting,
                            sending: sending(),
                            n_greeting,
                            on_message: message_user(f.user.id.clone()),
                            on_send: send_request.clone(),
                        }
                    },
                }
            }
            div { class: "flex justify-end gap-2 border-t border-line px-4 py-3",
                button { class: BTN_SECONDARY, onclick: move |_| dialog.set(None), "Huỷ" }
                button {
                    class: BTN_PRIMARY,
                    disabled: phone().trim().is_empty() || searching,
                    onclick: move |_| search_click(),
                    Icon { name: I::Search, size: 16 }
                    "Tìm kiếm"
                }
            }
        }
    }
}

#[component]
fn FoundCard(
    found: FoundUser,
    composing: Signal<bool>,
    greeting: Signal<String>,
    sending: bool,
    n_greeting: usize,
    on_message: EventHandler<MouseEvent>,
    on_send: EventHandler<MouseEvent>,
) -> Element {
    let mut composing = composing;
    let mut greeting = greeting;
    let u = &found.user;
    rsx! {
        div { class: "overflow-hidden rounded-lg border border-line",
            div { class: "h-16 bg-gradient-to-r from-[#0068ff] to-[#5aa2ff] dark:from-[#123a73] dark:to-[#1d4f99]" }
            div { class: "-mt-9 flex flex-col items-center px-4 pb-4",
                div { class: "rounded-full ring-4 ring-surface",
                    Avatar { name: u.display_name.clone(), url: u.avatar_url.clone(), size: 72 }
                }
                div { class: "mt-2 text-[17px] font-semibold text-gray-900", "{u.display_name}" }
                if let Some(p) = &u.phone {
                    div { class: "text-[13px] text-gray-500", "{p}" }
                }
                if found.is_friend {
                    div { class: "mt-2 flex items-center gap-1 rounded-full bg-primary-soft px-2.5 py-0.5 text-[12px] font-medium text-primary",
                        Icon { name: I::UserCheck, size: 13 }
                        "Bạn bè"
                    }
                } else if found.request_sent {
                    div { class: "mt-2 flex items-center gap-1 rounded-full bg-gray-100 px-2.5 py-0.5 text-[12px] font-medium text-gray-600",
                        Icon { name: I::Clock, size: 13 }
                        "Đã gửi lời mời kết bạn"
                    }
                }
                if composing() {
                    div { class: "mt-3 w-full",
                        textarea {
                            class: "scroll-thin h-20 w-full resize-none rounded-md border border-line bg-surface px-3 py-2 text-[14px] leading-5 text-gray-900 outline-none focus:border-primary",
                            maxlength: "{GREETING_MAX}",
                            autofocus: true,
                            value: "{greeting}",
                            oninput: move |e| greeting.set(e.value()),
                        }
                        div { class: "mt-0.5 text-right text-[11.5px] text-gray-400", "{n_greeting}/{GREETING_MAX}" }
                        div { class: "mt-1 flex gap-2",
                            button { class: "{BTN_SECONDARY} flex-1", disabled: sending, onclick: move |_| composing.set(false), "Quay lại" }
                            button {
                                class: "{BTN_PRIMARY} flex-1",
                                disabled: sending || greeting().trim().is_empty(),
                                onclick: move |e| on_send.call(e),
                                if sending {
                                    Icon { name: I::Spinner, size: 16 }
                                }
                                "Gửi lời mời"
                            }
                        }
                    }
                } else {
                    div { class: "mt-3 flex w-full gap-2",
                        button { class: "{BTN_SECONDARY} flex-1", onclick: move |e| on_message.call(e),
                            Icon { name: I::Chat, size: 16 }
                            "Nhắn tin"
                        }
                        if !found.is_friend && !found.request_sent {
                            button { class: "{BTN_PRIMARY} flex-1", onclick: move |_| composing.set(true),
                                Icon { name: I::UserPlus, size: 16 }
                                "Kết bạn"
                            }
                        }
                    }
                }
            }
        }
    }
}

// ------------------------------------------------------------------ chọn bạn bè

/// Danh sách bạn (A–Z) có ô tìm và ô đánh dấu; ai đã chọn hiện thành "chip" phía trên.
#[component]
pub fn FriendPicker(candidates: Vec<User>, picked: Signal<Vec<String>>) -> Element {
    let mut picked = picked;
    let mut query = use_signal(String::new);
    let q = fold(query().trim());
    let mut list: Vec<User> = candidates
        .iter()
        .filter(|u| q.is_empty() || fold(&u.display_name).contains(&q))
        .cloned()
        .collect();
    sort_people(&mut list);
    let chosen: Vec<User> = picked()
        .iter()
        .filter_map(|id| candidates.iter().find(|u| &u.id == id).cloned())
        .collect();
    let mut last_letter = None;

    rsx! {
        div { class: "px-4 pt-3",
            div { class: "flex h-8 items-center gap-2 rounded-full bg-gray-100 px-3 text-gray-500 focus-within:bg-surface focus-within:ring-1 focus-within:ring-primary",
                Icon { name: I::Search, size: 15 }
                input {
                    class: "w-full bg-transparent text-[14px] text-gray-900 outline-none placeholder:text-gray-500",
                    placeholder: "Nhập tên bạn bè",
                    value: "{query}",
                    oninput: move |e| query.set(e.value()),
                }
            }
        }
        if !chosen.is_empty() {
            div { class: "flex flex-wrap gap-1.5 px-4 pt-2.5",
                for u in chosen {
                    {
                        let id = u.id.clone();
                        rsx! {
                            span { key: "{u.id}", class: "flex items-center gap-1 rounded-full bg-primary-soft py-0.5 pr-1 pl-0.5 text-[12.5px] text-primary",
                                Avatar { name: u.display_name.clone(), url: u.avatar_url.clone(), size: 20 }
                                span { class: "max-w-[120px] truncate", "{u.display_name}" }
                                button {
                                    class: "rounded-full p-0.5 hover:bg-primary/15",
                                    title: "Bỏ chọn",
                                    onclick: move |_| picked.write().retain(|x| *x != id),
                                    Icon { name: I::X, size: 12, stroke: 2.5 }
                                }
                            }
                        }
                    }
                }
            }
        }
        div { class: "scroll-thin mt-2 min-h-[220px] flex-1 overflow-y-auto pb-1",
            if list.is_empty() {
                div { class: "px-6 py-10 text-center text-[13px] text-gray-500",
                    if candidates.is_empty() { "Không còn bạn bè nào để chọn" } else { "Không tìm thấy bạn bè phù hợp" }
                }
            }
            for u in list {
                {
                    let letter = index_letter(&u.display_name);
                    let header = (last_letter != Some(letter)).then_some(letter);
                    last_letter = Some(letter);
                    let on = picked.read().contains(&u.id);
                    let id = u.id.clone();
                    rsx! {
                        div { key: "{u.id}",
                        if let Some(l) = header {
                            div { class: "px-4 pt-2 pb-1 text-[12px] font-semibold text-gray-500", "{l}" }
                        }
                        label { class: "flex h-12 cursor-pointer items-center gap-3 px-4 hover:bg-gray-100",
                            input {
                                r#type: "checkbox",
                                class: "h-4 w-4 accent-primary",
                                checked: on,
                                onchange: move |_| {
                                    let mut p = picked.write();
                                    if let Some(i) = p.iter().position(|x| *x == id) {
                                        p.remove(i);
                                    } else {
                                        p.push(id.clone());
                                    }
                                },
                            }
                            Avatar { name: u.display_name.clone(), url: u.avatar_url.clone(), size: 36 }
                            span { class: "truncate text-[14px] text-gray-900", "{u.display_name}" }
                        }
                        }
                    }
                }
            }
        }
    }
}

// ------------------------------------------------------------------ tạo nhóm

#[component]
pub fn CreateGroupDialog() -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut dialog = ui.dialog;
    let mut name = use_signal(String::new);
    let picked = use_signal(Vec::<String>::new);
    let mut busy = use_signal(|| false);
    let friends = backend.friends().unwrap_or_default();
    let n = picked().len();
    let enough = n >= MIN_GROUP_MEMBERS;

    let create = {
        let backend = backend.clone();
        move |_: MouseEvent| {
            if *busy.peek() || picked.peek().len() < MIN_GROUP_MEMBERS {
                return;
            }
            busy.set(true);
            let backend = backend.clone();
            let members = picked.peek().clone();
            let title = Some(name.peek().trim().to_string()).filter(|s| !s.is_empty());
            spawn(async move {
                let res = backend.create_group(title, members).await;
                busy.set(false);
                match res {
                    Ok(id) => {
                        dialog.set(None);
                        ui.chat_with(&backend, &id, ThreadKind::Group);
                        ui.notice("Đã tạo nhóm");
                    }
                    Err(e) => ui.toast(format!("Không tạo được nhóm: {e}")),
                }
            });
        }
    };

    rsx! {
        Modal { title: "Tạo nhóm", width: 480, on_close: move |_| if !busy() { dialog.set(None) },
            div { class: "flex items-center gap-3 border-b border-line px-4 py-3",
                span { class: "flex h-11 w-11 shrink-0 items-center justify-center rounded-full bg-primary-soft text-primary",
                    Icon { name: I::Users, size: 20 }
                }
                input {
                    class: "h-10 flex-1 border-b border-line bg-transparent text-[15px] text-gray-900 outline-none placeholder:text-gray-400 focus:border-primary",
                    placeholder: "Nhập tên nhóm (không bắt buộc)",
                    maxlength: "100",
                    autofocus: true,
                    value: "{name}",
                    oninput: move |e| name.set(e.value()),
                }
            }
            div { class: "flex min-h-0 flex-1 flex-col",
                div { class: "px-4 pt-3 text-[13px] font-semibold text-gray-800", "Thêm bạn vào nhóm" }
                FriendPicker { candidates: friends, picked }
            }
            div { class: "flex items-center justify-between gap-3 border-t border-line px-4 py-3",
                span {
                    class: if enough { "text-[12.5px] text-gray-500" } else { "text-[12.5px] text-amber-700 dark:text-amber-300" },
                    if enough {
                        "Đã chọn {n} người"
                    } else {
                        "Chọn ít nhất {MIN_GROUP_MEMBERS} người bạn (nhóm cần tối thiểu 3 người, tính cả bạn)"
                    }
                }
                div { class: "flex shrink-0 gap-2",
                    button { class: BTN_SECONDARY, disabled: busy(), onclick: move |_| dialog.set(None), "Huỷ" }
                    button { class: BTN_PRIMARY, disabled: !enough || busy(), onclick: create,
                        if busy() {
                            Icon { name: I::Spinner, size: 16 }
                        }
                        "Tạo nhóm"
                    }
                }
            }
        }
    }
}

// ------------------------------------------------------------------ thêm thành viên

/// Chọn bạn bè chưa ở trong nhóm `group_id` để thêm vào.
#[component]
pub fn AddMembersDialog(group_id: String, open: Signal<bool>) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut open = open;
    let picked = use_signal(Vec::<String>::new);
    let mut busy = use_signal(|| false);
    let members = backend
        .group(&group_id)
        .map(|g| g.member_ids)
        .unwrap_or_default();
    let candidates: Vec<User> = backend
        .friends()
        .unwrap_or_default()
        .into_iter()
        .filter(|u| !members.contains(&u.id))
        .collect();
    let n = picked().len();

    let add = {
        let backend = backend.clone();
        move |_: MouseEvent| {
            if *busy.peek() || picked.peek().is_empty() {
                return;
            }
            busy.set(true);
            let (backend, id) = (backend.clone(), group_id.clone());
            let ids = picked.peek().clone();
            spawn(async move {
                let res = backend.add_group_members(&id, ids).await;
                busy.set(false);
                match res {
                    Ok(()) => {
                        open.set(false);
                        ui.notice("Đã thêm thành viên");
                    }
                    Err(e) => ui.toast(format!("Không thêm được thành viên: {e}")),
                }
            });
        }
    };

    rsx! {
        Modal { title: "Thêm thành viên", width: 440, on_close: move |_| if !busy() { open.set(false) },
            div { class: "flex min-h-0 flex-1 flex-col",
                FriendPicker { candidates, picked }
            }
            div { class: "flex items-center justify-between gap-3 border-t border-line px-4 py-3",
                span { class: "text-[12.5px] text-gray-500",
                    if n == 0 { "Chọn bạn bè để thêm vào nhóm" } else { "Đã chọn {n} người" }
                }
                div { class: "flex gap-2",
                    button { class: BTN_SECONDARY, disabled: busy(), onclick: move |_| open.set(false), "Huỷ" }
                    button { class: BTN_PRIMARY, disabled: n == 0 || busy(), onclick: add,
                        if busy() {
                            Icon { name: I::Spinner, size: 16 }
                        }
                        "Thêm"
                    }
                }
            }
        }
    }
}
