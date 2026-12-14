//! Nav rail bên trái: ảnh đại diện, chuyển trang (Tin nhắn / Danh bạ / Cài đặt), menu tài khoản +
//! hộp thoại đăng xuất.

use dioxus::prelude::*;

use super::avatar::Avatar;
use super::state::{View, use_backend, use_ui};
use crate::icons::{I, Icon};

#[component]
pub fn NavRail() -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut view = ui.view;
    let mut menu = use_signal(|| false);
    let mut confirm = use_signal(|| false);
    let me = backend.own_id().and_then(|id| backend.user(&id));
    let name = me
        .as_ref()
        .map(|u| u.display_name.clone())
        .unwrap_or_else(|| "Tôi".into());
    let avatar = me.as_ref().and_then(|u| u.avatar_url.clone());

    // Lời mời kết bạn chưa xử lý (đọc lại khi danh bạ đổi).
    let _ = (ui.conv_rev)();
    let hidden = (ui.hidden_requests)();
    let requests = backend
        .friend_requests()
        .iter()
        .filter(|r| !hidden.contains(&r.user.id))
        .count();
    let current = view();
    let item = "relative flex h-12 w-12 items-center justify-center rounded-lg text-white/90 transition hover:bg-white/15";
    let active = |v: View| {
        if current == v {
            "bg-white/20 text-white"
        } else {
            ""
        }
    };
    rsx! {
        nav { class: "relative z-30 flex w-16 shrink-0 flex-col items-center gap-2 bg-primary py-4 dark:bg-[#123a73]",
            button {
                class: "mb-4 rounded-full ring-2 ring-white/60 transition hover:ring-white",
                title: "{name}",
                onclick: move |_| menu.toggle(),
                Avatar { name: name.clone(), url: avatar.clone(), size: 44 }
            }
            button {
                class: "{item} {active(View::Chat)}",
                title: "Tin nhắn",
                onclick: move |_| view.set(View::Chat),
                Icon { name: I::Chat, size: 26 }
            }
            button {
                class: "{item} {active(View::Contacts)}",
                title: "Danh bạ",
                onclick: move |_| view.set(View::Contacts),
                Icon { name: I::Contacts, size: 26 }
                if requests > 0 {
                    span { class: "absolute top-1 right-1 min-w-[18px] rounded-full bg-[#fa3e3e] px-1 text-center text-[11px] font-semibold leading-[18px] text-white ring-2 ring-primary dark:ring-[#123a73]",
                        if requests > 9 { "9+" } else { "{requests}" }
                    }
                }
            }
            div { class: "flex-1" }
            button {
                class: "{item} {active(View::Settings)}",
                title: "Cài đặt",
                onclick: move |_| view.set(View::Settings),
                Icon { name: I::Settings, size: 26 }
            }

            if menu() {
                div { class: "fixed inset-0 z-40", onclick: move |_| menu.set(false) }
                div { class: "absolute bottom-4 left-[68px] z-50 w-64 overflow-hidden rounded-xl border border-line bg-surface py-1 text-gray-800 shadow-xl",
                    div { class: "flex items-center gap-3 border-b border-line px-4 py-3",
                        Avatar { name: name.clone(), url: avatar.clone(), size: 40 }
                        div { class: "min-w-0",
                            div { class: "truncate font-semibold", "{name}" }
                            div { class: "text-xs text-gray-500", "Tài khoản đang đăng nhập" }
                        }
                    }
                    button {
                        class: "flex w-full items-center gap-3 px-4 py-2.5 text-left text-[14px] text-gray-800 hover:bg-gray-100",
                        onclick: move |_| {
                            menu.set(false);
                            if let Some(id) = backend.own_id() {
                                ui.open_profile(&id);
                            }
                        },
                        Icon { name: I::User, size: 18 }
                        "Hồ sơ của tôi"
                    }
                    button {
                        class: "flex w-full items-center gap-3 px-4 py-2.5 text-left text-[14px] text-gray-800 hover:bg-gray-100",
                        onclick: move |_| {
                            menu.set(false);
                            view.set(View::Settings);
                        },
                        Icon { name: I::Settings, size: 18 }
                        "Cài đặt"
                    }
                    button {
                        class: "flex w-full items-center gap-3 px-4 py-2.5 text-left text-[14px] text-red-600 hover:bg-red-50",
                        onclick: move |_| {
                            menu.set(false);
                            confirm.set(true);
                        },
                        Icon { name: I::LogOut, size: 18 }
                        "Đăng xuất"
                    }
                }
            }
        }
        if confirm() {
            LogoutDialog { open: confirm }
        }
    }
}

#[component]
pub(super) fn LogoutDialog(open: Signal<bool>) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut wipe = use_signal(|| false);
    let mut busy = use_signal(|| false);
    let mut open = open;

    let do_logout = move |_| {
        if busy() {
            return;
        }
        busy.set(true);
        let backend = backend.clone();
        spawn(async move {
            let res = backend.logout(wipe()).await;
            busy.set(false);
            match res {
                Ok(()) => {
                    open.set(false);
                    ui.reset_session();
                }
                Err(e) => ui.toast(format!("Không đăng xuất được: {e}")),
            }
        });
    };

    rsx! {
        div {
            class: "fixed inset-0 z-[70] flex items-center justify-center bg-black/40",
            onclick: move |_| {
                if !busy() {
                    open.set(false);
                }
            },
            div {
                class: "w-[420px] rounded-2xl bg-surface p-6 shadow-2xl dark:ring-1 dark:ring-white/10",
                onclick: move |e| e.stop_propagation(),
                div { class: "text-lg font-semibold text-gray-900", "Đăng xuất" }
                div { class: "mt-2 text-[14px] leading-relaxed text-gray-600",
                    "Bạn có chắc muốn đăng xuất khỏi Nhắn trên máy tính này? Lần sau bạn cần quét mã QR để đăng nhập lại."
                }
                label { class: "mt-4 flex cursor-pointer items-start gap-3 rounded-lg border border-line p-3 hover:bg-gray-50",
                    input {
                        r#type: "checkbox",
                        class: "mt-0.5 h-4 w-4 accent-[#0068ff]",
                        checked: wipe(),
                        onchange: move |e| wipe.set(e.checked()),
                    }
                    div {
                        div { class: "text-[14px] font-medium text-gray-800", "Xoá dữ liệu trên máy này" }
                        div { class: "mt-0.5 text-[12.5px] text-gray-500",
                            "Xoá tin nhắn, danh bạ và tệp đã lưu trên máy. Dữ liệu trên tài khoản Zalo không bị ảnh hưởng."
                        }
                    }
                }
                div { class: "mt-6 flex justify-end gap-2",
                    button {
                        class: "rounded-lg px-4 py-2 text-[14px] font-medium text-gray-700 hover:bg-gray-100",
                        disabled: busy(),
                        onclick: move |_| open.set(false),
                        "Huỷ"
                    }
                    button {
                        class: "flex items-center gap-2 rounded-lg bg-red-600 px-4 py-2 text-[14px] font-semibold text-white hover:bg-red-700 disabled:opacity-70",
                        disabled: busy(),
                        onclick: do_logout,
                        if busy() {
                            Icon { name: I::Spinner, size: 16 }
                        }
                        "Đăng xuất"
                    }
                }
            }
        }
    }
}
