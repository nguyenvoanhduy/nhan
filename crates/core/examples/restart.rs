//! DoD Phase 3 (live, **tài khoản phụ**): mở Core hai lần liên tiếp — lần 2 phải khôi phục phiên
//! mà không cần quét QR. Dữ liệu ở `%LOCALAPPDATA%\Nhan\dev\core` (ngoài repo), keyring service
//! `nhan-dev-core`. Phiên lần đầu lấy từ phiên dev của zproto (`examples/live -- login`).
//!
//! ```text
//! cargo run -p nhan-core --example restart
//! ```
//! Chỉ in số lượng, không in tên/nội dung/khoá.

#[path = "../../zproto/tests/common/devstore.rs"]
mod devstore;

use std::time::Duration;

use nhan_core::paths::AppPaths;
use nhan_core::ratelimit::RateLimiter;
use nhan_core::session::SessionStore;
use nhan_core::store::Store;
use nhan_core::{AppEvent, ConnectionState, Core};
use tokio::time::timeout;

type R<T> = Result<T, Box<dyn std::error::Error>>;

fn open(paths: &AppPaths) -> R<Core> {
    paths.ensure()?;
    Ok(Core::with_parts(
        Store::open(&paths.db_path)?,
        SessionStore::new(paths, "nhan-dev-core"),
        RateLimiter::default(),
    ))
}

async fn run_once(paths: &AppPaths, label: &str) -> R<()> {
    let core = open(paths)?;
    let mut rx = core.subscribe();
    let t = std::time::Instant::now();
    if !core.restore().await? {
        return Err("không có phiên lưu".into());
    }
    println!(
        "[{label}] khôi phục phiên OK sau {:?} (không quét QR)",
        t.elapsed()
    );

    let (mut online, mut synced) = (false, false);
    let _ = timeout(Duration::from_secs(60), async {
        while let Ok(ev) = rx.recv().await {
            match ev {
                AppEvent::Connection(ConnectionState::Online) => online = true,
                AppEvent::Connection(ConnectionState::Kicked) => {
                    println!("[{label}] bị đá: đang mở Zalo Web khác");
                    break;
                }
                AppEvent::SyncFinished => synced = true,
                _ => {}
            }
            if online && synced {
                break;
            }
        }
    })
    .await;
    // Chờ thêm chút cho tin cũ (510/511) về.
    tokio::time::sleep(Duration::from_secs(3)).await;
    let convs = core.conversations()?;
    let msgs: usize = convs
        .iter()
        .map(|c| {
            core.messages(&c.id, None, 1000)
                .map(|m| m.len())
                .unwrap_or(0)
        })
        .sum();
    println!(
        "[{label}] realtime={online} đồng_bộ={synced} hội_thoại={} tin={} bạn_bè={} nhóm={}",
        convs.len(),
        msgs,
        core.friends()?.len(),
        core.groups()?.len()
    );
    Ok(())
}

#[tokio::main]
async fn main() -> R<()> {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let paths = AppPaths::at(base.join("Nhan").join("dev").join("core"));
    paths.ensure()?;
    let sessions = SessionStore::new(&paths, "nhan-dev-core");
    if sessions.load()?.is_none() {
        sessions.save(&devstore::load()?)?;
        println!("Đã nhập phiên dev vào SessionStore của Core.");
    }
    drop(sessions);

    run_once(&paths, "lần 1").await?;
    run_once(&paths, "lần 2 (khởi động lại)").await?;
    Ok(())
}
