//! Bảng chọn sticker: ô tìm (chờ ~300 ms sau lần gõ cuối) → `search_stickers`, lưới sticker,
//! bấm để gửi. Ô tìm trống → bộ gợi ý mặc định.

use dioxus::prelude::*;
use shared::model::{StickerInfo, ThreadKind};

use super::scroll_to_bottom;
use crate::icons::{I, Icon};
use crate::ui::state::{use_backend, use_ui};
use crate::util::sleep;

const DEBOUNCE_MS: u32 = 300;
const SEARCH_ID: &str = "sticker-search";

#[component]
pub fn StickerPicker(id: String, kind: ThreadKind, open: Signal<bool>) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut open = open;
    let mut query = use_signal(String::new);
    // Kết quả của từ khoá nào (`None` = đang tải lần đầu).
    let mut results = use_signal(|| None::<(String, Vec<StickerInfo>)>);
    let mut error = use_signal(|| None::<String>);
    let mut seq = use_signal(|| 0u64);

    // Tìm `q` nếu vẫn là lần gõ mới nhất sau khoảng chờ.
    let search = {
        let backend = backend.clone();
        move |q: String, wait: bool| {
            let n = *seq.peek() + 1;
            seq.set(n);
            let backend = backend.clone();
            spawn(async move {
                if wait {
                    sleep(DEBOUNCE_MS).await;
                    if *seq.peek() != n {
                        return;
                    }
                }
                let res = backend.search_stickers(q.trim()).await;
                if *seq.peek() != n {
                    return;
                }
                match res {
                    Ok(list) => {
                        error.set(None);
                        results.set(Some((q, list)));
                    }
                    Err(e) => error.set(Some(e)),
                }
            });
        }
    };
    let mut first = search.clone();
    use_hook(move || first(String::new(), false));
    let mut on_type = search.clone();
    let mut on_clear = search;

    let send = {
        let (backend, id) = (backend.clone(), id.clone());
        move |s: StickerInfo| {
            open.set(false);
            let (backend, id) = (backend.clone(), id.clone());
            ui.spawn_app(async move {
                let res = backend.send_sticker(&id, kind, s).await;
                scroll_to_bottom();
                if let Err(e) = res {
                    ui.toast(format!("Không gửi được sticker: {e}"));
                }
            });
            scroll_to_bottom();
        }
    };

    let q = query();
    let loading = results
        .read()
        .as_ref()
        .is_none_or(|(rq, _)| rq.trim() != q.trim());
    let list = results
        .read()
        .as_ref()
        .map(|(_, l)| l.clone())
        .unwrap_or_default();
    let heading = if q.trim().is_empty() {
        "Gợi ý cho bạn".to_string()
    } else {
        format!("Kết quả cho “{}”", q.trim())
    };

    rsx! {
        // Bấm ra ngoài để đóng.
        div { class: "fixed inset-0 z-30", onclick: move |_| open.set(false) }
        div {
            class: "absolute bottom-full left-2 z-40 mb-1 flex w-[352px] flex-col overflow-hidden rounded-xl border border-line bg-surface shadow-xl",
            role: "dialog",
            aria_label: "Chọn sticker",
            div { class: "flex items-center gap-2 border-b border-line px-3 py-2.5",
                div { class: "flex flex-1 items-center gap-2 rounded-full bg-gray-100 px-3 py-1.5 text-gray-500",
                    Icon { name: I::Search, size: 16 }
                    input {
                        id: SEARCH_ID,
                        class: "min-w-0 flex-1 bg-transparent text-[14px] text-gray-900 outline-none placeholder:text-gray-400",
                        placeholder: "Tìm sticker (vd: haha, yêu, buồn)",
                        value: "{q}",
                        autofocus: true,
                        onmounted: move |e| async move {
                            let _ = e.set_focus(true).await;
                        },
                        oninput: move |e| {
                            let v = e.value();
                            query.set(v.clone());
                            on_type(v, true);
                        },
                        onkeydown: move |e| {
                            if e.key() == Key::Escape {
                                open.set(false);
                            }
                        },
                    }
                    if !q.is_empty() {
                        button {
                            class: "rounded-full p-0.5 hover:bg-gray-200",
                            title: "Xoá từ khoá",
                            onclick: move |_| {
                                query.set(String::new());
                                on_clear(String::new(), false);
                            },
                            Icon { name: I::X, size: 14 }
                        }
                    }
                }
                button {
                    class: "rounded-md p-1 text-gray-500 hover:bg-gray-100",
                    title: "Đóng",
                    onclick: move |_| open.set(false),
                    Icon { name: I::X, size: 18 }
                }
            }
            div { class: "flex items-center gap-2 px-3 pt-2 pb-1 text-[12.5px] font-medium text-gray-500",
                "{heading}"
                if loading {
                    Icon { name: I::Spinner, size: 13, class: "text-primary" }
                }
            }
            div { class: "scroll-thin h-[264px] overflow-y-auto px-2 pb-2",
                if let Some(e) = error() {
                    div { class: "flex h-full flex-col items-center justify-center gap-2 px-6 text-center text-[13px] text-gray-500",
                        Icon { name: I::Alert, size: 28, class: "text-red-400" }
                        "Không tải được sticker: {e}"
                    }
                } else if results.read().is_none() {
                    div { class: "flex h-full items-center justify-center text-gray-400",
                        Icon { name: I::Spinner, size: 24 }
                    }
                } else if list.is_empty() {
                    div { class: "flex h-full flex-col items-center justify-center gap-2 text-[13px] text-gray-500",
                        Icon { name: I::Sticker, size: 32, class: "text-gray-300" }
                        "Không tìm thấy sticker phù hợp"
                    }
                } else {
                    div { class: "grid grid-cols-4 gap-1", class: if loading { "opacity-60" },
                        for s in list {
                            {
                                let mut send = send.clone();
                                let s2 = s.clone();
                                rsx! {
                                    button {
                                        key: "{s.category_id}-{s.id}",
                                        class: "flex aspect-square items-center justify-center rounded-lg p-1.5 transition hover:bg-gray-100 active:scale-95",
                                        title: "Gửi sticker",
                                        onclick: move |_| send(s2.clone()),
                                        if let Some(u) = s.url.clone() {
                                            img { class: "h-full w-full object-contain", src: "{u}", alt: "Sticker", loading: "lazy" }
                                        } else {
                                            Icon { name: I::Sticker, size: 32, class: "text-gray-300" }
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
}
