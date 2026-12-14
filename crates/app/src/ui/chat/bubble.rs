//! Một dòng tin nhắn: ảnh đại diện, bong bóng, trích dẫn, reaction, trạng thái, thao tác khi rê chuột.
//! Album (`album` ≥ 2 ảnh) hiển thị thành một lưới; thu hồi / xoá áp cho cả album.

use dioxus::prelude::*;
use shared::model::{Content, Message, SendStatus, Urgency};

use super::content::{AlbumGrid, MessageContent, is_bare};
use crate::icons::{I, Icon};
use crate::ui::avatar::Avatar;
use crate::ui::format::{clock, ttl_left};
use crate::ui::media::{save_to_disk, saveable};
use crate::ui::state::{use_backend, use_ui};
use crate::util::sleep;

pub const QUICK_REACTIONS: [&str; 6] = ["👍", "❤️", "😆", "😮", "😢", "😡"];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Status {
    Pending,
    Sent,
    Seen,
    Failed,
}

#[component]
pub fn Bubble(
    day: Option<String>,
    msg: Message,
    /// Các ảnh của album (kể cả `msg` ở đầu); rỗng = tin thường.
    #[props(default)]
    album: Vec<Message>,
    group: bool,
    first: bool,
    last: bool,
    status: Option<Status>,
    reply: Signal<Option<Message>>,
) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut menu = use_signal(|| false);
    // Đang gửi lại tin lỗi (chặn bấm nhiều lần).
    let mut sending = use_signal(|| false);
    let mut reply = reply;
    let own = backend.own_id();
    let mine = msg.is_self;

    let is_album = album.len() > 1;
    let album_captioned = album.iter().any(|m| !is_bare(&m.content));
    let bare = if is_album {
        !album_captioned
    } else {
        !msg.recalled && msg.quote.is_none() && is_bare(&msg.content)
    };
    // Tin chịu tác động của thu hồi / xoá: cả album hoặc một tin.
    let targets = if is_album {
        album.clone()
    } else {
        vec![msg.clone()]
    };
    let row = if mine { "flex-row-reverse" } else { "flex-row" };
    let col = if mine { "items-end" } else { "items-start" };
    let gap = if first { "mt-3" } else { "mt-0.5" };
    let frame = if mine {
        "bg-bubble-mine border-[#c7dcff] dark:border-[#24497c]"
    } else {
        "bg-surface border-line"
    };
    let show_avatar = group && !mine;
    let name = msg
        .sender_name
        .clone()
        .unwrap_or_else(|| msg.sender_id.clone());
    let time = clock(msg.sent_at);

    // Hành động — mỗi closure tự sao chép dữ liệu nó cần.
    let react = {
        let backend = backend.clone();
        let msg = msg.clone();
        move |emoji: &'static str| {
            let backend = backend.clone();
            let msg = msg.clone();
            move |_: MouseEvent| {
                let backend = backend.clone();
                let msg = msg.clone();
                spawn(async move {
                    if let Err(e) = backend.react(msg, emoji).await {
                        ui.toast(e);
                    }
                });
            }
        }
    };
    let recall = {
        let backend = backend.clone();
        let targets = targets.clone();
        move |_: MouseEvent| {
            menu.set(false);
            let backend = backend.clone();
            let targets = targets.clone();
            ui.spawn_app(async move {
                for m in targets {
                    if let Err(e) = backend.recall(m).await {
                        ui.toast(format!("Không thu hồi được: {e}"));
                        break;
                    }
                }
            });
        }
    };
    let delete = {
        let backend = backend.clone();
        let targets = targets.clone();
        move |_: MouseEvent| {
            menu.set(false);
            let backend = backend.clone();
            let targets = targets.clone();
            ui.spawn_app(async move {
                for m in targets {
                    if let Err(e) = backend.delete_for_me(m).await {
                        ui.toast(format!("Không xoá được: {e}"));
                        break;
                    }
                }
            });
        }
    };
    let resend = {
        let backend = backend.clone();
        let msg = msg.clone();
        move |_: MouseEvent| {
            if *sending.peek() {
                return;
            }
            sending.set(true);
            let backend = backend.clone();
            let msg = msg.clone();
            // Chạy ở scope của App: bản lỗi bị xoá ngay khi gửi lại → bong bóng này biến mất,
            // task thuộc nó sẽ bị huỷ giữa chừng.
            ui.spawn_app(async move {
                let res = backend.resend(msg).await;
                // Bong bóng có thể đã bị gỡ (thành công) → signal không còn.
                if let Ok(mut s) = sending.try_write() {
                    *s = false;
                }
                if let Err(e) = res {
                    ui.toast(format!("Gửi lại không thành công: {e}"));
                }
            });
        }
    };
    let copy_text = match &msg.content {
        Content::Text { text } if !msg.recalled => Some(text.clone()),
        _ => None,
    };
    let msg_for_reply = msg.clone();
    let can_act = targets
        .iter()
        .all(|m| !m.recalled && m.status == SendStatus::Sent);
    // Chỉ chuyển tiếp được tin chữ (giới hạn của `nhan-core`).
    let can_forward = can_act && copy_text.is_some();
    let can_resend = mine && msg.status == SendStatus::Failed && copy_text.is_some();
    let msg_for_forward = msg.clone();
    let mut forward = ui.forward;
    // Ảnh / tệp / video lưu về máy được.
    // (Album: lưu từng ảnh trong trình xem ảnh.)
    let save = (!is_album)
        .then(|| saveable(&msg))
        .flatten()
        .map(|(url, name)| {
            let backend = backend.clone();
            move |_: MouseEvent| {
                menu.set(false);
                save_to_disk(backend.clone(), ui, url.clone(), name.clone());
            }
        });
    let sender_id = msg.sender_id.clone();
    let sender_id2 = msg.sender_id.clone();

    rsx! {
        if let Some(label) = day {
            div { class: "my-3 flex justify-center",
                span { class: "rounded-full bg-black/20 px-3 py-0.5 text-xs font-medium text-white", "{label}" }
            }
        }
        div { class: "group/msg flex {row} items-start gap-2 {gap}",
            if show_avatar {
                div { class: "w-9 shrink-0",
                    if first {
                        button {
                            class: "rounded-full",
                            title: "Xem trang cá nhân",
                            onclick: move |_| ui.open_profile(&sender_id),
                            Avatar { name: name.clone(), url: backend.user(&msg.sender_id).and_then(|u| u.avatar_url), size: 36 }
                        }
                    }
                }
            }
            div { class: "flex max-w-[min(70%,560px)] min-w-0 flex-col {col}",
                if show_avatar && first {
                    button {
                        class: "mb-0.5 px-1 text-left text-[12px] text-gray-500 hover:text-primary hover:underline",
                        title: "Xem trang cá nhân",
                        onclick: move |_| ui.open_profile(&sender_id2),
                        "{name}"
                    }
                }
                div { class: "flex items-center gap-1.5 {row}",
                    // Bong bóng
                    // `id` để "Tìm trong hội thoại" cuộn tới và nháy sáng tin này.
                    div { id: "msg-{msg.id}", class: "relative min-w-0",
                        if is_album && bare {
                            AlbumGrid { msgs: album.clone(), time: last.then(|| time.clone()) }
                        } else if bare {
                            MessageContent { msg: msg.clone(), bare: true, time: last.then(|| time.clone()) }
                        } else {
                            div { class: "rounded-lg border px-3 py-2 shadow-[0_1px_1px_rgba(0,0,0,0.04)] {frame}",
                                if msg.urgency != Urgency::Normal && !msg.recalled {
                                    UrgencyTag { urgency: msg.urgency }
                                }
                                if let Some(q) = &msg.quote {
                                    if !msg.recalled {
                                        div { class: "mb-1.5 rounded-r border-l-2 border-primary bg-black/[0.04] px-2 py-1",
                                            div { class: "text-[12.5px] font-semibold text-gray-800",
                                                {q.sender_name.clone().unwrap_or_else(|| q.sender_id.clone())}
                                            }
                                            div { class: "line-clamp-2 text-[13px] text-gray-600", "{q.text}" }
                                        }
                                    }
                                }
                                if msg.recalled {
                                    div { class: "flex items-center gap-1.5 text-[14px] italic text-gray-500",
                                        Icon { name: I::Undo, size: 14 }
                                        "Tin nhắn đã được thu hồi"
                                    }
                                } else if is_album {
                                    AlbumGrid { msgs: album.clone() }
                                } else {
                                    MessageContent { msg: msg.clone(), bare: false }
                                }
                                if msg.ttl_ms.is_some() && !msg.recalled {
                                    div { class: "mt-1 flex items-center gap-2 text-[11px] text-gray-500",
                                        TtlTag { msg: msg.clone() }
                                        if last {
                                            span { "{time}" }
                                        }
                                    }
                                } else if last {
                                    div { class: "mt-1 text-[11px] text-gray-500", "{time}" }
                                }
                            }
                        }
                        if !msg.reactions.is_empty() {
                            Reactions { msg: msg.clone(), own: own.clone(), mine }
                        }
                    }
                    // Thao tác khi rê chuột
                    div {
                        class: "relative flex shrink-0 items-center gap-0.5 opacity-0 transition group-hover/msg:opacity-100",
                        class: if menu() { "opacity-100" },
                        if can_act {
                            ActionBtn {
                                icon: I::Reply,
                                title: "Trả lời",
                                onclick: move |_| reply.set(Some(msg_for_reply.clone())),
                            }
                            div { class: "group/react relative",
                                ActionBtn { icon: I::SmilePlus, title: "Bày tỏ cảm xúc", onclick: move |_| {} }
                                div { class: "absolute bottom-full left-1/2 z-20 hidden -translate-x-1/2 pb-1.5 group-hover/react:block",
                                    div { class: "flex gap-0.5 rounded-full border border-line bg-surface px-1.5 py-1 shadow-lg",
                                        for e in QUICK_REACTIONS {
                                            button {
                                                key: "{e}",
                                                class: "rounded-full px-1 text-[20px] leading-7 transition hover:scale-125",
                                                onclick: react(e),
                                                "{e}"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        ActionBtn { icon: I::More, title: "Thêm", onclick: move |_| menu.toggle() }
                        if menu() {
                            div { class: "fixed inset-0 z-30", onclick: move |_| menu.set(false) }
                            div {
                                class: "absolute bottom-full z-40 mb-1 w-48 overflow-hidden rounded-lg border border-line bg-surface py-1 text-[14px] text-gray-800 shadow-xl",
                                class: if mine { "right-0" } else { "left-0" },
                                if let Some(text) = copy_text.clone() {
                                    MenuItem {
                                        icon: I::File,
                                        label: "Sao chép",
                                        onclick: move |_| {
                                            menu.set(false);
                                            crate::util::copy_text(&text);
                                        },
                                    }
                                }
                                if can_forward {
                                    MenuItem {
                                        icon: I::Forward,
                                        label: "Chuyển tiếp",
                                        onclick: move |_| {
                                            menu.set(false);
                                            forward.set(Some(msg_for_forward.clone()));
                                        },
                                    }
                                }
                                if let Some(save) = save {
                                    MenuItem { icon: I::Download, label: "Lưu về máy", onclick: save }
                                }
                                if mine && can_act {
                                    MenuItem { icon: I::Undo, label: "Thu hồi", onclick: recall }
                                }
                                MenuItem { icon: I::Trash, label: "Xoá ở phía tôi", danger: true, onclick: delete }
                            }
                        }
                    }
                }
                if let Some(s) = status {
                    div { class: "flex items-center gap-2",
                        StatusLine { status: s }
                        if can_resend && s == Status::Failed {
                            button {
                                class: "mt-1 flex items-center gap-1 rounded px-1 text-[11.5px] font-semibold text-primary hover:bg-primary-soft",
                                title: "Gửi lại tin nhắn này",
                                onclick: resend,
                                Icon { name: I::Refresh, size: 12, stroke: 2.5 }
                                "Gửi lại"
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Nhãn "Quan trọng" (cam) / "Khẩn cấp" (đỏ) ở đầu bong bóng.
#[component]
fn UrgencyTag(urgency: Urgency) -> Element {
    let (class, text) = match urgency {
        Urgency::Urgent => ("bg-red-600 text-white dark:bg-red-500", "KHẨN CẤP"),
        _ => ("bg-[#f27806] text-white", "QUAN TRỌNG"),
    };
    rsx! {
        div { class: "mb-1.5 flex", "data-urgency": "{text}",
            span { class: "flex items-center gap-1 rounded px-1.5 py-px text-[10.5px] font-bold tracking-wide {class}",
                Icon { name: I::Flag, size: 11, stroke: 2.5 }
                "{text}"
            }
        }
    }
}

/// Đồng hồ cát + thời gian còn lại của tin tự huỷ (cập nhật mỗi giây).
#[component]
fn TtlTag(msg: Message) -> Element {
    let mut tick = use_signal(|| 0u64);
    use_future(move || async move {
        loop {
            sleep(1000).await;
            *tick.write() += 1;
        }
    });
    let _ = tick();
    let left = ttl_left(&msg).unwrap_or_default();
    rsx! {
        span { class: "flex items-center gap-0.5 font-medium text-amber-700 dark:text-amber-800", title: "Tin tự huỷ", "data-ttl": "1",
            Icon { name: I::Hourglass, size: 11 }
            "{left}"
        }
    }
}

#[component]
fn ActionBtn(icon: I, title: String, onclick: EventHandler<MouseEvent>) -> Element {
    rsx! {
        button {
            class: "flex h-7 w-7 items-center justify-center rounded-full bg-white/90 text-gray-500 shadow-sm ring-1 ring-black/5 hover:bg-surface hover:text-primary",
            title: "{title}",
            onclick: move |e| onclick.call(e),
            Icon { name: icon, size: 15 }
        }
    }
}

#[component]
fn MenuItem(
    icon: I,
    label: String,
    #[props(default = false)] danger: bool,
    onclick: EventHandler<MouseEvent>,
) -> Element {
    let color = if danger {
        "text-red-600 hover:bg-red-50"
    } else {
        "hover:bg-gray-100"
    };
    rsx! {
        button {
            class: "flex w-full items-center gap-2.5 px-3 py-2 text-left {color}",
            onclick: move |e| onclick.call(e),
            Icon { name: icon, size: 16 }
            "{label}"
        }
    }
}

#[component]
fn Reactions(msg: Message, own: Option<String>, mine: bool) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let side = if mine {
        "justify-end pr-2"
    } else {
        "justify-start pl-2"
    };
    let total: usize = msg.reactions.iter().map(|r| r.user_ids.len()).sum();
    rsx! {
        div { class: "relative z-10 -mt-2 flex {side}",
            div { class: "flex items-center gap-0.5 rounded-full border border-line bg-surface px-1.5 py-0.5 text-[12px] shadow-sm",
                for r in msg.reactions.clone() {
                    {
                        let reacted = own.as_ref().is_some_and(|o| r.user_ids.contains(o));
                        let backend = backend.clone();
                        let m = msg.clone();
                        let emoji = r.emoji.clone();
                        rsx! {
                            button {
                                key: "{r.emoji}",
                                class: if reacted { "rounded-full bg-primary-soft px-0.5" } else { "px-0.5" },
                                title: if reacted { "Bỏ cảm xúc" } else { "Thả cảm xúc" },
                                onclick: move |_| {
                                    let backend = backend.clone();
                                    let m = m.clone();
                                    let emoji = emoji.clone();
                                    spawn(async move {
                                        if let Err(e) = backend.react(m, &emoji).await {
                                            ui.toast(e);
                                        }
                                    });
                                },
                                "{r.emoji}"
                            }
                        }
                    }
                }
                if total > 1 {
                    span { class: "pl-0.5 pr-0.5 text-gray-500", "{total}" }
                }
            }
        }
    }
}

#[component]
fn StatusLine(status: Status) -> Element {
    let (icon, class, text) = match status {
        Status::Pending => (I::Clock, "text-gray-500", "Đang gửi"),
        Status::Sent => (I::Check, "text-gray-500", "Đã gửi"),
        Status::Seen => (I::CheckCheck, "text-primary", "Đã xem"),
        Status::Failed => (I::Alert, "text-red-600", "Gửi không thành công"),
    };
    rsx! {
        div { class: "mt-1 flex items-center gap-1 px-1 text-[11.5px] {class}",
            Icon { name: icon, size: 12, stroke: 2.5 }
            "{text}"
        }
    }
}
