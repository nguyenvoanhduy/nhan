//! Các primitive mã hoá của giao thức (docs/protocol-notes.md mục 3.1 và 5.3).
//!
//! Hai loại khoá — nhầm là hỏng toàn bộ:
//! - **Khoá đăng nhập** (`ZCID_KEY`, `encrypt_key`): dùng *bytes UTF-8 của chuỗi* (32 ký tự → AES-256).
//! - **Khoá phiên** (`zpw_enk`) và **cipher key WebSocket**: dùng *bytes sau khi giải base64*.
//!
//! Mọi AES-CBC đều IV = 16 byte 0x00, padding PKCS#7, độ dài khoá suy ra từ số byte.
//! Đối chiếu bằng `tests/vectors.json` (sinh từ zca-js qua `tools/vectors/gen.mjs`).

use std::io::Read;

use aes::{Aes128, Aes192, Aes256};
use aes_gcm::{
    AesGcm, KeyInit,
    aead::{Aead, Payload, consts::U16},
};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use cbc::cipher::{BlockDecryptMut, BlockEncryptMut, KeyIvInit, block_padding::Pkcs7};
use md5::{Digest, Md5};
use rand::Rng;
use serde_json::{Map, Value};

use crate::{Error, Result};

/// Khoá cố định để tạo `zcid` (chuỗi ASCII, dùng bytes UTF-8 → AES-256).
pub const ZCID_KEY: &str = "3FC4F0D2AB50057BCE0D90D9187A22B1";
/// Phiên bản thuật toán mã hoá tham số đăng nhập.
pub const ENC_VER: &str = "v2";

const ZERO_IV: [u8; 16] = [0; 16];

fn crypto_err(e: impl std::fmt::Display) -> Error {
    Error::Crypto(e.to_string())
}

/// AES-CBC, IV 0, PKCS#7. Chọn AES-128/192/256 theo độ dài khoá.
pub fn aes_cbc_encrypt(key: &[u8], plaintext: &[u8]) -> Result<Vec<u8>> {
    Ok(match key.len() {
        16 => cbc::Encryptor::<Aes128>::new_from_slices(key, &ZERO_IV)
            .map_err(crypto_err)?
            .encrypt_padded_vec_mut::<Pkcs7>(plaintext),
        24 => cbc::Encryptor::<Aes192>::new_from_slices(key, &ZERO_IV)
            .map_err(crypto_err)?
            .encrypt_padded_vec_mut::<Pkcs7>(plaintext),
        32 => cbc::Encryptor::<Aes256>::new_from_slices(key, &ZERO_IV)
            .map_err(crypto_err)?
            .encrypt_padded_vec_mut::<Pkcs7>(plaintext),
        n => return Err(Error::Crypto(format!("khoá AES {n} byte không hợp lệ"))),
    })
}

pub fn aes_cbc_decrypt(key: &[u8], ciphertext: &[u8]) -> Result<Vec<u8>> {
    match key.len() {
        16 => cbc::Decryptor::<Aes128>::new_from_slices(key, &ZERO_IV)
            .map_err(crypto_err)?
            .decrypt_padded_vec_mut::<Pkcs7>(ciphertext),
        24 => cbc::Decryptor::<Aes192>::new_from_slices(key, &ZERO_IV)
            .map_err(crypto_err)?
            .decrypt_padded_vec_mut::<Pkcs7>(ciphertext),
        32 => cbc::Decryptor::<Aes256>::new_from_slices(key, &ZERO_IV)
            .map_err(crypto_err)?
            .decrypt_padded_vec_mut::<Pkcs7>(ciphertext),
        n => return Err(Error::Crypto(format!("khoá AES {n} byte không hợp lệ"))),
    }
    .map_err(|_| Error::Crypto("sai padding — khoá hoặc dữ liệu không đúng".into()))
}

pub fn md5_hex(s: &str) -> String {
    hex::encode(Md5::digest(s.as_bytes()))
}

/// Tương đương `decodeURIComponent`.
pub fn percent_decode(s: &str) -> Result<String> {
    percent_encoding::percent_decode_str(s)
        .decode_utf8()
        .map(|c| c.into_owned())
        .map_err(|e| Error::Decode(format!("percent-decode: {e}")))
}

fn b64_decode(s: &str) -> Result<Vec<u8>> {
    B64.decode(s.trim())
        .map_err(|e| Error::Decode(format!("base64: {e}")))
}

/// Giá trị → chuỗi theo `String(value)` của JavaScript (dùng khi ký).
pub(crate) fn js_to_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => match (n.as_i64(), n.as_u64(), n.as_f64()) {
            (Some(i), _, _) => i.to_string(),
            (_, Some(u), _) => u.to_string(),
            (_, _, Some(f)) if f.fract() == 0.0 && f.abs() < 1e21 => format!("{f:.0}"),
            _ => n.to_string(),
        },
        Value::Array(a) => a.iter().map(js_to_string).collect::<Vec<_>>().join(","),
        Value::Object(_) => "[object Object]".into(),
    }
}

/// `getSignKey(type, params)`: md5("zsecure" + type + các giá trị theo key đã sắp xếp).
/// Sắp xếp theo UTF-16 code unit như `Array.prototype.sort` mặc định.
pub fn sign_key(kind: &str, params: &Map<String, Value>) -> String {
    let mut keys: Vec<&String> = params.keys().collect();
    keys.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    let mut s = format!("zsecure{kind}");
    for k in keys {
        s.push_str(&js_to_string(&params[k]));
    }
    md5_hex(&s)
}

/// `zcid` = HEX_HOA(AES-CBC(ZCID_KEY, "{type},{imei},{first_launch_ms}")).
pub fn zcid(kind: i32, imei: &str, first_launch_ms: i64) -> Result<String> {
    let msg = format!("{kind},{imei},{first_launch_ms}");
    Ok(hex::encode_upper(aes_cbc_encrypt(
        ZCID_KEY.as_bytes(),
        msg.as_bytes(),
    )?))
}

/// `zcid_ext`: chuỗi hex thường ngẫu nhiên dài 6..=12 ký tự.
pub fn random_zcid_ext() -> String {
    let mut rng = rand::rng();
    let len = rng.random_range(6..=12);
    (0..len)
        .map(|_| char::from_digit(rng.random_range(0..16), 16).unwrap())
        .collect()
}

/// Khoá 32 ký tự để mã hoá tham số `getLoginInfo`:
/// `even(MD5_HOA(zcid_ext))[..8] + even(zcid)[..12] + reverse(odd(zcid))[..12]`.
pub fn encrypt_key(zcid: &str, zcid_ext: &str) -> Result<String> {
    let n = md5_hex(zcid_ext).to_uppercase();
    let even = |s: &str| s.chars().step_by(2).collect::<Vec<_>>();
    let odd = |s: &str| s.chars().skip(1).step_by(2).collect::<Vec<_>>();
    let (n_even, z_even, mut z_odd) = (even(&n), even(zcid), odd(zcid));
    z_odd.reverse();
    if n_even.len() < 8 || z_even.len() < 12 || z_odd.len() < 12 {
        return Err(Error::Crypto("zcid quá ngắn để tạo encrypt key".into()));
    }
    Ok(n_even[..8]
        .iter()
        .chain(&z_even[..12])
        .chain(&z_odd[..12])
        .collect())
}

/// Bộ tham số mã hoá cho `getLoginInfo` (`ParamsEncryptor` của zca-js).
#[derive(Debug, Clone)]
pub struct ParamsEncryptor {
    pub zcid: String,
    pub zcid_ext: String,
    pub encrypt_key: String,
}

impl ParamsEncryptor {
    pub fn new(kind: i32, imei: &str, first_launch_ms: i64) -> Result<Self> {
        Self::with_ext(kind, imei, first_launch_ms, random_zcid_ext())
    }

    pub fn with_ext(kind: i32, imei: &str, first_launch_ms: i64, zcid_ext: String) -> Result<Self> {
        let zcid = zcid(kind, imei, first_launch_ms)?;
        let encrypt_key = encrypt_key(&zcid, &zcid_ext)?;
        Ok(Self {
            zcid,
            zcid_ext,
            encrypt_key,
        })
    }

    /// Mã hoá chuỗi bằng `encrypt_key` (khoá chuỗi UTF-8), kết quả base64.
    pub fn encode(&self, message: &str) -> Result<String> {
        encode_aes_login(&self.encrypt_key, message)
    }
}

/// `ParamsEncryptor.encodeAES(key, message, "base64", false)`.
pub fn encode_aes_login(key: &str, message: &str) -> Result<String> {
    Ok(B64.encode(aes_cbc_encrypt(key.as_bytes(), message.as_bytes())?))
}

/// `decryptResp(key, data)`: giải response của `getLoginInfo` (khoá chuỗi UTF-8).
pub fn decrypt_resp(key: &str, data: &str) -> Result<Value> {
    let bytes = aes_cbc_decrypt(key.as_bytes(), &b64_decode(&percent_decode(data)?)?)?;
    let text = String::from_utf8(bytes).map_err(|e| Error::Decode(e.to_string()))?;
    serde_json::from_str(&text).or(Ok(Value::String(text)))
}

/// `encodeAES(secretKey, data)`: mã hoá `params` của mọi API sau đăng nhập.
pub fn encode_aes(secret_key_b64: &str, plaintext: &str) -> Result<String> {
    Ok(B64.encode(aes_cbc_encrypt(
        &b64_decode(secret_key_b64)?,
        plaintext.as_bytes(),
    )?))
}

/// `decodeAES(secretKey, data)`: giải response của mọi API sau đăng nhập.
pub fn decode_aes(secret_key_b64: &str, data: &str) -> Result<String> {
    let bytes = aes_cbc_decrypt(
        &b64_decode(secret_key_b64)?,
        &b64_decode(&percent_decode(data)?)?,
    )?;
    String::from_utf8(bytes).map_err(|e| Error::Decode(e.to_string()))
}

type Aes128Gcm16 = AesGcm<Aes128, U16>;
type Aes256Gcm16 = AesGcm<Aes256, U16>;

/// AES-GCM với nonce **16 byte**: `buf = iv[16] | aad[16] | ciphertext | tag[16]`.
fn aes_gcm16_decrypt(key: &[u8], buf: &[u8]) -> Result<Vec<u8>> {
    if buf.len() < 48 {
        return Err(Error::Decode("dữ liệu WS mã hoá quá ngắn".into()));
    }
    let (iv, rest) = buf.split_at(16);
    let (aad, ct) = rest.split_at(16);
    let iv: [u8; 16] = iv.try_into().expect("đã cắt đúng 16 byte");
    let payload = Payload { msg: ct, aad };
    let fail = |_| Error::Crypto("giải mã AES-GCM thất bại (sai cipher key?)".into());
    match key.len() {
        16 => Aes128Gcm16::new_from_slice(key)
            .map_err(crypto_err)?
            .decrypt(&iv.into(), payload)
            .map_err(fail),
        32 => Aes256Gcm16::new_from_slice(key)
            .map_err(crypto_err)?
            .decrypt(&iv.into(), payload)
            .map_err(fail),
        n => Err(Error::Crypto(format!("cipher key {n} byte không hỗ trợ"))),
    }
}

/// Giải nén như `pako.inflate` (tự nhận header): gzip (`1f 8b`) hoặc zlib.
fn inflate(data: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let r = if data.starts_with(&[0x1f, 0x8b]) {
        flate2::read::MultiGzDecoder::new(data).read_to_end(&mut out)
    } else {
        flate2::read::ZlibDecoder::new(data).read_to_end(&mut out)
    };
    r.map_err(|e| Error::Decode(format!("inflate: {e}")))?;
    Ok(out)
}

/// `decodeEventData`: giải `data` của một event WebSocket theo `encrypt`:
/// - 0: JSON thô
/// - 1: base64 → inflate (zlib hoặc gzip)
/// - 2: percent-decode → base64 → AES-GCM → inflate
/// - 3: percent-decode → base64 → AES-GCM (không nén)
pub fn decode_event_data(encrypt: u8, data: &str, cipher_key_b64: Option<&str>) -> Result<Value> {
    let text = match encrypt {
        0 => data.to_owned(),
        1..=3 => {
            let raw = if encrypt == 1 {
                b64_decode(data)?
            } else {
                b64_decode(&percent_decode(data)?)?
            };
            let plain = if encrypt == 1 {
                raw
            } else {
                let key = cipher_key_b64
                    .ok_or_else(|| Error::Crypto("thiếu cipher key WebSocket".into()))?;
                aes_gcm16_decrypt(&b64_decode(key)?, &raw)?
            };
            let bytes = if encrypt == 3 {
                plain
            } else {
                inflate(&plain)?
            };
            String::from_utf8(bytes).map_err(|e| Error::Decode(e.to_string()))?
        }
        n => {
            return Err(Error::Decode(format!(
                "kiểu encrypt {n} không hợp lệ (0-3)"
            )));
        }
    };
    serde_json::from_str(&text).map_err(|e| Error::Decode(format!("JSON event: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zcid_ext_shape() {
        for _ in 0..50 {
            let e = random_zcid_ext();
            assert!((6..=12).contains(&e.len()));
            assert!(
                e.chars()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
            );
        }
    }

    #[test]
    fn wrong_key_len_is_error() {
        assert!(aes_cbc_encrypt(&[0; 7], b"x").is_err());
    }

    #[test]
    fn event_inflate_accepts_zlib_and_gzip() {
        use flate2::Compression;
        use std::io::Write;
        let json = br#"{"data":{"a":1}}"#;
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), Compression::default());
        z.write_all(json).unwrap();
        let mut g = flate2::write::GzEncoder::new(Vec::new(), Compression::default());
        g.write_all(json).unwrap();
        for buf in [z.finish().unwrap(), g.finish().unwrap()] {
            let v = decode_event_data(1, &B64.encode(buf), None).unwrap();
            assert_eq!(v["data"]["a"], 1);
        }
    }
}
