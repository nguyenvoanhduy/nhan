//! RealBackend: nối `nhan-core` (Zalo thật) cho bản desktop.
//!
//! - Có runtime tokio riêng (đa luồng, 2 worker) — không phụ thuộc executor của Dioxus. Mọi hàm
//!   async của `Core` chạy bằng `rt.spawn(..)`; kết quả về luồng UI qua `oneshot`, bọc trong
//!   `BoxFut` (không cần `Send`).
//! - Hàm đọc (`conversations`, `messages`, ...) gọi thẳng `Core` (đồng bộ, Store sau Mutex).
//! - Lỗi được diễn đạt bằng tiếng Việt, không chứa cookie/token/khoá.
//!
//! ## Thư mục dữ liệu
//! Mặc định: `Core::open_default()` (thư mục dữ liệu của hệ điều hành, keyring service `nhan`).
//! Khi phát triển có thể dùng biến môi trường:
//! - `NHAN_DATA_DIR`: thư mục chứa `nhan.db`, `session.bin`, `media/` (vd
//!   `%LOCALAPPDATA%\Nhan\dev\core`).
//! - `NHAN_KEYRING_SERVICE`: tên service trong keyring (mặc định `nhan`; chỉ dùng khi đã đặt
//!   `NHAN_DATA_DIR`), vd `nhan-dev-core`.

use std::future::Future;
use std::path::Path;
use std::sync::{Arc, Mutex};

use futures_channel::mpsc::{self, UnboundedReceiver};
use futures_channel::oneshot;
use futures_util::StreamExt;
use nhan_core::paths::AppPaths;
use nhan_core::ratelimit::RateLimiter;
use nhan_core::session::SessionStore;
use nhan_core::store::{MessageCursor, Store};
use nhan_core::{Core, QrEvent};
use shared::model::{
    BoardItem, Conversation, FoundUser, FriendRequest, Gender, Group, GroupInvite, GroupLinkInfo,
    GroupSettings, Label, LinkPreview, Mention, Message, MuteFor, NewPoll, NewReminder,
    OutgoingFile, PollDetail, QuickMessage, ReminderItem, SendOptions, Settings, StickerInfo,
    ThreadKind, UpdateInfo, User, UserProfile,
};
use tokio::runtime::{Handle, Runtime};
use tokio::sync::broadcast::error::RecvError;
use tokio::task::AbortHandle;

use super::{ApiStatus, AppEvent, BResult, Backend, BoxFut, Cursor, QrError, QrStatus};

/// Biến môi trường: thư mục dữ liệu thay cho mặc định (dùng khi phát triển).
pub const ENV_DATA_DIR: &str = "NHAN_DATA_DIR";
/// Biến môi trường: keyring service đi kèm `NHAN_DATA_DIR`.
pub const ENV_KEYRING_SERVICE: &str = "NHAN_KEYRING_SERVICE";
/// Keyring service mặc định (trùng với `nhan-core`).
const DEFAULT_KEYRING_SERVICE: &str = "nhan";

const TASK_CANCELLED: &str = "Tác vụ nền bị dừng giữa chừng. Hãy thử lại.";

/// Runtime tokio + `Core` đã mở.
struct Engine {
    /// `Option` để `Drop` lấy ra và tắt không chặn luồng UI.
    rt: Option<Runtime>,
    core: Core,
}

impl Engine {
    fn handle(&self) -> &Handle {
        self.rt
            .as_ref()
            .expect("runtime chỉ bị lấy ra khi drop")
            .handle()
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        if let Some(rt) = self.rt.take() {
            // Không chờ các tác vụ (WebSocket...) kết thúc; tránh panic khi drop trong ngữ cảnh async.
            rt.shutdown_background();
        }
    }
}

/// Backend dữ liệu thật (desktop).
pub struct RealBackend {
    /// `Err` = không mở được dữ liệu; `restore()` sẽ trả lỗi này để UI hiển thị.
    engine: Result<Engine, String>,
    /// Keyring service của phiên (token API lưu cùng service).
    service: String,
    api: Arc<LocalApi>,
}

/// API cục bộ cho bot (`nhan-api`): máy chủ đang chạy + trạng thái để UI đọc.
#[derive(Default)]
struct LocalApi {
    server: tokio::sync::Mutex<Option<nhan_api::ApiServer>>,
    status: Mutex<ApiStatus>,
}

impl LocalApi {
    fn status(&self) -> ApiStatus {
        self.status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Dừng máy chủ cũ (nếu có), rồi bật lại ở `port` nếu `enabled`.
    async fn apply(
        &self,
        core: Core,
        service: &str,
        enabled: bool,
        port: u16,
        new_token: bool,
    ) -> BResult<ApiStatus> {
        let mut server = self.server.lock().await;
        if let Some(old) = server.take() {
            old.stop().await;
        }
        let token = if new_token {
            Some(nhan_api::token::regenerate(service))
        } else if enabled {
            Some(nhan_api::token::load_or_create(service))
        } else {
            None
        };
        let token = match token.transpose() {
            Ok(t) => t,
            Err(e) => {
                let st = self.set(None, Some(capitalize(&e.to_string())));
                return Err(st.error.unwrap_or_default());
            }
        };
        let st = match (enabled, token) {
            (true, Some(token)) => match nhan_api::ApiServer::start(core, port, token).await {
                Ok(s) => {
                    let addr = format!("http://{}", s.addr());
                    *server = Some(s);
                    self.set(Some(addr), None)
                }
                Err(e) => self.set(None, Some(api_error(&e))),
            },
            _ => self.set(None, None),
        };
        Ok(st)
    }

    fn set(&self, address: Option<String>, error: Option<String>) -> ApiStatus {
        let st = ApiStatus {
            supported: true,
            address,
            error,
        };
        *self.status.lock().unwrap_or_else(|e| e.into_inner()) = st.clone();
        st
    }
}

fn api_error(e: &nhan_api::Error) -> String {
    match e {
        nhan_api::Error::Bind { port, .. } => format!(
            "Không mở được cổng {port} — có thể một chương trình khác đang dùng. Hãy chọn cổng khác."
        ),
        nhan_api::Error::Keyring(m) => format!("Không dùng được kho khoá của hệ điều hành ({m})."),
    }
}

impl Default for RealBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl RealBackend {
    /// Mở dữ liệu: `NHAN_DATA_DIR` (+ `NHAN_KEYRING_SERVICE`) nếu có, nếu không thì thư mục
    /// mặc định của hệ điều hành. Không panic khi lỗi.
    pub fn new() -> Self {
        match std::env::var_os(ENV_DATA_DIR).filter(|v| !v.is_empty()) {
            Some(dir) => {
                let service = std::env::var(ENV_KEYRING_SERVICE)
                    .ok()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| DEFAULT_KEYRING_SERVICE.to_owned());
                Self::with_data_dir(Path::new(&dir), &service)
            }
            None => Self::build(DEFAULT_KEYRING_SERVICE, || {
                Core::open_default().map_err(|e| open_error(&e))
            }),
        }
    }

    /// Dữ liệu ở `dir`, phiên lưu với keyring service `service` (phát triển / chế độ portable).
    pub fn with_data_dir(dir: &Path, service: &str) -> Self {
        Self::build(service, || {
            let paths = AppPaths::at(dir);
            paths.ensure().map_err(|e| open_error(&e))?;
            let store = Store::open(&paths.db_path).map_err(|e| open_error(&e))?;
            let sessions = SessionStore::new(&paths, service);
            Ok(Core::with_parts_at(
                paths,
                store,
                sessions,
                RateLimiter::default(),
            ))
        })
    }

    fn build(service: &str, open_core: impl FnOnce() -> Result<Core, String>) -> Self {
        let engine = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("nhan-core")
            .enable_all()
            .build()
            .map_err(|e| format!("Không khởi động được bộ chạy nền: {e}"))
            .and_then(|rt| {
                // Store/Core có thể cần runtime khi khởi tạo trong tương lai → vào ngữ cảnh rt.
                let core = {
                    let _guard = rt.enter();
                    open_core()
                };
                match core {
                    Ok(core) => {
                        // Asset handler `/nhan-media/…` của webview phục vụ từ thư mục này.
                        super::media::set_media_dir(core.media_cache_dir().map(Path::to_path_buf));
                        Ok(Engine { rt: Some(rt), core })
                    }
                    Err(e) => {
                        rt.shutdown_background();
                        Err(e)
                    }
                }
            });
        let this = Self {
            engine,
            service: service.to_owned(),
            api: Arc::new(LocalApi::default()),
        };
        this.start_api_if_enabled();
        this
    }

    /// Lúc mở app: bật API cục bộ nếu cài đặt đang bật.
    fn start_api_if_enabled(&self) {
        let Ok(engine) = &self.engine else {
            return;
        };
        let Ok(settings) = engine.core.settings() else {
            return;
        };
        if !settings.api_enabled {
            self.api.set(None, None);
            return;
        }
        let (api, core, service) = (self.api.clone(), engine.core.clone(), self.service.clone());
        engine.handle().spawn(async move {
            let _ = api
                .apply(core, &service, true, settings.api_port, false)
                .await;
        });
    }

    /// Lỗi mở dữ liệu (nếu có).
    #[cfg_attr(not(test), allow(dead_code))] // cho màn hình lỗi khởi động sau này; test dùng
    pub fn open_error(&self) -> Option<&str> {
        self.engine.as_ref().err().map(String::as_str)
    }

    fn core(&self) -> BResult<&Core> {
        self.engine.as_ref().map(|e| &e.core).map_err(Clone::clone)
    }

    /// Chạy `f(core)` trên runtime nền, trả kết quả về UI. Tác vụ vẫn chạy tiếp nếu UI bỏ
    /// future (vd tin đang gửi vẫn được gửi xong).
    fn run<T, F>(&self, f: impl FnOnce(Core) -> F) -> BoxFut<'_, BResult<T>>
    where
        T: Send + 'static,
        F: Future<Output = BResult<T>> + Send + 'static,
    {
        let engine = match &self.engine {
            Ok(e) => e,
            Err(e) => {
                let e = e.clone();
                return Box::pin(async move { Err(e) });
            }
        };
        let (tx, rx) = oneshot::channel();
        let fut = f(engine.core.clone());
        engine.handle().spawn(async move {
            let _ = tx.send(fut.await);
        });
        Box::pin(async move { rx.await.unwrap_or_else(|_| Err(TASK_CANCELLED.to_owned())) })
    }

    /// Như [`Self::run`] cho hàm của `Core` trả `nhan_core::Result`.
    fn run_core<T, F>(&self, f: impl FnOnce(Core) -> F) -> BoxFut<'_, BResult<T>>
    where
        T: Send + 'static,
        F: Future<Output = nhan_core::Result<T>> + Send + 'static,
    {
        self.run(move |core| {
            let fut = f(core);
            async move { fut.await.map_err(|e| friendly(&e)) }
        })
    }
}

/// Huỷ tác vụ nền khi future phía UI bị bỏ.
struct AbortOnDrop(AbortHandle);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

fn open_error(e: &nhan_core::Error) -> String {
    format!("Không mở được dữ liệu của Nhắn: {}", friendly(e))
}

/// Viết hoa chữ cái đầu.
fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// Lỗi của lõi → câu tiếng Việt cho người dùng. Các thông báo lỗi trong `nhan-core`/`zproto`
/// không chứa cookie/token/khoá (URL đã bị bỏ khỏi lỗi HTTP).
fn friendly(e: &nhan_core::Error) -> String {
    use nhan_core::Error as E;
    if e.is_network() {
        return "Không kết nối được tới Zalo. Hãy kiểm tra mạng rồi thử lại.".to_owned();
    }
    if e.is_qr_expired() {
        return "Mã QR đã hết hạn. Hãy tạo mã mới.".to_owned();
    }
    if e.is_qr_declined() {
        return "Đăng nhập đã bị từ chối trên điện thoại.".to_owned();
    }
    match e {
        E::NotLoggedIn => "Chưa đăng nhập. Hãy đăng nhập bằng mã QR.".to_owned(),
        _ if e.is_auth() => format!(
            "Phiên đăng nhập không còn hiệu lực — hãy đăng nhập lại bằng mã QR. ({})",
            capitalize(&e.to_string())
        ),
        E::Db(_) => format!("Lỗi cơ sở dữ liệu trên máy ({e})."),
        E::Keyring(_) => format!("Không dùng được kho khoá của hệ điều hành ({e})."),
        E::Io(_) => format!("Lỗi đọc/ghi tệp trên máy ({e})."),
        E::Data(m) => format!("{}.", capitalize(m)),
        E::Zalo(_) => format!("{}.", capitalize(&e.to_string())),
    }
}

fn qr_status(ev: QrEvent) -> QrStatus {
    match ev {
        QrEvent::Generated { png } => QrStatus::Image(png),
        QrEvent::Scanned { display_name, .. } => QrStatus::Scanned { name: display_name },
        QrEvent::Confirmed => QrStatus::Confirmed,
    }
}

fn qr_error(e: &nhan_core::Error) -> QrError {
    if e.is_qr_expired() {
        QrError::Expired
    } else if e.is_qr_declined() {
        QrError::Declined
    } else {
        QrError::Other(friendly(e))
    }
}

impl Backend for RealBackend {
    fn events(&self) -> UnboundedReceiver<AppEvent> {
        let (tx, rx) = mpsc::unbounded();
        let Ok(engine) = &self.engine else {
            // Không có lõi: kênh đóng ngay (tx bị drop).
            return rx;
        };
        // Đăng ký ngay (đồng bộ) để không lỡ sự kiện phát ra trước khi tác vụ kịp chạy.
        let mut sub = engine.core.subscribe();
        engine.handle().spawn(async move {
            loop {
                let ev = match sub.recv().await {
                    Ok(ev) => ev,
                    // Bị tụt lại (UI chậm): báo đọc lại danh sách thay cho các sự kiện đã mất.
                    Err(RecvError::Lagged(_)) => AppEvent::ConversationsChanged,
                    Err(RecvError::Closed) => break,
                };
                if tx.unbounded_send(ev).is_err() {
                    break; // người nghe đã bỏ kênh
                }
            }
        });
        rx
    }

    // ---------------------------------------------------------------- phiên

    fn restore(&self) -> BoxFut<'_, BResult<bool>> {
        self.run(|core| async move { core.restore().await.map_err(|e| friendly(&e)) })
    }

    fn login_qr(&self, mut on_status: Box<dyn FnMut(QrStatus)>) -> BoxFut<'_, Result<(), QrError>> {
        let engine = match &self.engine {
            Ok(e) => e,
            Err(e) => {
                let e = e.clone();
                return Box::pin(async move { Err(QrError::Other(e)) });
            }
        };
        let (status_tx, mut status_rx) = mpsc::unbounded::<QrStatus>();
        let (done_tx, done_rx) = oneshot::channel();
        let core = engine.core.clone();
        let task = engine.handle().spawn(async move {
            // Closure giữ `status_tx`; nó bị drop khi bước QR xong → kênh trạng thái đóng
            // trước khi có kết quả cuối, nên UI nhận đủ mọi trạng thái theo thứ tự.
            let r = core
                .login_qr(move |ev| {
                    let _ = status_tx.unbounded_send(qr_status(ev));
                })
                .await;
            let _ = done_tx.send(r.map_err(|e| qr_error(&e)));
        });
        // UI bỏ màn QR (drop future) → dừng hỏi máy chủ.
        let abort = AbortOnDrop(task.abort_handle());
        Box::pin(async move {
            let _abort = abort;
            while let Some(st) = status_rx.next().await {
                on_status(st);
            }
            done_rx
                .await
                .unwrap_or_else(|_| Err(QrError::Other(TASK_CANCELLED.to_owned())))
        })
    }

    fn logout(&self, wipe_data: bool) -> BoxFut<'_, BResult<()>> {
        self.run(move |core| async move { core.logout(wipe_data).await.map_err(|e| friendly(&e)) })
    }

    fn own_id(&self) -> Option<String> {
        self.core().ok()?.own_id()
    }

    // ---------------------------------------------------------------- đọc (cục bộ)

    fn conversations(&self) -> BResult<Vec<Conversation>> {
        self.core()?.conversations().map_err(|e| friendly(&e))
    }

    fn messages(
        &self,
        thread_id: &str,
        before: Option<&Cursor>,
        limit: usize,
    ) -> BResult<Vec<Message>> {
        let cursor = before.map(|c| MessageCursor {
            sent_at: c.sent_at,
            id: c.id.clone(),
        });
        self.core()?
            .messages(thread_id, cursor.as_ref(), limit)
            .map_err(|e| friendly(&e))
    }

    fn user(&self, id: &str) -> Option<User> {
        self.core().ok()?.with_store(|s| s.user(id)).ok().flatten()
    }

    fn friends(&self) -> BResult<Vec<User>> {
        self.core()?.friends().map_err(|e| friendly(&e))
    }

    fn groups(&self) -> BResult<Vec<Group>> {
        self.core()?.groups().map_err(|e| friendly(&e))
    }

    fn search(&self, query: &str, limit: usize) -> BResult<Vec<Message>> {
        self.core()?.search(query, limit).map_err(|e| friendly(&e))
    }

    fn set_open_thread(&self, thread_id: Option<&str>) {
        if let Ok(core) = self.core() {
            // Lỗi đánh dấu đã đọc không ảnh hưởng việc mở hội thoại.
            let _ = core.set_open_thread(thread_id);
        }
    }

    // ---------------------------------------------------------------- hành động (mạng)

    fn send_text(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        text: &str,
        quote: Option<Message>,
    ) -> BoxFut<'_, BResult<Message>> {
        let (thread_id, text) = (thread_id.to_owned(), text.to_owned());
        self.run(move |core| async move {
            core.send_text(&thread_id, kind, &text, quote.as_ref())
                .await
                .map_err(|e| friendly(&e))
        })
    }

    fn react(&self, msg: Message, emoji: &str) -> BoxFut<'_, BResult<()>> {
        let emoji = emoji.to_owned();
        self.run(
            move |core| async move { core.react(&msg, &emoji).await.map_err(|e| friendly(&e)) },
        )
    }

    fn recall(&self, msg: Message) -> BoxFut<'_, BResult<()>> {
        self.run(move |core| async move { core.recall(&msg).await.map_err(|e| friendly(&e)) })
    }

    fn delete_for_me(&self, msg: Message) -> BoxFut<'_, BResult<()>> {
        self.run(
            move |core| async move { core.delete_for_me(&msg).await.map_err(|e| friendly(&e)) },
        )
    }

    fn send_typing(&self, thread_id: &str, kind: ThreadKind) -> BoxFut<'_, BResult<()>> {
        let thread_id = thread_id.to_owned();
        self.run(move |core| async move {
            core.send_typing(&thread_id, kind)
                .await
                .map_err(|e| friendly(&e))
        })
    }

    fn set_pinned(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        pinned: bool,
    ) -> BoxFut<'_, BResult<()>> {
        let thread_id = thread_id.to_owned();
        self.run(move |core| async move {
            core.set_pinned(&thread_id, kind, pinned)
                .await
                .map_err(|e| friendly(&e))
        })
    }

    fn send_message(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        text: &str,
        quote: Option<Message>,
        mentions: Vec<Mention>,
    ) -> BoxFut<'_, BResult<Message>> {
        let (thread_id, text) = (thread_id.to_owned(), text.to_owned());
        self.run(move |core| async move {
            core.send_message(&thread_id, kind, &text, quote.as_ref(), &mentions)
                .await
                .map_err(|e| friendly(&e))
        })
    }

    fn message(&self, message_id: &str) -> Option<Message> {
        self.engine
            .as_ref()
            .ok()
            .and_then(|e| e.core.message(message_id).ok().flatten())
    }

    fn total_unread(&self) -> u32 {
        self.engine
            .as_ref()
            .ok()
            .and_then(|e| e.core.total_unread().ok())
            .unwrap_or(0)
    }

    fn reconnect(&self) -> BResult<()> {
        let engine = self.engine.as_ref().map_err(Clone::clone)?;
        // `Core::reconnect` cần ngữ cảnh tokio (tokio::spawn).
        let _guard = engine.handle().enter();
        engine.core.reconnect().map_err(|e| friendly(&e))
    }

    fn set_muted(&self, thread_id: &str, kind: ThreadKind, muted: bool) -> BoxFut<'_, BResult<()>> {
        let thread_id = thread_id.to_owned();
        self.run(move |core| async move {
            core.set_muted(&thread_id, kind, muted)
                .await
                .map_err(|e| friendly(&e))
        })
    }

    fn mark_seen(&self, thread_id: &str) -> BoxFut<'_, BResult<()>> {
        let thread_id = thread_id.to_owned();
        self.run(
            move |core| async move { core.mark_seen(&thread_id).await.map_err(|e| friendly(&e)) },
        )
    }

    fn resend(&self, failed: Message) -> BoxFut<'_, BResult<Message>> {
        self.run(move |core| async move { core.resend(&failed).await.map_err(|e| friendly(&e)) })
    }

    fn forward_text(
        &self,
        msg: Message,
        targets: Vec<String>,
        kind: ThreadKind,
    ) -> BoxFut<'_, BResult<usize>> {
        self.run(move |core| async move {
            core.forward_text(&msg, &targets, kind)
                .await
                .map_err(|e| friendly(&e))
        })
    }

    fn send_files(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        files: Vec<OutgoingFile>,
    ) -> BoxFut<'_, BResult<Vec<Message>>> {
        let thread_id = thread_id.to_owned();
        self.run(move |core| async move {
            core.send_files(&thread_id, kind, files)
                .await
                .map_err(|e| friendly(&e))
        })
    }

    fn send_sticker(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        sticker: StickerInfo,
    ) -> BoxFut<'_, BResult<Message>> {
        let thread_id = thread_id.to_owned();
        self.run(move |core| async move {
            core.send_sticker(&thread_id, kind, sticker)
                .await
                .map_err(|e| friendly(&e))
        })
    }

    fn search_stickers(&self, keyword: &str) -> BoxFut<'_, BResult<Vec<StickerInfo>>> {
        let keyword = keyword.to_owned();
        self.run(move |core| async move {
            core.search_stickers(&keyword)
                .await
                .map_err(|e| friendly(&e))
        })
    }

    // ---------------------------------------------------------------- Phase 6: danh bạ, nhóm, cài đặt

    fn find_user(&self, phone: &str) -> BoxFut<'_, BResult<Option<FoundUser>>> {
        let phone = phone.to_owned();
        self.run(move |core| async move { core.find_user(&phone).await.map_err(|e| friendly(&e)) })
    }

    fn send_friend_request(&self, user_id: &str, message: &str) -> BoxFut<'_, BResult<()>> {
        let (user_id, message) = (user_id.to_owned(), message.to_owned());
        self.run(move |core| async move {
            core.send_friend_request(&user_id, &message)
                .await
                .map_err(|e| friendly(&e))
        })
    }

    fn accept_friend_request(&self, user_id: &str) -> BoxFut<'_, BResult<()>> {
        let user_id = user_id.to_owned();
        self.run(move |core| async move {
            core.accept_friend_request(&user_id)
                .await
                .map_err(|e| friendly(&e))
        })
    }

    fn friend_requests(&self) -> Vec<FriendRequest> {
        self.core()
            .ok()
            .and_then(|c| c.friend_requests().ok())
            .unwrap_or_default()
    }

    fn group(&self, group_id: &str) -> Option<Group> {
        self.core().ok()?.group(group_id).ok().flatten()
    }

    fn create_group(
        &self,
        name: Option<String>,
        member_ids: Vec<String>,
    ) -> BoxFut<'_, BResult<String>> {
        self.run(move |core| async move {
            core.create_group(name.as_deref(), &member_ids)
                .await
                .map_err(|e| friendly(&e))
        })
    }

    fn add_group_members(&self, group_id: &str, user_ids: Vec<String>) -> BoxFut<'_, BResult<()>> {
        let group_id = group_id.to_owned();
        self.run(move |core| async move {
            core.add_group_members(&group_id, &user_ids)
                .await
                .map_err(|e| friendly(&e))
        })
    }

    fn remove_group_member(&self, group_id: &str, user_id: &str) -> BoxFut<'_, BResult<()>> {
        let (group_id, user_id) = (group_id.to_owned(), user_id.to_owned());
        self.run(move |core| async move {
            core.remove_group_member(&group_id, &user_id)
                .await
                .map_err(|e| friendly(&e))
        })
    }

    fn rename_group(&self, group_id: &str, name: &str) -> BoxFut<'_, BResult<()>> {
        let (group_id, name) = (group_id.to_owned(), name.to_owned());
        self.run(move |core| async move {
            core.rename_group(&group_id, &name)
                .await
                .map_err(|e| friendly(&e))
        })
    }

    fn leave_group(&self, group_id: &str) -> BoxFut<'_, BResult<()>> {
        let group_id = group_id.to_owned();
        self.run(
            move |core| async move { core.leave_group(&group_id).await.map_err(|e| friendly(&e)) },
        )
    }

    fn search_in(&self, thread_id: &str, query: &str, limit: usize) -> BResult<Vec<Message>> {
        self.core()?
            .search_in(thread_id, query, limit)
            .map_err(|e| friendly(&e))
    }

    fn settings(&self) -> Settings {
        self.core()
            .ok()
            .and_then(|c| c.settings().ok())
            .unwrap_or_default()
    }

    fn save_settings(&self, settings: Settings) -> BResult<()> {
        self.core()?
            .save_settings(&settings)
            .map_err(|e| friendly(&e))
    }

    fn cache_size(&self) -> u64 {
        self.core()
            .ok()
            .and_then(|c| c.cache_size().ok())
            .unwrap_or(0)
    }

    fn clear_cache(&self) -> BoxFut<'_, BResult<()>> {
        // Xoá tệp có thể lâu → chạy trên runtime nền, không chặn luồng UI.
        self.run(
            move |core| async move { core.clear_cache().map(|_| ()).map_err(|e| friendly(&e)) },
        )
    }

    fn check_update(&self) -> BoxFut<'_, BResult<Option<UpdateInfo>>> {
        // Không cần đăng nhập: chỉ mượn runtime nền (reqwest cần tokio).
        self.run(|_core| async move {
            nhan_core::update::check_latest(env!("CARGO_PKG_VERSION"))
                .await
                .map_err(|e| capitalize(&e.to_string()))
        })
    }

    // ---------------------------------------------------------------- API cục bộ

    fn api_status(&self) -> ApiStatus {
        self.api.status()
    }

    fn configure_api(&self, enabled: bool, port: u16) -> BoxFut<'_, BResult<ApiStatus>> {
        let (api, service) = (self.api.clone(), self.service.clone());
        self.run(move |core| async move {
            let mut settings = core.settings().map_err(|e| friendly(&e))?;
            settings.api_enabled = enabled;
            settings.api_port = port;
            core.save_settings(&settings).map_err(|e| friendly(&e))?;
            api.apply(core, &service, enabled, port, false).await
        })
    }

    fn api_token(&self) -> BResult<String> {
        nhan_api::token::load_or_create(&self.service).map_err(|e| api_error(&e))
    }

    fn regenerate_api_token(&self) -> BoxFut<'_, BResult<ApiStatus>> {
        let (api, service) = (self.api.clone(), self.service.clone());
        self.run(move |core| async move {
            let s = core.settings().map_err(|e| friendly(&e))?;
            api.apply(core, &service, s.api_enabled, s.api_port, true)
                .await
        })
    }

    // ---------------------------------------------------------------- Phase 6.5

    fn media_src(&self, url: &str) -> String {
        match &self.engine {
            Ok(engine) => {
                // Tải nền cần ngữ cảnh runtime (UI gọi từ luồng của Dioxus).
                let _guard = engine.handle().enter();
                engine.core.media_src(url)
            }
            Err(_) => url.to_owned(),
        }
    }

    fn save_media(&self, url: &str, file_name: &str) -> BoxFut<'_, BResult<String>> {
        let (url, file_name) = (url.to_owned(), file_name.to_owned());
        self.run_core(move |core| async move {
            core.save_media(&url, &file_name)
                .await
                .map(|p| p.to_string_lossy().into_owned())
        })
    }

    fn reveal_path(&self, path: &str) -> BResult<()> {
        self.core()?.reveal_path(path).map_err(|e| friendly(&e))
    }

    fn poll(&self, poll_id: u64) -> BoxFut<'_, BResult<PollDetail>> {
        self.run_core(move |core| async move { core.poll(poll_id).await })
    }

    fn vote_poll(&self, poll_id: u64, option_ids: Vec<u64>) -> BoxFut<'_, BResult<PollDetail>> {
        self.run_core(move |core| async move { core.vote_poll(poll_id, &option_ids).await })
    }

    fn create_poll(&self, group_id: &str, poll: NewPoll) -> BoxFut<'_, BResult<u64>> {
        let group_id = group_id.to_owned();
        self.run_core(move |core| async move { core.create_poll(&group_id, &poll).await })
    }

    fn lock_poll(&self, poll_id: u64) -> BoxFut<'_, BResult<()>> {
        self.run_core(move |core| async move { core.lock_poll(poll_id).await })
    }

    fn user_profile(&self, user_id: &str) -> BoxFut<'_, BResult<UserProfile>> {
        let user_id = user_id.to_owned();
        self.run_core(move |core| async move { core.user_profile(&user_id).await })
    }

    fn remove_friend(&self, user_id: &str) -> BoxFut<'_, BResult<()>> {
        let user_id = user_id.to_owned();
        self.run_core(move |core| async move { core.remove_friend(&user_id).await })
    }

    fn set_blocked(&self, user_id: &str, blocked: bool) -> BoxFut<'_, BResult<()>> {
        let user_id = user_id.to_owned();
        self.run_core(move |core| async move { core.set_blocked(&user_id, blocked).await })
    }

    fn set_alias(&self, user_id: &str, alias: Option<String>) -> BoxFut<'_, BResult<()>> {
        let user_id = user_id.to_owned();
        self.run_core(move |core| async move { core.set_alias(&user_id, alias.as_deref()).await })
    }

    fn update_my_profile(
        &self,
        name: String,
        dob: Option<String>,
        gender: Gender,
        bio: Option<String>,
    ) -> BoxFut<'_, BResult<()>> {
        self.run_core(move |core| async move {
            core.update_my_profile(&name, dob.as_deref(), gender, bio.as_deref())
                .await
        })
    }

    fn change_my_avatar(&self, image: OutgoingFile) -> BoxFut<'_, BResult<()>> {
        self.run_core(move |core| async move { core.change_my_avatar(image).await })
    }

    fn set_group_deputy(
        &self,
        group_id: &str,
        user_id: &str,
        deputy: bool,
    ) -> BoxFut<'_, BResult<()>> {
        let (group_id, user_id) = (group_id.to_owned(), user_id.to_owned());
        self.run_core(move |core| async move {
            core.set_group_deputy(&group_id, &user_id, deputy).await
        })
    }

    fn transfer_group_owner(&self, group_id: &str, user_id: &str) -> BoxFut<'_, BResult<()>> {
        let (group_id, user_id) = (group_id.to_owned(), user_id.to_owned());
        self.run_core(
            move |core| async move { core.transfer_group_owner(&group_id, &user_id).await },
        )
    }

    fn update_group_settings(
        &self,
        group_id: &str,
        settings: GroupSettings,
    ) -> BoxFut<'_, BResult<()>> {
        let group_id = group_id.to_owned();
        self.run_core(
            move |core| async move { core.update_group_settings(&group_id, settings).await },
        )
    }

    fn change_group_avatar(&self, group_id: &str, image: OutgoingFile) -> BoxFut<'_, BResult<()>> {
        let group_id = group_id.to_owned();
        self.run_core(move |core| async move { core.change_group_avatar(&group_id, image).await })
    }

    fn pending_members(&self, group_id: &str) -> BoxFut<'_, BResult<Vec<User>>> {
        let group_id = group_id.to_owned();
        self.run_core(move |core| async move { core.pending_members(&group_id).await })
    }

    fn review_pending_members(
        &self,
        group_id: &str,
        user_ids: Vec<String>,
        approve: bool,
    ) -> BoxFut<'_, BResult<()>> {
        let group_id = group_id.to_owned();
        self.run_core(move |core| async move {
            core.review_pending_members(&group_id, &user_ids, approve)
                .await
        })
    }

    fn group_link(&self, group_id: &str) -> BoxFut<'_, BResult<Option<String>>> {
        let group_id = group_id.to_owned();
        self.run_core(move |core| async move { core.group_link(&group_id).await })
    }

    fn set_group_link(&self, group_id: &str, enabled: bool) -> BoxFut<'_, BResult<Option<String>>> {
        let group_id = group_id.to_owned();
        self.run_core(move |core| async move { core.set_group_link(&group_id, enabled).await })
    }

    fn disperse_group(&self, group_id: &str) -> BoxFut<'_, BResult<()>> {
        let group_id = group_id.to_owned();
        self.run_core(move |core| async move { core.disperse_group(&group_id).await })
    }

    fn group_board(&self, group_id: &str) -> BoxFut<'_, BResult<Vec<BoardItem>>> {
        let group_id = group_id.to_owned();
        self.run_core(move |core| async move { core.group_board(&group_id).await })
    }

    fn create_note(&self, group_id: &str, title: &str, pin: bool) -> BoxFut<'_, BResult<()>> {
        let (group_id, title) = (group_id.to_owned(), title.to_owned());
        self.run_core(move |core| async move { core.create_note(&group_id, &title, pin).await })
    }

    fn labels(&self) -> Vec<Label> {
        self.core()
            .ok()
            .and_then(|c| c.labels().ok())
            .unwrap_or_default()
    }

    fn set_conversation_label(
        &self,
        thread_id: &str,
        label_id: Option<i64>,
    ) -> BoxFut<'_, BResult<()>> {
        let thread_id = thread_id.to_owned();
        self.run_core(
            move |core| async move { core.set_conversation_label(&thread_id, label_id).await },
        )
    }

    // ---------------------------------------------------------------- Phase 6.6

    fn send_media(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        images: Vec<OutgoingFile>,
        caption: Option<String>,
        mentions: Vec<Mention>,
    ) -> BoxFut<'_, BResult<Vec<Message>>> {
        let thread_id = thread_id.to_owned();
        self.run_core(move |core| async move {
            core.send_media(&thread_id, kind, images, caption, mentions)
                .await
        })
    }

    fn send_video(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        video: OutgoingFile,
        thumb: OutgoingFile,
        duration_ms: u64,
        width: u32,
        height: u32,
        caption: Option<String>,
    ) -> BoxFut<'_, BResult<Message>> {
        let thread_id = thread_id.to_owned();
        self.run_core(move |core| async move {
            core.send_video(
                &thread_id,
                kind,
                video,
                thumb,
                duration_ms,
                width,
                height,
                caption,
            )
            .await
        })
    }

    fn send_voice(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        audio: OutgoingFile,
        duration_ms: u64,
    ) -> BoxFut<'_, BResult<Message>> {
        let thread_id = thread_id.to_owned();
        self.run_core(move |core| async move {
            core.send_voice(&thread_id, kind, audio, duration_ms).await
        })
    }

    fn add_poll_options(
        &self,
        poll_id: u64,
        options: Vec<String>,
    ) -> BoxFut<'_, BResult<PollDetail>> {
        self.run_core(move |core| async move { core.add_poll_options(poll_id, &options).await })
    }

    // ---------------------------------------------------------------- Phase 6.7

    fn send_message_with(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        text: &str,
        quote: Option<Message>,
        mentions: Vec<Mention>,
        opts: SendOptions,
    ) -> BoxFut<'_, BResult<Message>> {
        let (thread_id, text) = (thread_id.to_owned(), text.to_owned());
        self.run_core(move |core| async move {
            core.send_message_with(&thread_id, kind, &text, quote.as_ref(), &mentions, &opts)
                .await
        })
    }

    fn delete_conversation(&self, thread_id: &str, kind: ThreadKind) -> BoxFut<'_, BResult<()>> {
        let thread_id = thread_id.to_owned();
        self.run_core(move |core| async move { core.delete_conversation(&thread_id, kind).await })
    }

    fn set_marked_unread(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        marked: bool,
    ) -> BoxFut<'_, BResult<()>> {
        let thread_id = thread_id.to_owned();
        self.run_core(
            move |core| async move { core.set_marked_unread(&thread_id, kind, marked).await },
        )
    }

    fn set_archived(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        archived: bool,
    ) -> BoxFut<'_, BResult<()>> {
        let thread_id = thread_id.to_owned();
        self.run_core(
            move |core| async move { core.set_archived(&thread_id, kind, archived).await },
        )
    }

    fn set_hidden(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        hidden: bool,
    ) -> BoxFut<'_, BResult<()>> {
        let thread_id = thread_id.to_owned();
        self.run_core(move |core| async move { core.set_hidden(&thread_id, kind, hidden).await })
    }

    fn hidden_pin_set(&self) -> bool {
        self.core().is_ok_and(|c| c.hidden_pin_set())
    }

    fn set_hidden_pin(&self, pin: &str) -> BoxFut<'_, BResult<()>> {
        let pin = pin.to_owned();
        self.run_core(move |core| async move { core.set_hidden_pin(&pin).await })
    }

    fn reset_hidden_pin(&self) -> BoxFut<'_, BResult<()>> {
        self.run_core(move |core| async move { core.reset_hidden_pin().await })
    }

    fn verify_hidden_pin(&self, pin: &str) -> bool {
        self.core().is_ok_and(|c| c.verify_hidden_pin(pin))
    }

    fn set_auto_delete(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        ttl_ms: Option<u64>,
    ) -> BoxFut<'_, BResult<()>> {
        let thread_id = thread_id.to_owned();
        self.run_core(
            move |core| async move { core.set_auto_delete(&thread_id, kind, ttl_ms).await },
        )
    }

    fn mute_for(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        duration: MuteFor,
    ) -> BoxFut<'_, BResult<()>> {
        let thread_id = thread_id.to_owned();
        self.run_core(move |core| async move { core.mute_for(&thread_id, kind, duration).await })
    }

    fn quick_messages(&self) -> Vec<QuickMessage> {
        self.core()
            .ok()
            .and_then(|c| c.quick_messages().ok())
            .unwrap_or_default()
    }

    fn save_quick_message(
        &self,
        id: Option<i64>,
        keyword: &str,
        text: &str,
    ) -> BoxFut<'_, BResult<()>> {
        let (keyword, text) = (keyword.to_owned(), text.to_owned());
        self.run_core(move |core| async move { core.save_quick_message(id, &keyword, &text).await })
    }

    fn remove_quick_message(&self, id: i64) -> BoxFut<'_, BResult<()>> {
        self.run_core(move |core| async move { core.remove_quick_message(id).await })
    }

    fn link_preview(&self, url: &str) -> BoxFut<'_, BResult<Option<LinkPreview>>> {
        let url = url.to_owned();
        self.run_core(move |core| async move { core.link_preview(&url).await })
    }

    fn send_link(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        url: &str,
        text: Option<String>,
    ) -> BoxFut<'_, BResult<Message>> {
        let (thread_id, url) = (thread_id.to_owned(), url.to_owned());
        self.run_core(move |core| async move { core.send_link(&thread_id, kind, &url, text).await })
    }

    fn group_invites(&self) -> BoxFut<'_, BResult<Vec<GroupInvite>>> {
        self.run_core(move |core| async move { core.group_invites().await })
    }

    fn respond_group_invite(&self, group_id: &str, accept: bool) -> BoxFut<'_, BResult<()>> {
        let group_id = group_id.to_owned();
        self.run_core(move |core| async move { core.respond_group_invite(&group_id, accept).await })
    }

    fn group_link_info(&self, link: &str) -> BoxFut<'_, BResult<GroupLinkInfo>> {
        let link = link.to_owned();
        self.run_core(move |core| async move { core.group_link_info(&link).await })
    }

    fn join_group_link(&self, link: &str) -> BoxFut<'_, BResult<bool>> {
        let link = link.to_owned();
        self.run_core(move |core| async move { core.join_group_link(&link).await })
    }

    fn reject_friend_request(&self, user_id: &str) -> BoxFut<'_, BResult<()>> {
        let user_id = user_id.to_owned();
        self.run_core(move |core| async move { core.reject_friend_request(&user_id).await })
    }

    fn sent_friend_requests(&self) -> BoxFut<'_, BResult<Vec<User>>> {
        self.run_core(|core| async move { core.sent_friend_requests().await })
    }

    fn undo_friend_request(&self, user_id: &str) -> BoxFut<'_, BResult<()>> {
        let user_id = user_id.to_owned();
        self.run_core(move |core| async move { core.undo_friend_request(&user_id).await })
    }

    fn reminders(
        &self,
        thread_id: &str,
        kind: ThreadKind,
    ) -> BoxFut<'_, BResult<Vec<ReminderItem>>> {
        let thread_id = thread_id.to_owned();
        self.run_core(move |core| async move { core.reminders(&thread_id, kind).await })
    }

    fn create_reminder(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        reminder: NewReminder,
    ) -> BoxFut<'_, BResult<()>> {
        let thread_id = thread_id.to_owned();
        self.run_core(
            move |core| async move { core.create_reminder(&thread_id, kind, reminder).await },
        )
    }

    fn remove_reminder(
        &self,
        thread_id: &str,
        kind: ThreadKind,
        reminder_id: &str,
    ) -> BoxFut<'_, BResult<()>> {
        let (thread_id, reminder_id) = (thread_id.to_owned(), reminder_id.to_owned());
        self.run_core(move |core| async move {
            core.remove_reminder(&thread_id, kind, &reminder_id).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_error_is_reported_not_panicking() {
        // Đường dẫn DB là một thư mục → Store::open lỗi.
        let dir = std::env::temp_dir().join(format!("nhan-real-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(nhan_core::paths::DB_FILE)).unwrap();
        let b = RealBackend::with_data_dir(&dir, "nhan-test-unused");
        assert!(b.open_error().is_some());
        assert!(b.conversations().is_err());
        assert!(b.own_id().is_none());
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        assert!(rt.block_on(b.restore()).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reads_on_empty_store() {
        let dir = std::env::temp_dir().join(format!("nhan-real-empty-{}", std::process::id()));
        let b = RealBackend::with_data_dir(&dir, "nhan-test-unused");
        assert!(b.open_error().is_none());
        assert!(b.conversations().unwrap().is_empty());
        assert!(b.messages("x", None, 10).unwrap().is_empty());
        assert!(b.user("x").is_none());
        assert!(b.friend_requests().is_empty());
        assert!(b.group("x").is_none());
        assert!(b.search_in("x", "a", 10).unwrap().is_empty());
        let mut st = b.settings();
        assert_eq!(st, Settings::default());
        st.sound = true;
        b.save_settings(st.clone()).unwrap();
        assert_eq!(b.settings(), st);
        assert!(b.cache_size() > 0);
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        // Chưa đăng nhập → hành động mạng trả lỗi thân thiện, không panic.
        let err = rt
            .block_on(b.send_typing("x", ThreadKind::User))
            .unwrap_err();
        assert!(err.contains("Chưa đăng nhập"));
        rt.block_on(b.clear_cache()).unwrap();
        let err = rt.block_on(b.leave_group("g")).unwrap_err();
        assert!(err.contains("Chưa đăng nhập"));
        // Phase 6.5: đọc cục bộ rỗng, mạng → lỗi thân thiện; media chưa cache → URL gốc.
        assert!(b.labels().is_empty());
        assert_eq!(
            b.media_src("data:image/png;base64,AA"),
            "data:image/png;base64,AA"
        );
        assert!(
            b.reveal_path(&dir.join("khong-co.txt").to_string_lossy())
                .is_err()
        );
        let err = rt.block_on(b.user_profile("u")).unwrap_err();
        assert!(err.contains("Chưa đăng nhập"), "{err}");
        let err = rt.block_on(b.group_board("g")).unwrap_err();
        assert!(err.contains("Chưa đăng nhập"), "{err}");
        // Phase 6.6: gửi media / thêm phương án khi chưa đăng nhập → lỗi thân thiện.
        let img = OutgoingFile {
            name: "a.png".into(),
            bytes: vec![1, 2, 3],
            mime: None,
        };
        let err = rt
            .block_on(b.send_media(
                "x",
                ThreadKind::User,
                vec![img.clone()],
                Some("chú thích".into()),
                Vec::new(),
            ))
            .unwrap_err();
        assert!(err.contains("Chưa đăng nhập"), "{err}");
        let err = rt
            .block_on(b.send_video(
                "x",
                ThreadKind::User,
                img.clone(),
                img.clone(),
                1,
                0,
                0,
                None,
            ))
            .unwrap_err();
        assert!(err.contains("Chưa đăng nhập"), "{err}");
        let err = rt
            .block_on(b.send_voice("x", ThreadKind::User, img, 1000))
            .unwrap_err();
        assert!(err.contains("Chưa đăng nhập"), "{err}");
        let err = rt
            .block_on(b.add_poll_options(1, vec!["A".into()]))
            .unwrap_err();
        assert!(err.contains("Chưa đăng nhập"), "{err}");
        drop(b);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Live (tài khoản phụ): khôi phục phiên dev ở `%LOCALAPPDATA%\Nhan\dev\core` (keyring
    /// `nhan-dev-core`, tạo bằng `cargo run -p nhan-core --example restart`), chờ realtime,
    /// in số lượng. Không gửi tin, không in tên/nội dung/khoá.
    ///
    /// ```text
    /// cargo test -p app --no-default-features --features desktop -- --ignored --nocapture
    /// ```
    #[test]
    #[ignore = "live: cần phiên dev của tài khoản phụ"]
    fn live_restore_smoke() {
        use shared::event::ConnectionState;
        use std::time::{Duration, Instant};

        let local = std::env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA");
        let dir = Path::new(&local).join("Nhan").join("dev").join("core");
        let b = RealBackend::with_data_dir(&dir, "nhan-dev-core");
        assert!(b.open_error().is_none(), "{:?}", b.open_error());

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let mut events = b.events();
        let t = Instant::now();
        let restored = rt.block_on(b.restore()).expect("restore");
        assert!(restored, "không có phiên lưu");
        println!("khôi phục phiên OK sau {:?}", t.elapsed());

        let (mut online, mut synced, mut n_events) = (false, false, 0usize);
        // `timeout` phải được tạo bên trong runtime (cần reactor thời gian).
        let wait = async {
            while let Some(ev) = events.next().await {
                n_events += 1;
                match ev {
                    AppEvent::Connection(ConnectionState::Online) => online = true,
                    AppEvent::Connection(ConnectionState::Kicked) => {
                        println!("bị đá: đang mở Zalo Web khác");
                        break;
                    }
                    AppEvent::SyncFinished => synced = true,
                    _ => {}
                }
                if online && synced {
                    break;
                }
            }
        };
        let _ = rt.block_on(async { tokio::time::timeout(Duration::from_secs(60), wait).await });
        let convs = b.conversations().expect("conversations");
        let msgs: usize = convs
            .iter()
            .map(|c| b.messages(&c.id, None, 1000).map(|m| m.len()).unwrap_or(0))
            .sum();
        println!(
            "realtime={online} đồng_bộ={synced} sự_kiện={n_events} có_own_id={} hội_thoại={} tin={} bạn_bè={} nhóm={}",
            b.own_id().is_some(),
            convs.len(),
            msgs,
            b.friends().map(|v| v.len()).unwrap_or(0),
            b.groups().map(|v| v.len()).unwrap_or(0),
        );
        assert!(online, "không lên được trạng thái Online");
    }
}
