//! Test live gửi ảnh/tệp/sticker — tài khoản PHỤ, chạy tay:
//! `cargo test -p zproto --test live_upload -- --ignored --test-threads=1`.
//!
//! Chỉ gửi vào "Cloud của tôi" (`send2me_id`) của chính tài khoản: 1 ảnh PNG 64×64 sinh trong
//! code, 1 tệp chữ ~1 KB, 1 sticker; thu hồi lại ngay. Chỉ in ok / mã lỗi / id tin của mình.
//!
//! Tệp thường cần WebSocket (`file_done`) nên tách riêng `text_file_with_ws_my_cloud`: mở
//! listener sẽ đá kết nối realtime của app Nhắn/Zalo Web cùng tài khoản — chỉ chạy khi chúng tắt.

mod common;

use std::io::Write;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use zproto::api::{FileDoneWaiters, MessageRef, Uploaded};
use zproto::{Event, ListenOptions, ThreadType, Zalo};

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default()
}

fn report<T>(step: &str, r: &zproto::Result<T>) -> bool {
    match r {
        Ok(_) => println!("{step}: ok"),
        Err(zproto::Error::Api { code, .. }) => println!("{step}: lỗi Zalo {code}"),
        Err(e) => println!("{step}: lỗi {e}"),
    }
    r.is_ok()
}

async fn pause() {
    tokio::time::sleep(Duration::from_millis(1500)).await;
}

/// PNG RGB 64×64 một màu (zlib qua flate2, CRC qua `flate2::Crc`).
fn solid_png(w: u32, h: u32, rgb: [u8; 3]) -> Vec<u8> {
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend((data.len() as u32).to_be_bytes());
        let mut crc = flate2::Crc::new();
        crc.update(kind);
        crc.update(data);
        out.extend(kind);
        out.extend(data);
        out.extend(crc.sum().to_be_bytes());
    }
    // Mỗi dòng: byte filter 0 (None) + w điểm ảnh RGB.
    let row: Vec<u8> = std::iter::once(0)
        .chain(std::iter::repeat_n(rgb, w as usize).flatten())
        .collect();
    let raw = row.repeat(h as usize);
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    z.write_all(&raw).unwrap();
    let idat = z.finish().unwrap();
    let mut ihdr = Vec::new();
    ihdr.extend(w.to_be_bytes());
    ihdr.extend(h.to_be_bytes());
    ihdr.extend([8, 2, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &idat);
    chunk(&mut out, b"IEND", &[]);
    out
}

async fn undo(zalo: &Zalo, step: &str, r: &MessageRef, thread: &str) -> bool {
    pause().await;
    report(step, &zalo.undo(r, thread, ThreadType::User).await)
}

/// Đăng nhập phiên dev; trả cả thread "Cloud của tôi" (dừng nếu không có).
async fn login() -> (Zalo, String) {
    let creds = common::devstore::load().expect("phiên đã lưu");
    let zalo = zproto::login_cookie(&creds).await.expect("login cookie");
    let Some(thread) = zalo.session.send2me_id.clone() else {
        panic!("tài khoản không có send2me_id — dừng để không gửi nhầm");
    };
    (zalo, thread)
}

/// Ảnh PNG + sticker (không cần WebSocket).
#[tokio::test(flavor = "multi_thread")]
#[ignore = "cần phiên Zalo thật (tài khoản phụ)"]
async fn image_and_sticker_my_cloud() {
    let (zalo, thread) = login().await;
    let kind = ThreadType::User;
    let limits = zalo.share_file_limits();
    println!(
        "sharefile: max_file={} max_size={}MB chunk={} restricted={}",
        limits.max_file,
        limits.max_size / (1024 * 1024),
        limits.chunk_size,
        limits.restricted_ext.len()
    );
    let mut ok = true;

    // 1. Ảnh PNG 64×64.
    let png = solid_png(64, 64, [0x2E, 0x86, 0xDE]);
    let cid = now_ms();
    let up = zalo
        .upload_attachment("nhan-test.png", &png, &thread, kind, cid)
        .await;
    ok &= report("upload ảnh", &up);
    if let Ok(Uploaded::Image(img)) = &up {
        println!(
            "ảnh: photoId có={} url có={} {}x{}",
            !img.photo_id.is_empty(),
            !img.normal_url.is_empty(),
            img.width,
            img.height
        );
        pause().await;
        let sent = zalo.send_image(img, "", &thread, kind, cid).await;
        ok &= report("send_image", &sent);
        if let Ok(r) = &sent {
            println!("ảnh: msgId={} cliMsgId={}", r.msg_id, r.cli_msg_id);
            ok &= undo(&zalo, "undo ảnh", r, &thread).await;
        }
    }

    // 2. Sticker.
    pause().await;
    let ids = zalo.get_stickers("haha").await;
    ok &= report("get_stickers", &ids);
    if let Ok(ids) = ids
        && let Some(&first) = ids.first()
    {
        let detail = zalo.get_stickers_detail(&[first]).await;
        ok &= report("get_stickers_detail", &detail);
        if let Ok(d) = detail
            && let Some(d) = d.first()
        {
            pause().await;
            let sent = zalo
                .send_sticker_with_client_id(d.id, d.cate_id, d.kind, &thread, kind, now_ms())
                .await;
            ok &= report("send_sticker", &sent);
            if let Ok(r) = &sent {
                println!("sticker: msgId={} cliMsgId={}", r.msg_id, r.cli_msg_id);
                ok &= undo(&zalo, "undo sticker", r, &thread).await;
            }
        }
    }

    assert!(ok, "có bước thất bại, xem log ở trên");
}

/// Tệp chữ ~1 KB: mở WebSocket để nhận `file_done` rồi gửi. CHỈ chạy khi app Nhắn (cùng tài
/// khoản) đang tắt — WebSocket mới sẽ đá kết nối realtime của app.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "cần phiên Zalo thật (tài khoản phụ) và app Nhắn đang tắt"]
async fn text_file_with_ws_my_cloud() {
    let (zalo, thread) = login().await;
    let kind = ThreadType::User;
    let mut ok = true;

    let waiters = Arc::new(FileDoneWaiters::new());
    let (listener, mut rx) = zalo.listen(ListenOptions::default()).expect("listen");
    let w = waiters.clone();
    tokio::spawn(async move {
        while let Some(ev) = rx.recv().await {
            if let Event::FileDone { file_id, file_url } = ev {
                w.notify(&file_id, &file_url);
            }
        }
    });
    tokio::time::sleep(Duration::from_secs(3)).await;

    let text = "Nhắn test — tệp thử nghiệm.\n".repeat(36);
    let cid = now_ms();
    let up = zalo
        .upload_attachment("nhan-test.txt", text.as_bytes(), &thread, kind, cid)
        .await;
    ok &= report("upload tệp", &up);
    if let Ok(Uploaded::File(p)) = &up {
        println!(
            "tệp: fileId có={} clientFileId khớp={}",
            !p.file_id.is_empty(),
            p.client_file_id == cid.to_string()
        );
        let url = waiters.wait(&p.file_id, Duration::from_secs(60)).await;
        ok &= report("chờ file_done", &url);
        if let Ok(url) = url {
            let f = p.clone().complete(url);
            pause().await;
            let sent = zalo.send_file(&f, &thread, kind).await;
            ok &= report("send_file", &sent);
            if let Ok(r) = &sent {
                println!("tệp: msgId={} cliMsgId={}", r.msg_id, r.cli_msg_id);
                ok &= undo(&zalo, "undo tệp", r, &thread).await;
            }
        }
    }
    listener.stop();
    assert!(ok, "có bước thất bại, xem log ở trên");
}

#[test]
fn generated_png_is_readable() {
    let png = solid_png(64, 64, [1, 2, 3]);
    let i = zproto::api::image_info(&png).unwrap();
    assert_eq!((i.width, i.height), (64, 64));
}
