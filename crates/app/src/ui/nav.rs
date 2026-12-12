//! Nav rail bên trái: ảnh đại diện, chuyển mục, menu tài khoản + hộp thoại đăng xuất.

use dioxus::prelude::*;

use super::avatar::Avatar;
use super::state::{use_backend, use_ui};
use crate::icons::{I, Icon};

#[component]
pub fn NavRail() -> Element {
    let backend = use_backend();
    let mut menu = use_signal(|| false);
    let mut confirm = use_signal(|| false);
    let me = backend.own_id().and_then(|id| backend.user(&id));
    let name = me
        .as_ref()
        .map(|u| u.display_name.clone())
        .unwrap_or_else(|| "Tôi".into());
    let avatar = me.as_ref().and_then(|u| u.avatar_url.clone());

    let item = "flex h-12 w-12 items-center justify-center rounded-lg text-white/90 transition hover:bg-white/15";
    rsx! {
        nav { class: "relative z-30 flex w-16 shrink-0 flex-col items-center gap-2 bg-primary py-4",
            button {
                class: "mb-4 rounded-full ring-2 ring-white/60 transition hover:ring-white",
                title: "{name}",
                onclick: move |_| menu.toggle(),
                Avatar { name: name.clone(), url: avatar.clone(), size: 44 }
            }
            button { class: "{item} bg-white/20 text-white", title: "Tin nhắn", Icon { name: I::Chat, size: 26 } }
            button {
                class: "{item} cursor-not-allowed opacity-60",
                title: "Danh bạ (sắp có)",
                Icon { name: I::Contacts, size: 26 }
            }
            div { class: "flex-1" }
            button {
                class: if menu() { "{item} bg-white/20" } else { "{item}" },
                title: "Cài đặt",
                onclick: move |_| menu.toggle(),
                Icon { name: I::Settings, size: 26 }
            }

            if menu() {
                div { class: "fixed inset-0 z-40", onclick: move |_| menu.set(false) }
                div { class: "absolute bottom-4 left-[68px] z-50 w-64 overflow-hidden rounded-xl border border-line bg-white py-1 text-gray-800 shadow-xl",
                    div { class: "flex items-center gap-3 border-b border-line px-4 py-3",
                        Avatar { name: name.clone(), url: avatar.clone(), size: 40 }
                        div { class: "min-w-0",
                            div { class: "truncate font-semibold", "{name}" }
                            div { class: "text-xs text-gray-500", "Tài khoản đang đăng nhập" }
                        }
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
fn LogoutDialog(open: Signal<bool>) -> Element {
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
                class: "w-[420px] rounded-2xl bg-white p-6 shadow-2xl",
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
