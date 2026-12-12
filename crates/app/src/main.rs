mod backend;
mod components;
mod icons;
mod mock;

use dioxus::prelude::*;

use crate::components::{ChatPane, ConversationList, InfoPanel, NavRail};

const TAILWIND_CSS: Asset = asset!("/assets/tailwind.css");
const ICON: Asset = asset!("/assets/icon.png");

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

/// Trạng thái giao diện dùng chung (Phase 0: dữ liệu giả, Phase 3 thay bằng API + WS).
#[derive(Clone, Copy)]
pub struct UiState {
    pub selected: Signal<usize>,
    pub conversations: Signal<Vec<mock::Convo>>,
    pub show_info: Signal<bool>,
}

#[component]
fn App() -> Element {
    use_context_provider(|| UiState {
        selected: Signal::new(0),
        conversations: Signal::new(mock::conversations()),
        show_info: Signal::new(true),
    });
    let show_info = use_context::<UiState>().show_info;

    rsx! {
        document::Link { rel: "icon", href: ICON }
        document::Title { "Nhắn" }
        document::Stylesheet { href: TAILWIND_CSS }
        div { class: "flex h-screen w-screen overflow-hidden bg-white font-sans text-gray-900",
            NavRail {}
            ConversationList {}
            ChatPane {}
            if show_info() {
                InfoPanel {}
            }
        }
    }
}
