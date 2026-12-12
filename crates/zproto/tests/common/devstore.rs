//! Lưu phiên của tài khoản thử nghiệm cho test live.
//!
//! File `%LOCALAPPDATA%\Nhan\dev\session.bin` (ngoài repo) được mã hoá AES-256-GCM,
//! khoá nằm trong keyring hệ điều hành. Không bao giờ in nội dung phiên.

#![allow(dead_code)]

use std::path::PathBuf;

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use rand::RngCore;
use zproto::Credentials;

type R<T> = Result<T, Box<dyn std::error::Error>>;

const SERVICE: &str = "nhan-dev";
const ACCOUNT: &str = "zproto-live";

pub fn path() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("Nhan").join("dev").join("session.bin")
}

fn key(create: bool) -> R<[u8; 32]> {
    let entry = keyring::Entry::new(SERVICE, ACCOUNT)?;
    match entry.get_password() {
        Ok(hex_key) => {
            let bytes = hex::decode(hex_key)?;
            Ok(bytes
                .try_into()
                .map_err(|_| "khoá trong keyring sai độ dài")?)
        }
        Err(keyring::Error::NoEntry) if create => {
            let mut k = [0u8; 32];
            rand::rng().fill_bytes(&mut k);
            entry.set_password(&hex::encode(k))?;
            Ok(k)
        }
        Err(e) => Err(e.into()),
    }
}

pub fn save(creds: &Credentials) -> R<()> {
    let k = key(true)?;
    let cipher = Aes256Gcm::new(&Key::<Aes256Gcm>::from(k));
    let mut nonce = [0u8; 12];
    rand::rng().fill_bytes(&mut nonce);
    let pt = serde_json::to_vec(creds)?;
    let ct = cipher
        .encrypt(&Nonce::from(nonce), pt.as_slice())
        .map_err(|_| "mã hoá phiên thất bại")?;
    let p = path();
    std::fs::create_dir_all(p.parent().unwrap())?;
    let mut out = nonce.to_vec();
    out.extend(ct);
    std::fs::write(p, out)?;
    Ok(())
}

pub fn load() -> R<Credentials> {
    let data = std::fs::read(path())
        .map_err(|_| "chưa có phiên: chạy `cargo run -p zproto --example live -- login`")?;
    if data.len() < 12 {
        return Err("file phiên hỏng".into());
    }
    let k = key(false)?;
    let cipher = Aes256Gcm::new(&Key::<Aes256Gcm>::from(k));
    let (nonce, ct) = data.split_at(12);
    let pt = cipher
        .decrypt(&Nonce::from(<[u8; 12]>::try_from(nonce)?), ct)
        .map_err(|_| "giải mã phiên thất bại (khoá keyring khác?)")?;
    Ok(serde_json::from_slice(&pt)?)
}

pub fn clear() -> R<()> {
    let _ = std::fs::remove_file(path());
    if let Ok(e) = keyring::Entry::new(SERVICE, ACCOUNT) {
        let _ = e.delete_credential();
    }
    Ok(())
}
