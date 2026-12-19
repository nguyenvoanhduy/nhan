//! Trang Cài đặt (bánh răng ở nav rail): giao diện sáng/tối, thông báo, phím gửi tin, tin nhắn
//! nhanh, trò chuyện ẩn (mã PIN), dữ liệu trên máy, tài khoản, giới thiệu (kèm kiểm tra bản mới).
//! Mọi thay đổi lưu ngay
//! qua `Backend::save_settings`.

use dioxus::prelude::*;
use shared::model::{QuickMessage, Settings, Theme, UpdateInfo};

use super::avatar::{Avatar, Logo};
use super::chat::ExtLink;
use super::format::file_size;
use super::hidden::{PinDialog, PinMode};
use super::nav::LogoutDialog;
use super::people::{BTN_DANGER, BTN_PRIMARY, BTN_SECONDARY, ConfirmDialog};
use super::state::{use_backend, use_convs, use_ui};
use super::update::{DOWNLOAD_URL, VERSION};
use crate::icons::{I, Icon};

const NOTICE: &str = include_str!("../../../../NOTICE");
const ZCA_JS: &str = "https://github.com/RFS-ADRENO/zca-js";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Section {
    Theme,
    Notify,
    Compose,
    Quick,
    Hidden,
    Data,
    Api,
    Account,
    About,
}

const SECTIONS: [(Section, &str, I); 9] = [
    (Section::Theme, "Giao diện", I::Sun),
    (Section::Notify, "Thông báo", I::Bell),
    (Section::Compose, "Soạn tin", I::Keyboard),
    (Section::Quick, "Tin nhắn nhanh", I::Zap),
    (Section::Hidden, "Trò chuyện ẩn", I::EyeOff),
    (Section::Data, "Dữ liệu", I::HardDrive),
    (Section::Api, "API cho bot", I::Code),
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
                QuickSection {}
                HiddenSection {}
                DataSection {}
                ApiSection {}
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

/// Tài liệu API cục bộ (trên GitHub).
const API_DOCS: &str = "https://github.com/nguyenvoanhduy/nhan/blob/main/docs/api.md";

/// API cục bộ cho bot: bật/tắt, cổng, token (ẩn mặc định, chép được, đổi được).
#[component]
fn ApiSection() -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut status = use_signal({
        let backend = backend.clone();
        move || backend.api_status()
    });
    let mut busy = use_signal(|| false);
    let mut show_token = use_signal(|| false);
    let mut token = use_signal(|| None::<String>);
    let saved_port = (ui.settings)().api_port;
    let mut port_text = use_signal(move || saved_port.to_string());
    let on = (ui.settings)().api_enabled;
    if !status().supported {
        return rsx! {};
    }

    let apply = {
        let backend = backend.clone();
        move |enabled: bool, port: u16| {
            if *busy.peek() {
                return;
            }
            busy.set(true);
            let backend = backend.clone();
            spawn(async move {
                let res = backend.configure_api(enabled, port).await;
                busy.set(false);
                let mut settings = ui.settings;
                settings.set(backend.settings());
                match res {
                    Ok(st) => {
                        if st.error.is_none() {
                            ui.notice(if st.address.is_some() {
                                "Đã bật API cục bộ"
                            } else {
                                "Đã tắt API cục bộ"
                            });
                        }
                        status.set(st);
                    }
                    Err(e) => ui.toast(format!("Không đổi được API: {e}")),
                }
            });
        }
    };
    let parsed_port = port_text()
        .trim()
        .parse::<u16>()
        .ok()
        .filter(|p| *p >= 1024);
    let toggle = {
        let mut apply = apply.clone();
        move |v: bool| apply(v, parsed_port.unwrap_or(saved_port))
    };
    let apply_port = {
        let mut apply = apply.clone();
        move |_| {
            if let Some(p) = parsed_port {
                apply(true, p);
            }
        }
    };
    let reveal = {
        let backend = backend.clone();
        move |_| {
            if show_token() {
                show_token.set(false);
                return;
            }
            match backend.api_token() {
                Ok(t) => {
                    token.set(Some(t));
                    show_token.set(true);
                }
                Err(e) => ui.toast(format!("Không đọc được token: {e}")),
            }
        }
    };
    let copy = {
        let backend = backend.clone();
        move |_| match backend.api_token() {
            Ok(t) => {
                crate::util::copy_text(&t);
                ui.notice("Đã chép token");
            }
            Err(e) => ui.toast(format!("Không đọc được token: {e}")),
        }
    };
    let regenerate = {
        let backend = backend.clone();
        move |_| {
            if *busy.peek() {
                return;
            }
            busy.set(true);
            let backend = backend.clone();
            spawn(async move {
                let res = backend.regenerate_api_token().await;
                busy.set(false);
                match res {
                    Ok(st) => {
                        status.set(st);
                        token.set(backend.api_token().ok());
                        ui.notice("Đã tạo token mới — hãy cập nhật cho bot");
                    }
                    Err(e) => ui.toast(format!("Không tạo được token mới: {e}")),
                }
            });
        }
    };
    let st = status();
    let token_shown = if show_token() {
        token().unwrap_or_default()
    } else {
        format!("nhan_{}", "•".repeat(24))
    };
    let field = "h-9 rounded-md border border-line bg-surface px-2.5 text-[14px] text-gray-900 outline-none focus:border-primary";
    let link = "font-semibold text-primary hover:underline";
    rsx! {
        Card { section: Section::Api, title: "API cho bot", icon: I::Code,
            div { "data-testid": "api-settings",
                ToggleRow {
                    title: "Bật API cục bộ",
                    desc: "Cho bot chạy trên máy này dùng chung phiên đăng nhập của Nhắn, thay vì tự đăng nhập — Zalo chỉ cho một kết nối Web nên hai bên sẽ đá nhau. Chỉ nghe ở 127.0.0.1, máy khác không truy cập được.",
                    on,
                    disabled: busy(),
                    onchange: toggle,
                }
                div { class: "flex flex-wrap items-center gap-3 border-b border-line py-3",
                    div { class: "min-w-0 flex-1 text-[13px]", role: "status",
                        if busy() {
                            span { class: "flex items-center gap-1.5 text-gray-500",
                                Icon { name: I::Spinner, size: 14 }
                                "Đang áp dụng…"
                            }
                        } else if let Some(e) = st.error.clone() {
                            span { class: "flex items-center gap-1.5 text-red-600 dark:text-red-400",
                                Icon { name: I::Alert, size: 15 }
                                "{e}"
                            }
                        } else if let Some(addr) = st.address.clone() {
                            span { class: "flex flex-wrap items-center gap-1.5 text-gray-800",
                                span { class: "h-2 w-2 rounded-full bg-green-500" }
                                "Đang chạy ở"
                                code { class: "rounded bg-gray-100 px-1.5 py-0.5 font-mono text-[12.5px]", "{addr}" }
                            }
                        } else {
                            span { class: "text-gray-500", "Đang tắt." }
                        }
                    }
                    label { class: "flex items-center gap-2 text-[13px] text-gray-600",
                        "Cổng"
                        input {
                            class: "{field} w-[92px] font-mono tabular-nums",
                            inputmode: "numeric",
                            maxlength: "5",
                            aria_label: "Cổng của API",
                            value: "{port_text}",
                            oninput: move |e| port_text.set(e.value()),
                        }
                    }
                    if on && parsed_port.is_some_and(|p| p != saved_port) {
                        button { class: BTN_SECONDARY, disabled: busy(), onclick: apply_port, "Áp dụng" }
                    }
                }
                if parsed_port.is_none() {
                    div { class: "pt-2 text-[12.5px] text-red-600 dark:text-red-400", "Cổng phải là số từ 1024 đến 65535." }
                }
                div { class: "flex flex-col gap-2 border-b border-line py-3",
                    div { class: "text-[14px] text-gray-900", "Token" }
                    div { class: "flex flex-wrap items-center gap-2",
                        code {
                            class: "min-w-0 flex-1 truncate rounded-md bg-gray-100 px-2.5 py-2 font-mono text-[12.5px] text-gray-800 select-all",
                            "data-testid": "api-token",
                            "{token_shown}"
                        }
                        button { class: BTN_SECONDARY, onclick: reveal,
                            Icon { name: if show_token() { I::EyeOff } else { I::Eye }, size: 16 }
                            if show_token() { "Ẩn" } else { "Hiện" }
                        }
                        button { class: BTN_SECONDARY, onclick: copy,
                            Icon { name: I::Copy, size: 16 }
                            "Chép"
                        }
                        button { class: BTN_SECONDARY, disabled: busy(), onclick: regenerate,
                            Icon { name: I::Refresh, size: 16 }
                            "Tạo mới"
                        }
                    }
                    div { class: "text-[12.5px] leading-snug text-gray-500",
                        "Bot gửi kèm "
                        code { class: "font-mono", "Authorization: Bearer <token>" }
                        ". Token lưu trong kho khoá của hệ điều hành; đừng đưa cho người khác."
                    }
                }
                div { class: "py-3 text-[12.5px] leading-relaxed text-gray-500",
                    "Bot đọc tin mới qua WebSocket và trả lời qua HTTP. Để chống spam: chỉ gửi vào hội thoại đã có, tối đa 30 tin/phút, trò chuyện ẩn không lộ qua API. "
                    ExtLink { href: API_DOCS.to_string(), class: link.to_string(), "Xem tài liệu API" }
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
            UpdateCheck {}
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

/// Kết quả "Kiểm tra ngay".
#[derive(Clone, PartialEq, Debug)]
enum CheckState {
    Idle,
    Checking,
    Latest,
    Found(UpdateInfo),
    Failed(String),
}

/// Bật/tắt tự kiểm tra bản mới + nút "Kiểm tra ngay" (kết quả hiện ngay bên dưới).
#[component]
fn UpdateCheck() -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let on = (ui.settings)().check_updates;
    let mut update = use_update();
    let mut state = use_signal(|| CheckState::Idle);
    let check_now = {
        let backend = backend.clone();
        move |_| {
            if *state.peek() == CheckState::Checking {
                return;
            }
            state.set(CheckState::Checking);
            let backend = backend.clone();
            spawn(async move {
                state.set(match super::update::check(&backend, ui).await {
                    Ok(Some(info)) => CheckState::Found(info),
                    Ok(None) => CheckState::Latest,
                    Err(e) => CheckState::Failed(e),
                });
            });
        }
    };
    let toggle = move |v: bool| {
        update(Box::new(move |s: &mut Settings| s.check_updates = v));
        if v {
            // Vừa bật → hỏi luôn, không đợi tới lượt kiểm tra hằng ngày.
            let backend = backend.clone();
            ui.spawn_app(async move {
                let _ = super::update::check(&backend, ui).await;
            });
        }
    };
    let link = "font-semibold text-primary hover:underline";
    rsx! {
        div { class: "border-t border-line", "data-testid": "update-settings",
            ToggleRow {
                title: "Tự kiểm tra bản cập nhật",
                desc: "Mỗi ngày hỏi GitHub một lần xem có bản mới không. Chỉ gửi yêu cầu tới api.github.com, không kèm dữ liệu của bạn.",
                on,
                onchange: toggle,
            }
            div { class: "flex min-h-[52px] items-center gap-3 py-3",
                div { class: "min-w-0 flex-1 text-[13px]", role: "status",
                    match state() {
                        CheckState::Idle => rsx! {
                            span { class: "text-gray-500", "Bạn đang dùng phiên bản {VERSION}." }
                        },
                        CheckState::Checking => rsx! {
                            span { class: "flex items-center gap-1.5 text-gray-500",
                                Icon { name: I::Spinner, size: 14 }
                                "Đang kiểm tra…"
                            }
                        },
                        CheckState::Latest => rsx! {
                            span { class: "flex items-center gap-1.5 text-green-700 dark:text-green-400",
                                Icon { name: I::Check, size: 15, stroke: 2.5 }
                                "Bạn đang dùng bản mới nhất"
                            }
                        },
                        CheckState::Found(info) => rsx! {
                            span { class: "flex flex-wrap items-center gap-x-1.5 gap-y-0.5 text-gray-800",
                                Icon { name: I::Download, size: 15, class: "text-primary" }
                                span { class: "font-semibold", "Có bản mới v{info.version}" }
                                "·"
                                ExtLink { href: DOWNLOAD_URL.to_string(), class: link.to_string(), "Tải về" }
                                "·"
                                ExtLink { href: info.url.clone(), class: link.to_string(), "Ghi chú phát hành" }
                            }
                        },
                        CheckState::Failed(e) => rsx! {
                            span { class: "flex items-center gap-1.5 text-red-600 dark:text-red-400",
                                Icon { name: I::Alert, size: 15 }
                                "{e}"
                            }
                        },
                    }
                }
                button {
                    class: BTN_SECONDARY,
                    disabled: state() == CheckState::Checking,
                    onclick: check_now,
                    Icon { name: I::Refresh, size: 16 }
                    "Kiểm tra ngay"
                }
            }
        }
    }
}

/// Từ khoá tin nhắn nhanh tối đa (ký tự).
const KEYWORD_MAX: usize = 20;
/// Nội dung tin nhắn nhanh tối đa (ký tự).
const QUICK_TEXT_MAX: usize = 1000;

/// Chuẩn hoá từ khoá: bỏ "/" đầu, khoảng trắng; chữ thường.
fn clean_keyword(s: &str) -> String {
    s.trim()
        .trim_start_matches('/')
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_lowercase()
}

/// Lỗi của bản nháp tin nhắn nhanh (nếu có).
fn quick_problem(
    all: &[QuickMessage],
    id: Option<i64>,
    keyword: &str,
    text: &str,
) -> Option<&'static str> {
    if keyword.is_empty() {
        Some("Nhập từ khoá")
    } else if keyword.chars().count() > KEYWORD_MAX {
        Some("Từ khoá tối đa 20 ký tự")
    } else if text.trim().is_empty() {
        Some("Nhập nội dung tin nhắn")
    } else if all
        .iter()
        .any(|m| Some(m.id) != id && m.keyword.to_lowercase() == keyword)
    {
        Some("Từ khoá này đã có")
    } else {
        None
    }
}

/// "Tin nhắn nhanh": gõ "/từ khoá" trong ô soạn tin để chèn nội dung đã lưu.
#[component]
fn QuickSection() -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let _ = (ui.quick_rev)();
    let all = backend.quick_messages();
    // `Some(None)` = đang thêm mới; `Some(Some(id))` = đang sửa.
    let mut editing = use_signal(|| None::<Option<i64>>);
    let mut confirm = use_signal(|| None::<QuickMessage>);
    let mut busy = use_signal(|| false);
    let remove = {
        let backend = backend.clone();
        move |m: QuickMessage| {
            busy.set(true);
            let backend = backend.clone();
            spawn(async move {
                let res = backend.remove_quick_message(m.id).await;
                busy.set(false);
                confirm.set(None);
                match res {
                    Ok(()) => {
                        let mut rev = ui.quick_rev;
                        rev += 1;
                        ui.notice("Đã xoá tin nhắn nhanh");
                    }
                    Err(e) => ui.toast(format!("Không xoá được tin nhắn nhanh: {e}")),
                }
            });
        }
    };
    let mut remove = remove;
    let editing_now = editing();
    rsx! {
        Card { section: Section::Quick, title: "Tin nhắn nhanh", icon: I::Zap,
            div { class: "py-3", "data-testid": "quick-settings",
                div { class: "mb-2 text-[12.5px] leading-snug text-gray-500",
                    "Gõ "
                    kbd { class: "rounded border border-line bg-gray-50 px-1 font-sans text-[12px] font-semibold text-gray-600", "/" }
                    " kèm từ khoá ở đầu ô soạn tin để chèn nhanh nội dung đã lưu."
                }
                if all.is_empty() && editing_now.is_none() {
                    div { class: "rounded-lg border border-dashed border-line px-4 py-6 text-center text-[13px] text-gray-500",
                        "Chưa có tin nhắn nhanh nào"
                    }
                }
                div { class: "flex flex-col divide-y divide-line",
                    for m in all.clone() {
                        if editing_now == Some(Some(m.id)) {
                            QuickEditor {
                                key: "{m.id}",
                                all: all.clone(),
                                id: Some(m.id),
                                keyword: m.keyword.clone(),
                                text: m.text.clone(),
                                on_done: move |_| editing.set(None),
                            }
                        } else {
                            {
                                let m2 = m.clone();
                                rsx! {
                                    div { key: "{m.id}", class: "group flex items-start gap-3 py-2.5", "data-quick": "{m.keyword}",
                                        span { class: "mt-0.5 shrink-0 rounded bg-primary-soft px-1.5 py-0.5 font-mono text-[12.5px] font-semibold text-primary", "/{m.keyword}" }
                                        div { class: "min-w-0 flex-1 whitespace-pre-wrap break-words text-[14px] leading-snug text-gray-800 line-clamp-3", "{m.text}" }
                                        button {
                                            class: "rounded-md p-1.5 text-gray-500 hover:bg-gray-100 hover:text-primary",
                                            title: "Sửa",
                                            onclick: move |_| editing.set(Some(Some(m.id))),
                                            Icon { name: I::Pencil, size: 15 }
                                        }
                                        button {
                                            class: "rounded-md p-1.5 text-gray-500 hover:bg-gray-100 hover:text-red-600",
                                            title: "Xoá",
                                            onclick: move |_| confirm.set(Some(m2.clone())),
                                            Icon { name: I::Trash, size: 15 }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                if editing_now == Some(None) {
                    QuickEditor {
                        all: all.clone(),
                        id: None,
                        keyword: String::new(),
                        text: String::new(),
                        on_done: move |_| editing.set(None),
                    }
                } else {
                    div { class: "flex justify-end pt-2",
                        button { class: BTN_SECONDARY, onclick: move |_| editing.set(Some(None)),
                            Icon { name: I::Plus, size: 16 }
                            "Thêm tin nhắn nhanh"
                        }
                    }
                }
            }
        }
        if let Some(m) = confirm() {
            ConfirmDialog {
                title: "Xoá tin nhắn nhanh".to_string(),
                message: format!("Xoá tin nhắn nhanh “/{}”?", m.keyword),
                confirm_label: "Xoá".to_string(),
                danger: true,
                busy: busy(),
                on_confirm: move |_| remove(m.clone()),
                on_cancel: move |_| confirm.set(None),
            }
        }
    }
}

/// Ô sửa / thêm một tin nhắn nhanh.
#[component]
fn QuickEditor(
    all: Vec<QuickMessage>,
    id: Option<i64>,
    keyword: String,
    text: String,
    on_done: EventHandler<()>,
) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut kw = use_signal(|| keyword.clone());
    let mut body = use_signal(|| text.clone());
    let mut busy = use_signal(|| false);
    let cleaned = clean_keyword(&kw());
    let problem = quick_problem(&all, id, &cleaned, &body());
    let save = move |_: MouseEvent| {
        if *busy.peek() {
            return;
        }
        let k = clean_keyword(&kw.peek());
        let t = body.peek().trim().to_string();
        busy.set(true);
        let backend = backend.clone();
        spawn(async move {
            let res = backend.save_quick_message(id, &k, &t).await;
            busy.set(false);
            match res {
                Ok(()) => {
                    let mut rev = ui.quick_rev;
                    rev += 1;
                    ui.notice(if id.is_some() {
                        "Đã lưu tin nhắn nhanh"
                    } else {
                        "Đã thêm tin nhắn nhanh"
                    });
                    on_done.call(());
                }
                Err(e) => ui.toast(format!("Không lưu được tin nhắn nhanh: {e}")),
            }
        });
    };
    let field = "w-full rounded-md border border-line bg-surface px-2.5 text-[14px] text-gray-900 outline-none focus:border-primary";
    rsx! {
        div { class: "my-2 flex flex-col gap-2 rounded-lg border border-primary/40 bg-primary-soft/30 p-3", "data-testid": "quick-editor",
            div { class: "flex items-center gap-2",
                span { class: "font-mono text-[15px] font-semibold text-primary", "/" }
                input {
                    class: "{field} h-9 max-w-[220px] font-mono",
                    placeholder: "tukhoa",
                    aria_label: "Từ khoá",
                    maxlength: "{KEYWORD_MAX + 1}",
                    autofocus: true,
                    value: "{kw}",
                    oninput: move |e| kw.set(e.value()),
                }
            }
            textarea {
                class: "{field} scroll-thin h-20 resize-none py-2 leading-5",
                placeholder: "Nội dung sẽ chèn vào ô soạn tin",
                aria_label: "Nội dung",
                maxlength: "{QUICK_TEXT_MAX}",
                value: "{body}",
                oninput: move |e| body.set(e.value()),
            }
            div { class: "flex items-center justify-between gap-2",
                span { class: "text-[12.5px] text-gray-500", {problem.unwrap_or_default()} }
                div { class: "flex gap-2",
                    button { class: BTN_SECONDARY, onclick: move |_| on_done.call(()), "Huỷ" }
                    button { class: BTN_PRIMARY, disabled: problem.is_some() || busy(), onclick: save,
                        if busy() {
                            Icon { name: I::Spinner, size: 16 }
                        }
                        "Lưu"
                    }
                }
            }
        }
    }
}

/// "Trò chuyện ẩn": đặt / đổi / xoá mã PIN, xem hoặc khoá lại các trò chuyện ẩn.
#[component]
fn HiddenSection() -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let convs = use_convs();
    let mut rev = use_signal(|| 0u32);
    let _ = rev();
    let mut pin = use_signal(|| None::<PinMode>);
    let mut confirm = use_signal(|| false);
    let mut busy = use_signal(|| false);
    let mut unlocked = ui.hidden_unlocked;
    let has_pin = backend.hidden_pin_set();
    let hidden: Vec<_> = convs
        .read()
        .iter()
        .filter(|c| c.flags.hidden)
        .cloned()
        .collect();
    let n = hidden.len();
    let reset = {
        let backend = backend.clone();
        move |_| {
            busy.set(true);
            let backend = backend.clone();
            spawn(async move {
                let res = backend.reset_hidden_pin().await;
                busy.set(false);
                confirm.set(false);
                match res {
                    Ok(()) => {
                        unlocked.set(false);
                        ui.refresh_conversations();
                        rev += 1;
                        ui.notice("Đã xoá mã PIN — các trò chuyện ẩn đã hiện lại");
                    }
                    Err(e) => ui.toast(format!("Không xoá được mã PIN: {e}")),
                }
            });
        }
    };
    let unhide = {
        let backend = backend.clone();
        move |(id, kind): (String, shared::model::ThreadKind)| {
            let backend = backend.clone();
            spawn(async move {
                match backend.set_hidden(&id, kind, false).await {
                    Ok(()) => {
                        ui.refresh_conversations();
                        ui.notice("Đã bỏ ẩn trò chuyện");
                    }
                    Err(e) => ui.toast(format!("Không bỏ ẩn được: {e}")),
                }
            });
        }
    };
    rsx! {
        Card { section: Section::Hidden, title: "Trò chuyện ẩn", icon: I::EyeOff,
            div { class: "py-3", "data-testid": "hidden-settings",
                div { class: "flex items-center gap-4",
                    div { class: "min-w-0 flex-1",
                        div { class: "text-[14px] text-gray-900",
                            if has_pin { "Đã đặt mã PIN · {n} trò chuyện ẩn" } else { "Chưa đặt mã PIN" }
                        }
                        div { class: "mt-0.5 text-[12.5px] leading-snug text-gray-500",
                            "Trò chuyện ẩn không hiện trong danh sách. Gõ đúng mã PIN vào ô tìm kiếm (hoặc bấm “Xem trò chuyện ẩn”) để mở lại trong phiên này."
                        }
                    }
                    if has_pin {
                        if unlocked() {
                            button { class: BTN_SECONDARY, onclick: move |_| unlocked.set(false),
                                Icon { name: I::Lock, size: 16 }
                                "Khoá lại"
                            }
                        } else {
                            button { class: BTN_PRIMARY, onclick: move |_| pin.set(Some(PinMode::Unlock)),
                                Icon { name: I::Eye, size: 16 }
                                "Xem trò chuyện ẩn"
                            }
                        }
                    }
                }
                if has_pin && unlocked() && !hidden.is_empty() {
                    div { class: "mt-3 flex flex-col divide-y divide-line rounded-lg border border-line",
                        for c in hidden {
                            {
                                let unhide = unhide.clone();
                                let key = (c.id.clone(), c.kind);
                                rsx! {
                                    div { key: "{c.id}", class: "flex items-center gap-3 px-3 py-2",
                                        Avatar { name: c.title.clone(), url: c.avatar_url.clone(), size: 32, group: c.kind == shared::model::ThreadKind::Group }
                                        span { class: "min-w-0 flex-1 truncate text-[14px] text-gray-900", "{c.title}" }
                                        button {
                                            class: "flex items-center gap-1 rounded-md px-2 py-1 text-[13px] font-medium text-primary hover:bg-primary-soft",
                                            onclick: move |_| unhide(key.clone()),
                                            Icon { name: I::Eye, size: 15 }
                                            "Bỏ ẩn"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                div { class: "flex justify-end gap-2 pt-3",
                    if has_pin {
                        button { class: BTN_SECONDARY, onclick: move |_| confirm.set(true),
                            Icon { name: I::Trash, size: 16 }
                            "Xoá mã PIN"
                        }
                        button { class: BTN_SECONDARY, onclick: move |_| pin.set(Some(PinMode::Change)),
                            Icon { name: I::Pencil, size: 16 }
                            "Đổi mã PIN"
                        }
                    } else {
                        button { class: BTN_PRIMARY, onclick: move |_| pin.set(Some(PinMode::Set { hide: None })),
                            Icon { name: I::Lock, size: 16 }
                            "Đặt mã PIN"
                        }
                    }
                }
            }
        }
        if let Some(mode) = pin() {
            PinDialog {
                mode,
                on_close: move |_| {
                    pin.set(None);
                    rev += 1;
                },
            }
        }
        if confirm() {
            ConfirmDialog {
                title: "Xoá mã PIN".to_string(),
                message: "Xoá mã PIN trò chuyện ẩn? Mọi trò chuyện đang ẩn sẽ hiện lại trong danh sách.".to_string(),
                confirm_label: "Xoá mã PIN".to_string(),
                danger: true,
                busy: busy(),
                on_confirm: reset,
                on_cancel: move |_| confirm.set(false),
            }
        }
    }
}

#[cfg(test)]
mod quick_tests {
    use super::*;

    #[test]
    fn keyword_rules() {
        assert_eq!(clean_keyword(" /Chao Ban "), "chaoban");
        let all = vec![QuickMessage {
            id: 1,
            keyword: "chao".into(),
            text: "Xin chào".into(),
        }];
        assert_eq!(
            quick_problem(&all, None, "chao", "x"),
            Some("Từ khoá này đã có")
        );
        assert_eq!(quick_problem(&all, Some(1), "chao", "x"), None);
        assert_eq!(quick_problem(&all, None, "", "x"), Some("Nhập từ khoá"));
        assert_eq!(
            quick_problem(&all, None, "moi", "  "),
            Some("Nhập nội dung tin nhắn")
        );
    }
}
