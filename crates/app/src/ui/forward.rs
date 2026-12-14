//! Hộp thoại chuyển tiếp tin chữ: chọn tối đa 5 hội thoại cùng loại (cá nhân / nhóm).

use dioxus::prelude::*;
use shared::model::{Content, Conversation, Message, ThreadKind};

use super::avatar::Avatar;
use super::state::{use_backend, use_convs, use_ui};
use crate::icons::{I, Icon};
use crate::util::fold;

/// Giới hạn số hội thoại mỗi lần chuyển tiếp (khớp `nhan-core`, chống spam).
pub const MAX_TARGETS: usize = 5;

/// `msg`: tin chữ cần chuyển tiếp (đặt qua `Ui::forward`; đóng hộp thoại = đặt `None`).
#[component]
pub fn ForwardDialog(msg: Message) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let convs = use_convs();
    let mut forward = ui.forward;
    let initial_kind = msg.thread_kind;
    let mut kind = use_signal(|| initial_kind);
    let mut query = use_signal(String::new);
    let mut picked = use_signal(Vec::<String>::new);
    let mut busy = use_signal(|| false);

    let text = match &msg.content {
        Content::Text { text } => text.clone(),
        _ => String::new(),
    };
    let q = fold(query().trim());
    let list: Vec<Conversation> = convs
        .read()
        .iter()
        .filter(|c| c.kind == kind())
        .filter(|c| q.is_empty() || fold(&c.title).contains(&q))
        .cloned()
        .collect();
    let chosen = picked();
    let full = chosen.len() >= MAX_TARGETS;
    let tab = |active: bool| {
        if active {
            "border-b-2 border-primary pb-2 font-semibold text-primary"
        } else {
            "border-b-2 border-transparent pb-2 text-gray-500 hover:text-gray-800"
        }
    };
    let mut close = move || {
        if !*busy.peek() {
            forward.set(None);
        }
    };

    let msg_send = msg.clone();
    let submit = move |_| {
        let targets = picked.peek().clone();
        if targets.is_empty() || *busy.peek() {
            return;
        }
        busy.set(true);
        let msg = msg_send.clone();
        let backend = backend.clone();
        let k = *kind.peek();
        let n = targets.len();
        spawn(async move {
            let res = backend.forward_text(msg, targets, k).await;
            busy.set(false);
            match res {
                Ok(ok) if ok == n => {
                    forward.set(None);
                    ui.notice(format!("Đã chuyển tiếp tới {ok} hội thoại"));
                }
                Ok(0) => ui.toast("Không chuyển tiếp được tới hội thoại nào"),
                Ok(ok) => {
                    forward.set(None);
                    ui.toast(format!("Chỉ chuyển tiếp được tới {ok}/{n} hội thoại"));
                }
                Err(e) => ui.toast(format!("Không chuyển tiếp được: {e}")),
            }
        });
    };

    rsx! {
        div {
            class: "fixed inset-0 z-50 flex items-center justify-center bg-black/40",
            onclick: move |_| close(),
            div {
                class: "flex max-h-[80vh] w-[440px] flex-col overflow-hidden rounded-lg bg-surface shadow-2xl",
                role: "dialog",
                aria_label: "Chuyển tiếp tin nhắn",
                onclick: move |e| e.stop_propagation(),
                onkeydown: move |e| {
                    if e.key() == Key::Escape {
                        close();
                    }
                },
                div { class: "flex h-12 shrink-0 items-center justify-between border-b border-line pr-2 pl-4",
                    span { class: "text-[16px] font-semibold", "Chuyển tiếp tin nhắn" }
                    button {
                        class: "rounded-md p-1.5 text-gray-500 hover:bg-gray-100",
                        title: "Đóng",
                        onclick: move |_| close(),
                        Icon { name: I::X, size: 18 }
                    }
                }
                div { class: "px-4 pt-3",
                    div { class: "flex h-8 items-center gap-2 rounded-full bg-gray-100 px-3 text-gray-500 focus-within:bg-surface focus-within:ring-1 focus-within:ring-primary",
                        Icon { name: I::Search, size: 15 }
                        input {
                            class: "w-full bg-transparent text-[14px] text-gray-900 outline-none placeholder:text-gray-500",
                            placeholder: "Tìm hội thoại",
                            autofocus: true,
                            value: "{query}",
                            oninput: move |e| query.set(e.value()),
                        }
                    }
                }
                div { class: "flex gap-4 border-b border-line px-4 pt-3 text-[13px]",
                    for (k, label) in [(ThreadKind::User, "Cá nhân"), (ThreadKind::Group, "Nhóm")] {
                        button {
                            key: "{label}",
                            class: tab(kind() == k),
                            onclick: move |_| {
                                if *kind.peek() != k {
                                    kind.set(k);
                                    picked.set(Vec::new());
                                }
                            },
                            "{label}"
                        }
                    }
                }
                div { class: "scroll-thin min-h-[200px] flex-1 overflow-y-auto py-1",
                    if list.is_empty() {
                        div { class: "px-6 py-10 text-center text-[13px] text-gray-500", "Không có hội thoại phù hợp" }
                    }
                    for c in list {
                        {
                            let on = chosen.contains(&c.id);
                            let disabled = !on && full;
                            let id = c.id.clone();
                            rsx! {
                                label {
                                    key: "{c.id}",
                                    class: "flex h-14 items-center gap-3 px-4",
                                    class: if disabled { "cursor-not-allowed opacity-50" } else { "cursor-pointer hover:bg-gray-100" },
                                    input {
                                        r#type: "checkbox",
                                        class: "h-4 w-4 accent-primary",
                                        checked: on,
                                        disabled,
                                        onchange: move |_| {
                                            let mut p = picked.write();
                                            if let Some(i) = p.iter().position(|x| *x == id) {
                                                p.remove(i);
                                            } else if p.len() < MAX_TARGETS {
                                                p.push(id.clone());
                                            }
                                        },
                                    }
                                    Avatar { name: c.title.clone(), url: c.avatar_url.clone(), size: 36, group: c.kind == ThreadKind::Group }
                                    span { class: "truncate text-[14px]", "{c.title}" }
                                }
                            }
                        }
                    }
                }
                div { class: "border-t border-line bg-gray-50 px-4 py-2.5",
                    div { class: "mb-1 text-[12px] font-medium text-gray-500", "Nội dung chuyển tiếp" }
                    div { class: "line-clamp-2 rounded-md border border-line bg-surface px-2.5 py-1.5 text-[13.5px] text-gray-800", "{text}" }
                }
                div { class: "flex items-center justify-between gap-2 border-t border-line px-4 py-3",
                    span { class: "text-[13px] text-gray-500", "Đã chọn {chosen.len()}/{MAX_TARGETS}" }
                    div { class: "flex gap-2",
                        button {
                            class: "h-9 rounded-md bg-gray-100 px-4 text-[14px] font-medium text-gray-800 hover:bg-gray-200",
                            onclick: move |_| close(),
                            "Huỷ"
                        }
                        button {
                            class: "flex h-9 items-center gap-1.5 rounded-md bg-primary px-4 text-[14px] font-semibold text-white hover:bg-primary-dark disabled:cursor-default disabled:bg-[#a6c8ff]",
                            disabled: chosen.is_empty() || busy(),
                            onclick: submit,
                            if busy() {
                                Icon { name: I::Spinner, size: 16 }
                            }
                            "Chuyển tiếp"
                        }
                    }
                }
            }
        }
    }
}
