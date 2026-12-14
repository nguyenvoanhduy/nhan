//! Media trên máy: cache ảnh / thumbnail theo URL, lưu tệp về thư mục Tải về, mở thư mục chứa.
//!
//! - Tệp cache: `<media_cache_dir>/<sha256(url) hex>.<đuôi>` (đuôi lấy từ URL nếu là đuôi ảnh
//!   quen thuộc, không thì `jpg`). Giao diện desktop đọc qua URL cục bộ
//!   [`LOCAL_URL_PREFIX`]`<tên tệp>` do `app` phục vụ (asset handler của Dioxus).
//! - Tải nền: tối đa [`MAX_CONCURRENT_DOWNLOADS`] tệp cùng lúc, mỗi URL chỉ một lượt (bỏ trùng),
//!   mỗi tệp ≤ [`MAX_CACHE_FILE_BYTES`]. Tải xong → `AppEvent::MediaCached { url }`.
//! - Lỗi tải chỉ ghi log (không kèm URL — URL media có chữ ký); thử lại sau [`RETRY_AFTER`].

use std::collections::{HashMap, HashSet};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use tokio::sync::Semaphore;
use zproto::media::{MediaClient, is_http_url};

use crate::bus::{AppEvent, EventBus};
use crate::{Error, Result};

/// Tiền tố URL cục bộ (đường dẫn tương đối với trang của webview; tên asset handler là
/// [`LOCAL_URL_HANDLER`]).
pub const LOCAL_URL_PREFIX: &str = "/nhan-media/";
/// Tên asset handler của Dioxus desktop phục vụ [`LOCAL_URL_PREFIX`].
pub const LOCAL_URL_HANDLER: &str = "nhan-media";
/// Dung lượng tối đa một tệp cache.
pub const MAX_CACHE_FILE_BYTES: u64 = 20 * 1024 * 1024;
/// Dung lượng tối đa khi "Lưu về máy".
pub const MAX_SAVE_FILE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// Số lượt tải cache chạy song song.
pub const MAX_CONCURRENT_DOWNLOADS: usize = 3;
/// Tải lỗi thì đợi bao lâu mới thử lại cùng URL.
pub const RETRY_AFTER: Duration = Duration::from_secs(600);

/// Đuôi ảnh được giữ nguyên từ URL.
const IMAGE_EXTS: &[&str] = &["jpg", "jpeg", "png", "gif", "webp", "bmp"];

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Đuôi (chữ thường) của đoạn cuối đường dẫn URL (bỏ query / fragment).
fn url_extension(url: &str) -> Option<String> {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let last = path.rsplit('/').next()?;
    let (_, ext) = last.rsplit_once('.')?;
    let ext = ext.to_ascii_lowercase();
    (!ext.is_empty() && ext.len() <= 5 && ext.chars().all(|c| c.is_ascii_alphanumeric()))
        .then_some(ext)
}

/// Tên tệp cache của `url`: `<sha256 hex>.<đuôi ảnh>` (mặc định `jpg`).
pub fn cache_file_name(url: &str) -> String {
    let url = url.trim();
    let hash = hex::encode(Sha256::digest(url.as_bytes()));
    let ext = url_extension(url)
        .filter(|e| IMAGE_EXTS.contains(&e.as_str()))
        .unwrap_or_else(|| "jpg".to_owned());
    format!("{hash}.{ext}")
}

/// Tên tệp cache hợp lệ: chỉ `[A-Za-z0-9._-]`, không `..`, không bắt đầu bằng `.`, ≤ 100 ký
/// tự. Dùng để kiểm tra đầu vào của asset handler.
pub fn is_safe_cache_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 100
        && !name.starts_with('.')
        && !name.contains("..")
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// `Content-Type` theo đuôi tệp cache.
pub fn content_type_for(name: &str) -> &'static str {
    match name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .as_deref()
    {
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("png") => "image/png",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("bmp") => "image/bmp",
        Some("mp4") => "video/mp4",
        _ => "application/octet-stream",
    }
}

/// Tệp cache `name` trong `dir` nếu tên hợp lệ và là tệp thường (không theo symlink).
pub fn resolve_cache_file(dir: &Path, name: &str) -> Option<PathBuf> {
    if !is_safe_cache_name(name) {
        return None;
    }
    let path = dir.join(name);
    std::fs::symlink_metadata(&path)
        .ok()
        .filter(|m| m.is_file())
        .map(|_| path)
}

/// `Content-Type` chấp nhận khi tải cache (ảnh, hoặc không rõ).
fn acceptable_cache_type(ct: Option<&str>) -> bool {
    match ct {
        None => true,
        Some(t) => {
            t.starts_with("image/")
                || matches!(t, "application/octet-stream" | "binary/octet-stream")
        }
    }
}

/// Cache media (một thư mục). Nhân bản rẻ.
#[derive(Clone)]
pub(crate) struct MediaCache {
    inner: Arc<CacheInner>,
}

struct CacheInner {
    dir: PathBuf,
    client: Mutex<Option<MediaClient>>,
    /// URL đang tải.
    inflight: Mutex<HashSet<String>>,
    /// Tên tệp đã chắc có trên đĩa (đỡ gọi `stat` mỗi lần vẽ).
    known: Mutex<HashSet<String>>,
    /// URL tải lỗi gần đây → thời điểm lỗi.
    failed: Mutex<HashMap<String, Instant>>,
    permits: Arc<Semaphore>,
}

impl MediaCache {
    pub(crate) fn new(dir: PathBuf) -> Self {
        Self {
            inner: Arc::new(CacheInner {
                dir,
                client: Mutex::new(None),
                inflight: Mutex::new(HashSet::new()),
                known: Mutex::new(HashSet::new()),
                failed: Mutex::new(HashMap::new()),
                permits: Arc::new(Semaphore::new(MAX_CONCURRENT_DOWNLOADS)),
            }),
        }
    }

    pub(crate) fn dir(&self) -> &Path {
        &self.inner.dir
    }

    fn client(&self) -> Result<MediaClient> {
        let mut c = lock(&self.inner.client);
        if let Some(c) = c.as_ref() {
            return Ok(c.clone());
        }
        let made = MediaClient::new()?;
        *c = Some(made.clone());
        Ok(made)
    }

    /// Đường dẫn tệp cache của `url` nếu đã có.
    pub(crate) fn cached_path(&self, url: &str) -> Option<PathBuf> {
        let name = cache_file_name(url);
        let path = self.inner.dir.join(&name);
        if lock(&self.inner.known).contains(&name) {
            return Some(path);
        }
        if std::fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() > 0) {
            lock(&self.inner.known).insert(name);
            return Some(path);
        }
        None
    }

    /// Quên danh sách tệp đã biết (sau khi xoá cache).
    pub(crate) fn forget_known(&self) {
        lock(&self.inner.known).clear();
        lock(&self.inner.failed).clear();
    }

    /// Nguồn hiển thị: URL cục bộ nếu đã cache; không thì trả `url` và (nếu có runtime tokio)
    /// tải nền. URL không phải http(s) trả nguyên, không tải.
    pub(crate) fn src(&self, url: &str, bus: &EventBus) -> String {
        if !is_http_url(url) {
            return url.to_owned();
        }
        if self.cached_path(url).is_some() {
            return format!("{LOCAL_URL_PREFIX}{}", cache_file_name(url));
        }
        self.enqueue(url, bus);
        url.to_owned()
    }

    fn enqueue(&self, url: &str, bus: &EventBus) {
        let Ok(rt) = tokio::runtime::Handle::try_current() else {
            return;
        };
        if let Some(at) = lock(&self.inner.failed).get(url)
            && at.elapsed() < RETRY_AFTER
        {
            return;
        }
        if !lock(&self.inner.inflight).insert(url.to_owned()) {
            return; // đang tải
        }
        let me = self.clone();
        let bus = bus.clone();
        let url = url.to_owned();
        rt.spawn(async move {
            let r = me.download_to_cache(&url).await;
            lock(&me.inner.inflight).remove(&url);
            match r {
                Ok(()) => {
                    lock(&me.inner.failed).remove(&url);
                    bus.emit(AppEvent::MediaCached { url });
                }
                Err(e) => {
                    tracing::debug!("tải media vào cache lỗi: {e}");
                    lock(&me.inner.failed).insert(url, Instant::now());
                }
            }
        });
    }

    async fn download_to_cache(&self, url: &str) -> Result<()> {
        let _permit = self
            .inner
            .permits
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| Error::Data("hàng đợi tải đã đóng".into()))?;
        if self.cached_path(url).is_some() {
            return Ok(());
        }
        let name = cache_file_name(url);
        let client = self.client()?;
        let (bytes, info) = client.download(url, MAX_CACHE_FILE_BYTES).await?;
        if bytes.is_empty() || !acceptable_cache_type(info.content_type.as_deref()) {
            return Err(Error::Data("nội dung tải về không phải ảnh".into()));
        }
        std::fs::create_dir_all(&self.inner.dir)?;
        let part = self.inner.dir.join(format!("{name}.part"));
        std::fs::write(&part, &bytes)?;
        let dest = self.inner.dir.join(&name);
        if let Err(e) = std::fs::rename(&part, &dest) {
            let _ = std::fs::remove_file(&part);
            return Err(e.into());
        }
        lock(&self.inner.known).insert(name);
        Ok(())
    }

    /// Lưu `url` vào `dir` với tên `file_name` (đã làm sạch, thêm " (1)"… nếu trùng): chép từ
    /// cache nếu có, không thì tải. Trả đường dẫn tệp đã lưu.
    pub(crate) async fn save_to(&self, url: &str, file_name: &str, dir: &Path) -> Result<PathBuf> {
        std::fs::create_dir_all(dir)?;
        let name = sanitize_file_name(file_name, url);
        let (path, mut file) = create_unique(dir, &name)?;
        let r = match self.cached_path(url) {
            Some(src) => copy_into(&src, &mut file),
            None => {
                if !is_http_url(url) {
                    Err(Error::Data("đường dẫn tệp không hợp lệ".into()))
                } else {
                    let client = self.client()?;
                    client
                        .download_with(url, MAX_SAVE_FILE_BYTES, |chunk| file.write_all(chunk))
                        .await
                        .map(|_| ())
                        .map_err(Error::from)
                }
            }
        };
        let r = r.and_then(|()| file.sync_all().map_err(Error::from));
        drop(file);
        match r {
            Ok(()) => Ok(path),
            Err(e) => {
                let _ = std::fs::remove_file(&path);
                Err(e)
            }
        }
    }
}

fn copy_into(src: &Path, dst: &mut File) -> Result<()> {
    let mut f = File::open(src)?;
    std::io::copy(&mut f, dst)?;
    Ok(())
}

/// Tên Windows dành riêng (không dùng làm tên tệp).
const RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Độ dài tối đa (ký tự) của tên tệp khi lưu.
const MAX_NAME_CHARS: usize = 150;

/// Làm sạch tên tệp để lưu trên mọi hệ điều hành: bỏ đường dẫn, thay ký tự cấm
/// (`<>:"/\|?*`, ký tự điều khiển) bằng `_`, bỏ dấu chấm / khoảng trắng ở cuối, tránh tên dành
/// riêng của Windows, cắt độ dài. Rỗng → tên từ URL, rồi `"tep"`.
pub fn sanitize_file_name(name: &str, url: &str) -> String {
    let clean = |s: &str| -> String {
        let s: String = s
            .chars()
            .map(|c| {
                if c.is_control()
                    || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
                {
                    '_'
                } else {
                    c
                }
            })
            .collect();
        s.trim()
            .trim_end_matches(['.', ' '])
            .trim_start_matches('.')
            .trim()
            .to_owned()
    };
    // Chỉ lấy đoạn cuối nếu tên có dạng đường dẫn.
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let mut out = clean(base);
    if out.trim_matches('_').is_empty() {
        let from_url = url
            .split(['?', '#'])
            .next()
            .unwrap_or(url)
            .rsplit('/')
            .next()
            .unwrap_or_default();
        out = clean(from_url);
    }
    if out.trim_matches('_').is_empty() {
        out = "tep".to_owned();
    }
    let reserved = RESERVED
        .iter()
        .any(|r| r.eq_ignore_ascii_case(split_ext(&out).0));
    if reserved {
        out = format!("_{out}");
    }
    if out.chars().count() > MAX_NAME_CHARS {
        let (stem, ext) = split_ext(&out);
        let ext_len = ext.map_or(0, |e| e.chars().count() + 1);
        let keep = MAX_NAME_CHARS.saturating_sub(ext_len).max(1);
        let stem: String = stem.chars().take(keep).collect();
        out = match ext {
            Some(e) => format!("{stem}.{e}"),
            None => stem,
        };
    }
    out
}

/// `"a.b.txt"` → (`"a.b"`, `Some("txt")`); không có đuôi → (tên, `None`).
fn split_ext(name: &str) -> (&str, Option<&str>) {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => (stem, Some(ext)),
        _ => (name, None),
    }
}

/// Tạo tệp mới chưa tồn tại: `name`, rồi `stem (1).ext`, `stem (2).ext`…
pub fn create_unique(dir: &Path, name: &str) -> Result<(PathBuf, File)> {
    let (stem, ext) = split_ext(name);
    for i in 0..10_000u32 {
        let candidate = if i == 0 {
            name.to_owned()
        } else {
            match ext {
                Some(e) => format!("{stem} ({i}).{e}"),
                None => format!("{stem} ({i})"),
            }
        };
        let path = dir.join(&candidate);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(f) => return Ok((path, f)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    Err(Error::Data("có quá nhiều tệp trùng tên".into()))
}

/// Thư mục Tải về của người dùng (không có thì `~/Downloads`).
pub fn downloads_dir() -> Result<PathBuf> {
    let dirs = directories::UserDirs::new()
        .ok_or_else(|| Error::Data("không xác định được thư mục của người dùng".into()))?;
    Ok(dirs
        .download_dir()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| dirs.home_dir().join("Downloads")))
}

/// Mở thư mục chứa `path` và chọn tệp (Windows Explorer / macOS Finder; Linux mở thư mục cha).
/// Chỉ khi tệp tồn tại. Gọi thẳng chương trình với tham số (không qua shell).
pub fn reveal_path(path: &Path) -> Result<()> {
    let meta = std::fs::metadata(path).map_err(|_| Error::Data("tệp không còn tồn tại".into()))?;
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        // `canonicalize` trên Windows trả `\\?\C:\…` mà Explorer không hiểu → bỏ tiền tố.
        let shown = path.to_string_lossy();
        let shown = shown.strip_prefix(r"\\?\").unwrap_or(&shown).to_owned();
        if shown.contains('"') {
            return Err(Error::Data("đường dẫn không hợp lệ".into()));
        }
        let mut cmd = std::process::Command::new("explorer");
        if meta.is_dir() {
            cmd.arg(&shown);
        } else {
            // Explorer cần đúng dạng `/select,"<đường dẫn>"` (không để Rust tự đặt ngoặc).
            cmd.raw_arg(format!("/select,\"{shown}\""));
        }
        cmd.spawn()?;
    }
    #[cfg(target_os = "macos")]
    {
        let mut cmd = std::process::Command::new("open");
        if meta.is_dir() {
            cmd.arg(&path);
        } else {
            cmd.arg("-R").arg(&path);
        }
        cmd.spawn()?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let dir = if meta.is_dir() {
            path.clone()
        } else {
            path.parent().map(Path::to_path_buf).unwrap_or(path.clone())
        };
        std::process::Command::new("xdg-open").arg(dir).spawn()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_names() {
        let a = cache_file_name("https://p.example.invalid/a/b/photo.JPG?x=1");
        assert!(a.ends_with(".jpg"));
        assert_eq!(a.len(), 64 + 4);
        assert!(is_safe_cache_name(&a));
        assert_eq!(
            cache_file_name("https://p.example.invalid/a.webp"),
            cache_file_name(" https://p.example.invalid/a.webp ")
        );
        assert!(cache_file_name("https://p.example.invalid/thumb").ends_with(".jpg"));
        assert!(cache_file_name("https://p.example.invalid/x.exe").ends_with(".jpg"));
        assert_ne!(
            cache_file_name("https://p.example.invalid/1.jpg"),
            cache_file_name("https://p.example.invalid/2.jpg")
        );
    }

    #[test]
    fn safe_names_reject_traversal() {
        for bad in [
            "",
            "..",
            "../x.jpg",
            "..\\x.jpg",
            "a/b.jpg",
            "a\\b.jpg",
            ".hidden",
            "a..b.jpg",
            "a%2e%2e.jpg",
            "C:x.jpg",
            "a b.jpg",
            "ảnh.jpg",
        ] {
            assert!(!is_safe_cache_name(bad), "{bad}");
        }
        assert!(is_safe_cache_name("abc-1_2.png"));
        assert!(!is_safe_cache_name(&"a".repeat(101)));
    }

    #[test]
    fn content_types() {
        assert_eq!(content_type_for("x.jpg"), "image/jpeg");
        assert_eq!(content_type_for("x.PNG"), "image/png");
        assert_eq!(content_type_for("x.webp"), "image/webp");
        assert_eq!(content_type_for("x"), "application/octet-stream");
    }

    #[test]
    fn resolve_only_regular_files_inside_dir() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("ok.jpg"), b"x").unwrap();
        std::fs::create_dir(tmp.path().join("sub.jpg")).unwrap();
        assert!(resolve_cache_file(tmp.path(), "ok.jpg").is_some());
        assert!(resolve_cache_file(tmp.path(), "sub.jpg").is_none());
        assert!(resolve_cache_file(tmp.path(), "missing.jpg").is_none());
        assert!(resolve_cache_file(tmp.path(), "../ok.jpg").is_none());
    }

    #[test]
    fn sanitize_names() {
        assert_eq!(sanitize_file_name("báo cáo.pdf", ""), "báo cáo.pdf");
        assert_eq!(
            sanitize_file_name("a<b>c:d\"e|f?g*.txt", ""),
            "a_b_c_d_e_f_g_.txt"
        );
        assert_eq!(sanitize_file_name("..\\..\\evil.exe", ""), "evil.exe");
        assert_eq!(sanitize_file_name("../../etc/passwd", ""), "passwd");
        assert_eq!(sanitize_file_name("tên. . ", ""), "tên");
        assert_eq!(sanitize_file_name("CON.txt", ""), "_CON.txt");
        assert_eq!(sanitize_file_name("nul", ""), "_nul");
        assert_eq!(
            sanitize_file_name("", "https://f.example.invalid/x/anh.jpg?sig=1"),
            "anh.jpg"
        );
        assert_eq!(sanitize_file_name("   ", ""), "tep");
        assert_eq!(sanitize_file_name("a\u{0}\nb", ""), "a__b");
        let long = format!("{}.docx", "x".repeat(400));
        let s = sanitize_file_name(&long, "");
        assert_eq!(s.chars().count(), MAX_NAME_CHARS);
        assert!(s.ends_with(".docx"));
    }

    #[test]
    fn unique_names() {
        let tmp = tempfile::tempdir().unwrap();
        let (p1, _) = create_unique(tmp.path(), "a.txt").unwrap();
        let (p2, _) = create_unique(tmp.path(), "a.txt").unwrap();
        let (p3, _) = create_unique(tmp.path(), "a.txt").unwrap();
        let (n1, _) = create_unique(tmp.path(), "README").unwrap();
        let (n2, _) = create_unique(tmp.path(), "README").unwrap();
        let name = |p: &PathBuf| p.file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(name(&p1), "a.txt");
        assert_eq!(name(&p2), "a (1).txt");
        assert_eq!(name(&p3), "a (2).txt");
        assert_eq!(name(&n1), "README");
        assert_eq!(name(&n2), "README (1)");
    }

    #[test]
    fn reveal_missing_is_error() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(reveal_path(&tmp.path().join("khong-co.txt")).is_err());
    }

    #[test]
    fn src_without_runtime_or_non_http() {
        let tmp = tempfile::tempdir().unwrap();
        let cache = MediaCache::new(tmp.path().to_path_buf());
        let bus = EventBus::default();
        assert_eq!(
            cache.src("data:image/png;base64,AA", &bus),
            "data:image/png;base64,AA"
        );
        // Không có runtime tokio: trả nguyên URL, không panic, không tải.
        let url = "https://p.example.invalid/a.jpg";
        assert_eq!(cache.src(url, &bus), url);
        assert!(lock(&cache.inner.inflight).is_empty());
        // Có tệp trong cache → URL cục bộ.
        std::fs::write(tmp.path().join(cache_file_name(url)), b"img").unwrap();
        assert_eq!(
            cache.src(url, &bus),
            format!("{LOCAL_URL_PREFIX}{}", cache_file_name(url))
        );
    }
}
