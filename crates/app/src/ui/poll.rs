//! Bình chọn nhóm: thẻ bình chọn (trong tin nhắn và bảng tin) — bỏ phiếu, thêm phương án (khi
//! bình chọn cho phép / mình là người tạo), xem chi tiết người chọn, khoá — và hộp thoại
//! "Tạo bình chọn".

use dioxus::prelude::*;
use shared::model::{GroupRole, NewPoll, PollDetail};

use super::avatar::Avatar;
use super::format::{datetime_local_value, when_label};
use super::group::my_role;
use super::people::{BTN_PRIMARY, BTN_SECONDARY, ConfirmDialog, Modal};
use super::state::{use_backend, use_ui};
use crate::icons::{I, Icon};
use crate::util::{now, parse_local_datetime};

const MAX_OPTIONS: usize = 10;
const MIN_OPTIONS: usize = 2;
const QUESTION_MAX: usize = 200;
const OPTION_MAX: usize = 100;

/// Bình chọn đã khoá (người tạo khoá hoặc quá hạn)?
fn is_closed(p: &PollDetail) -> bool {
    p.closed || p.expires_at.is_some_and(|t| t <= now())
}

/// Phần trăm người chọn phương án (trên tổng số người đã bình chọn).
fn percent(votes: u32, total: u32) -> u32 {
    if total == 0 {
        0
    } else {
        ((f64::from(votes) * 100.0 / f64::from(total)).round() as u32).min(100)
    }
}

/// Lựa chọn của mình sau khi bấm `option`: nhiều lựa chọn → bật/tắt; một lựa chọn → chọn
/// phương án đó (bấm lại phương án đang chọn = rút phiếu).
pub fn next_choice(p: &PollDetail, option: u64) -> Vec<u64> {
    let mut mine: Vec<u64> = p.options.iter().filter(|o| o.voted).map(|o| o.id).collect();
    if p.multi_choice {
        if let Some(i) = mine.iter().position(|x| *x == option) {
            mine.remove(i);
        } else {
            mine.push(option);
        }
        mine
    } else if mine == [option] {
        Vec::new()
    } else {
        vec![option]
    }
}

/// Mình thêm được phương án không: bình chọn chưa khoá và (cho phép thêm hoặc mình là người tạo).
pub fn can_add_option(p: &PollDetail, own: Option<&str>) -> bool {
    !is_closed(p)
        && (p.allow_add_option || (p.creator_id.is_some() && p.creator_id.as_deref() == own))
}

/// Lỗi của phương án mới (rỗng, trùng phương án đã có) — `None` = hợp lệ.
fn new_option_problem(p: &PollDetail, text: &str) -> Option<&'static str> {
    let t = text.trim();
    if t.is_empty() {
        return Some("Nhập nội dung phương án");
    }
    let key = crate::util::fold(t);
    if p.options
        .iter()
        .any(|o| crate::util::fold(o.text.trim()) == key)
    {
        return Some("Phương án này đã có");
    }
    None
}

/// "Thêm phương án": nút → ô nhập (Enter thêm, Esc huỷ) → `Backend::add_poll_options`.
#[component]
fn AddPollOption(detail: PollDetail, on_added: EventHandler<PollDetail>) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut adding = use_signal(|| false);
    let mut text = use_signal(String::new);
    let mut busy = use_signal(|| false);
    let poll_id = detail.id;
    let problem = new_option_problem(&detail, &text());
    let typed = !text().trim().is_empty();
    let submit = {
        let detail = detail.clone();
        move || {
            let t = text.peek().trim().to_string();
            if *busy.peek() {
                return;
            }
            if let Some(p) = new_option_problem(&detail, &t) {
                ui.toast(p);
                return;
            }
            busy.set(true);
            let backend = backend.clone();
            spawn(async move {
                let res = backend.add_poll_options(poll_id, vec![t]).await;
                busy.set(false);
                match res {
                    Ok(d) => {
                        text.set(String::new());
                        adding.set(false);
                        on_added.call(d);
                    }
                    Err(e) => ui.toast(format!("Không thêm được phương án: {e}")),
                }
            });
        }
    };
    let mut submit_key = submit.clone();
    let mut submit_click = submit;
    if !adding() {
        return rsx! {
            button {
                class: "mt-1.5 flex w-full items-center gap-1.5 rounded-md border border-dashed border-gray-300 px-2.5 py-1.5 text-left text-[13.5px] font-medium text-primary hover:border-primary hover:bg-primary-soft dark:border-white/20",
                onclick: move |_| adding.set(true),
                Icon { name: I::Plus, size: 15 }
                "Thêm phương án"
            }
        };
    }
    rsx! {
        div { class: "mt-1.5 flex items-center gap-1.5",
            input {
                class: "h-9 min-w-0 flex-1 rounded-md border border-line bg-surface px-2.5 text-[14px] text-gray-900 outline-none placeholder:text-gray-400 focus:border-primary",
                placeholder: "Phương án mới",
                aria_label: "Phương án mới",
                maxlength: "{OPTION_MAX}",
                autofocus: true,
                "data-new-option": "{poll_id}",
                value: "{text}",
                disabled: busy(),
                oninput: move |e| text.set(e.value()),
                onmounted: move |e| async move {
                    let _ = e.set_focus(true).await;
                },
                onkeydown: move |e| match e.key() {
                    Key::Enter if !e.is_composing() => {
                        e.prevent_default();
                        submit_key();
                    }
                    Key::Escape => {
                        adding.set(false);
                        text.set(String::new());
                    }
                    _ => {}
                },
            }
            button {
                class: "flex h-9 shrink-0 items-center gap-1 rounded-md bg-primary px-3 text-[13.5px] font-semibold text-white hover:bg-primary-dark disabled:cursor-default disabled:opacity-50",
                disabled: problem.is_some() || busy(),
                title: if typed { problem.unwrap_or("Thêm phương án") } else { "Thêm phương án" },
                onclick: move |_| submit_click(),
                if busy() {
                    Icon { name: I::Spinner, size: 14 }
                }
                "Thêm"
            }
            button {
                class: "shrink-0 rounded-md p-1.5 text-gray-500 hover:bg-gray-100",
                title: "Huỷ",
                onclick: move |_| {
                    adding.set(false);
                    text.set(String::new());
                },
                Icon { name: I::X, size: 16 }
            }
        }
        if typed && problem.is_some() {
            div { class: "mt-1 text-[12px] text-red-600 dark:text-red-300", "{problem.unwrap_or_default()}" }
        }
    }
}

/// Nhãn đặc điểm của bình chọn: nhiều lựa chọn, ẩn danh, hạn, đã khoá.
#[component]
fn PollTags(detail: PollDetail) -> Element {
    let closed = is_closed(&detail);
    let tag = "rounded bg-gray-100 px-1.5 py-px text-[11.5px] text-gray-600";
    rsx! {
        div { class: "mt-1.5 flex flex-wrap gap-1",
            if closed {
                span { class: "flex items-center gap-1 rounded bg-red-50 px-1.5 py-px text-[11.5px] font-medium text-red-600 dark:text-red-300",
                    Icon { name: I::Lock, size: 11, stroke: 2.5 }
                    "Đã khoá"
                }
            }
            if detail.multi_choice {
                span { class: tag, "Chọn nhiều phương án" }
            }
            if detail.anonymous {
                span { class: tag, "Ẩn người bình chọn" }
            }
            if detail.allow_add_option && !closed {
                span { class: tag, "Được thêm phương án" }
            }
            if let (Some(t), false) = (detail.expires_at, closed) {
                span { class: tag, "Hết hạn: {when_label(t)}" }
            }
        }
    }
}

/// Thẻ bình chọn: tải chi tiết qua `Backend::poll`, tải lại khi có `AppEvent::PollChanged`.
#[component]
pub fn PollCard(poll_id: u64, question: String) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let ver = use_memo(move || (ui.poll_rev)().get(&poll_id).copied().unwrap_or(0));
    let mut detail = use_signal(|| None::<PollDetail>);
    let mut error = use_signal(|| None::<String>);
    let mut busy = use_signal(|| false);
    let mut show_detail = use_signal(|| false);
    let mut retry = use_signal(|| 0u32);

    use_effect({
        let backend = backend.clone();
        move || {
            let _ = (ver(), retry());
            let backend = backend.clone();
            spawn(async move {
                match backend.poll(poll_id).await {
                    Ok(d) => {
                        detail.set(Some(d));
                        error.set(None);
                    }
                    Err(e) => error.set(Some(e)),
                }
            });
        }
    });

    let vote = {
        let backend = backend.clone();
        move |option: u64| {
            let Some(d) = detail.peek().clone() else {
                return;
            };
            if is_closed(&d) || *busy.peek() {
                return;
            }
            let choice = next_choice(&d, option);
            busy.set(true);
            let backend = backend.clone();
            spawn(async move {
                match backend.vote_poll(poll_id, choice).await {
                    Ok(d) => detail.set(Some(d)),
                    Err(e) => ui.toast(format!("Không bình chọn được: {e}")),
                }
                busy.set(false);
            });
        }
    };

    let head = rsx! {
        div { class: "flex items-center gap-1.5 text-[12px] font-semibold uppercase tracking-wide text-primary",
            Icon { name: I::Chart, size: 14, stroke: 2.5 }
            "Bình chọn"
        }
    };
    let Some(d) = detail() else {
        return rsx! {
            div { class: "w-[300px] max-w-full", "data-poll": "{poll_id}",
                {head}
                div { class: "mt-1 text-[15px] font-semibold leading-snug text-gray-900", "{question}" }
                if let Some(e) = error() {
                    div { class: "mt-2 flex items-center gap-2 text-[13px] text-gray-500",
                        Icon { name: I::Alert, size: 14, class: "text-red-500" }
                        span { class: "min-w-0 flex-1 truncate", "{e}" }
                        button {
                            class: "rounded px-1.5 py-0.5 text-[12.5px] font-medium text-primary hover:bg-primary-soft",
                            onclick: move |_| *retry.write() += 1,
                            "Thử lại"
                        }
                    }
                } else {
                    div { class: "mt-2 flex items-center gap-2 text-[13px] text-gray-500",
                        Icon { name: I::Spinner, size: 14 }
                        "Đang tải bình chọn…"
                    }
                }
            }
        };
    };
    let closed = is_closed(&d);
    let total = d.total_voters;
    let can_add = can_add_option(&d, backend.own_id().as_deref());
    rsx! {
        div { class: "w-[300px] max-w-full", "data-poll": "{poll_id}",
            {head}
            div { class: "mt-1 text-[15px] font-semibold leading-snug text-gray-900", "{d.question}" }
            PollTags { detail: d.clone() }
            div { class: "mt-2.5 flex flex-col gap-1.5",
                for o in d.options.clone() {
                    {
                        let pct = percent(o.votes, total);
                        let mut vote = vote.clone();
                        let border = if o.voted { "border-primary" } else { "border-line" };
                        let fill = if o.voted { "bg-primary/20" } else { "bg-gray-200/70 dark:bg-white/10" };
                        let mark = if d.multi_choice { "rounded" } else { "rounded-full" };
                        rsx! {
                            button {
                                key: "{o.id}",
                                class: "relative w-full overflow-hidden rounded-md border bg-surface px-2.5 py-2 text-left {border} disabled:cursor-default",
                                class: if !closed { "hover:border-primary" },
                                disabled: closed || busy(),
                                title: if closed { "Bình chọn đã khoá" } else if o.voted { "Bỏ chọn" } else { "Chọn phương án này" },
                                aria_pressed: o.voted,
                                onclick: move |_| vote(o.id),
                                span { class: "absolute inset-y-0 left-0 transition-all {fill}", style: "width:{pct}%" }
                                span { class: "relative flex items-center gap-2",
                                    span {
                                        class: "flex h-4 w-4 shrink-0 items-center justify-center border {mark}",
                                        class: if o.voted { "border-primary bg-primary text-white" } else { "border-gray-400 bg-surface" },
                                        if o.voted {
                                            Icon { name: I::Check, size: 11, stroke: 3.5 }
                                        }
                                    }
                                    span { class: "min-w-0 flex-1 break-words text-[14px] text-gray-900", "{o.text}" }
                                    span { class: "shrink-0 text-[12px] tabular-nums text-gray-600",
                                        "{o.votes}"
                                        span { class: "ml-1 text-gray-400", "· {pct}%" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if can_add {
                AddPollOption { detail: d.clone(), on_added: move |nd| detail.set(Some(nd)) }
            }
            div { class: "mt-2 flex items-center justify-between gap-2 text-[12.5px] text-gray-500",
                span {
                    if total == 0 { "Chưa có ai bình chọn" } else { "{total} người đã bình chọn" }
                }
                button {
                    class: "rounded px-1.5 py-0.5 font-medium text-primary hover:bg-primary-soft",
                    onclick: move |_| show_detail.set(true),
                    "Xem chi tiết"
                }
            }
        }
        if show_detail() {
            PollDetailDialog { detail: d.clone(), open: show_detail, on_added: move |nd| detail.set(Some(nd)) }
        }
    }
}

/// Chi tiết bình chọn: người chọn từng phương án (trừ ẩn danh), khoá bình chọn.
#[component]
fn PollDetailDialog(
    detail: PollDetail,
    open: Signal<bool>,
    on_added: EventHandler<PollDetail>,
) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut open = open;
    let mut confirm_lock = use_signal(|| false);
    let mut busy = use_signal(|| false);
    let own = backend.own_id();
    let closed = is_closed(&detail);
    let creator = detail.creator_id.as_ref().map(|id| {
        if own.as_deref() == Some(id.as_str()) {
            "Bạn".to_string()
        } else {
            backend
                .user(id)
                .map(|u| u.display_name)
                .unwrap_or_else(|| id.clone())
        }
    });
    let can_lock = !closed
        && (detail.creator_id.is_some() && detail.creator_id == own
            || my_role(&backend, &detail.group_id) != GroupRole::Member);
    let total = detail.total_voters;
    let poll_id = detail.id;
    let can_add = can_add_option(&detail, own.as_deref());

    let lock = {
        let backend = backend.clone();
        move |_| {
            busy.set(true);
            let backend = backend.clone();
            spawn(async move {
                let res = backend.lock_poll(poll_id).await;
                busy.set(false);
                confirm_lock.set(false);
                match res {
                    Ok(()) => {
                        open.set(false);
                        ui.notice("Đã khoá bình chọn");
                    }
                    Err(e) => ui.toast(format!("Không khoá được bình chọn: {e}")),
                }
            });
        }
    };

    rsx! {
        Modal { title: "Chi tiết bình chọn", width: 460, on_close: move |_| open.set(false),
            div { class: "scroll-thin min-h-0 flex-1 overflow-y-auto px-5 py-4",
                div { class: "text-[16px] font-semibold leading-snug text-gray-900", "{detail.question}" }
                PollTags { detail: detail.clone() }
                div { class: "mt-1.5 text-[12.5px] text-gray-500",
                    if let Some(c) = creator {
                        "Tạo bởi {c} · "
                    }
                    if total == 0 { "Chưa có ai bình chọn" } else { "{total} người đã bình chọn" }
                }
                for o in detail.options.clone() {
                    div { key: "{o.id}", class: "mt-3 border-t border-line pt-3",
                        div { class: "flex items-center gap-2",
                            if o.voted {
                                Icon { name: I::Check, size: 15, stroke: 3.0, class: "text-primary" }
                            }
                            span { class: "min-w-0 flex-1 break-words text-[14px] font-medium text-gray-900", "{o.text}" }
                            span { class: "shrink-0 text-[12.5px] tabular-nums text-gray-500",
                                "{o.votes} phiếu · {percent(o.votes, total)}%"
                            }
                        }
                        div { class: "mt-1.5 h-1.5 overflow-hidden rounded-full bg-gray-100",
                            div { class: "h-full rounded-full bg-primary", style: "width:{percent(o.votes, total)}%" }
                        }
                        if detail.anonymous {
                            if o.votes > 0 {
                                div { class: "mt-1.5 text-[12.5px] italic text-gray-500", "Bình chọn ẩn danh — không hiện người chọn" }
                            }
                        } else {
                            div { class: "mt-1.5 flex flex-wrap gap-1.5",
                                for uid in o.voter_ids.clone() {
                                    {
                                        let me = own.as_deref() == Some(uid.as_str());
                                        let name = if me {
                                            "Bạn".to_string()
                                        } else {
                                            backend.user(&uid).map(|u| u.display_name).unwrap_or_else(|| uid.clone())
                                        };
                                        let avatar = backend.user(&uid).and_then(|u| u.avatar_url);
                                        let id = uid.clone();
                                        rsx! {
                                            button {
                                                key: "{uid}",
                                                class: "flex items-center gap-1.5 rounded-full bg-gray-100 py-0.5 pr-2.5 pl-0.5 text-[12.5px] text-gray-800 hover:bg-gray-200",
                                                title: "Xem trang cá nhân",
                                                onclick: move |_| {
                                                    open.set(false);
                                                    ui.open_profile(&id);
                                                },
                                                Avatar { name: name.clone(), url: avatar, size: 20 }
                                                "{name}"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                if can_add {
                    div { class: "mt-3 border-t border-line pt-3",
                        AddPollOption { detail: detail.clone(), on_added }
                    }
                }
            }
            div { class: "flex items-center justify-between gap-2 border-t border-line px-5 py-3",
                if can_lock {
                    button {
                        class: "flex h-9 items-center gap-1.5 rounded-md px-3 text-[14px] font-medium text-red-600 hover:bg-red-50",
                        onclick: move |_| confirm_lock.set(true),
                        Icon { name: I::Lock, size: 16 }
                        "Khoá bình chọn"
                    }
                } else {
                    span {}
                }
                button { class: BTN_SECONDARY, onclick: move |_| open.set(false), "Đóng" }
            }
        }
        if confirm_lock() {
            ConfirmDialog {
                title: "Khoá bình chọn",
                message: "Sau khi khoá, không ai bỏ phiếu hay đổi lựa chọn được nữa. Kết quả hiện tại được giữ nguyên.",
                confirm_label: "Khoá",
                danger: true,
                busy: busy(),
                on_confirm: lock,
                on_cancel: move |_| confirm_lock.set(false),
            }
        }
    }
}

/// Một ô chọn có nhãn và mô tả (trong hộp thoại tạo bình chọn).
#[component]
fn CheckRow(label: String, checked: bool, onchange: EventHandler<bool>) -> Element {
    rsx! {
        label { class: "flex cursor-pointer items-center gap-2.5 py-1.5 text-[14px] text-gray-800",
            input {
                r#type: "checkbox",
                class: "h-4 w-4 accent-primary",
                checked,
                onchange: move |e| onchange.call(e.checked()),
            }
            "{label}"
        }
    }
}

/// "Tạo bình chọn": câu hỏi, 2–10 phương án, nhiều lựa chọn, cho thêm phương án, ẩn danh, hạn.
#[component]
pub fn CreatePollDialog(group_id: String) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut dialog = ui.dialog;
    let mut question = use_signal(String::new);
    let mut options = use_signal(|| vec![String::new(), String::new()]);
    let mut multi = use_signal(|| false);
    let mut allow_add = use_signal(|| false);
    let mut anonymous = use_signal(|| false);
    let mut has_deadline = use_signal(|| false);
    let mut deadline = use_signal(|| datetime_local_value(now() + time::Duration::days(1)));
    let mut busy = use_signal(|| false);

    let filled: Vec<String> = options()
        .iter()
        .map(|o| o.trim().to_string())
        .filter(|o| !o.is_empty())
        .collect();
    let mut unique = filled.clone();
    unique.sort();
    unique.dedup();
    let expires = if has_deadline() {
        parse_local_datetime(&deadline())
    } else {
        None
    };
    let problem = if question().trim().is_empty() {
        Some("Nhập câu hỏi bình chọn")
    } else if filled.len() < MIN_OPTIONS {
        Some("Cần ít nhất 2 phương án")
    } else if unique.len() != filled.len() {
        Some("Các phương án không được trùng nhau")
    } else if has_deadline() && expires.is_none_or(|t| t <= now()) {
        Some("Thời hạn phải ở tương lai")
    } else {
        None
    };
    let n = options().len();

    let create = {
        let (backend, gid) = (backend.clone(), group_id.clone());
        move |_: MouseEvent| {
            if *busy.peek() {
                return;
            }
            let poll = NewPoll {
                question: question.peek().trim().to_string(),
                options: options
                    .peek()
                    .iter()
                    .map(|o| o.trim().to_string())
                    .filter(|o| !o.is_empty())
                    .collect(),
                multi_choice: *multi.peek(),
                allow_add_option: *allow_add.peek(),
                anonymous: *anonymous.peek(),
                expires_at: if *has_deadline.peek() {
                    parse_local_datetime(&deadline.peek())
                } else {
                    None
                },
            };
            busy.set(true);
            let (backend, gid) = (backend.clone(), gid.clone());
            spawn(async move {
                let res = backend.create_poll(&gid, poll).await;
                busy.set(false);
                match res {
                    Ok(_) => {
                        dialog.set(None);
                        ui.notice("Đã tạo bình chọn");
                    }
                    Err(e) => ui.toast(format!("Không tạo được bình chọn: {e}")),
                }
            });
        }
    };

    rsx! {
        Modal { title: "Tạo bình chọn", width: 480, on_close: move |_| if !busy() { dialog.set(None) },
            div { class: "scroll-thin min-h-0 flex-1 overflow-y-auto px-5 py-4",
                div { class: "text-[13px] font-semibold text-gray-800", "Chủ đề bình chọn" }
                textarea {
                    id: "poll-question",
                    aria_label: "Chủ đề bình chọn",
                    class: "scroll-thin mt-1.5 h-[68px] w-full resize-none rounded-md border border-line bg-surface px-3 py-2 text-[14px] leading-5 text-gray-900 outline-none placeholder:text-gray-400 focus:border-primary",
                    placeholder: "Đặt câu hỏi bình chọn",
                    maxlength: "{QUESTION_MAX}",
                    autofocus: true,
                    value: "{question}",
                    oninput: move |e| question.set(e.value()),
                }
                div { class: "mt-3 text-[13px] font-semibold text-gray-800", "Các phương án" }
                for (i, o) in options().into_iter().enumerate() {
                    div { key: "{i}", class: "mt-1.5 flex items-center gap-1.5",
                        input {
                            class: "h-9 min-w-0 flex-1 rounded-md border border-line bg-surface px-3 text-[14px] text-gray-900 outline-none placeholder:text-gray-400 focus:border-primary",
                            placeholder: "Phương án {i + 1}",
                            maxlength: "{OPTION_MAX}",
                            "data-poll-option": "{i}",
                            value: "{o}",
                            oninput: move |e| {
                                if let Some(slot) = options.write().get_mut(i) {
                                    *slot = e.value();
                                }
                            },
                        }
                        if n > MIN_OPTIONS {
                            button {
                                class: "rounded-md p-1.5 text-gray-500 hover:bg-gray-100 hover:text-red-600",
                                title: "Xoá phương án",
                                onclick: move |_| {
                                    options.write().remove(i);
                                },
                                Icon { name: I::X, size: 16 }
                            }
                        }
                    }
                }
                if n < MAX_OPTIONS {
                    button {
                        class: "mt-2 flex items-center gap-1.5 rounded-md px-2 py-1 text-[13.5px] font-medium text-primary hover:bg-primary-soft",
                        onclick: move |_| options.write().push(String::new()),
                        Icon { name: I::Plus, size: 16 }
                        "Thêm phương án"
                    }
                }
                div { class: "mt-3 border-t border-line pt-2",
                    CheckRow { label: "Cho chọn nhiều phương án", checked: multi(), onchange: move |v| multi.set(v) }
                    CheckRow { label: "Cho phép thành viên thêm phương án", checked: allow_add(), onchange: move |v| allow_add.set(v) }
                    CheckRow { label: "Ẩn người bình chọn", checked: anonymous(), onchange: move |v| anonymous.set(v) }
                    CheckRow { label: "Đặt thời hạn", checked: has_deadline(), onchange: move |v| has_deadline.set(v) }
                    if has_deadline() {
                        input {
                            r#type: "datetime-local",
                            class: "mt-1 ml-6 h-9 rounded-md border border-line bg-surface px-2 text-[14px] text-gray-900 outline-none focus:border-primary",
                            aria_label: "Thời hạn bình chọn",
                            min: "{datetime_local_value(now())}",
                            value: "{deadline}",
                            oninput: move |e| deadline.set(e.value()),
                        }
                    }
                }
            }
            div { class: "flex items-center justify-between gap-3 border-t border-line px-5 py-3",
                span { class: "text-[12.5px] text-gray-500", "{problem.unwrap_or_default()}" }
                div { class: "flex shrink-0 gap-2",
                    button { class: BTN_SECONDARY, disabled: busy(), onclick: move |_| dialog.set(None), "Huỷ" }
                    button { class: BTN_PRIMARY, disabled: problem.is_some() || busy(), onclick: create,
                        if busy() {
                            Icon { name: I::Spinner, size: 16 }
                        }
                        "Tạo bình chọn"
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::model::PollOption;

    fn poll(multi: bool, voted: &[u64]) -> PollDetail {
        PollDetail {
            id: 1,
            group_id: "g".into(),
            question: "?".into(),
            options: (1..=3)
                .map(|id| PollOption {
                    id,
                    text: id.to_string(),
                    votes: 0,
                    voted: voted.contains(&id),
                    voter_ids: Vec::new(),
                })
                .collect(),
            creator_id: None,
            multi_choice: multi,
            allow_add_option: false,
            anonymous: false,
            closed: false,
            expires_at: None,
            total_voters: 0,
        }
    }

    #[test]
    fn voting_choices() {
        // Một lựa chọn: đổi sang phương án khác; bấm lại phương án đang chọn = rút phiếu.
        assert_eq!(next_choice(&poll(false, &[1]), 2), [2]);
        assert!(next_choice(&poll(false, &[1]), 1).is_empty());
        // Nhiều lựa chọn: bật / tắt từng phương án.
        assert_eq!(next_choice(&poll(true, &[1]), 3), [1, 3]);
        assert_eq!(next_choice(&poll(true, &[1, 3]), 1), [3]);
        assert_eq!(percent(1, 3), 33);
        assert_eq!(percent(0, 0), 0);
    }
}
