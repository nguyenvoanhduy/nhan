//! Kiểm tra hai chiều với điện thoại (DoD Phase 2) bằng tài khoản phụ.
//!
//! ```text
//! cargo run -p zproto --example roundtrip -- [số_giây_chờ=300]
//! ```
//! Người dùng nhắn từ tài khoản chính sang tài khoản phụ một tin có chứa `nhan test`.
//! Listener nhận realtime → trả lời ĐÚNG 1 tin vào chính hội thoại đó → điện thoại phải thấy.
//! Tin không chứa từ khoá bị bỏ qua (không trả lời, không in nội dung).

#[path = "../tests/common/devstore.rs"]
mod devstore;

use std::time::Duration;

use tokio::time::{Instant, timeout_at};
use zproto::{Event, ListenOptions, ThreadType, login_cookie};

const KEYWORD: &str = "nhan test";

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let secs: u64 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(300);
    let zalo = login_cookie(&devstore::load()?).await?;
    let (listener, mut rx) = zalo.listen(ListenOptions::default())?;
    let deadline = Instant::now() + Duration::from_secs(secs);

    while let Ok(Some(ev)) = timeout_at(deadline, rx.recv()).await {
        match ev {
            Event::Connected => {
                println!("ĐÃ KẾT NỐI realtime. CHỜ tin chứa \"{KEYWORD}\" ({secs}s)...")
            }
            Event::Message { thread_type, msg } => {
                let me = zalo.own_id();
                if msg.is_self(me) {
                    println!("(tin của chính tài khoản phụ — bỏ qua)");
                    continue;
                }
                let text = msg.text().unwrap_or_default().to_lowercase();
                if thread_type != ThreadType::User || !text.contains(KEYWORD) {
                    println!("(bỏ qua 1 tin không chứa từ khoá)");
                    continue;
                }
                println!(
                    "NHẬN REALTIME: tin 1-1 chứa từ khoá (loại {}).",
                    msg.msg_type
                );
                let thread = msg.thread_id(thread_type, me).to_owned();
                zalo.send_message(
                    "Nhắn đã nhận tin của bạn qua realtime ✓ (tin trả lời tự động từ code Rust)",
                    Some(&msg),
                    &thread,
                    ThreadType::User,
                )
                .await?;
                println!("ĐÃ TRẢ LỜI 1 tin vào hội thoại đó — kiểm tra trên điện thoại.");
                break;
            }
            Event::DuplicateConnection => {
                println!("BỊ ĐÁ: có Zalo Web khác đang mở cho tài khoản này.");
                break;
            }
            Event::Disconnected { code, .. } => println!("mất kết nối (code {code})"),
            _ => {}
        }
    }
    listener.stop();
    listener.join().await;
    Ok(())
}
