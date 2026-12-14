//! Trang Cài đặt (bánh răng ở nav rail): giao diện sáng/tối, thông báo, phím gửi tin, dữ liệu trên
//! máy, tài khoản, giới thiệu. Mọi thay đổi lưu ngay qua `Backend::save_settings`.

use dioxus::prelude::*;
use shared::model::{Settings, Theme};

use super::avatar::{Avatar, Logo};
use super::chat::ExtLink;
use super::format::file_size;
use super::nav::LogoutDialog;
use super::people::{BTN_DANGER, BTN_SECONDARY};
use super::state::{use_backend, use_ui};
use crate::icons::{I, Icon};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const NOTICE: &str = include_str!("../../../../NOTICE");
const ZCA_JS: &str = "https://github.com/RFS-ADRENO/zca-js";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Section {
    Theme,
    Notify,
    Compose,
    Data,
    Account,
    About,
}

const SECTIONS: [(Section, &str, I); 6] = [
    (Section::Theme, "Giao diện", I::Sun),
    (Section::Notify, "Thông báo", I::Bell),
    (Section::Compose, "Soạn tin", I::Keyboard),
    (Section::Data, "Dữ liệu", I::HardDrive),
    (Section::Account, "Tài khoản", I::Contacts),
    (Section::About, "Giới thiệu", I::Info),
];

fn anchor(s: Section) -> String {
    format!("settings-{s:?}").to_lowercase()
}

#[component]
pub fn SettingsPage() -> Element {
    let mut active = use_signal(|| Section::Theme);
    let current = active();
    rsx! {
        aside { class: "flex w-[344px] shrink-0 flex-col border-r border-line bg-surface",
            div { class: "flex h-[68px] shrink-0 items-center border-b border-line px-4 text-[17px] font-semibold text-gray-900",
                "Cài đặt"
            }
            nav { class: "flex flex-col py-2",
                for (s, label, icon) in SECTIONS {
                    button {
                        key: "{label}",
                        class: "flex h-11 items-center gap-3 px-4 text-left text-[15px]",
                        class: if current == s { "bg-primary-soft font-semibold text-primary" } else { "text-gray-800 hover:bg-gray-100" },
                        onclick: move |_| {
                            active.set(s);
                            let _ = document::eval(&format!(
                                "document.getElementById('{}')?.scrollIntoView({{behavior: 'smooth', block: 'start'}});",
                                anchor(s)
                            ));
                        },
                        Icon { name: icon, size: 19 }
                        "{label}"
                    }
                }
            }
        }
        main { class: "scroll-thin min-w-0 flex-1 overflow-y-auto bg-chat-bg",
            div { class: "mx-auto flex max-w-[680px] flex-col gap-4 px-6 py-6",
                ThemeSection {}
                NotifySection {}
                ComposeSection {}
                DataSection {}
                AccountSection {}
                AboutSection {}
                div { class: "h-[30vh]" }
            }
        }
    }
}

/// Khung một mục cài đặt.
#[component]
fn Card(section: Section, title: String, icon: I, children: Element) -> Element {
    rsx! {
        section {
            id: anchor(section),
            class: "scroll-mt-6 rounded-xl bg-surface shadow-[0_1px_2px_rgba(0,0,0,0.06)]",
            div { class: "flex items-center gap-2.5 border-b border-line px-5 py-3.5",
                Icon { name: icon, size: 18, class: "text-primary" }
                span { class: "text-[15px] font-semibold text-gray-900", "{title}" }
            }
            div { class: "px-5 py-2", {children} }
        }
    }
}

/// Một thay đổi cài đặt.
type Change = Box<dyn FnOnce(&mut Settings)>;

/// Lưu một thay đổi cài đặt.
fn use_update() -> impl FnMut(Change) + Clone {
    let backend = use_backend();
    let ui = use_ui();
    move |f: Change| {
        let mut next = ui.settings.peek().clone();
        f(&mut next);
        ui.save_settings(&backend, next);
    }
}

#[component]
fn ThemeSection() -> Element {
    let ui = use_ui();
    let theme = (ui.settings)().theme;
    let update = use_update();
    let options = [
        (Theme::System, "Theo hệ thống", I::Monitor),
        (Theme::Light, "Sáng", I::Sun),
        (Theme::Dark, "Tối", I::Moon),
    ];
    rsx! {
        Card { section: Section::Theme, title: "Giao diện", icon: I::Sun,
            div { class: "py-2 text-[13px] text-gray-500", "Chọn màu nền cho Nhắn. “Theo hệ thống” tự đổi theo chế độ sáng/tối của máy." }
            div { class: "grid grid-cols-3 gap-3 pt-1 pb-3",
                for (t, label, icon) in options {
                    {
                        let mut update = update.clone();
                        let on = theme == t;
                        rsx! {
                            button {
                                key: "{label}",
                                class: "flex flex-col items-stretch gap-2 rounded-lg border-2 p-2 text-left transition",
                                class: if on { "border-primary" } else { "border-line hover:border-gray-300" },
                                role: "radio",
                                aria_checked: on,
                                onclick: move |_| update(Box::new(move |s: &mut Settings| s.theme = t)),
                                ThemePreview { theme: t }
                                span { class: "flex items-center gap-1.5 px-1 text-[13.5px] font-medium",
                                    class: if on { "text-primary" } else { "text-gray-800" },
                                    Icon { name: icon, size: 15 }
                                    "{label}"
                                    if on {
                                        span { class: "flex-1" }
                                        Icon { name: I::Check, size: 15, stroke: 2.5 }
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

/// Hình thu nhỏ của bố cục ở chế độ sáng / tối (hệ thống: nửa sáng nửa tối).
#[component]
fn ThemePreview(theme: Theme) -> Element {
    let pane = |dark: bool| {
        let (bg, list, chat, bubble, mine) = if dark {
            ("#1d2025", "#2a2e35", "#131518", "#2a2e35", "#18375f")
        } else {
            ("#ffffff", "#eef0f1", "#eef0f1", "#ffffff", "#cfe0ff")
        };
        rsx! {
            div { class: "flex h-full flex-1", style: "background:{bg}",
                div { class: "w-2.5", style: "background:#0068ff" }
                div { class: "flex w-6 flex-col gap-1 p-1",
                    div { class: "h-1.5 rounded-sm", style: "background:{list}" }
                    div { class: "h-1.5 rounded-sm", style: "background:{list}" }
                    div { class: "h-1.5 rounded-sm", style: "background:{list}" }
                }
                div { class: "flex flex-1 flex-col justify-end gap-1 p-1.5", style: "background:{chat}",
                    div { class: "h-2 w-8 rounded-sm", style: "background:{bubble}" }
                    div { class: "h-2 w-6 self-end rounded-sm", style: "background:{mine}" }
                }
            }
        }
    };
    rsx! {
        div { class: "flex h-16 overflow-hidden rounded-md ring-1 ring-black/10",
            match theme {
                Theme::Light => pane(false),
                Theme::Dark => pane(true),
                Theme::System => rsx! {
                    {pane(false)}
                    {pane(true)}
                },
            }
        }
    }
}

/// Một dòng bật/tắt.
#[component]
pub(super) fn ToggleRow(
    title: String,
    desc: String,
    on: bool,
    #[props(default = false)] disabled: bool,
    onchange: EventHandler<bool>,
) -> Element {
    let track = if on {
        "bg-primary"
    } else {
        "bg-gray-300 dark:bg-gray-200"
    };
    let knob = if on {
        "translate-x-5"
    } else {
        "translate-x-0.5"
    };
    rsx! {
        div {
            class: "flex items-center gap-4 border-b border-line py-3 last:border-b-0",
            class: if disabled { "opacity-50" },
            div { class: "min-w-0 flex-1",
                div { class: "text-[14px] text-gray-900", "{title}" }
                div { class: "mt-0.5 text-[12.5px] leading-snug text-gray-500", "{desc}" }
            }
            button {
                class: "relative h-6 w-11 shrink-0 rounded-full transition {track} disabled:cursor-not-allowed",
                role: "switch",
                aria_checked: on,
                aria_label: "{title}",
                disabled,
                onclick: move |_| onchange.call(!on),
                span { class: "absolute top-0.5 left-0 h-5 w-5 rounded-full bg-white shadow transition {knob}" }
            }
        }
    }
}

#[component]
fn NotifySection() -> Element {
    let ui = use_ui();
    let s = (ui.settings)();
    let update = use_update();
    let (mut u1, mut u2, mut u3) = (update.clone(), update.clone(), update);
    let desktop = cfg!(feature = "desktop");
    rsx! {
        Card { section: Section::Notify, title: "Thông báo", icon: I::Bell,
            if !desktop {
                div { class: "mt-2 rounded-md bg-amber-50 px-3 py-2 text-[12.5px] text-amber-800",
                    "Bản web (dữ liệu giả) không hiện thông báo hệ thống — cài đặt vẫn được lưu."
                }
            }
            ToggleRow {
                title: "Thông báo tin nhắn mới",
                desc: "Hiện thông báo của hệ điều hành khi có tin mới mà bạn không đang xem hội thoại đó. Hội thoại đã tắt thông báo sẽ không báo.",
                on: s.notifications,
                onchange: move |v| u1(Box::new(move |s: &mut Settings| s.notifications = v)),
            }
            ToggleRow {
                title: "Hiện nội dung tin nhắn",
                desc: "Tắt để thông báo chỉ ghi “Bạn có tin nhắn mới” — riêng tư hơn khi chia sẻ màn hình hoặc dùng chung máy.",
                on: s.notification_preview,
                disabled: !s.notifications,
                onchange: move |v| u2(Box::new(move |s: &mut Settings| s.notification_preview = v)),
            }
            ToggleRow {
                title: "Âm thanh",
                desc: "Phát âm thanh thông báo mặc định của hệ thống khi có tin mới.",
                on: s.sound,
                disabled: !s.notifications,
                onchange: move |v| u3(Box::new(move |s: &mut Settings| s.sound = v)),
            }
        }
    }
}

#[component]
fn ComposeSection() -> Element {
    let ui = use_ui();
    let enter = (ui.settings)().enter_to_send;
    let update = use_update();
    let options = [
        (
            true,
            "Enter",
            "Nhấn Enter để gửi",
            "Shift+Enter để xuống dòng",
        ),
        (
            false,
            "Ctrl+Enter",
            "Nhấn Ctrl+Enter để gửi",
            "Enter để xuống dòng — hợp khi hay soạn tin dài",
        ),
    ];
    rsx! {
        Card { section: Section::Compose, title: "Soạn tin", icon: I::Keyboard,
            div { class: "flex flex-col gap-2 py-3",
                for (value, key, title, desc) in options {
                    {
                        let mut update = update.clone();
                        let on = enter == value;
                        rsx! {
                            label {
                                key: "{key}",
                                class: "flex cursor-pointer items-center gap-3 rounded-lg border px-3 py-2.5",
                                class: if on { "border-primary bg-primary-soft/60" } else { "border-line hover:bg-gray-50" },
                                input {
                                    r#type: "radio",
                                    name: "send-key",
                                    class: "h-4 w-4 accent-primary",
                                    checked: on,
                                    onchange: move |_| update(Box::new(move |s: &mut Settings| s.enter_to_send = value)),
                                }
                                div { class: "min-w-0 flex-1",
                                    div { class: "text-[14px] text-gray-900", "{title}" }
                                    div { class: "text-[12.5px] text-gray-500", "{desc}" }
                                }
                                kbd { class: "rounded border border-line bg-gray-50 px-1.5 py-0.5 font-sans text-[12px] font-semibold text-gray-600 shadow-[0_1px_0_rgba(0,0,0,0.08)]",
                                    "{key}"
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn DataSection() -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut size = use_signal({
        let backend = backend.clone();
        move || backend.cache_size()
    });
    let mut busy = use_signal(|| false);
    let clear = move |_| {
        if *busy.peek() {
            return;
        }
        busy.set(true);
        let backend = backend.clone();
        spawn(async move {
            let res = backend.clear_cache().await;
            busy.set(false);
            size.set(backend.cache_size());
            match res {
                Ok(()) => ui.notice("Đã xoá bộ nhớ đệm"),
                Err(e) => ui.toast(format!("Không xoá được bộ nhớ đệm: {e}")),
            }
        });
    };
    rsx! {
        Card { section: Section::Data, title: "Dữ liệu", icon: I::HardDrive,
            div { class: "flex items-center gap-4 py-3",
                div { class: "min-w-0 flex-1",
                    div { class: "text-[14px] text-gray-900", "Dung lượng trên máy" }
                    div { class: "mt-0.5 text-[12.5px] leading-snug text-gray-500",
                        "Tin nhắn, danh bạ và ảnh/tệp đã tải. Xoá bộ nhớ đệm chỉ xoá ảnh/tệp đã tải — tin nhắn vẫn giữ nguyên, ảnh sẽ tải lại khi cần."
                    }
                }
                div { class: "shrink-0 text-right text-[18px] font-semibold text-gray-900 tabular-nums", "{file_size(size())}" }
            }
            div { class: "flex justify-end pb-3",
                button { class: BTN_SECONDARY, disabled: busy(), onclick: clear,
                    if busy() {
                        Icon { name: I::Spinner, size: 16 }
                    } else {
                        Icon { name: I::Trash, size: 16 }
                    }
                    "Xoá bộ nhớ đệm"
                }
            }
        }
    }
}

#[component]
fn AccountSection() -> Element {
    let backend = use_backend();
    let mut confirm = use_signal(|| false);
    let me = backend.own_id().and_then(|id| backend.user(&id));
    let name = me
        .as_ref()
        .map(|u| u.display_name.clone())
        .unwrap_or_else(|| "Tôi".into());
    let phone = me.as_ref().and_then(|u| u.phone.clone());
    let avatar = me.as_ref().and_then(|u| u.avatar_url.clone());
    rsx! {
        Card { section: Section::Account, title: "Tài khoản", icon: I::Contacts,
            div { class: "flex items-center gap-3 py-3",
                Avatar { name: name.clone(), url: avatar, size: 48 }
                div { class: "min-w-0 flex-1",
                    div { class: "truncate text-[15px] font-semibold text-gray-900", "{name}" }
                    div { class: "text-[12.5px] text-gray-500",
                        if let Some(p) = phone { "{p} · " }
                        "Phiên đăng nhập được mã hoá, khoá lưu trong trình quản lý mật khẩu của hệ điều hành"
                    }
                }
            }
            div { class: "flex justify-end pb-3",
                button { class: BTN_DANGER, onclick: move |_| confirm.set(true),
                    Icon { name: I::LogOut, size: 16 }
                    "Đăng xuất"
                }
            }
        }
        if confirm() {
            LogoutDialog { open: confirm }
        }
    }
}

#[component]
fn AboutSection() -> Element {
    let mut notice = use_signal(|| false);
    rsx! {
        Card { section: Section::About, title: "Giới thiệu", icon: I::Info,
            div { class: "flex items-center gap-4 py-4",
                Logo { size: 56 }
                div { class: "min-w-0 flex-1",
                    div { class: "text-[17px] font-semibold text-gray-900",
                        "Nhắn "
                        span { class: "text-[13px] font-medium text-gray-500", "phiên bản {VERSION}" }
                    }
                    div { class: "mt-0.5 text-[13px] text-gray-600", "Client desktop mã nguồn mở cho tài khoản Zalo cá nhân, viết bằng Rust." }
                }
            }
            div { class: "flex flex-col gap-2 border-t border-line py-3 text-[13px] leading-relaxed text-gray-600",
                div { class: "flex items-start gap-2",
                    Icon { name: I::Shield, size: 15, class: "mt-0.5 text-gray-400" }
                    "Phát hành theo giấy phép MIT. Phần giao thức được port từ zca-js (MIT)."
                }
                div { class: "flex items-start gap-2",
                    Icon { name: I::Alert, size: 15, class: "mt-0.5 text-amber-500" }
                    "Nhắn là dự án cộng đồng, không liên kết, không được bảo trợ hay chứng thực bởi Zalo hoặc VNG. Dùng ứng dụng không chính thức có thể vi phạm điều khoản của Zalo — bạn tự chịu rủi ro."
                }
            }
            div { class: "flex flex-wrap gap-2 pb-3",
                button { class: BTN_SECONDARY, onclick: move |_| notice.toggle(),
                    Icon { name: if notice() { I::ChevronUp } else { I::ChevronDown }, size: 16 }
                    "Ghi công mã nguồn mở (NOTICE)"
                }
                ExtLink { href: ZCA_JS.to_string(), class: BTN_SECONDARY.to_string(),
                    Icon { name: I::ExternalLink, size: 15 }
                    "zca-js"
                }
            }
            if notice() {
                pre { class: "scroll-thin mb-3 max-h-64 overflow-auto rounded-md bg-gray-50 p-3 font-mono text-[11.5px] leading-relaxed whitespace-pre-wrap text-gray-700",
                    "{NOTICE}"
                }
            }
        }
    }
}
