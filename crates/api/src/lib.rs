//! `nhan-api` — API cục bộ của Nhắn cho bot chạy trên **cùng máy**.
//!
//! Zalo chỉ cho một kết nối realtime trên mỗi tài khoản: bot tự đăng nhập (zca-js...) và Nhắn sẽ
//! đá nhau (mã 3000). Với API này, Nhắn giữ kết nối duy nhất; bot đọc sự kiện và gửi trả lời qua
//! Nhắn.
//!
//! Giới hạn có chủ đích (Nhắn không phải công cụ gửi hàng loạt — PLAN.md mục 0.3):
//! - chỉ nghe ở `127.0.0.1`, kiểm `Host` (chống DNS rebinding), mọi lệnh cần `Authorization:
//!   Bearer <token>`; token ngẫu nhiên lưu trong keyring ([`token`]);
//! - chỉ gửi vào hội thoại **đã có** trên máy, không gửi tới người lạ theo id/số điện thoại;
//! - không có lệnh gửi hàng loạt, kết bạn, quét thành viên;
//! - trò chuyện ẩn (khoá bằng PIN) không lộ qua API;
//! - ngoài giới hạn tốc độ của `nhan-core` (1 tin/giây/hội thoại), API giới hạn thêm
//!   [`SEND_PER_MINUTE`] tin/phút tổng cộng.
//!
//! Tài liệu cho người viết bot: `docs/api.md`.

mod events;
mod limit;
pub mod token;

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;

use axum::extract::{Path, Query, Request, State, WebSocketUpgrade};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use nhan_core::Core;
use nhan_core::store::MessageCursor;
use serde::Deserialize;
use serde_json::json;
use shared::model::{Conversation, Message};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use crate::limit::SendCap;

/// Phiên bản API (đổi khi có thay đổi không tương thích).
pub const API_VERSION: u32 = 1;
/// Cổng mặc định.
pub const DEFAULT_PORT: u16 = shared::model::DEFAULT_API_PORT;
/// Số tin tối đa gửi qua API trong một phút (mọi hội thoại cộng lại).
pub const SEND_PER_MINUTE: usize = 30;
/// Độ dài tối đa của một tin gửi qua API (ký tự).
pub const MAX_TEXT_CHARS: usize = 4_000;
/// Số tin tối đa mỗi lần đọc lịch sử.
pub const MAX_PAGE: usize = 200;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("không mở được cổng {port} trên 127.0.0.1: {source}")]
    Bind {
        port: u16,
        #[source]
        source: std::io::Error,
    },
    #[error("keyring: {0}")]
    Keyring(String),
}

/// Máy chủ API đang chạy. Drop = tắt.
pub struct ApiServer {
    addr: SocketAddr,
    shutdown: Option<oneshot::Sender<()>>,
    task: Option<JoinHandle<()>>,
}

impl ApiServer {
    /// Mở cổng `127.0.0.1:port` (0 = cổng ngẫu nhiên, dùng cho test) và phục vụ trên runtime
    /// tokio hiện tại.
    pub async fn start(core: Core, port: u16, token: String) -> Result<Self, Error> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
            .await
            .map_err(|source| Error::Bind { port, source })?;
        let addr = listener
            .local_addr()
            .map_err(|source| Error::Bind { port, source })?;
        let app = router(core, token, addr.port());
        let (tx, rx) = oneshot::channel::<()>();
        let task = tokio::spawn(async move {
            let serve = axum::serve(listener, app).with_graceful_shutdown(async {
                let _ = rx.await;
            });
            if let Err(e) = serve.await {
                tracing::warn!("API cục bộ dừng vì lỗi: {e}");
            }
        });
        tracing::info!("API cục bộ đang nghe ở {addr}");
        Ok(Self {
            addr,
            shutdown: Some(tx),
            task: Some(task),
        })
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Tắt và chờ máy chủ dừng hẳn (kết nối WebSocket đang mở bị cắt).
    pub async fn stop(mut self) {
        self.signal_stop();
        if let Some(task) = self.task.take() {
            task.abort();
            let _ = task.await;
        }
    }

    fn signal_stop(&mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
    }
}

impl Drop for ApiServer {
    fn drop(&mut self) {
        self.signal_stop();
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

#[derive(Clone)]
struct AppState {
    core: Core,
    token: Arc<str>,
    hosts: Arc<[String]>,
    sends: Arc<SendCap>,
}

/// Router đầy đủ (đã có kiểm `Host` + token). `port` là cổng thật đang nghe.
pub fn router(core: Core, token: String, port: u16) -> Router {
    let state = AppState {
        core,
        token: token.into(),
        hosts: vec![format!("127.0.0.1:{port}"), format!("localhost:{port}")].into(),
        sends: Arc::new(SendCap::per_minute(SEND_PER_MINUTE)),
    };
    Router::new()
        .route("/v1/me", get(me))
        .route("/v1/conversations", get(conversations))
        .route(
            "/v1/conversations/{id}/messages",
            get(messages).post(send_message),
        )
        .route("/v1/conversations/{id}/typing", post(typing))
        .route("/v1/conversations/{id}/seen", post(seen))
        .route("/v1/messages/{id}/reactions", post(react))
        .route("/v1/events", get(events))
        .fallback(|| async { ApiError::NotFound("không có đường dẫn này") })
        .layer(middleware::from_fn_with_state(state.clone(), guard))
        .with_state(state)
}

// ------------------------------------------------------------------ bảo vệ

async fn guard(State(st): State<AppState>, req: Request, next: Next) -> Response {
    let host_ok = req
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .is_some_and(|h| st.hosts.iter().any(|a| a.eq_ignore_ascii_case(h)));
    if !host_ok {
        return ApiError::Forbidden("Host không hợp lệ (chỉ 127.0.0.1 / localhost)")
            .into_response();
    }
    // Trình duyệt luôn gửi Origin cho fetch/WebSocket khác nguồn: bot không cần, chặn luôn.
    if req.headers().contains_key(header::ORIGIN) {
        return ApiError::Forbidden("không nhận yêu cầu từ trang web (có Origin)").into_response();
    }
    if !authorized(req.headers(), &st.token) {
        return ApiError::Unauthorized.into_response();
    }
    next.run(req).await
}

fn authorized(headers: &HeaderMap, token: &str) -> bool {
    let Some(given) = headers
        .get(header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .and_then(|h| h.strip_prefix("Bearer "))
    else {
        return false;
    };
    !token.is_empty() && constant_time_eq(given.trim().as_bytes(), token.as_bytes())
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

// ------------------------------------------------------------------ lỗi

#[derive(Debug)]
enum ApiError {
    Unauthorized,
    Forbidden(&'static str),
    NotFound(&'static str),
    BadRequest(String),
    RateLimited { retry_after_secs: u64 },
    NotLoggedIn,
    Core(String),
}

impl From<nhan_core::Error> for ApiError {
    fn from(e: nhan_core::Error) -> Self {
        match e {
            nhan_core::Error::NotLoggedIn => ApiError::NotLoggedIn,
            nhan_core::Error::Data(m) => ApiError::BadRequest(m),
            // Lỗi của nhan-core không chứa cookie/token (xem engine).
            other => ApiError::Core(other.to_string()),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, code, message) = match self {
            ApiError::Unauthorized => (
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                "thiếu hoặc sai token (Authorization: Bearer <token>)".to_owned(),
            ),
            ApiError::Forbidden(m) => (StatusCode::FORBIDDEN, "forbidden", m.to_owned()),
            ApiError::NotFound(m) => (StatusCode::NOT_FOUND, "not_found", m.to_owned()),
            ApiError::BadRequest(m) => (StatusCode::BAD_REQUEST, "bad_request", m),
            ApiError::RateLimited { retry_after_secs } => {
                let mut r = (
                    StatusCode::TOO_MANY_REQUESTS,
                    Json(json!({"error": {
                        "code": "rate_limited",
                        "message": format!("quá {SEND_PER_MINUTE} tin/phút qua API"),
                        "retry_after": retry_after_secs,
                    }})),
                )
                    .into_response();
                if let Ok(v) = retry_after_secs.to_string().parse() {
                    r.headers_mut().insert(header::RETRY_AFTER, v);
                }
                return r;
            }
            ApiError::NotLoggedIn => (
                StatusCode::SERVICE_UNAVAILABLE,
                "not_logged_in",
                "Nhắn chưa đăng nhập".to_owned(),
            ),
            ApiError::Core(m) => (StatusCode::BAD_GATEWAY, "zalo_error", m),
        };
        (
            status,
            Json(json!({"error": {"code": code, "message": message}})),
        )
            .into_response()
    }
}

type ApiResult<T> = Result<T, ApiError>;

// ------------------------------------------------------------------ hội thoại

/// Hội thoại theo id, bỏ qua trò chuyện ẩn (coi như không có).
fn visible_conversation(core: &Core, id: &str) -> ApiResult<Conversation> {
    core.with_store(|s| s.conversation(id))?
        .filter(|c| !c.flags.hidden)
        .ok_or(ApiError::NotFound("không có hội thoại này"))
}

/// Tin theo id, chỉ khi thuộc hội thoại không ẩn.
fn visible_message(core: &Core, id: &str) -> ApiResult<Message> {
    let msg = core
        .message(id)?
        .ok_or(ApiError::NotFound("không có tin nhắn này"))?;
    visible_conversation(core, &msg.thread_id)?;
    Ok(msg)
}

async fn me(State(st): State<AppState>) -> ApiResult<Json<serde_json::Value>> {
    let id = st.core.own_id().ok_or(ApiError::NotLoggedIn)?;
    let user = st.core.user(&id)?;
    Ok(Json(json!({
        "api_version": API_VERSION,
        "id": id,
        "display_name": user.map(|u| u.display_name),
        "online": st.core.is_online(),
    })))
}

async fn conversations(State(st): State<AppState>) -> ApiResult<Json<Vec<Conversation>>> {
    let mut list = st.core.conversations()?;
    list.retain(|c| !c.flags.hidden);
    Ok(Json(list))
}

#[derive(Deserialize)]
struct PageQuery {
    limit: Option<usize>,
    /// Lấy các tin cũ hơn tin này.
    before: Option<String>,
}

async fn messages(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<PageQuery>,
) -> ApiResult<Json<Vec<Message>>> {
    visible_conversation(&st.core, &id)?;
    let limit = q.limit.unwrap_or(50).clamp(1, MAX_PAGE);
    let cursor = match q.before.as_deref() {
        Some(mid) => {
            let m = visible_message(&st.core, mid)?;
            if m.thread_id != id {
                return Err(ApiError::BadRequest(
                    "`before` không thuộc hội thoại này".into(),
                ));
            }
            Some(MessageCursor::of(&m))
        }
        None => None,
    };
    Ok(Json(st.core.messages(&id, cursor.as_ref(), limit)?))
}

#[derive(Deserialize)]
struct SendBody {
    text: String,
    /// Trả lời (trích dẫn) tin này.
    reply_to: Option<String>,
}

async fn send_message(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<SendBody>,
) -> ApiResult<(StatusCode, Json<Message>)> {
    let conv = visible_conversation(&st.core, &id)?;
    if body.text.trim().is_empty() {
        return Err(ApiError::BadRequest("`text` rỗng".into()));
    }
    if body.text.chars().count() > MAX_TEXT_CHARS {
        return Err(ApiError::BadRequest(format!(
            "`text` dài quá {MAX_TEXT_CHARS} ký tự"
        )));
    }
    let quote = match body.reply_to.as_deref() {
        Some(mid) => {
            let m = visible_message(&st.core, mid)?;
            if m.thread_id != id {
                return Err(ApiError::BadRequest(
                    "`reply_to` không thuộc hội thoại này".into(),
                ));
            }
            Some(m)
        }
        None => None,
    };
    st.sends
        .try_take()
        .map_err(|retry_after_secs| ApiError::RateLimited { retry_after_secs })?;
    let msg = st
        .core
        .send_text(&id, conv.kind, &body.text, quote.as_ref())
        .await?;
    Ok((StatusCode::CREATED, Json(msg)))
}

async fn typing(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<StatusCode> {
    let conv = visible_conversation(&st.core, &id)?;
    st.core.send_typing(&id, conv.kind).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn seen(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<StatusCode> {
    visible_conversation(&st.core, &id)?;
    st.core.mark_seen(&id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct ReactBody {
    emoji: String,
}

async fn react(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<ReactBody>,
) -> ApiResult<StatusCode> {
    let msg = visible_message(&st.core, &id)?;
    let emoji = body.emoji.trim();
    if emoji.is_empty() || emoji.chars().count() > 16 {
        return Err(ApiError::BadRequest("`emoji` không hợp lệ".into()));
    }
    st.core.react(&msg, emoji).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn events(State(st): State<AppState>, ws: WebSocketUpgrade) -> Response {
    ws.on_upgrade(move |socket| events::stream(st.core, socket))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn so_sanh_token() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"abcd"));
    }

    #[test]
    fn token_rong_khong_bao_gio_hop_le() {
        let mut h = HeaderMap::new();
        h.insert(header::AUTHORIZATION, "Bearer ".parse().unwrap());
        assert!(!authorized(&h, ""));
    }
}
