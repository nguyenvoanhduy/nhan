//! Công cụ kiểm tra live với **tài khoản Zalo phụ**. Không chạy trong CI.
//!
//! ```text
//! cargo run -p zproto --example live -- login    # quét QR, lưu phiên (mã hoá, khoá trong keyring)
//! cargo run -p zproto --example live -- check    # đăng nhập lại bằng phiên đã lưu
//! cargo run -p zproto --example live -- logout   # đăng xuất và xoá phiên đã lưu
//! ```
//!
//! Không in cookie, imei, khoá phiên.

#[path = "../tests/common/devstore.rs"]
mod devstore;

use std::path::PathBuf;

use zproto::{QrEvent, login_cookie, login_qr};

type R<T> = Result<T, Box<dyn std::error::Error>>;

fn qr_path() -> PathBuf {
    std::env::temp_dir().join("nhan-login-qr.png")
}

fn open(path: &PathBuf) {
    #[cfg(windows)]
    let _ = std::process::Command::new("cmd")
        .args(["/C", "start", ""])
        .arg(path)
        .spawn();
    #[cfg(not(windows))]
    let _ = std::process::Command::new("xdg-open").arg(path).spawn();
}

async fn login() -> R<()> {
    let creds = loop {
        let r = login_qr(None, |ev| match ev {
            QrEvent::Generated { png } => {
                let p = qr_path();
                if let Err(e) = std::fs::write(&p, &png) {
                    eprintln!("không ghi được ảnh QR: {e}");
                    return;
                }
                println!("QR_READY {}", p.display());
                println!("Mở Zalo trên điện thoại (tài khoản phụ) → Quét mã QR. Mã hết hạn sau ~100 giây.");
                open(&p);
            }
            QrEvent::Scanned { display_name, .. } => {
                println!("Đã quét bởi: {display_name}. Bấm \"Đăng nhập\" trên điện thoại để xác nhận.");
            }
            QrEvent::Confirmed => println!("Đã xác nhận, đang lấy phiên..."),
        })
        .await;
        match r {
            Ok(c) => break c,
            Err(zproto::Error::QrExpired) => println!("Mã QR hết hạn, tạo mã mới..."),
            Err(e) => return Err(e.into()),
        }
    };
    let _ = std::fs::remove_file(qr_path());

    let zalo = login_cookie(&creds).await?;
    devstore::save(&zalo.credentials()?)?;
    let me = zalo.fetch_account_info().await?;
    println!("ĐĂNG NHẬP OK: {}", me.display_name);
    println!(
        "zpw_type={} zpw_ver={} services={}",
        zalo.session.api_type,
        zalo.session.api_version,
        zalo.session.service_map.len()
    );
    Ok(())
}

async fn check() -> R<()> {
    let creds = devstore::load()?;
    let zalo = login_cookie(&creds).await?;
    let me = zalo.fetch_account_info().await?;
    println!("Phiên còn hiệu lực: {}", me.display_name);
    let ka = zalo.keep_alive().await?;
    println!(
        "keepAlive OK ({} trường)",
        ka.as_object().map_or(0, |o| o.len())
    );
    devstore::save(&zalo.credentials()?)?;
    Ok(())
}

async fn logout() -> R<()> {
    if let Ok(creds) = devstore::load() {
        let zalo = login_cookie(&creds).await?;
        zalo.logout().await?;
    }
    devstore::clear()?;
    println!("Đã đăng xuất và xoá phiên lưu.");
    Ok(())
}

#[tokio::main]
async fn main() {
    let cmd = std::env::args().nth(1).unwrap_or_default();
    let r = match cmd.as_str() {
        "login" => login().await,
        "check" => check().await,
        "logout" => logout().await,
        _ => {
            eprintln!("dùng: live <login|check|logout>");
            std::process::exit(2);
        }
    };
    if let Err(e) = r {
        eprintln!("LỖI: {e}");
        std::process::exit(1);
    }
}
