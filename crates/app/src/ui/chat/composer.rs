//! Ô soạn tin: Enter gửi, Shift+Enter xuống dòng (hoặc Ctrl+Enter gửi, Enter xuống dòng — theo
//! Cài đặt › Soạn tin), thanh trả lời, báo "đang soạn" (~3 giây/lần),
//! `@nhắc tên` trong nhóm (gõ `@` → chọn thành viên / "@Tất cả"), đính kèm ảnh/tệp (nút chọn,
//! dán ảnh; kéo-thả ở `ChatView`) với khay xem trước — chữ đang soạn thành chú thích của ảnh/album
//! (hoặc của video duy nhất) —, ghi âm tin nhắn thoại (nút micro khi ô trống), bảng sticker,
//! "Tạo bình chọn" (nhóm). Nhóm
//! chỉ cho trưởng/phó nhóm gửi tin → thành viên thường thấy thông báo thay cho ô soạn tin.
//!
//! Phase 6.7: định dạng chữ (nút "Aa" → thanh B/I/U/S, màu, cỡ, danh sách; Ctrl+B/I/U) — kiểu chữ
//! là các đoạn UTF-16 trên chữ thô (`styles.rs`), vẽ bằng lớp phủ dưới ô nhập; tin quan trọng /
//! khẩn cấp và tin tự huỷ (nút cờ); tin nhắn nhanh (gõ "/từ khoá"); xem trước link khi chữ có URL
//! (gửi bằng `send_link` nếu giữ thẻ xem trước).

use dioxus::prelude::*;
use shared::model::{
    LinkPreview, Message, QuickMessage, SendOptions, StyleKind, TextStyle, ThreadKind, Urgency,
};

use super::attach::{self, AttachTray, Attachment, Batch};
use super::format_bar::{
    FormatBar, LinkCard, OptionChips, OptionMenu, QuickPopup, StyledOverlay, filter_quick,
    quick_query,
};
use super::mention::{self, ALL_ID, ALL_NAME, Candidate, Query};
use super::scroll_to_bottom;
use super::sticker::StickerPicker;
use super::styles::{self, CHAR_KINDS, Pending};
use super::voice::VoiceRecorder;
use crate::backend::SharedBackend;
use crate::icons::{I, Icon};
use crate::ui::avatar::Avatar;
use crate::ui::format::{preview_text, sender_label};
use crate::ui::group::Perms;
use crate::ui::state::{Dialog, View, use_backend, use_ui};
use crate::util::{now_ms, sleep};

const TYPING_EVERY_MS: i64 = 3000;
const INPUT_ID: &str = "composer-input";
const OVERLAY_ID: &str = "composer-overlay";
/// Chờ người dùng gõ xong URL rồi mới hỏi xem trước link.
const LINK_DEBOUNCE_MS: u32 = 600;
/// Số tin nhắn nhanh tối đa trong popup.
const MAX_QUICK: usize = 8;

/// Vùng chọn hiện tại của ô soạn tin (UTF-16).
async fn read_selection() -> (u32, u32) {
    let v = document::eval(&format!(
        "const el = document.getElementById('{INPUT_ID}'); \
         return el ? [el.selectionStart, el.selectionEnd] : [0, 0];"
    ))
    .join::<Vec<u32>>()
    .await
    .unwrap_or_default();
    (
        v.first().copied().unwrap_or(0),
        v.get(1).copied().unwrap_or(0),
    )
}

/// Focus lại ô soạn tin, giữ nguyên vùng chọn (không đợi — chữ gõ ngay sau không bị dời chỗ).
fn focus_input() {
    let _ = document::eval(&format!(
        "const el = document.getElementById('{INPUT_ID}'); \
         if (el && document.activeElement !== el) el.focus();"
    ));
}

/// Đặt vùng chọn (sau khi DOM cập nhật) và focus ô soạn tin.
fn set_selection(start: u32, end: u32) {
    let _ = document::eval(&format!(
        "setTimeout(() => {{ const el = document.getElementById('{INPUT_ID}'); \
         if (el) {{ el.focus(); el.setSelectionRange({start}, {end}); }} }}, 30);"
    ));
}
const PICK_IMAGE_ID: &str = "pick-image";
const PICK_FILE_ID: &str = "pick-file";
/// Số gợi ý tối đa trong popup @nhắc tên.
const MAX_SUGGESTIONS: usize = 8;

/// Thành viên nhóm có thể nhắc tên (trừ mình), "@Tất cả" đứng đầu.
fn group_candidates(backend: &SharedBackend, group_id: &str) -> Vec<Candidate> {
    let own = backend.own_id();
    let members = backend
        .group(group_id)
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
    attachments: Signal<Vec<Attachment>>,
) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut draft = use_signal(String::new);
    let mut last_typing = use_signal(|| 0i64);
    let mut reply = reply;
    let mut attachments = attachments;
    let mut stickers_open = use_signal(|| false);
    // Đang ghi âm tin nhắn thoại (thanh ghi âm thay ô nhập chữ).
    let mut recording = use_signal(|| false);
    // @nhắc tên: người đã chọn (để tính vị trí khi gửi), từ khoá đang gõ, mục đang chọn.
    let mut picked = use_signal(Vec::<Candidate>::new);
    let mut query = use_signal(|| None::<Query>);
    let mut sel = use_signal(|| 0usize);
    // Kiểu chữ trên `draft` (UTF-16), kiểu chờ áp cho chữ gõ tiếp, vùng chọn đã biết.
    let mut spans = use_signal(Vec::<TextStyle>::new);
    let mut pending = use_signal(Pending::new);
    let mut caret = use_signal(|| (0u32, 0u32));
    let mut fmt_open = use_signal(|| false);
    // Mức độ / tự huỷ cho tin chữ kế tiếp.
    let mut urgency = use_signal(|| Urgency::Normal);
    let mut ttl = use_signal(|| None::<u64>);
    let mut opt_menu = use_signal(|| false);
    // Tin nhắn nhanh: popup đang chọn mục nào, đã đóng bằng Esc, mở bằng nút ⚡.
    let mut qsel = use_signal(|| 0usize);
    let mut quick_closed = use_signal(|| false);
    let mut quick_forced = use_signal(|| false);
    let quick_all = use_memo({
        let backend = backend.clone();
        move || {
            (ui.quick_rev)();
            backend.quick_messages()
        }
    });
    // Xem trước link: URL đang xét, kết quả, đang tải, URL người dùng đã bỏ xem trước.
    let mut link_url = use_signal(|| None::<String>);
    let mut preview = use_signal(|| None::<LinkPreview>);
    let mut link_loading = use_signal(|| false);
    let mut dismissed = use_signal(|| None::<String>);
    use_effect({
        let backend = backend.clone();
        move || {
            let url = styles::first_link(&draft());
            if url == *link_url.peek() {
                return;
            }
            link_url.set(url.clone());
            preview.set(None);
            link_loading.set(false);
            let Some(u) = url else {
                return;
            };
            if dismissed.peek().as_deref() == Some(u.as_str()) {
                return;
            }
            let backend = backend.clone();
            spawn(async move {
                sleep(LINK_DEBOUNCE_MS).await;
                if link_url.peek().as_deref() != Some(u.as_str()) {
                    return;
                }
                link_loading.set(true);
                let res = backend.link_preview(&u).await;
                if link_url.peek().as_deref() != Some(u.as_str()) {
                    return;
                }
                link_loading.set(false);
                preview.set(res.ok().flatten());
            });
        }
    });
    let group = kind == ThreadKind::Group;
    let enter_to_send = (ui.settings)().enter_to_send;
    let send_hint = if enter_to_send { "Enter" } else { "Ctrl+Enter" };
    let candidates = use_memo({
        let (backend, id) = (backend.clone(), id.clone());
        move || {
            // Đọc lại khi thành viên nhóm đổi.
            (ui.conv_rev)();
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
    // Quyền trong nhóm (đọc lại khi nhóm đổi qua `conv_rev`).
    let perms = group.then(|| {
        let _ = (ui.conv_rev)();
        Perms::load(&backend, &id)
    });
    let can_poll = perms.is_some_and(Perms::can_create_poll);
    let mut dialog = ui.dialog;
    let poll_group = id.clone();

    let send = {
        let (backend, id) = (backend.clone(), id.clone());
        move || {
            let (text, text_styles) = styles::finalize(&draft.peek(), &spans.peek());
            let items = attachments.peek().clone();
            if text.is_empty() && items.is_empty() {
                return;
            }
            if items
                .iter()
                .any(|a| a.video == Some(attach::VideoProbe::Pending))
            {
                ui.toast("Đang đọc video — chờ giây lát rồi gửi");
                return;
            }
            let batch = Batch::split(items);
            if !batch.is_empty() {
                attachments.set(Vec::new());
            }
            // Trả lời (trích dẫn) chỉ áp cho tin chữ; gửi mỗi tệp thì giữ thanh trả lời.
            let quote = if text.is_empty() {
                None
            } else {
                reply.peek().clone()
            };
            let mentions = if group {
                mention::collect(&text, &picked.peek())
            } else {
                Vec::new()
            };
            // Chữ thành chú thích của ảnh/album/video (trừ khi đang trả lời một tin: chú thích
            // không mang được trích dẫn → gửi thành tin chữ riêng như trước).
            let as_caption = !text.is_empty() && quote.is_none() && batch.takes_caption();
            let opts = SendOptions {
                styles: text_styles,
                urgency: *urgency.peek(),
                ttl_ms: *ttl.peek(),
            };
            // Giữ thẻ xem trước link → gửi dạng thẻ link (không kèm kiểu chữ / mức độ / tự huỷ).
            let link = preview
                .peek()
                .clone()
                .filter(|p| {
                    text.contains(&p.url) && dismissed.peek().as_deref() != Some(p.url.as_str())
                })
                .filter(|_| quote.is_none() && opts == SendOptions::default() && batch.is_empty())
                .map(|p| p.url);
            if !text.is_empty() {
                draft.set(String::new());
                spans.set(Vec::new());
                pending.set(Vec::new());
                reply.set(None);
                picked.set(Vec::new());
                query.set(None);
                last_typing.set(0);
                urgency.set(Urgency::Normal);
                ttl.set(None);
                preview.set(None);
                dismissed.set(None);
            }
            let (backend, id) = (backend.clone(), id.clone());
            // Scope của App: chuyển hội thoại khi đang gửi không huỷ việc gửi.
            // Tệp gửi trước, chữ trong ô (nếu không làm chú thích) gửi thành tin riêng ngay sau.
            ui.spawn_app(async move {
                if !batch.is_empty() {
                    let caption = as_caption.then(|| (text.clone(), mentions.clone()));
                    batch
                        .send(backend.clone(), ui, id.clone(), kind, caption)
                        .await;
                }
                if !text.is_empty() && !as_caption {
                    let res = match link {
                        Some(url) => {
                            let note = (text.trim() != url).then(|| text.clone());
                            backend.send_link(&id, kind, &url, note).await
                        }
                        None => {
                            backend
                                .send_message_with(&id, kind, &text, quote, mentions, opts)
                                .await
                        }
                    };
                    scroll_to_bottom();
                    if let Err(e) = res {
                        ui.toast(e);
                    }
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
        spans.with_mut(|sp| {
            styles::apply_input(sp, &text, &next, &[]);
        });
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
            let mut v = e.value();
            let old = draft.peek().clone();
            let mut sp = spans.peek().clone();
            let (at, inserted) = styles::apply_input(&mut sp, &old, &v, &pending.peek());
            if inserted > 0 && !pending.peek().is_empty() {
                pending.set(Vec::new());
            }
            // Xuống dòng trong danh sách → thêm tiền tố cho dòng mới (hoặc thoát danh sách).
            let newline = inserted == 1
                && styles::byte_at(&v, at) < v.len()
                && v[styles::byte_at(&v, at)..].starts_with('\n');
            if newline && let Some(c) = styles::continue_list(&mut v, &mut sp, at) {
                set_selection(c, c);
            }
            spans.set(sp);
            if !v.starts_with('/') {
                quick_closed.set(false);
            }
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

    // Bật/tắt một kiểu chữ: có bôi đen → áp cho vùng đó; không → áp cho chữ gõ tiếp.
    let format = move |kind: StyleKind| {
        spawn(async move {
            let (a, b) = read_selection().await;
            let (a, b) = (a.min(b), a.max(b));
            if a < b {
                spans.with_mut(|sp| {
                    styles::toggle(sp, kind, a, b);
                });
            } else {
                let now_on =
                    styles::typing_kinds(&spans.peek(), a, &pending.peek()).contains(&kind);
                pending.with_mut(|p| {
                    p.retain(|(k, _)| *k != kind);
                    p.push((kind, !now_on));
                });
            }
            focus_input();
            caret.set((a, b));
        });
    };
    let list = move |ordered: bool| {
        spawn(async move {
            let sel0 = read_selection().await;
            let mut text = draft.peek().clone();
            let mut sp = spans.peek().clone();
            let (a, b) = styles::toggle_list(&mut text, &mut sp, sel0, ordered);
            spans.set(sp);
            draft.set(text);
            set_selection(a, b);
            caret.set((a, b));
        });
    };
    let clear_format = move || {
        spawn(async move {
            let (a, b) = read_selection().await;
            let (a, b) = (a.min(b), a.max(b));
            if a < b {
                spans.with_mut(|sp| {
                    for k in CHAR_KINDS {
                        styles::remove(sp, k, a, b);
                    }
                });
            } else {
                spans.set(Vec::new());
            }
            pending.set(Vec::new());
            focus_input();
        });
    };
    // Cập nhật vùng chọn đã biết (để thanh định dạng sáng đúng nút).
    // `moved`: con trỏ được dời bằng chuột / phím mũi tên → bỏ kiểu chữ "chờ gõ".
    let track = move |moved: bool| {
        if !*fmt_open.peek() {
            return;
        }
        spawn(async move {
            let s = read_selection().await;
            if s != *caret.peek() {
                caret.set(s);
                if moved {
                    pending.set(Vec::new());
                }
            }
        });
    };
    let active_kinds: Vec<StyleKind> = {
        let (a, b) = caret();
        let (a, b) = (a.min(b), a.max(b));
        let sp = spans.read();
        if a < b {
            CHAR_KINDS
                .into_iter()
                .filter(|k| styles::covers(&sp, *k, a, b))
                .collect()
        } else {
            styles::typing_kinds(&sp, a, &pending.read())
        }
    };
    // Tin nhắn nhanh.
    let quick_items: Vec<QuickMessage> = {
        let d = draft();
        let q = if quick_forced() {
            Some(quick_query(&d).unwrap_or(""))
        } else if quick_closed() {
            None
        } else {
            quick_query(&d)
        };
        match q {
            Some(q) => filter_quick(&quick_all.read(), q)
                .into_iter()
                .take(MAX_QUICK)
                .collect(),
            None => Vec::new(),
        }
    };
    let quick_open = !quick_items.is_empty();
    let n_quick = quick_items.len();
    let qactive = qsel().min(n_quick.saturating_sub(1));
    let quick_for_keys = quick_items.clone();
    let mut insert_quick = move |m: QuickMessage| {
        let cur = draft.peek().clone();
        let next = if quick_query(&cur).is_some() || cur.trim().is_empty() {
            m.text.clone()
        } else if cur.ends_with(char::is_whitespace) {
            format!("{cur}{}", m.text)
        } else {
            format!("{cur} {}", m.text)
        };
        let mut sp = spans.peek().clone();
        styles::apply_input(&mut sp, &cur, &next, &[]);
        let end = styles::u16len(&next);
        spans.set(sp);
        draft.set(next);
        quick_forced.set(false);
        quick_closed.set(false);
        set_selection(end, end);
    };
    let manage_quick = move |_| {
        quick_forced.set(false);
        let mut view = ui.view;
        view.set(View::Settings);
        let _ = document::eval(
            "setTimeout(() => document.getElementById('settings-quick')?.scrollIntoView({block: 'start'}), 120);",
        );
    };
    let styled = !spans.read().is_empty();
    let show_link = link_url().filter(|u| dismissed().as_deref() != Some(u.as_str()));

    let text = draft();
    let lines = text.lines().count().max(1) + usize::from(text.ends_with('\n'));
    let rows = lines.clamp(1, 6);
    let n_files = attachments.read().len();
    let empty = text.trim().is_empty() && n_files == 0;
    let tool_btn = "rounded-md p-1.5 text-gray-600 hover:bg-gray-100 hover:text-primary";
    let click = |input: &'static str| {
        move |_: MouseEvent| {
            let _ = document::eval(&format!("document.getElementById('{input}')?.click();"));
        }
    };
    // Tệp chọn từ hộp thoại: đọc bằng Dioxus rồi đặt lại ô chọn (chọn lại cùng tệp vẫn nhận).
    let on_pick = move |input: &'static str| {
        move |e: FormEvent| {
            let files = e.files();
            spawn(async move {
                attach::ingest(attachments, ui, files).await;
                let _ = document::eval(&format!(
                    "const el = document.getElementById('{input}'); if (el) el.value = '';"
                ));
                let _ = document::eval(&format!("document.getElementById('{INPUT_ID}')?.focus();"));
            });
        }
    };
    let captionable = attach::takes_caption(&attachments.read());
    let placeholder = if captionable {
        format!("Thêm chú thích — {send_hint} để gửi")
    } else if n_files > 0 {
        format!("Thêm lời nhắn (gửi ngay sau tệp) — {send_hint} để gửi")
    } else if group {
        format!("@, tin nhắn tới {title}")
    } else {
        format!("Nhập tin nhắn tới {title}")
    };
    let n_sugg = suggestions.len();
    let for_keys = suggestions.clone();
    let active = sel().min(n_sugg.saturating_sub(1));

    if perms.is_some_and(|p| !p.can_send()) {
        return rsx! {
            footer { class: "flex h-[60px] shrink-0 items-center justify-center gap-2 border-t border-line bg-surface px-4 text-[13.5px] text-gray-500",
                Icon { name: I::Lock, size: 15 }
                "Chỉ trưởng nhóm và phó nhóm được gửi tin nhắn trong nhóm này"
            }
        };
    }

    rsx! {
        footer { class: "relative shrink-0 border-t border-line bg-surface",
            if quick_open {
                QuickPopup {
                    items: quick_items.clone(),
                    active: qactive,
                    on_hover: move |i| qsel.set(i),
                    on_pick: insert_quick,
                    on_manage: manage_quick,
                }
            } else if popup_open {
                div {
                    class: "absolute bottom-full left-3 z-30 mb-1 w-80 overflow-hidden rounded-lg border border-line bg-surface py-1 shadow-xl",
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
                                    class: if i == active { "bg-primary-soft" } else { "hover:bg-gray-100" },
                                    role: "option",
                                    aria_selected: i == active,
                                    // Giữ focus ở ô soạn tin.
                                    onmousedown: move |e| e.prevent_default(),
                                    onmouseenter: move |_| sel.set(i),
                                    onclick: move |_| pick(c2.clone()),
                                    if all {
                                        span { class: "flex h-8 w-8 shrink-0 items-center justify-center rounded-full bg-primary-soft text-primary",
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
            if stickers_open() {
                StickerPicker { id: id.clone(), kind, open: stickers_open }
            }
            div { class: "flex items-center gap-1 border-b border-line px-2 py-1",
                button {
                    class: if stickers_open() { "rounded-md bg-primary-soft p-1.5 text-primary" } else { tool_btn },
                    title: "Gửi sticker",
                    onclick: move |_| stickers_open.toggle(),
                    Icon { name: I::Smile }
                }
                button { class: tool_btn, title: "Gửi hình ảnh", onclick: click(PICK_IMAGE_ID), Icon { name: I::Image } }
                button { class: tool_btn, title: "Đính kèm file", onclick: click(PICK_FILE_ID), Icon { name: I::Paperclip } }
                if can_poll {
                    button {
                        class: tool_btn,
                        title: "Tạo bình chọn",
                        onclick: move |_| dialog.set(Some(Dialog::CreatePoll(poll_group.clone()))),
                        Icon { name: I::Chart }
                    }
                }
                button {
                    class: if fmt_open() { "rounded-md bg-primary-soft px-1.5 py-1 text-[14px] font-semibold text-primary" } else { "rounded-md px-1.5 py-1 text-[14px] font-semibold text-gray-600 hover:bg-gray-100 hover:text-primary" },
                    title: "Định dạng chữ",
                    aria_pressed: fmt_open(),
                    "data-testid": "format-toggle",
                    onclick: move |_| {
                        fmt_open.toggle();
                        let _ = document::eval(&format!("document.getElementById('{INPUT_ID}')?.focus();"));
                    },
                    span { class: "font-serif", "Aa" }
                }
                button {
                    class: tool_btn,
                    title: "Tin nhắn nhanh (gõ / để chọn)",
                    onclick: move |_| {
                        qsel.set(0);
                        quick_forced.toggle();
                        let _ = document::eval(&format!("document.getElementById('{INPUT_ID}')?.focus();"));
                    },
                    Icon { name: I::Zap }
                }
                div { class: "relative",
                    button {
                        class: if urgency() != Urgency::Normal || ttl().is_some() { "rounded-md bg-primary-soft p-1.5 text-primary" } else { tool_btn },
                        title: "Đánh dấu quan trọng / khẩn cấp, tin tự huỷ",
                        "data-testid": "send-option-button",
                        onclick: move |_| opt_menu.toggle(),
                        Icon { name: I::Flag }
                    }
                    if opt_menu() {
                        OptionMenu {
                            urgency: urgency(),
                            ttl: ttl(),
                            on_urgency: move |u| {
                                urgency.set(u);
                                opt_menu.set(false);
                            },
                            on_ttl: move |v| {
                                ttl.set(v);
                                opt_menu.set(false);
                            },
                            on_close: move |_| opt_menu.set(false),
                        }
                    }
                }
                input {
                    id: PICK_IMAGE_ID,
                    r#type: "file",
                    class: "hidden",
                    multiple: true,
                    accept: "image/*",
                    onchange: on_pick(PICK_IMAGE_ID),
                }
                input {
                    id: PICK_FILE_ID,
                    r#type: "file",
                    class: "hidden",
                    multiple: true,
                    onchange: on_pick(PICK_FILE_ID),
                }
            }
            if fmt_open() {
                FormatBar {
                    active: active_kinds,
                    on_toggle: format,
                    on_list: list,
                    on_clear: move |_| clear_format(),
                }
            }
            AttachTray { tray: attachments }
            if let (Some(u), 0) = (show_link, n_files) {
                LinkCard {
                    url: u.clone(),
                    preview: preview(),
                    loading: link_loading(),
                    on_dismiss: move |_| {
                        dismissed.set(link_url.peek().clone());
                        preview.set(None);
                    },
                }
            }
            OptionChips {
                urgency: urgency(),
                ttl: ttl(),
                on_clear_urgency: move |_| urgency.set(Urgency::Normal),
                on_clear_ttl: move |_| ttl.set(None),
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
            if recording() {
                VoiceRecorder { id: id.clone(), kind, active: recording }
            }
            // Ẩn (không gỡ) khi ghi âm: giữ listener dán ảnh và nội dung đang soạn.
            div { class: if recording() { "hidden" } else { "flex items-end gap-2 px-4 py-3" },
                div { class: "relative min-w-0 flex-1",
                if styled {
                    StyledOverlay { id: OVERLAY_ID, text: text.clone(), spans: spans() }
                }
                textarea {
                    id: INPUT_ID,
                    class: "scroll-thin relative block max-h-40 w-full resize-none bg-transparent text-[15px] leading-6 outline-none placeholder:text-gray-400",
                    class: if styled { "text-transparent caret-gray-900 selection:bg-primary/25 selection:text-transparent" },
                    "data-styled": styled,
                    rows: "{rows}",
                    onscroll: move |e| {
                        let top = e.scroll_top();
                        let _ = document::eval(&format!(
                            "const o = document.getElementById('{OVERLAY_ID}'); if (o) o.scrollTop = {top};"
                        ));
                    },
                    onkeyup: move |e| {
                        let nav = matches!(
                            e.key(),
                            Key::ArrowLeft
                                | Key::ArrowRight
                                | Key::ArrowUp
                                | Key::ArrowDown
                                | Key::Home
                                | Key::End
                                | Key::PageUp
                                | Key::PageDown
                        );
                        track(nav);
                    },
                    onmouseup: move |_| track(true),
                    autofocus: true,
                    placeholder: "{placeholder}",
                    value: "{text}",
                    // Dán ảnh từ clipboard (JS đọc tệp → base64 → Rust).
                    onmounted: move |_| {
                        spawn(attach::paste_loop(INPUT_ID, attachments, ui));
                    },
                    oninput: on_input,
                    onkeydown: move |e| {
                        let key = e.key();
                        let m = e.modifiers();
                        // Ctrl+B / Ctrl+I / Ctrl+U: định dạng chữ.
                        if (m.ctrl() || m.meta())
                            && !m.alt()
                            && let Key::Character(c) = &key
                        {
                            let kind = match c.to_lowercase().as_str() {
                                "b" => Some(StyleKind::Bold),
                                "i" => Some(StyleKind::Italic),
                                "u" => Some(StyleKind::Underline),
                                _ => None,
                            };
                            if let Some(k) = kind {
                                e.prevent_default();
                                format(k);
                                return;
                            }
                        }
                        if quick_open {
                            match key {
                                Key::ArrowDown => {
                                    e.prevent_default();
                                    qsel.set((qactive + 1) % n_quick);
                                    return;
                                }
                                Key::ArrowUp => {
                                    e.prevent_default();
                                    qsel.set((qactive + n_quick - 1) % n_quick);
                                    return;
                                }
                                Key::Enter | Key::Tab if !e.is_composing() => {
                                    e.prevent_default();
                                    if let Some(q) = quick_for_keys.get(qactive).cloned() {
                                        insert_quick(q);
                                    }
                                    return;
                                }
                                Key::Escape => {
                                    quick_closed.set(true);
                                    quick_forced.set(false);
                                    return;
                                }
                                _ => {}
                            }
                        }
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
                        let send_now = key == Key::Enter && !e.is_composing()
                            && if enter_to_send { !m.shift() } else { m.ctrl() || m.meta() };
                        if send_now {
                            e.prevent_default();
                            send_key();
                        } else if key == Key::Escape && reply.peek().is_some() {
                            reply.set(None);
                        }
                    },
                }
                }
                if empty {
                    button {
                        class: "flex h-9 items-center gap-1.5 rounded-md px-3 font-semibold text-primary hover:bg-primary-soft",
                        title: "Ghi âm tin nhắn thoại (tối đa 5 phút)",
                        "data-testid": "mic-button",
                        onclick: move |_| {
                            stickers_open.set(false);
                            recording.set(true);
                        },
                        Icon { name: I::Mic }
                    }
                } else {
                    button {
                        class: "flex h-9 items-center gap-1.5 rounded-md px-3 font-semibold text-primary hover:bg-primary-soft",
                        title: if n_files > 0 { "Gửi {n_files} tệp ({send_hint})" } else { "Gửi ({send_hint})" },
                        onclick: move |_| send_click(),
                        Icon { name: I::Send }
                    }
                }
            }
        }
    }
}
