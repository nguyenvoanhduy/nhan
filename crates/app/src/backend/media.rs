//! Phục vụ ảnh đã cache trên máy cho webview của bản desktop.
//!
//! `Backend::media_src` (bản thật) trả URL tương đối `/nhan-media/<tên tệp>` khi ảnh đã nằm
//! trong thư mục cache của `nhan-core`. Trang của Dioxus desktop có gốc `http://dioxus.index.html/`
//! (Windows) hoặc `dioxus://index.html/` (macOS/Linux), nên URL tương đối đó đi vào asset handler
//! tên `nhan-media` đăng ký bằng [`use_media_protocol`].
//!
//! Gọi **một lần** trong component gốc (vd `use_desktop_shell`):
//! ```ignore
//! crate::backend::media::use_media_protocol();
//! ```
//!
//! An toàn: tên tệp chỉ gồm `[A-Za-z0-9._-]`, không `..`, không dấu phân cách đường dẫn, và phải
//! là tệp thường ngay trong thư mục cache; `Content-Type` theo đuôi tệp; đọc tệp trên luồng riêng.

use std::path::{Path, PathBuf};
use std::sync::RwLock;

use dioxus::desktop::wry::http::{Response, StatusCode};
use dioxus::desktop::{AssetRequest, RequestAsyncResponder, use_asset_handler};
use nhan_core::media::{
    LOCAL_URL_HANDLER, LOCAL_URL_PREFIX, content_type_for, is_safe_cache_name, resolve_cache_file,
};

/// Thư mục cache media của `RealBackend` đang chạy (đặt khi mở dữ liệu).
static MEDIA_DIR: RwLock<Option<PathBuf>> = RwLock::new(None);

/// Đặt thư mục cache để asset handler phục vụ (gọi từ `RealBackend`).
pub(crate) fn set_media_dir(dir: Option<PathBuf>) {
    *MEDIA_DIR.write().unwrap_or_else(|e| e.into_inner()) = dir;
}

fn media_dir() -> Option<PathBuf> {
    MEDIA_DIR.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Đăng ký asset handler `nhan-media` (hook của Dioxus desktop; gọi trong component).
pub fn use_media_protocol() {
    use_asset_handler(LOCAL_URL_HANDLER, handle_request);
}

fn handle_request(req: AssetRequest, responder: RequestAsyncResponder) {
    let method_ok = matches!(req.method().as_str(), "GET" | "HEAD");
    let name = file_name_from_path(req.uri().path()).map(str::to_owned);
    let dir = media_dir();
    // Đọc tệp (tới 20 MB) ngoài luồng giao diện.
    std::thread::spawn(move || {
        let resp = if method_ok {
            build_response(dir.as_deref(), name.as_deref())
        } else {
            status(StatusCode::METHOD_NOT_ALLOWED)
        };
        responder.respond(resp);
    });
}

/// `/nhan-media/<tên>` → `<tên>` nếu tên hợp lệ (một đoạn, không mã hoá %, không `..`).
fn file_name_from_path(path: &str) -> Option<&str> {
    let name = path.strip_prefix(LOCAL_URL_PREFIX)?;
    is_safe_cache_name(name).then_some(name)
}

fn status(code: StatusCode) -> Response<Vec<u8>> {
    let mut r = Response::new(Vec::new());
    *r.status_mut() = code;
    r
}

fn build_response(dir: Option<&Path>, name: Option<&str>) -> Response<Vec<u8>> {
    let Some(name) = name else {
        return status(StatusCode::BAD_REQUEST);
    };
    let Some(path) = dir.and_then(|d| resolve_cache_file(d, name)) else {
        return status(StatusCode::NOT_FOUND);
    };
    match std::fs::read(&path) {
        Ok(bytes) => Response::builder()
            .status(StatusCode::OK)
            .header("Content-Type", content_type_for(name))
            .header("Cache-Control", "private, max-age=31536000, immutable")
            .header("X-Content-Type-Options", "nosniff")
            .body(bytes)
            .unwrap_or_else(|_| status(StatusCode::INTERNAL_SERVER_ERROR)),
        Err(_) => status(StatusCode::NOT_FOUND),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_parsing_rejects_traversal() {
        assert_eq!(
            file_name_from_path("/nhan-media/abc123.jpg"),
            Some("abc123.jpg")
        );
        for bad in [
            "/nhan-media/",
            "/nhan-media/../nhan.db",
            "/nhan-media/..%2Fnhan.db",
            "/nhan-media/a/b.jpg",
            "/nhan-media/a\\b.jpg",
            "/nhan-media/.hidden",
            "/other/abc.jpg",
            "nhan-media/abc.jpg",
        ] {
            assert_eq!(file_name_from_path(bad), None, "{bad}");
        }
    }

    #[test]
    fn serves_only_cache_files() {
        let dir = std::env::temp_dir().join(format!("nhan-media-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.png"), b"PNGDATA").unwrap();
        let ok = build_response(Some(&dir), Some("a.png"));
        assert_eq!(ok.status(), StatusCode::OK);
        assert_eq!(ok.headers()["Content-Type"], "image/png");
        assert_eq!(ok.body(), b"PNGDATA");
        assert_eq!(
            build_response(Some(&dir), Some("b.png")).status(),
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            build_response(None, Some("a.png")).status(),
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            build_response(Some(&dir), None).status(),
            StatusCode::BAD_REQUEST
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
