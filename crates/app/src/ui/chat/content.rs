//! Hiển thị nội dung tin theo loại: chữ (có @nhắc tên), ảnh (bấm → trình xem ảnh), file (bấm → mở /
//! tải, nút "Lưu về máy"), sticker, link, video (mở ngoài), thoại, GIF, bình chọn, danh thiếp, vị trí,
//! nhắc hẹn; lớp phủ "đang gửi" / "lỗi" cho media. Ảnh nhận được hiển thị qua cache
//! (`Backend::media_src`), vẽ lại khi có `AppEvent::MediaCached`.

use dioxus::prelude::*;
use shared::Timestamp;
use shared::model::{Content, Mention, Message, SendStatus, ThreadKind};

use super::ThreadMsgs;
use super::attach::ext_color;
use crate::icons::{I, Icon};
use crate::ui::avatar::Avatar;
use crate::ui::format::{domain, duration, file_ext, file_size, when_label};
use crate::ui::lightbox::Gallery;
use crate::ui::media::{media_src, save_to_disk};
use crate::ui::poll::PollCard;
use crate::ui::state::{use_backend, use_ui};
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
            RichText { text, mentions: msg.mentions.clone() }
        },
        Content::Image {
            url,
            thumb_url,
            width,
            height,
            caption,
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
                    div { class: "mt-1.5 whitespace-pre-wrap break-words text-[15px] leading-snug", style: "max-width:{w}px", "{c}" }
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
        } => rsx! {
            ExtLink { href: url, class: "relative block h-[169px] w-[300px] overflow-hidden rounded-lg bg-gray-800", title: "Mở video".to_string(),
                if let Some(t) = thumb_url {
                    img { class: "h-full w-full object-cover opacity-90", src: "{media_src(&backend, &t)}", alt: "Video" }
                }
                span { class: "absolute inset-0 flex items-center justify-center",
                    span { class: "flex h-12 w-12 items-center justify-center rounded-full bg-black/50 pl-1 text-white ring-2 ring-white/70 transition hover:scale-110",
                        Icon { name: I::Play, size: 22 }
                    }
                }
                if let Some(d) = duration_ms {
                    span { class: "absolute bottom-1.5 left-1.5 flex items-center gap-1 rounded-full bg-black/55 px-1.5 text-[11px] leading-[18px] text-white",
                        Icon { name: I::Video, size: 12 }
                        "{duration(d)}"
                    }
                }
                SendOverlay { status }
                {time_pill}
            }
            if let Some(c) = caption.filter(|c| !c.trim().is_empty()) {
                div { class: "mt-1.5 max-w-[300px] whitespace-pre-wrap break-words text-[15px] leading-snug", "{c}" }
            }
        },
        Content::Voice { url, duration_ms } => {
            let d = duration_ms.map(duration).unwrap_or_else(|| "--:--".into());
            // Sóng âm trang trí (cố định theo độ dài).
            let bars: Vec<u32> = (0..28u32).map(|i| 4 + (i * 7 + i * i) % 15).collect();
            rsx! {
                ExtLink { href: url, class: "flex w-[240px] items-center gap-2.5 py-0.5", title: "Nghe tin nhắn thoại".to_string(),
                    span { class: "flex h-9 w-9 shrink-0 items-center justify-center rounded-full bg-primary pl-0.5 text-white",
                        Icon { name: I::Play, size: 16 }
                    }
                    span { class: "flex h-6 flex-1 items-center gap-[2px]",
                        for (i, h) in bars.into_iter().enumerate() {
                            span { key: "{i}", class: "w-[3px] rounded-full bg-primary/50", style: "height:{h}px" }
                        }
                    }
                    span { class: "shrink-0 text-[12px] tabular-nums text-gray-600", "{d}" }
                }
            }
        }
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

/// Đoạn chữ, tô màu phần @nhắc tên (vị trí theo UTF-16 như Zalo).
#[component]
fn RichText(text: String, mentions: Vec<Mention>) -> Element {
    let parts = split_mentions(&text, &mentions);
    rsx! {
        div { class: "whitespace-pre-wrap break-words text-[15px] leading-snug text-gray-900",
            for (i, (part, is_mention)) in parts.into_iter().enumerate() {
                if is_mention {
                    span { key: "{i}", class: "font-medium text-primary", "{part}" }
                } else {
                    span { key: "{i}", "{part}" }
                }
            }
        }
    }
}

/// Tách chữ thành các đoạn (chữ, có-phải-mention). Bỏ qua mention sai vị trí.
pub fn split_mentions(text: &str, mentions: &[Mention]) -> Vec<(String, bool)> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut ms: Vec<&Mention> = mentions.iter().collect();
    ms.sort_by_key(|m| m.pos);
    let mut out = Vec::new();
    let mut at = 0usize;
    for m in ms {
        let (start, end) = (m.pos as usize, (m.pos + m.len) as usize);
        if start < at || end > units.len() || start >= end {
            continue;
        }
        if start > at {
            out.push((String::from_utf16_lossy(&units[at..start]), false));
        }
        out.push((String::from_utf16_lossy(&units[start..end]), true));
        at = end;
    }
    if at < units.len() {
        out.push((String::from_utf16_lossy(&units[at..]), false));
    }
    out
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

    #[test]
    fn mentions_split_by_utf16() {
        let m = Mention {
            user_id: "1".into(),
            pos: 0,
            len: 10,
        };
        let parts = split_mentions("@Hoàng Nam xem nhé", &[m]);
        assert_eq!(parts[0], ("@Hoàng Nam".to_string(), true));
        assert_eq!(parts[1], (" xem nhé".to_string(), false));
    }
}
