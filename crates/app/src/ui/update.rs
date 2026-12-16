//! Kiểm tra bản Nhắn mới (GitHub Releases qua `Backend::check_update`): vòng tự kiểm tra lúc mở
//! app rồi mỗi ngày một lần (nếu bật trong Cài đặt), và thông báo nhỏ ở cuối cột danh sách hội
//! thoại. Mục bật/tắt + "Kiểm tra ngay" nằm ở Cài đặt → Giới thiệu.

use dioxus::prelude::*;
use shared::model::UpdateInfo;

use super::chat::ExtLink;
use super::state::{Ui, use_backend, use_ui};
use crate::backend::{BResult, SharedBackend};
use crate::icons::{I, Icon};
use crate::util::sleep;

/// Trang tải về (chọn bộ cài theo hệ điều hành).
pub const DOWNLOAD_URL: &str = "https://nguyenvoanhduy.github.io/projects/download/";
/// Phiên bản đang chạy.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Lần kiểm tra đầu: vài giây sau khi mở app (không tranh lúc khởi động).
const FIRST_CHECK_MS: u32 = 5_000;
/// Sau đó: mỗi ngày một lần khi app còn chạy.
const CHECK_EVERY_MS: u32 = 24 * 60 * 60 * 1000;

/// Hỏi bản mới nhất và ghi kết quả vào `ui.update` (lỗi thì giữ nguyên kết quả cũ).
pub async fn check(backend: &SharedBackend, ui: Ui) -> BResult<Option<UpdateInfo>> {
    let res = backend.check_update().await;
    if let Ok(found) = &res {
        let mut update = ui.update;
        update.set(found.clone());
    }
    res
}

/// Vòng tự kiểm tra (chạy suốt đời app). Bỏ qua lượt nếu người dùng tắt trong Cài đặt; lỗi mạng
/// thì im lặng chờ lượt sau.
pub async fn run_update_loop(backend: SharedBackend, ui: Ui) {
    sleep(FIRST_CHECK_MS).await;
    loop {
        // `peek()` trước, không giữ khoá signal qua `await`.
        let enabled = ui.settings.peek().check_updates;
        if enabled && let Err(e) = check(&backend, ui).await {
            crate::util::app_log(&format!("kiểm tra bản mới: {e}"));
        }
        sleep(CHECK_EVERY_MS).await;
    }
}

/// Thông báo "Đã có Nhắn vX" ở cuối cột danh sách hội thoại: "Tải về" / "Bỏ qua" (không nhắc lại
/// bản này) / đóng (ẩn trong phiên này).
#[component]
pub fn UpdateNotice() -> Element {
    let ui = use_ui();
    let backend = use_backend();
    let settings = (ui.settings)();
    let Some(info) = (ui.update)() else {
        return rsx! {};
    };
    if !settings.check_updates
        || (ui.update_closed)()
        || settings.skipped_update.as_deref() == Some(info.version.as_str())
    {
        return rsx! {};
    }
    let skip = {
        let version = info.version.clone();
        move |_| {
            let mut next = ui.settings.peek().clone();
            next.skipped_update = Some(version.clone());
            ui.save_settings(&backend, next);
        }
    };
    let mut closed = ui.update_closed;
    rsx! {
        div {
            class: "mx-3 mb-3 flex shrink-0 flex-col gap-2 rounded-lg border border-primary/25 bg-primary-soft/60 px-3 py-2.5",
            role: "status",
            "data-testid": "update-notice",
            div { class: "flex items-start gap-2.5",
                Icon { name: I::Download, size: 17, class: "mt-0.5 shrink-0 text-primary" }
                div { class: "min-w-0 flex-1",
                    div { class: "text-[13.5px] font-semibold text-gray-900", "Đã có Nhắn v{info.version}" }
                    div { class: "text-[12.5px] text-gray-500", "Bạn đang dùng v{VERSION}" }
                }
                button {
                    class: "-mt-0.5 -mr-1 rounded-md p-1 text-gray-500 hover:bg-black/5 hover:text-gray-800 dark:hover:bg-white/10",
                    title: "Đóng",
                    aria_label: "Đóng",
                    onclick: move |_| closed.set(true),
                    Icon { name: I::X, size: 15 }
                }
            }
            div { class: "flex items-center gap-1.5 pl-[27px]",
                ExtLink {
                    href: DOWNLOAD_URL.to_string(),
                    class: "flex h-7 items-center gap-1 rounded-md bg-primary px-3 text-[13px] font-semibold text-white hover:bg-primary-dark".to_string(),
                    "Tải về"
                }
                button {
                    class: "flex h-7 items-center rounded-md px-2.5 text-[13px] font-medium text-gray-600 hover:bg-black/5 hover:text-gray-900 dark:hover:bg-white/10",
                    title: "Không nhắc lại bản này",
                    onclick: skip,
                    "Bỏ qua"
                }
            }
        }
    }
}
