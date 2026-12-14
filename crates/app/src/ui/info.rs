//! Panel thông tin hội thoại (bên phải): ảnh đại diện, ghim, thành viên, ảnh/video, file, link.
//! Ảnh/file/link lấy từ các tin gần nhất trên máy; mỗi mục có "Xem tất cả" để mở rộng.
//! Nhóm: đổi tên (sửa tại chỗ), thêm / xoá thành viên, rời nhóm.

use dioxus::prelude::*;
use shared::model::{Content, Group, Message, ThreadKind};

use super::avatar::Avatar;
use super::chat::ExtLink;
use super::format::{domain, file_ext, file_size, list_time};
use super::lightbox::Gallery;
use super::people::{AddMembersDialog, ConfirmDialog, sort_people};
use super::state::{use_backend, use_convs, use_ui};
use crate::icons::{I, Icon};

/// Số thành viên hiện khi thu gọn.
const MEMBERS_COLLAPSED: usize = 6;

/// Số tin gần nhất quét để lấy ảnh/file/link.
const SCAN: usize = 300;
/// Số mục hiện khi thu gọn.
const MEDIA_COLLAPSED: usize = 8;
const FILES_COLLAPSED: usize = 3;
const LINKS_COLLAPSED: usize = 3;

/// Một link đã chia sẻ (thẻ link, hoặc URL nằm trong tin chữ).
#[derive(Clone, PartialEq, Debug)]
struct SharedLink {
    key: String,
    url: String,
    title: Option<String>,
}

/// Các URL `http(s)://` trong một đoạn chữ (bỏ dấu câu dính ở cuối).
fn extract_urls(text: &str) -> Vec<String> {
    text.split_whitespace()
        .filter_map(|w| {
            let start = w.find("https://").or_else(|| w.find("http://"))?;
            let url = w[start..]
                .trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '}', '"', '\'', '”']);
            (url.len() > "https://".len()).then(|| url.to_string())
        })
        .collect()
}

/// Link của các tin (mới → cũ), bỏ trùng URL.
fn shared_links(newest_first: &[&Message]) -> Vec<SharedLink> {
    let mut out: Vec<SharedLink> = Vec::new();
    for m in newest_first {
        let found: Vec<(String, Option<String>)> = match &m.content {
            Content::Link { url, title, .. } => vec![(url.clone(), title.clone())],
            Content::Text { text } => extract_urls(text).into_iter().map(|u| (u, None)).collect(),
            _ => Vec::new(),
        };
        for (i, (url, title)) in found.into_iter().enumerate() {
            if out.iter().any(|l| l.url == url) {
                continue;
            }
            out.push(SharedLink {
                key: format!("{}-{i}", m.id),
                url,
                title,
            });
        }
    }
    out
}

#[component]
pub fn InfoPanel(id: String, kind: ThreadKind) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let convs = use_convs();
    let conv = convs.read().iter().find(|c| c.id == id).cloned();
    let group = kind == ThreadKind::Group;
    let title = conv
        .as_ref()
        .map(|c| c.title.clone())
        .unwrap_or_else(|| id.clone());
    let pinned = conv.as_ref().is_some_and(|c| c.pinned);
    let muted = conv.as_ref().is_some_and(|c| c.muted);

    // Đọc lại khi danh sách hội thoại đổi (tin mới, thu hồi...).
    let _ = (ui.conv_rev)();
    let all_media = use_signal(|| false);
    let all_files = use_signal(|| false);
    let all_links = use_signal(|| false);
    let recent: Vec<Message> = backend.messages(&id, None, SCAN).unwrap_or_default();
    // Chỉ tin đã gửi xong, chưa thu hồi; mới nhất trước.
    let shown: Vec<&Message> = recent
        .iter()
        .rev()
        .filter(|m| !m.recalled && m.status == shared::model::SendStatus::Sent)
        .collect();
    let media: Vec<Message> = shown
        .iter()
        .filter(|m| {
            matches!(
                m.content,
                Content::Image { .. } | Content::Video { .. } | Content::Gif { .. }
            )
        })
        .map(|m| (*m).clone())
        .collect();
    let files: Vec<Message> = shown
        .iter()
        .filter(|m| matches!(m.content, Content::File { .. }))
        .map(|m| (*m).clone())
        .collect();
    let links = shared_links(&shown);
    let (n_media, n_files, n_links) = (media.len(), files.len(), links.len());
    let media_shown: Vec<Message> = media
        .iter()
        .take(if all_media() {
            usize::MAX
        } else {
            MEDIA_COLLAPSED
        })
        .cloned()
        .collect();
    let files_shown: Vec<Message> = files
        .iter()
        .take(if all_files() {
            usize::MAX
        } else {
            FILES_COLLAPSED
        })
        .cloned()
        .collect();
    let links_shown: Vec<SharedLink> = links
        .iter()
        .take(if all_links() {
            usize::MAX
        } else {
            LINKS_COLLAPSED
        })
        .cloned()
        .collect();
    // Trình xem ảnh duyệt theo thứ tự cũ → mới.
    let media_oldest_first: Vec<Message> = media.iter().rev().cloned().collect();
    let mut lightbox = ui.lightbox;
    let members = if group { backend.group(&id) } else { None };

    let mut show_info = ui.show_info;
    let toggle_pin = {
        let (backend, id) = (backend.clone(), id.clone());
        move |_: MouseEvent| {
            let (backend, id) = (backend.clone(), id.clone());
            spawn(async move {
                if let Err(e) = backend.set_pinned(&id, kind, !pinned).await {
                    ui.toast(e);
                }
            });
        }
    };
    let toggle_mute = {
        let (backend, id) = (backend.clone(), id.clone());
        move |_: MouseEvent| {
            let (backend, id) = (backend.clone(), id.clone());
            spawn(async move {
                if let Err(e) = backend.set_muted(&id, kind, !muted).await {
                    ui.toast(e);
                }
            });
        }
    };
    let section = "border-b-[6px] border-gray-100 px-4 py-3";

    rsx! {
        // Màn hình hẹp (< 1280px): panel nổi đè lên khung chat.
        aside { class: "scroll-thin z-20 flex w-[344px] shrink-0 flex-col overflow-y-auto border-l border-line bg-surface max-xl:absolute max-xl:inset-y-0 max-xl:right-0 max-xl:shadow-2xl",
            div { class: "relative flex h-[68px] shrink-0 items-center justify-center border-b border-line text-[16px] font-semibold",
                if group { "Thông tin nhóm" } else { "Thông tin hội thoại" }
                button {
                    class: "absolute right-3 rounded-md p-1.5 text-gray-500 hover:bg-gray-100 xl:hidden",
                    title: "Đóng",
                    onclick: move |_| show_info.set(false),
                    Icon { name: I::X, size: 18 }
                }
            }
            div { class: "flex flex-col items-center gap-2 {section}",
                Avatar { name: title.clone(), url: conv.as_ref().and_then(|c| c.avatar_url.clone()), size: 64, group }
                if group {
                    GroupName { id: id.clone(), name: title.clone() }
                } else {
                    div { class: "text-center text-[17px] font-semibold", "{title}" }
                }
                div { class: "mt-1 flex gap-6",
                    button { class: "flex w-20 flex-col items-center gap-1.5 text-[12px] text-gray-700", onclick: toggle_pin,
                        span {
                            class: if pinned { "flex h-9 w-9 items-center justify-center rounded-full bg-primary-soft text-primary" } else { "flex h-9 w-9 items-center justify-center rounded-full bg-gray-100 text-gray-700 hover:bg-gray-200" },
                            Icon { name: if pinned { I::PinOff } else { I::Pin }, size: 18 }
                        }
                        if pinned { "Bỏ ghim" } else { "Ghim hội thoại" }
                    }
                    button {
                        class: "flex w-20 flex-col items-center gap-1.5 text-center text-[12px] text-gray-700",
                        title: if muted { "Bật thông báo" } else { "Tắt thông báo" },
                        onclick: toggle_mute,
                        span {
                            class: if muted { "flex h-9 w-9 items-center justify-center rounded-full bg-primary-soft text-primary" } else { "flex h-9 w-9 items-center justify-center rounded-full bg-gray-100 text-gray-700 hover:bg-gray-200" },
                            Icon { name: if muted { I::BellOff } else { I::Bell }, size: 18 }
                        }
                        if muted { "Bật thông báo" } else { "Tắt thông báo" }
                    }
                }
            }
            if let Some(g) = members.clone() {
                GroupMembers { group: g }
            }
            div { class: section,
                SectionHead { title: "Ảnh/Video", count: n_media, limit: MEDIA_COLLAPSED, expanded: all_media }
                if media_shown.is_empty() {
                    div { class: "text-[13px] text-gray-500", "Chưa có ảnh/video nào trong hội thoại" }
                } else {
                    div { class: "grid grid-cols-4 gap-1",
                        for m in media_shown {
                            {
                                let tile = "relative block aspect-square overflow-hidden rounded bg-gray-200";
                                match &m.content {
                                    Content::Video { url, thumb_url, .. } => {
                                        let thumb = thumb_url.clone().unwrap_or_default();
                                        rsx! {
                                            ExtLink { key: "{m.id}", href: url.clone(), class: tile.to_string(), title: "Mở video".to_string(),
                                                if !thumb.is_empty() {
                                                    img { class: "h-full w-full object-cover", src: "{thumb}", alt: "" }
                                                }
                                                span { class: "absolute inset-0 flex items-center justify-center bg-black/20 text-white",
                                                    Icon { name: I::Play, size: 18 }
                                                }
                                            }
                                        }
                                    }
                                    Content::Image { url, thumb_url, .. } | Content::Gif { url, thumb_url } => {
                                        let src = thumb_url.clone().unwrap_or(url.clone());
                                        let gif = matches!(m.content, Content::Gif { .. });
                                        let id = m.id.clone();
                                        let pool = media_oldest_first.clone();
                                        rsx! {
                                            button {
                                                key: "{m.id}",
                                                class: "{tile} cursor-zoom-in transition hover:opacity-90",
                                                title: "Xem ảnh",
                                                onclick: move |_| lightbox.set(Gallery::from_messages(&pool, &id)),
                                                img { class: "h-full w-full object-cover", src: "{src}", alt: "" }
                                                if gif {
                                                    span { class: "absolute top-1 left-1 rounded bg-black/55 px-1 text-[9px] font-bold text-white", "GIF" }
                                                }
                                            }
                                        }
                                    }
                                    _ => rsx! {},
                                }
                            }
                        }
                    }
                }
            }
            div { class: section,
                SectionHead { title: "File", count: n_files, limit: FILES_COLLAPSED, expanded: all_files }
                if files_shown.is_empty() {
                    div { class: "text-[13px] text-gray-500", "Chưa có file nào được chia sẻ" }
                }
                for m in files_shown {
                    if let Content::File { name, size, url } = &m.content {
                        {
                            let ext = file_ext(name);
                            let color = super::chat::ext_color(&ext);
                            let label = if ext.is_empty() { "FILE".to_string() } else { ext };
                            rsx! {
                                ExtLink {
                                    key: "{m.id}",
                                    href: url.clone(),
                                    download: name.clone(),
                                    title: format!("Mở / tải về {name}"),
                                    class: "-mx-1.5 flex items-center gap-2.5 rounded-md px-1.5 py-1.5 hover:bg-gray-50",
                                    span { class: "flex h-9 w-8 shrink-0 items-end justify-center rounded pb-1 text-[9px] font-bold text-white", style: "background:{color}",
                                        "{label}"
                                    }
                                    span { class: "min-w-0 flex-1",
                                        span { class: "block truncate text-[13.5px] text-gray-900", "{name}" }
                                        span { class: "block text-[12px] text-gray-500", "{file_size(*size)} · {list_time(m.sent_at)}" }
                                    }
                                    Icon { name: I::Download, size: 16, class: "text-gray-400" }
                                }
                            }
                        }
                    }
                }
            }
            div { class: if group { section } else { "px-4 py-3" },
                SectionHead { title: "Link", count: n_links, limit: LINKS_COLLAPSED, expanded: all_links }
                if links_shown.is_empty() {
                    div { class: "text-[13px] text-gray-500", "Chưa có link nào được chia sẻ" }
                }
                for l in links_shown {
                    ExtLink {
                        key: "{l.key}",
                        href: l.url.clone(),
                        class: "-mx-1.5 flex items-center gap-2.5 rounded-md px-1.5 py-1.5 hover:bg-gray-50",
                        span { class: "flex h-9 w-9 shrink-0 items-center justify-center rounded bg-gray-100 text-gray-500",
                            Icon { name: I::Link, size: 16 }
                        }
                        span { class: "min-w-0 flex-1",
                            span { class: "block truncate text-[13.5px] text-gray-900", {l.title.clone().unwrap_or_else(|| l.url.clone())} }
                            span { class: "block truncate text-[12px] text-primary", "{domain(&l.url)}" }
                        }
                    }
                }
            }
            if members.is_some() {
                LeaveGroup { id: id.clone(), name: title.clone() }
            }
        }
    }
}

/// Tên nhóm, bấm bút chì để sửa tại chỗ (Enter lưu, Esc huỷ).
#[component]
fn GroupName(id: String, name: String) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut editing = use_signal(|| false);
    let mut draft = use_signal(String::new);
    let mut busy = use_signal(|| false);
    let save = {
        let (backend, id, old) = (backend.clone(), id.clone(), name.clone());
        move || {
            let next = draft.peek().trim().to_string();
            if next.is_empty() || next == old {
                editing.set(false);
                return;
            }
            if *busy.peek() {
                return;
            }
            busy.set(true);
            let (backend, id) = (backend.clone(), id.clone());
            spawn(async move {
                let res = backend.rename_group(&id, &next).await;
                busy.set(false);
                match res {
                    Ok(()) => {
                        editing.set(false);
                        ui.notice("Đã đổi tên nhóm");
                    }
                    Err(e) => ui.toast(format!("Không đổi được tên nhóm: {e}")),
                }
            });
        }
    };
    let mut save_key = save.clone();
    let mut save_click = save;

    if editing() {
        return rsx! {
            div { class: "flex w-full items-center gap-1.5 px-2",
                input {
                    class: "h-9 min-w-0 flex-1 rounded-md border border-primary bg-surface px-2.5 text-center text-[15px] font-semibold text-gray-900 outline-none",
                    value: "{draft}",
                    maxlength: "100",
                    autofocus: true,
                    disabled: busy(),
                    aria_label: "Tên nhóm",
                    oninput: move |e| draft.set(e.value()),
                    onkeydown: move |e| match e.key() {
                        Key::Enter => save_key(),
                        Key::Escape => editing.set(false),
                        _ => {}
                    },
                }
                button {
                    class: "rounded-md p-1.5 text-primary hover:bg-primary-soft disabled:opacity-50",
                    title: "Lưu",
                    disabled: busy() || draft().trim().is_empty(),
                    onclick: move |_| save_click(),
                    Icon { name: if busy() { I::Spinner } else { I::Check }, size: 18 }
                }
                button {
                    class: "rounded-md p-1.5 text-gray-500 hover:bg-gray-100",
                    title: "Huỷ",
                    disabled: busy(),
                    onclick: move |_| editing.set(false),
                    Icon { name: I::X, size: 18 }
                }
            }
        };
    }
    rsx! {
        div { class: "flex max-w-full items-center gap-1 pl-7",
            span { class: "truncate text-center text-[17px] font-semibold", "{name}" }
            button {
                class: "shrink-0 rounded-full p-1.5 text-gray-500 hover:bg-gray-100 hover:text-primary",
                title: "Đổi tên nhóm",
                onclick: move |_| {
                    draft.set(name.clone());
                    editing.set(true);
                },
                Icon { name: I::Pencil, size: 15 }
            }
        }
    }
}

/// Danh sách thành viên nhóm: thêm thành viên, xoá thành viên (trừ chính mình, có xác nhận).
#[component]
fn GroupMembers(group: Group) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut expanded = use_signal(|| false);
    let mut adding = use_signal(|| false);
    let mut removing = use_signal(|| None::<(String, String)>);
    let mut busy = use_signal(|| false);
    let own = backend.own_id();
    // Mình đứng đầu, rồi trưởng nhóm, rồi A–Z.
    let mut people: Vec<shared::model::User> = group
        .member_ids
        .iter()
        .map(|uid| {
            backend.user(uid).unwrap_or_else(|| shared::model::User {
                id: uid.clone(),
                display_name: uid.clone(),
                avatar_url: None,
                phone: None,
                is_friend: false,
            })
        })
        .collect();
    sort_people(&mut people);
    people.sort_by_key(|u| {
        (
            own.as_deref() != Some(u.id.as_str()),
            !group.admin_ids.contains(&u.id),
        )
    });
    let total = people.len();
    let shown: Vec<_> = people
        .into_iter()
        .take(if expanded() {
            usize::MAX
        } else {
            MEMBERS_COLLAPSED
        })
        .collect();

    let confirm_remove = {
        let (backend, gid) = (backend.clone(), group.id.clone());
        move |_| {
            let Some((uid, name)) = removing.peek().clone() else {
                return;
            };
            busy.set(true);
            let (backend, gid) = (backend.clone(), gid.clone());
            spawn(async move {
                let res = backend.remove_group_member(&gid, &uid).await;
                busy.set(false);
                removing.set(None);
                match res {
                    Ok(()) => ui.notice(format!("Đã xoá {name} khỏi nhóm")),
                    Err(e) => ui.toast(format!("Không xoá được thành viên: {e}")),
                }
            });
        }
    };

    rsx! {
        div { class: "border-b-[6px] border-gray-100 px-4 py-3",
            div { class: "mb-1 flex items-center justify-between",
                div { class: "text-[14px] font-semibold text-gray-800",
                    "Thành viên"
                    span { class: "ml-1 font-normal text-gray-400", "({group.member_count})" }
                }
                if total > MEMBERS_COLLAPSED {
                    button {
                        class: "flex items-center gap-0.5 rounded px-1.5 py-0.5 text-[12.5px] font-medium text-primary hover:bg-primary-soft",
                        onclick: move |_| expanded.toggle(),
                        if expanded() { "Thu gọn" } else { "Xem tất cả" }
                        Icon { name: I::ChevronDown, size: 14, class: if expanded() { "rotate-180" } else { "" } }
                    }
                }
            }
            button {
                class: "-mx-1.5 flex w-[calc(100%+12px)] items-center gap-2.5 rounded-md px-1.5 py-1.5 text-left text-[14px] font-medium text-gray-800 hover:bg-gray-100",
                onclick: move |_| adding.set(true),
                span { class: "flex h-8 w-8 items-center justify-center rounded-full bg-gray-100 text-gray-700",
                    Icon { name: I::UserPlus, size: 16 }
                }
                "Thêm thành viên"
            }
            for u in shown {
                {
                    let me = own.as_deref() == Some(u.id.as_str());
                    let admin = group.admin_ids.contains(&u.id);
                    let target = (u.id.clone(), u.display_name.clone());
                    rsx! {
                        div { key: "{u.id}", class: "group/member -mx-1.5 flex items-center gap-2.5 rounded-md px-1.5 py-1.5 hover:bg-gray-50",
                            Avatar { name: u.display_name.clone(), url: u.avatar_url.clone(), size: 32 }
                            span { class: "min-w-0 flex-1 truncate text-[14px]",
                                "{u.display_name}"
                                if me {
                                    span { class: "ml-1 text-gray-400", "(Bạn)" }
                                }
                            }
                            if admin {
                                span { class: "shrink-0 rounded bg-primary-soft px-1.5 text-[11px] font-medium text-primary", "Trưởng nhóm" }
                            }
                            if !me {
                                button {
                                    class: "hidden shrink-0 rounded-md p-1 text-gray-500 group-hover/member:block hover:bg-red-50 hover:text-red-600",
                                    title: "Xoá khỏi nhóm",
                                    onclick: move |_| removing.set(Some(target.clone())),
                                    Icon { name: I::UserMinus, size: 16 }
                                }
                            }
                        }
                    }
                }
            }
        }
        if adding() {
            AddMembersDialog { group_id: group.id.clone(), open: adding }
        }
        if let Some((_, name)) = removing() {
            ConfirmDialog {
                title: "Xoá thành viên",
                message: format!("Xoá {name} khỏi nhóm “{}”? Người này sẽ không xem được tin nhắn mới của nhóm nữa.", group.name),
                confirm_label: "Xoá khỏi nhóm",
                danger: true,
                busy: busy(),
                on_confirm: confirm_remove,
                on_cancel: move |_| removing.set(None),
            }
        }
    }
}

/// Nút "Rời nhóm" (có xác nhận); rời xong đóng hội thoại.
#[component]
fn LeaveGroup(id: String, name: String) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut confirm = use_signal(|| false);
    let mut busy = use_signal(|| false);
    let leave = {
        let (backend, id) = (backend.clone(), id.clone());
        move |_| {
            busy.set(true);
            let (backend, id) = (backend.clone(), id.clone());
            // Scope của App: panel này biến mất khi rời nhóm xong.
            ui.spawn_app(async move {
                let res = backend.leave_group(&id).await;
                if let Ok(mut b) = busy.try_write() {
                    *b = false;
                }
                match res {
                    Ok(()) => {
                        if let Ok(mut c) = confirm.try_write() {
                            *c = false;
                        }
                        if ui.open.peek().as_ref().is_some_and(|t| t.id == id) {
                            ui.open_thread(&backend, None);
                        }
                        ui.refresh_conversations();
                        ui.notice("Đã rời nhóm");
                    }
                    Err(e) => ui.toast(format!("Không rời được nhóm: {e}")),
                }
            });
        }
    };
    rsx! {
        div { class: "px-4 py-3",
            button {
                class: "-mx-1.5 flex w-[calc(100%+12px)] items-center gap-2.5 rounded-md px-1.5 py-2 text-left text-[14px] font-medium text-red-600 hover:bg-red-50",
                onclick: move |_| confirm.set(true),
                Icon { name: I::LogOut, size: 18 }
                "Rời nhóm"
            }
        }
        if confirm() {
            ConfirmDialog {
                title: "Rời nhóm",
                message: format!("Bạn sẽ không nhận được tin nhắn từ “{name}” nữa và hội thoại sẽ bị gỡ khỏi danh sách. Muốn quay lại, cần một thành viên thêm bạn vào nhóm."),
                confirm_label: "Rời nhóm",
                danger: true,
                busy: busy(),
                on_confirm: leave,
                on_cancel: move |_| confirm.set(false),
            }
        }
    }
}

/// Tiêu đề mục (kèm số lượng) và nút "Xem tất cả" / "Thu gọn".
#[component]
fn SectionHead(title: String, count: usize, limit: usize, expanded: Signal<bool>) -> Element {
    let mut expanded = expanded;
    rsx! {
        div { class: "mb-2 flex items-center justify-between",
            div { class: "text-[14px] font-semibold text-gray-800",
                "{title}"
                if count > 0 {
                    span { class: "ml-1 font-normal text-gray-400", "({count})" }
                }
            }
            if count > limit {
                button {
                    class: "flex items-center gap-0.5 rounded px-1.5 py-0.5 text-[12.5px] font-medium text-primary hover:bg-primary-soft",
                    onclick: move |_| expanded.toggle(),
                    if expanded() { "Thu gọn" } else { "Xem tất cả" }
                    Icon { name: I::ChevronDown, size: 14, class: if expanded() { "rotate-180" } else { "" } }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_in_text() {
        assert_eq!(
            extract_urls("Xem https://rust-lang.org/learn, và (http://a.vn/x?y=1)."),
            ["https://rust-lang.org/learn", "http://a.vn/x?y=1"]
        );
        assert!(extract_urls("không có link https://").is_empty());
    }
}
