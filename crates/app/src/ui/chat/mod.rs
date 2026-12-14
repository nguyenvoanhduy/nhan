//! Khung chat của một hội thoại: header, thanh tin ghim (nhóm), tìm trong hội thoại, danh sách
//! tin (cuộn vô hạn lên trên; ảnh liền nhau gom thành album), ô soạn tin (ghi âm tin thoại),
//! kéo-thả tệp để gửi.

mod attach;
mod bubble;
mod composer;
mod content;
mod format_bar;
mod mention;
mod pinned;
mod search;
mod sticker;
pub mod styles;
mod video;
mod voice;

use dioxus::html::HasFileData;
use dioxus::prelude::*;
use futures_channel::mpsc::UnboundedReceiver;
use futures_util::StreamExt;
use shared::event::AppEvent;
use shared::model::{Content, Message, SendStatus, ThreadKind};

pub use self::attach::ext_color;
use self::attach::{Attachment, DropOverlay};
use self::bubble::{Bubble, Status};
use self::composer::Composer;
pub use self::content::ExtLink;
use self::pinned::PinnedBar;
use self::search::ThreadSearch;
use super::avatar::Avatar;
use super::format::{day_label, same_local_day};
use super::state::{use_backend, use_convs, use_ui};
use crate::backend::{Cursor, SharedBackend};
use crate::icons::{I, Icon};
use crate::util::{js_str, now_ms, sleep, window_focused};

const PAGE: usize = 30;
/// Gom các tin tới liên tiếp rồi mới báo "đã xem" một lần.
const SEEN_DEBOUNCE_MS: u32 = 1000;
/// Cửa sổ không được focus: kiểm tra lại sau mỗi khoảng này.
const SEEN_FOCUS_POLL_MS: u32 = 1500;
pub const SCROLL_ID: &str = "msg-scroll";
/// Sau `dragleave` chừng này mà không có `dragover` thì coi như đã kéo ra ngoài.
const DRAG_LEAVE_MS: u32 = 600;
/// Nhảy tới kết quả tìm kiếm: tải thêm tối đa chừng này trang tin cũ để tìm.
const JUMP_MAX_PAGES: usize = 10;
/// Hai tin liên tiếp cùng người gửi cách nhau quá 5 phút thì tách nhóm.
const GROUP_GAP_SECS: i64 = 5 * 60;
/// Ảnh liền nhau của cùng người gửi cách nhau không quá chừng này thì gom thành album.
const ALBUM_GAP_SECS: i64 = 60;

/// Các tin đang tải của hội thoại mở (context, để trình xem ảnh duyệt trước/sau).
#[derive(Clone, Copy)]
pub struct ThreadMsgs(pub Signal<Vec<Message>>);

/// Chèn hoặc thay tin (khoá theo id), giữ thứ tự thời gian.
fn upsert(list: &mut Vec<Message>, m: Message) {
    if let Some(slot) = list.iter_mut().find(|x| x.id == m.id) {
        *slot = m;
        return;
    }
    let pos = list.partition_point(|x| x.sent_at <= m.sent_at);
    list.insert(pos, m);
}

/// Tin cục bộ `local_id` đã được máy chủ xác nhận: thay tại chỗ (giữ thứ tự khi gửi nhiều tệp
/// cùng lúc — các bản "đang gửi" có thể trùng thời điểm), bỏ bản trùng id mới nếu đã có.
fn confirm(list: &mut Vec<Message>, local_id: &str, m: Message) {
    if m.id != local_id {
        list.retain(|x| x.id != m.id);
    }
    match list.iter_mut().find(|x| x.id == local_id) {
        Some(slot) => *slot = m,
        None => upsert(list, m),
    }
}

/// Đọc lại "cửa sổ" tin đang hiển thị (giữ các tin cục bộ chưa gửi xong).
fn reload(backend: &SharedBackend, thread: &str, msgs: &mut Signal<Vec<Message>>) {
    let n = msgs.peek().len().max(PAGE);
    let Ok(fresh) = backend.messages(thread, None, n) else {
        return;
    };
    let mut list = fresh;
    let local: Vec<Message> = msgs
        .peek()
        .iter()
        .filter(|m| m.status != SendStatus::Sent && !list.iter().any(|x| x.id == m.id))
        .cloned()
        .collect();
    for m in local {
        upsert(&mut list, m);
    }
    msgs.set(list);
}

/// Tin tự huỷ đã hết hạn (ẩn khỏi khung chat).
pub fn expired(m: &Message, now: shared::Timestamp) -> bool {
    m.ttl_ms.is_some_and(|ttl| {
        let ttl = i64::try_from(ttl).unwrap_or(i64::MAX);
        (now - m.sent_at).whole_milliseconds() >= i128::from(ttl)
    })
}

/// Tin mới nhất của người khác (đã gửi xong, chưa thu hồi) — mốc "đã xem".
fn latest_incoming(list: &[Message]) -> Option<String> {
    list.iter()
        .rev()
        .find(|m| !m.is_self && !m.recalled && m.status == SendStatus::Sent)
        .map(|m| m.id.clone())
}

/// Tải thêm một trang tin cũ hơn (đầu danh sách). `false` nếu đã hết.
fn load_page(
    backend: &SharedBackend,
    thread: &str,
    msgs: &mut Signal<Vec<Message>>,
    has_more: &mut Signal<bool>,
) -> bool {
    if !*has_more.peek() {
        return false;
    }
    let Some(first) = msgs.peek().first().cloned() else {
        has_more.set(false);
        return false;
    };
    let older = backend
        .messages(thread, Some(&Cursor::from(&first)), PAGE)
        .unwrap_or_default();
    has_more.set(older.len() >= PAGE);
    if older.is_empty() {
        return false;
    }
    msgs.with_mut(|v| {
        let mut all = older;
        all.append(v);
        *v = all;
    });
    true
}

/// Cuộn tới tin `id` (chờ DOM vẽ xong) và nháy sáng nó.
fn flash_message(id: &str) {
    let el_id = js_str(&format!("msg-{id}"));
    let _ = document::eval(&format!(
        "let n = 0; const go = () => {{ const el = document.getElementById({el_id}); \
           if (!el) {{ if (n++ < 40) setTimeout(go, 50); return; }} \
           el.scrollIntoView({{ block: 'center' }}); \
           el.classList.remove('msg-flash'); void el.offsetWidth; el.classList.add('msg-flash'); \
           setTimeout(() => el.classList.remove('msg-flash'), 2500); }}; go();"
    ));
}

pub fn scroll_to_bottom() {
    // Danh sách dùng flex-col-reverse: scrollTop = 0 là đáy.
    let _ = document::eval(&format!(
        "const el = document.getElementById('{SCROLL_ID}'); if (el) el.scrollTop = 0;"
    ));
}

#[component]
pub fn ChatView(id: String, kind: ThreadKind) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let convs = use_convs();

    let mut msgs = use_signal({
        let (backend, id) = (backend.clone(), id.clone());
        move || backend.messages(&id, None, PAGE).unwrap_or_default()
    });
    use_context_provider(|| ThreadMsgs(msgs));
    let mut has_more = use_signal(|| msgs.peek().len() >= PAGE);
    let reply = use_signal(|| None::<Message>);
    // Tệp chờ gửi (chọn / kéo-thả / dán) và trạng thái đang kéo tệp vào khung chat.
    let attachments = use_signal(Vec::<Attachment>::new);
    let mut dragging = use_signal(|| false);
    // Đang rê tệp trên ô soạn tin (thả → đính kèm) hay trên khung tin nhắn (thả → gửi ngay).
    let mut drag_compose = use_signal(|| false);
    let mut last_drag_over = use_signal(|| 0i64);
    let mut seen = use_signal(|| None::<String>);

    // Báo "đã xem" khi có tin mới tới trong lúc đang mở hội thoại: gom ~1 giây, chỉ gửi khi
    // cửa sổ đang được focus, và chỉ khi mốc tin mới nhất đã đổi (không gửi lặp).
    // (Lúc mở hội thoại có tin chưa đọc thì `Ui::open_thread` đã gọi `mark_seen`.)
    let seen_tx = use_coroutine({
        let (backend, id) = (backend.clone(), id.clone());
        move |mut rx: UnboundedReceiver<()>| {
            let (backend, id) = (backend.clone(), id.clone());
            async move {
                let mut marked = latest_incoming(&msgs.peek());
                while rx.next().await.is_some() {
                    sleep(SEEN_DEBOUNCE_MS).await;
                    while !window_focused().await {
                        sleep(SEEN_FOCUS_POLL_MS).await;
                    }
                    while rx.try_recv().is_ok() {}
                    let latest = latest_incoming(&msgs.peek());
                    if latest.is_none() || latest == marked {
                        continue;
                    }
                    marked = latest;
                    // Lỗi không làm phiền người dùng: chỉ là sự kiện "đã xem".
                    let _ = backend.mark_seen(&id).await;
                }
            }
        }
    });

    // Sự kiện tin nhắn của hội thoại này.
    use_future({
        let (backend, id) = (backend.clone(), id.clone());
        move || {
            let (backend, id) = (backend.clone(), id.clone());
            async move {
                let mut rx = backend.events();
                while let Some(ev) = rx.next().await {
                    match ev {
                        AppEvent::MessageUpserted(m) if m.thread_id == id => {
                            let mine = m.is_self;
                            let incoming = !mine && m.status == SendStatus::Sent;
                            msgs.with_mut(|v| upsert(v, *m));
                            if mine {
                                scroll_to_bottom();
                            }
                            if incoming {
                                seen_tx.send(());
                            }
                        }
                        AppEvent::MessageConfirmed {
                            thread_id,
                            local_id,
                            message,
                        } if thread_id == id => msgs.with_mut(|v| confirm(v, &local_id, *message)),
                        AppEvent::MessageRecalled {
                            thread_id,
                            message_id,
                        } if thread_id == id => msgs.with_mut(|v| {
                            if let Some(m) = v.iter_mut().find(|m| m.id == message_id) {
                                m.recalled = true;
                                m.reactions.clear();
                            }
                        }),
                        AppEvent::MessageDeleted {
                            thread_id,
                            message_id,
                        } if thread_id == id => msgs.with_mut(|v| v.retain(|m| m.id != message_id)),
                        AppEvent::ReactionsChanged {
                            thread_id,
                            message_id,
                        } if thread_id == id => {
                            let shown = msgs.peek().iter().any(|m| m.id == message_id);
                            match backend.message(&message_id) {
                                Some(m) if shown => msgs.with_mut(|v| upsert(v, m)),
                                Some(_) => {} // tin chưa tải (cũ hơn trang đang xem)
                                None => reload(&backend, &id, &mut msgs),
                            }
                        }
                        AppEvent::Seen {
                            thread_id,
                            message_id,
                            ..
                        } if thread_id == id => seen.set(Some(message_id)),
                        _ => {}
                    }
                }
            }
        }
    });

    // Tin tự huỷ: đếm nhịp mỗi giây khi có tin tự huỷ đang hiện → ẩn tin hết hạn.
    let mut ttl_tick = use_signal(|| 0u64);
    use_future(move || async move {
        loop {
            sleep(1000).await;
            if msgs.peek().iter().any(|m| m.ttl_ms.is_some()) {
                *ttl_tick.write() += 1;
            }
        }
    });

    let mut load_older = {
        let (backend, id) = (backend.clone(), id.clone());
        move || {
            load_page(&backend, &id, &mut msgs, &mut has_more);
        }
    };
    let mut searching = use_signal(|| false);
    // Nhảy tới một tin tìm được: tải dần tin cũ (tối đa `JUMP_MAX_PAGES` trang) cho tới khi thấy.
    let jump_to = {
        let (backend, id) = (backend.clone(), id.clone());
        move |target: String| {
            let mut pages = 0;
            while !msgs.peek().iter().any(|m| m.id == target)
                && pages < JUMP_MAX_PAGES
                && load_page(&backend, &id, &mut msgs, &mut has_more)
            {
                pages += 1;
            }
            if msgs.peek().iter().any(|m| m.id == target) {
                flash_message(&target);
            } else {
                ui.toast("Tin này quá cũ — hãy cuộn lên để tải thêm rồi thử lại");
            }
        }
    };
    let mut jump_search = jump_to.clone();
    let mut jump_pin = jump_to.clone();
    let jump_pinned = move |target: String| jump_pin(target);
    let jump = move |target: Message| jump_search(target.id);
    // Bảng tin nhóm yêu cầu nhảy tới một tin ghim.
    use_effect({
        let mut jump_to = jump_to.clone();
        move || {
            let mut req = ui.jump;
            if let Some(target) = req() {
                req.set(None);
                jump_to(target);
            }
        }
    });

    let conv = convs.read().iter().find(|c| c.id == id).cloned();
    let group = kind == ThreadKind::Group;
    let title = conv
        .as_ref()
        .map(|c| c.title.clone())
        .or_else(|| backend.user(&id).map(|u| u.display_name))
        .unwrap_or_else(|| id.clone());
    let avatar = conv.as_ref().and_then(|c| c.avatar_url.clone());
    let pinned = conv.as_ref().is_some_and(|c| c.pinned);
    let auto_delete = conv
        .as_ref()
        .and_then(|c| c.flags.auto_delete_ms)
        .map(crate::ui::format::auto_delete_label);
    let muted_note = conv
        .as_ref()
        .filter(|c| crate::ui::format::is_muted(c))
        .map(crate::ui::format::mute_label);
    let typing = (ui.typing)().get(&id).cloned();
    let subtitle = if let Some(t) = &typing {
        format!("{} đang soạn tin…", t.name)
    } else if group {
        backend
            .group(&id)
            .map(|g| format!("{} thành viên", g.member_count))
            .unwrap_or_else(|| "Nhóm".into())
    } else {
        String::new()
    };

    let _ = ttl_tick();
    let now_ts = crate::util::now();
    let list: Vec<Message> = msgs
        .read()
        .iter()
        .filter(|m| !expired(m, now_ts))
        .cloned()
        .collect();
    let last_is_own = list.last().is_some_and(|m| m.is_self);
    let items = rows_of(&list);
    drop(list);
    let n_items = items.len();
    let rows: Vec<_> = (0..n_items)
        .map(|i| {
            let item = &items[i];
            let head = &item[0];
            let tail = &item[item.len() - 1];
            let prev = i.checked_sub(1).map(|j| &items[j][items[j].len() - 1]);
            let next = items.get(i + 1).map(|it| &it[0]);
            let new_day = prev.is_none_or(|p| !same_local_day(p.sent_at, head.sent_at));
            let first = new_day || prev.is_none_or(|p| !same_cluster(p, head));
            let last = next
                .is_none_or(|n| !same_cluster(tail, n) || !same_local_day(tail.sent_at, n.sent_at));
            let status = if item.iter().any(|m| m.status == SendStatus::Failed) {
                Some(Status::Failed)
            } else if i + 1 == n_items && last_is_own {
                let seen_id = seen();
                Some(if item.iter().any(|m| m.status == SendStatus::Pending) {
                    Status::Pending
                } else if item
                    .iter()
                    .any(|m| seen_id.as_deref() == Some(m.id.as_str()))
                {
                    Status::Seen
                } else {
                    Status::Sent
                })
            } else {
                None
            };
            let album = if item.len() > 1 {
                item.clone()
            } else {
                Vec::new()
            };
            (
                new_day.then(|| day_label(head.sent_at)),
                head.clone(),
                album,
                first,
                last,
                status,
            )
        })
        .collect();

    let header_btn = "rounded-md p-2 text-gray-600 hover:bg-gray-100";
    let mut show_info = ui.show_info;
    let backend_pin = backend.clone();
    let id_pin = id.clone();

    rsx! {
        main {
            class: "relative flex min-w-0 flex-1 flex-col bg-chat-bg",
            // Kéo-thả tệp. (Desktop/Windows: Dioxus giả lập các sự kiện này từ thao tác thả của hệ
            // điều hành, `files()` trả đường dẫn thật.)
            ondragover: move |e| {
                e.prevent_default();
                last_drag_over.set(now_ms());
                if !*dragging.peek() {
                    dragging.set(true);
                }
                if *drag_compose.peek() {
                    drag_compose.set(false);
                }
            },
            // `dragleave` cũng bắn khi rê qua phần tử con → chỉ ẩn nếu không còn `dragover` nữa.
            ondragleave: move |_| {
                let left_at = now_ms();
                spawn(async move {
                    sleep(DRAG_LEAVE_MS).await;
                    // Có `dragover` sau lúc rời → con trỏ chỉ đi qua phần tử con, vẫn đang rê.
                    if *last_drag_over.peek() < left_at {
                        dragging.set(false);
                        drag_compose.set(false);
                    }
                });
            },
            // Thả vào khung tin nhắn → gửi ngay (ô soạn tin tự xử lý và chặn sự kiện lan lên).
            ondrop: {
                let (backend, id) = (backend.clone(), id.clone());
                move |e: DragEvent| {
                    e.prevent_default();
                    dragging.set(false);
                    let files = e.files();
                    if !files.is_empty() {
                        spawn(attach::send_now(backend.clone(), ui, id.clone(), kind, files));
                    }
                }
            },

            header { class: "flex h-[68px] shrink-0 items-center gap-3 border-b border-line bg-surface px-4",
                // Bấm ảnh / tên: 1-1 → trang cá nhân; nhóm → panel thông tin nhóm.
                button {
                    class: "flex min-w-0 flex-1 items-center gap-3 text-left",
                    title: if group { "Thông tin nhóm" } else { "Xem trang cá nhân" },
                    onclick: {
                        let id = id.clone();
                        move |_| {
                            if group {
                                show_info.set(true);
                            } else {
                                ui.open_profile(&id);
                            }
                        }
                    },
                Avatar { name: title.clone(), url: avatar, group }
                div { class: "min-w-0 flex-1",
                    div { class: "truncate text-[17px] font-semibold", "{title}" }
                    if !subtitle.is_empty() || auto_delete.is_some() || muted_note.is_some() {
                        div { class: "flex min-w-0 items-center gap-2",
                            if !subtitle.is_empty() {
                                div {
                                    class: if typing.is_some() { "truncate text-[13px] italic text-primary" } else { "flex items-center gap-1 text-[13px] text-gray-500" },
                                    if typing.is_none() && group {
                                        Icon { name: I::Users, size: 14 }
                                    }
                                    "{subtitle}"
                                }
                            }
                            if let Some(label) = auto_delete.clone() {
                                span {
                                    class: "flex shrink-0 items-center gap-1 rounded-full bg-amber-50 px-2 py-px text-[12px] font-medium text-amber-800",
                                    title: "Tin nhắn trong hội thoại này tự xoá {label}",
                                    "data-testid": "auto-delete-chip",
                                    Icon { name: I::Hourglass, size: 12 }
                                    "Tự xoá {label}"
                                }
                            }
                            if let Some(label) = muted_note.clone() {
                                span {
                                    class: "flex shrink-0 items-center gap-1 text-[12px] text-gray-500",
                                    title: "Đã tắt thông báo",
                                    Icon { name: I::BellOff, size: 12 }
                                    "{label}"
                                }
                            }
                        }
                    }
                }
                }
                button {
                    class: if searching() { "rounded-md bg-primary-soft p-2 text-primary" } else { header_btn },
                    title: "Tìm trong hội thoại",
                    onclick: move |_| searching.toggle(),
                    Icon { name: I::Search }
                }
                button {
                    class: if pinned { "rounded-md bg-primary-soft p-2 text-primary" } else { header_btn },
                    title: if pinned { "Bỏ ghim hội thoại" } else { "Ghim hội thoại" },
                    onclick: move |_| {
                        let backend = backend_pin.clone();
                        let id = id_pin.clone();
                        spawn(async move {
                            if let Err(e) = backend.set_pinned(&id, kind, !pinned).await {
                                ui.toast(e);
                            }
                        });
                    },
                    Icon { name: I::Pin }
                }
                button {
                    class: if show_info() { "rounded-md bg-primary-soft p-2 text-primary" } else { header_btn },
                    title: "Thông tin hội thoại",
                    onclick: move |_| show_info.toggle(),
                    Icon { name: I::PanelRight }
                }
            }

            if searching() {
                ThreadSearch { id: id.clone(), open: searching, on_jump: jump }
            }
            if group {
                PinnedBar { group_id: id.clone(), on_jump: jump_pinned }
            }

            // Khung tin nhắn + lớp phủ "Thả để gửi ngay" (chỉ phủ phần này, không phủ ô soạn tin).
            div { class: "relative flex min-h-0 flex-1 flex-col",
            if dragging() && !drag_compose() {
                DropOverlay { compose: false }
            }
            // flex-col-reverse: trình duyệt tự neo ở đáy; chèn tin cũ lên đầu không làm nhảy vị trí.
            div {
                id: SCROLL_ID,
                class: "scroll-thin flex min-h-0 flex-1 flex-col-reverse overflow-y-auto",
                onscroll: move |e| {
                    let from_top = f64::from(e.scroll_height() - e.client_height()) - e.scroll_top().abs();
                    if from_top < 300.0 {
                        load_older();
                    }
                },
                div { class: "flex flex-col px-4 pt-3 pb-2",
                    if has_more() {
                        div { class: "flex justify-center py-3 text-gray-400",
                            Icon { name: I::Spinner, size: 20 }
                        }
                    } else {
                        ThreadStart { title: title.clone(), group }
                    }
                    for (day, m, album, first, last, status) in rows {
                        Bubble {
                            key: "{m.id}",
                            day,
                            msg: m,
                            album,
                            group,
                            first,
                            last,
                            status,
                            reply,
                        }
                    }
                    if let Some(t) = typing {
                        TypingRow { name: t.name.clone(), group }
                    }
                }
            }
            }

            // Vùng thả của ô soạn tin: thả vào đây → đưa vào khay xem trước để soạn kèm.
            div {
                class: "relative shrink-0",
                ondragover: move |e| {
                    e.prevent_default();
                    e.stop_propagation();
                    last_drag_over.set(now_ms());
                    if !*dragging.peek() {
                        dragging.set(true);
                    }
                    if !*drag_compose.peek() {
                        drag_compose.set(true);
                    }
                },
                ondrop: move |e| {
                    e.prevent_default();
                    e.stop_propagation();
                    dragging.set(false);
                    drag_compose.set(false);
                    let files = e.files();
                    if !files.is_empty() {
                        spawn(attach::ingest(attachments, ui, files));
                    }
                },
                Composer {
                    id: id.clone(),
                    kind,
                    title: title.clone(),
                    reply,
                    attachments,
                }
                if dragging() && drag_compose() {
                    DropOverlay { compose: true }
                }
            }
        }
    }
}

/// Ảnh có thể vào album: chưa thu hồi, không trích dẫn.
fn album_photo(m: &Message) -> bool {
    matches!(m.content, Content::Image { .. }) && !m.recalled && m.quote.is_none()
}

fn has_caption(m: &Message) -> bool {
    matches!(&m.content, Content::Image { caption: Some(c), .. } if !c.trim().is_empty())
}

fn layout_id(m: &Message) -> Option<&str> {
    match &m.content {
        Content::Image {
            group_layout_id: Some(g),
            ..
        } if !g.is_empty() => Some(g.as_str()),
        _ => None,
    }
}

/// Gom danh sách tin thành các dòng hiển thị: một tin, hoặc một album. Ảnh có `groupLayoutId`
/// (Zalo) gom đúng theo id đó; ảnh không có id thì đoán: các ảnh liền nhau của cùng người gửi,
/// cách nhau ≤ 1 phút, cùng ngày, tối đa một chú thích.
fn rows_of(list: &[Message]) -> Vec<Vec<Message>> {
    let mut out: Vec<Vec<Message>> = Vec::new();
    for m in list {
        if let Some(cur) = out.last_mut() {
            let prev = &cur[cur.len() - 1];
            let same_photo_sender =
                album_photo(prev) && album_photo(m) && prev.sender_id == m.sender_id;
            let joins = match (layout_id(prev), layout_id(m)) {
                (Some(a), Some(b)) => same_photo_sender && a == b,
                (Some(_), None) | (None, Some(_)) => false,
                (None, None) => {
                    same_photo_sender
                        && (m.sent_at - prev.sent_at).whole_seconds().abs() <= ALBUM_GAP_SECS
                        && same_local_day(prev.sent_at, m.sent_at)
                        && !(has_caption(m) && cur.iter().any(has_caption))
                }
            };
            if joins {
                cur.push(m.clone());
                continue;
            }
        }
        out.push(vec![m.clone()]);
    }
    out
}

fn same_cluster(a: &Message, b: &Message) -> bool {
    let system = |m: &Message| matches!(m.content, Content::Unsupported { .. });
    a.sender_id == b.sender_id
        && !system(a)
        && !system(b)
        && (b.sent_at - a.sent_at).whole_seconds() < GROUP_GAP_SECS
}

#[component]
fn ThreadStart(title: String, group: bool) -> Element {
    rsx! {
        div { class: "flex flex-col items-center gap-2 py-6 text-center",
            Avatar { name: title.clone(), size: 72, group }
            div { class: "text-[15px] font-semibold text-gray-800", "{title}" }
            div { class: "text-[12.5px] text-gray-500",
                if group { "Đây là đầu cuộc trò chuyện nhóm" } else { "Đây là đầu cuộc trò chuyện" }
            }
        }
    }
}

#[component]
fn TypingRow(name: String, group: bool) -> Element {
    rsx! {
        div { class: "mt-2 flex items-end gap-2",
            if group {
                Avatar { name: name.clone(), size: 28 }
            }
            div { class: "flex items-center gap-2 rounded-2xl border border-line bg-surface px-3 py-2 text-[13px] text-gray-500 shadow-sm",
                span { class: "flex gap-1",
                    span { class: "typing-dot" }
                    span { class: "typing-dot [animation-delay:150ms]" }
                    span { class: "typing-dot [animation-delay:300ms]" }
                }
                "{name} đang soạn tin…"
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::model::ThreadKind;

    fn msg(id: &str) -> Message {
        Message {
            styles: Vec::new(),
            ttl_ms: None,
            urgency: Default::default(),
            id: id.into(),
            client_id: id.into(),
            thread_id: "t".into(),
            thread_kind: ThreadKind::User,
            sender_id: "me".into(),
            sender_name: None,
            is_self: true,
            content: Content::Text { text: id.into() },
            quote: None,
            mentions: Vec::new(),
            reactions: Vec::new(),
            recalled: false,
            status: SendStatus::Pending,
            sent_at: crate::util::now(),
        }
    }

    fn photo(id: &str, sender: &str, secs: i64, caption: Option<&str>) -> Message {
        Message {
            sender_id: sender.into(),
            content: Content::Image {
                group_layout_id: None,
                url: format!("https://x/{id}.jpg"),
                thumb_url: None,
                width: None,
                height: None,
                caption: caption.map(Into::into),
            },
            status: SendStatus::Sent,
            sent_at: time::OffsetDateTime::from_unix_timestamp(1_800_000_000 + secs)
                .expect("mốc hợp lệ"),
            ..msg(id)
        }
    }

    #[test]
    fn layout_id_splits_and_joins_albums() {
        let with = |id: &str, secs: i64, layout: Option<&str>| {
            let mut m = photo(id, "a", secs, None);
            if let Content::Image {
                group_layout_id, ..
            } = &mut m.content
            {
                *group_layout_id = layout.map(Into::into);
            }
            m
        };
        let list = vec![
            // Cùng giây nhưng khác album.
            with("1", 0, Some("x")),
            with("2", 0, Some("x")),
            with("3", 0, Some("y")),
            with("4", 0, Some("y")),
            // Cùng album dù cách xa hơn 1 phút.
            with("5", 300, Some("y")),
            // Không có id → không ghép với ảnh có id.
            with("6", 301, None),
            with("7", 302, None),
        ];
        let rows: Vec<Vec<String>> = rows_of(&list)
            .iter()
            .map(|r| r.iter().map(|m| m.id.clone()).collect())
            .collect();
        assert_eq!(
            rows,
            vec![vec!["1", "2"], vec!["3", "4", "5"], vec!["6", "7"]]
        );
        let now = crate::util::now();
        let mut m = msg("ttl");
        m.sent_at = now - time::Duration::seconds(30);
        m.ttl_ms = Some(10_000);
        assert!(expired(&m, now));
        m.ttl_ms = Some(60_000);
        assert!(!expired(&m, now));
    }

    #[test]
    fn consecutive_photos_become_albums() {
        let mut recalled = photo("r", "a", 21, None);
        recalled.recalled = true;
        let list = vec![
            photo("1", "a", 0, Some("chú thích")),
            photo("2", "a", 10, None),
            photo("3", "a", 40, None),
            // Người khác → album mới.
            photo("4", "b", 41, None),
            photo("5", "b", 42, None),
            // Cách quá 1 phút → tách.
            photo("6", "b", 200, None),
            // Tin chữ chen giữa.
            Message {
                sent_at: time::OffsetDateTime::from_unix_timestamp(1_800_000_201)
                    .expect("mốc hợp lệ"),
                sender_id: "b".into(),
                ..msg("t")
            },
            photo("7", "b", 202, Some("một")),
            // Album đã có chú thích → ảnh có chú thích khác mở album mới.
            photo("8", "b", 203, Some("hai")),
            photo("9", "b", 204, None),
            recalled,
        ];
        let grouped = rows_of(&list);
        let rows: Vec<Vec<&str>> = grouped
            .iter()
            .map(|r| r.iter().map(|m| m.id.as_str()).collect())
            .collect();
        assert_eq!(
            rows,
            vec![
                vec!["1", "2", "3"],
                vec!["4", "5"],
                vec!["6"],
                vec!["t"],
                vec!["7"],
                vec!["8", "9"],
                vec!["r"],
            ]
        );
    }

    #[test]
    fn confirm_keeps_order_of_same_time_pending() {
        let t = crate::util::now();
        let mut list: Vec<Message> = ["local-1", "local-2", "local-3"]
            .iter()
            .map(|id| Message {
                sent_at: t,
                ..msg(id)
            })
            .collect();
        confirm(
            &mut list,
            "local-1",
            Message {
                sent_at: t,
                ..msg("m1")
            },
        );
        let ids: Vec<&str> = list.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["m1", "local-2", "local-3"]);
        // Không thấy bản cục bộ → chèn theo thời gian, không trùng.
        confirm(
            &mut list,
            "local-9",
            Message {
                sent_at: t,
                ..msg("m1")
            },
        );
        assert_eq!(list.iter().filter(|m| m.id == "m1").count(), 1);
    }
}
