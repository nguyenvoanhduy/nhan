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
//! - `contacts`: trang Danh bạ (bạn bè A–Z, nhóm, lời mời kết bạn).
//! - `people`: hộp thoại "Thêm bạn", "Tạo nhóm", chọn bạn bè, xác nhận.
//! - `settings`: trang Cài đặt (giao diện, thông báo, soạn tin, dữ liệu, tài khoản, giới thiệu).
//! - `profile`: trang cá nhân (người khác / của mình).
//! - `group`: quản trị nhóm (vai trò, cài đặt, duyệt thành viên, link mời) và bảng tin nhóm.
//! - `poll`: thẻ bình chọn, chi tiết, tạo bình chọn.
//! - `media`: ảnh qua cache, "Lưu về máy".
//! - `hidden`: mã PIN cho trò chuyện ẩn (đặt / đổi / mở khoá).
//! - `invites`: lời mời vào nhóm, "Vào nhóm bằng link".
//! - `reminders`: mục "Nhắc hẹn" trong panel thông tin.
//! - `update`: kiểm tra bản Nhắn mới (tự động mỗi ngày + thông báo ở cột danh sách hội thoại).

mod avatar;
mod chat;
mod contacts;
mod conv_list;
pub mod format;
mod forward;
mod group;
mod hidden;
mod info;
mod invites;
mod lightbox;
mod login;
mod media;
mod nav;
mod people;
mod poll;
mod profile;
mod reminders;
mod settings;
mod state;
mod update;

use dioxus::prelude::*;
use shared::event::ConnectionState;
use shared::model::Theme;

pub use self::login::{LoginScreen, Splash};
pub use self::state::{Phase, Ui, run_event_loop};
pub use self::update::run_update_loop;

use self::avatar::Logo;
use self::chat::ChatView;
use self::contacts::ContactsPage;
use self::conv_list::ConversationList;
use self::forward::ForwardDialog;
use self::info::InfoPanel;
use self::invites::JoinGroupDialog;
use self::lightbox::Lightbox;
use self::nav::NavRail;
use self::people::{AddFriendDialog, CreateGroupDialog};
use self::poll::CreatePollDialog;
use self::profile::ProfileHost;
use self::settings::SettingsPage;
use self::state::{Convs, Dialog, ToastAction, View, use_backend, use_ui};

/// Áp giao diện sáng / tối: lớp `.dark` trên `<html>`. "Theo hệ thống" theo
/// `prefers-color-scheme` và tự đổi khi hệ điều hành đổi.
pub fn apply_theme(theme: Theme) {
    let mode = match theme {
        Theme::System => "system",
        Theme::Light => "light",
        Theme::Dark => "dark",
    };
    let _ = document::eval(&format!(
        "const mq = window.matchMedia('(prefers-color-scheme: dark)'); \
         window.__nhanTheme = '{mode}'; \
         const apply = () => {{ const m = window.__nhanTheme; \
           document.documentElement.classList.toggle('dark', m === 'dark' || (m === 'system' && mq.matches)); }}; \
         if (!window.__nhanThemeHooked) {{ window.__nhanThemeHooked = true; mq.addEventListener('change', apply); }} \
         apply();"
    ));
}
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
    let view = (ui.view)();

    rsx! {
        div { class: "flex h-screen w-screen overflow-hidden bg-surface text-gray-900",
            NavRail {}
            div { class: "flex min-w-0 flex-1 flex-col",
                ConnectionBanner {}
                div { class: "relative flex min-h-0 flex-1",
                    match view {
                        View::Chat => rsx! {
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
                        },
                        View::Contacts => rsx! { ContactsPage {} },
                        View::Settings => rsx! { SettingsPage {} },
                    }
                }
            }
        }
        if let Some(m) = (ui.forward)() {
            ForwardDialog { key: "{m.id}", msg: m }
        }
        match (ui.dialog)() {
            Some(Dialog::AddFriend) => rsx! { AddFriendDialog {} },
            Some(Dialog::CreateGroup) => rsx! { CreateGroupDialog {} },
            Some(Dialog::Profile(id)) => rsx! { ProfileHost { key: "{id}", user_id: id.clone() } },
            Some(Dialog::CreatePoll(gid)) => rsx! { CreatePollDialog { key: "{gid}", group_id: gid.clone() } },
            Some(Dialog::JoinGroup(link)) => rsx! { JoinGroupDialog { key: "{link}", link: link.clone() } },
            None => rsx! {},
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
            div { class: "mt-4 flex items-center gap-2 rounded-full bg-white/70 px-4 py-2 text-[13px] text-gray-500 dark:bg-white/5",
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
            "bg-[#e8f3ff] text-primary dark:bg-primary-soft dark:text-[#7fb0ff]",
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
            "bg-red-50 text-red-700 dark:text-red-300",
            I::WifiOff,
            "Mất kết nối tới máy chủ. Kiểm tra mạng rồi thử kết nối lại.".to_string(),
        ),
        ConnectionState::Kicked => (
            "bg-red-50 text-red-700 dark:text-red-300",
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
                    class: "ml-2 flex items-center gap-1 rounded-md border border-current/30 bg-surface px-2.5 py-0.5 text-[12.5px] font-semibold hover:bg-white/70",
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
    let backend = try_use_context::<crate::backend::SharedBackend>();
    let Some(t) = (ui.toast)() else {
        return rsx! {};
    };
    let (icon, color) = if t.error {
        (I::Alert, "text-red-300")
    } else {
        (I::Check, "text-green-300")
    };
    rsx! {
        div { class: "pointer-events-none fixed inset-x-0 bottom-8 z-[80] flex justify-center",
            div {
                class: "flex items-center gap-2 rounded-lg bg-gray-900/90 px-4 py-2.5 text-sm text-white shadow-lg dark:bg-[#3a3f47]/95 dark:ring-1 dark:ring-white/10",
                class: if t.action.is_some() { "pointer-events-auto" },
                role: "status",
                Icon { name: icon, size: 16, class: color }
                "{t.text}"
                if let (Some(ToastAction::Reveal(path)), Some(backend)) = (t.action.clone(), backend) {
                    button {
                        class: "ml-2 flex items-center gap-1 rounded-md bg-white/15 px-2 py-0.5 text-[12.5px] font-semibold hover:bg-white/25",
                        onclick: move |_| {
                            let mut toast = ui.toast;
                            toast.set(None);
                            if let Err(e) = backend.reveal_path(&path) {
                                ui.toast(format!("Không mở được thư mục: {e}"));
                            }
                        },
                        Icon { name: I::FolderOpen, size: 14 }
                        "Mở thư mục"
                    }
                }
            }
        }
    }
}
