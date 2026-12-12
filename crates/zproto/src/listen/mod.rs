//! WebSocket listener: nhận tin nhắn và sự kiện realtime (`docs/protocol-notes.md` mục 5).
//!
//! ```no_run
//! # async fn demo(zalo: zproto::Zalo) -> zproto::Result<()> {
//! use zproto::listen::ListenOptions;
//! use zproto::types::event::Event;
//!
//! let (listener, mut events) = zalo.listen(ListenOptions::default())?;
//! while let Some(ev) = events.recv().await {
//!     match ev {
//!         Event::Connected => { /* sẵn sàng */ }
//!         Event::Message { thread_type, msg } => { /* ... */ }
//!         Event::DuplicateConnection => break, // Zalo Web mở ở nơi khác
//!         _ => {}
//!     }
//! }
//! listener.stop();
//! # Ok(()) }
//! ```
//!
//! Một tài khoản chỉ có **một** web listener: mở Zalo Web trên trình duyệt sẽ đá kết nối này
//! ([`Event::DuplicateConnection`]) và ngược lại.
//!
//! Không ghi log; không bao giờ đưa cookie, cipher key vào lỗi/event.

mod decode;
pub mod frame;
mod retry;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::{Instant, Interval, MissedTickBehavior};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::{self, Message};
use tokio_tungstenite::{Connector, MaybeTlsStream, WebSocketStream};

pub use frame::Frame;

use crate::api::Zalo;
use crate::types::ThreadType;
use crate::types::event::Event;
use crate::{Error, Result};
use decode::{Action, handle_frame};
use retry::RetryPolicy;

/// Close code: đóng thủ công.
pub const CLOSE_MANUAL: u16 = 1000;
/// Close code: mất kết nối bất thường (không có close frame, lỗi mạng, handshake lỗi).
pub const CLOSE_ABNORMAL: u16 = 1006;
/// Close code: có phiên web khác (duplicate connection).
pub const CLOSE_DUPLICATE: u16 = 3000;
/// Close code: bị server kick.
pub const CLOSE_KICKED: u16 = 3003;

/// Kết nối giữ được lâu thế này thì coi là ổn định → đặt lại bộ đếm reconnect.
const HEALTHY_AFTER: Duration = Duration::from_secs(60);

/// Origin mà Zalo Web dùng; cookie cũng lấy theo origin này (không theo host WS).
const ORIGIN: &str = "https://chat.zalo.me";

/// Tuỳ chọn listener.
#[derive(Debug, Clone)]
pub struct ListenOptions {
    /// Tự kết nối lại theo `settings.features.socket` (zca-js `retryOnClose`). Mặc định `true`.
    pub retry_on_close: bool,
    /// Sức chứa kênh event; đầy thì listener chờ (không bỏ event). Mặc định 1024.
    pub channel_capacity: usize,
    /// Thời gian tối đa cho bắt tay WebSocket. Mặc định 20 giây.
    pub connect_timeout: Duration,
}

impl Default for ListenOptions {
    fn default() -> Self {
        Self {
            retry_on_close: true,
            channel_capacity: 1024,
            connect_timeout: Duration::from_secs(20),
        }
    }
}

enum Command {
    /// Gửi frame `1/cmd/subCmd`, thêm `req_id` vào data.
    Request {
        cmd: u16,
        sub_cmd: u8,
        data: Value,
    },
    Stop,
}

/// Điều khiển listener đang chạy. **Drop handle = dừng listener** (đóng 1000).
///
/// Listener cũng dừng khi receiver event bị drop.
#[derive(Debug)]
pub struct Listener {
    tx: mpsc::UnboundedSender<Command>,
    connected: Arc<AtomicBool>,
    task: JoinHandle<()>,
}

impl Listener {
    /// Đang kết nối và đã có cipher key?
    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Acquire)
    }

    /// Listener đã dừng hẳn?
    pub fn is_finished(&self) -> bool {
        self.task.is_finished()
    }

    /// `requestOldMessages`: xin tin cũ (cmd 510 User / 511 Group). Trả lời đến dưới dạng
    /// [`Event::OldMessages`]. `last_id`: `msgId` cũ nhất đã có, `None` = mới nhất.
    pub fn request_old_messages(&self, kind: ThreadType, last_id: Option<String>) -> Result<()> {
        let cmd = match kind {
            ThreadType::User => 510,
            ThreadType::Group => 511,
        };
        self.request(cmd, 1, old_payload(last_id))
    }

    /// `requestOldReactions`: xin reaction cũ (cmd 610 User / 611 Group). Trả lời đến dưới dạng
    /// [`Event::OldReactions`].
    pub fn request_old_reactions(&self, kind: ThreadType, last_id: Option<String>) -> Result<()> {
        let cmd = match kind {
            ThreadType::User => 610,
            ThreadType::Group => 611,
        };
        self.request(cmd, 1, old_payload(last_id))
    }

    fn request(&self, cmd: u16, sub_cmd: u8, data: Value) -> Result<()> {
        if !self.is_connected() {
            return Err(Error::WebSocket("WebSocket chưa kết nối".into()));
        }
        self.tx
            .send(Command::Request { cmd, sub_cmd, data })
            .map_err(|_| Error::WebSocket("listener đã dừng".into()))
    }

    /// Đóng kết nối (code 1000), không kết nối lại. Receiver sẽ nhận
    /// [`Event::Disconnected`] cuối cùng rồi `None`.
    pub fn stop(&self) {
        let _ = self.tx.send(Command::Stop);
    }

    /// Chờ listener dừng hẳn (sau [`Listener::stop`] hoặc khi hết lượt reconnect).
    pub async fn join(self) {
        let Self { tx, task, .. } = self;
        // Giữ `tx` sống tới khi task xong để không vô tình kích hoạt "drop = dừng".
        let _ = task.await;
        drop(tx);
    }
}

fn old_payload(last_id: Option<String>) -> Value {
    json!({ "first": true, "lastId": last_id, "preIds": [] })
}

impl Zalo {
    /// Mở WebSocket listener (phải gọi trong runtime tokio).
    ///
    /// Trả về handle điều khiển và kênh [`Event`]. [`Event::Connected`] đến khi có cipher key.
    pub fn listen(&self, opts: ListenOptions) -> Result<(Listener, mpsc::Receiver<Event>)> {
        let runtime = tokio::runtime::Handle::try_current()
            .map_err(|_| Error::WebSocket("listen() cần chạy trong runtime tokio".into()))?;
        if self.session.ws_urls.is_empty() {
            return Err(Error::Decode("phiên thiếu zpw_ws (URL WebSocket)".into()));
        }
        let tls = tls_config()?;
        let (ev_tx, ev_rx) = mpsc::channel(opts.channel_capacity.max(1));
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let connected = Arc::new(AtomicBool::new(false));
        let worker = Worker {
            zalo: Zalo::new(self.http.clone(), self.jar.clone(), self.session.clone()),
            policy: RetryPolicy::from_settings(&self.session.settings),
            opts,
            tls,
            ev_tx,
            cmd_rx,
            connected: connected.clone(),
            next_req_id: 0,
        };
        let task = runtime.spawn(worker.run());
        Ok((
            Listener {
                tx: cmd_tx,
                connected,
                task,
            },
            ev_rx,
        ))
    }
}

/// TLS giống reqwest: rustls + aws-lc-rs + trình xác minh chứng chỉ của hệ điều hành.
fn tls_config() -> Result<Arc<rustls::ClientConfig>> {
    use rustls_platform_verifier::BuilderVerifierExt;
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let cfg = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .and_then(|b| b.with_platform_verifier())
        .map_err(|e| Error::WebSocket(format!("cấu hình TLS: {e}")))?
        .with_no_client_auth();
    Ok(Arc::new(cfg))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default()
}

type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// Vì sao một kết nối kết thúc.
#[derive(Debug)]
enum End {
    /// Người dùng dừng (stop/drop handle/drop receiver).
    Manual,
    /// Có phiên web khác (cmd 3000).
    Duplicate,
    /// Server đóng hoặc mất kết nối.
    Closed { code: u16, reason: String },
}

struct Worker {
    zalo: Zalo,
    policy: RetryPolicy,
    opts: ListenOptions,
    tls: Arc<rustls::ClientConfig>,
    ev_tx: mpsc::Sender<Event>,
    cmd_rx: mpsc::UnboundedReceiver<Command>,
    connected: Arc<AtomicBool>,
    /// `req_<n>`: tăng dần suốt đời listener (như zca-js).
    next_req_id: u64,
}

impl Worker {
    async fn run(mut self) {
        let urls = self.zalo.session.ws_urls.clone();
        let mut url_idx = 0usize;
        loop {
            let (end, ready_at) = self.connect_and_serve(&urls[url_idx]).await;
            self.connected.store(false, Ordering::Release);
            if ready_at.is_some_and(|t| t.elapsed() >= HEALTHY_AFTER) {
                self.policy.reset_counts();
            }
            let end = match end {
                // Server tự đóng với 3000 cũng là trùng kết nối: không tự nối lại.
                End::Closed { code, .. } if code == CLOSE_DUPLICATE => End::Duplicate,
                other => other,
            };
            let (code, reason, retry_in) = match end {
                End::Manual => (CLOSE_MANUAL, "đóng thủ công".to_owned(), None),
                End::Duplicate => {
                    self.emit(Event::DuplicateConnection).await;
                    (
                        CLOSE_DUPLICATE,
                        "có phiên Zalo Web khác đang mở".to_owned(),
                        None,
                    )
                }
                End::Closed { code, reason } => {
                    let retry = if self.opts.retry_on_close {
                        self.policy.next_delay(code)
                    } else {
                        None
                    };
                    (code, reason, retry)
                }
            };
            let alive = self
                .emit(Event::Disconnected {
                    code,
                    reason,
                    retry_in,
                })
                .await;
            let Some(delay) = retry_in.filter(|_| alive) else {
                return;
            };
            if self.policy.should_rotate(code, url_idx, urls.len()) {
                url_idx += 1;
            }
            if !self.wait(delay).await {
                return;
            }
        }
    }

    /// Chờ trước khi kết nối lại; `false` nếu bị dừng trong lúc chờ.
    async fn wait(&mut self, delay: Duration) -> bool {
        let sleep = tokio::time::sleep(delay);
        tokio::pin!(sleep);
        loop {
            tokio::select! {
                _ = &mut sleep => return true,
                _ = self.ev_tx.closed() => return false,
                cmd = self.cmd_rx.recv() => match cmd {
                    None | Some(Command::Stop) => return false,
                    // Chưa kết nối: bỏ request (handle đã kiểm tra `is_connected`).
                    Some(Command::Request { .. }) => {}
                },
            }
        }
    }

    /// Phát event; `false` nếu receiver đã bị drop.
    async fn emit(&self, ev: Event) -> bool {
        self.ev_tx.send(ev).await.is_ok()
    }

    async fn connect(
        zalo: &Zalo,
        tls: &Arc<rustls::ClientConfig>,
        timeout: Duration,
        base: &str,
    ) -> Result<Ws> {
        let url = zalo.make_url(base, &[("t", now_ms().to_string())])?;
        let mut req = url
            .as_str()
            .into_client_request()
            .map_err(|e| Error::WebSocket(format!("URL WebSocket: {e}")))?;
        let cookie = {
            let origin = url::Url::parse(ORIGIN).expect("URL hằng hợp lệ");
            let jar = zalo
                .jar
                .lock()
                .map_err(|_| Error::Decode("cookie jar bị khoá hỏng".into()))?;
            jar.get_request_values(&origin)
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join("; ")
        };
        let h = req.headers_mut();
        let ua = HeaderValue::from_str(&zalo.session.user_agent)
            .map_err(|_| Error::Decode("User-Agent không hợp lệ".into()))?;
        h.insert("user-agent", ua);
        h.insert(
            "accept-encoding",
            HeaderValue::from_static("gzip, deflate, br, zstd"),
        );
        h.insert(
            "accept-language",
            HeaderValue::from_static("en-US,en;q=0.9"),
        );
        h.insert("cache-control", HeaderValue::from_static("no-cache"));
        h.insert("pragma", HeaderValue::from_static("no-cache"));
        h.insert("origin", HeaderValue::from_static(ORIGIN));
        // Không gửi `sec-websocket-extensions: permessage-deflate`: tungstenite chưa hỗ trợ,
        // server sẽ nén frame mà ta không giải được.
        if !cookie.is_empty() {
            let v = HeaderValue::from_str(&cookie)
                .map_err(|_| Error::Decode("cookie không hợp lệ cho header".into()))?;
            h.insert("cookie", v);
        }
        let fut = tokio_tungstenite::connect_async_tls_with_config(
            req,
            None,
            false,
            Some(Connector::Rustls(tls.clone())),
        );
        match tokio::time::timeout(timeout, fut).await {
            Err(_) => Err(Error::WebSocket("bắt tay WebSocket quá thời gian".into())),
            Ok(Err(e)) => Err(Error::WebSocket(format!(
                "bắt tay WebSocket: {}",
                ws_error(&e)
            ))),
            Ok(Ok((ws, _resp))) => Ok(ws),
        }
    }

    /// Mở một kết nối và phục vụ tới khi nó kết thúc. Trả kèm thời điểm nhận cipher key.
    async fn connect_and_serve(&mut self, base: &str) -> (End, Option<Instant>) {
        let ws = {
            let connect = Self::connect(&self.zalo, &self.tls, self.opts.connect_timeout, base);
            tokio::pin!(connect);
            loop {
                tokio::select! {
                    r = &mut connect => break r,
                    _ = self.ev_tx.closed() => return (End::Manual, None),
                    cmd = self.cmd_rx.recv() => match cmd {
                        None | Some(Command::Stop) => return (End::Manual, None),
                        Some(Command::Request { .. }) => {}
                    },
                }
            }
        };
        let ws = match ws {
            Ok(ws) => ws,
            Err(e) => {
                let end = End::Closed {
                    code: CLOSE_ABNORMAL,
                    reason: e.to_string(),
                };
                return (end, None);
            }
        };
        let (mut sink, mut stream) = ws.split();
        let own_uid = self.zalo.session.uid.clone();
        let mut cipher_key: Option<String> = None;
        let mut ping: Option<Interval> = None;
        let mut ready_at: Option<Instant> = None;

        let end = loop {
            tokio::select! {
                msg = stream.next() => {
                    let bytes = match msg {
                        None => break End::Closed {
                            code: CLOSE_ABNORMAL,
                            reason: "kết nối bị ngắt".into(),
                        },
                        Some(Err(e)) => break End::Closed {
                            code: CLOSE_ABNORMAL,
                            reason: ws_error(&e),
                        },
                        Some(Ok(Message::Close(frame))) => {
                            let (code, reason) = match frame {
                                Some(f) => (u16::from(f.code), f.reason.to_string()),
                                None => (1005, String::new()),
                            };
                            // tungstenite đã xếp hàng close trả lời; đẩy nó đi.
                            let _ = tokio::time::timeout(Duration::from_secs(2), sink.close()).await;
                            break End::Closed { code, reason };
                        }
                        Some(Ok(Message::Binary(b))) => b,
                        // Text/Ping/Pong: Zalo chỉ dùng binary; ping được tungstenite tự trả lời.
                        Some(Ok(_)) => continue,
                    };
                    let frame = match Frame::decode(&bytes) {
                        Ok(f) => f,
                        Err(e) => {
                            let ev = Event::Error { cmd: 0, sub_cmd: 0, message: e.to_string() };
                            if !self.emit(ev).await {
                                break End::Manual;
                            }
                            continue;
                        }
                    };
                    match handle_frame(&frame, cipher_key.as_deref(), &own_uid) {
                        Action::CipherKey(key) => {
                            cipher_key = Some(key);
                            let period = self.policy.ping_interval;
                            let mut iv = tokio::time::interval_at(Instant::now() + period, period);
                            iv.set_missed_tick_behavior(MissedTickBehavior::Delay);
                            ping = Some(iv);
                            ready_at.get_or_insert_with(Instant::now);
                            self.connected.store(true, Ordering::Release);
                            if !self.emit(Event::Connected).await {
                                break End::Manual;
                            }
                        }
                        Action::Duplicate => break End::Duplicate,
                        Action::Events(events) => {
                            let mut alive = true;
                            for ev in events {
                                if !self.emit(ev).await {
                                    alive = false;
                                    break;
                                }
                            }
                            if !alive {
                                break End::Manual;
                            }
                        }
                    }
                }
                _ = tick(&mut ping) => {
                    let f = Frame::new(1, 2, 1, &json!({ "eventId": now_ms() }));
                    if let Err(e) = sink.send(Message::Binary(f.encode().into())).await {
                        break End::Closed { code: CLOSE_ABNORMAL, reason: ws_error(&e) };
                    }
                }
                cmd = self.cmd_rx.recv() => match cmd {
                    None | Some(Command::Stop) => break End::Manual,
                    Some(Command::Request { cmd, sub_cmd, mut data }) => {
                        if let Value::Object(map) = &mut data {
                            map.insert("req_id".into(), json!(format!("req_{}", self.next_req_id)));
                            self.next_req_id += 1;
                        }
                        let f = Frame::new(1, cmd, sub_cmd, &data);
                        if let Err(e) = sink.send(Message::Binary(f.encode().into())).await {
                            break End::Closed { code: CLOSE_ABNORMAL, reason: ws_error(&e) };
                        }
                    }
                },
                _ = self.ev_tx.closed() => break End::Manual,
            }
        };

        // Chủ động đóng: gửi close frame rồi chờ server đóng (tối đa vài giây).
        let close_code = match end {
            End::Manual => Some(CLOSE_MANUAL),
            End::Duplicate => Some(CLOSE_DUPLICATE),
            End::Closed { .. } => None,
        };
        if let Some(code) = close_code {
            let frame = CloseFrame {
                code: CloseCode::from(code),
                reason: "".into(),
            };
            let _ = tokio::time::timeout(Duration::from_secs(3), async {
                if sink.send(Message::Close(Some(frame))).await.is_ok() {
                    while let Some(Ok(m)) = stream.next().await {
                        if matches!(m, Message::Close(_)) {
                            break;
                        }
                    }
                }
            })
            .await;
        }
        (end, ready_at)
    }
}

/// Chờ nhịp ping kế tiếp; chưa có cipher key thì chờ mãi.
async fn tick(ping: &mut Option<Interval>) {
    match ping {
        Some(iv) => {
            iv.tick().await;
        }
        None => std::future::pending::<()>().await,
    }
}

/// Mô tả lỗi WS ngắn gọn, không kèm URL/header.
fn ws_error(e: &tungstenite::Error) -> String {
    use tungstenite::Error as E;
    match e {
        E::Http(resp) => format!("HTTP {}", resp.status()),
        E::Url(_) => "URL không hợp lệ".into(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_payload_shape() {
        let v = old_payload(None);
        assert_eq!(v, json!({"first": true, "lastId": null, "preIds": []}));
        let v = old_payload(Some("123".into()));
        assert_eq!(v["lastId"], "123");
    }

    #[test]
    fn tls_config_builds() {
        tls_config().unwrap();
    }
}
