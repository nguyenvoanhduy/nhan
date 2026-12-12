//! Lưu/khôi phục phiên đăng nhập (`zproto::Credentials`).
//!
//! Cookie jar thường lớn hơn giới hạn ~2.5 KB của Windows Credential Manager, nên:
//! - một **khoá ngẫu nhiên 32 byte** (hex) nằm trong OS keyring
//!   (service mặc định [`KEYRING_SERVICE`], account [`KEYRING_ACCOUNT`]);
//! - JSON của `Credentials` được mã hoá **AES-256-GCM** và ghi vào `AppPaths::session_file`.
//!
//! Định dạng file: `MAGIC (4 byte "NHAN") ‖ VERSION (1 byte) ‖ nonce (12 byte) ‖ ciphertext+tag`.
//! Phần đầu `MAGIC ‖ VERSION` được đưa vào AAD nên sửa header cũng bị phát hiện.
//!
//! Không bao giờ ghi giá trị bí mật (cookie, imei, khoá) vào log hay thông báo lỗi.
//!
//! Truy cập keyring được tuần tự hoá trong tiến trình (`KEYRING_LOCK`): Windows Credential
//! Manager không ổn định khi nhiều luồng ghi/xoá đồng thời (đã gặp: xoá báo thành công nhưng
//! mục vẫn còn).

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use rand::RngCore;
use zproto::Credentials;

use crate::paths::AppPaths;
use crate::{Error, Result};

/// Service keyring mặc định của ứng dụng.
pub const KEYRING_SERVICE: &str = "nhan";
/// Account keyring giữ khoá mã hoá file phiên.
pub const KEYRING_ACCOUNT: &str = "session-key";

const MAGIC: &[u8; 4] = b"NHAN";
const VERSION: u8 = 1;
const HEADER_LEN: usize = MAGIC.len() + 1;
const NONCE_LEN: usize = 12;
/// Tag GCM 16 byte → ciphertext ngắn hơn thế chắc chắn hỏng.
const TAG_LEN: usize = 16;

/// Khoá tuần tự hoá mọi thao tác keyring + file phiên trong tiến trình.
static KEYRING_LOCK: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    // Mutex bị "poison" (một luồng panic khi giữ) vẫn dùng được: không có dữ liệu bên trong.
    KEYRING_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// Kho phiên: file mã hoá + khoá trong OS keyring.
#[derive(Debug, Clone)]
pub struct SessionStore {
    file: PathBuf,
    service: String,
    account: String,
}

impl SessionStore {
    /// Kho phiên ở `paths.session_file`, khoá trong keyring `service` / [`KEYRING_ACCOUNT`].
    ///
    /// App dùng [`KEYRING_SERVICE`]; test nên dùng service riêng (duy nhất) để không đụng phiên thật.
    pub fn new(paths: &AppPaths, service: impl Into<String>) -> Self {
        Self {
            file: paths.session_file.clone(),
            service: service.into(),
            account: KEYRING_ACCOUNT.to_owned(),
        }
    }

    /// Đổi account keyring (mặc định [`KEYRING_ACCOUNT`]).
    pub fn with_account(mut self, account: impl Into<String>) -> Self {
        self.account = account.into();
        self
    }

    /// Đường dẫn file phiên.
    pub fn file(&self) -> &Path {
        &self.file
    }

    /// Có file phiên trên đĩa (chưa kiểm tra giải mã được hay không).
    pub fn exists(&self) -> bool {
        self.file.is_file()
    }

    /// Mã hoá và ghi phiên. Tạo khoá mới trong keyring nếu chưa có. Ghi qua file tạm rồi đổi tên.
    pub fn save(&self, creds: &Credentials) -> Result<()> {
        let _guard = lock();
        let key = self.key(true)?;
        let cipher = Aes256Gcm::new(&Key::<Aes256Gcm>::from(key));
        let mut nonce = [0u8; NONCE_LEN];
        rand::rng().fill_bytes(&mut nonce);

        let plain = serde_json::to_vec(creds)
            .map_err(|_| Error::Data("không tuần tự hoá được phiên".into()))?;
        let header = header();
        let ct = cipher
            .encrypt(
                &Nonce::from(nonce),
                Payload {
                    msg: &plain,
                    aad: &header,
                },
            )
            .map_err(|_| Error::Data("mã hoá phiên thất bại".into()))?;
        drop(plain);

        let mut out = Vec::with_capacity(HEADER_LEN + NONCE_LEN + ct.len());
        out.extend_from_slice(&header);
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&ct);
        write_atomic(&self.file, &out)?;
        tracing::debug!("đã lưu phiên đăng nhập");
        Ok(())
    }

    /// Đọc phiên.
    ///
    /// - `Ok(None)`: chưa có phiên (không có file).
    /// - `Err(Error::Keyring)`: có file nhưng khoá trong keyring mất / không đọc được.
    /// - `Err(Error::Data)`: file sai định dạng, bị sửa, hoặc khoá không khớp.
    pub fn load(&self) -> Result<Option<Credentials>> {
        let _guard = lock();
        let data = match std::fs::read(&self.file) {
            Ok(d) => d,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        if data.len() < HEADER_LEN + NONCE_LEN + TAG_LEN || data[..HEADER_LEN] != header() {
            return Err(Error::Data("file phiên sai định dạng".into()));
        }
        let key = self.key(false)?;
        let cipher = Aes256Gcm::new(&Key::<Aes256Gcm>::from(key));
        let (head, rest) = data.split_at(HEADER_LEN);
        let (nonce, ct) = rest.split_at(NONCE_LEN);
        let nonce: [u8; NONCE_LEN] = nonce
            .try_into()
            .map_err(|_| Error::Data("file phiên sai định dạng".into()))?;
        let plain = cipher
            .decrypt(&Nonce::from(nonce), Payload { msg: ct, aad: head })
            .map_err(|_| {
                Error::Data("file phiên bị hỏng, bị sửa hoặc không khớp khoá keyring".into())
            })?;
        // Không đính kèm lỗi serde: thông báo của nó có thể trích giá trị bí mật.
        let creds = serde_json::from_slice(&plain)
            .map_err(|_| Error::Data("nội dung phiên không hợp lệ".into()))?;
        Ok(Some(creds))
    }

    /// Xoá file phiên và khoá trong keyring (đăng xuất). Không lỗi nếu vốn không có.
    ///
    /// Luôn thử xoá **cả hai** (kể cả khi bước đầu lỗi, vd. file đang bị khoá tạm thời);
    /// chỉ cần khoá mất là file cũ không giải mã được nữa. Trả lỗi đầu tiên gặp phải.
    pub fn clear(&self) -> Result<()> {
        let _guard = lock();
        let key_result = self
            .entry()
            .and_then(|entry| match entry.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(e) => Err(keyring_err(&e)),
            });
        let file_result = match std::fs::remove_file(&self.file) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(e) => Err(Error::from(e)),
        };
        key_result?;
        file_result?;
        tracing::debug!("đã xoá phiên đăng nhập");
        Ok(())
    }

    fn entry(&self) -> Result<keyring::Entry> {
        keyring::Entry::new(&self.service, &self.account).map_err(|e| keyring_err(&e))
    }

    /// Lấy khoá từ keyring; `create` = tạo khoá mới nếu chưa có.
    fn key(&self, create: bool) -> Result<[u8; 32]> {
        let entry = self.entry()?;
        match entry.get_password() {
            Ok(hex_key) => {
                let bytes = hex::decode(hex_key.trim())
                    .map_err(|_| Error::Keyring("khoá phiên trong keyring sai định dạng".into()))?;
                bytes
                    .try_into()
                    .map_err(|_| Error::Keyring("khoá phiên trong keyring sai độ dài".into()))
            }
            Err(keyring::Error::NoEntry) if create => {
                let mut k = [0u8; 32];
                rand::rng().fill_bytes(&mut k);
                entry
                    .set_password(&hex::encode(k))
                    .map_err(|e| keyring_err(&e))?;
                Ok(k)
            }
            Err(e) => Err(keyring_err(&e)),
        }
    }
}

fn header() -> [u8; HEADER_LEN] {
    let mut h = [0u8; HEADER_LEN];
    h[..MAGIC.len()].copy_from_slice(MAGIC);
    h[MAGIC.len()] = VERSION;
    h
}

/// Thông báo lỗi keyring không chứa dữ liệu bí mật (bỏ qua payload của `BadEncoding`...).
fn keyring_err(e: &keyring::Error) -> Error {
    let msg = match e {
        keyring::Error::NoEntry => "không tìm thấy khoá phiên trong keyring".to_owned(),
        keyring::Error::BadEncoding(_) => "khoá phiên trong keyring không đọc được".to_owned(),
        keyring::Error::NoStorageAccess(_) => "không truy cập được keyring".to_owned(),
        keyring::Error::PlatformFailure(_) => "keyring của hệ điều hành báo lỗi".to_owned(),
        keyring::Error::TooLong(field, max) => format!("giá trị {field} quá dài (tối đa {max})"),
        keyring::Error::Invalid(field, reason) => format!("tham số {field} không hợp lệ: {reason}"),
        keyring::Error::Ambiguous(_) => "keyring có nhiều mục trùng tên".to_owned(),
        _ => "lỗi keyring không xác định".to_owned(),
    };
    Error::Keyring(msg)
}

/// Ghi file qua file tạm cùng thư mục rồi đổi tên (tránh file nửa vời khi tắt đột ngột).
fn write_atomic(path: &Path, data: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    write_private(&tmp, data)?;
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}

#[cfg(unix)]
fn write_private(path: &Path, data: &[u8]) -> Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    f.write_all(data)?;
    f.sync_all()?;
    Ok(())
}

#[cfg(not(unix))]
fn write_private(path: &Path, data: &[u8]) -> Result<()> {
    use std::io::Write;
    let mut f = std::fs::File::create(path)?;
    f.write_all(data)?;
    f.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_layout() {
        assert_eq!(&header(), b"NHAN\x01");
    }

    #[test]
    fn keyring_errors_have_no_payload() {
        let e = keyring_err(&keyring::Error::BadEncoding(b"bi-mat".to_vec()));
        assert!(!e.to_string().contains("bi-mat"));
    }

    #[test]
    fn missing_file_is_none_without_keyring() {
        // Không chạm keyring khi chưa có file.
        let tmp = tempfile::tempdir().unwrap();
        let s = SessionStore::new(&AppPaths::at(tmp.path()), "nhan-test-unused");
        assert!(s.load().unwrap().is_none());
        assert!(!s.exists());
    }

    #[test]
    fn bad_header_is_data_error_before_keyring() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = AppPaths::at(tmp.path());
        std::fs::write(&paths.session_file, b"rac rac rac rac rac rac rac rac rac").unwrap();
        let s = SessionStore::new(&paths, "nhan-test-unused");
        assert!(matches!(s.load(), Err(Error::Data(_))));
    }
}
