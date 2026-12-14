# Ghi chú giao thức Zalo Web (cho crate `zproto`)

> **Ghi công.** Tài liệu này tóm tắt hành vi của thư viện **zca-js** (https://github.com/RFS-ADRENO/zca-js),
> MIT License, **Copyright (c) 2024 - 2025 RFS-ADRENO, truong9c2208, JustKemForFun** (theo file `LICENSE` của zca-js).
> Đọc tại commit **`7d514b9c1b761521d5763a391858efe64b291430`** (HEAD ngày 2026-11-27, `package.json` version 2.4.0).
> Toàn văn giấy phép giữ trong `NOTICE` của Nhắn. Không lấy gì từ `todo-laterx/zalux-r`.
>
> Đây là giao thức **không chính thức**: Zalo có thể đổi bất cứ lúc nào. Mọi chỗ ghi "(chưa chắc)" cần kiểm chứng bằng test live `#[ignore]`.

Mục lục
1. Ghi công (ở trên)
2. Context / phiên đăng nhập
3. Đăng nhập (cookie, QR) và mã hoá
4. Dựng request API chung
5. WebSocket listen
6. Bảng API cho MVP
7. Gửi file/ảnh (upload chunk)
8. Điểm dễ sai / mơ hồ
9. Phụ lục: test vector tham khảo

Quy ước: `ms()` = Unix time tính bằng mili-giây (JS `Date.now()`); `md5hex(s)` = MD5 của chuỗi UTF-8, xuất hex **chữ thường**;
"JSON" = `JSON.stringify` của JS (giữ thứ tự key theo thứ tự chèn, không khoảng trắng).

---

## 2. Context / phiên đăng nhập

Trạng thái phiên (zca-js `ContextSession`):

| Trường | Nguồn | Ghi chú |
|---|---|---|
| `imei` | Login cookie: người dùng cung cấp (= `localStorage.z_uuid` của Zalo Web). Login QR: tự sinh `uuid_v4() + "-" + md5hex(userAgent)` | Gửi trong hầu hết params. Phải ổn định giữa các lần đăng nhập → lưu cùng phiên. |
| `cookie` | Cookie jar (domain `chat.zalo.me`, `.zalo.me`, `id.zalo.me`, ...) | Khi import cookie: bỏ dấu `.` đầu domain; domain trống → `chat.zalo.me`. |
| `userAgent` | Người dùng cung cấp; QR mặc định `Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:133.0) Gecko/20100101 Firefox/133.0` | Phải giống UA lúc tạo cookie/imei. |
| `language` | Mặc định `"vi"` | |
| `secretKey` | `loginInfo.zpw_enk` (chuỗi **base64**) | Khoá AES cho mọi `params` và mọi response sau login. |
| `uid` | `loginInfo.uid` | ID tài khoản mình. |
| `API_TYPE` (`zpw_type`) | Mặc định **30**; tự dò từ Zalo Web | |
| `API_VERSION` (`zpw_ver`, `client_version`) | Mặc định **695**; tự dò từ Zalo Web | Live 2026-12-12 dò được **699** (type 30). |
| `zpwServiceMap` | `loginInfo.zpw_service_map_v3` | Map `tên service → [URL gốc, ...]`. |
| wsUrls | `loginInfo.zpw_ws` (mảng URL `wss://...`) | Cho listener. |
| `settings` | `getServerInfo().setttings` (**3 chữ t**, lỗi chính tả của Zalo) hoặc `.settings` | Dùng `features.sharefile.*`, `features.socket.*`, `keepalive.*`. |
| `extraVer` | `getServerInfo().extra_ver` | `extraVer.phonebook` dùng cho `getUserInfo`. |
| `loginInfo` | Toàn bộ data của getLoginInfo | Có thêm `viewerkey`, `send2me_id`, `public_ip`, ... |

### Dò `zpw_ver` / `zpw_type` (tuỳ chọn)
1. `GET https://chat.zalo.me/` (kèm cookie, header kiểu trình duyệt) → HTML.
2. `bundleName` = regex `__ZaBUNDLENAME__\s*=\s*['"](\w+)['"]`, mặc định `"WEB"`.
3. Lấy mọi `<script src="...js">` có hostname bắt đầu bằng `zalo-chat-static.`; ưu tiên file khớp `/default-embed-render.<hex>.js`.
4. Trong từng script: `apiVersion:(\d+)` và `apiType:(?:"embed"===__ZaBUNDLENAME__\?(\d+):(\d+)|(\d+))`.
   apiType = số literal nếu có, ngược lại `bundleName=="embed"` ? nhóm 1 : nhóm 2.
5. Thất bại → dùng mặc định 30/695. Cache theo URL script (tên file có hash).

### Service map và cách chọn URL
`zpw_service_map_v3` có các key (mỗi key là **mảng** URL): `chat, group, file, profile, friend, group_poll, group_cloud_message,
reaction, conversation, sticker, label, alias, boards, group_board, friend_board, media_store, media_store_send2me, zcloud,
zcloud_up_file, up_file, auto_reply, quick_message, sync_action, voice_call, zimsg, push_act, consent, ...`.
zca-js **luôn dùng phần tử `[0]`**. URL endpoint = `service[0] + path`. Không hard-code host.

---

## 3. Đăng nhập và mã hoá

### 3.1 Primitive mã hoá (pseudo-code chính xác)

Tất cả đều **AES-CBC, IV = 16 byte 0x00, padding PKCS#7**. Độ dài khoá suy ra từ số byte khoá (16→AES-128, 24→AES-192, 32→AES-256).

```
// --- ký request ---
fn sign_key(type: &str, params: ordered_map) -> String:
    keys = params.keys() sắp xếp tăng dần (so sánh UTF-16 code unit, như Array.sort mặc định)
    s = "zsecure" + type
    for k in keys: s += js_to_string(params[k])   // số → thập phân, chuỗi giữ nguyên
    return md5hex(s)                                // hex thường

// --- ParamsEncryptor (chỉ dùng cho getLoginInfo) ---
ZCID_KEY = "3FC4F0D2AB50057BCE0D90D9187A22B1"     // 32 ký tự ASCII → dùng UTF-8 bytes → AES-256

fn zcid(type: i32, imei: &str, first_launch_ms: i64) -> String:
    msg = format!("{type},{imei},{first_launch_ms}")
    ct  = aes_cbc_zero_iv(key = ZCID_KEY.as_bytes(), plaintext = msg.utf8)
    return hex(ct).to_uppercase()

fn zcid_ext() -> String:          // chuỗi hex ngẫu nhiên, dài 6..12 ký tự (zca-js: Math.random().toString(16))
    return random_hex_lowercase(len in 6..=12)

fn even(s) = các ký tự ở vị trí 0,2,4,...   ; fn odd(s) = vị trí 1,3,5,...

fn encrypt_key(zcid, zcid_ext) -> String:     // 32 ký tự
    n = md5hex(zcid_ext).to_uppercase()
    return even(n)[0..8] + even(zcid)[0..12] + reverse(odd(zcid))[0..12]
    // reverse TRƯỚC rồi mới lấy 12 phần tử đầu (tức 12 ký tự lẻ CUỐI, theo thứ tự ngược)

fn encode_aes_login(key_str, message) -> String:       // ParamsEncryptor.encodeAES(..., "base64", false)
    return base64(aes_cbc_zero_iv(key = key_str.utf8 (32 byte → AES-256), message.utf8))

fn decrypt_resp(key_str, data) -> Json:                 // dùng để giải getLoginInfo
    data = percent_decode(data)                         // decodeURIComponent
    pt = aes_cbc_zero_iv_decrypt(key = key_str.utf8, base64_decode(data))
    return json_parse(utf8(pt))

// --- mã hoá phiên (sau login) ---
fn encode_aes(secret_key_b64, plaintext) -> String:     // utils.encodeAES
    key = base64_decode(secret_key_b64)                 // khoá = BYTES đã giải base64 (KHÁC login!)
    return base64(aes_cbc_zero_iv(key, plaintext.utf8))

fn decode_aes(secret_key_b64, data) -> String:          // utils.decodeAES
    data = percent_decode(data)
    key = base64_decode(secret_key_b64)
    return utf8(aes_cbc_zero_iv_decrypt(key, base64_decode(data)))
```

Khác biệt quan trọng: khoá login (`encryptKey`, `ZCID_KEY`) dùng **bytes UTF-8 của chuỗi**; khoá phiên `zpw_enk` dùng **bytes sau khi giải base64**.
Độ dài `zpw_enk` sau giải base64 chưa xác minh (crypto-js tự chọn AES-128/192/256 theo độ dài khoá) → Rust cũng phải chọn theo độ dài, không giả định cố định.

### 3.2 Đăng nhập bằng cookie (`Zalo.login`)
Đầu vào: `imei`, `cookie[]`, `userAgent`, `language?` (mặc định `vi`), `viewerKey?`.

1. (Tuỳ chọn) dò `zpw_ver/zpw_type` (mục 2).
2. **Pre-session getServerInfo** (lỗi thì bỏ qua): gọi như bước 4 nhưng `sp_mtn=-1, bkt=-1`, thêm `viewerKey` nếu có.
   Lấy `(setttings||settings).features.dr_config.{supportMaintenance, bucketId}` → `spMtn`, `bkt`.
3. **getLoginInfo**:
   ```
   flt = ms()
   z   = zcid(API_TYPE, imei, flt);  ext = zcid_ext();  ek = encrypt_key(z, ext)
   data_json = JSON {"computer_name":"Web","imei":imei,"language":language,"ts":ms()}
   params (theo thứ tự): zcid=z, zcid_ext=ext, enc_ver="v2", params=encode_aes_login(ek, data_json),
                         type=API_TYPE, client_version=API_VERSION
   params.signkey = sign_key("getlogininfo", params)        // ký 6 key trên
   GET https://wpa.chat.zalo.me/api/login/getLoginInfo?<params>&signkey=..&nretry=0&zpw_ver=..&zpw_type=..
   ```
   (`nretry`, `zpw_ver`, `zpw_type` thêm SAU khi ký → không nằm trong chữ ký.)
   Response JSON `{error_code, data: "<base64>"}` → `decrypt_resp(ek, data)` → `{error_code, error_message, data: loginInfo}`.
   Nếu kết quả không phải object → thất bại.
4. **getServerInfo** (sau login):
   ```
   params: imei, type=API_TYPE, client_version=API_VERSION, computer_name="Web", sp_mtn=spMtn|-1, bkt=bkt|-1,
           floatMenuPos="null" (chuỗi "null")  [, viewerKey nếu pre-session]
   params.signkey = sign_key("getserverinfo", params)
   GET https://wpa.chat.zalo.me/api/login/getServerInfo?<params>      // KHÔNG thêm zpw_ver/zpw_type
   ```
   Response **không mã hoá**: `{data: {setttings|settings, extra_ver, ...}}`; `data == null` → lỗi (`error_message`).
5. `secretKey = loginInfo.zpw_enk`, `uid = loginInfo.uid`, `settings`, `extraVer`, service map, `zpw_ws`.

### 3.3 Đăng nhập QR (`Zalo.loginQR`)
Cookie jar mới, rỗng. Mọi request dưới đây dùng header kiểu Chrome (`sec-ch-ua`, `sec-fetch-*`, `Referer: https://id.zalo.me/account?continue=https%3A%2F%2Fchat.zalo.me%2F`), body `application/x-www-form-urlencoded`.

| Bước | Request | Ghi chú |
|---|---|---|
| 1 | `GET https://id.zalo.me/account?continue=https%3A%2F%2Fchat.zalo.me%2F` | Lấy `v` = regex `https://stc-zlogin\.zdn\.vn/main-([\d.]+)\.js` trong HTML. Không có → lỗi. |
| 2 | `POST https://id.zalo.me/account/logininfo` form `continue=https://chat.zalo.me/`, `v` | Kết quả bỏ qua (chỉ để lấy cookie). |
| 3 | `POST .../account/authen/qr/generate` form `cliGenQR=0`, `continue`, `v` | `data = {code, image: "data:image/png;base64,...", options:{enabledCheckOCR, enabledMultiLayer}, token}`. Hiển thị `image` (bỏ prefix). Hẹn giờ hết hạn **100 s** phía client. |
| 4 | `POST .../account/authen/qr/waiting-scan` form `code`, `continue`, `v` | Long-poll. HTTP 502/504 hoặc `error_code == 8` → gọi lại ngay. `data = {avatar, display_name, status?, code?, token?, image?}`. `status==5` → thất bại. `status==4` → **cần quét lần 2**: thay `code/token/image` bằng giá trị mới, hiển thị lại, quay lại bước 4. Ngược lại → đã quét. |
| 5 | `POST .../account/authen/qr/waiting-confirm` form `code`, `continue`, `v` | Long-poll như trên (8/502/504 → lặp). `error_code`: `0` ok (`data.url?`), `-13` người dùng từ chối, `-14` hết hạn (tạo QR mới), khác → lỗi. |
| 6 | `GET data.url` hoặc `https://id.zalo.me/account/checksession?continue=https%3A%2F%2Fchat.zalo.me%2Findex.html` | **Tắt auto-redirect**, tự theo `Location` từng bước bằng GET, đặt `Referer: https://id.zalo.me/`, lưu `Set-Cookie` ở **mỗi** bước. |
| 7 | `GET https://jr.chat.zalo.me/jr/userinfo` | `data.logged == true` → thành công; `data.info = {name, avatar}`. |
| 8 | `imei = uuid_v4() + "-" + md5hex(userAgent)`; xuất cookie jar → chạy **login cookie** (3.2). | |

Hủy/thử lại: client dừng long-poll (abort) và chạy lại từ bước 1.

### 3.4 Cookie và redirect (hàm `request` chung)
- Mọi response: đọc **tất cả** header `Set-Cookie` (không split theo `", "` vì `Expires` có dấu phẩy) và lưu vào jar.
- Nếu response có header `Location`: gọi lại bằng **GET** tới URL đó, header `Referer: https://id.zalo.me/`. Trong Rust: dùng `redirect::Policy::none()` + vòng lặp thủ công + cookie store chung.
- Header `Cookie` mỗi request = cookie khớp origin của URL đích.

### 3.5 Đăng xuất (`logout`)
1. `POST https://id.zalo.me/jr/logout-token` form `continue=https://chat.zalo.me/` → `{error_code:0, data:{token}}`.
2. `POST https://id.zalo.me/account/logout` form `token` → HTML; regex `listSetSidUrls\s*:\s*(\[[^\]]*\])` → mảng URL.
3. `GET` từng URL (Referer `https://id.zalo.me/`) để xoá cookie từng domain; dừng listener.

---

## 4. Dựng request API chung

### 4.1 Header mặc định (mọi request HTTP sau login)
```
Accept: application/json, text/plain, */*
Accept-Encoding: gzip, deflate, br, zstd
Accept-Language: en-US,en;q=0.9
content-type: application/x-www-form-urlencoded     (multipart thì ghi đè bằng multipart/form-data; boundary=...)
Cookie: <cookie jar cho origin của URL>
Origin: https://chat.zalo.me
Referer: https://chat.zalo.me/
User-Agent: <userAgent>
```

### 4.2 URL (`makeURL`)
```
fn make_url(base, extra: ordered list (k,v), add_version = true):
    url = parse(base); for (k,v) in extra: url.query.append(k, v.to_string())
    if add_version:
        if !has("zpw_ver"):  set("zpw_ver",  API_VERSION)
        if !has("zpw_type"): set("zpw_type", API_TYPE)
```
zca-js thường gọi 2 lần: lần 1 dựng `serviceURL` (`service[0] + path`, có thể kèm `nretry=0`), lần 2 thêm `params=...`.
Thứ tự query vì vậy là `[nretry, ]zpw_ver, zpw_type, params` — server không phụ thuộc thứ tự (chưa thấy trường hợp ngược lại).
Một số endpoint dựng `serviceURL` có `?nretry=0` rồi mới nối thêm path (vd. `.../api/message` + `/sms`) — path đi trước query, kết quả `.../api/message/sms?nretry=0&zpw_ver=..&zpw_type=..`.

### 4.3 Mã hoá tham số
```
plain = JSON(params_object)                     // bỏ các key undefined
enc   = encode_aes(secretKey, plain)            // base64
GET : make_url(serviceURL, [("params", enc)])                 → query string (percent-encode '+', '/', '=')
POST: body form-urlencoded "params=<enc percent-encoded>"     (URLSearchParams)
```
Một số endpoint đặc biệt: `createGroup` POST nhưng `params` nằm trên **query**, body rỗng; upload dùng `params` trên query + body multipart.

### 4.4 Giải mã response (`handleZaloResponse` / `resolveResponse`)
```
if http_status not 2xx: Err("Request failed with status code N")
outer = json(body)                      // {error_code, error_message, data}
if outer.error_code != 0: Err(ZaloApiError{message: outer.error_message, code: outer.error_code})
if encrypted (mặc định true):
    inner = json(decode_aes(secretKey, outer.data))     // {error_code, error_message, data}
else:
    inner = outer                                       // vd. keepAlive
if inner.error_code != 0: Err(ZaloApiError{inner.error_message, inner.error_code})
return inner.data
```
- `data` sau giải mã đôi khi **lại là chuỗi JSON** (vd. `getCloudMessage`, `getGroupChatHistory`, `addReaction.msgIds`) → parse thêm lần nữa nếu là string.
- Lỗi parse/giải mã → `"Failed to parse response data"` (không có code).
- Mã lỗi gặp trong code: `-69` (getCloudMessage: hết dữ liệu, ngừng phân trang), `216` (findUser: có vẻ là "không tìm thấy/ẩn" — chưa chắc).
- Response HTTP thường dùng `JSON.parse` thường (số lớn mất chính xác) — nhưng ID thường là string; trong Rust nên nhận ID dạng "string hoặc number".

### 4.5 Quy ước dữ liệu chung
- `clientId` / `cliMsgId` = `ms()` lúc gửi (số). Khi tạo nhiều trong một lần gửi thì tăng dần `+1`.
- User thread: khoá `toid`; Group thread: khoá `grid` (thường kèm `imei`, đôi khi `visibility: 0`).
- Trong event, `uidFrom == "0"` nghĩa là **chính mình** gửi (từ thiết bị khác); `idTo == "0"` nghĩa là gửi tới mình.
- `AvatarSize`: 120 (Small, mặc định), 160, 240.
- `ThreadType`: User=0, Group=1. `DestType`: Group=1, User=3, Page=5.

## 5. WebSocket listen

### 5.1 Kết nối
- URL = `make_url(loginInfo.zpw_ws[i], [("t", ms())])` → thêm `t`, `zpw_ver`, `zpw_type`. Bắt đầu với `i = 0`.
- Header handshake:
  ```
  accept-encoding: gzip, deflate, br, zstd
  accept-language: en-US,en;q=0.9
  cache-control: no-cache
  origin: https://chat.zalo.me
  prgama: no-cache                  (sic — zca-js viết sai "pragma"; không quan trọng)
  sec-websocket-extensions: permessage-deflate; client_max_window_bits
  user-agent: <userAgent>
  cookie: <cookie jar cho https://chat.zalo.me>     (lấy theo chat.zalo.me, KHÔNG theo host ws)
  ```
  (Host/Upgrade/Connection/Sec-WebSocket-Version do thư viện WS tự đặt.) Nên bật `permessage-deflate` nếu crate WS hỗ trợ.

### 5.2 Khung nhị phân
Mọi message là **binary**:
```
byte 0      : version (u8)          — hiện luôn 1
byte 1..2   : cmd     (u16 little-endian)
byte 3      : subCmd  (u8 / i8)
byte 4..    : payload = JSON UTF-8
```
Gửi: `[version, cmd & 0xFF, cmd >> 8, subCmd] + JSON(data)`. (zca-js ghi `setInt32LE(1, cmd)` rồi ghi đè byte 3 bằng subCmd — tương đương u16 LE, chỉ đúng khi cmd < 65536.)
Nhận: payload rỗng → bỏ qua. Payload là JSON; với event có dữ liệu thì dạng `{"data": "<chuỗi>", "encrypt": 0|1|2|3, ...}`.

### 5.3 Cipher key và giải mã event (`decodeEventData`)
- Frame đầu tiên quan trọng: `version=1, cmd=1, subCmd=1`, JSON **không mã hoá** có trường `key` (chuỗi base64) → lưu làm `cipherKey`, bắt đầu ping. Mất kết nối thì `cipherKey` bị xoá, chờ key mới.
```
fn decode_event(parsed, cipher_key) -> Json:
    require parsed.data is string, parsed.encrypt is number in 0..=3
    match encrypt:
      0 => return json_parse(parsed.data)                       // data là chuỗi JSON thường
      1 => buf = base64_decode(parsed.data)                     // KHÔNG percent-decode
           plain = zlib_inflate(buf)
      2 => buf = base64_decode(percent_decode(parsed.data))
           plain = zlib_inflate(aes_gcm_decrypt(buf))
      3 => buf = base64_decode(percent_decode(parsed.data))
           plain = aes_gcm_decrypt(buf)                         // không nén
    return json_parse_bigint(utf8(plain))

fn aes_gcm_decrypt(buf):            // yêu cầu cipher_key có và buf.len() >= 48
    key   = base64_decode(cipher_key)          // độ dài khoá chưa xác minh → chọn AES-128/256 theo len
    iv    = buf[0..16]                          // NONCE 16 BYTE (không phải 12!)
    aad   = buf[16..32]
    ct_tag= buf[32..]                           // tag 16 byte ở CUỐI ct_tag
    return AES-GCM-decrypt(key, iv, aad, ct_tag, tag_len = 128 bit)
```
`zlib_inflate`: zca-js dùng `pako.inflate` (mặc định tự nhận zlib/gzip header). Trong Rust dùng `flate2::ZlibDecoder`, fallback `GzDecoder`.
**Live 2026-12-12:** server thực sự gửi payload **gzip** (`1f 8b`) cho cmd 501/510/612 — bắt buộc phải hỗ trợ gzip.
Cũng thấy cmd **621/0** (không có trong zca-js, chưa rõ nghĩa). `settings.features.socket`: `ping_interval=180000`,
`close_and_retry_codes=[5008,5007,3003,3000,5014,4002,5015,5017]` (1006 không nằm trong danh sách; `retries` có thêm khoá
`cannot_reach_server`, `no_network`). `getFriendOnlines` (`profile[0]/api/social/friend/onlines`) trả HTTP 404.
Rust `aes-gcm`: cần kiểu `AesGcm<Aes256, U16>` (nonce 16 byte).
Kết quả giải mã là object; zca-js dùng `result.data` (gọi là `parsedData` dưới đây).
JSON event được parse bằng `json-bigint` → số nguyên lớn phải giữ nguyên (Rust: `serde_json` với `arbitrary_precision`, hoặc kiểu ID chấp nhận số/chuỗi).

### 5.4 Bảng event (server → client)
"self" = `uidFrom == "0"`; zca-js bỏ event self nếu `selfListen=false`. **Client Nhắn cần giữ event self** (tin gửi từ điện thoại) và tự map `"0"` → `uid` của mình.

| version/cmd/subCmd | Trường trong `parsedData` | Ý nghĩa / xử lý |
|---|---|---|
| 1 / 1 / 1 | `key` (không mã hoá) | Cipher key; khởi động ping. |
| 1 / 501 hoặc 551 / 0 | `msgs[]` (TMessage) | Tin nhắn 1-1. Nếu `msg.content` là object có `deleteMsg` → **undo** (thu hồi). 551 chưa rõ nghĩa (chưa chắc: tin từ OA/thiết bị khác) — xử lý như 501. |
| 1 / 521 / 0 | `groupMsgs[]` (TGroupMessage) | Tin nhắn nhóm; `content.deleteMsg` → undo nhóm. |
| * / 612 / * | `reacts[]`, `reactGroups[]` | Reaction realtime; `react.content` là **chuỗi JSON** → parse ra `{rMsg:[{gMsgID,cMsgID,msgType}], rIcon, rType, source}`. |
| * / 610 hoặc 611 / * | `reacts[]` (610) hoặc `reactGroups[]` (611) | Trả lời `requestOldReactions` (reaction cũ). zca-js không parse `content` ở đây (có thể vẫn là chuỗi). |
| * / 510 / 1 | `msgs[]` | Trả lời `requestOldMessages` User (tin cũ). |
| * / 511 / 1 | `groupMsgs[]` | Trả lời `requestOldMessages` Group. |
| * / 602 / 0 | `actions[]` | `act_type=="typing"`: `act=="typing"` (1-1, `{uid, ts, isPC}`) hoặc `"gtyping"` (nhóm, thêm `gid`). `action.data` là JSON **thiếu dấu ngoặc** → parse `"{" + data + "}"`. Nhóm 2 người không có gtyping. |
| * / 502 / 0 | `delivereds[]`, `seens[]` | 1-1: delivered `{msgId, seen, deliveredUids[], seenUids[], realMsgId, mSTs}` (threadId = `deliveredUids[0]`); seen `{idTo, msgId, realMsgId}` (threadId = `idTo`). |
| * / 522 / 0 | `delivereds[]` (+`groupId`), `groupSeens[]` `{msgId, groupId, seenUids[]}` | Nhóm. "self" nếu `uid` nằm trong `deliveredUids`/`seenUids`. |
| 1 / 601 / 0 | `controls[]`, mỗi cái có `content.{act_type, act, data, fileId}` | Xem bảng con dưới. |
| 1 / 3000 / 0 | — | **Duplicate connection**: có phiên web khác mở → client tự `close(3000)`. |

`controls[].content.act_type`:
- `"file_done"`: upload video/file xong → `{fileUrl: content.data.url, fileId: content.fileId}` (xem mục 7).
- `"group"`: group event. Bỏ qua `act=="join_reject"` (Zalo gửi kèm cả join). `content.data` có thể là chuỗi JSON → parse. `act` ∈ `join_request, join, leave, remove_member, block_member, update_setting, update_avatar, update, new_link, add_admin, remove_admin, new_pin_topic, update_pin_topic, update_topic, update_board, remove_board, reorder_pin_topic, unpin_topic, remove_topic, accept_remind, reject_remind, remind_topic` (khác → unknown). threadId = `data.groupId` hoặc `data.group_id`. Trường chính: `groupId, creatorId, groupName, sourceId, updateMembers[{id,dName,avatar,type}], groupSetting, time, avt, ...`.
- `"fr"`: friend event. Bỏ qua `act=="req"` (trùng với `req_v2`). `act`: `add, remove, block, unblock, block_call, unblock_call` (data là **uid dạng chuỗi/số**), `req_v2` (lời mời: `fromUid, toUid, ...`), `reject`, `undo_req` (`toUid`), `seen_fr_req`, `pin_unpin`, `pin_create` (`topic.params` là chuỗi JSON cần parse; `conversationId`, `actorId`).
- `"transfer_sync2"`: điều khiển tính năng "đồng bộ từ thiết bị khác" (ngoài MVP).

### 5.5 TMessage (trường quan trọng)
`actionId, msgId, cliMsgId, msgType, uidFrom, idTo, dName, ts (chuỗi ms), status, content, ttl, cmd, st, at, realMsgId, quote?, propertyExt?, mentions? (nhóm: [{uid,pos,len,type}], type 1 = @All với uid "-1")`.
- `content`: chuỗi (text, `msgType=="webchat"`) hoặc object `{title, description, href, thumb, childnumber, action, params (chuỗi JSON), type}` cho ảnh/file/link/sticker...
- `msgType` thường gặp: `webchat`(text), `chat.photo`, `chat.sticker`, `share.file`, `chat.video.msg`, `chat.voice`, `chat.gif`, `chat.recommended`/`chat.link`, `chat.location.new`, `chat.doodle`, `chat.todo`, `group.poll`.
- threadId 1-1 = `uidFrom=="0" ? idTo : uidFrom`; nhóm = `idTo`.
- Undo content: `{globalMsgId, cliMsgId, deleteMsg, srcId, destId}` — `globalMsgId` là id tin bị thu hồi.
- `quote`: `{ownerId, cliMsgId, globalMsgId, cliMsgType, ts, msg, attach, fromD, ttl}` (`ownerId` ép về chuỗi).

### 5.6 Client → server qua WS
| Mục đích | version/cmd/subCmd | data |
|---|---|---|
| Ping | 1 / 2 / 1 | `{"eventId": ms()}` (không có `req_id`). Gửi mỗi `settings.features.socket.ping_interval` ms, bắt đầu sau khi nhận cipher key. |
| Tin cũ | 1 / 510 (User) hoặc 511 (Group) / 1 | `{"first":true,"lastId":<msgId|null>,"preIds":[],"req_id":"req_<n>"}` |
| Reaction cũ | 1 / 610 (User) hoặc 611 (Group) / 1 | như trên |
| Request có trả lời (sync 590/591/592) | 1 / cmd / sub | `{"data":{...},"reqId":"req_<n>"}`; trả lời cùng cmd, khớp `reqId` (ngoài MVP) |
`req_<n>`: bộ đếm tăng dần theo kết nối listener.

### 5.7 Đóng kết nối, reconnect, keepalive
- Close code: `1000` thủ công, `1006` bất thường, `3000` duplicate connection, `3003` bị kick.
- Reconnect (chỉ khi `start({retryOnClose:true})`): nếu `code ∈ settings.features.socket.close_and_retry_codes` và `retries[code].count < retries[code].max`:
  `delay = times[count-1]` (hết mảng thì phần tử cuối; `times` có thể là số đơn). Nếu `code ∈ rotate_error_codes` và còn URL chưa dùng → chuyển sang `zpw_ws[++rotateCount]`. Sau `delay` ms mở lại (URL dựng lại với `t` mới).
- Duplicate connection (3000): chỉ **một** kết nối web listener cho mỗi tài khoản; mở Zalo Web trên trình duyệt sẽ đá kết nối của Nhắn (và ngược lại). Nên báo người dùng, không tự reconnect vô hạn.
- HTTP keepAlive (`GET chat[0]/keepalive?params=enc({imei})`, response **không mã hoá**, `{config_vesion}`) — zca-js **không tự gọi định kỳ**; `settings.keepalive.{alway_keepalive, keepalive_duration, time_deactive}` gợi ý chu kỳ (chưa chắc đơn vị, có lẽ giây).

## 6. Bảng API cho MVP

Ký hiệu: `X[0]` = `zpwServiceMap.X[0]`. Tất cả URL qua `make_url` (có `zpw_ver`, `zpw_type`). "enc" = `params` mã hoá (mục 4.3).
Mặc định response mã hoá (mục 4.4) trừ khi ghi khác. Trường `imei` = `ctx.imei`, `language` = `ctx.language`.

### 6.1 Tài khoản / phiên
| API | Method & URL | Tham số (JSON trước khi mã hoá) | Response chính |
|---|---|---|---|
| getOwnId | — | — | `ctx.uid` (không gọi mạng) |
| fetchAccountInfo | GET `profile[0]/api/social/profile/me-v2` (không params) | — | `{profile: User}` |
| keepAlive | GET `chat[0]/keepalive?params=enc` | `{imei}` | **không mã hoá**: `{config_vesion}` |
| logout | xem 3.5 | | |

### 6.2 Danh bạ
| API | Method & URL | Tham số | Response chính |
|---|---|---|---|
| getAllFriends | GET `profile[0]/api/social/friend/getfriends?params=enc` | `{incInvalid:1, page:1, count:20000, avatar_size:120, actiontime:0, imei}` | `User[]`: `userId, username, displayName, zaloName, avatar, bgavatar, cover, gender, dob, sdob, status, phoneNumber, isFr, isBlocked, lastActionTime, lastUpdateTime, isActive, type, isActivePC, isActiveWeb, isValid, globalId, accountStatus, createdTs, ...` |
| getUserInfo | POST `profile[0]/api/social/friend/getprofiles/v2` | `{phonebook_version: extraVer.phonebook, friend_pversion_map: ["<uid>_0", ...], avatar_size, language, show_online_status:1, imei}` (uid chưa có `_` thì thêm `_0`) | `{changed_profiles: {<id>: User}, unchanged_profiles, phonebook_version}` (key có thể là uid hoặc `uid_0` — chưa chắc) |
| findUser | GET `friend[0]/api/friend/profile/get?params=enc` | `{phone, avatar_size:240, language, imei, reqSrc:40}`; nếu `language=="vi"` và số bắt đầu `0` → đổi thành `84...` | `UserBasic {uid, zalo_name, display_name, avatar, cover, status, gender, dob, sdob, globalId}`; lỗi `216` có lẽ = không tìm thấy |
| sendFriendRequest | POST `friend[0]/api/friend/sendreq` | `{toid, msg, reqsrc:30, imei, language, srcParams: JSON{"uidTo":toid}}` | `""` |
| acceptFriendRequest | POST `friend[0]/api/friend/accept` | `{fid, language}` | `""` |
| getFriendRecommendations | GET `friend[0]/api/friend/recommendsv2/list?params=enc` | `{imei}` | `{recommItems: [{dataInfo: {userId, displayName, avatar, recommType, recommTime, recommInfo:{message}}}]}` — `recommType==2` = **lời mời đã nhận**, còn lại là gợi ý. Live: decode OK (Phase 6). Đơn vị `recommTime` chưa rõ (xử lý ms, số nhỏ thì giây). Mã lỗi khi gửi lời mời: `225` = đã là bạn, `222` = họ đã mời mình (Zalo coi như chấp nhận) |
| getSentFriendRequest | GET `friend[0]/api/friend/requested/list?params=enc` | `{imei}` | map `uid → {userId, displayName, avatar, fReqInfo:{message, time}}`; lỗi `112` = không có lời mời nào (map rỗng) |
| getFriendOnlines | GET `profile[0]/api/social/friend/onlines?params=enc` | `{imei}` | `{predefine[], ownerStatus, onlines:[{userId, status}]}` — `status` là chuỗi JSON, lấy `.status` bên trong |
| lastOnline | GET `profile[0]/api/social/profile/lastOnline?params=enc` | `{uid, conv_type:1, imei}` | `{settings:{show_online_status}, lastOnline}` |

### 6.3 Nhóm
| API | Method & URL | Tham số | Response chính |
|---|---|---|---|
| getAllGroups | GET `group_poll[0]/api/group/getlg/v4` (không params) | — | `{version, gridVerMap: {<groupId>: <ver>}}` |
| getGroupInfo | POST `group[0]/api/group/getmg-v2` | `{gridVerMap: JSON{"<gid>":0, ...}}` (giá trị là **chuỗi JSON**) | `{gridInfoMap: {<gid>: GroupInfo + memVerList, pendingApprove}, removedsGroup[], unchangedsGroup[]}`. GroupInfo: `groupId, name, desc, type, creatorId, version, avt, fullAvt, memberIds[], adminIds[], currentMems[], totalMember, maxMember, setting, createdTime, globalId, e2ee` |
| getGroupMembersInfo | GET `profile[0]/api/social/group/members?params=enc` | `{friend_pversion_map: ["<uid>_0"]}` | `{profiles: {<id>: {id, displayName, zaloName, avatar, accountStatus, type, lastUpdateTime, globalId}}, unchangeds_profile}` |
| createGroup | POST `group[0]/api/group/create/v2?params=enc` (**params trên query, body rỗng**) | `{clientId: ms(), gname: name hoặc String(ms()), gdesc:null, members[], membersTypes:[-1,...], nameChanged: 1 nếu có tên else 0, createLink:1, clientLang: language, imei, zsource:601}` | `{groupId, groupType, sucessMembers[] (sic), errorMembers[], error_data}` |
| addUserToGroup | POST `group[0]/api/group/invite/v2` | `{grid, members[], memberTypes:[-1,...], imei, clientLang}` | `{errorMembers[], error_data}` |
| removeUserFromGroup | POST `group[0]/api/group/kickout` | `{grid, members[], imei}` | `{errorMembers[]}` |
| changeGroupName | POST `group[0]/api/group/updateinfo` | `{grid, gname, imei}` (tên rỗng → `String(ms())`) | `{status}` |
| leaveGroup | POST `group[0]/api/group/leave` | `{grids:[gid], imei, silent:0|1, language}` | `{memberError[]}` |

### 6.4 Tin nhắn
| API | Method & URL | Tham số | Response chính |
|---|---|---|---|
| sendMessage text 1-1 | POST `chat[0]/api/message/sms?nretry=0` | `{message, clientId: ms(), imei, ttl:0, toid}` (+`textProperties`, `metaData`) | `{msgId}` |
| sendMessage text nhóm | POST `group[0]/api/group/sendmsg?nretry=0`, hoặc `.../api/group/mention` nếu có `mentionInfo` | `{message, clientId, mentionInfo?: JSON[{pos,uid,len,type}], ttl:0, visibility:0, grid}` | `{msgId}` |
| sendMessage quote | POST `chat[0]/api/message/quote` hoặc `group[0]/api/group/quote` (`?nretry=0`) | `{toid|grid, message, clientId, mentionInfo?, qmsgOwner: quote.uidFrom, qmsgId: quote.msgId, qmsgCliId: quote.cliMsgId, qmsgType: client_msg_type(quote.msgType), qmsgTs: quote.ts, qmsg: <text gốc hoặc "">, imei (chỉ 1-1), visibility:0 (nhóm), qmsgAttach: JSON (chỉ nhóm), qmsgTTL: quote.ttl, ttl:0}` | `{msgId}` |
| sendSticker | POST `chat[0]/api/message/sticker?nretry=0` / `group[0]/api/group/sticker?nretry=0` | `{stickerId, cateId, type, clientId, imei, zsource:101, toid|grid}` | `{msgId}` |
| forwardMessage | POST `file[0]/api/message/mforward` / `file[0]/api/group/mforward` | 1-1: `{toIds:[{clientId, toUid, ttl}], imei, ttl, msgType:"1", totalIds, msgInfo: JSON{message, reference?}, decorLog: JSON(...|null)}`; nhóm: `grids:[{clientId, grid, ttl}]` thay `toIds`, không có imei | `{success:[{clientId,msgId}], fail:[{clientId,error_code}]}` |
| addReaction | POST `reaction[0]/api/message/reaction` / `reaction[0]/api/group/reaction` | `{react_list:[{message: JSON{rMsg:[{gMsgID: int(msgId), cMsgID: int(cliMsgId), msgType:1}], rIcon, rType, source}, clientId: ms()}], toid}` hoặc `{..., grid, imei}` | `{msgIds}` (có thể là chuỗi JSON) |
| undo (thu hồi) | POST `chat[0]/api/message/undo` / `group[0]/api/group/undomsg` | `{msgId, clientId: ms(), cliMsgIdUndo: cliMsgId}` + 1-1 `toid` / nhóm `grid, visibility:0, imei` | `{status}` |
| deleteMessage (xoá phía mình) | POST `chat[0]/api/message/delete` / `group[0]/api/group/deletemsg` | `{toid|grid, cliMsgId: ms(), msgs:[{cliMsgId, globalMsgId, ownerId, destId: threadId}], onlyMe: 0|1}` + `imei` nếu 1-1. 1-1 chỉ cho `onlyMe=1`; tin của mình xoá cho mọi người → dùng undo | `{status}` |
| sendTypingEvent | POST `chat[0]/api/message/typing` / `group[0]/api/group/typing` | 1-1 `{toid, destType:3, imei}`; nhóm `{grid, imei}` | `{status}` |
| sendSeenEvent | POST `chat[0]/api/message/seenv2?nretry=0` / `group[0]/api/group/seenv2?nretry=0` | `{msgInfos: JSON{data:[MI...], senderId|grid: threadId}}` + `imei` nếu nhóm. Tối đa 50 tin, cùng 1 thread | `{status}` |
| sendDeliveredEvent | POST `chat[0]/api/message/deliveredv2` / `group[0]/api/group/deliveredv2` | `{msgInfos: JSON{seen:0|1, data:[MI...], grid? (nhóm)}}` + `imei` nếu nhóm. Tối đa 50 | `""` hoặc `{status}` |
| getCloudMessage (lịch sử nhóm) | GET `group_cloud_message[0]/api/cm/getrecentv2` hoặc `.../api/cm/getoldv2` (`?params=enc&nretry=0`) | `{groupId (bỏ tiền tố "g"), globalMsgId: lastMsgId|"0", count:50, msgIds: [], imei, isOA?:1, src: lastMsgId ? 3 : 1}`; dùng `getoldv2` khi `isOld` của trang trước = 1 | `{groupMsgs[], lastMsgId, minMsgId, maxMsgId, hasMore, isOld, isFiltered, ...}`. Phân trang khi `hasMore==1`; dừng khi trang rỗng và (`isFiltered` hoặc `lastMsgId` không đổi); lỗi `-69` = hết |
| getGroupChatHistory | GET `group[0]/api/group/history?params=enc` `{grid, count}` | **Đã bị Zalo gỡ** (zca-js đánh dấu deprecated) — không dùng | |
| syncMessages | qua WS cmd 590/591/592 + WASM `libzproto` tải từ chat.zalo.me, cần xác nhận trên điện thoại | **Ngoài MVP** (cần chạy WASM của Zalo; không port được thuần Rust) | |

`MI` (message info cho seen/delivered), từ một TMessage:
```
{ "cmi": cliMsgId, "gmi": msgId, "si": uidFrom, "di": (idTo == myUid ? "0" : idTo), "mt": msgType,
  "st": 0, "at": 0, "cmd": 0, "ts": 0 }
```
(zca-js tính `st/at/cmd/ts` bằng biểu thức `x || 0 === x ? 0 : -1` → thực tế luôn ra `0` khi trường có giá trị, `-1` khi thiếu. Gửi `0` là đúng hành vi.)

`client_msg_type(msgType)`: `webchat`→1, `chat.voice`→31, `chat.photo`→32, `chat.sticker`→36, `chat.doodle`→37, `chat.recommended`→38, `chat.link`→38, `chat.location.new`→43, `chat.video.msg`→44, `share.file`→46, `chat.gif`→49, khác→1.

Quote — `qmsg`/`qmsgAttach`: nếu `quote.content` là chuỗi → `qmsg = content`, `qmsgAttach = JSON(quote.propertyExt)`; nếu `msgType=="chat.todo"` → `qmsg = JSON.parse(content.params).item.content`, attach = `{properties:{color:0,size:0,type:0,subType:0,ext:"{\"shouldParseLinkOrContact\":0}"}}`; ngược lại `qmsg=""`, attach = `content + {thumbUrl: content.thumb, oriUrl: content.href, normalUrl: content.href}`. zca-js từ chối quote `webchat` có content object và `group.poll`.

Text style (tuỳ chọn): `textProperties = JSON{"styles":[{start,len,st}], "ver":0}`; `st` ∈ `b, i, u, s, c_db342e, c_f27806, c_f7b503, c_15a85f, f_13, f_18, lst_1, lst_2, ind_<n>0`.
Urgency: `metaData = {urgency: 1|2}` (1 quan trọng, 2 khẩn cấp). Mention chỉ áp dụng cho nhóm; tổng `len` không vượt độ dài tin.

### 6.5 Tiện ích
| API | Method & URL | Tham số | Response |
|---|---|---|---|
| getStickers (gợi ý) | GET `sticker[0]/api/message/sticker/suggest/stickers?params=enc` | `{keyword, gif:1, guggy:0, imei}` | `{sugg_sticker:[{sticker_id,...}], sugg_guggy, sugg_gif}` |
| getStickersDetail | GET `sticker[0]/api/message/sticker/sticker_detail?params=enc` (mỗi sticker 1 request) | `{sid}` | StickerDetail (`id, cateId, type, ...`) |
| getPinConversations | GET `conversation[0]/api/pinconvers/list?params=enc` | `{imei}` | `{conversations: ["u<uid>"|"g<gid>"], version}` |
| setPinnedConversations | POST `conversation[0]/api/pinconvers/updatev2` | `{actionType: 1 ghim | 2 bỏ ghim, conversations: ["u<id>" | "g<id>"]}` | `""` |
| setMute | POST `profile[0]/api/social/profile/setmute` | `{toid, duration (giây; -1 = mãi mãi/bỏ tắt), action: 1 tắt | 3 bật lại, startTime: giây, muteType: 1 user | 2 nhóm, imei}` | `""` |

### 6.6 Bảng reaction (`rIcon` → `rType`, `source` luôn 6)
`/-heart`→5, `/-strong`→3, `:>`→0, `:o`→32, `:-((`→2, `:-h`→20, `:-*`→8, `:')`→7, `/-shit`→66, `/-rose`→120, `/-break`→65,
`/-weak`→4, `;xx`→29, `;-/`→51, `;-)`→45, `/-fade`→121, `/-li`→67, `/-bd`→126, `/-bome`→127, `/-ok`→68, `/-v`→69,
`/-thanks`→70, `/-punch`→71, `/-share`→72, `_()_`→73, `/-no`→131, `/-bad`→132, `/-loveu`→133, `--b`→1, `:((`→16,
`x-)`→21, `8-)`→22, `;-d`→23, `b-)`→26, `:--|`→30, `p-(`→35, `:-bye`→36, `|-)`→38, `:wipe`→39, `:-dig`→42, `&-(`→44,
`:handclap`→46, `>-|`→47, `:-f`→48, `:-l`→49, `:-r`→50, `;-x`→52, `:-o`→53, `;-s`→54, `;-a`→60, `:-<`→61, `:))`→62,
`$-)`→63, `/-beer`→99. Bỏ reaction: `rIcon=""` → rType mặc định **-1**. Icon tuỳ ý: tự cấp `{rType, source, icon}`.

### 6.7 Phase 6.5: bình chọn, hồ sơ, tên gợi nhớ, quản trị nhóm, bảng tin, thẻ phân loại
Nguồn: `apis/*.js` + `models/{Board,Label}.d.ts` của zca-js 2.4.0. Code: `zproto/src/api/{board,profile,group}.rs`,
kiểu ở `zproto/src/types/{board,group,friend}.rs`. "Live" = đã gọi thật (chỉ đọc) bằng tài khoản phụ ngày 2026-12-14
(`cargo test -p zproto --test live_phase65 -- --ignored --nocapture`, chỉ in số lượng/cờ).

| API | Method & URL | Tham số | Response chính |
|---|---|---|---|
| getPollDetail | POST `group[0]/api/poll/detail` | `{poll_id, imei}` | `PollDetail {creator, question, options:[{content, votes, voted, voters[], option_id}], joined, closed, poll_id, allow_multi_choices, allow_add_new_option, is_anonymous, poll_type, created_time, updated_time, expired_time (0 = không hạn), is_hide_vote_preview, num_vote}` (chưa live: tài khoản phụ không ở nhóm nào) |
| votePoll | GET `group[0]/api/poll/vote` | `{poll_id, option_ids:[...], imei}` — `option_ids` là **toàn bộ** lựa chọn sau khi bấm (rỗng = rút phiếu) | `{options: PollOption[]}` |
| createPoll | POST `group[0]/api/poll/create` | `{group_id, question, options:[str], expired_time (ms, 0 = không hạn), pinAct:false, allow_multi_choices, allow_add_new_option, is_hide_vote_preview, is_anonymous, poll_type:0, src:1, imei}` | `PollDetail` |
| lockPoll | POST `group[0]/api/poll/end` | `{poll_id, imei}` | `""` |
| addPollOptions (6.6) | GET `group[0]/api/poll/option/add` | `{poll_id, new_options: JSON[{voted:false, content}], voted_option_ids:[id mình đang chọn]}` — **không** có imei | `{options: PollOption[]}`. Nhắn: chỉ khi chưa khoá và (`allow_add_new_option` hoặc mình tạo); bỏ trùng (kể cả với phương án cũ), ≤ 200 ký tự, tổng ≤ 30; đọc lại `getPollDetail` sau khi thêm. Chưa live |
| getListBoard | GET `group_board[0]/api/board/list` | `{group_id, board_type:0, page, count, last_id:0, last_type:0, imei}` | `{items:[{boardType 1 ghi chú / 2 tin ghim / 3 bình chọn, data}], count}`; `data` = `TopicDetail {id, type, color, emoji, startTime, duration, params (chuỗi JSON: title, msg_type, global_msg_id, senderUid…), creatorId, editorId, createTime, editTime, repeat}` hoặc `PollDetail` |
| createNote | POST `group_board[0]/api/board/topic/createv2` | `{grid, type:0, color:-16777216, emoji:"", startTime:-1, duration:-1, params: JSON{title}, repeat:0, src:1, imei, pinAct: 0/1}` | `TopicDetail` |
| getLabels | GET `label[0]/api/convlabel/get` | `{imei}` | `{labelData (**chuỗi JSON**: [{id, text, textKey, conversations[], color "#rrggbb", offset, emoji, createTime}]), version, lastUpdateTime}`. **Live**: decode OK, 6 thẻ mặc định, version 1, chưa thẻ nào gắn hội thoại |
| updateLabels | POST `label[0]/api/convlabel/update` | `{labelData: JSON(LabelData[]), version (= version hiện tại), imei}` | như getLabels (version mới) |
| getAliasList | GET `alias[0]/api/alias/list` | `{page, count, imei}` | `{items:[{userId, alias}], updateTime}`. **Live**: decode OK (0 tên) |
| changeFriendAlias | GET `alias[0]/api/alias/update` | `{friendId, alias, imei}` | `""` |
| removeFriendAlias | GET `alias[0]/api/alias/remove` | `{friendId}` | `""` |
| removeFriend / blockUser / unblockUser | POST `friend[0]/api/friend/{remove,block,unblock}` | `{fid, imei}` | `""` |
| getRelatedFriendGroup | POST `friend[0]/api/friend/group/related` | `{friend_ids: JSON["<uid>"], imei}` | `{groupRelateds: {<uid>: [gid...]}}`. **Live**: decode OK (bạn không có nhóm chung → không có khoá) |
| getUserInfo (bổ sung) | xem 6.2 | | **Live**: `sdob` dạng `"dd/mm/yyyy"`, `gender` 0 nam / 1 nữ, `isFr` 1, `isBlocked` 0/1 có mặt với bạn bè; `status` (giới thiệu) có thể vắng |
| lastOnline | xem 6.2 | | **Live**: `lastOnline` có giá trị, `settings.show_online_status` true |
| updateProfile | POST `profile[0]/api/social/profile/update` | `{profile: JSON{name, dob:"YYYY-MM-DD", gender: 0 nam / 1 nữ}, biz: "{}", language}` | `""` |
| updateProfileBio | POST `profile[0]/api/social/profile/status` | `{status}` — zca-js gửi `params` **cả trên query lẫn body** | `""` |
| changeAccountAvatar | POST multipart `file[0]/api/profile/upavatar` (`params` trên query) | `{avatarSize:120, clientId: uid + "HH:MM DD/MM/YYYY", language, metaData: JSON{origin:{width,height}, processed:{width,height,size}}}`; trường file `fileContent`, tên `blob`, `image/jpeg` | `""` |
| addGroupDeputy / removeGroupDeputy | GET `group[0]/api/group/admins/{add,remove}` | `{grid, members:[uid], imei}` | `""` |
| changeGroupOwner | GET `group[0]/api/group/change-owner` | `{grid, newAdminId, imei, language}` | `{time}` |
| updateGroupSettings | GET `group[0]/api/group/setting/update` | `{blockName, signAdminMsg, setTopicOnly, enableMsgHistory, joinAppr, lockCreatePost, lockCreatePoll, lockSendMsg, lockViewMember (0/1), bannFeature:0, dirtyMedia:0, banDuration:0, blocked_members:[], grid, imei}` | `""` |
| changeGroupAvatar | POST multipart `file[0]/api/group/upavatar` | `{grid, avatarSize:120, clientId: "g"+gid+"HH:MM DD/MM/YYYY", imei, originWidth, originHeight}`; file như trên | `""` |
| getPendingGroupMembers | GET `group[0]/api/group/pending-mems/list` | `{grid, imei}` | `{time, users:[{uid, dpn, avatar, user_submit}]}` |
| reviewPendingMemberRequest | GET `group[0]/api/group/pending-mems/review` | `{grid, members:[uid], isApprove: 0/1}` | map `uid → mã`: 0 OK, 170 không còn trong danh sách chờ, 178 đã ở trong nhóm, 166 không đủ quyền |
| getGroupLinkDetail | GET `group[0]/api/group/link/detail` | `{grid, imei}` | `{link, expiration_date, enabled (0/1)}` |
| enableGroupLink | GET `group[0]/api/group/link/new` | `{grid, imei}` | `{link, expiration_date, enabled}` |
| disableGroupLink | GET `group[0]/api/group/link/disable` | `{grid}` (không imei) | `""` |
| disperseGroup | POST `group[0]/api/group/disperse` | `{grid, imei}` | `""` |

`getGroupInfo.setting` (nay đọc vào `Group.settings`, lưu bảng `group_settings`, migration v3): `{blockName, signAdminMsg,
addMemberOnly, setTopicOnly, enableMsgHistory, joinAppr, lockCreatePost, lockCreatePoll, lockSendMsg, lockViewMember,
bannFeature, dirtyMedia, banDuration}` (0/1). Có thể `null` → giữ cài đặt đã lưu.

Điểm **đoán / chưa kiểm chứng** (không có mẫu live; zca-js chỉ mô tả phía gửi):
- `LabelData.conversations`: đoán 1-1 = `"<uid>"`, nhóm = `"g<gid>"` (đọc được cả `"u<uid>"`). Khi ghi, Nhắn dùng tiền tố `u`
  cho 1-1 chỉ nếu dữ liệu sẵn có đang dùng `u`.
- `clientId` của ảnh đại diện: zca-js ghép giờ **địa phương** (`HH:MM DD/MM/YYYY`); Nhắn dùng UTC (chỉ là định danh phía client).
- Tin nhận: `group.poll` — id bình chọn tìm (sâu ≤ 4 tầng, cả chuỗi JSON lồng) theo khoá `pollId`/`poll_id` trong `params`;
  không có id → hiển thị như cũ (`[Bình chọn] …`). Danh thiếp `chat.recommended` + `action` "*.user" — uid ở
  `params.contactUid`/`userId`/`uid` hoặc `description` toàn số; không có uid → `[Danh thiếp] tên`. `chat.location.new` —
  toạ độ `params.latitude/longitude` (hoặc `lat/lng`), tiêu đề `title`, địa chỉ `description`. `chat.todo` — tiêu đề
  `params.item.content`, thời điểm `item.dueDate`/`remindTime`/`startTime`; nhắc hẹn nhóm đoán là msgType chứa `remind`.
- Sự kiện nhóm (`update_board`, `remind_topic`… ) có `groupTopic`/`topic` với `params.pollId` → làm mới bình chọn.

Media trên máy (không phải API Zalo): ảnh hiển thị được tải **không kèm cookie** về `media/<sha256(url)>.<đuôi ảnh>`
(tối đa 20 MB/tệp, 3 luồng song song, lỗi thì thử lại sau 10 phút). Webview desktop đọc qua URL tương đối
`/nhan-media/<tên tệp>` (asset handler `nhan-media` của Dioxus, tên tệp chỉ `[A-Za-z0-9._-]`).

### 6.8 Phase 6.7: kiểu chữ, cờ hội thoại, tin nhắn nhanh, link, lời mời nhóm, nhắc hẹn
Nguồn: `apis/*.js` của zca-js 2.4.0. Code: `zproto/src/api/conv.rs`, kiểu ở `zproto/src/types/conv.rs`; nhận kiểu chữ /
mức độ / album ở `RawMessage::{text_styles, urgency_level, group_layout_id}`. "Live" = gọi thật **chỉ đọc** bằng tài khoản
phụ ngày 2026-12-14 (`cargo test -p zproto --test live_phase67 -- --ignored --nocapture`, chỉ in số lượng/cờ/mã lỗi).
Không có lệnh ghi nào được gọi live.

| API | Method & URL | Tham số | Response chính |
|---|---|---|---|
| deleteChat | POST `chat[0]/api/message/deleteconver` (1-1, `toid`) / `group[0]/api/group/deleteconver` (nhóm, `grid`) | `{toid\|grid, cliMsgId: "<số>", conver: {ownerId, cliMsgId, globalMsgId} (tin **gửi** cuối), onlyMe: 1, imei}` | `{status}`. Nhắn: tin cuối = tin đã gửi (không pending/local) mới nhất trong 50 tin gần nhất; xoá cục bộ + mốc `cleared_at` |
| getUnreadMark | GET `conversation[0]/api/conv/getUnreadMark` | `{}` | `data` là **chuỗi JSON lồng** `{data: {convsUser:[{id, cliMsgId, fromUid, ts}], convsGroup:[...], status}}`. **Live**: decode OK (0/0) |
| addUnreadMark / removeUnreadMark | POST `conversation[0]/api/conv/{add,remove}UnreadMark` | `{param: JSON{convsGroup:[...], convsUser:[...], imei}}` — add: `{id, cliMsgId: now, fromUid: "0", ts: now}`; remove: `convsGroup/convsUser` là **mảng id**, kèm `convsGroupData/convsUserData:[{id, ts}]` | `{data: {updateId}, status}` |
| getArchivedChatList | GET `label[0]/api/archivedchat/list` | `{version: 1, imei}` | `{items: [...], version}`. **Live**: 0 mục → **dạng phần tử chưa biết**; Nhắn đọc khoan dung (chuỗi `"u<id>"/"g<id>"` hoặc object `{id\|threadId\|thread_id\|convId, type\|isGroup}`) |
| updateArchivedChatList | POST `label[0]/api/archivedchat/update` | `{actionType: 0 lưu / 1 bỏ, ids: [{id, type: 0 user / 1 group}], imei, version: now}` | `{needResync, version}` |
| getHiddenConversations | GET `conversation[0]/api/hiddenconvers/get-all` | `{imei}` | `{pin: md5 hex hoặc "", threads: [{is_group: 0/1, thread_id}]}`. **Live**: decode OK, chưa đặt PIN, 0 hội thoại |
| setHiddenConversations | POST `conversation[0]/api/hiddenconvers/add-remove` | ẩn: `{add_threads: JSON[{thread_id, is_group}], del_threads: "[]", imei}`; bỏ ẩn: ngược lại | `""` |
| updateHiddenConversPin | GET `conversation[0]/api/hiddenconvers/update-pin` | `{new_pin: md5(pin 4 số) hex thường, imei}` | `""` |
| resetHiddenConversPin | GET `conversation[0]/api/hiddenconvers/reset` | `{}` | `""` — xoá PIN **và** bỏ ẩn mọi hội thoại |
| getAutoDeleteChat | GET `conversation[0]/api/conv/autodelete/getConvers` | `{}` | `{convers: [{destId, isGroup, ttl, createdAt}]}`. **Live**: decode OK (0) |
| updateAutoDeleteChat | POST `conversation[0]/api/conv/autodelete/updateConvers` | `{threadId, isGroup: 0/1, ttl: 0 \| 86400000 \| 604800000 \| 1209600000, clientLang}` | `""` |
| getMute | GET `profile[0]/api/social/profile/getmute` | `{imei}` | `{chatEntries: {<id>: {duration, startTime, systemTime, currentTime, muteMode}}, groupChatEntries: {...}}`. **Live**: decode OK (0/0) |
| getQuickMessageList | GET `quick_message[0]/api/quickmessage/list` | `{version: 0, lang: 0, imei}` | `{cursor, version, items: [{id, keyword, type, createdTime, lastModified, message: {title, params}, media}]}`. **Live**: 1 mục (type 0), version 1 |
| addQuickMessage | GET `quick_message[0]/api/quickmessage/create` | `{keyword, message: {title, params: ""}, type: 0, imei}` | `{items: [QuickMessage], version}` |
| updateQuickMessage | GET `quick_message[0]/api/quickmessage/update` | `{itemId, keyword, message, type: 0, imei}` | như trên |
| removeQuickMessage | GET `quick_message[0]/api/quickmessage/delete` | `{itemIds: [id], imei}` | `{itemIds, version}` |
| parseLink | GET `file[0]/api/message/parselink` | `{link, version: 1, imei}` | `{data: {thumb, title, desc, src, href, media: {type, count, mediaTitle, artist, streamUrl, stream_icon}, stream_icon}, error_maps: {}}`. **Live** (rust-lang.org): đủ title/desc/thumb/src/href |
| sendLink | POST `chat[0]/api/message/link` (1-1) / `group[0]/api/group/sendlink` | `{msg (= text, thêm link nếu text chưa chứa), href, src, title, desc, thumb, type: 2, media: JSON, ttl, clientId}` + 1-1 `{toId, mentionInfo: ""}` / nhóm `{grid, imei}` | `{msgId}` |
| getGroupInviteBoxList | GET `group[0]/api/group/inv-box/list` | `{mpage: 1, page, invPerPage: 12, mcount: 10, lastGroupId: null, avatar_size: 120, member_avatar_size: 120}` | `{invitations: [{groupInfo, inviterInfo, grCreatorInfo, expiredTs, type}], total, hasMore}`. **Live**: decode OK (0, hasMore false) |
| joinGroupInviteBox | GET `group[0]/api/group/inv-box/join` | `{grid, lang}` | `""` |
| deleteGroupInviteBox | GET `group[0]/api/group/inv-box/mdel-inv` | `{invitations: JSON[{grid}], block: 0/1}` | `{delInvitaionIds (sic), errMap}` |
| getGroupLinkInfo | GET `group[0]/api/group/link/ginfo` | `{link, avatar_size: 120, member_avatar_size: 120, mpage: 1}` | `GroupInfo` (kèm `currentMems`, `setting.joinAppr`) |
| joinGroupLink | GET `group[0]/api/group/link/join` | `{link, clientLang}` | `""`; mã **240** = đã gửi yêu cầu, chờ duyệt; **178** = đã là thành viên |
| rejectFriendRequest / undoFriendRequest | POST `friend[0]/api/friend/{reject,undo}` | `{fid}` | `""` |
| getListReminder | GET `group_board[0]/api/board/oneone/list` (1-1) / `.../board/listReminder` (nhóm) | `{objectData: JSON{uid\|group_id, board_type: 1, page, count, last_id: 0, last_type: 0}}` (+ `imei` với nhóm) | mảng `ReminderUser`/`ReminderGroup` (có thể là chuỗi JSON). **Live** 1-1 (hội thoại chưa có nhắc hẹn): lỗi API **-1** → Nhắn coi là danh sách rỗng (chỉ với 1-1). Nhóm chưa live (tài khoản phụ không ở nhóm nào) |
| createReminder | POST `group_board[0]/api/board/oneone/create` (1-1) / `.../board/topic/createv2` (nhóm) | 1-1: `{objectData: JSON{toUid, type: 0, color: -16245706, emoji: "⏰", startTime, duration: -1, params: {title}, needPin: false, repeat, creatorUid, src: 1}, imei}`; nhóm: `{grid, type: 0, color, emoji, startTime, duration: -1, params: JSON{title}, repeat, src: 1, imei, pinAct: 0}` | `Reminder` (1-1: `{reminderId, creatorUid, toUid, ...}`; nhóm: `{id, creatorId, groupId, ...}`) |
| removeReminder | POST `group_board[0]/api/board/oneone/remove` `{uid, reminderId}` / `.../board/topic/remove` `{grid, topicId, imei}` | | `""` |

Kiểu chữ & mức độ khi **gửi** đã có từ Phase 6.4 (`textProperties` + `metaData.urgency`; `ttl` ms). Lặp lại nhắc hẹn: 0 không,
1 ngày, 2 tuần, 3 tháng. `sendMessage` album: mọi ảnh cùng `groupLayoutId` (Nhắn: client id ảnh đầu), `idInGroup`, `totalItemInGroup`.

Điểm **đoán / chưa kiểm chứng**:
- Tin **nhận**: kiểu chữ tìm `textProperties` (chuỗi JSON `{styles:[{start,len,st}]}`) hoặc mảng `styles` có `st` ở gốc tin,
  `content` (kể cả `params`) và `propertyExt`, sâu ≤ 3 tầng; mức độ = khoá `urgency` (1/2) ở cùng các chỗ (`metaData`);
  `groupLayoutId` tìm sâu ≤ 4 tầng (kể cả `extMsgProp`/`params` dạng chuỗi JSON). Video nhận: kích thước ở
  `params.width/height` hoặc `video_width/video_height`.
- `getMute`: đoán `startTime` + `duration` tính **giây** (`startTime` > 1e11 coi là ms); `duration` < 0 = tắt mãi mãi.
- Không thấy event WebSocket nào cho cờ hội thoại trong `listen.js` → chỉ đồng bộ lúc `sync_all`.
- `getGroupInviteBoxList` không có thời điểm mời (chỉ `expiredTs`) → `GroupInvite.invited_at` luôn `None`.

Quy tắc phía Nhắn (không phải giao thức):
- PIN hội thoại ẩn: 4 chữ số; chỉ giữ **md5 trong bộ nhớ** (từ `getHiddenConversations` hoặc lúc đặt), so khớp cục bộ, không
  ghi log/đĩa. Mở app offline trước khi đồng bộ → `verify_hidden_pin` trả `false`. Ẩn hội thoại cần đã đặt PIN.
- Badge (`total_unread`): bỏ hội thoại tắt thông báo (hết hạn thì tính lại) và hội thoại ẩn; hội thoại lưu trữ vẫn tính;
  "đánh dấu chưa đọc" không có tin chưa đọc tính là 1. Mở hội thoại / đánh dấu đã xem tự bỏ đánh dấu (cả trên máy chủ).
- Cờ lưu ở bảng `thread_flags`, thuộc tính tin (kiểu chữ, mức độ, tự huỷ) ở `message_props` (migration v4, bảng phụ).

## 7. Gửi file/ảnh

### 7.1 Giới hạn (từ `settings.features.sharefile`)
- `max_file`: số file tối đa mỗi lần gửi.
- `max_size_share_file_v3` (MB): kích thước tối đa mỗi file (so với `size > v3 * 1024 * 1024`).
- `restricted_ext_file[]`: phần mở rộng bị cấm (so với ext viết thường).
- `chunk_size_file` (byte): kích thước chunk upload.

Phân loại theo phần mở rộng: `jpg|jpeg|png|webp` → **image** (cần biết `width`, `height`, `size`); `mp4` → **video**; `gif` → luồng riêng (7.4); còn lại → **others**.

**Live 2026-12-12 (tài khoản phụ):** `sharefile` trả `max_file=50`, `max_size=1024 MB`, `chunk=3145728`, 14 đuôi bị chặn.
Upload ảnh PNG 64×64 + gửi `photo_original/send` OK (không cần WebSocket). Tệp `.txt` đi đường `asyncfile`:
`file_done` (WS cmd 601) tới sau ~1 s; `clientFileId` của tệp = `clientId` lúc upload. Dùng cùng `clientId` cho upload và gửi ảnh
vẫn chạy (zca-js dùng hai mốc thời gian khác nhau). Ảnh nhiều chunk (> 3 MiB) chưa kiểm chứng live.

### 7.2 Upload (`uploadAttachment`)
```
url_base = file[0] + "/api/" + (group ? "group/" : "message/")
path     = image ? "photo_original/upload" : "asyncfile/upload"
typeParam= group ? "11" : "2"
clientId = ms()                                  // +1 cho mỗi file
for file in files:
    totalChunk = ceil(size / chunk_size_file)
    p = { toid|grid: threadId,                     // key đầu tiên
          totalChunk, fileName, clientId: clientId++, totalSize: size,
          imei, isE2EE: 0, jxl: 0, chunkId: 1 }
    for i in 0..totalChunk:
        chunk = bytes[i*chunk_size .. min((i+1)*chunk_size, size)]
        POST make_url(url_base + path, [("type", typeParam), ("params", encode_aes(secretKey, JSON(p)))])
             body multipart/form-data: field "chunkContent", filename = fileName, Content-Type application/octet-stream
        p.chunkId += 1
```
zca-js bắn **tất cả chunk song song** (Promise.all). Rust nên gửi tuần tự từng chunk (an toàn hơn; chưa kiểm chứng server có yêu cầu thứ tự không).

Response mỗi chunk (đã giải mã): `{finished, clientFileId, chunkId, fileId?, photoId?, normalUrl?, hdUrl?, thumbUrl?}`.
Chunk chưa xong thì `fileId`/`photoId` = `-1` (số hoặc chuỗi `"-1"`).
- **image**: khi có `photoId != -1` → kết quả `{photoId, normalUrl, hdUrl, thumbUrl, clientFileId, chunkId, finished, width, height, totalSize, hdSize: totalSize}`.
- **video/others**: response chỉ có `fileId`; URL file đến **qua WebSocket** event `cmd 601`, `control.content.act_type == "file_done"`, `content.fileId == fileId` → `fileUrl = content.data.url`. zca-js đăng ký callback theo `fileId` (TTL 5 phút). ⇒ **Listener phải đang chạy** trước khi upload file/video.
  Kết quả: `{fileId, fileUrl, clientFileId, checksum: md5hex(toàn bộ file), totalSize, fileName}`.

### 7.3 Gửi tin chứa attachment (`sendMessage` với `attachments`)
- Nếu có text và (không phải 1 ảnh đơn jpg/jpeg/png/webp, hoặc có quote) → gửi **text riêng** trước (mục 6.4), sau đó gửi attachment không kèm text.
- Một ảnh đơn có thể mang text làm `desc` (caption), và mention nếu nhóm.
- URL gửi: `file[0]/api/{message|group}/` + `photo_original/send?` (image) hoặc `asyncfile/msg?` (video/others), query `nretry=0` (+zpw_ver/zpw_type). Body form `params=enc`.

Params **image**:
```
{ photoId, clientId: String(clientId++), desc: text, width, height,
  toid: String(threadId) (1-1) | grid: String(threadId) (nhóm),
  rawUrl: normalUrl, hdUrl, thumbUrl,
  oriUrl: normalUrl (chỉ nhóm) | normalUrl: normalUrl (chỉ 1-1),
  hdSize: String(totalSize), zsource: -1, ttl: 0, jcp: "{\"convertible\":\"jxl\"}",
  // nhiều ảnh (album):
  groupLayoutId: String(ms()), isGroupLayout: 1, idInGroup: 0.., totalItemInGroup: n,
  extMsgProp: "{\"groupMediaMsg\":{\"groupLayoutId\":\"<id>\"}}",
  mentionInfo?: JSON(...) }
```
Params **video/others**:
```
{ fileId, checksum, checksumSha: "", extention: ext (sic, viết sai), totalSize, fileName,
  clientId: clientFileId, fType: 1, fileCount: 0, fdata: "{}", toid|grid, fileUrl, zsource: -1, ttl: 0 }
```
Response: `{msgId}` cho mỗi attachment.
(Video dạng "video player" có API riêng `sendVideo` — mục 7.5; qua `sendMessage` video được gửi như file.)

**Album + chú thích (Phase 6.6, theo `handleAttachment`):**
- `n > 1` ảnh → mọi ảnh có chung `groupLayoutId = String(Date.now())`, `isGroupLayout: 1`, `idInGroup` 0..n-1,
  `totalItemInGroup: n`, `extMsgProp: "{\"groupMediaMsg\":{\"groupLayoutId\":\"<id>\"}}"` (chuỗi JSON, không khoảng trắng).
  zca-js gửi các tin ảnh **song song**; Nhắn tải lên hết rồi gửi lần lượt (một lượt rate-limit cho cả album).
- Chú thích album: `canBeDesc` chỉ đúng với **một** ảnh jpg/jpeg/png/webp → với album, `sendMessage` gửi chữ (kèm
  `mentionInfo`) thành **tin chữ riêng trước**, rồi các ảnh với `desc: ""`. Nhắn làm y như vậy.
- Ảnh đơn: `desc` = chú thích; `mentionInfo` (JSON `[{pos, uid, len, type}]`, vị trí UTF-16, `type` 1 khi `uid == "-1"`)
  chỉ khi **nhóm** và không trích dẫn (`isMentionsValid && canBeDesc && !quote`). 1-1 bỏ mention.
- Tin nhận: mỗi ảnh album vẫn là một `chat.photo` riêng; Nhắn **chưa gom** album khi hiển thị (bỏ qua `groupLayoutId`
  nếu có trong `params` — chưa có mẫu live để biết nó nằm ở đâu).
- Chưa kiểm chứng live (không gửi thật trong phiên làm việc này).

### 7.4 GIF
1. `upthumb`: POST `file[0]/api/message/upthumb?params=enc{clientId: ms(), imei}` multipart field `fileContent` (filename `blob`, `image/png`) chứa chính file gif → `{url, hdUrl, fileId, clientFileId}`.
2. POST `file[0]/api/{message|group}/gif?nretry=0&params=enc&type=1` multipart field `chunkContent` (toàn bộ file), params:
   `{clientId: String(ms()), fileName, totalSize, width, height, msg, type:1, ttl:0, visibility:0 (nhóm), toid|grid, thumb: upthumb.url, checksum: md5hex(file), totalChunk:1, chunkId:1}`.

### 7.5 Tin video (`sendVideo`) và tin thoại (`sendVoice`) — Phase 6.6
Cả hai chỉ nhận **URL đã có**. zca-js không có hàm tải lên riêng: tải bằng `uploadAttachment` (mục 7.2) — `.mp4` đi
`asyncfile/upload` (loại "video"), `.m4a` đi `asyncfile/upload` (loại "others"); URL tới qua `file_done`. Ảnh thu nhỏ của
video: Nhắn tải như **ảnh** (`photo_original/upload`, không gửi tin ảnh) và dùng `normalUrl` (rỗng thì `hdUrl`/`thumbUrl`).

| API | Method & URL | Tham số | Response |
|---|---|---|---|
| sendVideo | POST `file[0]/api/message/forward` (1-1) hoặc `file[0]/api/group/forward` (nhóm) (chỉ `zpw_ver/zpw_type`, **không** `nretry`), body `params=enc` | 1-1 `{toId, clientId: String(ms), ttl:0, zsource:704, msgType:5, msgInfo, imei}`; nhóm `{grid, visibility:0, clientId, ttl, zsource:704, msgType:5, msgInfo, imei}`. `msgInfo` = JSON `{videoUrl, thumbUrl, duration (ms), width (mặc định 1280), height (720), fileSize, properties:{color:-1, size:-1, type:1003, subType:0, ext:{sSrcType:-1, sSrcStr:"", msg_warning_type:0}}, title: chú thích}` | `{msgId}` (số) |
| sendVoice | như trên | 1-1 `{toId, ttl:0, zsource:-1, msgType:3, clientId: String(ms), msgInfo, imei}`; nhóm thêm `grid, visibility:0` thay `toId`. `msgInfo` = JSON `{voiceUrl, m4aUrl: voiceUrl, fileSize}` — **không** có thời lượng | `{msgId}` (chuỗi) |

- Chú ý `toId` (chữ I hoa) — khác `toid` của các API gửi khác.
- `fileSize`: zca-js lấy bằng request **HEAD** tới URL (`content-length`); Nhắn biết sẵn cỡ tệp nên không gọi HEAD.
- `clientId` của `sendVideo`/`sendVoice` là `cliMsgId` của tin (Nhắn dùng đúng `client_id` của tin "đang gửi"); upload
  dùng `clientId` riêng (zca-js cũng vậy).
- Video: @nhắc tên chưa hỗ trợ (zca-js để `@TODO`). Nhắn chỉ nhận tệp có box `ftyp` (MP4/MOV) và luôn đặt đuôi `.mp4`;
  giới hạn cỡ theo `sharefile.max_size_share_file_v3`. `width/height = 0` → lấy theo ảnh thu nhỏ.
- **Định dạng tin thoại** (quyết định của Nhắn): Zalo đặt tên trường `m4aUrl` và điện thoại phát M4A/AAC. Nhắn đọc header
  (không giải mã, không thêm codec): chỉ gửi **MP4/M4A có sample entry `mp4a` (AAC)** trong `moov`, tải lên với tên
  `ghi-am-<ms>.m4a`. WebM, Ogg, MP4-Opus (Chromium `MediaRecorder` "audio/mp4" mặc định có thể ra Opus) → **từ chối** với
  lỗi tiếng Việt rõ ràng ("… điện thoại Zalo không phát được. Cần ghi âm dạng M4A (AAC)"). UI nên thử
  `MediaRecorder.isTypeSupported("audio/mp4;codecs=mp4a.40.2")` trước.
- Chưa kiểm chứng live (không gửi thật). Hình dạng tin nhận `chat.video.msg` / `chat.voice`: `href`, `thumb`,
  `params.duration` (đã có trong mapping); dự phòng `duration` ở gốc content.

### 7.6 Lịch sử chat 1-1 trước lần đăng nhập đầu — nghiên cứu (Phase 6.6, chỉ đọc)
Đọc zca-js 2.4.0: `syncMessages.js`, `sync/{session,proto,zproto,zstd}.js`, `getGroupChatHistory.js`, `getCloudMessage.js`,
`getArchivedChatList.js`, `listen.js` (`requestOldMessages`).

| Cách | Đọc 1-1 cũ? | Ghi chú |
|---|---|---|
| `getGroupChatHistory` (`group[0]/api/group/history`) | Không | Chỉ nhóm, endpoint đã bị Zalo gỡ (`@deprecated`, zca-js #356). |
| `getArchivedChatList` (`label[0]/api/archivedchat/list`, `{version:1, imei}`) | Không | Chỉ danh sách hội thoại lưu trữ, không có tin. |
| WS `requestOldMessages` (cmd 510 sub 1, `{first:true, lastId, preIds:[]}`) | Hạn chế | Không theo hội thoại; trả `msgs[]` của mọi 1-1 sau `lastId` — hàng đợi tin của thiết bị web, không phải kho lịch sử. Đã dùng khi đồng bộ. |
| `syncMessages` (WS cmd 590/591/592 + `decryptGlobalID` + tải lô mã hoá) | Có (mặc định 14 ngày, `from` tuỳ chọn) | Là tính năng "Đồng bộ tin nhắn" của Zalo Web: **điện thoại phải online và người dùng xác nhận** trên điện thoại; điện thoại tải lô dữ liệu lên, giải mã bằng thư viện **libzproto WASM của Zalo** (zca-js tải `.wasm` từ chat.zalo.me lúc chạy: Ed25519 + session record riêng), rồi giải nén zstd và giải protobuf. Cần WebSocket và chạy mã độc quyền của Zalo → **không làm** (không "chỉ đọc", không port được sang Rust nếu không tái hiện libzproto). |
| `getCloudMessage` (`group_cloud_message[0]/api/cm/getrecentv2`) với **uid người bạn** + `isOA: 1` | **Không** (trả Cloud của tôi) | Thử **một lần** (2026-12-14, tài khoản phụ, chỉ HTTP): `error 0`, **6 tin**, `hasMore 0`, `isOld 0`, `isFiltered 0`. zca-js chỉ ghi `isOA` cho Official Account; Nhắn đã dùng nó cho "Cloud của tôi". Chưa kiểm chứng: tin có đúng thuộc cặp mình–bạn không, có tin trước lần đăng nhập đầu không, phân trang `getoldv2` với 1-1. `tests/live_phase66.rs` nay in thêm các cờ đó cho lần chạy tay sau. |

**Lần kiểm chứng thứ hai (2026-12-14, bản test mới):** vẫn 6 tin nhưng **0/6 thuộc cặp mình–bạn**; loại tin
`webchat`, `chat.undo`, `chat.delete`, cũ nhất ~2 ngày → đây là kho **"Cloud của tôi"** (tham số uid bị bỏ qua khi
`isOA:1`), **không phải** lịch sử 1-1.

Kết luận: **không có cách chỉ-đọc nào lấy lịch sử 1-1 trước lần đăng nhập đầu** ngoài `syncMessages` (cần điện thoại
xác nhận + mã WASM độc quyền của Zalo) → không làm. Lịch sử 1-1 trong Nhắn bắt đầu từ lần đăng nhập đầu (như README ghi).

## 8. Điểm dễ sai / mơ hồ

**Mã hoá**
1. Hai kiểu khoá: login dùng **UTF-8 bytes của chuỗi 32 ký tự** (AES-256); phiên dùng **base64-decode** `zpw_enk`. Nhầm là hỏng toàn bộ.
2. IV luôn 16 byte 0 cho AES-CBC; padding PKCS#7; output base64 chuẩn (có `+ / =`) → phải percent-encode khi đặt vào query/form.
3. `decode_aes`/`decrypt_resp` gọi `decodeURIComponent` **trước** base64 decode. Event WS: `encrypt==1` KHÔNG percent-decode, `2/3` có.
4. AES-GCM của WS: nonce **16 byte**, AAD 16 byte, tag 16 byte cuối. Độ dài khoá `cipherKey` chưa xác minh → chọn theo độ dài.
5. `encrypt_key`: `reverse(odd(zcid))` rồi mới cắt 12 — dễ làm ngược.
6. `sign_key`: sắp xếp key theo thứ tự byte/UTF-16 (chữ hoa đứng trước chữ thường; không dùng so sánh theo locale); nối **giá trị** không có dấu phân cách; số in dạng thập phân như JS. `nretry/zpw_ver/zpw_type` không được ký.
7. Test vector ở mục 9 sinh bằng `node:crypto` theo pseudo-code ở trên, **chưa** sinh từ chính zca-js/crypto-js → `tools/vectors` vẫn phải chạy zca-js thật để xác nhận.

**HTTP / phiên**
8. `getServerInfo` trả `setttings` (3 chữ t); fallback `settings`. Không thêm `zpw_ver/zpw_type` cho getServerInfo.
9. Redirect: phải tự theo `Location` để lưu cookie từng bước (QR login). Đừng split `Set-Cookie` theo dấu phẩy.
10. `keepAlive` là API duy nhất trong MVP có response **không mã hoá**.
11. `data` sau giải mã đôi khi là chuỗi JSON lồng → parse 2 lần.
12. `getStickers`/`getStickersDetail` trong zca-js dùng `${zpwServiceMap.sticker}` (cả mảng → chuỗi); với mảng 1 phần tử thì bằng `[0]`. Rust dùng `[0]`.
13. `findUser` thêm `params` **hai lần** vào query (lỗi của zca-js, có vẻ vô hại); callback xử lý mã 216 thực tế không chạy vì lỗi đã ném trước.
14. `getUserInfo`: ID phải có hậu tố `_0`; key trong `changed_profiles` chưa chắc có hậu tố hay không → xử lý cả hai.
15. Group ID: `getCloudMessage` bỏ tiền tố `g`; `setPinnedConversations`/`getPinConversations` dùng `u<id>`/`g<id>`. Lưu ID thô không tiền tố trong DB.
16. `getGroupChatHistory` đã chết; lịch sử nhóm dùng `getCloudMessage`. Lịch sử 1-1: WS `requestOldMessages` (510), `syncMessages` (WASM + xác nhận trên điện thoại, không làm) `getCloudMessage` + `isOA:1` với uid 1-1 thực ra trả kho "Cloud của tôi" (đã kiểm chứng, mục 7.6) → không có lịch sử 1-1 chỉ-đọc.
17. `zpw_ver=695/zpw_type=30` là fallback; có thể lỗi thời → nên dò từ Zalo Web và cho cấu hình.

**WebSocket**
18. `cmd` là u16 LE ở byte 1..2; khung gửi phải đúng 4 byte header + JSON.
19. Typing `action.data` thiếu `{}` bao ngoài.
20. Reaction 612: `content` là chuỗi JSON; 610/611 zca-js không parse → kiểm tra kiểu trước khi parse.
21. Event "self" (`uidFrom=="0"`) cần map `"0"` → uid của mình; `idTo=="0"` cũng vậy.
22. Số nguyên lớn trong event (json-bigint) → đừng parse vào `f64`.
23. Duplicate connection (cmd 3000 / close 3000): một tài khoản chỉ một web listener. Mở Zalo Web sẽ đá Nhắn.
24. Reconnect: `close_and_retry_codes` có thể chứa code không có trong `retries` → zca-js sẽ lỗi; Rust phải kiểm tra tồn tại.
25. Ping chỉ bắt đầu **sau** cipher key; reset khi mất kết nối.
26. Ý nghĩa cmd 551 chưa rõ (zca-js xử lý giống 501).
27. `group` event: bỏ `join_reject`; `fr` event: bỏ `req` (dùng `req_v2`).

**Upload**
28. Video/file cần WS `file_done`; không có listener → treo (zca-js không timeout, chỉ TTL callback 5 phút). Rust nên đặt timeout.
29. Ảnh nhiều chunk: zca-js lấy response có `photoId != -1`; chưa rõ chunk trung gian có trả `photoId` thật hay không.
30. `extention` (sai chính tả) là tên trường thật — đừng sửa.
31. Seen/delivered: `st/at/cmd/ts` gửi `0` (xem 6.4); tối đa 50 tin, cùng một thread.

**Rủi ro chung**
32. Đây là API không chính thức; dùng sai nhịp (spam, gửi hàng loạt) có thể khiến tài khoản bị khoá. Áp rate limit ở `nhan-core`.
33. Không log `imei`, cookie, `zpw_enk`, `cipherKey`, `params` đã mã hoá.

## 9. Phụ lục: test vector tham khảo

Sinh bằng `node:crypto` (Node 22) theo đúng pseudo-code mục 3.1 với dữ liệu **giả** — dùng để test sơ bộ, sau đó thay bằng vector từ `tools/vectors` (chạy zca-js thật).

```
userAgent           = "Mozilla/5.0 Test"
imei                = "11111111-2222-4333-8444-555555555555-17d49486a296a06275c37b46b4dae139"   // md5hex(userAgent) ở cuối
type=30, firstLaunchTime=1700000000000
zcid                = "703CEE00A7F1D1ABE05D5C50E27DCFFF49BFB03F4769F44EF1A61C5157894319AAFC91CE938A7B28C250EC91FDA62FC92708B435A08582A663385DF1227CF805EA4AD5DEB01C5F4A68226B8DFFDA684B99479213B3DDA8172958783AF0C5F6E3"
zcid_ext            = "a1b2c3d4e5"
md5hex(zcid_ext).upper = "CB3BAE31BB1C443FBF3DB8889055F2FE"
encryptKey          = "C3A3B14373E0AFDAE5553650A88978D3"
payload             = {"computer_name":"Web","imei":"<imei ở trên>","language":"vi","ts":1700000000000}
encode_aes_login(encryptKey, payload) =
  "B8eIVVzh9EFbiiIbXrvvco/vDL9gR1Iqb5KvjhobIGruQT5x3JOpOp5dHWLFlURXdOfT6Vwg5zchMFVJ35XNuTK/WcCNXWo3Bcl6YIkETKR7R3sPdIyPgaN7u0Ro4DcLT9N4Vra677SuBncnivs4NdrnNb3JdZnLH5xzto5PIBXgPbCSxAHWkOKCCV6l1PH6"
sign_key("getlogininfo", {zcid, zcid_ext, enc_ver:"v2", params:<chuỗi trên>, type:30, client_version:695})
                    = "cdacc0537fc16dff2d7e006268c1c27e"
secretKey (giả)     = "MDEyMzQ1Njc4OWFiY2RlZg=="   // base64 của "0123456789abcdef" → AES-128
encode_aes(secretKey, {"imei":"<imei ở trên>"}) =
  "cKgX6PczD/wjgs9IrHy9fRrfXjakGK2akjHHlmiaJpCKl/hJZj9IyrSD5bqNxqJupKKKEzQZPZyfollXkbqboMw4Oi1HNkj5XktaOvTIwdYLJ35YrgGk/2cebAYCh3G3"
```
