//! Thư mục dữ liệu của ứng dụng.
//!
//! Mặc định lấy `data_local_dir` của [`directories::ProjectDirs`] (`io.github` / `nhan` / `Nhan`):
//! - Windows: `%LOCALAPPDATA%\nhan\Nhan\data`
//! - macOS: `~/Library/Application Support/io.github.nhan.Nhan`
//! - Linux: `$XDG_DATA_HOME/nhan` (thường là `~/.local/share/nhan`)
//!
//! Test dùng [`AppPaths::at`] với thư mục tạm.

use std::path::{Path, PathBuf};

use crate::{Error, Result};

/// Tên file CSDL SQLite trong `data_dir`.
pub const DB_FILE: &str = "nhan.db";
/// Tên file phiên đăng nhập (đã mã hoá) trong `data_dir`.
pub const SESSION_FILE: &str = "session.bin";
/// Thư mục cache ảnh/tệp trong `data_dir`.
pub const MEDIA_CACHE_DIR: &str = "media";

/// Các đường dẫn ứng dụng dùng. Chỉ là đường dẫn — gọi [`AppPaths::ensure`] để tạo thư mục.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    /// Thư mục gốc chứa mọi dữ liệu cục bộ.
    pub data_dir: PathBuf,
    /// File SQLite (`<data_dir>/nhan.db`).
    pub db_path: PathBuf,
    /// Cache media (`<data_dir>/media`).
    pub media_cache_dir: PathBuf,
    /// File phiên mã hoá AES-256-GCM (`<data_dir>/session.bin`), khoá nằm trong OS keyring.
    pub session_file: PathBuf,
}

impl AppPaths {
    /// Đường dẫn mặc định theo hệ điều hành. Lỗi nếu không xác định được thư mục home.
    pub fn new() -> Result<Self> {
        let dirs =
            directories::ProjectDirs::from("io.github", "nhan", "Nhan").ok_or_else(|| {
                Error::Data("không xác định được thư mục dữ liệu của người dùng".into())
            })?;
        Ok(Self::at(dirs.data_local_dir()))
    }

    /// Mọi dữ liệu nằm dưới `dir` (dùng cho test hoặc chế độ portable).
    pub fn at(dir: impl AsRef<Path>) -> Self {
        let data_dir = dir.as_ref().to_path_buf();
        Self {
            db_path: data_dir.join(DB_FILE),
            media_cache_dir: data_dir.join(MEDIA_CACHE_DIR),
            session_file: data_dir.join(SESSION_FILE),
            data_dir,
        }
    }

    /// Tạo các thư mục cần thiết (không lỗi nếu đã có).
    pub fn ensure(&self) -> Result<()> {
        std::fs::create_dir_all(&self.data_dir)?;
        std::fs::create_dir_all(&self.media_cache_dir)?;
        for file in [&self.db_path, &self.session_file] {
            if let Some(parent) = file.parent() {
                std::fs::create_dir_all(parent)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn at_builds_children() {
        let p = AppPaths::at("/tmp/nhan-x");
        assert_eq!(p.db_path, Path::new("/tmp/nhan-x").join(DB_FILE));
        assert_eq!(p.session_file, Path::new("/tmp/nhan-x").join(SESSION_FILE));
        assert_eq!(
            p.media_cache_dir,
            Path::new("/tmp/nhan-x").join(MEDIA_CACHE_DIR)
        );
    }

    #[test]
    fn ensure_creates_dirs() {
        let tmp = tempfile::tempdir().unwrap();
        let p = AppPaths::at(tmp.path().join("a").join("b"));
        p.ensure().unwrap();
        assert!(p.data_dir.is_dir());
        assert!(p.media_cache_dir.is_dir());
        p.ensure().unwrap();
    }

    #[test]
    fn default_paths_resolve() {
        // Trên máy dev/CI luôn có home.
        let p = AppPaths::new().unwrap();
        assert!(p.db_path.ends_with(DB_FILE));
        assert!(p.db_path.starts_with(&p.data_dir));
    }
}
