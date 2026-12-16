//! Cột danh sách hội thoại: tìm kiếm (gõ đúng mã PIN → hiện trò chuyện ẩn), bộ lọc Tất cả /
//! Chưa đọc / theo thẻ phân loại, mục hội thoại (thẻ màu, tắt thông báo có hạn, tin tự xoá, đánh
//! dấu chưa đọc), mục "Lưu trữ" thu gọn ở cuối, menu ngữ cảnh (ghim, đánh dấu đã đọc / chưa đọc,
//! phân loại, tắt thông báo theo thời hạn, tin tự xoá, lưu trữ, ẩn trò chuyện, xoá hội thoại).

use dioxus::prelude::*;
use shared::model::{Conversation, Label, Message, MuteFor, ThreadKind, User};

use super::avatar::Avatar;
use super::format::{conversation_preview, is_muted, list_time, mute_label, preview_text};
use super::hidden::{PinDialog, PinMode, hide_now, valid_pin};
use super::people::ConfirmDialog;
use super::state::{Dialog, OpenThread, use_backend, use_convs, use_ui};
use super::update::UpdateNotice;
use crate::backend::{BoxFut, SharedBackend};
use crate::icons::{I, Icon};
use crate::util::fold;

const DAY_MS: u64 = 24 * 60 * 60 * 1000;
/// Lựa chọn "Tin tự xoá" (như Zalo).
pub const AUTO_DELETE: [(Option<u64>, &str); 4] = [
    (None, "Không bao giờ"),
    (Some(DAY_MS), "1 ngày"),
    (Some(7 * DAY_MS), "7 ngày"),
    (Some(14 * DAY_MS), "14 ngày"),
];
/// Lựa chọn "Tắt thông báo".
pub const MUTE_OPTIONS: [(MuteFor, &str); 4] = [
    (MuteFor::OneHour, "Trong 1 giờ"),
    (MuteFor::FourHours, "Trong 4 giờ"),
    (MuteFor::Until8Am, "Cho đến 8:00 sáng"),
    (MuteFor::Forever, "Cho đến khi được mở lại"),
];

/// Bộ lọc danh sách hội thoại.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Filter {
    All,
    Unread,
    Label(i64),
}

/// Menu ngữ cảnh đang mở: hội thoại + toạ độ (px, theo cửa sổ).
#[derive(Clone, PartialEq, Debug)]
struct MenuAt {
    id: String,
    x: f64,
    y: f64,
}

/// Hộp thoại mở từ menu.
#[derive(Clone, PartialEq, Debug)]
enum ConvDialog {
    Delete(Conversation),
    SetPin(Conversation),
}

/// Thẻ phân loại của một hội thoại (mỗi hội thoại tối đa một thẻ).
fn label_of<'a>(labels: &'a [Label], thread_id: &str) -> Option<&'a Label> {
    labels
        .iter()
        .find(|l| l.thread_ids.iter().any(|t| t == thread_id))
}

/// Màu "#rrggbb" an toàn để chèn vào style (sai dạng → xám).
fn safe_color(c: &str) -> &str {
    let ok = c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|x| x.is_ascii_hexdigit());
    if ok { c } else { "#8e96a1" }
}

/// Có tin chưa đọc (đếm được hoặc "đánh dấu chưa đọc").
fn has_unread(c: &Conversation) -> bool {
    c.unread_count > 0 || c.flags.marked_unread
}

/// Hội thoại được hiện (trò chuyện ẩn chỉ hiện khi đã mở khoá bằng mã PIN).
pub fn visible(c: &Conversation, unlocked: bool) -> bool {
    !c.flags.hidden || unlocked
}

#[component]
pub fn ConversationList() -> Element {
    let convs = use_convs();
    let backend = use_backend();
    let ui = use_ui();
    let mut dialog = ui.dialog;
    let mut query = use_signal(String::new);
    let mut filter = use_signal(|| Filter::All);
    let mut menu = use_signal(|| None::<MenuAt>);
    let mut conv_dialog = use_signal(|| None::<ConvDialog>);
    let mut archive_open = use_signal(|| false);
    let mut unlocked = ui.hidden_unlocked;
    // Thẻ phân loại (đọc lại khi danh sách hội thoại / thẻ đổi).
    let labels = use_memo({
        let backend = backend.clone();
        move || {
            (ui.conv_rev)();
            backend.labels()
        }
    });

    let q = query();
    let searching = !q.trim().is_empty();
    let current = match filter() {
        // Thẻ vừa bị xoá → về "Tất cả".
        Filter::Label(id) if !labels.read().iter().any(|l| l.id == id) => Filter::All,
        f => f,
    };
    let open_hidden = unlocked();
    let all: Vec<Conversation> = convs
        .read()
        .iter()
        .filter(|c| visible(c, open_hidden))
        .cloned()
        .collect();
    let matches_filter = |c: &Conversation| match current {
        Filter::All => true,
        Filter::Unread => has_unread(c),
        Filter::Label(id) => label_of(&labels.read(), &c.id).is_some_and(|l| l.id == id),
    };
    let items: Vec<Conversation> = all
        .iter()
        .filter(|c| !c.flags.archived && matches_filter(c))
        .cloned()
        .collect();
    let archived: Vec<Conversation> = all
        .iter()
        .filter(|c| c.flags.archived && matches_filter(c))
        .cloned()
        .collect();
    let archived_unread = archived.iter().filter(|c| has_unread(c)).count();
    let n_hidden = all.iter().filter(|c| c.flags.hidden).count();
    let chip = |active: bool| {
        if active {
            "flex h-7 shrink-0 items-center gap-1.5 rounded-full bg-primary-soft px-3 font-semibold text-primary"
        } else {
            "flex h-7 shrink-0 items-center gap-1.5 rounded-full bg-gray-100 px-3 text-gray-600 hover:bg-gray-200 hover:text-gray-800"
        }
    };
    let empty_text = match current {
        Filter::All => "Chưa có hội thoại nào".to_string(),
        Filter::Unread => "Không có hội thoại chưa đọc".to_string(),
        Filter::Label(id) => {
            let name = labels
                .read()
                .iter()
                .find(|l| l.id == id)
                .map(|l| l.text.clone())
                .unwrap_or_default();
            format!("Chưa có hội thoại nào trong thẻ “{name}”")
        }
    };
    let menu_conv = menu().and_then(|m| {
        convs
            .read()
            .iter()
            .find(|c| c.id == m.id)
            .cloned()
            .map(|c| (c, m))
    });

    rsx! {
        aside { class: "flex w-[344px] shrink-0 flex-col border-r border-line bg-surface",
            div { class: "flex items-center gap-2 px-4 pt-4 pb-3",
                div { class: "flex h-8 flex-1 items-center gap-2 rounded-md bg-gray-100 px-2 text-gray-500 focus-within:bg-surface focus-within:ring-1 focus-within:ring-primary",
                    Icon { name: I::Search, size: 16 }
                    input {
                        id: "conv-search",
                        class: "w-full bg-transparent text-[14px] text-gray-900 outline-none placeholder:text-gray-500",
                        placeholder: "Tìm kiếm",
                        value: "{q}",
                        oninput: move |e| query.set(e.value()),
                        onkeydown: move |e| {
                            if e.key() == Key::Escape {
                                query.set(String::new());
                            }
                        },
                    }
                    if searching {
                        button {
                            class: "rounded-full p-0.5 text-gray-500 hover:bg-gray-200",
                            title: "Xoá",
                            onclick: move |_| query.set(String::new()),
                            Icon { name: I::X, size: 14 }
                        }
                    }
                }
                button {
                    class: "rounded-md p-1.5 text-gray-600 hover:bg-gray-100 hover:text-primary",
                    title: "Thêm bạn",
                    onclick: move |_| dialog.set(Some(Dialog::AddFriend)),
                    Icon { name: I::UserPlus, size: 18 }
                }
                button {
                    class: "rounded-md p-1.5 text-gray-600 hover:bg-gray-100 hover:text-primary",
                    title: "Tạo nhóm",
                    onclick: move |_| dialog.set(Some(Dialog::CreateGroup)),
                    Icon { name: I::UsersPlus, size: 18 }
                }
            }
            if searching {
                SearchResults { query: q.clone(), on_pick: move |_| query.set(String::new()) }
            } else {
                div {
                    class: "scroll-thin flex gap-1.5 overflow-x-auto border-b border-line px-4 pb-2.5 text-[13px]",
                    role: "tablist",
                    aria_label: "Lọc hội thoại",
                    button { class: chip(current == Filter::All), role: "tab", aria_selected: current == Filter::All, onclick: move |_| filter.set(Filter::All), "Tất cả" }
                    button { class: chip(current == Filter::Unread), role: "tab", aria_selected: current == Filter::Unread, onclick: move |_| filter.set(Filter::Unread), "Chưa đọc" }
                    for l in labels() {
                        {
                            let active = current == Filter::Label(l.id);
                            let color = safe_color(&l.color).to_string();
                            rsx! {
                                button {
                                    key: "{l.id}",
                                    class: chip(active),
                                    role: "tab",
                                    aria_selected: active,
                                    "data-label": "{l.id}",
                                    onclick: move |_| filter.set(Filter::Label(l.id)),
                                    span { class: "h-2 w-2 rounded-full", style: "background:{color}" }
                                    "{l.text}"
                                }
                            }
                        }
                    }
                }
                if open_hidden && n_hidden > 0 {
                    div {
                        class: "flex items-center gap-2 border-b border-line bg-amber-50 px-4 py-2 text-[12.5px] text-amber-800",
                        "data-testid": "hidden-banner",
                        Icon { name: I::EyeOff, size: 14 }
                        span { class: "flex-1", "Đang hiện {n_hidden} trò chuyện ẩn" }
                        button {
                            class: "flex items-center gap-1 rounded px-1.5 py-0.5 font-semibold hover:bg-black/5 dark:hover:bg-white/10",
                            onclick: move |_| {
                                unlocked.set(false);
                                let hidden_open = ui
                                    .open
                                    .peek()
                                    .as_ref()
                                    .is_some_and(|t| convs.peek().iter().any(|c| c.id == t.id && c.flags.hidden));
                                if hidden_open {
                                    ui.open_thread(&backend, None);
                                }
                            },
                            Icon { name: I::Lock, size: 13 }
                            "Khoá lại"
                        }
                    }
                }
                div { class: "scroll-thin flex-1 overflow-y-auto", "data-testid": "conv-list",
                    if items.is_empty() && archived.is_empty() {
                        div { class: "px-6 py-10 text-center text-[13px] text-gray-500", "{empty_text}" }
                    }
                    for c in items {
                        {
                            let label = label_of(&labels.read(), &c.id).cloned();
                            rsx! {
                                ConversationItem { key: "{c.id}", conv: c, label, menu }
                            }
                        }
                    }
                    if !archived.is_empty() {
                        button {
                            class: "flex h-14 w-full items-center gap-3 border-t border-line px-4 text-left hover:bg-gray-100",
                            "data-testid": "archived-toggle",
                            aria_expanded: archive_open(),
                            onclick: move |_| {
                                archive_open.toggle();
                                if archive_open() {
                                    // Mở ra ở cuối danh sách → cuộn xuống cho thấy.
                                    let _ = document::eval(
                                        "setTimeout(() => document.querySelector('[data-testid=archived-list]')\
                                         ?.scrollIntoView({block: 'nearest', behavior: 'smooth'}), 30);",
                                    );
                                }
                            },
                            span { class: "flex h-10 w-10 items-center justify-center rounded-full bg-gray-100 text-gray-600",
                                Icon { name: I::Archive, size: 18 }
                            }
                            span { class: "min-w-0 flex-1",
                                span { class: "block text-[14.5px] font-medium text-gray-900", "Lưu trữ" }
                                span { class: "block text-[12.5px] text-gray-500",
                                    "{archived.len()} hội thoại"
                                    if archived_unread > 0 {
                                        " · {archived_unread} chưa đọc"
                                    }
                                }
                            }
                            Icon { name: I::ChevronDown, size: 16, class: if archive_open() { "rotate-180 text-gray-500" } else { "text-gray-500" } }
                        }
                        if archive_open() {
                            div { class: "bg-gray-50/60", "data-testid": "archived-list",
                                for c in archived {
                                    {
                                        let label = label_of(&labels.read(), &c.id).cloned();
                                        rsx! {
                                            ConversationItem { key: "a-{c.id}", conv: c, label, menu }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            UpdateNotice {}
        }
        if let Some((c, at)) = menu_conv {
            ConvMenu {
                key: "{c.id}",
                conv: c.clone(),
                labels: labels(),
                x: at.x,
                y: at.y,
                on_close: move |_| menu.set(None),
                on_dialog: move |d| {
                    menu.set(None);
                    conv_dialog.set(Some(d));
                },
            }
        }
        match conv_dialog() {
            Some(ConvDialog::Delete(c)) => rsx! {
                DeleteConversation { conv: c, on_close: move |_| conv_dialog.set(None) }
            },
            Some(ConvDialog::SetPin(c)) => rsx! {
                PinDialog {
                    mode: PinMode::Set { hide: Some((c.id.clone(), c.kind)) },
                    on_close: move |_| conv_dialog.set(None),
                }
            },
            None => rsx! {},
        }
    }
}

#[component]
fn ConversationItem(
    conv: Conversation,
    label: Option<Label>,
    menu: Signal<Option<MenuAt>>,
) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut menu = menu;
    let active = (ui.open)().is_some_and(|t| t.id == conv.id);
    let typing = (ui.typing)().get(&conv.id).cloned();
    let menu_open = menu().is_some_and(|m| m.id == conv.id);
    let unread = conv.unread_count;
    let marked = conv.flags.marked_unread && unread == 0;
    let muted = is_muted(&conv);

    let bg = if active {
        "bg-primary-soft"
    } else {
        "hover:bg-gray-100"
    };
    let title_class = if unread > 0 || marked {
        "font-semibold text-gray-900"
    } else {
        "text-gray-900"
    };
    let preview_class = if (unread > 0 || marked) && !muted {
        "font-medium text-gray-900"
    } else {
        "text-gray-500"
    };
    let badge = if muted { "bg-gray-400" } else { "bg-[#fa3e3e]" };
    let time = conv.last_activity.map(list_time).unwrap_or_default();
    let preview = conversation_preview(&conv);
    let unread_text = if unread > 99 {
        "99+".to_string()
    } else {
        unread.to_string()
    };
    let mute_title = format!("Đã tắt thông báo — {}", mute_label(&conv));

    let open = {
        let backend = backend.clone();
        let id = conv.id.clone();
        let kind = conv.kind;
        move |_: MouseEvent| {
            ui.open_thread(
                &backend,
                Some(OpenThread {
                    id: id.clone(),
                    kind,
                }),
            );
        }
    };
    let id_for_menu = conv.id.clone();
    let id_for_ctx = conv.id.clone();

    rsx! {
        div {
            class: "group relative flex h-[72px] cursor-pointer items-center gap-3 px-4 {bg}",
            "data-conv": "{conv.id}",
            onclick: open,
            oncontextmenu: move |e| {
                e.prevent_default();
                let p = e.client_coordinates();
                menu.set(Some(MenuAt { id: id_for_ctx.clone(), x: p.x, y: p.y }));
            },
            Avatar {
                name: conv.title.clone(),
                url: conv.avatar_url.clone(),
                group: conv.kind == ThreadKind::Group,
            }
            div { class: "min-w-0 flex-1",
                div { class: "flex items-center justify-between gap-2",
                    div { class: "flex min-w-0 items-center gap-1",
                        if let Some(l) = &label {
                            span {
                                class: "h-2.5 w-2.5 shrink-0 rounded-full",
                                style: "background:{safe_color(&l.color)}",
                                title: "Thẻ: {l.text}",
                                "data-conv-label": "{l.id}",
                            }
                        }
                        span { class: "truncate text-[15px] {title_class}", "{conv.title}" }
                        if conv.flags.hidden {
                            span { title: "Trò chuyện ẩn",
                                Icon { name: I::EyeOff, size: 13, class: "text-gray-400" }
                            }
                        }
                        if conv.flags.auto_delete_ms.is_some() {
                            span { title: "Tin nhắn tự xoá", "data-auto-delete": "1",
                                Icon { name: I::Hourglass, size: 12, class: "text-gray-400" }
                            }
                        }
                        if muted {
                            span { title: "{mute_title}", "data-muted": "1",
                                Icon { name: I::BellOff, size: 13, class: "text-gray-400" }
                            }
                        }
                    }
                    span { class: "shrink-0 text-xs text-gray-500 group-hover:invisible", "{time}" }
                }
                div { class: "mt-1 flex items-center justify-between gap-2",
                    if let Some(t) = typing {
                        span { class: "truncate text-[13px] italic text-primary", "{t.name} đang soạn tin…" }
                    } else {
                        span { class: "truncate text-[13px] {preview_class}", "{preview}" }
                    }
                    div { class: "flex shrink-0 items-center gap-1",
                        if conv.pinned {
                            span { title: "Đã ghim",
                                Icon { name: I::Pin, size: 14, class: "text-gray-400" }
                            }
                        }
                        if unread > 0 {
                            span { class: "min-w-[18px] rounded-full {badge} px-1.5 text-center text-[11px] font-semibold leading-[18px] text-white",
                                "{unread_text}"
                            }
                        } else if marked {
                            span { class: "h-2.5 w-2.5 rounded-full {badge}", title: "Đã đánh dấu chưa đọc", "data-marked-unread": "1" }
                        }
                    }
                }
            }
            // Nút "..." khi rê chuột (thay chỗ giờ).
            button {
                class: "absolute top-2 right-3 hidden rounded-md p-1 text-gray-600 hover:bg-gray-200 group-hover:block",
                class: if menu_open { "!block bg-gray-200" },
                title: "Thêm",
                onclick: move |e| {
                    e.stop_propagation();
                    let open_now = menu.peek().as_ref().is_some_and(|m| m.id == id_for_menu);
                    let p = e.client_coordinates();
                    menu.set(if open_now { None } else { Some(MenuAt { id: id_for_menu.clone(), x: p.x - 220.0, y: p.y + 14.0 }) });
                },
                Icon { name: I::More, size: 16 }
            }
        }
    }
}

/// Một thao tác mạng từ menu: trả câu báo thành công (rỗng = không báo) hoặc lỗi.
type Task = Box<dyn FnOnce(SharedBackend) -> BoxFut<'static, Result<String, String>>>;

/// Menu con đang mở trong menu ngữ cảnh.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Sub {
    Labels,
    Mute,
    AutoDelete,
}

/// Menu ngữ cảnh của một hội thoại (vị trí cố định theo cửa sổ, không bị cột danh sách cắt).
#[component]
fn ConvMenu(
    conv: Conversation,
    labels: Vec<Label>,
    x: f64,
    y: f64,
    on_close: EventHandler<()>,
    on_dialog: EventHandler<ConvDialog>,
) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut sub = use_signal(|| None::<Sub>);
    let (id, kind) = (conv.id.clone(), conv.kind);
    let muted = is_muted(&conv);
    let unread = has_unread(&conv);
    let current_label = label_of(&labels, &id).map(|l| l.id);

    // Chạy một thao tác mạng, đóng menu, báo kết quả.
    let run = {
        let backend = backend.clone();
        move |task: Task| {
            on_close.call(());
            let backend = backend.clone();
            ui.spawn_app(async move {
                match task(backend).await {
                    Ok(msg) if !msg.is_empty() => ui.notice(msg),
                    Ok(_) => {}
                    Err(e) => ui.toast(e),
                }
            });
        }
    };
    // Một mục menu: chạy `$body` (future trả `BResult<()>`), thành công thì báo `$ok`.
    macro_rules! act {
        ($ok:expr, |$b:ident, $id:ident| $body:expr) => {{
            let run = run.clone();
            let id0 = id.clone();
            move |_: MouseEvent| {
                let $id = id0.clone();
                let ok: String = $ok.to_string();
                run(Box::new(move |$b: SharedBackend| {
                    Box::pin(async move { $body.await.map(|()| ok) })
                }));
            }
        }};
    }
    let item = "flex w-full items-center gap-3 px-3 py-2 text-left text-[14px] text-gray-800 hover:bg-gray-100";
    let subitem = "flex w-full items-center gap-2.5 py-1.5 pr-3 pl-9 text-left text-[13.5px] text-gray-800 hover:bg-gray-100";
    let chevron = |s: Sub| {
        if sub() == Some(s) {
            "rotate-180 text-gray-500"
        } else {
            "text-gray-500"
        }
    };
    let toggle_sub =
        move |s: Sub| move |_: MouseEvent| sub.set(if sub() == Some(s) { None } else { Some(s) });

    let pin = conv.pinned;
    let marked_read = unread;
    let archived = conv.flags.archived;
    let hidden = conv.flags.hidden;
    let auto = conv.flags.auto_delete_ms;
    let had_unread_count = conv.unread_count > 0;

    let on_pin = act!(
        if pin {
            "Đã bỏ ghim hội thoại"
        } else {
            "Đã ghim hội thoại"
        },
        |b, cid| b.set_pinned(&cid, kind, !pin)
    );
    let on_read = {
        let run = run.clone();
        let id = id.clone();
        move |_: MouseEvent| {
            let id = id.clone();
            run(Box::new(move |b: SharedBackend| {
                Box::pin(async move {
                    if marked_read {
                        b.set_marked_unread(&id, kind, false).await?;
                        if had_unread_count {
                            b.mark_seen(&id).await?;
                        }
                        Ok("Đã đánh dấu đã đọc".to_string())
                    } else {
                        // Đang mở hội thoại này thì đóng lại: mở / đánh dấu đã xem sẽ xoá dấu.
                        if ui.open.peek().as_ref().is_some_and(|t| t.id == id) {
                            ui.open_thread(&b, None);
                        }
                        b.set_marked_unread(&id, kind, true).await?;
                        Ok("Đã đánh dấu chưa đọc".to_string())
                    }
                })
            }));
        }
    };
    let on_unmute = act!("Đã bật thông báo", |b, cid| b
        .set_muted(&cid, kind, false));
    let on_archive = act!(
        if archived {
            "Đã bỏ lưu trữ"
        } else {
            "Đã lưu trữ hội thoại"
        },
        |b, cid| b.set_archived(&cid, kind, !archived)
    );
    let on_unhide = act!("Đã bỏ ẩn trò chuyện", |b, cid| b
        .set_hidden(&cid, kind, false));
    let on_hide = {
        let (backend, id, c) = (backend.clone(), id.clone(), conv.clone());
        move |_: MouseEvent| {
            if backend.hidden_pin_set() {
                on_close.call(());
                hide_now(backend.clone(), ui, id.clone(), kind);
            } else {
                on_dialog.call(ConvDialog::SetPin(c.clone()));
            }
        }
    };
    let c_delete = conv.clone();

    rsx! {
        div {
            class: "fixed inset-0 z-40 cursor-default",
            onclick: move |_| on_close.call(()),
            oncontextmenu: move |e| {
                e.prevent_default();
                on_close.call(());
            },
        }
        div {
            class: "scroll-thin fixed z-50 w-60 overflow-y-auto rounded-lg border border-line bg-surface py-1 shadow-xl",
            style: "left:max(8px, min({x}px, calc(100vw - 248px))); top:max(8px, min({y}px, calc(100vh - 470px))); max-height:calc(100vh - 16px)",
            role: "menu",
            "data-testid": "conv-menu",
            onclick: move |e| e.stop_propagation(),
            button { class: item, onclick: on_pin,
                Icon { name: if pin { I::PinOff } else { I::Pin }, size: 16 }
                if pin { "Bỏ ghim hội thoại" } else { "Ghim hội thoại" }
            }
            button { class: item, onclick: on_read,
                Icon { name: if unread { I::CheckCheck } else { I::MessageDot }, size: 16 }
                if unread { "Đánh dấu đã đọc" } else { "Đánh dấu chưa đọc" }
            }
            if !labels.is_empty() {
                button {
                    class: "{item} border-t border-line",
                    aria_expanded: sub() == Some(Sub::Labels),
                    onclick: toggle_sub(Sub::Labels),
                    Icon { name: I::Tag, size: 16 }
                    span { class: "flex-1", "Phân loại" }
                    Icon { name: I::ChevronDown, size: 14, class: chevron(Sub::Labels) }
                }
                if sub() == Some(Sub::Labels) {
                    div { class: "pb-1", role: "menu",
                        for l in labels.clone() {
                            {
                                let on = current_label == Some(l.id);
                                let (lid, name) = (l.id, l.text.clone());
                                let run = run.clone();
                                let id = id.clone();
                                rsx! {
                                    button {
                                        key: "{l.id}",
                                        class: subitem,
                                        role: "menuitemradio",
                                        aria_checked: on,
                                        onclick: move |_| {
                                            let (id, name) = (id.clone(), name.clone());
                                            run(Box::new(move |b: SharedBackend| Box::pin(async move {
                                                b.set_conversation_label(&id, Some(lid)).await
                                                    .map(|()| format!("Đã phân loại vào “{name}”"))
                                                    .map_err(|e| format!("Không phân loại được: {e}"))
                                            })));
                                        },
                                        span { class: "h-2.5 w-2.5 shrink-0 rounded-full", style: "background:{safe_color(&l.color)}" }
                                        span { class: "flex-1 truncate", "{l.text}" }
                                        if on {
                                            Icon { name: I::Check, size: 14, class: "text-primary" }
                                        }
                                    }
                                }
                            }
                        }
                        if current_label.is_some() {
                            {
                                let run = run.clone();
                                let id = id.clone();
                                rsx! {
                                    button {
                                        class: "{subitem} text-gray-600",
                                        onclick: move |_| {
                                            let id = id.clone();
                                            run(Box::new(move |b: SharedBackend| Box::pin(async move {
                                                b.set_conversation_label(&id, None).await
                                                    .map(|()| "Đã bỏ phân loại".to_string())
                                                    .map_err(|e| format!("Không phân loại được: {e}"))
                                            })));
                                        },
                                        Icon { name: I::X, size: 12 }
                                        "Bỏ phân loại"
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if muted {
                button { class: "{item} border-t border-line", onclick: on_unmute,
                    Icon { name: I::Bell, size: 16 }
                    span { class: "min-w-0 flex-1",
                        span { class: "block", "Bật thông báo" }
                        span { class: "block text-[12px] text-gray-500", "data-testid": "mute-left", "Đang tắt · {mute_label(&conv)}" }
                    }
                }
            } else {
                button {
                    class: "{item} border-t border-line",
                    aria_expanded: sub() == Some(Sub::Mute),
                    onclick: toggle_sub(Sub::Mute),
                    Icon { name: I::BellOff, size: 16 }
                    span { class: "flex-1", "Tắt thông báo" }
                    Icon { name: I::ChevronDown, size: 14, class: chevron(Sub::Mute) }
                }
                if sub() == Some(Sub::Mute) {
                    div { class: "pb-1", role: "menu",
                        for (dur, label) in MUTE_OPTIONS {
                            {
                                let run = run.clone();
                                let id = id.clone();
                                rsx! {
                                    button {
                                        key: "{label}",
                                        class: subitem,
                                        role: "menuitem",
                                        onclick: move |_| {
                                            let id = id.clone();
                                            run(Box::new(move |b: SharedBackend| Box::pin(async move {
                                                b.mute_for(&id, kind, dur).await
                                                    .map(|()| format!("Đã tắt thông báo {}", label.to_lowercase()))
                                            })));
                                        },
                                        "{label}"
                                    }
                                }
                            }
                        }
                    }
                }
            }
            button {
                class: item,
                aria_expanded: sub() == Some(Sub::AutoDelete),
                onclick: toggle_sub(Sub::AutoDelete),
                Icon { name: I::Hourglass, size: 16 }
                span { class: "flex-1", "Tin nhắn tự xoá" }
                if let Some(ms) = auto {
                    span { class: "text-[12px] text-gray-500", "{super::format::span_label(ms)}" }
                }
                Icon { name: I::ChevronDown, size: 14, class: chevron(Sub::AutoDelete) }
            }
            if sub() == Some(Sub::AutoDelete) {
                div { class: "pb-1", role: "menu",
                    for (ttl, label) in AUTO_DELETE {
                        {
                            let on = auto == ttl;
                            let run = run.clone();
                            let id = id.clone();
                            rsx! {
                                button {
                                    key: "{label}",
                                    class: subitem,
                                    role: "menuitemradio",
                                    aria_checked: on,
                                    onclick: move |_| {
                                        let id = id.clone();
                                        run(Box::new(move |b: SharedBackend| Box::pin(async move {
                                            b.set_auto_delete(&id, kind, ttl).await.map(|()| match ttl {
                                                Some(_) => format!("Tin nhắn mới sẽ tự xoá sau {label}"),
                                                None => "Đã tắt tin nhắn tự xoá".to_string(),
                                            })
                                        })));
                                    },
                                    span { class: "flex-1", "{label}" }
                                    if on {
                                        Icon { name: I::Check, size: 14, class: "text-primary" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            button { class: "{item} border-t border-line", onclick: on_archive,
                Icon { name: if archived { I::ArchiveRestore } else { I::Archive }, size: 16 }
                if archived { "Bỏ lưu trữ" } else { "Lưu trữ" }
            }
            if hidden {
                button { class: item, onclick: on_unhide,
                    Icon { name: I::Eye, size: 16 }
                    "Bỏ ẩn trò chuyện"
                }
            } else {
                button { class: item, onclick: on_hide,
                    Icon { name: I::EyeOff, size: 16 }
                    "Ẩn trò chuyện"
                }
            }
            button {
                class: "flex w-full items-center gap-3 border-t border-line px-3 py-2 text-left text-[14px] text-red-600 hover:bg-red-50",
                onclick: move |_| on_dialog.call(ConvDialog::Delete(c_delete.clone())),
                Icon { name: I::Trash, size: 16 }
                "Xoá hội thoại"
            }
        }
    }
}

/// Xác nhận xoá hội thoại (ở phía mình); đang mở thì đóng.
#[component]
fn DeleteConversation(conv: Conversation, on_close: EventHandler<()>) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut busy = use_signal(|| false);
    let (id, kind) = (conv.id.clone(), conv.kind);
    let confirm = move |_| {
        if *busy.peek() {
            return;
        }
        busy.set(true);
        let (backend, id) = (backend.clone(), id.clone());
        spawn(async move {
            let res = backend.delete_conversation(&id, kind).await;
            busy.set(false);
            match res {
                Ok(()) => {
                    if ui.open.peek().as_ref().is_some_and(|t| t.id == id) {
                        ui.open_thread(&backend, None);
                    }
                    ui.refresh_conversations();
                    ui.notice("Đã xoá hội thoại");
                    on_close.call(());
                }
                Err(e) => ui.toast(format!("Không xoá được hội thoại: {e}")),
            }
        });
    };
    rsx! {
        ConfirmDialog {
            title: "Xoá hội thoại",
            message: format!("Toàn bộ tin nhắn với “{}” sẽ bị xoá ở phía bạn và không khôi phục được. Người kia vẫn giữ tin nhắn của họ.", conv.title),
            confirm_label: "Xoá",
            danger: true,
            busy: busy(),
            on_confirm: confirm,
            on_cancel: move |_| on_close.call(()),
        }
    }
}

/// Kết quả tìm kiếm: hội thoại theo tên + tin nhắn (qua `Backend::search`).
#[component]
fn SearchResults(query: String, on_pick: EventHandler<()>) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let convs = use_convs();
    let q = fold(query.trim());
    let mut unlocked = ui.hidden_unlocked;
    let open_hidden = unlocked();
    // Gõ đúng mã PIN → hiện các trò chuyện ẩn (như Zalo).
    let pin_hit = valid_pin(query.trim())
        && backend.hidden_pin_set()
        && backend.verify_hidden_pin(query.trim());
    let hidden_convs: Vec<Conversation> = if pin_hit {
        convs
            .read()
            .iter()
            .filter(|c| c.flags.hidden)
            .cloned()
            .collect()
    } else {
        Vec::new()
    };
    let hidden_ids: Vec<String> = convs
        .read()
        .iter()
        .filter(|c| !visible(c, open_hidden))
        .map(|c| c.id.clone())
        .collect();
    let matched: Vec<Conversation> = convs
        .read()
        .iter()
        .filter(|c| visible(c, open_hidden) && fold(&c.title).contains(&q))
        .cloned()
        .collect();
    // Bạn bè chưa có hội thoại (mở hội thoại 1-1 mới).
    let contacts: Vec<User> = backend
        .friends()
        .unwrap_or_default()
        .into_iter()
        .filter(|u| fold(&u.display_name).contains(&q))
        .filter(|u| !convs.read().iter().any(|c| c.id == u.id))
        .take(10)
        .collect();
    let messages: Vec<Message> = backend
        .search(query.trim(), 30)
        .unwrap_or_default()
        .into_iter()
        .filter(|m| !hidden_ids.contains(&m.thread_id))
        .collect();
    let titles = convs.read().clone();
    let title_of = move |id: &str| {
        titles
            .iter()
            .find(|c| c.id == id)
            .map(|c| (c.title.clone(), c.avatar_url.clone()))
    };

    let open = move |id: String, kind: ThreadKind| {
        let backend = backend.clone();
        move |_: MouseEvent| {
            ui.open_thread(
                &backend,
                Some(OpenThread {
                    id: id.clone(),
                    kind,
                }),
            );
            on_pick.call(());
        }
    };
    let head = "px-4 pt-3 pb-1.5 text-[13px] font-semibold text-gray-800";

    rsx! {
        div { class: "scroll-thin flex-1 overflow-y-auto border-t border-line",
            if !hidden_convs.is_empty() {
                div { class: "flex items-center justify-between px-4 pt-3 pb-1.5", "data-testid": "hidden-results",
                    span { class: "flex items-center gap-1.5 text-[13px] font-semibold text-gray-800",
                        Icon { name: I::EyeOff, size: 14 }
                        "Trò chuyện ẩn ({hidden_convs.len()})"
                    }
                    if !open_hidden {
                        button {
                            class: "rounded px-1.5 py-0.5 text-[12.5px] font-medium text-primary hover:bg-primary-soft",
                            onclick: move |_| {
                                unlocked.set(true);
                                on_pick.call(());
                            },
                            "Hiện trong danh sách"
                        }
                    }
                }
                for c in hidden_convs.clone() {
                    div {
                        key: "h-{c.id}",
                        class: "flex h-14 cursor-pointer items-center gap-3 px-4 hover:bg-gray-100",
                        onclick: open(c.id.clone(), c.kind),
                        Avatar { name: c.title.clone(), url: c.avatar_url.clone(), size: 36, group: c.kind == ThreadKind::Group }
                        span { class: "truncate text-[14px]", "{c.title}" }
                    }
                }
            }
            if hidden_convs.is_empty() && matched.is_empty() && contacts.is_empty() && messages.is_empty() {
                div { class: "flex flex-col items-center gap-2 px-6 py-12 text-center text-[13px] text-gray-500",
                    Icon { name: I::Search, size: 32, class: "text-gray-300" }
                    "Không tìm thấy kết quả cho “{query}”"
                }
            }
            if !matched.is_empty() {
                div { class: head, "Hội thoại ({matched.len()})" }
                for c in matched {
                    div {
                        key: "c-{c.id}",
                        class: "flex h-14 cursor-pointer items-center gap-3 px-4 hover:bg-gray-100",
                        onclick: open(c.id.clone(), c.kind),
                        Avatar { name: c.title.clone(), url: c.avatar_url.clone(), size: 36 }
                        span { class: "truncate text-[14px]", "{c.title}" }
                    }
                }
            }
            if !contacts.is_empty() {
                div { class: head, "Danh bạ ({contacts.len()})" }
                for u in contacts {
                    div {
                        key: "u-{u.id}",
                        class: "flex h-14 cursor-pointer items-center gap-3 px-4 hover:bg-gray-100",
                        onclick: open(u.id.clone(), ThreadKind::User),
                        Avatar { name: u.display_name.clone(), url: u.avatar_url.clone(), size: 36 }
                        span { class: "truncate text-[14px]", "{u.display_name}" }
                    }
                }
            }
            if !messages.is_empty() {
                div { class: head, "Tin nhắn ({messages.len()})" }
                for m in messages {
                    {
                        let (title, avatar) = title_of(&m.thread_id).unwrap_or_else(|| (m.thread_id.clone(), None));
                        let who = if m.is_self { "Bạn".to_string() } else { m.sender_name.clone().unwrap_or_default() };
                        let snippet = preview_text(&m.content);
                        let when = list_time(m.sent_at);
                        rsx! {
                            div {
                                key: "m-{m.id}",
                                class: "flex cursor-pointer items-center gap-3 px-4 py-2.5 hover:bg-gray-100",
                                onclick: open(m.thread_id.clone(), m.thread_kind),
                                Avatar { name: title.clone(), url: avatar, size: 36 }
                                div { class: "min-w-0 flex-1",
                                    div { class: "flex items-baseline justify-between gap-2",
                                        span { class: "truncate text-[14px] font-medium", "{title}" }
                                        span { class: "shrink-0 text-[11px] text-gray-500", "{when}" }
                                    }
                                    div { class: "truncate text-[13px] text-gray-500",
                                        if m.thread_kind == ThreadKind::Group || m.is_self {
                                            "{who}: "
                                        }
                                        Highlight { text: snippet, query: query.trim().to_string() }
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

/// Tô đậm đoạn khớp (so khớp không dấu).
#[component]
pub(super) fn Highlight(
    text: String,
    query: String,
    #[props(default = "font-semibold text-gray-900".to_string())] mark: String,
) -> Element {
    let folded: Vec<char> = fold(&text).chars().collect();
    let chars: Vec<char> = text.chars().collect();
    let q: Vec<char> = fold(&query).chars().collect();
    // `fold` giữ nguyên số ký tự với chữ tiếng Việt thông thường; nếu lệch thì bỏ tô đậm.
    let pos = if folded.len() == chars.len() && !q.is_empty() {
        folded.windows(q.len()).position(|w| w == q.as_slice())
    } else {
        None
    };
    match pos {
        Some(p) => {
            let before: String = chars[..p].iter().collect();
            let hit: String = chars[p..p + q.len()].iter().collect();
            let after: String = chars[p + q.len()..].iter().collect();
            rsx! {
                "{before}"
                span { class: "{mark}", "{hit}" }
                "{after}"
            }
        }
        None => rsx! { "{text}" },
    }
}
