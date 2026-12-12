//! Panel thông tin hội thoại (bên phải): ảnh đại diện, ghim, thành viên, ảnh/video, file, link.

use dioxus::prelude::*;
use shared::model::{Content, Message, ThreadKind};

use super::avatar::Avatar;
use super::format::{domain, file_ext, file_size, list_time};
use super::state::{use_backend, use_convs, use_ui};
use crate::icons::{I, Icon};

/// Số tin gần nhất quét để lấy ảnh/file/link.
const SCAN: usize = 300;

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
    let recent: Vec<Message> = backend.messages(&id, None, SCAN).unwrap_or_default();
    let media: Vec<Message> = recent
        .iter()
        .rev()
        .filter(|m| !m.recalled)
        .filter(|m| {
            matches!(
                m.content,
                Content::Image { .. } | Content::Video { .. } | Content::Gif { .. }
            )
        })
        .take(8)
        .cloned()
        .collect();
    let files: Vec<Message> = recent
        .iter()
        .rev()
        .filter(|m| !m.recalled && matches!(m.content, Content::File { .. }))
        .take(4)
        .cloned()
        .collect();
    let links: Vec<Message> = recent
        .iter()
        .rev()
        .filter(|m| !m.recalled && matches!(m.content, Content::Link { .. }))
        .take(3)
        .cloned()
        .collect();
    let members = if group {
        backend
            .groups()
            .ok()
            .and_then(|gs| gs.into_iter().find(|g| g.id == id))
    } else {
        None
    };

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
    let section_title = "mb-2 text-[14px] font-semibold text-gray-800";

    rsx! {
        // Màn hình hẹp (< 1280px): panel nổi đè lên khung chat.
        aside { class: "scroll-thin z-20 flex w-[344px] shrink-0 flex-col overflow-y-auto border-l border-line bg-white max-xl:absolute max-xl:inset-y-0 max-xl:right-0 max-xl:shadow-2xl",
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
                div { class: "text-center text-[17px] font-semibold", "{title}" }
                div { class: "mt-1 flex gap-6",
                    button { class: "flex w-20 flex-col items-center gap-1.5 text-[12px] text-gray-700", onclick: toggle_pin,
                        span {
                            class: if pinned { "flex h-9 w-9 items-center justify-center rounded-full bg-[#e5efff] text-primary" } else { "flex h-9 w-9 items-center justify-center rounded-full bg-gray-100 text-gray-700 hover:bg-gray-200" },
                            Icon { name: if pinned { I::PinOff } else { I::Pin }, size: 18 }
                        }
                        if pinned { "Bỏ ghim" } else { "Ghim hội thoại" }
                    }
                    button {
                        class: "flex w-20 flex-col items-center gap-1.5 text-center text-[12px] text-gray-700",
                        title: if muted { "Bật thông báo" } else { "Tắt thông báo" },
                        onclick: toggle_mute,
                        span {
                            class: if muted { "flex h-9 w-9 items-center justify-center rounded-full bg-[#e5efff] text-primary" } else { "flex h-9 w-9 items-center justify-center rounded-full bg-gray-100 text-gray-700 hover:bg-gray-200" },
                            Icon { name: if muted { I::BellOff } else { I::Bell }, size: 18 }
                        }
                        if muted { "Bật thông báo" } else { "Tắt thông báo" }
                    }
                }
            }
            if let Some(g) = members {
                div { class: section,
                    div { class: section_title, "Thành viên ({g.member_count})" }
                    for uid in g.member_ids.iter().take(6).cloned() {
                        {
                            let name = backend.user(&uid).map(|u| u.display_name).unwrap_or_else(|| uid.clone());
                            let admin = g.admin_ids.contains(&uid);
                            rsx! {
                                div { key: "{uid}", class: "flex items-center gap-2.5 py-1.5",
                                    Avatar { name: name.clone(), size: 32 }
                                    span { class: "flex-1 truncate text-[14px]", "{name}" }
                                    if admin {
                                        span { class: "rounded bg-[#e5efff] px-1.5 text-[11px] font-medium text-primary", "Trưởng nhóm" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            div { class: section,
                div { class: section_title, "Ảnh/Video" }
                if media.is_empty() {
                    div { class: "text-[13px] text-gray-500", "Chưa có ảnh/video nào trong hội thoại" }
                } else {
                    div { class: "grid grid-cols-4 gap-1",
                        for m in media {
                            {
                                let (src, video) = match &m.content {
                                    Content::Image { url, thumb_url, .. } => (thumb_url.clone().unwrap_or(url.clone()), false),
                                    Content::Video { thumb_url, .. } => (thumb_url.clone().unwrap_or_default(), true),
                                    Content::Gif { url, thumb_url } => (thumb_url.clone().unwrap_or(url.clone()), false),
                                    _ => (String::new(), false),
                                };
                                rsx! {
                                    div { key: "{m.id}", class: "relative aspect-square overflow-hidden rounded bg-gray-200",
                                        if !src.is_empty() {
                                            img { class: "h-full w-full object-cover", src: "{src}", alt: "" }
                                        }
                                        if video {
                                            span { class: "absolute inset-0 flex items-center justify-center text-white",
                                                Icon { name: I::Play, size: 18 }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            div { class: section,
                div { class: section_title, "File" }
                if files.is_empty() {
                    div { class: "text-[13px] text-gray-500", "Chưa có file nào được chia sẻ" }
                }
                for m in files {
                    if let Content::File { name, size, url } = &m.content {
                        a { key: "{m.id}", href: "{url}", target: "_blank", class: "flex items-center gap-2.5 rounded-md py-1.5 hover:bg-gray-50",
                            span { class: "flex h-9 w-8 shrink-0 items-end justify-center rounded bg-gray-500 pb-1 text-[9px] font-bold text-white",
                                {file_ext(name)}
                            }
                            span { class: "min-w-0 flex-1",
                                span { class: "block truncate text-[13.5px] text-gray-900", "{name}" }
                                span { class: "block text-[12px] text-gray-500", "{file_size(*size)} · {list_time(m.sent_at)}" }
                            }
                        }
                    }
                }
            }
            div { class: "px-4 py-3",
                div { class: section_title, "Link" }
                if links.is_empty() {
                    div { class: "text-[13px] text-gray-500", "Chưa có link nào được chia sẻ" }
                }
                for m in links {
                    if let Content::Link { url, title, .. } = &m.content {
                        a { key: "{m.id}", href: "{url}", target: "_blank", class: "flex items-center gap-2.5 rounded-md py-1.5 hover:bg-gray-50",
                            span { class: "flex h-9 w-9 shrink-0 items-center justify-center rounded bg-gray-100 text-gray-500",
                                Icon { name: I::Link, size: 16 }
                            }
                            span { class: "min-w-0 flex-1",
                                span { class: "block truncate text-[13.5px] text-gray-900", {title.clone().unwrap_or_else(|| url.clone())} }
                                span { class: "block truncate text-[12px] text-primary", "{domain(url)}" }
                            }
                        }
                    }
                }
            }
        }
    }
}
