mod backend;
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
        use dioxus::desktop::{Config, LogicalSize, WindowBuilder};
        let window = WindowBuilder::new()
            .with_title("Nhắn")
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
    let backend = use_context_provider(backend::default_backend);
    let ui = use_context_provider(Ui::default);

    // Vòng nghe sự kiện toàn cục (đăng ký trước khi khôi phục phiên để không lỡ sự kiện).
    use_future({
        let backend = backend.clone();
        move || ui::run_event_loop(backend.clone(), ui)
    });

    // Khởi động: đọc môi trường (múi giờ, bề rộng) → khôi phục phiên.
    use_future(move || {
        let backend = backend.clone();
        async move {
            let width = util::init_env().await;
            let mut show_info = ui.show_info;
            show_info.set(width >= WIDE_PX);
            let mut phase = ui.phase;
            match backend.restore().await {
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
    });

    rsx! {
        document::Link { rel: "icon", href: ICON }
        document::Title { "Nhắn" }
        document::Stylesheet { href: TAILWIND_CSS }
        div { class: "h-screen w-screen overflow-hidden bg-white font-sans text-gray-900 antialiased",
            match (ui.phase)() {
                Phase::Restoring => rsx! { Splash {} },
                Phase::NeedQr => rsx! { LoginScreen {} },
                Phase::Main => rsx! { MainLayout {} },
            }
        }
        Toast {}
    }
}
