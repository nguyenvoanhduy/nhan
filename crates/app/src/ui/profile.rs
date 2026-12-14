//! Trang cá nhân: của người khác (tên gợi nhớ, thông tin, nhóm chung, nhắn tin, kết bạn, huỷ kết
//! bạn, chặn / bỏ chặn) và "Hồ sơ của tôi" (sửa tên, ngày sinh, giới tính, giới thiệu, ảnh đại
//! diện). Mở qua `Ui::open_profile` (hộp thoại `Dialog::Profile`).

use dioxus::prelude::*;
use shared::model::{Gender, ThreadKind, UserProfile};

use super::avatar::Avatar;
use super::format::{dob_label, last_seen};
use super::media::{open_picker, read_avatar, reset_picker};
use super::people::{BTN_PRIMARY, BTN_SECONDARY, ConfirmDialog, Modal};
use super::state::{use_backend, use_ui};
use crate::icons::{I, Icon};

const ALIAS_MAX: usize = 50;
const NAME_MAX: usize = 50;
const BIO_MAX: usize = 150;
const GREETING_MAX: usize = 150;
const MY_AVATAR_INPUT: &str = "my-avatar-input";

fn gender_label(g: Gender) -> &'static str {
    match g {
        Gender::Male => "Nam",
        Gender::Female => "Nữ",
        Gender::Unknown => "Không tiết lộ",
    }
}

/// Hộp thoại trang cá nhân: của mình → `MyProfileDialog`, người khác → `ProfileDialog`.
#[component]
pub fn ProfileHost(user_id: String) -> Element {
    let backend = use_backend();
    if backend.own_id().as_deref() == Some(user_id.as_str()) {
        rsx! { MyProfileDialog {} }
    } else {
        rsx! { ProfileDialog { key: "{user_id}", user_id } }
    }
}

/// Ảnh bìa + ảnh đại diện + tên (phần đầu dùng chung).
#[component]
fn ProfileHead(
    name: String,
    avatar: Option<String>,
    cover: Option<String>,
    #[props(default)] avatar_action: Option<Element>,
) -> Element {
    rsx! {
        div { class: "relative h-[132px] shrink-0 bg-gradient-to-r from-[#0068ff] to-[#5aa2ff] dark:from-[#123a73] dark:to-[#1d4f99]",
            if let Some(c) = cover {
                img { class: "h-full w-full object-cover", src: "{c}", alt: "Ảnh bìa" }
            }
        }
        div { class: "-mt-11 flex flex-col items-center px-5",
            div { class: "relative rounded-full ring-4 ring-surface",
                Avatar { name: name.clone(), url: avatar, size: 84 }
                {avatar_action}
            }
        }
    }
}

/// Một dòng thông tin (biểu tượng, nhãn, giá trị).
#[component]
fn InfoRow(icon: I, label: String, value: String) -> Element {
    rsx! {
        div { class: "flex items-start gap-3 py-1.5 text-[14px]",
            Icon { name: icon, size: 16, class: "mt-0.5 shrink-0 text-gray-500" }
            span { class: "w-24 shrink-0 text-gray-500", "{label}" }
            span { class: "min-w-0 flex-1 whitespace-pre-wrap break-words text-gray-900", "{value}" }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Confirm {
    Unfriend,
    Block,
    Unblock,
    /// Thu hồi lời mời kết bạn đã gửi.
    Undo,
}

/// Ghi nhớ lời mời kết bạn vừa gửi (Danh bạ › "Lời mời đã gửi"; chỉ trong phiên).
pub fn remember_sent(ui: super::state::Ui, user: &shared::model::User) {
    let mut sent = ui.sent_requests;
    let mut v = sent.write();
    if !v.iter().any(|u| u.id == user.id) {
        v.insert(0, user.clone());
    }
}

/// Trang cá nhân của người khác.
#[component]
fn ProfileDialog(user_id: String) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut dialog = ui.dialog;
    let mut profile = use_signal(|| None::<Result<UserProfile, String>>);
    let mut reload = use_signal(|| 0u32);
    let mut editing_alias = use_signal(|| false);
    let mut alias_draft = use_signal(String::new);
    let mut composing = use_signal(|| false);
    let mut busy = use_signal(|| false);
    let mut confirm = use_signal(|| None::<Confirm>);
    let me_name = backend
        .own_id()
        .and_then(|id| backend.user(&id))
        .map(|u| u.display_name)
        .unwrap_or_default();
    let mut greeting =
        use_signal(move || format!("Xin chào, mình là {me_name}. Kết bạn với mình nhé!"));

    use_effect({
        let (backend, id) = (backend.clone(), user_id.clone());
        move || {
            let _ = reload();
            let (backend, id) = (backend.clone(), id.clone());
            spawn(async move {
                let res = backend.user_profile(&id).await;
                profile.set(Some(res));
            });
        }
    });

    let p = match profile() {
        None => {
            return rsx! {
                Modal { title: "Thông tin tài khoản", width: 400, on_close: move |_| dialog.set(None),
                    div { class: "flex h-64 items-center justify-center gap-2 text-[13px] text-gray-500",
                        Icon { name: I::Spinner, size: 18, class: "text-primary" }
                        "Đang tải trang cá nhân…"
                    }
                }
            };
        }
        Some(Err(e)) => {
            return rsx! {
                Modal { title: "Thông tin tài khoản", width: 400, on_close: move |_| dialog.set(None),
                    div { class: "flex flex-col items-center gap-3 px-6 py-12 text-center",
                        Icon { name: I::Alert, size: 32, class: "text-red-500" }
                        div { class: "text-[13.5px] text-gray-600", "Không tải được trang cá nhân: {e}" }
                        button { class: BTN_SECONDARY, onclick: move |_| *reload.write() += 1, "Thử lại" }
                    }
                }
            };
        }
        Some(Ok(p)) => p,
    };

    let u = p.user.clone();
    let shown_name = p
        .alias
        .clone()
        .filter(|a| !a.trim().is_empty())
        .unwrap_or_else(|| u.display_name.clone());
    let has_alias = shown_name != u.display_name;
    let groups: Vec<_> = p
        .mutual_group_ids
        .iter()
        .filter_map(|id| backend.group(id))
        .collect();

    // Chạy một thao tác mạng rồi tải lại trang cá nhân.
    let act = {
        let backend = backend.clone();
        let id = u.id.clone();
        move |c: Confirm| {
            busy.set(true);
            let (backend, id) = (backend.clone(), id.clone());
            spawn(async move {
                let res = match c {
                    Confirm::Unfriend => backend.remove_friend(&id).await,
                    Confirm::Block => backend.set_blocked(&id, true).await,
                    Confirm::Unblock => backend.set_blocked(&id, false).await,
                    Confirm::Undo => backend.undo_friend_request(&id).await,
                };
                busy.set(false);
                confirm.set(None);
                match res {
                    Ok(()) => {
                        ui.notice(match c {
                            Confirm::Unfriend => "Đã huỷ kết bạn",
                            Confirm::Block => "Đã chặn tin nhắn",
                            Confirm::Unblock => "Đã bỏ chặn",
                            Confirm::Undo => "Đã thu hồi lời mời kết bạn",
                        });
                        if c == Confirm::Undo {
                            let mut sent = ui.sent_requests;
                            sent.write().retain(|u| u.id != id);
                        }
                        *reload.write() += 1;
                    }
                    Err(e) => ui.toast(format!("Không thực hiện được: {e}")),
                }
            });
        }
    };
    let save_alias = {
        let (backend, id) = (backend.clone(), u.id.clone());
        move || {
            if *busy.peek() {
                return;
            }
            let next = alias_draft.peek().trim().to_string();
            busy.set(true);
            let (backend, id) = (backend.clone(), id.clone());
            spawn(async move {
                let alias = (!next.is_empty()).then_some(next);
                let cleared = alias.is_none();
                let res = backend.set_alias(&id, alias).await;
                busy.set(false);
                match res {
                    Ok(()) => {
                        editing_alias.set(false);
                        ui.notice(if cleared {
                            "Đã xoá tên gợi nhớ"
                        } else {
                            "Đã đặt tên gợi nhớ"
                        });
                        *reload.write() += 1;
                    }
                    Err(e) => ui.toast(format!("Không đổi được tên gợi nhớ: {e}")),
                }
            });
        }
    };
    let mut save_alias_key = save_alias.clone();
    let mut save_alias_click = save_alias;
    let send_request = {
        let (backend, id, sent_user) = (backend.clone(), u.id.clone(), u.clone());
        move |_: MouseEvent| {
            if *busy.peek() {
                return;
            }
            busy.set(true);
            let (backend, id, sent_user) = (backend.clone(), id.clone(), sent_user.clone());
            let text = greeting.peek().trim().to_string();
            spawn(async move {
                let res = backend.send_friend_request(&id, &text).await;
                busy.set(false);
                match res {
                    Ok(()) => {
                        composing.set(false);
                        ui.notice("Đã gửi lời mời kết bạn");
                        remember_sent(ui, &sent_user);
                        *reload.write() += 1;
                    }
                    Err(e) => ui.toast(format!("Không gửi được lời mời: {e}")),
                }
            });
        }
    };
    let message = {
        let (backend, id) = (backend.clone(), u.id.clone());
        move |_: MouseEvent| {
            dialog.set(None);
            ui.chat_with(&backend, &id, ThreadKind::User);
        }
    };
    let mut act_confirm = act.clone();
    let mut act_unblock = act.clone();
    let mut act_undo = act.clone();
    let blocked = p.is_blocked;

    rsx! {
        Modal { title: "Thông tin tài khoản", width: 400, on_close: move |_| dialog.set(None),
            div { class: "scroll-thin min-h-0 flex-1 overflow-y-auto pb-2", "data-profile": "{u.id}",
                ProfileHead { name: shown_name.clone(), avatar: u.avatar_url.clone(), cover: p.cover_url.clone() }
                div { class: "flex flex-col items-center px-5 pt-2",
                    if editing_alias() {
                        div { class: "flex w-full items-center gap-1.5",
                            input {
                                class: "h-9 min-w-0 flex-1 rounded-md border border-primary bg-surface px-2.5 text-center text-[15px] text-gray-900 outline-none",
                                placeholder: "Tên gợi nhớ (để trống để xoá)",
                                aria_label: "Tên gợi nhớ",
                                maxlength: "{ALIAS_MAX}",
                                autofocus: true,
                                disabled: busy(),
                                value: "{alias_draft}",
                                oninput: move |e| alias_draft.set(e.value()),
                                onkeydown: move |e| match e.key() {
                                    Key::Enter => save_alias_key(),
                                    Key::Escape => editing_alias.set(false),
                                    _ => {}
                                },
                            }
                            button {
                                class: "rounded-md p-1.5 text-primary hover:bg-primary-soft",
                                title: "Lưu",
                                disabled: busy(),
                                onclick: move |_| save_alias_click(),
                                Icon { name: if busy() { I::Spinner } else { I::Check }, size: 18 }
                            }
                            button {
                                class: "rounded-md p-1.5 text-gray-500 hover:bg-gray-100",
                                title: "Huỷ",
                                onclick: move |_| editing_alias.set(false),
                                Icon { name: I::X, size: 18 }
                            }
                        }
                    } else {
                        div { class: "flex max-w-full items-center gap-1",
                            class: if u.is_friend { "pl-7" },
                            span { class: "truncate text-[18px] font-semibold text-gray-900", "{shown_name}" }
                            if u.is_friend {
                                button {
                                    class: "shrink-0 rounded-full p-1.5 text-gray-500 hover:bg-gray-100 hover:text-primary",
                                    title: "Đặt tên gợi nhớ",
                                    onclick: {
                                        let current = p.alias.clone().unwrap_or_default();
                                        move |_| {
                                            alias_draft.set(current.clone());
                                            editing_alias.set(true);
                                        }
                                    },
                                    Icon { name: I::Pencil, size: 15 }
                                }
                            }
                        }
                        if has_alias {
                            div { class: "text-[12.5px] text-gray-500", "Tên Zalo: {u.display_name}" }
                        }
                    }
                    div { class: "mt-1.5 flex flex-wrap items-center justify-center gap-1.5",
                        if u.is_friend {
                            span { class: "flex items-center gap-1 rounded-full bg-primary-soft px-2.5 py-0.5 text-[12px] font-medium text-primary",
                                Icon { name: I::UserCheck, size: 13 }
                                "Bạn bè"
                            }
                        } else if p.request_sent {
                            span { class: "flex items-center gap-1 rounded-full bg-gray-100 px-2.5 py-0.5 text-[12px] font-medium text-gray-600",
                                Icon { name: I::Clock, size: 13 }
                                "Đã gửi lời mời kết bạn"
                            }
                        }
                        if blocked {
                            span { class: "flex items-center gap-1 rounded-full bg-red-50 px-2.5 py-0.5 text-[12px] font-medium text-red-600 dark:text-red-300",
                                Icon { name: I::Ban, size: 13 }
                                "Đã chặn"
                            }
                        }
                    }
                    if composing() {
                        div { class: "mt-3 w-full",
                            textarea {
                                class: "scroll-thin h-20 w-full resize-none rounded-md border border-line bg-surface px-3 py-2 text-[14px] leading-5 text-gray-900 outline-none focus:border-primary",
                                aria_label: "Lời nhắn kèm lời mời",
                                maxlength: "{GREETING_MAX}",
                                autofocus: true,
                                value: "{greeting}",
                                oninput: move |e| greeting.set(e.value()),
                            }
                            div { class: "mt-1 flex gap-2",
                                button { class: "{BTN_SECONDARY} flex-1", disabled: busy(), onclick: move |_| composing.set(false), "Quay lại" }
                                button {
                                    class: "{BTN_PRIMARY} flex-1",
                                    disabled: busy() || greeting().trim().is_empty(),
                                    onclick: send_request,
                                    if busy() {
                                        Icon { name: I::Spinner, size: 16 }
                                    }
                                    "Gửi lời mời"
                                }
                            }
                        }
                    } else {
                        div { class: "mt-3 flex w-full gap-2",
                            if !u.is_friend && !p.request_sent {
                                button { class: "{BTN_SECONDARY} flex-1", onclick: move |_| composing.set(true),
                                    Icon { name: I::UserPlus, size: 16 }
                                    "Kết bạn"
                                }
                            }
                            button { class: "{BTN_PRIMARY} flex-1", onclick: message,
                                Icon { name: I::Chat, size: 16 }
                                "Nhắn tin"
                            }
                        }
                    }
                }
                div { class: "mx-5 mt-4 border-t border-line pt-2",
                    div { class: "pb-1 text-[14px] font-semibold text-gray-800", "Thông tin cá nhân" }
                    if let Some(b) = p.bio.clone().filter(|b| !b.trim().is_empty()) {
                        InfoRow { icon: I::Info, label: "Giới thiệu", value: b }
                    }
                    InfoRow { icon: I::User, label: "Giới tính", value: gender_label(p.gender).to_string() }
                    InfoRow {
                        icon: I::Calendar,
                        label: "Ngày sinh",
                        value: p.dob.as_deref().map(dob_label).unwrap_or_else(|| "Không công khai".into()),
                    }
                    if let Some(ph) = u.phone.clone() {
                        InfoRow { icon: I::Phone, label: "Điện thoại", value: ph }
                    }
                    if let Some(t) = p.last_online {
                        InfoRow { icon: I::Clock, label: "Hoạt động", value: last_seen(t) }
                    }
                }
                if !groups.is_empty() {
                    div { class: "mx-5 mt-2 border-t border-line pt-2",
                        div { class: "pb-1 text-[14px] font-semibold text-gray-800", "Nhóm chung ({groups.len()})" }
                        for g in groups {
                            {
                                let backend = backend.clone();
                                let gid = g.id.clone();
                                rsx! {
                                    button {
                                        key: "{g.id}",
                                        class: "-mx-1.5 flex w-[calc(100%+12px)] items-center gap-2.5 rounded-md px-1.5 py-1.5 text-left hover:bg-gray-100",
                                        title: "Mở hội thoại nhóm",
                                        onclick: move |_| {
                                            dialog.set(None);
                                            ui.chat_with(&backend, &gid, ThreadKind::Group);
                                        },
                                        Avatar { name: g.name.clone(), url: g.avatar_url.clone(), size: 32, group: true }
                                        span { class: "min-w-0 flex-1 truncate text-[14px] text-gray-900", "{g.name}" }
                                        span { class: "shrink-0 text-[12px] text-gray-500", "{g.member_count} thành viên" }
                                    }
                                }
                            }
                        }
                    }
                }
                div { class: "mx-5 mt-2 flex flex-col border-t border-line pt-2",
                    if blocked {
                        button {
                            class: "-mx-1.5 flex items-center gap-2.5 rounded-md px-1.5 py-2 text-left text-[14px] text-gray-800 hover:bg-gray-100",
                            disabled: busy(),
                            onclick: move |_| act_unblock(Confirm::Unblock),
                            Icon { name: I::Ban, size: 17 }
                            "Bỏ chặn tin nhắn"
                        }
                    } else {
                        button {
                            class: "-mx-1.5 flex items-center gap-2.5 rounded-md px-1.5 py-2 text-left text-[14px] text-gray-800 hover:bg-gray-100",
                            onclick: move |_| confirm.set(Some(Confirm::Block)),
                            Icon { name: I::Ban, size: 17 }
                            "Chặn tin nhắn"
                        }
                    }
                    if !u.is_friend && p.request_sent {
                        button {
                            class: "-mx-1.5 flex items-center gap-2.5 rounded-md px-1.5 py-2 text-left text-[14px] text-gray-800 hover:bg-gray-100",
                            "data-testid": "undo-request",
                            disabled: busy(),
                            onclick: move |_| act_undo(Confirm::Undo),
                            Icon { name: I::Undo, size: 17 }
                            "Thu hồi lời mời kết bạn"
                        }
                    }
                    if u.is_friend {
                        button {
                            class: "-mx-1.5 flex items-center gap-2.5 rounded-md px-1.5 py-2 text-left text-[14px] text-red-600 hover:bg-red-50",
                            onclick: move |_| confirm.set(Some(Confirm::Unfriend)),
                            Icon { name: I::UserX, size: 17 }
                            "Huỷ kết bạn"
                        }
                    }
                }
            }
        }
        if let Some(c) = confirm() {
            ConfirmDialog {
                title: match c {
                    Confirm::Unfriend => "Huỷ kết bạn",
                    _ => "Chặn tin nhắn",
                }.to_string(),
                message: match c {
                    Confirm::Unfriend => format!("Huỷ kết bạn với {shown_name}? Hai bạn vẫn nhắn tin được nếu cài đặt riêng tư cho phép."),
                    _ => format!("Chặn tin nhắn từ {shown_name}? Người này sẽ không nhắn tin hay gọi cho bạn được. Bạn có thể bỏ chặn bất cứ lúc nào."),
                },
                confirm_label: match c {
                    Confirm::Unfriend => "Huỷ kết bạn",
                    _ => "Chặn",
                }.to_string(),
                danger: true,
                busy: busy(),
                on_confirm: move |_| act_confirm(c),
                on_cancel: move |_| confirm.set(None),
            }
        }
    }
}

/// "Hồ sơ của tôi": xem, sửa thông tin, đổi ảnh đại diện.
#[component]
fn MyProfileDialog() -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut dialog = ui.dialog;
    let mut profile = use_signal(|| None::<Result<UserProfile, String>>);
    let mut reload = use_signal(|| 0u32);
    let mut editing = use_signal(|| false);
    let mut busy = use_signal(|| false);
    let mut uploading = use_signal(|| false);
    let mut name = use_signal(String::new);
    let mut dob = use_signal(String::new);
    let mut gender = use_signal(|| Gender::Unknown);
    let mut bio = use_signal(String::new);
    let own = backend.own_id().unwrap_or_default();

    use_effect({
        let (backend, id) = (backend.clone(), own.clone());
        move || {
            let _ = reload();
            let (backend, id) = (backend.clone(), id.clone());
            spawn(async move {
                profile.set(Some(backend.user_profile(&id).await));
            });
        }
    });

    let on_pick_avatar = {
        let backend = backend.clone();
        move |e: FormEvent| {
            let files = e.files();
            let backend = backend.clone();
            spawn(async move {
                reset_picker(MY_AVATAR_INPUT);
                let image = match read_avatar(files).await {
                    Ok(i) => i,
                    Err(e) => {
                        ui.toast(e);
                        return;
                    }
                };
                uploading.set(true);
                let res = backend.change_my_avatar(image).await;
                uploading.set(false);
                match res {
                    Ok(()) => {
                        ui.notice("Đã đổi ảnh đại diện");
                        *reload.write() += 1;
                    }
                    Err(e) => ui.toast(format!("Không đổi được ảnh đại diện: {e}")),
                }
            });
        }
    };
    let save = {
        let backend = backend.clone();
        move |_: MouseEvent| {
            if *busy.peek() {
                return;
            }
            busy.set(true);
            let backend = backend.clone();
            let (n, d, g, b) = (
                name.peek().trim().to_string(),
                Some(dob.peek().trim().to_string()).filter(|d| !d.is_empty()),
                *gender.peek(),
                Some(bio.peek().trim().to_string()).filter(|b| !b.is_empty()),
            );
            spawn(async move {
                let res = backend.update_my_profile(n, d, g, b).await;
                busy.set(false);
                match res {
                    Ok(()) => {
                        editing.set(false);
                        ui.notice("Đã cập nhật thông tin cá nhân");
                        *reload.write() += 1;
                    }
                    Err(e) => ui.toast(format!("Không cập nhật được: {e}")),
                }
            });
        }
    };

    let p = match profile() {
        None => {
            return rsx! {
                Modal { title: "Hồ sơ của tôi", width: 400, on_close: move |_| dialog.set(None),
                    div { class: "flex h-64 items-center justify-center gap-2 text-[13px] text-gray-500",
                        Icon { name: I::Spinner, size: 18, class: "text-primary" }
                        "Đang tải…"
                    }
                }
            };
        }
        Some(Err(e)) => {
            return rsx! {
                Modal { title: "Hồ sơ của tôi", width: 400, on_close: move |_| dialog.set(None),
                    div { class: "flex flex-col items-center gap-3 px-6 py-12 text-center",
                        Icon { name: I::Alert, size: 32, class: "text-red-500" }
                        div { class: "text-[13.5px] text-gray-600", "Không tải được hồ sơ: {e}" }
                        button { class: BTN_SECONDARY, onclick: move |_| *reload.write() += 1, "Thử lại" }
                    }
                }
            };
        }
        Some(Ok(p)) => p,
    };
    let u = p.user.clone();
    let start_edit = {
        let p = p.clone();
        move |_: MouseEvent| {
            name.set(p.user.display_name.clone());
            dob.set(p.dob.clone().unwrap_or_default());
            gender.set(p.gender);
            bio.set(p.bio.clone().unwrap_or_default());
            editing.set(true);
        }
    };
    let camera = rsx! {
        button {
            class: "absolute right-0 bottom-0 flex h-8 w-8 items-center justify-center rounded-full border-2 border-surface bg-gray-100 text-gray-700 hover:bg-gray-200",
            title: "Đổi ảnh đại diện",
            disabled: uploading(),
            onclick: move |_| open_picker(MY_AVATAR_INPUT),
            Icon { name: if uploading() { I::Spinner } else { I::Camera }, size: 15 }
        }
        input {
            id: MY_AVATAR_INPUT,
            r#type: "file",
            class: "hidden",
            accept: "image/jpeg,image/png",
            onchange: on_pick_avatar,
        }
    };
    let input = "h-9 w-full rounded-md border border-line bg-surface px-3 text-[14px] text-gray-900 outline-none focus:border-primary";
    let field = "mb-3 block text-[13px] font-medium text-gray-700";

    let title = if editing() {
        "Cập nhật thông tin cá nhân"
    } else {
        "Hồ sơ của tôi"
    };
    rsx! {
        Modal {
            title: title.to_string(),
            width: 400,
            on_close: move |_| if !busy() { dialog.set(None) },
            if editing() {
                div { class: "scroll-thin min-h-0 flex-1 overflow-y-auto px-5 pt-4 pb-1",
                    label { class: field,
                        "Tên hiển thị"
                        input {
                            class: "mt-1 {input}",
                            maxlength: "{NAME_MAX}",
                            autofocus: true,
                            value: "{name}",
                            oninput: move |e| name.set(e.value()),
                        }
                    }
                    div { class: field,
                        "Giới tính"
                        div { class: "mt-1.5 flex gap-5", role: "radiogroup",
                            for g in [Gender::Male, Gender::Female, Gender::Unknown] {
                                label { key: "{g:?}", class: "flex cursor-pointer items-center gap-1.5 text-[14px] font-normal text-gray-800",
                                    input {
                                        r#type: "radio",
                                        name: "my-gender",
                                        class: "h-4 w-4 accent-primary",
                                        checked: gender() == g,
                                        onchange: move |_| gender.set(g),
                                    }
                                    "{gender_label(g)}"
                                }
                            }
                        }
                    }
                    label { class: field,
                        "Ngày sinh"
                        input {
                            r#type: "date",
                            class: "mt-1 {input}",
                            value: "{dob}",
                            oninput: move |e| dob.set(e.value()),
                        }
                    }
                    label { class: field,
                        "Giới thiệu bản thân"
                        textarea {
                            class: "scroll-thin mt-1 h-20 w-full resize-none rounded-md border border-line bg-surface px-3 py-2 text-[14px] font-normal leading-5 text-gray-900 outline-none focus:border-primary",
                            maxlength: "{BIO_MAX}",
                            value: "{bio}",
                            oninput: move |e| bio.set(e.value()),
                        }
                        span { class: "block text-right text-[11.5px] font-normal text-gray-400", "{bio().chars().count()}/{BIO_MAX}" }
                    }
                }
                div { class: "flex justify-end gap-2 border-t border-line px-5 py-3",
                    button { class: BTN_SECONDARY, disabled: busy(), onclick: move |_| editing.set(false), "Huỷ" }
                    button { class: BTN_PRIMARY, disabled: busy() || name().trim().is_empty(), onclick: save,
                        if busy() {
                            Icon { name: I::Spinner, size: 16 }
                        }
                        "Cập nhật"
                    }
                }
            } else {
                div { class: "scroll-thin min-h-0 flex-1 overflow-y-auto pb-2", "data-profile": "me",
                    ProfileHead { name: u.display_name.clone(), avatar: u.avatar_url.clone(), cover: p.cover_url.clone(), avatar_action: camera }
                    div { class: "mt-2 text-center text-[18px] font-semibold text-gray-900", "{u.display_name}" }
                    div { class: "mx-5 mt-4 border-t border-line pt-2",
                        div { class: "pb-1 text-[14px] font-semibold text-gray-800", "Thông tin cá nhân" }
                        if let Some(b) = p.bio.clone().filter(|b| !b.trim().is_empty()) {
                            InfoRow { icon: I::Info, label: "Giới thiệu", value: b }
                        }
                        InfoRow { icon: I::User, label: "Giới tính", value: gender_label(p.gender).to_string() }
                        InfoRow {
                            icon: I::Calendar,
                            label: "Ngày sinh",
                            value: p.dob.as_deref().map(dob_label).unwrap_or_else(|| "Chưa đặt".into()),
                        }
                        if let Some(ph) = u.phone.clone() {
                            InfoRow { icon: I::Phone, label: "Điện thoại", value: ph }
                        }
                        div { class: "mt-1 text-[12px] leading-snug text-gray-500",
                            "Chỉ bạn bè có lưu số của bạn mới xem được số điện thoại này."
                        }
                    }
                }
                div { class: "flex justify-end gap-2 border-t border-line px-5 py-3",
                    button { class: BTN_SECONDARY, onclick: move |_| dialog.set(None), "Đóng" }
                    button { class: BTN_PRIMARY, onclick: start_edit,
                        Icon { name: I::Pencil, size: 15 }
                        "Cập nhật"
                    }
                }
            }
        }
    }
}
