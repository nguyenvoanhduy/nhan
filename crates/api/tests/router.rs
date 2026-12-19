//! API cục bộ trên dữ liệu giả (không mạng, không Zalo): xác thực, Host, trò chuyện ẩn, đọc,
//! kiểm tra đầu vào khi gửi.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use nhan_core::Core;
use nhan_core::model::{Content, Message, SendStatus, ThreadKind};
use nhan_core::paths::AppPaths;
use nhan_core::ratelimit::RateLimiter;
use nhan_core::session::SessionStore;
use nhan_core::store::Store;
use serde_json::{Value, json};
use tower::ServiceExt;

const TOKEN: &str = "nhan_test_token";
const PORT: u16 = 17_890;

fn msg(id: &str, thread: &str, ms: i64) -> Message {
    Message {
        id: id.into(),
        client_id: format!("c{id}"),
        thread_id: thread.into(),
        thread_kind: ThreadKind::User,
        sender_id: thread.into(),
        sender_name: None,
        is_self: false,
        content: Content::Text {
            text: format!("tin {id}"),
        },
        quote: None,
        mentions: vec![],
        reactions: vec![],
        recalled: false,
        status: SendStatus::Sent,
        sent_at: time::OffsetDateTime::from_unix_timestamp_nanos(i128::from(ms) * 1_000_000)
            .unwrap(),
        styles: vec![],
        urgency: Default::default(),
        ttl_ms: None,
    }
}

fn setup(dir: &std::path::Path) -> Router {
    let paths = AppPaths::at(dir);
    paths.ensure().unwrap();
    let store = Store::open(&paths.db_path).unwrap();
    store
        .insert_messages(
            &[
                msg("a1", "alice", 1_000),
                msg("a2", "alice", 2_000),
                msg("a3", "alice", 3_000),
            ],
            true,
        )
        .unwrap();
    store
        .insert_message(&msg("s1", "secret", 4_000), true)
        .unwrap();
    store.set_hidden("secret", true).unwrap();
    let sessions = SessionStore::new(&paths, "nhan-test-api");
    let core = Core::with_parts_at(paths, store, sessions, RateLimiter::default());
    core.set_own_id_for_test("me");
    nhan_api::router(core, TOKEN.into(), PORT)
}

fn req(method: &str, uri: &str) -> axum::http::request::Builder {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::HOST, format!("127.0.0.1:{PORT}"))
        .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
}

async fn call(app: &Router, r: Request<Body>) -> (StatusCode, Value) {
    let res = app.clone().oneshot(r).await.unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    let v = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    };
    (status, v)
}

async fn get(app: &Router, uri: &str) -> (StatusCode, Value) {
    call(app, req("GET", uri).body(Body::empty()).unwrap()).await
}

async fn post(app: &Router, uri: &str, body: Value) -> (StatusCode, Value) {
    let r = req("POST", uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    call(app, r).await
}

#[tokio::test]
async fn can_token_dung() {
    let dir = tempfile::tempdir().unwrap();
    let app = setup(dir.path());
    for auth in [None, Some("Bearer sai"), Some(TOKEN)] {
        let mut b = Request::builder()
            .uri("/v1/conversations")
            .header(header::HOST, format!("127.0.0.1:{PORT}"));
        if let Some(a) = auth {
            b = b.header(header::AUTHORIZATION, a);
        }
        let (status, v) = call(&app, b.body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(v["error"]["code"], "unauthorized");
    }
}

#[tokio::test]
async fn chan_host_la_va_origin() {
    let dir = tempfile::tempdir().unwrap();
    let app = setup(dir.path());
    let r = Request::builder()
        .uri("/v1/conversations")
        .header(header::HOST, "evil.example:17890")
        .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(call(&app, r).await.0, StatusCode::FORBIDDEN);

    let r = req("GET", "/v1/conversations")
        .header(header::ORIGIN, "https://evil.example")
        .body(Body::empty())
        .unwrap();
    assert_eq!(call(&app, r).await.0, StatusCode::FORBIDDEN);

    let r = Request::builder()
        .uri("/v1/conversations")
        .header(header::HOST, format!("localhost:{PORT}"))
        .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(call(&app, r).await.0, StatusCode::OK);
}

#[tokio::test]
async fn danh_sach_khong_lo_tro_chuyen_an() {
    let dir = tempfile::tempdir().unwrap();
    let app = setup(dir.path());
    let (status, v) = get(&app, "/v1/conversations").await;
    assert_eq!(status, StatusCode::OK);
    let ids: Vec<&str> = v
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["alice"]);

    assert_eq!(
        get(&app, "/v1/conversations/secret/messages").await.0,
        StatusCode::NOT_FOUND
    );
    let (status, _) = post(&app, "/v1/messages/s1/reactions", json!({"emoji": "❤️"})).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn doc_lich_su_theo_trang() {
    let dir = tempfile::tempdir().unwrap();
    let app = setup(dir.path());
    let (status, v) = get(&app, "/v1/conversations/alice/messages?limit=2").await;
    assert_eq!(status, StatusCode::OK);
    let page: Vec<&str> = v
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect();
    assert_eq!(page.len(), 2);
    assert!(page.contains(&"a3"), "trang đầu là tin mới nhất: {page:?}");

    let (_, v) = get(&app, "/v1/conversations/alice/messages?before=a2").await;
    let older: Vec<&str> = v
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect();
    assert_eq!(older, ["a1"]);

    let (status, _) = get(&app, "/v1/conversations/alice/messages?before=s1").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn gui_kiem_tra_dau_vao() {
    let dir = tempfile::tempdir().unwrap();
    let app = setup(dir.path());
    // Người lạ (chưa có hội thoại trên máy) → không gửi được.
    let (status, _) = post(
        &app,
        "/v1/conversations/stranger/messages",
        json!({"text": "xin chào"}),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, v) = post(
        &app,
        "/v1/conversations/alice/messages",
        json!({"text": "  "}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{v}");

    let long = "a".repeat(nhan_api::MAX_TEXT_CHARS + 1);
    let (status, _) = post(
        &app,
        "/v1/conversations/alice/messages",
        json!({"text": long}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _) = post(
        &app,
        "/v1/conversations/alice/messages",
        json!({"text": "ok", "reply_to": "s1"}),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "trả lời tin của trò chuyện ẩn"
    );

    // Hợp lệ nhưng Core chưa có phiên Zalo → 503, không gửi gì ra mạng.
    let (status, v) = post(
        &app,
        "/v1/conversations/alice/messages",
        json!({"text": "ok", "reply_to": "a1"}),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{v}");
    assert_eq!(v["error"]["code"], "not_logged_in");
}

#[tokio::test]
async fn duong_dan_la_404_json() {
    let dir = tempfile::tempdir().unwrap();
    let app = setup(dir.path());
    let (status, v) = get(&app, "/v1/khong-co").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(v["error"]["code"], "not_found");
}

#[tokio::test]
async fn may_chu_that_nghe_o_localhost() {
    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths::at(dir.path());
    paths.ensure().unwrap();
    let store = Store::open(&paths.db_path).unwrap();
    let sessions = SessionStore::new(&paths, "nhan-test-api");
    let core = Core::with_parts_at(paths, store, sessions, RateLimiter::default());
    let server = nhan_api::ApiServer::start(core, 0, TOKEN.into())
        .await
        .unwrap();
    assert!(server.addr().ip().is_loopback());
    server.stop().await;
}

#[tokio::test]
async fn websocket_su_kien_chao_va_can_token() {
    use futures_util::StreamExt;
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;

    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths::at(dir.path());
    paths.ensure().unwrap();
    let store = Store::open(&paths.db_path).unwrap();
    let sessions = SessionStore::new(&paths, "nhan-test-api");
    let core = Core::with_parts_at(paths, store, sessions, RateLimiter::default());
    core.set_own_id_for_test("me");
    let server = nhan_api::ApiServer::start(core, 0, TOKEN.into())
        .await
        .unwrap();
    let url = format!("ws://{}/v1/events", server.addr());

    // Thiếu token → bị từ chối lúc bắt tay.
    assert!(
        tokio_tungstenite::connect_async(url.as_str())
            .await
            .is_err()
    );

    let mut r = url.as_str().into_client_request().unwrap();
    r.headers_mut().insert(
        header::AUTHORIZATION,
        format!("Bearer {TOKEN}").parse().unwrap(),
    );
    let (mut ws, _) = tokio_tungstenite::connect_async(r).await.unwrap();
    let first = ws.next().await.unwrap().unwrap();
    let v: Value = serde_json::from_str(first.to_text().unwrap()).unwrap();
    assert_eq!(v["type"], "hello");
    assert_eq!(v["api_version"], 1);
    assert_eq!(v["own_id"], "me");
    drop(ws);
    server.stop().await;
}
