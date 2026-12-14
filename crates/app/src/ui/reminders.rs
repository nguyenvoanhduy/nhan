//! Mục "Nhắc hẹn" trong panel thông tin (1-1 và nhóm): danh sách nhắc hẹn sắp tới, tạo nhắc hẹn
//! (tiêu đề, thời điểm, lặp lại), xoá nhắc hẹn. Nhóm khoá "tạo ghi chú, nhắc hẹn" → chỉ
//! trưởng/phó nhóm tạo được.

use dioxus::prelude::*;
use shared::model::{NewReminder, ReminderItem, ReminderRepeat, ThreadKind};

use super::format::{datetime_local_value, when_label};
use super::group::Perms;
use super::people::{BTN_PRIMARY, BTN_SECONDARY, ConfirmDialog, Modal};
use super::state::{use_backend, use_ui};
use crate::icons::{I, Icon};
use crate::util::{now, parse_local_datetime};

/// Tiêu đề nhắc hẹn tối đa (ký tự).
const TITLE_MAX: usize = 200;
/// Số nhắc hẹn hiện khi thu gọn.
const COLLAPSED: usize = 3;

pub const REPEATS: [(ReminderRepeat, &str); 4] = [
    (ReminderRepeat::None, "Không lặp lại"),
    (ReminderRepeat::Daily, "Hằng ngày"),
    (ReminderRepeat::Weekly, "Hằng tuần"),
    (ReminderRepeat::Monthly, "Hằng tháng"),
];

pub fn repeat_label(r: ReminderRepeat) -> &'static str {
    REPEATS.iter().find(|(x, _)| *x == r).map_or("", |(_, l)| l)
}

/// Nhắc hẹn còn hiệu lực (chưa tới, hoặc có lặp lại), sớm nhất trước.
pub fn upcoming(mut v: Vec<ReminderItem>, now: shared::Timestamp) -> Vec<ReminderItem> {
    v.retain(|r| r.at >= now || r.repeat != ReminderRepeat::None);
    v.sort_by_key(|r| r.at);
    v
}

#[component]
pub fn ReminderSection(id: String, kind: ThreadKind) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut rev = use_signal(|| 0u64);
    let mut creating = use_signal(|| false);
    let mut expanded = use_signal(|| false);
    let mut confirm = use_signal(|| None::<ReminderItem>);
    let mut busy = use_signal(|| false);
    let list = use_resource({
        let (backend, id) = (backend.clone(), id.clone());
        move || {
            let (backend, id) = (backend.clone(), id.clone());
            let _ = (ui.conv_rev)();
            let _ = rev();
            async move { backend.reminders(&id, kind).await }
        }
    });
    let perms = (kind == ThreadKind::Group).then(|| Perms::load(&backend, &id));
    let can_create = perms.is_none_or(Perms::can_create_note);
    let me = backend.own_id();
    let state = list.read().clone();
    let items = match &state {
        Some(Ok(v)) => upcoming(v.clone(), now()),
        _ => Vec::new(),
    };
    let n = items.len();
    let shown: Vec<ReminderItem> = items
        .into_iter()
        .take(if expanded() { usize::MAX } else { COLLAPSED })
        .collect();

    let remove = {
        let (backend, id) = (backend.clone(), id.clone());
        move |r: ReminderItem| {
            busy.set(true);
            let (backend, id) = (backend.clone(), id.clone());
            spawn(async move {
                let res = backend.remove_reminder(&id, kind, &r.id).await;
                busy.set(false);
                confirm.set(None);
                match res {
                    Ok(()) => {
                        ui.notice("Đã xoá nhắc hẹn");
                        rev += 1;
                    }
                    Err(e) => ui.toast(format!("Không xoá được nhắc hẹn: {e}")),
                }
            });
        }
    };
    let mut remove = remove;

    rsx! {
        div { class: "border-b-[6px] border-gray-100 px-4 py-3", "data-testid": "reminders",
            div { class: "mb-2 flex items-center justify-between",
                div { class: "text-[14px] font-semibold text-gray-800",
                    "Nhắc hẹn"
                    if n > 0 {
                        span { class: "ml-1 font-normal text-gray-400", "({n})" }
                    }
                }
                div { class: "flex items-center gap-1",
                    if n > COLLAPSED {
                        button {
                            class: "rounded px-1.5 py-0.5 text-[12.5px] font-medium text-primary hover:bg-primary-soft",
                            onclick: move |_| expanded.toggle(),
                            if expanded() { "Thu gọn" } else { "Xem tất cả" }
                        }
                    }
                    if can_create {
                        button {
                            class: "flex items-center gap-1 rounded px-1.5 py-0.5 text-[12.5px] font-medium text-primary hover:bg-primary-soft",
                            title: "Tạo nhắc hẹn",
                            onclick: move |_| creating.set(true),
                            Icon { name: I::Plus, size: 14 }
                            "Tạo"
                        }
                    }
                }
            }
            match &state {
                None => rsx! {
                    div { class: "flex items-center gap-2 text-[13px] text-gray-500",
                        Icon { name: I::Spinner, size: 15, class: "text-primary" }
                        "Đang tải…"
                    }
                },
                Some(Err(e)) => rsx! {
                    div { class: "text-[13px] text-red-600 dark:text-red-300", "Không tải được nhắc hẹn: {e}" }
                },
                Some(Ok(_)) if shown.is_empty() => rsx! {
                    div { class: "text-[13px] text-gray-500", "Chưa có nhắc hẹn nào sắp tới" }
                },
                Some(Ok(_)) => rsx! {
                    div { class: "flex flex-col gap-1",
                        for r in shown {
                            {
                                let mine = me.as_deref().is_some_and(|m| r.creator_id.as_deref() == Some(m));
                                let can_remove = mine || r.creator_id.is_none() || perms.is_none_or(Perms::admin);
                                let r2 = r.clone();
                                rsx! {
                                    div { key: "{r.id}", class: "group -mx-1.5 flex items-start gap-2.5 rounded-md px-1.5 py-1.5 hover:bg-gray-50", "data-reminder-item": "{r.id}",
                                        span { class: "mt-0.5 flex h-8 w-8 shrink-0 items-center justify-center rounded-full bg-amber-100 text-amber-700 dark:bg-amber-50 dark:text-amber-800",
                                            Icon { name: I::Alarm, size: 16 }
                                        }
                                        div { class: "min-w-0 flex-1",
                                            div { class: "break-words text-[14px] font-medium leading-snug text-gray-900", "{r.title}" }
                                            div { class: "flex flex-wrap items-center gap-x-1.5 text-[12.5px] text-gray-500",
                                                span { "{when_label(r.at)}" }
                                                if r.repeat != ReminderRepeat::None {
                                                    span { class: "flex items-center gap-0.5",
                                                        Icon { name: I::Repeat, size: 12 }
                                                        "{repeat_label(r.repeat)}"
                                                    }
                                                }
                                            }
                                        }
                                        if can_remove {
                                            button {
                                                class: "rounded-md p-1 text-gray-400 opacity-0 transition group-hover:opacity-100 hover:bg-gray-100 hover:text-red-600 focus:opacity-100",
                                                title: "Xoá nhắc hẹn",
                                                onclick: move |_| confirm.set(Some(r2.clone())),
                                                Icon { name: I::Trash, size: 15 }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                },
            }
        }
        if creating() {
            CreateReminderDialog {
                id: id.clone(),
                kind,
                on_close: move |created: bool| {
                    creating.set(false);
                    if created {
                        rev += 1;
                    }
                },
            }
        }
        if let Some(r) = confirm() {
            ConfirmDialog {
                title: "Xoá nhắc hẹn".to_string(),
                message: format!("Xoá nhắc hẹn “{}”? Mọi người trong hội thoại sẽ không được nhắc nữa.", r.title),
                confirm_label: "Xoá".to_string(),
                danger: true,
                busy: busy(),
                on_confirm: move |_| remove(r.clone()),
                on_cancel: move |_| confirm.set(None),
            }
        }
    }
}

/// Hộp thoại tạo nhắc hẹn.
#[component]
fn CreateReminderDialog(id: String, kind: ThreadKind, on_close: EventHandler<bool>) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut title = use_signal(String::new);
    let mut at = use_signal(|| datetime_local_value(now() + time::Duration::hours(1)));
    let mut repeat = use_signal(|| ReminderRepeat::None);
    let mut busy = use_signal(|| false);
    let when = parse_local_datetime(&at());
    let problem = if title().trim().is_empty() {
        Some("Nhập nội dung nhắc hẹn")
    } else {
        match when {
            None => Some("Chọn thời điểm nhắc"),
            Some(t) if t <= now() => Some("Thời điểm nhắc phải ở tương lai"),
            _ => None,
        }
    };
    let create = {
        let (backend, id) = (backend.clone(), id.clone());
        move |_: MouseEvent| {
            let Some(t) = parse_local_datetime(&at.peek()) else {
                return;
            };
            if *busy.peek() {
                return;
            }
            busy.set(true);
            let reminder = NewReminder {
                title: title.peek().trim().to_string(),
                at: t,
                repeat: *repeat.peek(),
            };
            let (backend, id) = (backend.clone(), id.clone());
            spawn(async move {
                let res = backend.create_reminder(&id, kind, reminder).await;
                busy.set(false);
                match res {
                    Ok(()) => {
                        ui.notice("Đã tạo nhắc hẹn");
                        on_close.call(true);
                    }
                    Err(e) => ui.toast(format!("Không tạo được nhắc hẹn: {e}")),
                }
            });
        }
    };
    let field = "h-9 w-full rounded-md border border-line bg-surface px-2.5 text-[14px] text-gray-900 outline-none focus:border-primary";

    rsx! {
        Modal { title: "Tạo nhắc hẹn", width: 420, on_close: move |_| on_close.call(false),
            div { class: "flex flex-col gap-3 px-5 py-4", "data-testid": "create-reminder",
                label { class: "flex flex-col gap-1 text-[13px] font-medium text-gray-700",
                    "Nội dung"
                    input {
                        class: field,
                        placeholder: "Vd: Họp nhóm tuần",
                        maxlength: "{TITLE_MAX}",
                        autofocus: true,
                        value: "{title}",
                        oninput: move |e| title.set(e.value()),
                    }
                }
                label { class: "flex flex-col gap-1 text-[13px] font-medium text-gray-700",
                    "Thời điểm"
                    input {
                        r#type: "datetime-local",
                        class: field,
                        min: "{datetime_local_value(now())}",
                        value: "{at}",
                        oninput: move |e| at.set(e.value()),
                    }
                }
                label { class: "flex flex-col gap-1 text-[13px] font-medium text-gray-700",
                    "Lặp lại"
                    select {
                        class: field,
                        onchange: move |e| {
                            let v = e.value();
                            if let Some((r, _)) = REPEATS.iter().find(|(_, l)| *l == v) {
                                repeat.set(*r);
                            }
                        },
                        for (r, l) in REPEATS {
                            option { key: "{l}", value: "{l}", selected: repeat() == r, "{l}" }
                        }
                    }
                }
                if let Some(t) = when.filter(|_| problem.is_none()) {
                    div { class: "flex items-center gap-1.5 rounded-md bg-amber-50 px-3 py-2 text-[13px] text-amber-800",
                        Icon { name: I::Alarm, size: 15 }
                        "Nhắc mọi người {when_label(t).to_lowercase()}"
                        if repeat() != ReminderRepeat::None {
                            ", {repeat_label(repeat()).to_lowercase()}"
                        }
                    }
                }
            }
            div { class: "flex items-center justify-between gap-3 border-t border-line px-5 py-3",
                span { class: "text-[12.5px] text-gray-500", {problem.unwrap_or_default()} }
                div { class: "flex gap-2",
                    button { class: BTN_SECONDARY, onclick: move |_| on_close.call(false), "Huỷ" }
                    button { class: BTN_PRIMARY, disabled: problem.is_some() || busy(), onclick: create,
                        if busy() {
                            Icon { name: I::Spinner, size: 16 }
                        }
                        "Tạo nhắc hẹn"
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, at: shared::Timestamp, repeat: ReminderRepeat) -> ReminderItem {
        ReminderItem {
            id: id.into(),
            title: id.into(),
            at,
            repeat,
            creator_id: None,
        }
    }

    #[test]
    fn upcoming_sorts_and_drops_past_one_shots() {
        let t = now();
        let h = time::Duration::hours(1);
        let v = vec![
            item("later", t + h * 5, ReminderRepeat::None),
            item("past", t - h, ReminderRepeat::None),
            item("weekly", t - h * 48, ReminderRepeat::Weekly),
            item("soon", t + h, ReminderRepeat::None),
        ];
        let ids: Vec<String> = upcoming(v, t).into_iter().map(|r| r.id).collect();
        assert_eq!(ids, ["weekly", "soon", "later"]);
        assert_eq!(repeat_label(ReminderRepeat::Monthly), "Hằng tháng");
    }
}
