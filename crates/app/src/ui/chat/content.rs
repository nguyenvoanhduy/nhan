//! Hiển thị nội dung tin theo loại: chữ (có @nhắc tên), ảnh (bấm → trình xem ảnh; chú thích có
//! @nhắc tên), album (lưới 2/3/4+ ảnh — `AlbumGrid`), file (bấm → mở / tải, nút "Lưu về máy"),
//! sticker, link, video (phát ngay trong khung), tin thoại (trình phát `voice::VoicePlayer`), GIF,
//! bình chọn, danh thiếp, vị trí, nhắc hẹn; lớp phủ "đang gửi" / "lỗi" cho media. Ảnh nhận được
//! hiển thị qua cache (`Backend::media_src`), vẽ lại khi có `AppEvent::MediaCached`.

use dioxus::prelude::*;
use shared::Timestamp;
use shared::model::{Content, Mention, Message, SendStatus, TextStyle, ThreadKind};

use super::ThreadMsgs;
use super::attach::ext_color;
use super::styles::{Mark, Seg, is_group_link, layout};
use super::voice::VoicePlayer;
use crate::icons::{I, Icon};
use crate::ui::avatar::Avatar;
use crate::ui::format::{domain, duration, file_ext, file_size, when_label};
use crate::ui::lightbox::Gallery;
use crate::ui::media::{media_src, save_to_disk};
use crate::ui::poll::PollCard;
use crate::ui::state::{Dialog, use_backend, use_ui};
use crate::util::now;

/// Nội dung hiển thị không cần khung bong bóng (ảnh/sticker/GIF/video không chú thích).
pub fn is_bare(c: &Content) -> bool {
    match c {
        Content::Image { caption, .. } | Content::Video { caption, .. } => {
            caption.as_deref().is_none_or(|c| c.trim().is_empty())
        }
        Content::Sticker { .. } | Content::Gif { .. } => true,
        _ => false,
    }
}

/// Kích thước hiển thị ảnh: giữ tỉ lệ, tối đa 300×340.
fn fit(width: Option<u32>, height: Option<u32>) -> (u32, u32) {
    const MAX_W: f64 = 300.0;
    const MAX_H: f64 = 340.0;
    match (width, height) {
        (Some(w), Some(h)) if w > 0 && h > 0 => {
            let (w, h) = (f64::from(w), f64::from(h));
            let k = (MAX_W / w).min(MAX_H / h).min(1.0);
            (
                (w * k).round().max(80.0) as u32,
                (h * k).round().max(60.0) as u32,
            )
        }
        _ => (260, 195),
    }
}

/// Khung video theo tỉ lệ thật (dọc không bị cắt): tối đa 300×340; chưa biết → 300×169 (16:9).
fn video_fit(width: Option<u32>, height: Option<u32>) -> (u32, u32) {
    match (width, height) {
        (Some(w), Some(h)) if w > 0 && h > 0 => fit(Some(w), Some(h)),
        _ => (300, 169),
    }
}

/// Link mở ra ngoài: web → tab mới; desktop → trình duyệt mặc định.
///
/// Trên desktop, Dioxus chặn cú bấm vào `<a>` có listener `onclick` (không `prevent_default`) và
/// mở `href` bằng trình duyệt hệ thống — thiếu listener thì WebView2 tự mở cửa sổ popup.
#[component]
pub fn ExtLink(
    href: String,
    #[props(default)] class: String,
    #[props(default)] title: Option<String>,
    #[props(default)] download: Option<String>,
    children: Element,
) -> Element {
    rsx! {
        a {
            href: "{href}",
            target: "_blank",
            rel: "noopener noreferrer",
            class: "{class}",
            title,
            download,
            onclick: move |e| e.stop_propagation(),
            {children}
        }
    }
}

/// Lớp phủ trạng thái gửi trên ảnh/video: đang gửi (vòng quay) / lỗi (cảnh báo đỏ).
#[component]
fn SendOverlay(status: SendStatus) -> Element {
    match status {
        SendStatus::Sent => rsx! {},
        SendStatus::Pending => rsx! {
            span { class: "absolute inset-0 flex items-center justify-center bg-white/35", title: "Đang gửi",
                span { class: "flex items-center gap-1.5 rounded-full bg-black/60 px-2.5 py-1 text-[12px] font-medium text-white",
                    Icon { name: I::Spinner, size: 14 }
                    "Đang gửi"
                }
            }
        },
        SendStatus::Failed => rsx! {
            span { class: "absolute inset-0 flex items-center justify-center bg-black/30", title: "Gửi không thành công",
                span { class: "flex h-10 w-10 items-center justify-center rounded-full bg-surface text-red-600 shadow",
                    Icon { name: I::Alert, size: 22, stroke: 2.5 }
                }
            }
        },
    }
}

#[component]
pub fn MessageContent(msg: Message, bare: bool, #[props(default)] time: Option<String>) -> Element {
    let ui = use_ui();
    let backend = use_backend();
    // Vẽ lại khi ảnh vừa vào cache.
    let _ = (ui.media_rev)();
    let thread = try_use_context::<ThreadMsgs>();
    let status = msg.status;
    let time_pill_text = time.clone();
    let time_pill = time.map(|t| {
        rsx! {
            span { class: "absolute right-1.5 bottom-1.5 rounded-full bg-black/45 px-1.5 text-[11px] leading-[18px] text-white", "{t}" }
        }
    });
    // Mở trình xem ảnh với các ảnh của hội thoại đang tải.
    let open_viewer = {
        let msg = msg.clone();
        move |_: MouseEvent| {
            let g = thread
                .and_then(|t| Gallery::from_messages(t.0.read().iter(), &msg.id))
                .or_else(|| Gallery::from_messages([&msg], &msg.id));
            let mut lightbox = ui.lightbox;
            lightbox.set(g);
        }
    };
    match msg.content.clone() {
        Content::Text { text } => rsx! {
            RichText { text, mentions: msg.mentions.clone(), styles: msg.styles.clone() }
        },
        Content::Image {
            url,
            thumb_url,
            width,
            height,
            caption,
            ..
        } => {
            let (w, h) = fit(width, height);
            let src = media_src(
                &backend,
                &thumb_url.filter(|t| !t.is_empty()).unwrap_or(url),
            );
            let rounded = if bare { "rounded-lg" } else { "rounded-md" };
            // Bản "đang gửi" đầu tiên chưa có URL (đang tải lên) → khung giữ chỗ.
            let ready = !src.is_empty();
            rsx! {
                div {
                    class: "relative block overflow-hidden {rounded} bg-gray-200",
                    class: if ready { "cursor-zoom-in" },
                    style: "width:{w}px;height:{h}px",
                    role: "button",
                    title: if ready { "Xem ảnh" } else { "Đang tải ảnh lên" },
                    onclick: move |e| {
                        if ready {
                            open_viewer(e);
                        }
                    },
                    if ready {
                        img { class: "h-full w-full object-cover", src: "{src}", alt: "Hình ảnh", loading: "lazy" }
                    } else {
                        span { class: "flex h-full w-full flex-col items-center justify-center gap-2 border border-black/5 bg-gradient-to-br from-[#e3e7ec] to-[#cdd4dc] text-gray-500",
                            Icon { name: I::Image, size: 34, stroke: 1.5 }
                            if status == SendStatus::Pending {
                                span { class: "flex items-center gap-1.5 text-[12px] font-medium",
                                    Icon { name: I::Spinner, size: 13 }
                                    "Đang tải lên…"
                                }
                            }
                        }
                    }
                    if ready || status == SendStatus::Failed {
                        SendOverlay { status }
                    }
                    {time_pill}
                }
                if let Some(c) = caption.filter(|c| !c.trim().is_empty()) {
                    div { class: "mt-1.5", style: "max-width:{w}px",
                        RichText { text: c, mentions: msg.mentions.clone() }
                    }
                }
            }
        }
        Content::File { url, name, size } => {
            let ext = file_ext(&name);
            let color = ext_color(&ext);
            let label = if ext.is_empty() {
                "FILE".to_string()
            } else {
                ext.clone()
            };
            let body = rsx! {
                div { class: "flex h-12 w-10 shrink-0 items-end justify-center rounded-md pb-1.5 text-[10px] font-bold text-white", style: "background:{color}",
                    "{label}"
                }
                div { class: "min-w-0 flex-1",
                    div { class: "line-clamp-2 break-all text-[14px] font-medium text-gray-900", "{name}" }
                    div { class: "mt-0.5 text-[12px] text-gray-500",
                        match status {
                            SendStatus::Pending => rsx! { "Đang gửi · {file_size(size)}" },
                            SendStatus::Failed => rsx! { span { class: "text-red-600", "Gửi không thành công" } " · {file_size(size)}" },
                            SendStatus::Sent => rsx! { "{file_size(size)}" },
                        }
                    }
                }
                match status {
                    SendStatus::Pending => rsx! {
                        span { class: "flex h-8 w-8 shrink-0 items-center justify-center rounded-full bg-black/5 text-primary", title: "Đang gửi",
                            Icon { name: I::Spinner, size: 16 }
                        }
                    },
                    SendStatus::Failed => rsx! {
                        span { class: "flex h-8 w-8 shrink-0 items-center justify-center rounded-full bg-red-50 text-red-600", title: "Gửi không thành công",
                            Icon { name: I::Alert, size: 16 }
                        }
                    },
                    SendStatus::Sent => rsx! {},
                }
            };
            let row = "group/file flex w-[300px] max-w-full items-center gap-3 py-0.5";
            if status == SendStatus::Sent && !url.is_empty() {
                let (save_url, save_name) = (url.clone(), name.clone());
                rsx! {
                    div { class: row,
                        ExtLink { href: url, class: "flex min-w-0 flex-1 items-center gap-3".to_string(), title: format!("Mở {name}"),
                            {body}
                        }
                        button {
                            class: "flex h-8 w-8 shrink-0 items-center justify-center rounded-full bg-black/5 text-gray-600 transition hover:bg-primary hover:text-white dark:bg-white/10",
                            title: "Lưu về máy",
                            onclick: move |e| {
                                e.stop_propagation();
                                save_to_disk(backend.clone(), ui, save_url.clone(), save_name.clone());
                            },
                            Icon { name: I::Download, size: 16 }
                        }
                    }
                }
            } else {
                rsx! {
                    div { class: row, {body} }
                }
            }
        }
        Content::Sticker { url, .. } => {
            let dim = if status == SendStatus::Sent {
                ""
            } else {
                "opacity-60"
            };
            match url {
                Some(u) => rsx! {
                    div { class: "relative {dim}",
                        img { class: "h-[120px] w-[120px] object-contain", src: "{u}", alt: "Sticker" }
                        {time_pill}
                    }
                },
                None => rsx! {
                    div { class: "flex h-[120px] w-[120px] flex-col items-center justify-center gap-1 rounded-xl bg-white/70 text-gray-400 {dim}",
                        Icon { name: I::Sticker, size: 36 }
                        span { class: "text-[12px]", "Sticker" }
                    }
                },
            }
        }
        Content::Gif { url, thumb_url } => {
            let src = media_src(&backend, &thumb_url.unwrap_or(url));
            rsx! {
                div {
                    class: "relative w-[220px] cursor-zoom-in overflow-hidden rounded-lg bg-gray-200",
                    role: "button",
                    title: "Xem ảnh",
                    onclick: open_viewer,
                    img { class: "block w-full", src: "{src}", alt: "GIF" }
                    span { class: "absolute top-1.5 left-1.5 rounded bg-black/55 px-1.5 text-[11px] font-bold leading-[18px] text-white", "GIF" }
                    SendOverlay { status }
                    {time_pill}
                }
            }
        }
        Content::Video {
            url,
            thumb_url,
            duration_ms,
            caption,
            width,
            height,
        } => rsx! {
            VideoCard {
                msg_id: msg.id.clone(),
                url,
                thumb: thumb_url.map(|t| media_src(&backend, &t)),
                duration_ms,
                status,
                time: time_pill_text.clone(),
                size: video_fit(width, height),
            }
            if let Some(c) = caption.filter(|c| !c.trim().is_empty()) {
                div { class: "mt-1.5", style: "max-width:{video_fit(width, height).0}px",
                    RichText { text: c, mentions: msg.mentions.clone() }
                }
            }
        },
        Content::Voice { url, duration_ms } => rsx! {
            VoicePlayer { msg_id: msg.id.clone(), url, duration_ms, status }
        },
        Content::Link {
            url,
            title,
            description,
            thumb_url,
        } => {
            let host = domain(&url).to_string();
            rsx! {
                ExtLink { href: url.clone(), class: "block break-all text-[15px] text-primary hover:underline", "{url}" }
                ExtLink { href: url.clone(), class: "mt-2 flex w-[320px] max-w-full overflow-hidden rounded-md border border-black/10 bg-surface",
                    if let Some(t) = thumb_url {
                        img { class: "h-[76px] w-[76px] shrink-0 object-cover", src: "{media_src(&backend, &t)}", alt: "" }
                    } else {
                        span { class: "flex h-[76px] w-[76px] shrink-0 items-center justify-center bg-gray-100 text-gray-400",
                            Icon { name: I::Link, size: 24 }
                        }
                    }
                    span { class: "flex min-w-0 flex-1 flex-col justify-center px-2.5 py-1.5",
                        if let Some(t) = title {
                            span { class: "line-clamp-2 text-[13.5px] font-semibold leading-snug text-gray-900", "{t}" }
                        }
                        if let Some(d) = description {
                            span { class: "mt-0.5 line-clamp-1 text-[12px] text-gray-500", "{d}" }
                        }
                        span { class: "mt-0.5 truncate text-[11.5px] text-gray-400", "{host}" }
                    }
                }
            }
        }
        Content::Poll { poll_id, question } => rsx! {
            PollCard { poll_id, question }
        },
        Content::Contact {
            user_id,
            name,
            avatar_url,
            phone,
        } => rsx! {
            ContactCard { user_id, name, avatar_url, phone }
        },
        Content::Location {
            lat,
            lng,
            title,
            address,
        } => rsx! {
            LocationCard { lat, lng, title, address }
        },
        Content::Reminder { title, at } => rsx! {
            ReminderCard { title, at }
        },
        Content::Unsupported { summary, .. } => rsx! {
            div { class: "flex items-center gap-1.5 text-[14px] italic text-gray-500",
                Icon { name: I::Info, size: 14 }
                "{summary}"
            }
        },
    }
}

/// Video: ảnh khung đầu + thời lượng; bấm để phát ngay trong khung (thẻ `<video controls>`).
/// Không phát được (định dạng / mạng) → nút mở bằng trình duyệt.
#[component]
fn VideoCard(
    msg_id: String,
    url: String,
    thumb: Option<String>,
    duration_ms: Option<u64>,
    status: SendStatus,
    time: Option<String>,
    /// Kích thước khung (px), theo tỉ lệ thật của video (`video_fit`).
    size: (u32, u32),
) -> Element {
    let mut playing = use_signal(|| false);
    let mut failed = use_signal(|| false);
    let ready = !url.is_empty();
    let (w, h) = size;
    let portrait = h > w;
    rsx! {
        div {
            class: "relative max-w-full overflow-hidden rounded-lg bg-[#1f2329]",
            style: "width:{w}px;height:{h}px",
            "data-video-msg": "{msg_id}",
            "data-portrait": portrait,
            if playing() && !failed() {
                video {
                    class: "h-full w-full bg-black object-contain",
                    src: "{url}",
                    controls: true,
                    autoplay: true,
                    "playsinline": "true",
                    onerror: move |_| failed.set(true),
                }
            } else {
                if let Some(t) = thumb.filter(|t| !t.is_empty()) {
                    img { class: "h-full w-full object-cover", src: "{t}", alt: "Video" }
                }
                if failed() {
                    span { class: "absolute inset-0 flex flex-col items-center justify-center gap-2 bg-black/65 px-4 text-center text-white",
                        Icon { name: I::Alert, size: 22 }
                        span { class: "text-[13px]", "Không phát được video trong ứng dụng" }
                        ExtLink {
                            href: url.clone(),
                            class: "flex items-center gap-1.5 rounded-full bg-white/15 px-3 py-1 text-[12.5px] font-semibold hover:bg-white/25".to_string(),
                            Icon { name: I::ExternalLink, size: 13 }
                            "Mở bằng trình duyệt"
                        }
                    }
                } else {
                    button {
                        class: "absolute inset-0 flex items-center justify-center",
                        class: if ready { "cursor-pointer" } else { "cursor-default" },
                        title: if ready { "Phát video" } else { "Đang tải video lên" },
                        disabled: !ready,
                        onclick: move |_| playing.set(true),
                        span { class: "flex h-12 w-12 items-center justify-center rounded-full bg-black/50 pl-1 text-white ring-2 ring-white/70 transition hover:scale-110",
                            if ready {
                                Icon { name: I::Play, size: 22 }
                            } else {
                                Icon { name: I::Spinner, size: 22 }
                            }
                        }
                    }
                    if let Some(d) = duration_ms {
                        span { class: "pointer-events-none absolute bottom-1.5 left-1.5 flex items-center gap-1 rounded-full bg-black/55 px-1.5 text-[11px] leading-[18px] text-white",
                            Icon { name: I::Video, size: 12 }
                            "{duration(d)}"
                        }
                    }
                    if ready || status == SendStatus::Failed {
                        span { class: "pointer-events-none", SendOverlay { status } }
                    }
                    if let Some(t) = time {
                        span { class: "pointer-events-none absolute right-1.5 bottom-1.5 rounded-full bg-black/45 px-1.5 text-[11px] leading-[18px] text-white", "{t}" }
                    }
                }
            }
        }
    }
}

/// Chú thích đầu tiên (kèm @nhắc tên) của một album.
fn album_caption(msgs: &[Message]) -> Option<(String, Vec<Mention>)> {
    msgs.iter().find_map(|m| match &m.content {
        Content::Image {
            caption: Some(c), ..
        } if !c.trim().is_empty() => Some((c.clone(), m.mentions.clone())),
        _ => None,
    })
}

/// Lưới album (các ảnh liền nhau của cùng người gửi): 2 ảnh cạnh nhau; 3 ảnh = một ảnh lớn trên +
/// hai ảnh dưới; từ 4 ảnh = lưới 2×2, ô cuối hiện "+N" khi còn ảnh. Bấm ảnh → trình xem ảnh.
#[component]
pub fn AlbumGrid(msgs: Vec<Message>, #[props(default)] time: Option<String>) -> Element {
    let ui = use_ui();
    let backend = use_backend();
    let _ = (ui.media_rev)();
    let thread = try_use_context::<ThreadMsgs>();
    let n = msgs.len();
    let extra = n.saturating_sub(4);
    let caption = album_caption(&msgs);
    let all = msgs.clone();
    let open = move |id: String| {
        let g = thread
            .and_then(|t| Gallery::from_messages(t.0.read().iter(), &id))
            .or_else(|| Gallery::from_messages(all.iter(), &id));
        let mut lightbox = ui.lightbox;
        lightbox.set(g);
    };
    let tiles: Vec<(usize, Message)> = msgs.iter().take(4).cloned().enumerate().collect();
    rsx! {
        div {
            class: "relative grid w-[300px] max-w-full grid-cols-2 gap-0.5 overflow-hidden rounded-lg",
            "data-album": "{n}",
            for (i, m) in tiles {
                {
                    let (url, thumb) = match &m.content {
                        Content::Image { url, thumb_url, .. } => (url.clone(), thumb_url.clone()),
                        _ => (String::new(), None),
                    };
                    let src = media_src(&backend, &thumb.filter(|t| !t.is_empty()).unwrap_or(url));
                    let ready = !src.is_empty();
                    let size = match (n, i) {
                        (3, 0) => "col-span-2 h-[170px]",
                        (3, _) => "h-[130px]",
                        _ => "h-[150px]",
                    };
                    let more = i == 3 && extra > 0;
                    // "+N" mở ở ảnh đầu tiên bị ẩn.
                    let target = if more { msgs[4].id.clone() } else { m.id.clone() };
                    let open = open.clone();
                    let status = m.status;
                    rsx! {
                        div {
                            key: "{m.id}",
                            class: "relative overflow-hidden bg-gray-200 {size}",
                            class: if ready { "cursor-zoom-in" },
                            role: "button",
                            title: if more { "Xem thêm {extra} ảnh" } else if ready { "Xem ảnh" } else { "Đang tải ảnh lên" },
                            onclick: move |_| {
                                if ready {
                                    open(target.clone());
                                }
                            },
                            if ready {
                                img { class: "h-full w-full object-cover", src: "{src}", alt: "Hình ảnh", loading: "lazy" }
                            } else {
                                span { class: "flex h-full w-full items-center justify-center bg-gradient-to-br from-[#e3e7ec] to-[#cdd4dc] text-gray-500 dark:from-[#2a2f36] dark:to-[#22262c]",
                                    if status == SendStatus::Pending {
                                        Icon { name: I::Spinner, size: 18 }
                                    } else {
                                        Icon { name: I::Image, size: 24, stroke: 1.5 }
                                    }
                                }
                            }
                            if more {
                                span { class: "absolute inset-0 flex items-center justify-center bg-black/50 text-[26px] font-semibold text-white", "+{extra}" }
                            } else if ready || status == SendStatus::Failed {
                                SendOverlay { status }
                            }
                        }
                    }
                }
            }
            if let Some(t) = time {
                span { class: "pointer-events-none absolute right-1.5 bottom-1.5 rounded-full bg-black/45 px-1.5 text-[11px] leading-[18px] text-white", "{t}" }
            }
        }
        if let Some((c, mentions)) = caption {
            div { class: "mt-1.5 max-w-[300px]",
                RichText { text: c, mentions }
            }
        }
    }
}

/// Danh thiếp: ảnh đại diện, tên, SĐT; "Xem hồ sơ" và "Nhắn tin".
#[component]
fn ContactCard(
    user_id: String,
    name: String,
    avatar_url: Option<String>,
    phone: Option<String>,
) -> Element {
    let ui = use_ui();
    let backend = use_backend();
    let me = backend.own_id().as_deref() == Some(user_id.as_str());
    let (id_profile, id_chat) = (user_id.clone(), user_id.clone());
    rsx! {
        div { class: "w-[280px] max-w-full", "data-contact": "{user_id}",
            div { class: "flex items-center gap-1.5 text-[12px] font-semibold uppercase tracking-wide text-gray-500",
                Icon { name: I::IdCard, size: 14 }
                "Danh thiếp"
            }
            button {
                class: "mt-2 flex w-full items-center gap-3 text-left",
                title: "Xem trang cá nhân",
                onclick: move |_| ui.open_profile(&id_profile),
                Avatar { name: name.clone(), url: avatar_url, size: 48 }
                span { class: "min-w-0 flex-1",
                    span { class: "block truncate text-[15px] font-semibold text-gray-900", "{name}" }
                    if let Some(p) = phone {
                        span { class: "block truncate text-[13px] text-gray-500", "{p}" }
                    }
                }
            }
            div { class: "mt-2.5 flex gap-2 border-t border-black/10 pt-2.5 dark:border-white/10",
                button {
                    class: "flex h-8 flex-1 items-center justify-center gap-1.5 rounded-md bg-black/5 text-[13px] font-medium text-gray-800 hover:bg-black/10 dark:bg-white/10 dark:hover:bg-white/15",
                    onclick: move |_| ui.open_profile(&user_id),
                    Icon { name: I::User, size: 15 }
                    "Xem hồ sơ"
                }
                if !me {
                    button {
                        class: "flex h-8 flex-1 items-center justify-center gap-1.5 rounded-md bg-primary-soft text-[13px] font-semibold text-primary hover:brightness-95",
                        onclick: move |_| ui.chat_with(&backend, &id_chat, ThreadKind::User),
                        Icon { name: I::Chat, size: 15 }
                        "Nhắn tin"
                    }
                }
            }
        }
    }
}

/// Link OpenStreetMap tới một toạ độ (không nhúng bản đồ).
pub fn osm_url(lat: f64, lng: f64) -> String {
    format!("https://www.openstreetmap.org/?mlat={lat:.6}&mlon={lng:.6}#map=17/{lat:.6}/{lng:.6}")
}

/// Vị trí: ghim, tên địa điểm, địa chỉ, toạ độ; "Mở bản đồ" mở OpenStreetMap ở trình duyệt.
#[component]
fn LocationCard(lat: f64, lng: f64, title: Option<String>, address: Option<String>) -> Element {
    let href = osm_url(lat, lng);
    let title = title
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| "Vị trí được chia sẻ".into());
    rsx! {
        div { class: "w-[300px] max-w-full", "data-location": "1",
            div { class: "flex items-start gap-3",
                span { class: "flex h-11 w-11 shrink-0 items-center justify-center rounded-full bg-red-50 text-red-600 dark:text-red-300",
                    Icon { name: I::MapPin, size: 22 }
                }
                div { class: "min-w-0 flex-1",
                    div { class: "text-[15px] font-semibold leading-snug text-gray-900", "{title}" }
                    if let Some(a) = address.filter(|a| !a.trim().is_empty()) {
                        div { class: "mt-0.5 text-[13px] leading-snug text-gray-600", "{a}" }
                    }
                    div { class: "mt-0.5 text-[12px] tabular-nums text-gray-400", "{lat:.5}, {lng:.5}" }
                }
            }
            ExtLink {
                href,
                class: "mt-2.5 flex h-8 items-center justify-center gap-1.5 rounded-md bg-primary-soft text-[13px] font-semibold text-primary hover:brightness-95".to_string(),
                title: "Mở bản đồ OpenStreetMap ở trình duyệt".to_string(),
                Icon { name: I::ExternalLink, size: 14 }
                "Mở bản đồ"
            }
        }
    }
}

/// Nhắc hẹn: tiêu đề + thời điểm (đã qua thì mờ đi).
#[component]
fn ReminderCard(title: String, at: Option<Timestamp>) -> Element {
    let past = at.is_some_and(|t| t < now());
    rsx! {
        div { class: "flex w-[280px] max-w-full items-start gap-3", "data-reminder": "1",
            span {
                class: "flex h-11 w-11 shrink-0 items-center justify-center rounded-full",
                class: if past { "bg-gray-100 text-gray-500" } else { "bg-amber-100 text-amber-700 dark:bg-amber-50 dark:text-amber-800" },
                Icon { name: I::Alarm, size: 22 }
            }
            div { class: "min-w-0 flex-1",
                div { class: "text-[12px] font-semibold uppercase tracking-wide text-gray-500", "Nhắc hẹn" }
                div { class: "mt-0.5 break-words text-[15px] font-semibold leading-snug text-gray-900", "{title}" }
                if let Some(t) = at {
                    div {
                        class: "mt-0.5 flex items-center gap-1 text-[13px]",
                        class: if past { "text-gray-500" } else { "text-amber-700 dark:text-amber-800" },
                        Icon { name: I::Clock, size: 13 }
                        "{when_label(t)}"
                        if past {
                            span { class: "ml-1 text-gray-400", "· Đã qua" }
                        }
                    }
                }
            }
        }
    }
}

/// Đoạn chữ: kiểu chữ Zalo (đậm, nghiêng, gạch, màu, cỡ, danh sách, thụt lề), @nhắc tên và link
/// (vị trí theo UTF-16 như Zalo). Link `zalo.me/g/...` mở hộp thoại vào nhóm thay vì trình duyệt.
#[component]
pub fn RichText(
    text: String,
    mentions: Vec<Mention>,
    #[props(default)] styles: Vec<TextStyle>,
) -> Element {
    let ui = use_ui();
    let lines = layout(&text, &styles, &mentions);
    let by_line = lines.iter().any(|l| l.mark.is_some() || l.indent > 0);
    let seg_view = move |i: usize, seg: Seg| {
        let mut class = String::new();
        if seg.bold {
            class.push_str(" font-semibold");
        }
        if seg.italic {
            class.push_str(" italic");
        }
        if seg.mention {
            class.push_str(" font-medium text-primary");
        }
        let css = seg.css();
        match seg.link.clone() {
            Some(url) if is_group_link(&url) => {
                let target = url.clone();
                rsx! {
                    a {
                        key: "{i}",
                        href: "{url}",
                        class: "cursor-pointer text-primary {class}",
                        style: "{css}",
                        title: "Xem nhóm và tham gia",
                        "data-group-link": "1",
                        onclick: move |e| {
                            e.prevent_default();
                            e.stop_propagation();
                            let mut dialog = ui.dialog;
                            dialog.set(Some(Dialog::JoinGroup(target.clone())));
                        },
                        "{seg.text}"
                    }
                }
            }
            Some(url) => rsx! {
                ExtLink { key: "{i}", href: url, class: format!("text-primary hover:opacity-80 {class}"),
                    span { style: "{css}", "{seg.text}" }
                }
            },
            None => rsx! {
                span { key: "{i}", class: "{class}", style: "{css}", "{seg.text}" }
            },
        }
    };
    if !by_line {
        // Như cũ: một khối, `\n` giữ nguyên.
        let mut segs: Vec<Seg> = Vec::new();
        for (n, l) in lines.into_iter().enumerate() {
            if n > 0 {
                segs.push(Seg {
                    text: "\n".into(),
                    ..Seg::default()
                });
            }
            segs.extend(l.segs);
        }
        return rsx! {
            div { class: "whitespace-pre-wrap break-words text-[15px] leading-snug text-gray-900", "data-rich": "{styles.len()}",
                for (i, seg) in segs.into_iter().enumerate() {
                    {seg_view(i, seg)}
                }
            }
        };
    }
    rsx! {
        div { class: "break-words text-[15px] leading-snug text-gray-900", "data-rich": "{styles.len()}",
            for (n, line) in lines.into_iter().enumerate() {
                div {
                    key: "{n}",
                    class: "flex whitespace-pre-wrap",
                    style: if line.indent > 0 { format!("padding-left:{}px", u32::from(line.indent) * 20) } else { String::new() },
                    match line.mark {
                        Some(Mark::Bullet) => rsx! { span { class: "w-5 shrink-0 select-none text-gray-500", "•" } },
                        Some(Mark::Number(k)) => rsx! { span { class: "min-w-5 shrink-0 select-none pr-1 tabular-nums text-gray-500", "{k}." } },
                        None => rsx! {},
                    }
                    span { class: "min-w-0 flex-1",
                        if line.segs.is_empty() {
                            br {}
                        }
                        for (i, seg) in line.segs.into_iter().enumerate() {
                            {seg_view(i, seg)}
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
    fn osm_link() {
        assert_eq!(
            osm_url(10.779_783, 106.686_404),
            "https://www.openstreetmap.org/?mlat=10.779783&mlon=106.686404#map=17/10.779783/106.686404"
        );
    }
}
