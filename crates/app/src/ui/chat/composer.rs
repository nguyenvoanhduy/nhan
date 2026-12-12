//! Ô soạn tin: Enter gửi, Shift+Enter xuống dòng, thanh trả lời, báo "đang soạn" (~3 giây/lần),
//! `@nhắc tên` trong nhóm (gõ `@` → chọn thành viên / "@Tất cả").

use dioxus::prelude::*;
use shared::model::{Message, ThreadKind};

use super::mention::{self, ALL_ID, ALL_NAME, Candidate, Query};
use super::scroll_to_bottom;
use crate::backend::SharedBackend;
use crate::icons::{I, Icon};
use crate::ui::avatar::Avatar;
use crate::ui::format::{preview_text, sender_label};
use crate::ui::state::{use_backend, use_ui};
use crate::util::now_ms;

const TYPING_EVERY_MS: i64 = 3000;
const INPUT_ID: &str = "composer-input";
/// Số gợi ý tối đa trong popup @nhắc tên.
const MAX_SUGGESTIONS: usize = 8;

/// Thành viên nhóm có thể nhắc tên (trừ mình), "@Tất cả" đứng đầu.
fn group_candidates(backend: &SharedBackend, group_id: &str) -> Vec<Candidate> {
    let own = backend.own_id();
    let members = backend
        .groups()
        .ok()
        .and_then(|gs| gs.into_iter().find(|g| g.id == group_id))
        .map(|g| g.member_ids)
        .unwrap_or_default();
    let mut out = vec![Candidate {
        user_id: ALL_ID.into(),
        name: ALL_NAME.into(),
    }];
    out.extend(
        members
            .into_iter()
            .filter(|id| own.as_deref() != Some(id.as_str()))
            // Chưa biết tên thì không nhắc được (nhãn @Tên trống).
            .filter_map(|id| {
                let name = backend.user(&id)?.display_name;
                (!name.trim().is_empty()).then_some(Candidate { user_id: id, name })
            }),
    );
    out
}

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
    // @nhắc tên: người đã chọn (để tính vị trí khi gửi), từ khoá đang gõ, mục đang chọn.
    let mut picked = use_signal(Vec::<Candidate>::new);
    let mut query = use_signal(|| None::<Query>);
    let mut sel = use_signal(|| 0usize);
    let group = kind == ThreadKind::Group;
    let candidates = use_memo({
        let (backend, id) = (backend.clone(), id.clone());
        move || {
            if group {
                group_candidates(&backend, &id)
            } else {
                Vec::new()
            }
        }
    });
    let suggestions: Vec<Candidate> = match query() {
        Some(q) => mention::filter(&candidates.read(), &q.text)
            .into_iter()
            .take(MAX_SUGGESTIONS)
            .collect(),
        None => Vec::new(),
    };
    let popup_open = !suggestions.is_empty();

    let send = {
        let (backend, id) = (backend.clone(), id.clone());
        move || {
            let text = draft.peek().trim().to_string();
            if text.is_empty() {
                return;
            }
            let quote = reply.peek().clone();
            let mentions = if group {
                mention::collect(&text, &picked.peek())
            } else {
                Vec::new()
            };
            draft.set(String::new());
            reply.set(None);
            picked.set(Vec::new());
            query.set(None);
            last_typing.set(0);
            let (backend, id) = (backend.clone(), id.clone());
            // Scope của App: chuyển hội thoại khi đang gửi không huỷ việc gửi.
            ui.spawn_app(async move {
                let res = backend
                    .send_message(&id, kind, &text, quote, mentions)
                    .await;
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

    // Chọn một người trong popup: thay `@từ-khoá` bằng `@Tên `, đặt lại con trỏ.
    let mut pick = move |c: Candidate| {
        let Some(q) = query.peek().clone() else {
            return;
        };
        let text = draft.peek().clone();
        let (next, caret) = mention::insert(&text, &q, &c.label());
        let total = mention::utf16_len(&next);
        draft.set(next);
        query.set(None);
        if !picked.peek().iter().any(|p| p.user_id == c.user_id) {
            picked.write().push(c);
        }
        // Đặt con trỏ sau `@Tên ` khi DOM đã cập nhật — bỏ qua nếu người dùng đã gõ tiếp.
        let _ = document::eval(&format!(
            "setTimeout(() => {{ const el = document.getElementById('{INPUT_ID}'); \
             if (el && el.value.length === {total}) {{ el.focus(); \
             el.setSelectionRange({caret}, {caret}); }} }}, 30);"
        ));
    };

    let on_input = {
        let (backend, id) = (backend.clone(), id.clone());
        move |e: FormEvent| {
            let v = e.value();
            let typing_now = !v.trim().is_empty();
            let maybe_mention = group && v.contains('@');
            draft.set(v.clone());
            if maybe_mention {
                // Vị trí con trỏ (UTF-16) chỉ đọc được qua JS.
                spawn(async move {
                    let pos = document::eval(&format!(
                        "return document.getElementById('{INPUT_ID}')?.selectionStart ?? 0;"
                    ))
                    .join::<u32>()
                    .await
                    .unwrap_or(0);
                    // Bỏ kết quả cũ nếu người dùng đã gõ tiếp.
                    if *draft.peek() != v {
                        return;
                    }
                    let q = mention::active_query(&v, mention::utf16_to_byte(&v, pos));
                    if q.as_ref().map(|q| &q.text) != query.peek().as_ref().map(|q| &q.text) {
                        sel.set(0);
                    }
                    query.set(q);
                });
            } else if query.peek().is_some() {
                query.set(None);
            }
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
    let placeholder = if group {
        format!("@, tin nhắn tới {title}")
    } else {
        format!("Nhập tin nhắn tới {title}")
    };
    let n_sugg = suggestions.len();
    let for_keys = suggestions.clone();
    let active = sel().min(n_sugg.saturating_sub(1));

    rsx! {
        footer { class: "relative shrink-0 border-t border-line bg-white",
            if popup_open {
                div {
                    class: "absolute bottom-full left-3 z-30 mb-1 w-80 overflow-hidden rounded-lg border border-line bg-white py-1 shadow-xl",
                    role: "listbox",
                    aria_label: "Nhắc tên thành viên",
                    div { class: "px-3 pt-1 pb-1.5 text-[12px] font-medium text-gray-500", "Nhắc tên thành viên" }
                    for (i, c) in suggestions.into_iter().enumerate() {
                        {
                            let all = c.user_id == ALL_ID;
                            let c2 = c.clone();
                            rsx! {
                                button {
                                    key: "{c.user_id}",
                                    class: "flex w-full items-center gap-2.5 px-3 py-1.5 text-left",
                                    class: if i == active { "bg-[#e5efff]" } else { "hover:bg-gray-100" },
                                    role: "option",
                                    aria_selected: i == active,
                                    // Giữ focus ở ô soạn tin.
                                    onmousedown: move |e| e.prevent_default(),
                                    onmouseenter: move |_| sel.set(i),
                                    onclick: move |_| pick(c2.clone()),
                                    if all {
                                        span { class: "flex h-8 w-8 shrink-0 items-center justify-center rounded-full bg-[#e5efff] text-primary",
                                            Icon { name: I::AtSign, size: 16 }
                                        }
                                        span { class: "min-w-0",
                                            span { class: "block text-[14px] font-medium text-gray-900", "@{ALL_NAME}" }
                                            span { class: "block text-[12px] text-gray-500", "Báo cho cả nhóm" }
                                        }
                                    } else {
                                        Avatar { name: c.name.clone(), size: 32 }
                                        span { class: "truncate text-[14px] text-gray-900", "{c.name}" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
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
                    id: INPUT_ID,
                    class: "scroll-thin max-h-40 flex-1 resize-none bg-transparent text-[15px] leading-6 outline-none placeholder:text-gray-400",
                    rows: "{rows}",
                    autofocus: true,
                    placeholder: "{placeholder}",
                    value: "{text}",
                    oninput: on_input,
                    onkeydown: move |e| {
                        let key = e.key();
                        if popup_open {
                            match key {
                                Key::ArrowDown => {
                                    e.prevent_default();
                                    sel.set((active + 1) % n_sugg);
                                    return;
                                }
                                Key::ArrowUp => {
                                    e.prevent_default();
                                    sel.set((active + n_sugg - 1) % n_sugg);
                                    return;
                                }
                                Key::Enter | Key::Tab if !e.is_composing() => {
                                    e.prevent_default();
                                    if let Some(c) = for_keys.get(active).cloned() {
                                        pick(c);
                                    }
                                    return;
                                }
                                Key::Escape => {
                                    query.set(None);
                                    return;
                                }
                                _ => {}
                            }
                        }
                        if key == Key::Enter && !e.modifiers().shift() && !e.is_composing() {
                            e.prevent_default();
                            send_key();
                        } else if key == Key::Escape && reply.peek().is_some() {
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
