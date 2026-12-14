//! Trò chuyện ẩn: hộp thoại mã PIN 4 số — đặt mã (rồi ẩn hội thoại vừa chọn), đổi mã, nhập mã để
//! hiện các trò chuyện ẩn trong phiên này (như gõ mã PIN vào ô tìm kiếm).

use dioxus::prelude::*;
use shared::model::ThreadKind;

use super::people::{BTN_PRIMARY, BTN_SECONDARY, Modal};
use super::state::{use_backend, use_ui};
use crate::icons::{I, Icon};

pub const PIN_LEN: usize = 4;

/// Việc của hộp thoại mã PIN.
#[derive(Clone, PartialEq, Debug)]
pub enum PinMode {
    /// Đặt mã lần đầu; xong thì ẩn hội thoại này (nếu có).
    Set { hide: Option<(String, ThreadKind)> },
    /// Đổi mã (cần mã cũ).
    Change,
    /// Nhập mã để hiện trò chuyện ẩn.
    Unlock,
}

/// Mã PIN hợp lệ: đúng 4 chữ số.
pub fn valid_pin(s: &str) -> bool {
    s.len() == PIN_LEN && s.chars().all(|c| c.is_ascii_digit())
}

/// Ẩn một hội thoại (đã có mã PIN): báo cách xem lại; đóng hội thoại nếu đang mở mà chưa mở khoá.
pub fn hide_now(
    backend: crate::backend::SharedBackend,
    ui: super::state::Ui,
    id: String,
    kind: ThreadKind,
) {
    ui.spawn_app(async move {
        match backend.set_hidden(&id, kind, true).await {
            Ok(()) => {
                if !*ui.hidden_unlocked.peek()
                    && ui.open.peek().as_ref().is_some_and(|t| t.id == id)
                {
                    ui.open_thread(&backend, None);
                }
                ui.refresh_conversations();
                ui.notice("Đã ẩn trò chuyện — gõ mã PIN vào ô tìm kiếm để xem lại");
            }
            Err(e) => ui.toast(format!("Không ẩn được trò chuyện: {e}")),
        }
    });
}

/// Ô nhập 4 số (ẩn ký tự).
#[component]
fn PinInput(value: Signal<String>, label: String, #[props(default)] autofocus: bool) -> Element {
    let mut value = value;
    rsx! {
        label { class: "flex flex-col gap-1.5",
            span { class: "text-[13px] font-medium text-gray-700", "{label}" }
            input {
                r#type: "password",
                inputmode: "numeric",
                autocomplete: "off",
                maxlength: "{PIN_LEN}",
                class: "h-11 rounded-md border border-line bg-surface text-center text-[22px] tracking-[0.6em] text-gray-900 outline-none focus:border-primary",
                aria_label: "{label}",
                autofocus,
                "data-pin": "{label}",
                value: "{value}",
                oninput: move |e| {
                    let digits: String = e.value().chars().filter(char::is_ascii_digit).take(PIN_LEN).collect();
                    value.set(digits);
                },
            }
        }
    }
}

#[component]
pub fn PinDialog(mode: PinMode, on_close: EventHandler<()>) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let current = use_signal(String::new);
    let first = use_signal(String::new);
    let second = use_signal(String::new);
    let mut error = use_signal(|| None::<String>);
    let mut busy = use_signal(|| false);
    let title = match mode {
        PinMode::Set { .. } => "Đặt mã PIN cho trò chuyện ẩn",
        PinMode::Change => "Đổi mã PIN",
        PinMode::Unlock => "Xem trò chuyện ẩn",
    };
    let action = match mode {
        PinMode::Unlock => "Mở khoá",
        PinMode::Set { hide: Some(_) } => "Đặt mã và ẩn",
        _ => "Lưu mã PIN",
    };
    let hint = if mode == PinMode::Unlock {
        "Nhập mã PIN 4 số để hiện các trò chuyện đã ẩn (tới khi khoá lại hoặc thoát ứng dụng)."
    } else {
        "Trò chuyện ẩn chỉ hiện khi gõ đúng mã PIN vào ô tìm kiếm. Hãy chọn mã dễ nhớ với bạn nhưng khó đoán với người khác."
    };
    let unlock = mode == PinMode::Unlock;
    let change = mode == PinMode::Change;
    let ready = match mode {
        PinMode::Unlock => valid_pin(&current()),
        PinMode::Set { .. } => valid_pin(&first()) && valid_pin(&second()),
        PinMode::Change => valid_pin(&current()) && valid_pin(&first()) && valid_pin(&second()),
    };

    let submit = {
        let (backend, mode) = (backend.clone(), mode.clone());
        move || {
            if *busy.peek() {
                return;
            }
            let (cur, a, b) = (
                current.peek().clone(),
                first.peek().clone(),
                second.peek().clone(),
            );
            if mode == PinMode::Unlock {
                if backend.verify_hidden_pin(&cur) {
                    let mut unlocked = ui.hidden_unlocked;
                    unlocked.set(true);
                    ui.refresh_conversations();
                    ui.notice("Đang hiện trò chuyện ẩn");
                    on_close.call(());
                } else {
                    error.set(Some("Mã PIN không đúng".into()));
                }
                return;
            }
            if mode == PinMode::Change && !backend.verify_hidden_pin(&cur) {
                error.set(Some("Mã PIN hiện tại không đúng".into()));
                return;
            }
            if a != b {
                error.set(Some("Hai lần nhập mã PIN mới không khớp".into()));
                return;
            }
            busy.set(true);
            let (backend, mode) = (backend.clone(), mode.clone());
            spawn(async move {
                let res = backend.set_hidden_pin(&a).await;
                busy.set(false);
                match res {
                    Ok(()) => {
                        if let PinMode::Set {
                            hide: Some((id, kind)),
                        } = mode
                        {
                            hide_now(backend.clone(), ui, id, kind);
                        } else {
                            ui.notice(if mode == PinMode::Change {
                                "Đã đổi mã PIN"
                            } else {
                                "Đã đặt mã PIN"
                            });
                        }
                        on_close.call(());
                    }
                    Err(e) => error.set(Some(e)),
                }
            });
        }
    };
    let mut submit_key = submit.clone();
    let mut submit_click = submit;

    rsx! {
        Modal { title: title.to_string(), width: 380, on_close: move |_| on_close.call(()),
            div {
                class: "flex flex-col gap-3 px-5 pt-4 pb-2",
                "data-testid": "pin-dialog",
                onkeydown: move |e| {
                    if e.key() == Key::Enter && ready {
                        submit_key();
                    }
                },
                div { class: "flex items-start gap-2.5 rounded-md bg-gray-50 px-3 py-2.5 text-[13px] leading-snug text-gray-600",
                    Icon { name: I::Lock, size: 16, class: "mt-0.5 shrink-0 text-primary" }
                    "{hint}"
                }
                if unlock || change {
                    PinInput { value: current, label: if unlock { "Mã PIN" } else { "Mã PIN hiện tại" }, autofocus: true }
                }
                if !unlock {
                    PinInput { value: first, label: "Mã PIN mới", autofocus: !change }
                    PinInput { value: second, label: "Nhập lại mã PIN mới" }
                }
                if let Some(e) = error() {
                    div { class: "flex items-center gap-1.5 text-[13px] text-red-600 dark:text-red-300",
                        Icon { name: I::Alert, size: 14 }
                        "{e}"
                    }
                }
            }
            div { class: "flex justify-end gap-2 px-5 pt-3 pb-4",
                button { class: BTN_SECONDARY, disabled: busy(), onclick: move |_| on_close.call(()), "Huỷ" }
                button {
                    class: BTN_PRIMARY,
                    disabled: busy() || !ready,
                    onclick: move |_| submit_click(),
                    if busy() {
                        Icon { name: I::Spinner, size: 16 }
                    }
                    "{action}"
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pin_must_be_four_digits() {
        assert!(valid_pin("1234"));
        assert!(!valid_pin("123"));
        assert!(!valid_pin("12a4"));
        assert!(!valid_pin("12345"));
    }
}
