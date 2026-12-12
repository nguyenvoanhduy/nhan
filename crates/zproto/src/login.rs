//! Đăng nhập: QR (mục 3.3) và cookie (mục 3.2) trong `docs/protocol-notes.md`.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use reqwest::Client;
use reqwest::header::REFERER;
use serde_json::{Map, Value, json};

use crate::api::Zalo;
use crate::context::{
    Credentials, DEFAULT_API_TYPE, DEFAULT_API_VERSION, DEFAULT_LANGUAGE, DEFAULT_USER_AGENT, Jar,
    Session, jar_from_json, jar_to_json, new_jar, value_to_id,
};
use crate::crypto::{self, ParamsEncryptor};
use crate::http::{self, api_headers, build_client, follow_redirects, id_headers};
use crate::{Error, Result};

const CONTINUE: &str = "https://chat.zalo.me/";
const ID: &str = "https://id.zalo.me";
const ACCOUNT_PAGE: &str = "https://id.zalo.me/account?continue=https%3A%2F%2Fchat.zalo.me%2F";
const CHECK_SESSION: &str =
    "https://id.zalo.me/account/checksession?continue=https%3A%2F%2Fchat.zalo.me%2Findex.html";
const WPA: &str = "https://wpa.chat.zalo.me/api/login";
/// Hạn của một mã QR phía client (zca-js dùng 100 s).
const QR_TTL: Duration = Duration::from_secs(100);
/// Thời gian chờ tối đa cho một lần long-poll.
const POLL_TIMEOUT: Duration = Duration::from_secs(60);

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default()
}

// ---------------------------------------------------------------- QR

/// Sự kiện trong lúc đăng nhập QR, để UI hiển thị.
#[derive(Debug, Clone)]
pub enum QrEvent {
    /// Mã QR mới (ảnh PNG). Hết hạn sau khoảng 100 giây.
    Generated { png: Vec<u8> },
    /// Điện thoại đã quét, chờ người dùng bấm xác nhận.
    Scanned {
        display_name: String,
        avatar: String,
    },
    /// Đã xác nhận, đang lấy cookie phiên.
    Confirmed,
}

/// Đăng nhập bằng mã QR. Trả về [`Credentials`] để gọi [`login_cookie`] và lưu lại.
///
/// Mã hết hạn → [`Error::QrExpired`] (gọi lại để tạo mã mới).
pub async fn login_qr(
    user_agent: Option<&str>,
    mut on_event: impl FnMut(QrEvent),
) -> Result<Credentials> {
    let ua = user_agent.unwrap_or(DEFAULT_USER_AGENT);
    let jar = new_jar();
    let client = build_client(jar.clone(), ua)?;

    // 1. Trang đăng nhập → phiên bản script đăng nhập `v`.
    let resp = client.get(ACCOUNT_PAGE).send().await?;
    let html = follow_redirects(&client, resp).await?.text().await?;
    let v = extract_login_version(&html)
        .ok_or_else(|| Error::Login("không tìm thấy phiên bản trang đăng nhập".into()))?;

    // 2. logininfo: chỉ để nhận cookie.
    id_post(
        &client,
        "/account/logininfo",
        &[("continue", CONTINUE), ("v", &v)],
    )
    .await?;

    // 3. Tạo QR.
    let gen_resp = id_post(
        &client,
        "/account/authen/qr/generate",
        &[("cliGenQR", "0"), ("continue", CONTINUE), ("v", &v)],
    )
    .await?;
    let mut qr = api_data(gen_resp)?;
    let mut code = str_field(&qr, "code")?;
    on_event(QrEvent::Generated { png: qr_png(&qr)? });

    // 4. Chờ quét (có thể phải quét lần 2 nếu Zalo yêu cầu).
    loop {
        let scanned = tokio::time::timeout(QR_TTL, async {
            loop {
                let Some(r) = id_poll(
                    &client,
                    "/account/authen/qr/waiting-scan",
                    &[("code", &code), ("continue", CONTINUE), ("v", &v)],
                )
                .await?
                else {
                    continue;
                };
                return api_data(r);
            }
        })
        .await
        .map_err(|_| Error::QrExpired)??;

        match scanned.get("status").and_then(Value::as_i64) {
            Some(5) => return Err(Error::Login("Zalo huỷ phiên quét QR".into())),
            Some(4) => {
                // Cần quét lần 2: mã mới.
                qr = scanned;
                code = str_field(&qr, "code")?;
                on_event(QrEvent::Generated { png: qr_png(&qr)? });
            }
            _ => {
                on_event(QrEvent::Scanned {
                    display_name: opt_str(&scanned, "display_name"),
                    avatar: opt_str(&scanned, "avatar"),
                });
                break;
            }
        }
    }

    // 5. Chờ xác nhận trên điện thoại.
    let confirm = tokio::time::timeout(QR_TTL, async {
        loop {
            let Some(r) = id_poll(
                &client,
                "/account/authen/qr/waiting-confirm",
                &[("code", &code), ("continue", CONTINUE), ("v", &v)],
            )
            .await?
            else {
                continue;
            };
            return Ok::<_, Error>(r);
        }
    })
    .await
    .map_err(|_| Error::QrExpired)??;
    match confirm
        .get("error_code")
        .and_then(Value::as_i64)
        .unwrap_or(-1)
    {
        0 => {}
        -13 => return Err(Error::QrDeclined),
        -14 => return Err(Error::QrExpired),
        _ => return Err(api_error(&confirm)),
    }
    on_event(QrEvent::Confirmed);

    // 6. checksession: theo redirect, lưu cookie ở mọi bước.
    let url = confirm
        .pointer("/data/url")
        .and_then(Value::as_str)
        .filter(|u| !u.is_empty())
        .unwrap_or(CHECK_SESSION)
        .to_owned();
    let resp = client
        .get(url)
        .header(REFERER, "https://id.zalo.me/")
        .send()
        .await?;
    follow_redirects(&client, resp).await?;

    // 7. Kiểm tra đã có phiên trên chat.zalo.me.
    let info = http::json(
        client
            .get("https://jr.chat.zalo.me/jr/userinfo")
            .headers(api_headers())
            .send()
            .await?,
    )
    .await?;
    if info.pointer("/data/logged").and_then(Value::as_bool) != Some(true) {
        return Err(Error::Login("không lấy được phiên sau khi quét QR".into()));
    }

    // 8. imei mới cho thiết bị này.
    let imei = format!("{}-{}", uuid::Uuid::new_v4(), crypto::md5_hex(ua));
    Ok(Credentials {
        imei,
        user_agent: ua.to_owned(),
        language: DEFAULT_LANGUAGE.to_owned(),
        cookies: jar_to_json(&jar)?,
    })
}

/// `https://stc-zlogin.zdn.vn/main-<v>.js` → `<v>`.
fn extract_login_version(html: &str) -> Option<String> {
    const PREFIX: &str = "https://stc-zlogin.zdn.vn/main-";
    html.match_indices(PREFIX).find_map(|(i, _)| {
        let rest = &html[i + PREFIX.len()..];
        let end = rest
            .find(|c: char| !(c.is_ascii_digit() || c == '.'))
            .unwrap_or(rest.len());
        // Phần số chấm ăn luôn dấu "." trước "js": "2.44.12." + "js".
        let (digits, tail) = rest.split_at(end);
        let v = digits.strip_suffix('.')?;
        (!v.is_empty() && tail.starts_with("js")).then(|| v.to_owned())
    })
}

async fn id_post(client: &Client, path: &str, form: &[(&str, &str)]) -> Result<Value> {
    let resp = client
        .post(format!("{ID}{path}"))
        .headers(id_headers())
        .form(form)
        .send()
        .await?;
    let resp = follow_redirects(client, resp).await?;
    let status = resp.status();
    let text = resp.text().await?;
    if !status.is_success() {
        return Err(Error::Http(format!("HTTP {status}")));
    }
    // logininfo có thể trả HTML: không phải lỗi.
    Ok(serde_json::from_str(&text).unwrap_or(Value::Null))
}

/// Long-poll: `None` = gọi lại ngay (HTTP 502/504, hết thời gian chờ, `error_code == 8`).
async fn id_poll(client: &Client, path: &str, form: &[(&str, &str)]) -> Result<Option<Value>> {
    let resp = match client
        .post(format!("{ID}{path}"))
        .headers(id_headers())
        .form(form)
        .timeout(POLL_TIMEOUT)
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) if e.is_timeout() => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let status = resp.status().as_u16();
    if status == 502 || status == 504 {
        return Ok(None);
    }
    let v = http::json(resp).await?;
    if v.get("error_code").and_then(Value::as_i64) == Some(8) {
        return Ok(None);
    }
    Ok(Some(v))
}

fn api_error(v: &Value) -> Error {
    Error::Api {
        code: v.get("error_code").and_then(Value::as_i64).unwrap_or(-1),
        message: opt_str(v, "error_message"),
    }
}

/// `{error_code: 0, data}` → `data`.
fn api_data(v: Value) -> Result<Value> {
    if v.get("error_code").and_then(Value::as_i64) != Some(0) {
        return Err(api_error(&v));
    }
    Ok(v.get("data").cloned().unwrap_or(Value::Null))
}

fn opt_str(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn str_field(v: &Value, key: &str) -> Result<String> {
    v.get(key)
        .and_then(value_to_id)
        .ok_or_else(|| Error::Decode(format!("thiếu trường '{key}'")))
}

fn qr_png(qr: &Value) -> Result<Vec<u8>> {
    let image = str_field(qr, "image")?;
    let b64 = image
        .split_once("base64,")
        .map_or(image.as_str(), |(_, b)| b);
    B64.decode(b64.trim())
        .map_err(|e| Error::Decode(format!("ảnh QR: {e}")))
}

// ---------------------------------------------------------------- cookie

/// Đăng nhập bằng cookie đã có (sau QR hoặc lần chạy trước).
pub async fn login_cookie(creds: &Credentials) -> Result<Zalo> {
    let jar = jar_from_json(&creds.cookies)?;
    let client = build_client(jar.clone(), &creds.user_agent)?;

    // Dò zpw_type/zpw_ver (không được thì dùng mặc định).
    let (api_type, api_version) = detect_api_version(&client)
        .await
        .unwrap_or((DEFAULT_API_TYPE, DEFAULT_API_VERSION));

    // Pre-session getServerInfo: lấy sp_mtn / bkt (lỗi thì bỏ qua).
    let mut sp_mtn = json!(-1);
    let mut bkt = json!(-1);
    if let Ok(pre) = server_info(&client, creds, api_type, api_version, &sp_mtn, &bkt).await {
        let dr = settings_of(&pre).pointer("/features/dr_config").cloned();
        if let Some(dr) = dr {
            if let Some(v) = dr.get("supportMaintenance").filter(|v| !v.is_null()) {
                sp_mtn = v.clone();
            }
            if let Some(v) = dr.get("bucketId").filter(|v| !v.is_null()) {
                bkt = v.clone();
            }
        }
    }

    let login_info = get_login_info(&client, creds, api_type, api_version).await?;
    let server = server_info(&client, creds, api_type, api_version, &sp_mtn, &bkt).await?;

    let secret_key = login_info
        .get("zpw_enk")
        .and_then(Value::as_str)
        .ok_or_else(|| Error::Login("thiếu khoá phiên (cookie hết hạn?)".into()))?
        .to_owned();
    let uid = login_info
        .get("uid")
        .and_then(value_to_id)
        .ok_or_else(|| Error::Login("thiếu uid".into()))?;
    let service_map = serde_json::from_value(
        login_info
            .get("zpw_service_map_v3")
            .cloned()
            .unwrap_or(Value::Null),
    )
    .map_err(|e| Error::Decode(format!("service map: {e}")))?;
    let ws_urls = serde_json::from_value(login_info.get("zpw_ws").cloned().unwrap_or(json!([])))
        .unwrap_or_default();

    let session = Session {
        imei: creds.imei.clone(),
        user_agent: creds.user_agent.clone(),
        language: creds.language.clone(),
        uid,
        send2me_id: login_info.get("send2me_id").and_then(value_to_id),
        secret_key,
        api_type,
        api_version,
        service_map,
        ws_urls,
        settings: settings_of(&server).clone(),
        extra_ver: server.get("extra_ver").cloned().unwrap_or(Value::Null),
    };
    Ok(Zalo::new(client, jar, session))
}

fn settings_of(server: &Value) -> &Value {
    server
        .get("setttings")
        .or_else(|| server.get("settings"))
        .unwrap_or(&Value::Null)
}

/// Ký các tham số theo thứ tự, trả về danh sách query (đã có `signkey`).
fn signed_query(kind: &str, pairs: Vec<(&str, Value)>) -> Vec<(String, String)> {
    let map: Map<String, Value> = pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), v.clone()))
        .collect();
    let sign = crypto::sign_key(kind, &map);
    pairs
        .into_iter()
        .map(|(k, v)| (k.to_owned(), crypto::js_to_string(&v)))
        .chain(std::iter::once(("signkey".to_owned(), sign)))
        .collect()
}

async fn get_login_info(
    client: &Client,
    creds: &Credentials,
    api_type: i32,
    api_version: i32,
) -> Result<Value> {
    let enc = ParamsEncryptor::new(api_type, &creds.imei, now_ms())?;
    let data = json!({
        "computer_name": "Web",
        "imei": creds.imei,
        "language": creds.language,
        "ts": now_ms(),
    });
    let mut query = signed_query(
        "getlogininfo",
        vec![
            ("zcid", json!(enc.zcid)),
            ("zcid_ext", json!(enc.zcid_ext)),
            ("enc_ver", json!(crypto::ENC_VER)),
            ("params", json!(enc.encode(&data.to_string())?)),
            ("type", json!(api_type)),
            ("client_version", json!(api_version)),
        ],
    );
    query.push(("nretry".into(), "0".into()));
    query.push(("zpw_ver".into(), api_version.to_string()));
    query.push(("zpw_type".into(), api_type.to_string()));

    let outer = http::json(
        client
            .get(format!("{WPA}/getLoginInfo"))
            .headers(api_headers())
            .query(&query)
            .send()
            .await?,
    )
    .await?;
    if outer.get("error_code").and_then(Value::as_i64) != Some(0) {
        return Err(api_error(&outer));
    }
    let data = outer
        .get("data")
        .and_then(Value::as_str)
        .ok_or_else(|| Error::Login("getLoginInfo không có dữ liệu".into()))?;
    let inner = crypto::decrypt_resp(&enc.encrypt_key, data)?;
    if !inner.is_object() {
        return Err(Error::Login("getLoginInfo giải mã không ra object".into()));
    }
    api_data(inner)
}

async fn server_info(
    client: &Client,
    creds: &Credentials,
    api_type: i32,
    api_version: i32,
    sp_mtn: &Value,
    bkt: &Value,
) -> Result<Value> {
    let query = signed_query(
        "getserverinfo",
        vec![
            ("imei", json!(creds.imei)),
            ("type", json!(api_type)),
            ("client_version", json!(api_version)),
            ("computer_name", json!("Web")),
            ("sp_mtn", sp_mtn.clone()),
            ("bkt", bkt.clone()),
            ("floatMenuPos", json!("null")),
        ],
    );
    let v = http::json(
        client
            .get(format!("{WPA}/getServerInfo"))
            .headers(api_headers())
            .query(&query)
            .send()
            .await?,
    )
    .await?;
    match v.get("data") {
        Some(d) if !d.is_null() => Ok(d.clone()),
        _ => Err(Error::Login(format!(
            "getServerInfo: {}",
            opt_str(&v, "error_message")
        ))),
    }
}

/// Dò `zpw_type`/`zpw_ver` từ script của Zalo Web (mục 2).
async fn detect_api_version(client: &Client) -> Option<(i32, i32)> {
    let html = client
        .get("https://chat.zalo.me/")
        .header("accept", "text/html")
        .send()
        .await
        .ok()?
        .text()
        .await
        .ok()?;
    let bundle = between(&html, "__ZaBUNDLENAME__", ";")
        .and_then(|s| s.split(['\'', '"']).nth(1).map(str::to_owned))
        .unwrap_or_else(|| "WEB".into());

    let mut scripts: Vec<String> = html
        .split("<script")
        .skip(1)
        .filter_map(|tag| between(tag, "src=\"", "\"").map(str::to_owned))
        .filter(|src| src.ends_with(".js"))
        .filter(|src| {
            url::Url::parse(src)
                .ok()
                .and_then(|u| u.host_str().map(|h| h.starts_with("zalo-chat-static.")))
                .unwrap_or(false)
        })
        .collect();
    scripts.sort_by_key(|s| !s.contains("/default-embed-render."));

    for src in scripts {
        let Ok(resp) = client.get(&src).send().await else {
            continue;
        };
        let Ok(js) = resp.text().await else { continue };
        if let Some(found) = parse_api_version(&js, &bundle) {
            return Some(found);
        }
    }
    None
}

fn between<'a>(s: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let i = s.find(start)? + start.len();
    let j = s[i..].find(end)?;
    Some(&s[i..i + j])
}

fn leading_int(s: &str) -> Option<i32> {
    let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    s[..end].parse().ok()
}

/// `apiVersion:(\d+)` và `apiType:(?:"embed"===__ZaBUNDLENAME__?(\d+):(\d+)|(\d+))`.
fn parse_api_version(js: &str, bundle: &str) -> Option<(i32, i32)> {
    let ver = js
        .match_indices("apiVersion:")
        .find_map(|(i, m)| leading_int(&js[i + m.len()..]))?;
    let ty = js.match_indices("apiType:").find_map(|(i, m)| {
        let rest = &js[i + m.len()..];
        if let Some(n) = leading_int(rest) {
            return Some(n);
        }
        let rest = rest.strip_prefix("\"embed\"===__ZaBUNDLENAME__?")?;
        let a = leading_int(rest)?;
        let b = leading_int(rest.split_once(':')?.1)?;
        Some(if bundle == "embed" { a } else { b })
    })?;
    Some((ty, ver))
}

/// Đăng xuất (mục 3.5): huỷ phiên phía Zalo và xoá cookie các domain.
pub(crate) async fn logout(client: &Client, jar: &Jar) -> Result<()> {
    let token = id_post(client, "/jr/logout-token", &[("continue", CONTINUE)]).await?;
    let token = str_field(&api_data(token)?, "token")?;
    let resp = client
        .post(format!("{ID}/account/logout"))
        .headers(id_headers())
        .form(&[("token", token.as_str())])
        .send()
        .await?;
    let html = resp.text().await?;
    let urls: Vec<String> = html
        .find("listSetSidUrls")
        .and_then(|i| between(&html[i..], "[", "]"))
        .and_then(|arr| serde_json::from_str(&format!("[{arr}]")).ok())
        .unwrap_or_default();
    for u in urls {
        if let Ok(r) = client
            .get(&u)
            .header(REFERER, "https://id.zalo.me/")
            .send()
            .await
        {
            let _ = follow_redirects(client, r).await;
        }
    }
    if let Ok(mut store) = jar.lock() {
        store.clear();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_version_from_html() {
        let html = r#"<script src="https://stc-zlogin.zdn.vn/main-2.44.12.js"></script>"#;
        assert_eq!(extract_login_version(html).as_deref(), Some("2.44.12"));
        assert_eq!(extract_login_version("<html></html>"), None);
    }

    #[test]
    fn api_version_from_script() {
        let js = r#"a={apiVersion:671,apiType:"embed"===__ZaBUNDLENAME__?31:30,x:1}"#;
        assert_eq!(parse_api_version(js, "WEB"), Some((30, 671)));
        assert_eq!(parse_api_version(js, "embed"), Some((31, 671)));
        assert_eq!(
            parse_api_version("apiType:24,apiVersion:9", "WEB"),
            Some((24, 9))
        );
        assert_eq!(parse_api_version("nothing", "WEB"), None);
    }

    #[test]
    fn signed_query_keeps_order_and_signs() {
        let q = signed_query("x", vec![("b", json!(2)), ("a", json!("1"))]);
        let keys: Vec<_> = q.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, ["b", "a", "signkey"]);
        assert_eq!(q[2].1, crypto::md5_hex("zsecurex12"));
    }
}
