//! So khớp crypto của zproto với vector sinh từ chính zca-js (`tools/vectors/gen.mjs`).

use serde_json::Value;
use zproto::crypto;

fn vectors() -> Value {
    serde_json::from_str(include_str!("vectors.json")).expect("vectors.json hợp lệ")
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_else(|| panic!("thiếu trường {k}"))
}

#[test]
fn sign_key_matches_zca_js() {
    for case in vectors()["sign_key"].as_array().unwrap() {
        let params = case["params"].as_object().unwrap();
        assert_eq!(
            crypto::sign_key(s(case, "type"), params),
            s(case, "expected"),
            "type={}",
            s(case, "type")
        );
    }
}

#[test]
fn params_encryptor_matches_zca_js() {
    for case in vectors()["params_encryptor"].as_array().unwrap() {
        let pe = crypto::ParamsEncryptor::with_ext(
            case["type"].as_i64().unwrap() as i32,
            s(case, "imei"),
            case["firstLaunchTime"].as_i64().unwrap(),
            s(case, "zcid_ext").to_owned(),
        )
        .unwrap();
        assert_eq!(pe.zcid, s(case, "zcid"));
        assert_eq!(pe.encrypt_key, s(case, "encrypt_key"));
        assert_eq!(crypto::ENC_VER, s(case, "enc_ver"));
    }
}

#[test]
fn login_aes_matches_zca_js() {
    for case in vectors()["login_aes"].as_array().unwrap() {
        let key = s(case, "key");
        assert_eq!(
            crypto::encode_aes_login(key, s(case, "message")).unwrap(),
            s(case, "encoded")
        );
        assert_eq!(
            crypto::decrypt_resp(key, s(case, "url_encoded")).unwrap(),
            case["decrypted"]
        );
    }
}

#[test]
fn session_aes_matches_zca_js() {
    for case in vectors()["session_aes"].as_array().unwrap() {
        let key = s(case, "secret_key");
        let encoded = crypto::encode_aes(key, s(case, "plaintext")).unwrap();
        assert_eq!(encoded, s(case, "encoded"), "key_len={}", case["key_len"]);
        assert_eq!(
            crypto::decode_aes(key, &encoded).unwrap(),
            s(case, "decoded")
        );
    }
}

#[test]
fn ws_event_matches_zca_js() {
    let v = vectors();
    let key = s(&v["ws_event"], "cipher_key");
    for case in v["ws_event"]["cases"].as_array().unwrap() {
        let enc = case["encrypt"].as_u64().unwrap() as u8;
        let got = crypto::decode_event_data(enc, s(case, "data"), Some(key)).unwrap();
        assert_eq!(got, case["expected"], "encrypt={enc}");
    }
}

#[test]
fn ws_event_wrong_key_fails() {
    let v = vectors();
    let case = &v["ws_event"]["cases"][2];
    let wrong = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";
    assert!(crypto::decode_event_data(2, s(case, "data"), Some(wrong)).is_err());
}
