//! Panel thông tin hội thoại (bên phải): ảnh đại diện, ghim, thành viên, ảnh/video, file, link.
//! Ảnh/file/link lấy từ các tin gần nhất trên máy; mỗi mục có "Xem tất cả" để mở rộng.

use dioxus::prelude::*;
use shared::model::{Content, Message, ThreadKind};

use super::avatar::Avatar;
use super::chat::ExtLink;
use super::format::{domain, file_ext, file_size, list_time};
use super::lightbox::Gallery;
use super::state::{use_backend, use_convs, use_ui};
use crate::icons::{I, Icon};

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
            div { class: "px-4 py-3",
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
                    class: "flex items-center gap-0.5 rounded px-1.5 py-0.5 text-[12.5px] font-medium text-primary hover:bg-[#e5efff]",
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
