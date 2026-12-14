//! Thanh ghim trên đầu khung chat nhóm: mục ghim mới nhất của bảng tin (tin ghim / ghi chú),
//! bấm → nhảy tới tin (tải dần tin cũ như "Tìm trong hội thoại") hoặc mở bảng tin ở panel thông
//! tin. Nhiều mục → nút "+N" mở danh sách. Đọc lại khi có `AppEvent::GroupChanged` (`group_rev`).

use dioxus::prelude::*;
use shared::model::BoardItem;

use crate::icons::{I, Icon};
use crate::ui::state::{use_backend, use_ui};

/// Mục hiện trên thanh ghim (bình chọn chỉ ở bảng tin).
fn pinned_items(board: Vec<BoardItem>) -> Vec<BoardItem> {
    board
        .into_iter()
        .filter(|b| matches!(b, BoardItem::PinnedMessage { .. } | BoardItem::Note { .. }))
        .collect()
}

/// Mở panel thông tin và cuộn tới bảng tin nhóm.
fn open_board(mut show_info: Signal<bool>) {
    show_info.set(true);
    let _ = document::eval(
        "let n = 0; const go = () => { const el = document.querySelector('[data-board]'); \
         if (!el) { if (n++ < 30) setTimeout(go, 50); return; } \
         el.scrollIntoView({ block: 'start', behavior: 'smooth' }); }; go();",
    );
}

#[component]
pub fn PinnedBar(group_id: String, on_jump: EventHandler<String>) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut items = use_signal(Vec::<BoardItem>::new);
    let mut expanded = use_signal(|| false);
    let own = backend.own_id();
    use_effect({
        let (backend, gid) = (backend.clone(), group_id.clone());
        move || {
            let _ = (ui.group_rev)();
            let (backend, gid) = (backend.clone(), gid.clone());
            spawn(async move {
                // Lỗi (mất mạng...) → giữ danh sách cũ, không làm phiền.
                if let Ok(board) = backend.group_board(&gid).await {
                    items.set(pinned_items(board));
                }
            });
        }
    });
    let list = items();
    if list.is_empty() {
        return rsx! {};
    }
    let n = list.len();
    let name_of = move |id: &str| -> String {
        if own.as_deref() == Some(id) {
            "Bạn".into()
        } else {
            backend
                .user(id)
                .map(|u| u.display_name)
                .unwrap_or_else(|| id.to_string())
        }
    };
    // (icon, nhãn, nội dung, id tin để nhảy tới)
    let view = |b: &BoardItem| -> (I, String, String, Option<String>) {
        match b {
            BoardItem::PinnedMessage {
                message_id,
                sender_id,
                preview,
            } => (
                I::Pin,
                format!("Tin ghim · {}", name_of(sender_id)),
                preview.clone(),
                Some(message_id.clone()),
            ),
            BoardItem::Note { title, .. } => (I::Note, "Ghi chú".into(), title.clone(), None),
            BoardItem::Poll { question, .. } => {
                (I::Chart, "Bình chọn".into(), question.clone(), None)
            }
        }
    };
    let rows: Vec<(I, String, String, Option<String>)> = list.iter().map(view).collect();
    let (icon, label, text, target) = rows[0].clone();
    let show_info = ui.show_info;
    let activate = move |target: Option<String>| match target {
        Some(id) => on_jump.call(id),
        None => open_board(show_info),
    };
    rsx! {
        div { class: "relative z-10 shrink-0 border-b border-line bg-surface", "data-testid": "pinned-bar",
            div { class: "relative z-20 flex h-[52px] items-center gap-2 bg-surface px-3",
                button {
                    class: "flex min-w-0 flex-1 items-center gap-2.5 rounded-md px-1.5 py-1 text-left hover:bg-gray-100",
                    title: if target.is_some() { "Xem tin nhắn trong hội thoại" } else { "Mở bảng tin nhóm" },
                    onclick: move |_| activate(target.clone()),
                    span { class: "flex h-8 w-8 shrink-0 items-center justify-center rounded-full bg-primary-soft text-primary",
                        Icon { name: icon, size: 15 }
                    }
                    span { class: "min-w-0 flex-1",
                        span { class: "block truncate text-[12px] text-gray-500", "{label}" }
                        span { class: "block truncate text-[13.5px] text-gray-900", "{text}" }
                    }
                }
                if n > 1 {
                    button {
                        class: "flex h-7 shrink-0 items-center gap-1 rounded-full border border-line px-2.5 text-[12.5px] font-medium text-gray-700 hover:bg-gray-100",
                        title: if expanded() { "Thu gọn" } else { "Xem tất cả mục ghim" },
                        aria_expanded: expanded(),
                        onclick: move |_| expanded.toggle(),
                        "+{n - 1} ghim"
                        Icon { name: I::ChevronDown, size: 14, class: if expanded() { "rotate-180" } else { "" } }
                    }
                }
                button {
                    class: "shrink-0 rounded-md p-1.5 text-gray-500 hover:bg-gray-100 hover:text-primary",
                    title: "Mở bảng tin nhóm",
                    onclick: move |_| open_board(show_info),
                    Icon { name: I::Board, size: 17 }
                }
            }
            if expanded() {
                div { class: "fixed inset-0 z-10", onclick: move |_| expanded.set(false) }
                div {
                    class: "scroll-thin absolute inset-x-3 top-full z-30 mt-1 max-h-[320px] overflow-y-auto rounded-lg border border-line bg-surface py-1 shadow-xl",
                    role: "list",
                    div { class: "px-3 pt-1.5 pb-1 text-[12px] font-semibold text-gray-500", "Danh sách ghim ({n})" }
                    for (i, (icon, label, text, target)) in rows.into_iter().enumerate() {
                        {
                            rsx! {
                                button {
                                    key: "{i}",
                                    class: "flex w-full items-start gap-2.5 px-3 py-2 text-left hover:bg-gray-100",
                                    role: "listitem",
                                    onclick: move |_| {
                                        expanded.set(false);
                                        activate(target.clone());
                                    },
                                    span { class: "mt-0.5 flex h-7 w-7 shrink-0 items-center justify-center rounded-full bg-primary-soft text-primary",
                                        Icon { name: icon, size: 14 }
                                    }
                                    span { class: "min-w-0 flex-1",
                                        span { class: "block text-[12px] text-gray-500", "{label}" }
                                        span { class: "line-clamp-2 block text-[13.5px] text-gray-900", "{text}" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polls_stay_on_board_only() {
        let board = vec![
            BoardItem::Poll {
                poll_id: 1,
                question: "?".into(),
            },
            BoardItem::PinnedMessage {
                message_id: "m1".into(),
                sender_id: "u".into(),
                preview: "hi".into(),
            },
            BoardItem::Note {
                id: "n".into(),
                title: "ghi chú".into(),
                creator_id: None,
                created_at: None,
            },
        ];
        let got = pinned_items(board);
        assert_eq!(got.len(), 2);
        assert!(matches!(got[0], BoardItem::PinnedMessage { .. }));
    }
}
