mod backend;
#[cfg(feature = "desktop")]
mod desktop;
mod icons;
mod ui;
mod util;

use dioxus::prelude::*;

use crate::ui::{LoginScreen, MainLayout, Phase, Splash, Toast, Ui};

const TAILWIND_CSS: Asset = asset!("/assets/tailwind.css");
pub const ICON: Asset = asset!("/assets/icon.png");

/// Bề rộng tối thiểu để panel thông tin mở sẵn (khớp breakpoint `xl` của Tailwind).
const WIDE_PX: f64 = 1280.0;

fn main() {
    #[cfg(feature = "desktop")]
    {
        use dioxus::desktop::{Config, LogicalSize, WindowBuilder, icon_from_memory};
        #[cfg(target_os = "windows")]
        desktop::register_app_id();
        let window = WindowBuilder::new()
            .with_title("Nhắn")
            .with_window_icon(icon_from_memory(desktop::ICON_PNG).ok())
            .with_inner_size(LogicalSize::new(1280.0, 800.0))
            .with_min_inner_size(LogicalSize::new(900.0, 600.0));
        dioxus::LaunchBuilder::desktop()
            .with_cfg(Config::new().with_window(window).with_menu(None))
            .launch(App);
    }
    #[cfg(not(feature = "desktop"))]
    dioxus::launch(App);
}

#[component]
fn App() -> Element {
    let backend = use_context_provider(|| {
        util::app_log("App khởi tạo backend");
        backend::default_backend()
    });
    let ui = use_context_provider(Ui::default);
    // Cài đặt đọc được ngay (giao diện sáng/tối cho cả màn chờ); đọc lại sau khi khôi phục phiên.
    use_hook({
        let backend = backend.clone();
        move || {
            let mut settings = ui.settings;
            settings.set(backend.settings());
        }
    });
    // Áp giao diện sáng / tối (lớp `.dark` trên <html>); "Theo hệ thống" theo dõi
    // `prefers-color-scheme` ngay trong JS.
    use_effect(move || ui::apply_theme((ui.settings)().theme));

    // Vòng nghe sự kiện toàn cục (đăng ký trước khi khôi phục phiên để không lỡ sự kiện).
    use_future({
        let backend = backend.clone();
        move || ui::run_event_loop(backend.clone(), ui)
    });

    // Tự kiểm tra bản mới (~5 giây sau khi mở, rồi mỗi ngày; tắt được trong Cài đặt).
    use_future({
        let backend = backend.clone();
        move || ui::run_update_loop(backend.clone(), ui)
    });

    // Khởi động: đọc môi trường (múi giờ, bề rộng) → khôi phục phiên.
    use_future({
        let backend = backend.clone();
        move || {
            let backend = backend.clone();
            async move {
                let width = util::init_env().await;
                let mut show_info = ui.show_info;
                show_info.set(width >= WIDE_PX);
                let mut phase = ui.phase;
                util::app_log("restore: bắt đầu");
                let res = backend.restore().await;
                let mut settings = ui.settings;
                settings.set(backend.settings());
                util::app_log(&match &res {
                    Ok(v) => format!("restore: Ok({v})"),
                    Err(e) => format!("restore: Err({e})"),
                });
                match res {
                    Ok(true) => {
                        ui.refresh_conversations();
                        phase.set(Phase::Main);
                    }
                    Ok(false) => phase.set(Phase::NeedQr),
                    Err(e) => {
                        phase.set(Phase::NeedQr);
                        ui.toast(format!("Không khôi phục được phiên: {e}"));
                    }
                }
            }
        }
    });

    // Tổng tin chưa đọc (bỏ hội thoại tắt thông báo) → tiêu đề "Nhắn (N)" / tooltip khay.
    let unread = use_memo(move || {
        (ui.conv_rev)();
        if (ui.phase)() == Phase::Main {
            backend.total_unread()
        } else {
            0
        }
    });
    #[cfg(feature = "desktop")]
    desktop::use_desktop_shell(unread);
    let title = ui::format::badge_title(unread());

    rsx! {
        document::Link { rel: "icon", href: ICON }
        document::Title { "{title}" }
        document::Stylesheet { href: TAILWIND_CSS }
        div { class: "h-screen w-screen overflow-hidden bg-surface font-sans text-gray-900 antialiased",
            match (ui.phase)() {
                Phase::Restoring => rsx! { Splash {} },
                Phase::NeedQr => rsx! { LoginScreen {} },
                Phase::Main => rsx! { MainLayout {} },
            }
        }
        Toast {}
    }
}
