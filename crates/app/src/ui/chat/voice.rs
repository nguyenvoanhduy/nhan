//! Tin nhắn thoại (Phase 6.6): ghi âm trong ô soạn tin và trình phát trong bong bóng.
//!
//! Ghi âm: `getUserMedia` + `MediaRecorder` qua `document::eval`. Ưu tiên AAC trong MP4
//! (`audio/mp4;codecs=mp4a.40.2` — định dạng Zalo dùng, Edge WebView2 thường hỗ trợ), không có thì
//! Opus trong WebM. JS gửi về Rust `["started", mime]`, `["level", 0..1]` (mức âm cho thanh sóng),
//! rồi `["done", mime, ms, base64]` / `["cancelled"]` / `["error", tên lỗi]`. Rust điều khiển qua
//! hàm toàn cục `window.__nhanRec("stop" | "cancel")`; mỗi lượt ghi có một `token` để lượt cũ
//! (component đã huỷ trước khi micro kịp mở) tự dừng.
//!
//! Phát: thẻ `<audio>` ẩn; bấm phát chạy một đoạn JS gửi tiến độ ~8 lần/giây tới khi dừng/hết.

use std::sync::atomic::{AtomicU64, Ordering};

use dioxus::prelude::*;
use shared::model::{OutgoingFile, SendStatus, ThreadKind};

use super::scroll_to_bottom;
use crate::icons::{I, Icon};
use crate::ui::format::duration;
use crate::ui::state::{use_backend, use_ui};
use crate::util::{base64_decode, js_str, local, now, now_ms, sleep};

/// Ghi tối đa 5 phút (tự dừng và gửi).
pub const MAX_VOICE_MS: i64 = 5 * 60 * 1000;
/// Ngắn hơn thế này coi như bấm nhầm.
const MIN_VOICE_MS: u64 = 800;
/// Số cột của thanh mức âm khi ghi.
const LEVEL_BARS: usize = 36;
/// Số cột sóng âm của trình phát.
const WAVE_BARS: usize = 30;

static NEXT_TOKEN: AtomicU64 = AtomicU64::new(1);

/// Thứ tự định dạng thử với `MediaRecorder.isTypeSupported`.
pub const RECORD_TYPES: [&str; 4] = [
    "audio/mp4;codecs=mp4a.40.2",
    "audio/mp4",
    "audio/webm;codecs=opus",
    "audio/webm",
];

fn record_js(token: u64) -> String {
    let types = RECORD_TYPES
        .iter()
        .map(|t| js_str(t))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        r#"
const TOK = {token};
window.__nhanRecTok = TOK;
if (!navigator.mediaDevices || !navigator.mediaDevices.getUserMedia || !window.MediaRecorder) {{
  dioxus.send(["error", "NotSupportedError"]); return;
}}
let stream;
try {{
  stream = await navigator.mediaDevices.getUserMedia({{ audio: {{ echoCancellation: true, noiseSuppression: true }} }});
}} catch (e) {{
  dioxus.send(["error", String((e && e.name) || e)]); return;
}}
const quit = () => stream.getTracks().forEach((t) => t.stop());
if (window.__nhanRecTok !== TOK) {{ quit(); dioxus.send(["cancelled"]); return; }}
const mime = [{types}].find((t) => MediaRecorder.isTypeSupported(t)) || "";
let rec;
try {{
  rec = new MediaRecorder(stream, mime ? {{ mimeType: mime, audioBitsPerSecond: 64000 }} : undefined);
}} catch (e) {{
  quit(); dioxus.send(["error", "NotSupportedError"]); return;
}}
const chunks = [];
rec.ondataavailable = (e) => {{ if (e.data && e.data.size) chunks.push(e.data); }};
const stopped = new Promise((ok) => (rec.onstop = ok));
const cmd = new Promise((ok) => (window.__nhanRec = ok));
rec.start(250);
const t0 = performance.now();
dioxus.send(["started", rec.mimeType || mime]);
let ctx = null, iv = null;
try {{
  ctx = new AudioContext();
  if (ctx.state === "suspended") ctx.resume().catch(() => {{}});
  const an = ctx.createAnalyser();
  an.fftSize = 512;
  ctx.createMediaStreamSource(stream).connect(an);
  const buf = new Uint8Array(an.fftSize);
  iv = setInterval(() => {{
    an.getByteTimeDomainData(buf);
    let p = 0;
    for (const x of buf) p = Math.max(p, Math.abs(x - 128));
    dioxus.send(["level", String(Math.min(1, p / 64))]);
  }}, 120);
}} catch (_) {{}}
const what = await cmd;
window.__nhanRec = null;
const dur = Math.round(performance.now() - t0);
if (iv) clearInterval(iv);
if (ctx) ctx.close();
rec.stop();
await stopped;
quit();
if (what !== "stop") {{ dioxus.send(["cancelled"]); return; }}
const type = rec.mimeType || mime || "audio/webm";
const blob = new Blob(chunks, {{ type }});
const b64 = await new Promise((ok) => {{
  const r = new FileReader();
  r.onload = () => ok(String(r.result).split(",")[1] || "");
  r.onerror = () => ok("");
  r.readAsDataURL(blob);
}});
dioxus.send(["done", type, String(dur), b64]);
"#
    )
}

/// Dừng ghi (gửi) / huỷ lượt ghi đang chạy.
fn command(cmd: &str) {
    let clear = if cmd == "cancel" {
        "window.__nhanRecTok = 0;"
    } else {
        ""
    };
    let _ = document::eval(&format!(
        "{clear} if (window.__nhanRec) window.__nhanRec({});",
        js_str(cmd)
    ));
}

/// Câu báo lỗi micro theo tên lỗi DOM.
pub fn mic_error(name: &str) -> String {
    match name {
        "NotAllowedError" | "SecurityError" | "PermissionDeniedError" => {
            "Nhắn chưa được phép dùng micro — hãy cho phép truy cập micro rồi thử lại".into()
        }
        "NotFoundError" | "OverconstrainedError" | "DevicesNotFoundError" => {
            "Không tìm thấy micro trên máy".into()
        }
        "NotReadableError" | "AbortError" => "Micro đang bị ứng dụng khác sử dụng".into(),
        "NotSupportedError" => "Thiết bị này không hỗ trợ ghi âm".into(),
        other => format!("Không ghi âm được ({other})"),
    }
}

/// Tệp gửi đi từ bản ghi: MIME gốc (bỏ `;codecs=`) và đuôi tệp tương ứng.
pub fn voice_file(recorded_mime: &str, bytes: Vec<u8>) -> OutgoingFile {
    let base = recorded_mime
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let (mime, ext) = match base.as_str() {
        "audio/mp4" | "audio/x-m4a" | "audio/aac" => ("audio/mp4", "m4a"),
        "audio/ogg" => ("audio/ogg", "ogg"),
        "audio/wav" => ("audio/wav", "wav"),
        _ => ("audio/webm", "webm"),
    };
    let t = local(now());
    OutgoingFile {
        name: format!(
            "tin-nhan-thoai-{}{:02}{:02}-{:02}{:02}{:02}.{ext}",
            t.year(),
            u8::from(t.month()),
            t.day(),
            t.hour(),
            t.minute(),
            t.second()
        ),
        bytes,
        mime: Some(mime.into()),
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Rec {
    /// Đang xin quyền / mở micro.
    Starting,
    Recording {
        since: i64,
    },
    /// Đã dừng, đang lấy dữ liệu để gửi.
    Finishing,
}

/// Thanh ghi âm (thay ô nhập chữ khi đang ghi): huỷ, đồng hồ, mức âm, gửi. Tự dừng-gửi sau
/// 5 phút; component bị huỷ (đổi hội thoại...) thì huỷ bản ghi.
#[component]
pub fn VoiceRecorder(id: String, kind: ThreadKind, active: Signal<bool>) -> Element {
    let backend = use_backend();
    let ui = use_ui();
    let mut active = active;
    let mut state = use_signal(|| Rec::Starting);
    let mut levels = use_signal(|| vec![0f32; LEVEL_BARS]);
    let mut elapsed = use_signal(|| 0i64);
    let token = use_hook(|| NEXT_TOKEN.fetch_add(1, Ordering::Relaxed));
    use_drop(|| command("cancel"));

    use_future(move || {
        let (backend, id) = (backend.clone(), id.clone());
        async move {
            let mut eval = document::eval(&record_js(token));
            while let Ok(msg) = eval.recv::<Vec<String>>().await {
                match msg.first().map(String::as_str) {
                    Some("started") => state.set(Rec::Recording { since: now_ms() }),
                    Some("level") => {
                        let v = msg
                            .get(1)
                            .and_then(|v| v.parse::<f32>().ok())
                            .unwrap_or(0.0);
                        let mut l = levels.write();
                        l.remove(0);
                        l.push(v.clamp(0.0, 1.0));
                    }
                    Some("error") => {
                        ui.toast(mic_error(msg.get(1).map_or("", String::as_str)));
                        active.set(false);
                        return;
                    }
                    Some("done") => {
                        let mime = msg.get(1).cloned().unwrap_or_default();
                        let ms = msg.get(2).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
                        let bytes = msg
                            .get(3)
                            .and_then(|b| base64_decode(b))
                            .unwrap_or_default();
                        active.set(false);
                        if bytes.is_empty() {
                            ui.toast("Không lấy được bản ghi âm");
                        } else if ms < MIN_VOICE_MS {
                            ui.toast("Tin nhắn thoại quá ngắn — giữ ghi lâu hơn một chút");
                        } else {
                            let file = voice_file(&mime, bytes);
                            let (backend, id) = (backend.clone(), id.clone());
                            ui.spawn_app(async move {
                                let res = backend.send_voice(&id, kind, file, ms).await;
                                scroll_to_bottom();
                                if let Err(e) = res {
                                    ui.toast(e);
                                }
                            });
                        }
                        return;
                    }
                    _ => {
                        // "cancelled"
                        active.set(false);
                        return;
                    }
                }
            }
        }
    });

    // Đồng hồ + giới hạn 5 phút.
    use_future(move || async move {
        loop {
            sleep(250).await;
            let cur = *state.peek();
            if let Rec::Recording { since } = cur {
                let e = now_ms() - since;
                elapsed.set(e);
                if e >= MAX_VOICE_MS {
                    state.set(Rec::Finishing);
                    command("stop");
                    ui.notice("Đã đạt giới hạn 5 phút — đang gửi tin nhắn thoại");
                }
            }
        }
    });

    let cancel = move |_| {
        command("cancel");
        active.set(false);
    };
    let send = move |_| {
        if matches!(*state.peek(), Rec::Recording { .. }) {
            state.set(Rec::Finishing);
            command("stop");
        }
    };
    let st = state();
    let secs = (elapsed() / 1000).max(0) as u64;
    let label = duration(secs * 1000);
    let max = duration(MAX_VOICE_MS as u64);
    rsx! {
        div { class: "flex items-center gap-3 px-3 py-2.5", "data-testid": "voice-recorder",
            button {
                class: "flex h-9 w-9 shrink-0 items-center justify-center rounded-full text-gray-500 hover:bg-red-50 hover:text-red-600",
                title: "Huỷ ghi âm",
                onclick: cancel,
                Icon { name: I::Trash, size: 18 }
            }
            div { class: "flex h-10 min-w-0 flex-1 items-center gap-3 rounded-full bg-primary-soft px-4 text-primary",
                match st {
                    Rec::Starting => rsx! {
                        Icon { name: I::Spinner, size: 16 }
                        span { class: "text-[13.5px] font-medium", "Đang mở micro…" }
                    },
                    Rec::Finishing => rsx! {
                        Icon { name: I::Spinner, size: 16 }
                        span { class: "text-[13.5px] font-medium", "Đang xử lý bản ghi…" }
                    },
                    Rec::Recording { .. } => rsx! {
                        span { class: "relative flex h-2.5 w-2.5 shrink-0",
                            span { class: "absolute inline-flex h-full w-full animate-ping rounded-full bg-red-500 opacity-60" }
                            span { class: "relative inline-flex h-2.5 w-2.5 rounded-full bg-red-500" }
                        }
                        span { class: "shrink-0 text-[14px] font-semibold tabular-nums", "{label}" }
                        span { class: "flex h-7 min-w-0 flex-1 items-center justify-center gap-[3px] overflow-hidden",
                            for (i, v) in levels().into_iter().enumerate() {
                                span {
                                    key: "{i}",
                                    class: "w-[3px] shrink-0 rounded-full bg-primary/70 transition-[height] duration-100",
                                    style: "height:{3.0 + v * 22.0:.1}px",
                                }
                            }
                        }
                        span { class: "shrink-0 text-[12px] tabular-nums text-primary/70", "tối đa {max}" }
                    },
                }
            }
            button {
                class: "flex h-9 shrink-0 items-center gap-1.5 rounded-full bg-primary px-4 text-[14px] font-semibold text-white hover:bg-primary-dark disabled:opacity-50",
                title: "Dừng và gửi",
                disabled: !matches!(st, Rec::Recording { .. }),
                onclick: send,
                Icon { name: I::Send, size: 16 }
                "Gửi"
            }
        }
    }
}

fn toggle_js(el_id: &str) -> String {
    format!(
        r#"
const a = document.getElementById({id});
if (!a) return;
if (!a.paused) {{ a.pause(); return; }}
document.querySelectorAll("audio[data-voice]").forEach((x) => {{ if (x !== a) x.pause(); }});
const dur = () => String(isFinite(a.duration) ? a.duration : 0);
try {{ await a.play(); }} catch (e) {{ dioxus.send(["error", String((e && e.name) || e), "0"]); return; }}
await new Promise((done) => {{
  const send = (k) => dioxus.send([k, String(a.currentTime), dur()]);
  const iv = setInterval(() => send("t"), 120);
  const fin = (k) => {{
    clearInterval(iv);
    a.removeEventListener("pause", onPause);
    a.removeEventListener("error", onErr);
    send(k);
    done();
  }};
  const onPause = () => fin(a.ended ? "end" : "pause");
  const onErr = () => fin("error");
  a.addEventListener("pause", onPause);
  a.addEventListener("error", onErr);
  send("t");
}});
"#,
        id = js_str(el_id)
    )
}

/// Chiều cao (px) các cột sóng âm trang trí — cố định theo id tin.
fn wave(seed: &str) -> Vec<u32> {
    let mut h: u32 = seed.bytes().fold(2166136261u32, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(16777619)
    });
    (0..WAVE_BARS)
        .map(|i| {
            h ^= h << 13;
            h ^= h >> 17;
            h ^= h << 5;
            // Giữa cao, hai đầu thấp cho tự nhiên.
            let mid = WAVE_BARS as f32 / 2.0;
            let shape = 1.0 - ((i as f32 - mid).abs() / mid) * 0.5;
            (4.0 + (h % 17) as f32 * shape) as u32
        })
        .collect()
}

/// Trình phát tin nhắn thoại: phát/tạm dừng, sóng âm (bấm để tua), thời gian.
#[component]
pub fn VoicePlayer(
    msg_id: String,
    url: String,
    duration_ms: Option<u64>,
    status: SendStatus,
) -> Element {
    let ui = use_ui();
    let mut playing = use_signal(|| false);
    // Vị trí / độ dài (giây) đọc từ thẻ <audio>.
    let mut pos = use_signal(|| 0f64);
    let mut total = use_signal(|| duration_ms.map(|d| d as f64 / 1000.0).unwrap_or(0.0));
    let el_id = format!("voice-{msg_id}");
    let ready = !url.is_empty();
    let bars = wave(&msg_id);

    let toggle = {
        let el_id = el_id.clone();
        move |_: MouseEvent| {
            if !ready {
                return;
            }
            let js = toggle_js(&el_id);
            spawn(async move {
                let mut ev = document::eval(&js);
                while let Ok(v) = ev.recv::<Vec<String>>().await {
                    let num =
                        |i: usize| v.get(i).and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.0);
                    let d = num(2);
                    if d > 0.0 {
                        total.set(d);
                    }
                    match v.first().map(String::as_str) {
                        Some("t") => {
                            playing.set(true);
                            pos.set(num(1));
                        }
                        Some("pause") => {
                            playing.set(false);
                            pos.set(num(1));
                        }
                        Some("end") => {
                            playing.set(false);
                            pos.set(0.0);
                        }
                        _ => {
                            playing.set(false);
                            ui.toast("Không phát được tin nhắn thoại");
                        }
                    }
                }
            });
        }
    };
    let seek = {
        let el_id = el_id.clone();
        move |e: MouseEvent| {
            e.stop_propagation();
            if !ready {
                return;
            }
            let x = e.client_coordinates().x;
            let js = format!(
                "const a = document.getElementById({id}); const w = document.getElementById({wid}); \
                 if (!a || !w) return -1; const r = w.getBoundingClientRect(); \
                 const f = Math.min(1, Math.max(0, ({x} - r.left) / r.width)); \
                 const d = isFinite(a.duration) && a.duration > 0 ? a.duration : {fallback}; \
                 if (d > 0) {{ try {{ a.currentTime = f * d; }} catch (_) {{}} }} return f * d;",
                id = js_str(&el_id),
                wid = js_str(&format!("{el_id}-wave")),
                fallback = *total.peek(),
            );
            spawn(async move {
                match document::eval(&js).join::<f64>().await {
                    Ok(t) if t >= 0.0 => pos.set(t),
                    _ => {}
                }
            });
        }
    };

    let t = total();
    let frac = if t > 0.0 {
        (pos() / t).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let played = (frac * WAVE_BARS as f64).round() as usize;
    let shown = if playing() || pos() > 0.0 {
        duration((pos() * 1000.0) as u64)
    } else if t > 0.0 {
        duration((t * 1000.0) as u64)
    } else {
        "--:--".into()
    };
    rsx! {
        div { class: "flex w-[260px] max-w-full items-center gap-2.5 py-0.5", "data-voice-msg": "{msg_id}",
            if ready {
                audio { id: "{el_id}", "data-voice": "1", class: "hidden", src: "{url}", preload: "none" }
            }
            button {
                class: "flex h-9 w-9 shrink-0 items-center justify-center rounded-full bg-primary text-white transition hover:bg-primary-dark disabled:opacity-60",
                class: if !playing() { "pl-0.5" },
                title: if playing() { "Tạm dừng" } else { "Nghe tin nhắn thoại" },
                disabled: !ready,
                onclick: toggle,
                if !ready && status == SendStatus::Pending {
                    Icon { name: I::Spinner, size: 16 }
                } else if playing() {
                    Icon { name: I::Pause, size: 16 }
                } else {
                    Icon { name: I::Play, size: 16 }
                }
            }
            div {
                id: "{el_id}-wave",
                class: "flex h-7 min-w-0 flex-1 items-center gap-[2px]",
                class: if ready { "cursor-pointer" },
                title: if ready { "Bấm để tua" } else { "" },
                onclick: seek,
                for (i, h) in bars.into_iter().enumerate() {
                    span {
                        key: "{i}",
                        class: "w-[3px] shrink-0 rounded-full",
                        class: if i < played { "bg-primary" } else { "bg-primary/30" },
                        style: "height:{h}px",
                    }
                }
            }
            span { class: "shrink-0 text-[12px] tabular-nums text-gray-600", "{shown}" }
            if status == SendStatus::Failed {
                span { class: "shrink-0 text-red-600", title: "Gửi không thành công",
                    Icon { name: I::Alert, size: 15 }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_file_names() {
        let f = voice_file("audio/mp4;codecs=mp4a.40.2", vec![1, 2]);
        assert_eq!(f.mime.as_deref(), Some("audio/mp4"));
        assert!(f.name.starts_with("tin-nhan-thoai-") && f.name.ends_with(".m4a"));
        let f = voice_file("audio/webm;codecs=opus", vec![1]);
        assert_eq!(f.mime.as_deref(), Some("audio/webm"));
        assert!(f.name.ends_with(".webm"));
        assert!(mic_error("NotAllowedError").contains("micro"));
        let w = wave("m1");
        assert_eq!(w.len(), WAVE_BARS);
        assert_eq!(w, wave("m1"));
        assert!(w.iter().all(|h| (4..=21).contains(h)));
    }
}
