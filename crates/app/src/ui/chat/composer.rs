//! Ô soạn tin: Enter gửi, Shift+Enter xuống dòng, thanh trả lời, báo "đang soạn" (~3 giây/lần).

use dioxus::prelude::*;
use shared::model::{Message, ThreadKind};

use super::scroll_to_bottom;
use crate::icons::{I, Icon};
use crate::ui::format::{preview_text, sender_label};
use crate::ui::state::{use_backend, use_ui};
use crate::util::now_ms;

const TYPING_EVERY_MS: i64 = 3000;

#[component]
pub fn Composer(
    id: String,
    kind: ThreadKind,
    title: String,
    reply: Signal<Option<Message>>,
) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut draft = use_signal(String::new);
    let mut last_typing = use_signal(|| 0i64);
    let mut reply = reply;

    let send = {
        let (backend, id) = (backend.clone(), id.clone());
        move || {
            let text = draft.peek().trim().to_string();
            if text.is_empty() {
                return;
            }
            let quote = reply.peek().clone();
            draft.set(String::new());
            reply.set(None);
            last_typing.set(0);
            let (backend, id) = (backend.clone(), id.clone());
            spawn(async move {
                let res = backend.send_text(&id, kind, &text, quote).await;
                scroll_to_bottom();
                if let Err(e) = res {
                    ui.toast(e);
                }
            });
            scroll_to_bottom();
        }
    };
    let mut send_key = send.clone();
    let mut send_click = send;

    let on_input = {
        let (backend, id) = (backend.clone(), id.clone());
        move |e: FormEvent| {
            let v = e.value();
            let typing_now = !v.trim().is_empty();
            draft.set(v);
            let t = now_ms();
            if typing_now && t - *last_typing.peek() >= TYPING_EVERY_MS {
                last_typing.set(t);
                let (backend, id) = (backend.clone(), id.clone());
                spawn(async move {
                    let _ = backend.send_typing(&id, kind).await;
                });
            }
        }
    };

    let text = draft();
    let lines = text.lines().count().max(1) + usize::from(text.ends_with('\n'));
    let rows = lines.clamp(1, 6);
    let empty = text.trim().is_empty();
    let tool_btn = "cursor-not-allowed rounded-md p-1.5 text-gray-400";

    rsx! {
        footer { class: "shrink-0 border-t border-line bg-white",
            div { class: "flex items-center gap-1 border-b border-line px-2 py-1",
                button { class: tool_btn, title: "Sticker (sắp có)", Icon { name: I::Smile } }
                button { class: tool_btn, title: "Gửi ảnh (sắp có)", Icon { name: I::Image } }
                button { class: tool_btn, title: "Đính kèm file (sắp có)", Icon { name: I::Paperclip } }
            }
            if let Some(q) = reply() {
                div { class: "flex items-start gap-3 border-b border-line bg-gray-50 px-4 py-2",
                    Icon { name: I::Reply, size: 18, class: "mt-0.5 text-primary" }
                    div { class: "min-w-0 flex-1 border-l-2 border-primary pl-2",
                        div { class: "text-[13px] text-gray-800",
                            "Trả lời "
                            span { class: "font-semibold", "{sender_label(&q)}" }
                        }
                        div { class: "truncate text-[13px] text-gray-500", "{preview_text(&q.content)}" }
                    }
                    button {
                        class: "rounded-full p-1 text-gray-500 hover:bg-gray-200",
                        title: "Huỷ trả lời",
                        onclick: move |_| reply.set(None),
                        Icon { name: I::X, size: 16 }
                    }
                }
            }
            div { class: "flex items-end gap-2 px-4 py-3",
                textarea {
                    class: "scroll-thin max-h-40 flex-1 resize-none bg-transparent text-[15px] leading-6 outline-none placeholder:text-gray-400",
                    rows: "{rows}",
                    autofocus: true,
                    placeholder: "Nhập tin nhắn tới {title}",
                    value: "{text}",
                    oninput: on_input,
                    onkeydown: move |e| {
                        if e.key() == Key::Enter && !e.modifiers().shift() && !e.is_composing() {
                            e.prevent_default();
                            send_key();
                        } else if e.key() == Key::Escape && reply.peek().is_some() {
                            reply.set(None);
                        }
                    },
                }
                button {
                    class: "flex h-9 items-center gap-1.5 rounded-md px-3 font-semibold text-primary hover:bg-[#e5efff] disabled:cursor-default disabled:text-gray-300 disabled:hover:bg-transparent",
                    disabled: empty,
                    title: "Gửi (Enter)",
                    onclick: move |_| send_click(),
                    Icon { name: I::Send }
                }
            }
        }
    }
}
