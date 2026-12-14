//! Phase 6.5 (1): media trên máy — nguồn hiển thị từ cache, lưu về máy, mở thư mục chứa.

use std::path::{Path, PathBuf};

use super::Core;
use crate::media;
use crate::{Error, Result};

impl Core {
    /// Thư mục cache media (nếu biết thư mục dữ liệu) — cho asset handler của giao diện.
    pub fn media_cache_dir(&self) -> Option<&Path> {
        self.inner.media.as_ref().map(|m| m.dir())
    }

    /// Nguồn hiển thị cho ảnh / thumbnail `url`: URL cục bộ
    /// (`/nhan-media/<sha256>.<đuôi>`, xem [`media::LOCAL_URL_PREFIX`]) nếu đã có trong cache;
    /// không thì trả nguyên `url` và tải nền (cần đang ở trong runtime tokio) →
    /// `AppEvent::MediaCached { url }`. URL không phải http(s) (vd `data:`) trả nguyên.
    pub fn media_src(&self, url: &str) -> String {
        match &self.inner.media {
            Some(m) => m.src(url, &self.inner.bus),
            None => url.to_owned(),
        }
    }

    /// Tải (hoặc chép từ cache) `url` vào thư mục Tải về với tên `file_name` (làm sạch, tự thêm
    /// " (1)", " (2)"… nếu trùng). Trả đường dẫn tệp đã lưu.
    pub async fn save_media(&self, url: &str, file_name: &str) -> Result<PathBuf> {
        let dir = media::downloads_dir()?;
        self.save_media_to(url, file_name, &dir).await
    }

    /// Như [`Self::save_media`] nhưng vào thư mục `dir` (test).
    pub async fn save_media_to(&self, url: &str, file_name: &str, dir: &Path) -> Result<PathBuf> {
        let cache = match &self.inner.media {
            Some(m) => m.clone(),
            // Không có thư mục dữ liệu (test): vẫn tải được, không dùng cache.
            None => crate::media::MediaCache::new(std::env::temp_dir().join("nhan-no-cache")),
        };
        if url.trim().is_empty() {
            return Err(Error::Data("tệp chưa có đường dẫn tải".into()));
        }
        cache.save_to(url, file_name, dir).await
    }

    /// Mở thư mục chứa `path` và chọn tệp (chỉ khi tệp tồn tại).
    pub fn reveal_path(&self, path: &str) -> Result<()> {
        media::reveal_path(Path::new(path))
    }
}
