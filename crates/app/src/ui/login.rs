//! Màn chờ khôi phục phiên và màn đăng nhập QR.

use dioxus::prelude::*;

use super::avatar::Logo;
use super::state::{Phase, use_backend, use_ui};
use crate::backend::{QrError, QrStatus};
use crate::icons::{I, Icon};
use crate::util::png_data_url;

#[component]
pub fn Splash() -> Element {
    rsx! {
        div { class: "flex h-screen w-screen flex-col items-center justify-center gap-4 bg-gradient-to-b from-[#e8f3ff] to-white",
            Logo { size: 96 }
            div { class: "text-3xl font-bold tracking-tight text-primary", "Nhắn" }
            div { class: "mt-6 flex items-center gap-2 text-sm text-gray-500",
                Icon { name: I::Spinner, size: 18, class: "text-primary" }
                "Đang khôi phục phiên đăng nhập…"
            }
        }
    }
}

#[derive(Clone, PartialEq)]
enum QrUi {
    Loading,
    Waiting(String),
    Scanned { img: String, name: String },
    Confirmed,
    Expired(Option<String>),
    Declined,
    Error(String),
}

impl QrUi {
    fn image(&self) -> Option<&str> {
        match self {
            QrUi::Waiting(img) | QrUi::Scanned { img, .. } | QrUi::Expired(Some(img)) => Some(img),
            _ => None,
        }
    }
}

#[component]
pub fn LoginScreen() -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut st = use_signal(|| QrUi::Loading);
    let mut attempt = use_signal(|| 0u32);

    // Mỗi lần `attempt` đổi → chạy một lượt đăng nhập QR mới (lượt cũ bị huỷ).
    let _login = use_resource(move || {
        let backend = backend.clone();
        let _ = attempt();
        async move {
            st.set(QrUi::Loading);
            let on_status = Box::new(move |s: QrStatus| {
                let next = match s {
                    QrStatus::Image(png) => QrUi::Waiting(png_data_url(&png)),
                    QrStatus::Scanned { name } => QrUi::Scanned {
                        img: st.peek().image().unwrap_or_default().to_string(),
                        name,
                    },
                    QrStatus::Confirmed => QrUi::Confirmed,
                };
                st.set(next);
            });
            match backend.login_qr(on_status).await {
                Ok(()) => {
                    let mut phase = ui.phase;
                    ui.refresh_conversations();
                    phase.set(Phase::Main);
                }
                Err(QrError::Expired) => {
                    let img = st.peek().image().map(str::to_string);
                    st.set(QrUi::Expired(img));
                }
                Err(QrError::Declined) => st.set(QrUi::Declined),
                Err(QrError::Other(e)) => st.set(QrUi::Error(e)),
            }
        }
    });
    let retry = move |_| *attempt.write() += 1;

    let state = st();
    let (status_icon, status_class, status_text) = match &state {
        QrUi::Loading => (I::Spinner, "text-gray-500", "Đang tạo mã QR…".to_string()),
        QrUi::Waiting(_) => (I::Smartphone, "text-gray-600", "Đang chờ quét".to_string()),
        QrUi::Scanned { .. } => (
            I::Check,
            "text-primary",
            "Đã quét — xác nhận trên điện thoại".to_string(),
        ),
        QrUi::Confirmed => (I::Spinner, "text-primary", "Đang đăng nhập…".to_string()),
        QrUi::Expired(_) => (I::Clock, "text-amber-600", "Mã đã hết hạn".to_string()),
        QrUi::Declined => (
            I::X,
            "text-red-600",
            "Đã từ chối đăng nhập trên điện thoại".to_string(),
        ),
        QrUi::Error(e) => (I::Alert, "text-red-600", e.clone()),
    };
    let img = state.image().map(str::to_string);
    let dim = !matches!(state, QrUi::Waiting(_));

    rsx! {
        div { class: "flex h-screen w-screen flex-col items-center overflow-y-auto bg-gradient-to-b from-[#e8f3ff] via-[#f5f9ff] to-white px-4 py-10",
            div { class: "my-auto flex flex-col items-center",
                div { class: "flex items-center gap-3",
                    Logo { size: 56 }
                    span { class: "text-[34px] font-bold tracking-tight text-primary", "Nhắn" }
                }
                div { class: "mt-2 text-[15px] text-gray-600", "Nhắn tin Zalo trên máy tính — nhẹ, nhanh, mã nguồn mở" }

                div { class: "mt-8 w-[400px] rounded-2xl bg-surface px-8 pt-7 pb-6 shadow-[0_8px_30px_rgba(0,40,120,0.10)]",
                    div { class: "text-center text-[17px] font-semibold text-gray-800", "Đăng nhập bằng mã QR" }

                    div { class: "relative mx-auto mt-5 flex h-[248px] w-[248px] items-center justify-center rounded-xl border border-line bg-white p-2",
                        match img {
                            Some(src) => rsx! {
                                img {
                                    class: if dim { "h-full w-full opacity-20 blur-[1px] transition" } else { "h-full w-full transition" },
                                    style: "image-rendering:pixelated",
                                    src: "{src}",
                                    alt: "Mã QR đăng nhập",
                                }
                            },
                            None => rsx! {
                                div { class: "h-full w-full animate-pulse rounded-lg bg-gray-100" }
                            },
                        }
                        // Lớp phủ theo trạng thái
                        match &state {
                            QrUi::Scanned { .. } => rsx! {
                                div { class: "absolute inset-0 flex flex-col items-center justify-center gap-2",
                                    div { class: "flex h-14 w-14 items-center justify-center rounded-full bg-primary text-white shadow-lg",
                                        Icon { name: I::Smartphone, size: 28 }
                                    }
                                    div { class: "rounded-full bg-surface px-3 py-1 text-center text-[13px] font-medium text-gray-800 shadow-sm",
                                        if let QrUi::Scanned { name, .. } = &state {
                                            if name.is_empty() { "Mở điện thoại để xác nhận" } else { "{name}" }
                                        }
                                    }
                                }
                            },
                            QrUi::Confirmed => rsx! {
                                div { class: "absolute inset-0 flex items-center justify-center",
                                    Icon { name: I::Spinner, size: 40, class: "text-primary" }
                                }
                            },
                            QrUi::Expired(_) | QrUi::Declined | QrUi::Error(_) => rsx! {
                                div { class: "absolute inset-0 flex flex-col items-center justify-center gap-3",
                                    button {
                                        class: "flex items-center gap-2 rounded-full bg-primary px-5 py-2.5 text-sm font-semibold text-white shadow-md hover:bg-primary-dark",
                                        onclick: retry,
                                        Icon { name: I::Refresh, size: 16 }
                                        if matches!(state, QrUi::Expired(_)) { "Tạo mã mới" } else { "Thử lại" }
                                    }
                                }
                            },
                            _ => rsx! {},
                        }
                    }

                    div { class: "mt-4 flex items-center justify-center gap-2 text-[14px] font-medium {status_class}",
                        Icon { name: status_icon, size: 17 }
                        span { "{status_text}" }
                    }

                    ol { class: "mt-5 space-y-2 border-t border-line pt-4 text-[13px] text-gray-600",
                        Step { n: 1, text: "Mở ứng dụng Zalo trên điện thoại" }
                        Step { n: 2, text: "Bấm biểu tượng quét mã QR ở góc trên" }
                        Step { n: 3, text: "Quét mã này và xác nhận đăng nhập" }
                    }
                }

                div { class: "mt-6 flex w-[400px] items-start gap-2.5 rounded-xl border border-[#d6e6ff] bg-white/70 px-4 py-3 text-[12.5px] leading-relaxed text-gray-600",
                    Icon { name: I::Shield, size: 18, class: "mt-0.5 text-primary" }
                    div {
                        "Phiên đăng nhập được mã hoá và chỉ lưu trên máy này (kho mật khẩu của hệ điều hành). "
                        "Nhắn không gửi dữ liệu của bạn tới bất kỳ máy chủ nào ngoài Zalo."
                    }
                }
                div { class: "mt-4 text-[12px] text-gray-400",
                    "Nhắn là phần mềm mã nguồn mở (MIT), không liên kết với Zalo hay VNG."
                }
            }
        }
    }
}

#[component]
fn Step(n: u32, text: String) -> Element {
    rsx! {
        li { class: "flex items-center gap-2.5",
            span { class: "flex h-5 w-5 shrink-0 items-center justify-center rounded-full bg-primary-soft text-[11px] font-semibold text-primary",
                "{n}"
            }
            "{text}"
        }
    }
}
