//! Khung chat của một hội thoại: header, danh sách tin (cuộn vô hạn lên trên), ô soạn tin.

mod bubble;
mod composer;
mod content;
mod mention;

use dioxus::prelude::*;
use futures_channel::mpsc::UnboundedReceiver;
use futures_util::StreamExt;
use shared::event::AppEvent;
use shared::model::{Content, Message, SendStatus, ThreadKind};

use self::bubble::{Bubble, Status};
use self::composer::Composer;
use super::avatar::Avatar;
use super::format::{day_label, same_local_day};
use super::state::{use_backend, use_convs, use_ui};
use crate::backend::{Cursor, SharedBackend};
use crate::icons::{I, Icon};
use crate::util::{sleep, window_focused};

const PAGE: usize = 30;
/// Gom các tin tới liên tiếp rồi mới báo "đã xem" một lần.
const SEEN_DEBOUNCE_MS: u32 = 1000;
/// Cửa sổ không được focus: kiểm tra lại sau mỗi khoảng này.
const SEEN_FOCUS_POLL_MS: u32 = 1500;
pub const SCROLL_ID: &str = "msg-scroll";
/// Hai tin liên tiếp cùng người gửi cách nhau quá 5 phút thì tách nhóm.
const GROUP_GAP_SECS: i64 = 5 * 60;

/// Chèn hoặc thay tin (khoá theo id), giữ thứ tự thời gian.
fn upsert(list: &mut Vec<Message>, m: Message) {
    if let Some(slot) = list.iter_mut().find(|x| x.id == m.id) {
        *slot = m;
        return;
    }
    let pos = list.partition_point(|x| x.sent_at <= m.sent_at);
    list.insert(pos, m);
}

/// Đọc lại "cửa sổ" tin đang hiển thị (giữ các tin cục bộ chưa gửi xong).
fn reload(backend: &SharedBackend, thread: &str, msgs: &mut Signal<Vec<Message>>) {
    let n = msgs.peek().len().max(PAGE);
    let Ok(fresh) = backend.messages(thread, None, n) else {
        return;
    };
    let mut list = fresh;
    let local: Vec<Message> = msgs
        .peek()
        .iter()
        .filter(|m| m.status != SendStatus::Sent && !list.iter().any(|x| x.id == m.id))
        .cloned()
        .collect();
    for m in local {
        upsert(&mut list, m);
    }
    msgs.set(list);
}

/// Tin mới nhất của người khác (đã gửi xong, chưa thu hồi) — mốc "đã xem".
fn latest_incoming(list: &[Message]) -> Option<String> {
    list.iter()
        .rev()
        .find(|m| !m.is_self && !m.recalled && m.status == SendStatus::Sent)
        .map(|m| m.id.clone())
}

pub fn scroll_to_bottom() {
    // Danh sách dùng flex-col-reverse: scrollTop = 0 là đáy.
    let _ = document::eval(&format!(
        "const el = document.getElementById('{SCROLL_ID}'); if (el) el.scrollTop = 0;"
    ));
}

#[component]
pub fn ChatView(id: String, kind: ThreadKind) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let convs = use_convs();

    let mut msgs = use_signal({
        let (backend, id) = (backend.clone(), id.clone());
        move || backend.messages(&id, None, PAGE).unwrap_or_default()
    });
    let mut has_more = use_signal(|| msgs.peek().len() >= PAGE);
    let reply = use_signal(|| None::<Message>);
    let mut seen = use_signal(|| None::<String>);

    // Báo "đã xem" khi có tin mới tới trong lúc đang mở hội thoại: gom ~1 giây, chỉ gửi khi
    // cửa sổ đang được focus, và chỉ khi mốc tin mới nhất đã đổi (không gửi lặp).
    // (Lúc mở hội thoại có tin chưa đọc thì `Ui::open_thread` đã gọi `mark_seen`.)
    let seen_tx = use_coroutine({
        let (backend, id) = (backend.clone(), id.clone());
        move |mut rx: UnboundedReceiver<()>| {
            let (backend, id) = (backend.clone(), id.clone());
            async move {
                let mut marked = latest_incoming(&msgs.peek());
                while rx.next().await.is_some() {
                    sleep(SEEN_DEBOUNCE_MS).await;
                    while !window_focused().await {
                        sleep(SEEN_FOCUS_POLL_MS).await;
                    }
                    while rx.try_recv().is_ok() {}
                    let latest = latest_incoming(&msgs.peek());
                    if latest.is_none() || latest == marked {
                        continue;
                    }
                    marked = latest;
                    // Lỗi không làm phiền người dùng: chỉ là sự kiện "đã xem".
                    let _ = backend.mark_seen(&id).await;
                }
            }
        }
    });

    // Sự kiện tin nhắn của hội thoại này.
    use_future({
        let (backend, id) = (backend.clone(), id.clone());
        move || {
            let (backend, id) = (backend.clone(), id.clone());
            async move {
                let mut rx = backend.events();
                while let Some(ev) = rx.next().await {
                    match ev {
                        AppEvent::MessageUpserted(m) if m.thread_id == id => {
                            let mine = m.is_self;
                            let incoming = !mine && m.status == SendStatus::Sent;
                            msgs.with_mut(|v| upsert(v, *m));
                            if mine {
                                scroll_to_bottom();
                            }
                            if incoming {
                                seen_tx.send(());
                            }
                        }
                        AppEvent::MessageConfirmed {
                            thread_id,
                            local_id,
                            message,
                        } if thread_id == id => msgs.with_mut(|v| {
                            v.retain(|x| x.id != local_id);
                            upsert(v, *message);
                        }),
                        AppEvent::MessageRecalled {
                            thread_id,
                            message_id,
                        } if thread_id == id => msgs.with_mut(|v| {
                            if let Some(m) = v.iter_mut().find(|m| m.id == message_id) {
                                m.recalled = true;
                                m.reactions.clear();
                            }
                        }),
                        AppEvent::MessageDeleted {
                            thread_id,
                            message_id,
                        } if thread_id == id => msgs.with_mut(|v| v.retain(|m| m.id != message_id)),
                        AppEvent::ReactionsChanged {
                            thread_id,
                            message_id,
                        } if thread_id == id => {
                            let shown = msgs.peek().iter().any(|m| m.id == message_id);
                            match backend.message(&message_id) {
                                Some(m) if shown => msgs.with_mut(|v| upsert(v, m)),
                                Some(_) => {} // tin chưa tải (cũ hơn trang đang xem)
                                None => reload(&backend, &id, &mut msgs),
                            }
                        }
                        AppEvent::Seen {
                            thread_id,
                            message_id,
                            ..
                        } if thread_id == id => seen.set(Some(message_id)),
                        _ => {}
                    }
                }
            }
        }
    });

    let mut load_older = {
        let (backend, id) = (backend.clone(), id.clone());
        move || {
            if !*has_more.peek() {
                return;
            }
            let Some(first) = msgs.peek().first().cloned() else {
                has_more.set(false);
                return;
            };
            let older = backend
                .messages(&id, Some(&Cursor::from(&first)), PAGE)
                .unwrap_or_default();
            has_more.set(older.len() >= PAGE);
            if !older.is_empty() {
                msgs.with_mut(|v| {
                    let mut all = older;
                    all.append(v);
                    *v = all;
                });
            }
        }
    };

    let conv = convs.read().iter().find(|c| c.id == id).cloned();
    let group = kind == ThreadKind::Group;
    let title = conv
        .as_ref()
        .map(|c| c.title.clone())
        .or_else(|| backend.user(&id).map(|u| u.display_name))
        .unwrap_or_else(|| id.clone());
    let avatar = conv.as_ref().and_then(|c| c.avatar_url.clone());
    let pinned = conv.as_ref().is_some_and(|c| c.pinned);
    let typing = (ui.typing)().get(&id).cloned();
    let subtitle = if let Some(t) = &typing {
        format!("{} đang soạn tin…", t.name)
    } else if group {
        backend
            .groups()
            .ok()
            .and_then(|gs| gs.into_iter().find(|g| g.id == id))
            .map(|g| format!("{} thành viên", g.member_count))
            .unwrap_or_else(|| "Nhóm".into())
    } else {
        String::new()
    };

    let list = msgs.read();
    let last_own = list.iter().rposition(|m| m.is_self);
    let rows = list.iter().enumerate().map(|(i, m)| {
        let prev = i.checked_sub(1).and_then(|j| list.get(j));
        let next = list.get(i + 1);
        let new_day = prev.is_none_or(|p| !same_local_day(p.sent_at, m.sent_at));
        let first = new_day || prev.is_none_or(|p| !same_cluster(p, m));
        let last =
            next.is_none_or(|n| !same_cluster(m, n) || !same_local_day(m.sent_at, n.sent_at));
        let status = if m.status == SendStatus::Failed {
            Some(Status::Failed)
        } else if Some(i) == last_own && i + 1 == list.len() {
            Some(match m.status {
                SendStatus::Pending => Status::Pending,
                _ if seen().as_deref() == Some(m.id.as_str()) => Status::Seen,
                _ => Status::Sent,
            })
        } else {
            None
        };
        (
            new_day.then(|| day_label(m.sent_at)),
            m.clone(),
            first,
            last,
            status,
        )
    });
    let rows: Vec<_> = rows.collect();
    drop(list);

    let header_btn = "rounded-md p-2 text-gray-600 hover:bg-gray-100";
    let mut show_info = ui.show_info;
    let backend_pin = backend.clone();
    let id_pin = id.clone();

    rsx! {
        main { class: "flex min-w-0 flex-1 flex-col bg-chat-bg",
            header { class: "flex h-[68px] shrink-0 items-center gap-3 border-b border-line bg-white px-4",
                Avatar { name: title.clone(), url: avatar, group }
                div { class: "min-w-0 flex-1",
                    div { class: "truncate text-[17px] font-semibold", "{title}" }
                    if !subtitle.is_empty() {
                        div {
                            class: if typing.is_some() { "truncate text-[13px] italic text-primary" } else { "flex items-center gap-1 text-[13px] text-gray-500" },
                            if typing.is_none() && group {
                                Icon { name: I::Users, size: 14 }
                            }
                            "{subtitle}"
                        }
                    }
                }
                button {
                    class: if pinned { "rounded-md bg-[#e5efff] p-2 text-primary" } else { header_btn },
                    title: if pinned { "Bỏ ghim hội thoại" } else { "Ghim hội thoại" },
                    onclick: move |_| {
                        let backend = backend_pin.clone();
                        let id = id_pin.clone();
                        spawn(async move {
                            if let Err(e) = backend.set_pinned(&id, kind, !pinned).await {
                                ui.toast(e);
                            }
                        });
                    },
                    Icon { name: I::Pin }
                }
                button {
                    class: if show_info() { "rounded-md bg-[#e5efff] p-2 text-primary" } else { header_btn },
                    title: "Thông tin hội thoại",
                    onclick: move |_| show_info.toggle(),
                    Icon { name: I::PanelRight }
                }
            }

            // flex-col-reverse: trình duyệt tự neo ở đáy; chèn tin cũ lên đầu không làm nhảy vị trí.
            div {
                id: SCROLL_ID,
                class: "scroll-thin flex min-h-0 flex-1 flex-col-reverse overflow-y-auto",
                onscroll: move |e| {
                    let from_top = f64::from(e.scroll_height() - e.client_height()) - e.scroll_top().abs();
                    if from_top < 300.0 {
                        load_older();
                    }
                },
                div { class: "flex flex-col px-4 pt-3 pb-2",
                    if has_more() {
                        div { class: "flex justify-center py-3 text-gray-400",
                            Icon { name: I::Spinner, size: 20 }
                        }
                    } else {
                        ThreadStart { title: title.clone(), group }
                    }
                    for (day, m, first, last, status) in rows {
                        Bubble {
                            key: "{m.id}",
                            day,
                            msg: m,
                            group,
                            first,
                            last,
                            status,
                            reply,
                        }
                    }
                    if let Some(t) = typing {
                        TypingRow { name: t.name.clone(), group }
                    }
                }
            }

            Composer { id: id.clone(), kind, title: title.clone(), reply }
        }
    }
}

fn same_cluster(a: &Message, b: &Message) -> bool {
    let system = |m: &Message| matches!(m.content, Content::Unsupported { .. });
    a.sender_id == b.sender_id
        && !system(a)
        && !system(b)
        && (b.sent_at - a.sent_at).whole_seconds() < GROUP_GAP_SECS
}

#[component]
fn ThreadStart(title: String, group: bool) -> Element {
    rsx! {
        div { class: "flex flex-col items-center gap-2 py-6 text-center",
            Avatar { name: title.clone(), size: 72, group }
            div { class: "text-[15px] font-semibold text-gray-800", "{title}" }
            div { class: "text-[12.5px] text-gray-500",
                if group { "Đây là đầu cuộc trò chuyện nhóm" } else { "Đây là đầu cuộc trò chuyện" }
            }
        }
    }
}

#[component]
fn TypingRow(name: String, group: bool) -> Element {
    rsx! {
        div { class: "mt-2 flex items-end gap-2",
            if group {
                Avatar { name: name.clone(), size: 28 }
            }
            div { class: "flex items-center gap-2 rounded-2xl border border-line bg-white px-3 py-2 text-[13px] text-gray-500 shadow-sm",
                span { class: "flex gap-1",
                    span { class: "typing-dot" }
                    span { class: "typing-dot [animation-delay:150ms]" }
                    span { class: "typing-dot [animation-delay:300ms]" }
                }
                "{name} đang soạn tin…"
            }
        }
    }
}
