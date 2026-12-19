//! Token của API cục bộ: chuỗi ngẫu nhiên 256 bit, lưu trong keyring của hệ điều hành (cùng
//! service với phiên đăng nhập, account [`KEYRING_ACCOUNT`]). Không ghi ra file hay log.

use rand::RngCore;

use crate::Error;

/// Account trong keyring.
pub const KEYRING_ACCOUNT: &str = "api-token";
/// Tiền tố để dễ nhận ra token của Nhắn (vd khi lỡ dán vào chỗ công khai).
const PREFIX: &str = "nhan_";

/// Token hiện có, hoặc tạo mới nếu chưa có.
pub fn load_or_create(service: &str) -> Result<String, Error> {
    let entry = entry(service)?;
    match entry.get_password() {
        Ok(t) if is_valid(&t) => Ok(t),
        Ok(_) | Err(keyring::Error::NoEntry) => store_new(&entry),
        Err(e) => Err(keyring_err(&e)),
    }
}

/// Tạo token mới (token cũ hết hiệu lực khi máy chủ API khởi động lại với token mới).
pub fn regenerate(service: &str) -> Result<String, Error> {
    store_new(&entry(service)?)
}

/// Token mới, chưa lưu.
pub fn generate() -> String {
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    format!("{PREFIX}{}", hex::encode(bytes))
}

fn is_valid(t: &str) -> bool {
    t.strip_prefix(PREFIX)
        .is_some_and(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn store_new(entry: &keyring::Entry) -> Result<String, Error> {
    let t = generate();
    entry.set_password(&t).map_err(|e| keyring_err(&e))?;
    Ok(t)
}

fn entry(service: &str) -> Result<keyring::Entry, Error> {
    keyring::Entry::new(service, KEYRING_ACCOUNT).map_err(|e| keyring_err(&e))
}

/// Mô tả lỗi keyring, không kèm giá trị bí mật.
fn keyring_err(e: &keyring::Error) -> Error {
    Error::Keyring(match e {
        keyring::Error::NoEntry => "không có token trong keyring".into(),
        keyring::Error::NoStorageAccess(_) => "không truy cập được keyring".into(),
        keyring::Error::PlatformFailure(_) => "keyring của hệ điều hành báo lỗi".into(),
        _ => "lỗi keyring".into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_moi_dung_dinh_dang_va_khac_nhau() {
        let a = generate();
        let b = generate();
        assert!(is_valid(&a));
        assert_ne!(a, b);
        assert!(!is_valid("nhan_xyz"));
        assert!(!is_valid(&a[PREFIX.len()..]));
    }
}
