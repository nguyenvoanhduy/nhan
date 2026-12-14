//! Quản trị nhóm trong panel thông tin: vai trò (trưởng / phó nhóm), thao tác với thành viên theo
//! quyền, "Quản lý nhóm" (cài đặt quyền, duyệt thành viên, link mời), ảnh nhóm, giải tán nhóm,
//! "Bảng tin nhóm" (tin ghim, ghi chú, bình chọn) và hộp thoại tạo ghi chú.
//!
//! Quyền (giống Zalo): trưởng nhóm làm được mọi việc; phó nhóm đổi cài đặt, duyệt thành viên,
//! xoá thành viên thường; không ai thao tác được với chính mình. Ô/nút không đủ quyền thì ẩn.

use dioxus::prelude::*;
use shared::model::{BoardItem, Group, GroupRole, GroupSettings, User};

use super::avatar::Avatar;
use super::format::list_time;
use super::media::{open_picker, read_avatar, reset_picker};
use super::people::{
    AddMembersDialog, BTN_DANGER, BTN_PRIMARY, BTN_SECONDARY, ConfirmDialog, Modal, sort_people,
};
use super::poll::PollCard;
use super::settings::ToggleRow;
use super::state::{Dialog, use_backend, use_ui};
use crate::backend::SharedBackend;
use crate::icons::{I, Icon};
use crate::util::copy_text;

/// Số thành viên hiện khi thu gọn.
const MEMBERS_COLLAPSED: usize = 6;
/// Số mục bảng tin hiện khi thu gọn.
const BOARD_COLLAPSED: usize = 3;
const NOTE_MAX: usize = 500;
const GROUP_AVATAR_INPUT: &str = "group-avatar-input";

/// Vai trò của mình trong nhóm (không biết nhóm → thành viên thường).
pub fn my_role(backend: &SharedBackend, group_id: &str) -> GroupRole {
    match (backend.group(group_id), backend.own_id()) {
        (Some(g), Some(me)) => g.role_of(&me),
        _ => GroupRole::Member,
    }
}

/// Nhãn vai trò hiển thị ("Trưởng nhóm" / "Phó nhóm"); thành viên thường không có nhãn.
pub fn role_label(role: GroupRole) -> Option<&'static str> {
    match role {
        GroupRole::Owner => Some("Trưởng nhóm"),
        GroupRole::Deputy => Some("Phó nhóm"),
        GroupRole::Member => None,
    }
}

/// Quyền của mình trong một nhóm (vai trò + cài đặt; cài đặt chưa biết → mặc định).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Perms {
    pub role: GroupRole,
    pub settings: GroupSettings,
}

impl Perms {
    pub fn of(backend: &SharedBackend, group: &Group) -> Self {
        let role = backend
            .own_id()
            .map_or(GroupRole::Member, |me| group.role_of(&me));
        Self {
            role,
            settings: group.settings.unwrap_or_default(),
        }
    }
    pub fn load(backend: &SharedBackend, group_id: &str) -> Self {
        match backend.group(group_id) {
            Some(g) => Self::of(backend, &g),
            None => Self {
                role: GroupRole::Member,
                settings: GroupSettings::default(),
            },
        }
    }
    pub fn admin(self) -> bool {
        self.role != GroupRole::Member
    }
    /// Đổi tên / ảnh nhóm.
    pub fn can_rename(self) -> bool {
        self.admin() || !self.settings.lock_rename
    }
    pub fn can_create_note(self) -> bool {
        self.admin() || !self.settings.lock_create_note
    }
    pub fn can_create_poll(self) -> bool {
        self.admin() || !self.settings.lock_create_poll
    }
    pub fn can_pin(self) -> bool {
        self.admin() || !self.settings.admin_only_pin
    }
    pub fn can_send(self) -> bool {
        self.admin() || !self.settings.lock_send_msg
    }
    pub fn can_view_members(self) -> bool {
        self.admin() || !self.settings.lock_view_members
    }
}

/// Thao tác với một thành viên.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MemberAction {
    AddDeputy,
    RemoveDeputy,
    TransferOwner,
    Remove,
}

impl MemberAction {
    fn label(self) -> &'static str {
        match self {
            MemberAction::AddDeputy => "Bổ nhiệm phó nhóm",
            MemberAction::RemoveDeputy => "Bỏ quyền phó nhóm",
            MemberAction::TransferOwner => "Chuyển quyền trưởng nhóm",
            MemberAction::Remove => "Xoá khỏi nhóm",
        }
    }
    fn icon(self) -> I {
        match self {
            MemberAction::AddDeputy => I::ShieldCheck,
            MemberAction::RemoveDeputy => I::UserX,
            MemberAction::TransferOwner => I::Crown,
            MemberAction::Remove => I::UserMinus,
        }
    }
}

/// Thao tác mình (`me`) được làm với `target`: trưởng nhóm → bổ nhiệm / bỏ phó nhóm, chuyển
/// quyền, xoá; phó nhóm → chỉ xoá thành viên thường; không ai thao tác với chính mình.
pub fn member_actions(me: GroupRole, target: GroupRole, is_self: bool) -> Vec<MemberAction> {
    if is_self {
        return Vec::new();
    }
    match (me, target) {
        (GroupRole::Owner, GroupRole::Deputy) => vec![
            MemberAction::RemoveDeputy,
            MemberAction::TransferOwner,
            MemberAction::Remove,
        ],
        (GroupRole::Owner, GroupRole::Member) => vec![
            MemberAction::AddDeputy,
            MemberAction::TransferOwner,
            MemberAction::Remove,
        ],
        (GroupRole::Deputy, GroupRole::Member) => vec![MemberAction::Remove],
        _ => Vec::new(),
    }
}

/// Nhãn vai trò nhỏ cạnh tên.
#[component]
pub fn RoleBadge(role: GroupRole) -> Element {
    let Some(label) = role_label(role) else {
        return rsx! {};
    };
    let (icon, class) = match role {
        GroupRole::Owner => (
            I::Crown,
            "bg-amber-100 text-amber-800 dark:bg-amber-50 dark:text-amber-800",
        ),
        _ => (I::ShieldCheck, "bg-primary-soft text-primary"),
    };
    rsx! {
        span { class: "flex shrink-0 items-center gap-0.5 rounded px-1.5 text-[11px] font-medium leading-[18px] {class}",
            Icon { name: icon, size: 11, stroke: 2.5 }
            "{label}"
        }
    }
}

// ------------------------------------------------------------------ ảnh nhóm

/// Ảnh nhóm ở đầu panel; ai đủ quyền thì có nút máy ảnh để đổi (ảnh JPEG/PNG).
#[component]
pub fn GroupAvatar(group_id: String, name: String, url: Option<String>, editable: bool) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut busy = use_signal(|| false);
    let on_pick = move |e: FormEvent| {
        let files = e.files();
        let (backend, gid) = (backend.clone(), group_id.clone());
        spawn(async move {
            reset_picker(GROUP_AVATAR_INPUT);
            let image = match read_avatar(files).await {
                Ok(img) => img,
                Err(e) => {
                    ui.toast(e);
                    return;
                }
            };
            busy.set(true);
            let res = backend.change_group_avatar(&gid, image).await;
            busy.set(false);
            match res {
                Ok(()) => ui.notice("Đã đổi ảnh nhóm"),
                Err(e) => ui.toast(format!("Không đổi được ảnh nhóm: {e}")),
            }
        });
    };
    rsx! {
        div { class: "relative",
            Avatar { name: name.clone(), url, size: 64, group: true }
            if editable {
                button {
                    class: "absolute -bottom-1 -left-1 flex h-7 w-7 items-center justify-center rounded-full border-2 border-surface bg-gray-100 text-gray-700 hover:bg-gray-200",
                    title: "Đổi ảnh nhóm",
                    disabled: busy(),
                    onclick: move |_| open_picker(GROUP_AVATAR_INPUT),
                    Icon { name: if busy() { I::Spinner } else { I::Camera }, size: 14 }
                }
                input {
                    id: GROUP_AVATAR_INPUT,
                    r#type: "file",
                    class: "hidden",
                    accept: "image/jpeg,image/png",
                    onchange: on_pick,
                }
            }
        }
    }
}

// ------------------------------------------------------------------ thành viên

/// Danh sách thành viên nhóm: vai trò, bấm để xem trang cá nhân, menu thao tác theo quyền.
#[component]
pub fn GroupMembers(group: Group) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut expanded = use_signal(|| false);
    let mut adding = use_signal(|| false);
    // Menu "..." đang mở (id thành viên) và thao tác chờ xác nhận.
    let mut menu = use_signal(|| None::<String>);
    let mut pending = use_signal(|| None::<(MemberAction, String, String)>);
    let mut busy = use_signal(|| false);
    let own = backend.own_id();
    let perms = Perms::of(&backend, &group);

    // Mình đứng đầu, rồi trưởng nhóm, phó nhóm, rồi A–Z.
    let mut people: Vec<User> = group
        .member_ids
        .iter()
        .map(|uid| {
            backend.user(uid).unwrap_or_else(|| User {
                id: uid.clone(),
                display_name: uid.clone(),
                avatar_url: None,
                phone: None,
                is_friend: false,
            })
        })
        .collect();
    sort_people(&mut people);
    people.sort_by_key(|u| {
        let rank = match group.role_of(&u.id) {
            GroupRole::Owner => 0,
            GroupRole::Deputy => 1,
            GroupRole::Member => 2,
        };
        (own.as_deref() != Some(u.id.as_str()), rank)
    });
    let total = people.len();
    let shown: Vec<_> = people
        .into_iter()
        .take(if expanded() {
            usize::MAX
        } else {
            MEMBERS_COLLAPSED
        })
        .collect();

    let run = {
        let (backend, gid) = (backend.clone(), group.id.clone());
        move |action: MemberAction, uid: String, name: String| {
            busy.set(true);
            let (backend, gid) = (backend.clone(), gid.clone());
            spawn(async move {
                let res = match action {
                    MemberAction::AddDeputy => backend.set_group_deputy(&gid, &uid, true).await,
                    MemberAction::RemoveDeputy => backend.set_group_deputy(&gid, &uid, false).await,
                    MemberAction::TransferOwner => backend.transfer_group_owner(&gid, &uid).await,
                    MemberAction::Remove => backend.remove_group_member(&gid, &uid).await,
                };
                busy.set(false);
                pending.set(None);
                match (res, action) {
                    (Ok(()), MemberAction::AddDeputy) => {
                        ui.notice(format!("Đã bổ nhiệm {name} làm phó nhóm"))
                    }
                    (Ok(()), MemberAction::RemoveDeputy) => {
                        ui.notice(format!("Đã bỏ quyền phó nhóm của {name}"))
                    }
                    (Ok(()), MemberAction::TransferOwner) => {
                        ui.notice(format!("{name} đã trở thành trưởng nhóm"))
                    }
                    (Ok(()), MemberAction::Remove) => ui.notice(format!("Đã xoá {name} khỏi nhóm")),
                    (Err(e), _) => ui.toast(format!("Không thực hiện được: {e}")),
                }
            });
        }
    };
    let run_confirm = run.clone();

    if !perms.can_view_members() {
        return rsx! {
            div { class: "border-b-[6px] border-gray-100 px-4 py-3",
                div { class: "text-[14px] font-semibold text-gray-800",
                    "Thành viên"
                    span { class: "ml-1 font-normal text-gray-400", "({group.member_count})" }
                }
                div { class: "mt-1 flex items-center gap-1.5 text-[13px] text-gray-500",
                    Icon { name: I::Lock, size: 13 }
                    "Chỉ trưởng/phó nhóm xem được danh sách thành viên"
                }
            }
        };
    }

    rsx! {
        div { class: "border-b-[6px] border-gray-100 px-4 py-3",
            div { class: "mb-1 flex items-center justify-between",
                div { class: "text-[14px] font-semibold text-gray-800",
                    "Thành viên"
                    span { class: "ml-1 font-normal text-gray-400", "({group.member_count})" }
                }
                if total > MEMBERS_COLLAPSED {
                    button {
                        class: "flex items-center gap-0.5 rounded px-1.5 py-0.5 text-[12.5px] font-medium text-primary hover:bg-primary-soft",
                        onclick: move |_| expanded.toggle(),
                        if expanded() { "Thu gọn" } else { "Xem tất cả" }
                        Icon { name: I::ChevronDown, size: 14, class: if expanded() { "rotate-180" } else { "" } }
                    }
                }
            }
            button {
                class: "-mx-1.5 flex w-[calc(100%+12px)] items-center gap-2.5 rounded-md px-1.5 py-1.5 text-left text-[14px] font-medium text-gray-800 hover:bg-gray-100",
                onclick: move |_| adding.set(true),
                span { class: "flex h-8 w-8 items-center justify-center rounded-full bg-gray-100 text-gray-700",
                    Icon { name: I::UserPlus, size: 16 }
                }
                "Thêm thành viên"
            }
            for u in shown {
                {
                    let me = own.as_deref() == Some(u.id.as_str());
                    let role = group.role_of(&u.id);
                    let actions = member_actions(perms.role, role, me);
                    let menu_open = menu().as_deref() == Some(u.id.as_str());
                    let (uid, uid_menu, name) = (u.id.clone(), u.id.clone(), u.display_name.clone());
                    let run = run.clone();
                    rsx! {
                        div { key: "{u.id}", class: "group/member relative -mx-1.5 flex items-center gap-2.5 rounded-md px-1.5 py-1.5 hover:bg-gray-50",
                            button {
                                class: "flex min-w-0 flex-1 items-center gap-2.5 text-left",
                                title: "Xem trang cá nhân",
                                onclick: move |_| ui.open_profile(&uid),
                                Avatar { name: u.display_name.clone(), url: u.avatar_url.clone(), size: 32 }
                                span { class: "min-w-0 flex-1 truncate text-[14px]",
                                    "{u.display_name}"
                                    if me {
                                        span { class: "ml-1 text-gray-400", "(Bạn)" }
                                    }
                                }
                            }
                            RoleBadge { role }
                            if !actions.is_empty() {
                                button {
                                    class: "hidden shrink-0 rounded-md p-1 text-gray-500 group-hover/member:block hover:bg-gray-200",
                                    class: if menu_open { "!block bg-gray-200" },
                                    title: "Thao tác với thành viên",
                                    onclick: move |_| {
                                        let open_now = menu.peek().as_deref() == Some(uid_menu.as_str());
                                        menu.set(if open_now { None } else { Some(uid_menu.clone()) });
                                    },
                                    Icon { name: I::More, size: 16 }
                                }
                            }
                            if menu_open {
                                div { class: "fixed inset-0 z-30", onclick: move |_| menu.set(None) }
                                div { class: "absolute top-full right-1 z-40 w-56 overflow-hidden rounded-lg border border-line bg-surface py-1 shadow-xl",
                                    role: "menu",
                                    for a in actions {
                                        {
                                            let (uid, name) = (u.id.clone(), name.clone());
                                            let mut run = run.clone();
                                            let danger = matches!(a, MemberAction::Remove);
                                            rsx! {
                                                button {
                                                    key: "{a:?}",
                                                    class: "flex w-full items-center gap-2.5 px-3 py-2 text-left text-[14px]",
                                                    class: if danger { "text-red-600 hover:bg-red-50" } else { "text-gray-800 hover:bg-gray-100" },
                                                    role: "menuitem",
                                                    onclick: move |_| {
                                                        menu.set(None);
                                                        match a {
                                                            // Thao tác lớn → hỏi lại trước.
                                                            MemberAction::TransferOwner | MemberAction::Remove => {
                                                                pending.set(Some((a, uid.clone(), name.clone())));
                                                            }
                                                            _ => run(a, uid.clone(), name.clone()),
                                                        }
                                                    },
                                                    Icon { name: a.icon(), size: 16 }
                                                    "{a.label()}"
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
        if adding() {
            AddMembersDialog { group_id: group.id.clone(), open: adding }
        }
        if let Some((action, uid, name)) = pending() {
            {
                let (title, message, label) = match action {
                    MemberAction::TransferOwner => (
                        "Chuyển quyền trưởng nhóm",
                        format!("Chuyển quyền trưởng nhóm “{}” cho {name}? Bạn sẽ trở thành thành viên thường và không tự lấy lại quyền được.", group.name),
                        "Chuyển quyền",
                    ),
                    _ => (
                        "Xoá thành viên",
                        format!("Xoá {name} khỏi nhóm “{}”? Người này sẽ không xem được tin nhắn mới của nhóm nữa.", group.name),
                        "Xoá khỏi nhóm",
                    ),
                };
                let mut run = run_confirm.clone();
                rsx! {
                    ConfirmDialog {
                        title: title.to_string(),
                        message,
                        confirm_label: label.to_string(),
                        danger: true,
                        busy: busy(),
                        on_confirm: move |_| run(action, uid.clone(), name.clone()),
                        on_cancel: move |_| pending.set(None),
                    }
                }
            }
        }
    }
}

// ------------------------------------------------------------------ quản lý nhóm

/// (cờ, nhãn, mô tả) của các cài đặt nhóm.
fn setting_rows(s: &GroupSettings) -> [(usize, bool, &'static str, &'static str); 9] {
    [
        (
            0,
            s.lock_rename,
            "Chỉ trưởng/phó nhóm đổi tên & ảnh nhóm",
            "Thành viên thường không đổi được tên và ảnh đại diện của nhóm",
        ),
        (
            1,
            s.admin_only_pin,
            "Chỉ trưởng/phó nhóm ghim tin, ghi chú",
            "Thành viên thường không ghim được tin nhắn và ghi chú lên đầu hội thoại",
        ),
        (
            2,
            s.lock_create_note,
            "Chặn thành viên tạo ghi chú, nhắc hẹn",
            "Chỉ trưởng/phó nhóm được tạo ghi chú và nhắc hẹn",
        ),
        (
            3,
            s.lock_create_poll,
            "Chặn thành viên tạo bình chọn",
            "Chỉ trưởng/phó nhóm được tạo bình chọn",
        ),
        (
            4,
            s.lock_send_msg,
            "Chỉ trưởng/phó nhóm gửi tin nhắn",
            "Thành viên thường chỉ xem, không gửi tin được",
        ),
        (
            5,
            s.lock_view_members,
            "Ẩn danh sách thành viên",
            "Thành viên thường không xem được danh sách thành viên",
        ),
        (
            6,
            s.join_approval,
            "Duyệt thành viên mới",
            "Người vào nhóm (qua link hoặc được mời) phải chờ trưởng/phó nhóm duyệt",
        ),
        (
            7,
            s.new_members_see_history,
            "Thành viên mới xem được tin nhắn cũ",
            "Người mới vào nhóm đọc được các tin nhắn trước đó",
        ),
        (
            8,
            s.sign_admin_msg,
            "Đánh dấu tin nhắn của trưởng/phó nhóm",
            "Hiện nhãn vai trò cạnh tin nhắn của trưởng/phó nhóm",
        ),
    ]
}

fn with_flag(mut s: GroupSettings, i: usize, on: bool) -> GroupSettings {
    match i {
        0 => s.lock_rename = on,
        1 => s.admin_only_pin = on,
        2 => s.lock_create_note = on,
        3 => s.lock_create_poll = on,
        4 => s.lock_send_msg = on,
        5 => s.lock_view_members = on,
        6 => s.join_approval = on,
        7 => s.new_members_see_history = on,
        _ => s.sign_admin_msg = on,
    }
    s
}

/// "Quản lý nhóm" (chỉ trưởng / phó nhóm): cài đặt quyền, duyệt thành viên, link mời.
#[component]
pub fn GroupManage(group: Group) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut open = use_signal(|| false);
    let settings = group.settings.unwrap_or_default();
    // Cài đặt đang gửi (hiện ngay, đọc lại từ backend khi xong).
    let mut draft = use_signal(|| None::<GroupSettings>);
    let shown = draft().unwrap_or(settings);
    let gid = group.id.clone();

    let set = {
        let (backend, gid) = (backend.clone(), gid.clone());
        move |next: GroupSettings| {
            draft.set(Some(next));
            let (backend, gid) = (backend.clone(), gid.clone());
            spawn(async move {
                let res = backend.update_group_settings(&gid, next).await;
                draft.set(None);
                match res {
                    Ok(()) => ui.notice("Đã lưu cài đặt nhóm"),
                    Err(e) => ui.toast(format!("Không lưu được cài đặt: {e}")),
                }
            });
        }
    };

    rsx! {
        div { class: "border-b-[6px] border-gray-100 px-4 py-3",
            button {
                class: "-mx-1.5 flex w-[calc(100%+12px)] items-center gap-2.5 rounded-md px-1.5 py-1 text-left text-[14px] font-semibold text-gray-800 hover:bg-gray-100",
                aria_expanded: open(),
                onclick: move |_| open.toggle(),
                Icon { name: I::Sliders, size: 18, class: "text-gray-600" }
                span { class: "flex-1", "Quản lý nhóm" }
                Icon { name: I::ChevronDown, size: 16, class: if open() { "rotate-180 text-gray-500" } else { "text-gray-500" } }
            }
            if open() {
                div { class: "mt-2 text-[12.5px] font-semibold uppercase tracking-wide text-gray-500", "Cài đặt quyền" }
                div { "data-group-settings": "{gid}",
                    for (i, on, title, desc) in setting_rows(&shown) {
                        {
                            let mut set = set.clone();
                            rsx! {
                                ToggleRow {
                                    key: "{i}",
                                    title: title.to_string(),
                                    desc: desc.to_string(),
                                    on,
                                    disabled: draft().is_some(),
                                    onchange: move |v| set(with_flag(shown, i, v)),
                                }
                            }
                        }
                    }
                }
                if shown.join_approval {
                    PendingMembers { group_id: gid.clone() }
                }
                InviteLink { group_id: gid.clone() }
            }
        }
    }
}

/// Người chờ duyệt vào nhóm: duyệt / từ chối từng người hoặc duyệt tất cả.
#[component]
fn PendingMembers(group_id: String) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut list = use_signal(|| None::<Result<Vec<User>, String>>);
    let mut busy = use_signal(|| false);
    use_effect({
        let (backend, gid) = (backend.clone(), group_id.clone());
        move || {
            let _ = (ui.group_rev)();
            let (backend, gid) = (backend.clone(), gid.clone());
            spawn(async move {
                list.set(Some(backend.pending_members(&gid).await));
            });
        }
    });
    let review = {
        let (backend, gid) = (backend.clone(), group_id.clone());
        move |ids: Vec<String>, approve: bool| {
            if *busy.peek() || ids.is_empty() {
                return;
            }
            busy.set(true);
            let (backend, gid) = (backend.clone(), gid.clone());
            spawn(async move {
                let n = ids.len();
                let res = backend.review_pending_members(&gid, ids, approve).await;
                busy.set(false);
                match res {
                    Ok(()) if approve => ui.notice(format!("Đã duyệt {n} người vào nhóm")),
                    Ok(()) => ui.notice(format!("Đã từ chối {n} người")),
                    Err(e) => ui.toast(format!("Không duyệt được: {e}")),
                }
            });
        }
    };
    let users = match list() {
        None => {
            return rsx! {
                div { class: "mt-3 flex items-center gap-2 text-[13px] text-gray-500",
                    Icon { name: I::Spinner, size: 14 }
                    "Đang tải danh sách chờ duyệt…"
                }
            };
        }
        Some(Err(e)) => {
            return rsx! {
                div { class: "mt-3 text-[13px] text-gray-500", "Không tải được danh sách chờ duyệt: {e}" }
            };
        }
        Some(Ok(v)) => v,
    };
    let all: Vec<String> = users.iter().map(|u| u.id.clone()).collect();
    let mut review_all = review.clone();
    rsx! {
        div { class: "mt-3 flex items-center justify-between",
            div { class: "text-[12.5px] font-semibold uppercase tracking-wide text-gray-500",
                "Chờ duyệt ({users.len()})"
            }
            if users.len() > 1 {
                button {
                    class: "rounded px-1.5 py-0.5 text-[12.5px] font-medium text-primary hover:bg-primary-soft",
                    disabled: busy(),
                    onclick: move |_| review_all(all.clone(), true),
                    "Duyệt tất cả"
                }
            }
        }
        if users.is_empty() {
            div { class: "mt-1 text-[13px] text-gray-500", "Không có ai đang chờ duyệt" }
        }
        for u in users {
            {
                let (a, r) = (u.id.clone(), u.id.clone());
                let mut approve = review.clone();
                let mut reject = review.clone();
                let pid = u.id.clone();
                rsx! {
                    div { key: "{u.id}", class: "-mx-1.5 mt-1 flex items-center gap-2.5 rounded-md px-1.5 py-1 hover:bg-gray-50",
                        button {
                            class: "flex min-w-0 flex-1 items-center gap-2.5 text-left",
                            title: "Xem trang cá nhân",
                            onclick: move |_| ui.open_profile(&pid),
                            Avatar { name: u.display_name.clone(), url: u.avatar_url.clone(), size: 32 }
                            span { class: "min-w-0 flex-1 truncate text-[14px] text-gray-900", "{u.display_name}" }
                        }
                        button {
                            class: "rounded-md bg-gray-100 px-2 py-1 text-[12.5px] font-medium text-gray-700 hover:bg-gray-200",
                            disabled: busy(),
                            onclick: move |_| reject(vec![r.clone()], false),
                            "Từ chối"
                        }
                        button {
                            class: "rounded-md bg-primary px-2 py-1 text-[12.5px] font-semibold text-white hover:bg-primary-dark",
                            disabled: busy(),
                            onclick: move |_| approve(vec![a.clone()], true),
                            "Duyệt"
                        }
                    }
                }
            }
        }
    }
}

/// Link tham gia nhóm: sao chép, bật (tạo link mới) / tắt.
#[component]
fn InviteLink(group_id: String) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut link = use_signal(|| None::<Result<Option<String>, String>>);
    let mut busy = use_signal(|| false);
    use_effect({
        let (backend, gid) = (backend.clone(), group_id.clone());
        move || {
            let _ = (ui.group_rev)();
            let (backend, gid) = (backend.clone(), gid.clone());
            spawn(async move {
                link.set(Some(backend.group_link(&gid).await));
            });
        }
    });
    let toggle = {
        let (backend, gid) = (backend.clone(), group_id.clone());
        move |enable: bool| {
            busy.set(true);
            let (backend, gid) = (backend.clone(), gid.clone());
            spawn(async move {
                let res = backend.set_group_link(&gid, enable).await;
                busy.set(false);
                match res {
                    Ok(l) => {
                        link.set(Some(Ok(l)));
                        ui.notice(if enable {
                            "Đã bật link tham gia nhóm"
                        } else {
                            "Đã tắt link tham gia nhóm"
                        });
                    }
                    Err(e) => ui.toast(format!("Không đổi được link: {e}")),
                }
            });
        }
    };
    let current = match link() {
        Some(Ok(l)) => l,
        Some(Err(e)) => {
            return rsx! {
                div { class: "mt-3 text-[13px] text-gray-500", "Không tải được link tham gia nhóm: {e}" }
            };
        }
        None => None,
    };
    let enabled = current.is_some();
    let toggle_sw = toggle.clone();
    let mut toggle_new = toggle.clone();
    rsx! {
        div { class: "mt-3",
            ToggleRow {
                title: "Link tham gia nhóm",
                desc: "Ai có link đều xin vào nhóm được (cần duyệt nếu bật “Duyệt thành viên mới”)",
                on: enabled,
                disabled: busy() || link().is_none(),
                onchange: toggle_sw,
            }
            if let Some(l) = current {
                div { class: "flex items-center gap-1.5 rounded-md bg-gray-100 py-1 pr-1 pl-2.5",
                    Icon { name: I::Link, size: 14, class: "shrink-0 text-gray-500" }
                    span { class: "min-w-0 flex-1 truncate text-[13px] text-primary", "data-invite-link": "1", "{l}" }
                    button {
                        class: "flex items-center gap-1 rounded px-1.5 py-1 text-[12.5px] font-medium text-gray-700 hover:bg-gray-200",
                        title: "Sao chép link",
                        onclick: move |_| {
                            copy_text(&l);
                            ui.notice("Đã sao chép link tham gia nhóm");
                        },
                        Icon { name: I::Copy, size: 14 }
                        "Sao chép"
                    }
                    button {
                        class: "rounded p-1 text-gray-600 hover:bg-gray-200",
                        title: "Tạo link mới (link cũ hết hiệu lực)",
                        disabled: busy(),
                        onclick: move |_| toggle_new(true),
                        Icon { name: I::Refresh, size: 14 }
                    }
                }
            }
        }
    }
}

/// "Giải tán nhóm" (chỉ trưởng nhóm): phải gõ lại tên nhóm để xác nhận.
#[component]
pub fn DisperseGroup(id: String, name: String) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut open = use_signal(|| false);
    let mut typed = use_signal(String::new);
    let mut busy = use_signal(|| false);
    let matches = typed().trim() == name.trim();
    let disperse = {
        let (backend, id) = (backend.clone(), id.clone());
        move |_: MouseEvent| {
            if *busy.peek() {
                return;
            }
            busy.set(true);
            let (backend, id) = (backend.clone(), id.clone());
            // Scope của App: panel này biến mất khi nhóm bị giải tán.
            ui.spawn_app(async move {
                let res = backend.disperse_group(&id).await;
                if let Ok(mut b) = busy.try_write() {
                    *b = false;
                }
                match res {
                    Ok(()) => {
                        if let Ok(mut o) = open.try_write() {
                            *o = false;
                        }
                        if ui.open.peek().as_ref().is_some_and(|t| t.id == id) {
                            ui.open_thread(&backend, None);
                        }
                        ui.refresh_conversations();
                        ui.notice("Đã giải tán nhóm");
                    }
                    Err(e) => ui.toast(format!("Không giải tán được nhóm: {e}")),
                }
            });
        }
    };
    rsx! {
        div { class: "px-4 pb-3",
            button {
                class: "-mx-1.5 flex w-[calc(100%+12px)] items-center gap-2.5 rounded-md px-1.5 py-2 text-left text-[14px] font-medium text-red-600 hover:bg-red-50",
                onclick: move |_| {
                    typed.set(String::new());
                    open.set(true);
                },
                Icon { name: I::Trash, size: 18 }
                "Giải tán nhóm"
            }
        }
        if open() {
            Modal { title: "Giải tán nhóm", width: 420, on_close: move |_| if !busy() { open.set(false) },
                div { class: "px-5 pt-4 text-[14px] leading-relaxed text-gray-700",
                    div { class: "mb-3 flex items-start gap-2.5 rounded-md bg-red-50 px-3 py-2.5 text-[13.5px] text-red-700 dark:text-red-300",
                        Icon { name: I::Alert, size: 18, class: "mt-0.5 shrink-0" }
                        "Mọi thành viên sẽ bị xoá khỏi nhóm và toàn bộ tin nhắn của nhóm không còn truy cập được. Không thể hoàn tác."
                    }
                    "Gõ tên nhóm "
                    span { class: "font-semibold text-gray-900", "“{name}”" }
                    " để xác nhận:"
                    input {
                        class: "mt-2 h-9 w-full rounded-md border border-line bg-surface px-3 text-[14px] text-gray-900 outline-none focus:border-red-500",
                        aria_label: "Tên nhóm cần giải tán",
                        autofocus: true,
                        value: "{typed}",
                        oninput: move |e| typed.set(e.value()),
                    }
                }
                div { class: "flex justify-end gap-2 px-5 pt-4 pb-4",
                    button { class: BTN_SECONDARY, disabled: busy(), onclick: move |_| open.set(false), "Huỷ" }
                    button { class: BTN_DANGER, disabled: !matches || busy(), onclick: disperse,
                        if busy() {
                            Icon { name: I::Spinner, size: 16 }
                        }
                        "Giải tán nhóm"
                    }
                }
            }
        }
    }
}

// ------------------------------------------------------------------ bảng tin

/// "Bảng tin nhóm": tin ghim (bấm → nhảy tới tin), ghi chú, bình chọn; tạo ghi chú / bình chọn
/// (ẩn với thành viên thường nếu nhóm khoá).
#[component]
pub fn GroupBoard(group: Group) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut items = use_signal(|| None::<Result<Vec<BoardItem>, String>>);
    let mut expanded = use_signal(|| false);
    let mut noting = use_signal(|| false);
    let perms = Perms::of(&backend, &group);
    let own = backend.own_id();
    use_effect({
        let (backend, gid) = (backend.clone(), group.id.clone());
        move || {
            let _ = (ui.group_rev)();
            let (backend, gid) = (backend.clone(), gid.clone());
            spawn(async move {
                items.set(Some(backend.group_board(&gid).await));
            });
        }
    });
    let name_of = {
        let backend = backend.clone();
        move |id: &str| -> String {
            if own.as_deref() == Some(id) {
                "Bạn".into()
            } else {
                backend
                    .user(id)
                    .map(|u| u.display_name)
                    .unwrap_or_else(|| id.to_string())
            }
        }
    };
    let list = match items() {
        Some(Ok(v)) => Some(v),
        _ => None,
    };
    let total = list.as_ref().map_or(0, Vec::len);
    let shown: Vec<BoardItem> = list
        .clone()
        .unwrap_or_default()
        .into_iter()
        .take(if expanded() {
            usize::MAX
        } else {
            BOARD_COLLAPSED
        })
        .collect();
    let gid = group.id.clone();
    let mut dialog = ui.dialog;
    let mut jump = ui.jump;
    let action = "flex flex-1 items-center justify-center gap-1.5 rounded-md bg-gray-100 px-2 py-1.5 text-[13px] font-medium text-gray-800 hover:bg-gray-200";

    rsx! {
        div { class: "border-b-[6px] border-gray-100 px-4 py-3", "data-board": "{group.id}",
            div { class: "mb-2 flex items-center justify-between",
                div { class: "flex items-center gap-1.5 text-[14px] font-semibold text-gray-800",
                    Icon { name: I::Board, size: 16, class: "text-gray-600" }
                    "Bảng tin nhóm"
                    if total > 0 {
                        span { class: "font-normal text-gray-400", "({total})" }
                    }
                }
                if total > BOARD_COLLAPSED {
                    button {
                        class: "flex items-center gap-0.5 rounded px-1.5 py-0.5 text-[12.5px] font-medium text-primary hover:bg-primary-soft",
                        onclick: move |_| expanded.toggle(),
                        if expanded() { "Thu gọn" } else { "Xem tất cả" }
                        Icon { name: I::ChevronDown, size: 14, class: if expanded() { "rotate-180" } else { "" } }
                    }
                }
            }
            match items() {
                None => rsx! {
                    div { class: "flex items-center gap-2 text-[13px] text-gray-500",
                        Icon { name: I::Spinner, size: 14 }
                        "Đang tải bảng tin…"
                    }
                },
                Some(Err(e)) => rsx! {
                    div { class: "text-[13px] text-gray-500", "Không tải được bảng tin: {e}" }
                },
                Some(Ok(v)) if v.is_empty() => rsx! {
                    div { class: "text-[13px] text-gray-500", "Chưa có tin ghim, ghi chú hay bình chọn nào" }
                },
                Some(Ok(_)) => rsx! {},
            }
            div { class: "flex flex-col gap-1.5",
                for (i, item) in shown.into_iter().enumerate() {
                    match item {
                        BoardItem::PinnedMessage { message_id, sender_id, preview } => {
                            let who = name_of(&sender_id);
                            rsx! {
                                button {
                                    key: "pin-{message_id}-{i}",
                                    class: "-mx-1.5 flex items-start gap-2.5 rounded-md px-1.5 py-1.5 text-left hover:bg-gray-100",
                                    title: "Xem tin nhắn trong hội thoại",
                                    onclick: move |_| jump.set(Some(message_id.clone())),
                                    span { class: "mt-0.5 flex h-7 w-7 shrink-0 items-center justify-center rounded-full bg-primary-soft text-primary",
                                        Icon { name: I::Pin, size: 14 }
                                    }
                                    span { class: "min-w-0 flex-1",
                                        span { class: "block text-[12px] text-gray-500", "Tin ghim · {who}" }
                                        span { class: "line-clamp-2 block text-[13.5px] text-gray-900", "{preview}" }
                                    }
                                }
                            }
                        }
                        BoardItem::Note { id, title, creator_id, created_at } => {
                            let meta = match (creator_id.as_deref().map(&name_of), created_at) {
                                (Some(c), Some(t)) => format!("Ghi chú · {c} · {}", list_time(t)),
                                (Some(c), None) => format!("Ghi chú · {c}"),
                                (None, Some(t)) => format!("Ghi chú · {}", list_time(t)),
                                (None, None) => "Ghi chú".to_string(),
                            };
                            rsx! {
                                div { key: "note-{id}-{i}", class: "-mx-1.5 flex items-start gap-2.5 rounded-md px-1.5 py-1.5",
                                    span { class: "mt-0.5 flex h-7 w-7 shrink-0 items-center justify-center rounded-full bg-amber-100 text-amber-700 dark:bg-amber-50 dark:text-amber-800",
                                        Icon { name: I::Note, size: 14 }
                                    }
                                    span { class: "min-w-0 flex-1",
                                        span { class: "block text-[12px] text-gray-500", "{meta}" }
                                        span { class: "line-clamp-3 block whitespace-pre-wrap break-words text-[13.5px] text-gray-900", "{title}" }
                                    }
                                }
                            }
                        }
                        BoardItem::Poll { poll_id, question } => rsx! {
                            div { key: "poll-{poll_id}-{i}", class: "rounded-lg border border-line px-3 py-2.5",
                                PollCard { poll_id, question }
                            }
                        },
                    }
                }
            }
            if perms.can_create_note() || perms.can_create_poll() {
                div { class: "mt-2.5 flex gap-2",
                    if perms.can_create_note() {
                        button { class: action, onclick: move |_| noting.set(true),
                            Icon { name: I::Note, size: 15 }
                            "Tạo ghi chú"
                        }
                    }
                    if perms.can_create_poll() {
                        button { class: action, onclick: move |_| dialog.set(Some(Dialog::CreatePoll(gid.clone()))),
                            Icon { name: I::Chart, size: 15 }
                            "Tạo bình chọn"
                        }
                    }
                }
            } else {
                div { class: "mt-2 flex items-center gap-1.5 text-[12.5px] text-gray-500",
                    Icon { name: I::Lock, size: 12 }
                    "Chỉ trưởng/phó nhóm được tạo ghi chú, bình chọn"
                }
            }
        }
        if noting() {
            CreateNoteDialog { group_id: group.id.clone(), can_pin: perms.can_pin(), open: noting }
        }
    }
}

/// "Tạo ghi chú": nội dung + ghim lên đầu hội thoại (nếu được phép).
#[component]
fn CreateNoteDialog(group_id: String, can_pin: bool, open: Signal<bool>) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut open = open;
    let mut text = use_signal(String::new);
    let mut pin = use_signal(|| false);
    let mut busy = use_signal(|| false);
    let n = text().chars().count();
    let create = move |_: MouseEvent| {
        let title = text.peek().trim().to_string();
        if title.is_empty() || *busy.peek() {
            return;
        }
        busy.set(true);
        let (backend, gid) = (backend.clone(), group_id.clone());
        let pinned = *pin.peek() && can_pin;
        spawn(async move {
            let res = backend.create_note(&gid, &title, pinned).await;
            busy.set(false);
            match res {
                Ok(()) => {
                    open.set(false);
                    ui.notice("Đã tạo ghi chú");
                }
                Err(e) => ui.toast(format!("Không tạo được ghi chú: {e}")),
            }
        });
    };
    rsx! {
        Modal { title: "Tạo ghi chú", width: 440, on_close: move |_| if !busy() { open.set(false) },
            div { class: "px-5 pt-4",
                textarea {
                    class: "scroll-thin h-32 w-full resize-none rounded-md border border-line bg-surface px-3 py-2 text-[14px] leading-5 text-gray-900 outline-none placeholder:text-gray-400 focus:border-primary",
                    placeholder: "Nội dung ghi chú (lịch họp, quy định, thông tin chung…)",
                    aria_label: "Nội dung ghi chú",
                    maxlength: "{NOTE_MAX}",
                    autofocus: true,
                    value: "{text}",
                    oninput: move |e| text.set(e.value()),
                }
                div { class: "flex items-center justify-between",
                    label {
                        class: "flex items-center gap-2 py-1.5 text-[14px] text-gray-800",
                        class: if can_pin { "cursor-pointer" } else { "opacity-50" },
                        title: if can_pin { "" } else { "Chỉ trưởng/phó nhóm được ghim trong nhóm này" },
                        input {
                            r#type: "checkbox",
                            class: "h-4 w-4 accent-primary",
                            disabled: !can_pin,
                            checked: pin() && can_pin,
                            onchange: move |e| pin.set(e.checked()),
                        }
                        "Ghim lên đầu hội thoại"
                    }
                    span { class: "text-[11.5px] text-gray-400", "{n}/{NOTE_MAX}" }
                }
            }
            div { class: "flex justify-end gap-2 border-t border-line px-5 py-3",
                button { class: BTN_SECONDARY, disabled: busy(), onclick: move |_| open.set(false), "Huỷ" }
                button { class: BTN_PRIMARY, disabled: text().trim().is_empty() || busy(), onclick: create,
                    if busy() {
                        Icon { name: I::Spinner, size: 16 }
                    }
                    "Tạo ghi chú"
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use GroupRole::{Deputy, Member, Owner};

    #[test]
    fn actions_follow_roles() {
        assert_eq!(
            member_actions(Owner, Member, false),
            [
                MemberAction::AddDeputy,
                MemberAction::TransferOwner,
                MemberAction::Remove
            ]
        );
        assert_eq!(
            member_actions(Owner, Deputy, false),
            [
                MemberAction::RemoveDeputy,
                MemberAction::TransferOwner,
                MemberAction::Remove
            ]
        );
        assert_eq!(
            member_actions(Deputy, Member, false),
            [MemberAction::Remove]
        );
        assert!(member_actions(Deputy, Deputy, false).is_empty());
        assert!(member_actions(Deputy, Owner, false).is_empty());
        assert!(member_actions(Member, Member, false).is_empty());
        // Không ai thao tác với chính mình.
        assert!(member_actions(Owner, Owner, true).is_empty());
    }

    #[test]
    fn settings_rows_roundtrip() {
        let s = GroupSettings::default();
        for (i, on, _, _) in setting_rows(&s) {
            assert!(!on);
            let flipped = with_flag(s, i, true);
            assert!(setting_rows(&flipped)[i].1, "cờ {i}");
            assert_eq!(setting_rows(&flipped).iter().filter(|r| r.1).count(), 1);
        }
    }
}
