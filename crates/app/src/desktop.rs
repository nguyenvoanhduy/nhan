//! Tích hợp hệ điều hành cho bản desktop (feature `desktop`): thông báo tin mới, biểu tượng khay
//! hệ thống (tray), số tin chưa đọc trên tiêu đề cửa sổ / tooltip khay.
//!
//! - Thông báo: crate `notify-rust` (Windows: toast WinRT; Linux: D-Bus; macOS: NSUserNotification).
//! - Khay: `dioxus::desktop::trayicon` (crate `tray-icon` mà Dioxus đã kèm) — menu "Mở Nhắn" /
//!   "Thoát". Khi tạo được khay, bấm nút đóng cửa sổ chỉ ẩn xuống khay (Nhắn vẫn nhận tin);
//!   bấm trái vào biểu tượng khay để mở lại (Dioxus tự xử lý).

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};

use dioxus::desktop::tao::event::{Event, WindowEvent};
use dioxus::desktop::trayicon::menu::{Menu, MenuItem, PredefinedMenuItem};
use dioxus::desktop::trayicon::{Icon as TrayImage, TrayIcon, TrayIconBuilder};
use dioxus::desktop::{
    WindowCloseBehaviour, icon_from_memory, use_tray_menu_event_handler, use_wry_event_handler,
    window,
};
use dioxus::prelude::*;
use shared::model::{Message, SendStatus, ThreadKind};

use crate::backend::SharedBackend;
use crate::ui::format::{badge_title, preview_text};
use crate::ui::{Phase, Ui};
use crate::util::now_ms;

/// Âm thanh thông báo mặc định của hệ thống (Cài đặt › Thông báo › Âm thanh).
#[cfg(target_os = "windows")]
const SOUND: &str = "Default"; // không đặt → toast Windows im lặng
#[cfg(target_os = "macos")]
const SOUND: &str = "NSUserNotificationDefaultSoundName";
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
const SOUND: &str = "message-new-instant";

/// Thông báo không kèm âm thanh.
fn silence(n: &mut notify_rust::Notification) {
    // Windows / macOS: không đặt `sound_name` là im lặng.
    #[cfg(all(unix, not(target_os = "macos")))]
    n.hint(notify_rust::Hint::SuppressSound(true));
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    let _ = n;
}

/// Ảnh PNG của biểu tượng ứng dụng (khay hệ thống, cửa sổ).
pub const ICON_PNG: &[u8] = include_bytes!("../assets/icon.png");

/// AppUserModelID của Nhắn (trùng `bundle.identifier` trong Dioxus.toml).
#[cfg(target_os = "windows")]
const APP_ID: &str = "io.github.nhan";

/// AUMID đã đăng ký được chưa — nếu chưa, thông báo dùng AUMID của PowerShell (mặc định notify-rust).
#[cfg(target_os = "windows")]
static APP_ID_READY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Windows: đăng ký AUMID cho app không đóng gói MSIX để toast hiện banner với tên "Nhắn" và
/// icon riêng (thay vì "Windows PowerShell"). Ghi `HKCU\Software\Classes\AppUserModelId\<id>`
/// (`DisplayName`, `IconUri` → `%LOCALAPPDATA%\Nhan\icon.png`) — chỉ khoá của người dùng hiện
/// tại, không cần quyền quản trị — rồi gắn AUMID cho tiến trình. Gọi một lần lúc khởi động.
#[cfg(target_os = "windows")]
pub fn register_app_id() {
    let res = (|| -> std::result::Result<(), String> {
        let base = std::env::var_os("LOCALAPPDATA").ok_or("thiếu LOCALAPPDATA")?;
        let dir = std::path::PathBuf::from(base).join("Nhan");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let icon = dir.join("icon.png");
        if std::fs::read(&icon).ok().as_deref() != Some(ICON_PNG) {
            std::fs::write(&icon, ICON_PNG).map_err(|e| e.to_string())?;
        }
        let key = windows_registry::CURRENT_USER
            .create(format!("Software\\Classes\\AppUserModelId\\{APP_ID}"))
            .map_err(|e| e.to_string())?;
        key.set_string("DisplayName", "Nhắn")
            .map_err(|e| e.to_string())?;
        key.set_string("IconUri", icon.to_string_lossy())
            .map_err(|e| e.to_string())?;
        let wide: Vec<u16> = APP_ID.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: `wide` là chuỗi UTF-16 kết thúc bằng 0, sống tới hết lời gọi.
        let hr = unsafe {
            windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(wide.as_ptr())
        };
        if hr < 0 {
            return Err(format!(
                "SetCurrentProcessExplicitAppUserModelID: 0x{hr:08x}"
            ));
        }
        Ok(())
    })();
    match res {
        Ok(()) => APP_ID_READY.store(true, std::sync::atomic::Ordering::Relaxed),
        Err(e) => log_notify_error(&format!("đăng ký AUMID: {e}")),
    }
}

/// Tin cũ hơn thế này (đồng bộ lịch sử sau khi kết nối lại) thì không báo.
const MAX_AGE_SECS: i64 = 120;
/// Cùng một hội thoại: tối đa một thông báo mỗi khoảng này (tránh dồn dập khi nhóm sôi nổi).
const PER_THREAD_GAP_MS: i64 = 1500;
/// Số id tin đã báo được nhớ để không báo trùng.
const REMEMBER: usize = 200;
/// Độ dài tối đa phần nội dung trong thông báo (ký tự).
const BODY_MAX_CHARS: usize = 140;

const MENU_OPEN: &str = "open";
const MENU_QUIT: &str = "quit";

#[derive(Default)]
struct NotifyState {
    seen_ids: VecDeque<String>,
    last_per_thread: HashMap<String, i64>,
}

thread_local! {
    static NOTIFY: RefCell<NotifyState> = RefCell::new(NotifyState::default());
}

fn window_active() -> bool {
    let w = window();
    w.is_visible() && w.is_focused() && !w.is_minimized()
}

fn shorten(s: &str, max: usize) -> String {
    let flat = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max {
        return flat;
    }
    let mut out: String = flat.chars().take(max).collect();
    out.push('…');
    out
}

/// Gọi cho mỗi `AppEvent::MessageUpserted`: hiện thông báo hệ thống nếu là tin mới của người khác,
/// hội thoại không tắt thông báo (hay đang ẩn), và người dùng không đang xem đúng hội thoại đó. Theo Cài đặt ›
/// Thông báo: tắt hẳn, ẩn nội dung (chỉ "Bạn có tin nhắn mới"), có/không âm thanh.
pub fn notify_incoming(backend: &SharedBackend, ui: Ui, m: &Message) {
    if m.is_self || m.recalled || m.status != SendStatus::Sent {
        return;
    }
    let (enabled, show_preview, sound) = {
        let s = ui.settings.peek();
        (s.notifications, s.notification_preview, s.sound)
    };
    if !enabled {
        return;
    }
    if *ui.phase.peek() != Phase::Main {
        return;
    }
    if (crate::util::now() - m.sent_at).whole_seconds() > MAX_AGE_SECS {
        return;
    }
    let open_here = ui.open.peek().as_ref().is_some_and(|t| t.id == m.thread_id);
    if open_here && window_active() {
        return;
    }
    let conv = backend
        .conversations()
        .ok()
        .and_then(|cs| cs.into_iter().find(|c| c.id == m.thread_id));
    // Đang tắt thông báo (chưa hết hạn), hoặc trò chuyện ẩn chưa mở khoá → im lặng.
    if conv.as_ref().is_some_and(|c| {
        crate::ui::format::is_muted(c) || (c.flags.hidden && !*ui.hidden_unlocked.peek())
    }) {
        return;
    }
    let now = now_ms();
    let fresh = NOTIFY.with(|n| {
        let mut n = n.borrow_mut();
        if n.seen_ids.contains(&m.id) {
            return false;
        }
        n.seen_ids.push_back(m.id.clone());
        if n.seen_ids.len() > REMEMBER {
            n.seen_ids.pop_front();
        }
        let last = n.last_per_thread.insert(m.thread_id.clone(), now);
        last.is_none_or(|t| now - t >= PER_THREAD_GAP_MS)
    });
    if !fresh {
        return;
    }

    let sender = m
        .sender_name
        .clone()
        .or_else(|| backend.user(&m.sender_id).map(|u| u.display_name))
        .unwrap_or_else(|| "Ai đó".into());
    let conv_title = conv.map(|c| c.title);
    let (title, body) = if show_preview {
        let preview = shorten(&preview_text(&m.content), BODY_MAX_CHARS);
        match m.thread_kind {
            ThreadKind::Group => (
                conv_title.unwrap_or_else(|| "Nhóm".into()),
                format!("{sender}: {preview}"),
            ),
            ThreadKind::User => (conv_title.unwrap_or(sender), preview),
        }
    } else {
        ("Nhắn".to_string(), "Bạn có tin nhắn mới".to_string())
    };

    // `show()` chặn (WinRT / D-Bus) → chạy ở luồng riêng, không làm đứng giao diện.
    std::thread::spawn(move || {
        let mut n = notify_rust::Notification::new();
        n.appname("Nhắn").summary(&title).body(&body);
        #[cfg(target_os = "windows")]
        if APP_ID_READY.load(std::sync::atomic::Ordering::Relaxed) {
            n.app_id(APP_ID);
        }
        if sound {
            n.sound_name(SOUND);
        } else {
            silence(&mut n);
        }
        let res = n.show();
        if let Err(e) = res {
            log_notify_error(&e.to_string());
        }
    });
}

/// Ghi lỗi hiện thông báo (chỉ thông điệp lỗi, không có nội dung tin) vào
/// `%LOCALAPPDATA%\Nhan\logs\notify.log` để chẩn đoán.
fn log_notify_error(err: &str) {
    use std::io::Write;
    let Some(base) = std::env::var_os("LOCALAPPDATA") else {
        return;
    };
    let dir = std::path::PathBuf::from(base).join("Nhan").join("logs");
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("notify.log"))
    {
        let _ = writeln!(f, "{} {err}", now_ms());
    }
}

fn build_tray() -> Option<TrayIcon> {
    let open = MenuItem::with_id(MENU_OPEN, "Mở Nhắn", true, None);
    let quit = MenuItem::with_id(MENU_QUIT, "Thoát", true, None);
    let menu = Menu::with_items(&[&open, &PredefinedMenuItem::separator(), &quit]).ok()?;
    let icon: TrayImage = icon_from_memory(ICON_PNG).ok()?;
    TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_icon(icon)
        .with_tooltip("Nhắn")
        .build()
        .ok()
}

fn show_window() {
    let w = window();
    w.set_visible(true);
    w.set_minimized(false);
    w.set_focus();
}

/// Khay hệ thống + badge. Gọi một lần trong `App`.
pub fn use_desktop_shell(unread: Memo<u32>) {
    // Ảnh đã cache trên máy (`/nhan-media/...` từ `Backend::media_src`).
    crate::backend::media::use_media_protocol();
    let tray = use_hook(|| {
        let tray = build_tray();
        if tray.is_some() {
            // Có khay thì đóng cửa sổ = ẩn xuống khay (không có khay thì đóng = thoát như thường).
            window().set_close_behavior(WindowCloseBehaviour::WindowHides);
        }
        tray
    });

    use_tray_menu_event_handler(|ev| {
        if ev.id == MENU_OPEN {
            show_window();
        } else if ev.id == MENU_QUIT {
            let w = window();
            w.set_close_behavior(WindowCloseBehaviour::WindowCloses);
            w.close();
        }
    });

    // Cửa sổ mất focus / thu nhỏ / ẩn xuống khay → không coi hội thoại đang mở là "đang xem":
    // tin tới được tính chưa đọc và có thông báo. Có focus lại → đánh dấu đã đọc + đã xem.
    let backend = use_context::<SharedBackend>();
    let ui = use_context::<Ui>();
    use_wry_event_handler(move |ev, _| {
        let Event::WindowEvent {
            event: WindowEvent::Focused(focused),
            ..
        } = ev
        else {
            return;
        };
        let open = ui.open.peek().as_ref().map(|t| t.id.clone());
        if *focused {
            if let Some(id) = open {
                backend.set_open_thread(Some(&id));
                let b = backend.clone();
                ui.spawn_app(async move {
                    let _ = b.mark_seen(&id).await;
                });
            }
        } else {
            backend.set_open_thread(None);
        }
        ui.refresh_conversations();
    });

    use_effect(move || {
        let title = badge_title(unread());
        window().set_title(&title);
        if let Some(t) = &tray {
            let _ = t.set_tooltip(Some(&title));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shorten_flattens_and_cuts() {
        assert_eq!(shorten("a\n  b", 10), "a b");
        assert_eq!(shorten("xin chào bạn", 3), "xin…");
    }
}
