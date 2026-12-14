//! Lời mời vào nhóm (Danh bạ › "Lời mời vào nhóm": đồng ý / từ chối) và "Vào nhóm bằng link"
//! (dán link `zalo.me/g/...` → xem trước nhóm → tham gia; nhóm cần duyệt → chờ trưởng/phó nhóm).

use dioxus::prelude::*;
use shared::model::{GroupInvite, GroupLinkInfo, ThreadKind};

use super::avatar::Avatar;
use super::chat::styles::is_group_link;
use super::format::list_time;
use super::people::{BTN_PRIMARY, BTN_SECONDARY, Modal};
use super::state::{use_backend, use_ui};
use crate::icons::{I, Icon};

/// Danh sách lời mời vào nhóm đang chờ.
#[component]
pub fn GroupInvitesList(
    invites: Option<Result<Vec<GroupInvite>, String>>,
    on_changed: EventHandler<()>,
) -> Element {
    let ui = use_ui();
    let mut dialog = ui.dialog;
    let head = rsx! {
        div { class: "mb-3 flex items-center justify-between",
            span { class: "text-[14px] font-semibold text-gray-800",
                "Lời mời vào nhóm"
                if let Some(Ok(v)) = &invites {
                    " ({v.len()})"
                }
            }
            button {
                class: "flex h-8 items-center gap-1.5 rounded-md bg-primary-soft px-3 text-[13px] font-semibold text-primary hover:brightness-95",
                onclick: move |_| dialog.set(Some(super::state::Dialog::JoinGroup(String::new()))),
                Icon { name: I::LogIn, size: 16 }
                "Vào nhóm bằng link"
            }
        }
    };
    match invites {
        None => rsx! {
            {head}
            div { class: "flex items-center justify-center gap-2 py-14 text-[13px] text-gray-500",
                Icon { name: I::Spinner, size: 18, class: "text-primary" }
                "Đang tải lời mời…"
            }
        },
        Some(Err(e)) => rsx! {
            {head}
            div { class: "rounded-lg bg-surface px-6 py-10 text-center text-[13px] text-red-600 shadow-[0_1px_2px_rgba(0,0,0,0.06)] dark:text-red-300",
                "Không tải được lời mời vào nhóm: {e}"
            }
        },
        Some(Ok(v)) if v.is_empty() => rsx! {
            {head}
            div { class: "flex flex-col items-center gap-2 rounded-lg bg-surface px-6 py-14 text-center text-[13px] text-gray-500 shadow-[0_1px_2px_rgba(0,0,0,0.06)]",
                Icon { name: I::Users, size: 40, class: "text-gray-300" }
                "Không có lời mời vào nhóm nào"
            }
        },
        Some(Ok(v)) => rsx! {
            {head}
            div { class: "grid grid-cols-[repeat(auto-fill,minmax(300px,1fr))] gap-3",
                for inv in v {
                    InviteCard { key: "{inv.group_id}", invite: inv, on_changed }
                }
            }
        },
    }
}

#[component]
fn InviteCard(invite: GroupInvite, on_changed: EventHandler<()>) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut busy = use_signal(|| false);
    let respond = {
        let (backend, gid, name) = (
            backend.clone(),
            invite.group_id.clone(),
            invite.name.clone(),
        );
        move |accept: bool| {
            if *busy.peek() {
                return;
            }
            busy.set(true);
            let (backend, gid, name) = (backend.clone(), gid.clone(), name.clone());
            spawn(async move {
                let res = backend.respond_group_invite(&gid, accept).await;
                busy.set(false);
                match res {
                    Ok(()) if accept => {
                        ui.refresh_conversations();
                        ui.notice(format!("Đã tham gia nhóm “{name}”"));
                        on_changed.call(());
                    }
                    Ok(()) => {
                        ui.notice("Đã từ chối lời mời");
                        on_changed.call(());
                    }
                    Err(e) => ui.toast(format!("Không trả lời được lời mời: {e}")),
                }
            });
        }
    };
    let mut accept = respond.clone();
    let mut decline = respond;
    let inviter = invite
        .inviter
        .as_ref()
        .map(|u| u.display_name.clone())
        .unwrap_or_else(|| "Một thành viên".into());
    rsx! {
        div { class: "flex flex-col rounded-lg bg-surface p-4 shadow-[0_1px_2px_rgba(0,0,0,0.06)]", "data-invite": "{invite.group_id}",
            div { class: "flex items-center gap-3",
                Avatar { name: invite.name.clone(), url: invite.avatar_url.clone(), size: 48, group: true }
                div { class: "min-w-0 flex-1",
                    div { class: "truncate text-[15px] font-semibold text-gray-900", "{invite.name}" }
                    div { class: "flex items-center gap-1 text-[12.5px] text-gray-500",
                        Icon { name: I::Users, size: 13 }
                        "{invite.member_count} thành viên"
                        if let Some(t) = invite.invited_at {
                            " · {list_time(t)}"
                        }
                    }
                }
            }
            div { class: "mt-3 rounded-md border border-line bg-gray-50 px-3 py-2 text-[13.5px] text-gray-700",
                span { class: "font-medium", "{inviter}" }
                " mời bạn vào nhóm"
            }
            div { class: "mt-3 flex gap-2",
                button { class: "{BTN_SECONDARY} flex-1", disabled: busy(), onclick: move |_| decline(false), "Từ chối" }
                button { class: "{BTN_PRIMARY} flex-1", disabled: busy(), onclick: move |_| accept(true),
                    if busy() {
                        Icon { name: I::Spinner, size: 16 }
                    }
                    "Tham gia"
                }
            }
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
enum LinkState {
    Idle,
    Loading,
    Found(GroupLinkInfo),
    Error(String),
}

/// "Vào nhóm bằng link": dán link → xem trước → tham gia.
#[component]
pub fn JoinGroupDialog(link: String) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut dialog = ui.dialog;
    let mut input = use_signal(|| link.clone());
    let mut state = use_signal(|| LinkState::Idle);
    let mut joining = use_signal(|| false);
    let mut waiting = use_signal(|| false);

    let lookup = {
        let backend = backend.clone();
        move || {
            let l = input.peek().trim().to_string();
            if l.is_empty() || *state.peek() == LinkState::Loading {
                return;
            }
            let url = if l.contains("://") {
                l
            } else {
                format!("https://{l}")
            };
            if !is_group_link(&url) {
                state.set(LinkState::Error(
                    "Link mời vào nhóm có dạng https://zalo.me/g/…".into(),
                ));
                return;
            }
            state.set(LinkState::Loading);
            waiting.set(false);
            let backend = backend.clone();
            spawn(async move {
                let res = backend.group_link_info(&url).await;
                state.set(match res {
                    Ok(info) => LinkState::Found(info),
                    Err(e) => LinkState::Error(e),
                });
            });
        }
    };
    // Mở từ một link trong tin nhắn → xem trước ngay.
    use_hook({
        let mut lookup = lookup.clone();
        move || {
            if !link.trim().is_empty() {
                lookup();
            }
        }
    });
    let mut lookup_key = lookup.clone();
    let mut lookup_click = lookup;

    let join = {
        let backend = backend.clone();
        move |info: GroupLinkInfo| {
            if *joining.peek() {
                return;
            }
            joining.set(true);
            let backend = backend.clone();
            let l = input.peek().trim().to_string();
            let url = if l.contains("://") {
                l
            } else {
                format!("https://{l}")
            };
            spawn(async move {
                let res = backend.join_group_link(&url).await;
                joining.set(false);
                match res {
                    Ok(true) => {
                        ui.refresh_conversations();
                        ui.notice(format!("Đã vào nhóm “{}”", info.name));
                        dialog.set(None);
                        ui.chat_with(&backend, &info.group_id, ThreadKind::Group);
                    }
                    Ok(false) => {
                        waiting.set(true);
                        ui.notice("Đã gửi yêu cầu tham gia — chờ trưởng/phó nhóm duyệt");
                    }
                    Err(e) => ui.toast(format!("Không vào được nhóm: {e}")),
                }
            });
        }
    };
    let open_group = {
        let backend = backend.clone();
        move |gid: String| {
            dialog.set(None);
            ui.chat_with(&backend, &gid, ThreadKind::Group);
        }
    };

    rsx! {
        Modal { title: "Vào nhóm bằng link", width: 420, on_close: move |_| dialog.set(None),
            div { class: "px-4 pt-4 pb-3", "data-testid": "join-group",
                div { class: "flex h-10 items-center gap-2 rounded-md border border-line px-3 focus-within:border-primary",
                    Icon { name: I::Link, size: 16, class: "text-gray-500" }
                    input {
                        class: "w-full bg-transparent text-[14.5px] text-gray-900 outline-none placeholder:text-gray-400",
                        placeholder: "Dán link nhóm, vd https://zalo.me/g/…",
                        autofocus: true,
                        value: "{input}",
                        oninput: move |e| {
                            input.set(e.value());
                            if !matches!(*state.peek(), LinkState::Idle | LinkState::Loading) {
                                state.set(LinkState::Idle);
                            }
                        },
                        onkeydown: move |e| {
                            if e.key() == Key::Enter {
                                e.prevent_default();
                                lookup_key();
                            }
                        },
                    }
                }
            }
            div { class: "min-h-[170px] px-4 pb-2",
                match state() {
                    LinkState::Idle => rsx! {
                        div { class: "flex flex-col items-center gap-2 px-6 py-8 text-center text-[13px] text-gray-500",
                            Icon { name: I::Users, size: 36, class: "text-gray-300" }
                            "Dán link mời mà bạn nhận được để xem nhóm trước khi tham gia"
                        }
                    },
                    LinkState::Loading => rsx! {
                        div { class: "flex items-center justify-center gap-2 py-12 text-[13px] text-gray-500",
                            Icon { name: I::Spinner, size: 18, class: "text-primary" }
                            "Đang xem nhóm…"
                        }
                    },
                    LinkState::Error(e) => rsx! {
                        div { class: "flex flex-col items-center gap-2 px-6 py-8 text-center",
                            Icon { name: I::Alert, size: 32, class: "text-red-500" }
                            div { class: "text-[13px] text-gray-600", "{e}" }
                        }
                    },
                    LinkState::Found(info) => {
                        let mut join = join.clone();
                        let mut open_group = open_group.clone();
                        let (i1, gid) = (info.clone(), info.group_id.clone());
                        rsx! {
                            div { class: "overflow-hidden rounded-lg border border-line", "data-link-group": "{info.group_id}",
                                div { class: "h-14 bg-gradient-to-r from-[#0068ff] to-[#5aa2ff] dark:from-[#123a73] dark:to-[#1d4f99]" }
                                div { class: "-mt-8 flex flex-col items-center px-4 pb-4",
                                    div { class: "rounded-full ring-4 ring-surface",
                                        Avatar { name: info.name.clone(), url: info.avatar_url.clone(), size: 64, group: true }
                                    }
                                    div { class: "mt-2 text-center text-[17px] font-semibold text-gray-900", "{info.name}" }
                                    div { class: "flex items-center gap-1 text-[13px] text-gray-500",
                                        Icon { name: I::Users, size: 14 }
                                        "{info.member_count} thành viên"
                                    }
                                    if info.already_member {
                                        div { class: "mt-2 flex items-center gap-1 rounded-full bg-primary-soft px-2.5 py-0.5 text-[12px] font-medium text-primary",
                                            Icon { name: I::UserCheck, size: 13 }
                                            "Bạn đã ở trong nhóm này"
                                        }
                                    } else if waiting() {
                                        div { class: "mt-2 flex items-center gap-1 rounded-full bg-gray-100 px-2.5 py-0.5 text-[12px] font-medium text-gray-600",
                                            Icon { name: I::Clock, size: 13 }
                                            "Đã gửi yêu cầu, đang chờ duyệt"
                                        }
                                    } else if info.needs_approval {
                                        div { class: "mt-2 flex items-center gap-1 rounded-full bg-amber-50 px-2.5 py-0.5 text-[12px] font-medium text-amber-800",
                                            Icon { name: I::ShieldCheck, size: 13 }
                                            "Cần trưởng/phó nhóm duyệt khi tham gia"
                                        }
                                    }
                                    div { class: "mt-3 flex w-full gap-2",
                                        if info.already_member {
                                            button { class: "{BTN_PRIMARY} flex-1", onclick: move |_| open_group(gid.clone()),
                                                Icon { name: I::Chat, size: 16 }
                                                "Mở nhóm"
                                            }
                                        } else if !waiting() {
                                            button { class: "{BTN_PRIMARY} flex-1", disabled: joining(), onclick: move |_| join(i1.clone()),
                                                if joining() {
                                                    Icon { name: I::Spinner, size: 16 }
                                                }
                                                if info.needs_approval { "Gửi yêu cầu tham gia" } else { "Tham gia nhóm" }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            div { class: "flex justify-end gap-2 border-t border-line px-4 py-3",
                button { class: BTN_SECONDARY, onclick: move |_| dialog.set(None), "Đóng" }
                button {
                    class: BTN_PRIMARY,
                    disabled: input().trim().is_empty() || state() == LinkState::Loading,
                    onclick: move |_| lookup_click(),
                    Icon { name: I::Search, size: 16 }
                    "Xem nhóm"
                }
            }
        }
    }
}
