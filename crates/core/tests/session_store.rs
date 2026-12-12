//! `SessionStore` với keyring thật của hệ điều hành.
//!
//! Mỗi test dùng một service keyring riêng (duy nhất) và luôn xoá mục đã tạo khi kết thúc.

use std::time::{SystemTime, UNIX_EPOCH};

use nhan_core::Error;
use nhan_core::paths::AppPaths;
use nhan_core::session::SessionStore;
use zproto::Credentials;

/// Kho phiên trong thư mục tạm + service keyring duy nhất; dọn sạch khi drop.
struct Fixture {
    _dir: tempfile::TempDir,
    paths: AppPaths,
    store: SessionStore,
    service: String,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::at(dir.path());
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let service = format!("nhan-test-{name}-{}-{nanos}", std::process::id());
        let store = SessionStore::new(&paths, &service);
        Self {
            _dir: dir,
            paths,
            store,
            service,
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if let Err(e) = self.store.clear() {
            eprintln!("dọn phiên thử thất bại: {e}");
        }
    }
}

fn creds() -> Credentials {
    Credentials {
        imei: "imei-gia-0000".into(),
        user_agent: "UA thử".into(),
        language: "vi".into(),
        // Cookie jar lớn hơn giới hạn ~2.5 KB của Windows Credential Manager.
        cookies: format!(
            "[{}]",
            "{\"name\":\"zpw_sek\",\"value\":\"gia\"},".repeat(200)
        ),
    }
}

#[test]
fn roundtrip_large_cookie_jar() {
    let f = Fixture::new("roundtrip");
    let c = creds();
    assert!(c.cookies.len() > 4096);
    assert!(f.store.load().unwrap().is_none());
    f.store.save(&c).unwrap();
    assert!(f.store.exists());

    // Không có bí mật ở dạng rõ trong file.
    let bytes = std::fs::read(&f.paths.session_file).unwrap();
    assert!(bytes.starts_with(b"NHAN\x01"));
    let as_text = String::from_utf8_lossy(&bytes);
    assert!(!as_text.contains("imei-gia") && !as_text.contains("zpw_sek"));

    let back = f.store.load().unwrap().unwrap();
    assert_eq!(back.imei, c.imei);
    assert_eq!(back.user_agent, c.user_agent);
    assert_eq!(back.language, c.language);
    assert_eq!(back.cookies, c.cookies);

    // Lưu lần nữa (ghi đè, dùng lại khoá) vẫn đọc được.
    let mut c2 = c.clone();
    c2.language = "en".into();
    f.store.save(&c2).unwrap();
    assert_eq!(f.store.load().unwrap().unwrap().language, "en");

    // Store mới cùng service / file đọc được (mô phỏng khởi động lại app).
    let again = SessionStore::new(&f.paths, &f.service);
    assert_eq!(again.load().unwrap().unwrap().cookies, c.cookies);
}

#[test]
fn tampering_is_detected() {
    let f = Fixture::new("tamper");
    f.store.save(&creds()).unwrap();
    let path = &f.paths.session_file;
    let orig = std::fs::read(path).unwrap();

    // Lật một bit trong ciphertext.
    let mut bad = orig.clone();
    let last = bad.len() - 1;
    bad[last] ^= 0x01;
    std::fs::write(path, &bad).unwrap();
    assert!(matches!(f.store.load(), Err(Error::Data(_))));

    // Sửa nonce.
    let mut bad = orig.clone();
    bad[6] ^= 0x80;
    std::fs::write(path, &bad).unwrap();
    assert!(matches!(f.store.load(), Err(Error::Data(_))));

    // Sửa version.
    let mut bad = orig.clone();
    bad[4] = 2;
    std::fs::write(path, &bad).unwrap();
    assert!(matches!(f.store.load(), Err(Error::Data(_))));

    // Cắt cụt.
    std::fs::write(path, &orig[..20]).unwrap();
    assert!(matches!(f.store.load(), Err(Error::Data(_))));

    // Thông báo lỗi không chứa bí mật.
    std::fs::write(path, &orig[..orig.len() - 1]).unwrap();
    let msg = f.store.load().unwrap_err().to_string();
    assert!(!msg.contains("imei-gia") && !msg.contains("zpw_sek"));

    // Khôi phục → đọc lại được.
    std::fs::write(path, &orig).unwrap();
    assert!(f.store.load().unwrap().is_some());
}

#[test]
fn missing_key_is_keyring_error_not_none() {
    let f = Fixture::new("nokey");
    f.store.save(&creds()).unwrap();
    // Một store khác (service khác, chưa có khoá) trỏ tới cùng file.
    let other_service = format!("{}-khac", f.service);
    let other = SessionStore::new(&f.paths, &other_service);
    assert!(matches!(other.load(), Err(Error::Keyring(_))));
    // Không tự tạo khoá khi đọc.
    assert!(matches!(other.load(), Err(Error::Keyring(_))));
    other.clear().unwrap(); // xoá file chung (khoá vốn không có)
    assert!(f.store.load().unwrap().is_none());
}

#[test]
fn clear_removes_file_and_key() {
    let f = Fixture::new("clear");
    f.store.save(&creds()).unwrap();
    f.store.clear().unwrap();
    assert!(!f.store.exists());
    assert!(f.store.load().unwrap().is_none());
    // Khoá trong keyring đã bị xoá: ghi lại file cũ cũng không đọc được nữa.
    let fresh = Fixture::new("clear2");
    fresh.store.save(&creds()).unwrap();
    std::fs::copy(&fresh.paths.session_file, &f.paths.session_file).unwrap();
    assert!(matches!(f.store.load(), Err(Error::Keyring(_))));
    std::fs::remove_file(&f.paths.session_file).unwrap();
    // Xoá lần nữa không lỗi.
    f.store.clear().unwrap();
}

#[test]
fn different_keys_cannot_decrypt_each_other() {
    let a = Fixture::new("keya");
    let b = Fixture::new("keyb");
    a.store.save(&creds()).unwrap();
    b.store.save(&creds()).unwrap();
    std::fs::copy(&a.paths.session_file, &b.paths.session_file).unwrap();
    assert!(matches!(b.store.load(), Err(Error::Data(_))));
}
