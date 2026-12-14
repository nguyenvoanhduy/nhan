//! Giao diện Nhắn. Mọi dữ liệu đi qua `Backend` (context `SharedBackend`).
//!
//! - `state`: tín hiệu dùng chung (`Ui`), vòng nghe sự kiện.
//! - `login`: màn chờ + đăng nhập QR.
//! - `nav`: nav rail + menu đăng xuất.
//! - `conv_list`: danh sách hội thoại + tìm kiếm.
//! - `chat`: khung chat (tin nhắn, bong bóng, ô soạn).
//! - `info`: panel thông tin hội thoại.
//! - `forward`: hộp thoại chuyển tiếp tin.
//! - `lightbox`: trình xem ảnh toàn cửa sổ.

mod avatar;
mod chat;
mod conv_list;
pub mod format;
mod forward;
mod info;
mod lightbox;
mod login;
mod nav;
mod state;

use dioxus::prelude::*;
use shared::event::ConnectionState;

pub use self::login::{LoginScreen, Splash};
pub use self::state::{Phase, Ui, run_event_loop};

use self::avatar::Logo;
use self::chat::ChatView;
use self::conv_list::ConversationList;
use self::forward::ForwardDialog;
use self::info::InfoPanel;
use self::lightbox::Lightbox;
use self::nav::NavRail;
use self::state::{Convs, use_backend, use_ui};
use crate::icons::{I, Icon};

/// Bố cục chính sau khi đăng nhập: nav rail → danh sách → khung chat → panel thông tin.
#[component]
pub fn MainLayout() -> Element {
    let ui = use_ui();
    let backend = use_backend();
    let convs = use_memo(move || {
        (ui.conv_rev)();
        backend.conversations().unwrap_or_default()
    });
    use_context_provider(|| Convs(convs));
    let open = (ui.open)();
    let show_info = (ui.show_info)();

    rsx! {
        div { class: "flex h-screen w-screen overflow-hidden bg-white text-gray-900",
            NavRail {}
            div { class: "flex min-w-0 flex-1 flex-col",
                ConnectionBanner {}
                div { class: "relative flex min-h-0 flex-1",
                    ConversationList {}
                    match open {
                        Some(t) => rsx! {
                            ChatView { key: "{t.id}", id: t.id.clone(), kind: t.kind }
                            if show_info {
                                InfoPanel { key: "{t.id}", id: t.id.clone(), kind: t.kind }
                            }
                        },
                        None => rsx! { Welcome {} },
                    }
                }
            }
        }
        if let Some(m) = (ui.forward)() {
            ForwardDialog { key: "{m.id}", msg: m }
        }
        Lightbox {}
    }
}

#[component]
fn Welcome() -> Element {
    rsx! {
        main { class: "flex min-w-0 flex-1 flex-col items-center justify-center gap-3 bg-chat-bg px-8 text-center",
            Logo { size: 88 }
            div { class: "mt-2 text-[22px] font-semibold text-gray-800", "Chào mừng đến với Nhắn" }
            div { class: "max-w-md text-[15px] leading-relaxed text-gray-500",
                "Chọn một hội thoại ở bên trái để bắt đầu nhắn tin. Tin nhắn mới sẽ tự hiện ra ngay khi đến."
            }
            div { class: "mt-4 flex items-center gap-2 rounded-full bg-white/70 px-4 py-2 text-[13px] text-gray-500",
                Icon { name: I::Shield, size: 16, class: "text-primary" }
                "Dữ liệu tin nhắn chỉ được lưu trên máy tính này"
            }
        }
    }
}

/// Thanh báo trạng thái kết nối realtime (ẩn khi trực tuyến). Khi không tự nối lại nữa
/// (bị đá / mất kết nối hẳn) có nút "Kết nối lại".
#[component]
fn ConnectionBanner() -> Element {
    let ui = use_ui();
    let backend = use_backend();
    let state = (ui.connection)();
    let can_retry = matches!(
        state,
        ConnectionState::Kicked | ConnectionState::Offline { retry_in: None }
    );
    let (class, icon, text) = match state {
        ConnectionState::Online => return rsx! {},
        ConnectionState::Connecting => (
            "bg-[#e8f3ff] text-primary",
            I::Spinner,
            "Đang kết nối…".to_string(),
        ),
        ConnectionState::Offline { retry_in: Some(d) } => (
            "bg-amber-50 text-amber-800",
            I::WifiOff,
            format!(
                "Mất kết nối. Đang thử kết nối lại sau {} giây…",
                d.as_secs().max(1)
            ),
        ),
        ConnectionState::Offline { retry_in: None } => (
            "bg-red-50 text-red-700",
            I::WifiOff,
            "Mất kết nối tới máy chủ. Kiểm tra mạng rồi thử kết nối lại.".to_string(),
        ),
        ConnectionState::Kicked => (
            "bg-red-50 text-red-700",
            I::Alert,
            "Zalo Web đang mở ở nơi khác — Nhắn đã ngắt kết nối để tránh xung đột.".to_string(),
        ),
    };
    rsx! {
        div { class: "flex h-9 shrink-0 items-center justify-center gap-2 border-b border-line text-[13px] font-medium {class}",
            Icon { name: icon, size: 16 }
            "{text}"
            if can_retry {
                button {
                    class: "ml-2 flex items-center gap-1 rounded-md border border-current/30 bg-white px-2.5 py-0.5 text-[12.5px] font-semibold hover:bg-white/70",
                    onclick: move |_| {
                        if let Err(e) = backend.reconnect() {
                            ui.toast(format!("Không kết nối lại được: {e}"));
                        }
                    },
                    Icon { name: I::Refresh, size: 14 }
                    "Kết nối lại"
                }
            }
        }
    }
}

/// Thông báo ngắn ở cuối màn hình (lỗi gửi tin, v.v.).
#[component]
pub fn Toast() -> Element {
    let ui = use_ui();
    let Some(t) = (ui.toast)() else {
        return rsx! {};
    };
    let (icon, color) = if t.error {
        (I::Alert, "text-red-300")
    } else {
        (I::Check, "text-green-300")
    };
    rsx! {
        div { class: "pointer-events-none fixed inset-x-0 bottom-8 z-[60] flex justify-center",
            div { class: "flex items-center gap-2 rounded-lg bg-gray-900/90 px-4 py-2.5 text-sm text-white shadow-lg",
                Icon { name: icon, size: 16, class: color }
                "{t.text}"
            }
        }
    }
}
