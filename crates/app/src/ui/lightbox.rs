//! Trình xem ảnh toàn cửa sổ: nền tối, ảnh vừa khung, trước/sau giữa các ảnh của hội thoại đang
//! tải, dải ảnh nhỏ, Esc / bấm ra ngoài để đóng, "Lưu về máy", "Mở bản gốc". Ảnh hiển thị qua
//! cache (`Backend::media_src`).

use dioxus::prelude::*;
use shared::model::{Content, Message};

use super::chat::ExtLink;
use super::format::{clock, list_time, sender_label};
use super::media::{media_src, save_to_disk, saveable};
use super::state::{use_backend, use_ui};
use crate::icons::{I, Icon};

#[derive(Clone, PartialEq, Debug)]
pub struct GalleryItem {
    pub msg_id: String,
    /// Ảnh gốc.
    pub url: String,
    /// Ảnh nhỏ cho dải ảnh.
    pub thumb: String,
    pub caption: Option<String>,
    pub sender: String,
    pub when: String,
    /// Tên tệp khi "Lưu về máy".
    pub file_name: String,
}

/// Bộ ảnh đang xem và vị trí hiện tại.
#[derive(Clone, PartialEq, Debug)]
pub struct Gallery {
    pub items: Vec<GalleryItem>,
    pub index: usize,
}

impl Gallery {
    /// Ảnh (kể cả GIF) của danh sách tin, thứ tự cũ → mới, mở ở tin `current`.
    pub fn from_messages<'a>(
        msgs: impl IntoIterator<Item = &'a Message>,
        current: &str,
    ) -> Option<Self> {
        let items: Vec<GalleryItem> = msgs.into_iter().filter_map(item_of).collect();
        let index = items.iter().position(|i| i.msg_id == current)?;
        Some(Self { items, index })
    }
}

fn item_of(m: &Message) -> Option<GalleryItem> {
    if m.recalled {
        return None;
    }
    let (url, thumb, caption) = match &m.content {
        Content::Image {
            url,
            thumb_url,
            caption,
            ..
        } => (url.clone(), thumb_url.clone(), caption.clone()),
        Content::Gif { url, thumb_url } => (url.clone(), thumb_url.clone(), None),
        _ => return None,
    };
    if url.is_empty() {
        return None; // đang tải lên
    }
    let day = list_time(m.sent_at);
    let time = clock(m.sent_at);
    let when = if day == time {
        format!("Hôm nay lúc {time}")
    } else {
        format!("{day} lúc {time}")
    };
    let file_name = saveable(m).map(|(_, n)| n).unwrap_or_default();
    Some(GalleryItem {
        file_name,
        msg_id: m.id.clone(),
        thumb: thumb.unwrap_or_else(|| url.clone()),
        url,
        caption: caption.filter(|c| !c.trim().is_empty()),
        sender: sender_label(m),
        when,
    })
}

#[component]
pub fn Lightbox() -> Element {
    let ui = use_ui();
    let backend = use_backend();
    let mut gallery = ui.lightbox;
    let _ = (ui.media_rev)();
    let Some(g) = gallery() else {
        return rsx! {};
    };
    let n = g.items.len();
    let index = g.index.min(n.saturating_sub(1));
    let Some(cur) = g.items.get(index).cloned() else {
        return rsx! {};
    };
    let mut go = move |delta: isize| {
        if let Some(g) = gallery.write().as_mut() {
            let next = g.index as isize + delta;
            if (0..g.items.len() as isize).contains(&next) {
                g.index = next as usize;
            }
        }
    };
    let has_prev = index > 0;
    let has_next = index + 1 < n;
    let nav_btn = "absolute top-1/2 z-10 flex h-12 w-12 -translate-y-1/2 items-center justify-center rounded-full bg-white/10 text-white transition hover:bg-white/25 disabled:pointer-events-none disabled:opacity-0";
    let top_btn = "flex h-9 items-center gap-1.5 rounded-md px-2.5 text-[13px] text-white/85 hover:bg-white/15 hover:text-white";

    rsx! {
        div {
            class: "fixed inset-0 z-[70] flex flex-col bg-[#0b0d12]/95 text-white outline-none select-none",
            role: "dialog",
            aria_modal: "true",
            aria_label: "Xem ảnh",
            tabindex: "0",
            onmounted: move |e| async move {
                let _ = e.set_focus(true).await;
            },
            onkeydown: move |e| match e.key() {
                Key::Escape => gallery.set(None),
                Key::ArrowLeft => go(-1),
                Key::ArrowRight => go(1),
                _ => {}
            },
            // Thanh trên: người gửi, thời gian, số thứ tự, mở bản gốc, đóng.
            div { class: "flex h-14 shrink-0 items-center gap-3 px-4",
                div { class: "min-w-0 flex-1",
                    div { class: "truncate text-[14px] font-semibold", "{cur.sender}" }
                    div { class: "truncate text-[12px] text-white/60", "{cur.when}" }
                }
                span { class: "rounded-full bg-white/10 px-2.5 py-0.5 text-[12.5px] tabular-nums text-white/80", "{index + 1} / {n}" }
                if !cur.file_name.is_empty() {
                    button {
                        class: top_btn,
                        title: "Lưu ảnh vào thư mục Tải về",
                        onclick: {
                            let (backend, url, name) = (backend.clone(), cur.url.clone(), cur.file_name.clone());
                            move |_| save_to_disk(backend.clone(), ui, url.clone(), name.clone())
                        },
                        Icon { name: I::Download, size: 16 }
                        "Lưu về máy"
                    }
                }
                ExtLink { href: cur.url.clone(), class: top_btn.to_string(), title: "Mở ảnh gốc ở trình duyệt",
                    Icon { name: I::ExternalLink, size: 16 }
                    "Mở bản gốc"
                }
                button {
                    class: "flex h-9 w-9 items-center justify-center rounded-full text-white/85 hover:bg-white/15 hover:text-white",
                    title: "Đóng (Esc)",
                    onclick: move |_| gallery.set(None),
                    Icon { name: I::X, size: 22 }
                }
            }
            // Ảnh; bấm ra ngoài ảnh để đóng.
            div {
                class: "relative flex min-h-0 flex-1 items-center justify-center px-20 py-2",
                onclick: move |_| gallery.set(None),
                button {
                    class: "{nav_btn} left-5",
                    title: "Ảnh trước (←)",
                    disabled: !has_prev,
                    onclick: move |e| {
                        e.stop_propagation();
                        go(-1);
                    },
                    Icon { name: I::ChevronLeft, size: 28 }
                }
                img {
                    key: "{cur.msg_id}",
                    class: "max-h-full max-w-full rounded object-contain shadow-2xl",
                    src: "{media_src(&backend, &cur.url)}",
                    alt: "Hình ảnh",
                    onclick: move |e| e.stop_propagation(),
                }
                button {
                    class: "{nav_btn} right-5",
                    title: "Ảnh sau (→)",
                    disabled: !has_next,
                    onclick: move |e| {
                        e.stop_propagation();
                        go(1);
                    },
                    Icon { name: I::ChevronRight, size: 28 }
                }
            }
            if let Some(c) = cur.caption.clone() {
                div { class: "shrink-0 px-6 pb-1 text-center text-[14px] text-white/90", "{c}" }
            }
            // Dải ảnh nhỏ.
            if n > 1 {
                div { class: "scroll-thin flex h-[76px] shrink-0 items-center justify-center gap-1.5 overflow-x-auto px-4 pb-2",
                    for (i, it) in g.items.iter().enumerate() {
                        button {
                            key: "{it.msg_id}",
                            class: "h-14 w-14 shrink-0 overflow-hidden rounded-md transition",
                            class: if i == index { "ring-2 ring-white" } else { "opacity-50 hover:opacity-90" },
                            title: "Ảnh {i + 1}",
                            onclick: move |_| {
                                if let Some(g) = gallery.write().as_mut() {
                                    g.index = i;
                                }
                            },
                            img { class: "h-full w-full object-cover", src: "{media_src(&backend, &it.thumb)}", alt: "" }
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
    use shared::model::{SendStatus, ThreadKind};

    fn msg(id: &str, content: Content) -> Message {
        Message {
            styles: Vec::new(),
            ttl_ms: None,
            urgency: Default::default(),
            id: id.into(),
            client_id: id.into(),
            thread_id: "t".into(),
            thread_kind: ThreadKind::User,
            sender_id: "u".into(),
            sender_name: Some("An".into()),
            is_self: false,
            content,
            quote: None,
            mentions: Vec::new(),
            reactions: Vec::new(),
            recalled: false,
            status: SendStatus::Sent,
            sent_at: crate::util::now(),
        }
    }

    fn img(id: &str) -> Message {
        msg(
            id,
            Content::Image {
                group_layout_id: None,
                url: format!("https://x/{id}.jpg"),
                thumb_url: None,
                width: None,
                height: None,
                caption: None,
            },
        )
    }

    #[test]
    fn gallery_collects_images_in_order() {
        let mut recalled = img("c");
        recalled.recalled = true;
        let list = vec![
            img("a"),
            msg("t1", Content::Text { text: "hi".into() }),
            img("b"),
            recalled,
            img("d"),
        ];
        let g = Gallery::from_messages(&list, "b").expect("có ảnh");
        let ids: Vec<&str> = g.items.iter().map(|i| i.msg_id.as_str()).collect();
        assert_eq!(ids, ["a", "b", "d"]);
        assert_eq!(g.index, 1);
        assert_eq!(g.items[0].thumb, "https://x/a.jpg");
        assert!(Gallery::from_messages(&list, "t1").is_none());
    }
}
