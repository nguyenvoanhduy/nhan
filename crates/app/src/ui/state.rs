//! Trạng thái giao diện dùng chung và vòng nghe sự kiện từ backend.

use std::collections::HashMap;

use std::future::Future;

use dioxus::core::{Runtime, current_scope_id};
use dioxus::prelude::*;
use futures_util::StreamExt;
use shared::event::{AppEvent, ConnectionState};
use shared::model::{Conversation, Message, Settings, ThreadKind, UpdateInfo, User};

use super::lightbox::Gallery;
use crate::backend::SharedBackend;
use crate::util::sleep;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    /// Đang khôi phục phiên (màn chờ).
    Restoring,
    /// Chưa có phiên → màn QR.
    NeedQr,
    Main,
}

/// Trang chính đang hiện (chọn ở nav rail).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum View {
    #[default]
    Chat,
    Contacts,
    Settings,
}

/// Hộp thoại dùng chung (mở từ nhiều nơi).
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Dialog {
    AddFriend,
    CreateGroup,
    /// Trang cá nhân của một người (id của mình → "Hồ sơ của tôi").
    Profile(String),
    /// Tạo bình chọn trong nhóm (id nhóm).
    CreatePoll(String),
    /// Vào nhóm bằng link mời (link điền sẵn, có thể rỗng).
    JoinGroup(String),
}

#[derive(Clone, PartialEq, Debug)]
pub struct OpenThread {
    pub id: String,
    pub kind: ThreadKind,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Typing {
    pub user_id: String,
    pub name: String,
    seq: u64,
}

/// Tín hiệu dùng chung (Copy, đặt trong context).
#[derive(Clone, Copy)]
pub struct Ui {
    pub phase: Signal<Phase>,
    pub open: Signal<Option<OpenThread>>,
    pub show_info: Signal<bool>,
    /// Tăng mỗi khi danh sách hội thoại cần đọc lại.
    pub conv_rev: Signal<u64>,
    pub connection: Signal<ConnectionState>,
    /// Ai đang soạn tin, theo thread.
    pub typing: Signal<HashMap<String, Typing>>,
    pub toast: Signal<Option<Toast>>,
    /// Tin đang được chuyển tiếp (mở hộp thoại chọn hội thoại).
    pub forward: Signal<Option<Message>>,
    /// Bộ ảnh đang mở trong trình xem ảnh.
    pub lightbox: Signal<Option<Gallery>>,
    /// Trang đang hiện: tin nhắn / danh bạ / cài đặt.
    pub view: Signal<View>,
    /// Hộp thoại "Thêm bạn" / "Tạo nhóm" đang mở.
    pub dialog: Signal<Option<Dialog>>,
    /// Cài đặt hiện tại (đọc từ backend lúc khởi động, lưu qua `save_settings`).
    pub settings: Signal<Settings>,
    /// Lời mời kết bạn mình đã gửi trong phiên này (mục "Đã gửi" ở Danh bạ; thu hồi được).
    pub sent_requests: Signal<Vec<User>>,
    /// Đã nhập đúng mã PIN: hiện các trò chuyện ẩn trong danh sách tới khi khoá lại / đăng xuất.
    pub hidden_unlocked: Signal<bool>,
    /// Tăng khi danh sách tin nhắn nhanh đổi (thêm / sửa / xoá ở Cài đặt).
    pub quick_rev: Signal<u64>,
    /// Tăng mỗi khi có ảnh/video vừa vào cache (`AppEvent::MediaCached`) → vẽ lại bằng bản cục bộ.
    pub media_rev: Signal<u64>,
    /// Tăng khi thông tin / quyền / bảng tin của một nhóm đổi (`AppEvent::GroupChanged`).
    pub group_rev: Signal<u64>,
    /// Phiên bản của từng bình chọn (`AppEvent::PollChanged`) → thẻ bình chọn tải lại.
    pub poll_rev: Signal<HashMap<u64, u64>>,
    /// Yêu cầu khung chat nhảy tới tin này (từ bảng tin nhóm).
    pub jump: Signal<Option<String>>,
    /// Bản Nhắn mới nhất tìm thấy (tự kiểm tra hoặc "Kiểm tra ngay"); `None` = chưa có / đã mới nhất.
    pub update: Signal<Option<UpdateInfo>>,
    /// Đã đóng thông báo bản mới trong phiên này.
    pub update_closed: Signal<bool>,
    seq: Signal<u64>,
    /// Scope của `App` (chủ các signal trên) — hẹn giờ chạy trong scope này.
    scope: ScopeId,
}

/// Thông báo ngắn ở cuối màn hình.
#[derive(Clone, PartialEq, Debug)]
pub struct Toast {
    id: u64,
    pub text: String,
    /// `true` = lỗi (biểu tượng cảnh báo đỏ), `false` = thành công.
    pub error: bool,
    /// Nút thao tác kèm theo (vd "Mở thư mục").
    pub action: Option<ToastAction>,
}

/// Thao tác trên thông báo ngắn.
#[derive(Clone, PartialEq, Debug)]
pub enum ToastAction {
    /// "Mở thư mục" chứa tệp vừa lưu (`Backend::reveal_path`).
    Reveal(String),
}

/// Danh sách hội thoại đã đọc từ backend (đọc lại theo `conv_rev`).
#[derive(Clone, Copy)]
pub struct Convs(pub Memo<Vec<Conversation>>);

impl Default for Ui {
    fn default() -> Self {
        Self {
            phase: Signal::new(Phase::Restoring),
            open: Signal::new(None),
            show_info: Signal::new(true),
            conv_rev: Signal::new(0),
            connection: Signal::new(ConnectionState::Connecting),
            typing: Signal::new(HashMap::new()),
            toast: Signal::new(None),
            forward: Signal::new(None),
            lightbox: Signal::new(None),
            view: Signal::new(View::Chat),
            dialog: Signal::new(None),
            settings: Signal::new(Settings::default()),
            sent_requests: Signal::new(Vec::new()),
            hidden_unlocked: Signal::new(false),
            quick_rev: Signal::new(0),
            media_rev: Signal::new(0),
            group_rev: Signal::new(0),
            poll_rev: Signal::new(HashMap::new()),
            jump: Signal::new(None),
            update: Signal::new(None),
            update_closed: Signal::new(false),
            seq: Signal::new(0),
            scope: current_scope_id(),
        }
    }
}

impl Ui {
    /// Chạy một task sống cùng `App` (không bị huỷ khi component gọi nó biến mất).
    pub fn spawn_app(self, fut: impl Future<Output = ()> + 'static) {
        Runtime::current().in_scope(self.scope, || {
            spawn(fut);
        });
    }

    fn next(mut self) -> u64 {
        let n = *self.seq.peek() + 1;
        self.seq.set(n);
        n
    }

    pub fn refresh_conversations(mut self) {
        *self.conv_rev.write() += 1;
    }

    /// Mở (hoặc đóng) một hội thoại; báo backend để đánh dấu đã đọc, và báo "đã xem" cho
    /// người gửi nếu hội thoại đang có tin chưa đọc.
    pub fn open_thread(mut self, backend: &SharedBackend, t: Option<OpenThread>) {
        if *self.open.peek() == t {
            return;
        }
        let conv = t.as_ref().and_then(|t| {
            backend
                .conversations()
                .ok()
                .and_then(|cs| cs.into_iter().find(|c| c.id == t.id))
        });
        let unread = conv.as_ref().is_some_and(|c| c.unread_count > 0);
        backend.set_open_thread(t.as_ref().map(|t| t.id.as_str()));
        // `set_open_thread` cũng bỏ dấu “đánh dấu chưa đọc” (như Zalo).
        if let (true, Some(t)) = (unread, &t) {
            let (backend, id) = (backend.clone(), t.id.clone());
            self.spawn_app(async move {
                let _ = backend.mark_seen(&id).await;
            });
        }
        self.open.set(t);
    }

    /// Về trang tin nhắn và mở hội thoại `id` (từ danh bạ, kết quả tìm người, nhóm mới tạo...).
    pub fn chat_with(mut self, backend: &SharedBackend, id: &str, kind: ThreadKind) {
        self.view.set(View::Chat);
        self.open_thread(
            backend,
            Some(OpenThread {
                id: id.to_string(),
                kind,
            }),
        );
    }

    /// Lưu cài đặt mới: cập nhật giao diện ngay, báo lỗi nếu backend không lưu được.
    pub fn save_settings(mut self, backend: &SharedBackend, next: Settings) {
        if *self.settings.peek() == next {
            return;
        }
        self.settings.set(next.clone());
        if let Err(e) = backend.save_settings(next) {
            self.toast(format!("Không lưu được cài đặt: {e}"));
        }
    }

    /// Hiện thông báo lỗi ngắn trong ~3,5 giây.
    pub fn toast(self, text: impl Into<String>) {
        self.show_toast(text.into(), true, None);
    }

    /// Hiện thông báo thành công ngắn trong ~3,5 giây.
    pub fn notice(self, text: impl Into<String>) {
        self.show_toast(text.into(), false, None);
    }

    /// Thông báo thành công kèm một nút thao tác (hiện lâu hơn, ~6 giây).
    pub fn notice_action(self, text: impl Into<String>, action: ToastAction) {
        self.show_toast(text.into(), false, Some(action));
    }

    /// Mở trang cá nhân của `user_id` (của mình → "Hồ sơ của tôi").
    pub fn open_profile(mut self, user_id: &str) {
        self.dialog.set(Some(Dialog::Profile(user_id.to_string())));
    }

    fn show_toast(mut self, text: String, error: bool, action: Option<ToastAction>) {
        let id = self.next();
        let ms = if action.is_some() { 6000 } else { 3500 };
        self.toast.set(Some(Toast {
            id,
            text,
            error,
            action,
        }));
        self.spawn_app(async move {
            sleep(ms).await;
            let mut toast = self.toast;
            if toast.peek().as_ref().is_some_and(|t| t.id == id) {
                toast.set(None);
            }
        });
    }

    pub fn reset_session(mut self) {
        crate::util::app_log("reset_session → màn QR");
        self.open.set(None);
        self.forward.set(None);
        self.lightbox.set(None);
        self.dialog.set(None);
        self.view.set(View::Chat);
        self.sent_requests.write().clear();
        self.hidden_unlocked.set(false);
        self.jump.set(None);
        self.poll_rev.write().clear();
        self.typing.write().clear();
        self.connection.set(ConnectionState::Connecting);
        self.phase.set(Phase::NeedQr);
        self.refresh_conversations();
    }
}

pub fn use_backend() -> SharedBackend {
    use_context::<SharedBackend>()
}

pub fn use_ui() -> Ui {
    use_context::<Ui>()
}

pub fn use_convs() -> Memo<Vec<Conversation>> {
    use_context::<Convs>().0
}

/// Vòng nghe sự kiện ở mức ứng dụng: kết nối, danh sách hội thoại, đang soạn tin, đăng xuất.
/// (Khung chat có vòng nghe riêng cho tin nhắn của hội thoại đang mở.)
pub async fn run_event_loop(backend: SharedBackend, ui: Ui) {
    let mut rx = backend.events();
    while let Some(ev) = rx.next().await {
        let mut typing = ui.typing;
        let mut connection = ui.connection;
        match ev {
            AppEvent::Connection(state) => {
                crate::util::app_log(&format!("connection: {state:?}"));
                connection.set(state)
            }
            AppEvent::ConversationsChanged
            | AppEvent::SyncFinished
            | AppEvent::ContactsChanged
            | AppEvent::MessageConfirmed { .. }
            | AppEvent::MessageRecalled { .. }
            | AppEvent::MessageDeleted { .. } => ui.refresh_conversations(),
            AppEvent::MessageUpserted(m) => {
                #[cfg(feature = "desktop")]
                crate::desktop::notify_incoming(&backend, ui, &m);
                let clear = typing
                    .peek()
                    .get(&m.thread_id)
                    .is_some_and(|t| t.user_id == m.sender_id);
                if clear {
                    typing.write().remove(&m.thread_id);
                }
                ui.refresh_conversations();
            }
            AppEvent::Typing { thread_id, user_id } => {
                if backend.own_id().as_deref() == Some(user_id.as_str()) {
                    continue;
                }
                let name = backend
                    .user(&user_id)
                    .map(|u| u.display_name)
                    .unwrap_or_else(|| "Ai đó".into());
                let seq = ui.next();
                typing
                    .write()
                    .insert(thread_id.clone(), Typing { user_id, name, seq });
                // Tự ẩn sau ~5 giây nếu không có tín hiệu mới.
                ui.spawn_app(async move {
                    sleep(5000).await;
                    let stale = typing.peek().get(&thread_id).is_some_and(|t| t.seq == seq);
                    if stale {
                        typing.write().remove(&thread_id);
                    }
                });
            }
            AppEvent::LoggedOut => {
                if *ui.phase.peek() == Phase::Main {
                    ui.reset_session();
                }
            }
            AppEvent::MediaCached { .. } => {
                let mut rev = ui.media_rev;
                *rev.write() += 1;
            }
            AppEvent::GroupChanged { .. } => {
                let mut rev = ui.group_rev;
                *rev.write() += 1;
                ui.refresh_conversations();
            }
            AppEvent::PollChanged { poll_id } => {
                let mut rev = ui.poll_rev;
                *rev.write().entry(poll_id).or_default() += 1;
            }
            AppEvent::LabelsChanged => ui.refresh_conversations(),
            AppEvent::SyncStarted | AppEvent::ReactionsChanged { .. } | AppEvent::Seen { .. } => {}
        }
    }
}
