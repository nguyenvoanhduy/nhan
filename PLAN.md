# PLAN — Nhắn: client desktop mã nguồn mở cho Zalo, viết 100% bằng Rust

> Kim chỉ nam cho AI Agent (Claude Code) tự triển khai. Không có mốc thời gian.
> Làm tuần tự theo Phase; mỗi Phase phải đạt **DoD** (Definition of Done) mới sang Phase sau.

**Nhắn** là app desktop (Windows · macOS · Linux) để dùng **tài khoản Zalo cá nhân** của chính người dùng,
giao diện quen thuộc, nhẹ, mã nguồn mở **MIT**. Không phải sản phẩm của VNG/Zalo và không liên kết với VNG/Zalo.

---

## 0. Nguyên tắc dự án (bắt buộc)

1. **Code tự viết.** Giao thức được **port từ zca-js** (MIT, `RFS-ADRENO/zca-js`) và giữ ghi công trong `NOTICE`.
   **Tuyệt đối không đọc, chép hay port code từ `todo-laterx/zalux-r`** (giấy phép GPL-3.0 sẽ "lây" sang dự án).
2. **Thương hiệu riêng:** tên "Nhắn", logo riêng (`assets/brand/`). Không dùng tên, logo, asset của Zalo trong branding.
   Chỉ được nhắc "Zalo" để mô tả khả năng tương thích, kèm disclaimer.
3. **Chống lạm dụng:** không làm tính năng gửi tin hàng loạt, tự động hoá nuôi nick, nhiều tài khoản để spam,
   hay vượt thiết lập riêng tư/chặn của người khác. Có giới hạn tốc độ gửi phía client.
4. **Bảo mật:** cookie, imei, secret key **chỉ lưu trong OS keyring**, không ghi ra log hay file dạng rõ.
   App chỉ kết nối tới máy chủ Zalo (và GitHub Releases khi kiểm tra cập nhật), không có máy chủ trung gian.
5. **Rủi ro tài khoản:** README cảnh báo rõ; khi phát triển luôn thử bằng **tài khoản phụ**.

---

## 1. Tech stack (đã chốt)

| Lớp | Công nghệ | Ghi chú |
|---|---|---|
| Ngôn ngữ | Rust stable (edition 2024), Cargo workspace | |
| Toolchain Windows | **`stable-x86_64-pc-windows-msvc`** + VS Build Tools 2026 (C++) | Đã bỏ toolchain GNU |
| Giao diện | **Dioxus 0.7 desktop** (WebView2/WKWebView/WebKitGTK) + Tailwind v4 | Feature `web` giữ lại **chỉ để dev UI với MockBackend + chụp ảnh Playwright** |
| HTTP | `reqwest` (cookies, json, gzip, rustls) | Cookie jar riêng, export/import được để lưu phiên |
| WebSocket | `tokio-tungstenite` (rustls) | Kênh nhận tin realtime |
| Mã hoá | `aes`, `cbc`, `aes-gcm`, `md5`, `sha2`, `base64`, `hex`, `flate2`, `rand` (RustCrypto) | Đối chiếu bằng **test vector sinh từ zca-js** |
| Async | `tokio` | |
| Cache cục bộ | `rusqlite` (feature `bundled`, có FTS5) | Tìm kiếm offline, tiếng Việt không dấu |
| Bí mật | `keyring` v3 (Windows Credential Manager / Keychain / Secret Service) | |
| Thư mục dữ liệu | `directories` | `%APPDATA%\Nhan`, `~/Library/Application Support/Nhan`, `~/.local/share/nhan` |
| QR đăng nhập | ảnh QR do Zalo trả (base64 PNG) hiển thị trực tiếp | |
| Thông báo | `notify-rust`; tray & badge qua API desktop của Dioxus | |
| Log | `tracing` + `tracing-subscriber` (lọc bỏ cookie/token) | |
| Test | `cargo test`; test vector (Node chạy zca-js sinh vector → Rust so khớp); test live `#[ignore]` với tài khoản phụ; Playwright cho UI (bản web + MockBackend) | |
| Chất lượng | `cargo fmt`, `cargo clippy -D warnings`, `cargo deny` (chặn GPL) | |
| Đóng gói | `dx bundle --platform desktop` (NSIS/MSI, DMG, AppImage/deb) | |
| CI/CD | GitHub Actions: lint + test 3 OS; tag `v*` → build & đăng GitHub Release | |
| API cho bot | `axum` (HTTP + WebSocket, chỉ 127.0.0.1) | Tắt mặc định, bật trong Cài đặt |

---

## 2. Kiến trúc

```
ZaloClone/ (repo "nhan")
├─ Cargo.toml  PLAN.md  CLAUDE.md  README.md  LICENSE (MIT)  NOTICE
├─ assets/brand/          # logo.svg, logo-wordmark.svg, icon PNG các cỡ, preview.html
├─ docs/protocol-notes.md # tài liệu giao thức (tóm tắt từ zca-js)
├─ tools/vectors/         # script Node sinh test vector từ zca-js
├─ crates/
│  ├─ zproto/     # GIAO THỨC: context, crypto, login (cookie + QR), http api, ws listen. Kiểu dữ liệu thô của Zalo.
│  ├─ core/       # nhan-core: Session (keyring), Store (SQLite+FTS5), Sync, mapping zproto→shared, EventBus, rate limit
│  ├─ shared/     # mô hình dữ liệu của Nhắn (User, Conversation, Message, Content...) — dùng chung core & app
│  └─ app/        # Dioxus: trait Backend { RealBackend (desktop, dùng nhan-core) | MockBackend (web, dữ liệu giả) }
└─ e2e/           # Playwright: chụp ảnh UI bản web + MockBackend
```

Luồng: `app` → `nhan-core` (tokio runtime nền) → `zproto` → máy chủ Zalo (HTTPS + WSS).
Sự kiện realtime: `zproto::listen` → `nhan-core` (ghi SQLite, cập nhật unread) → `EventBus` (tokio broadcast) → Signal của Dioxus.

---

## 3. Phạm vi API (MVP ≈ 25/174 API của zca-js)

| Nhóm | API |
|---|---|
| Đăng nhập | `loginQR`, `login` (cookie), `getOwnId`, `fetchAccountInfo`, `keepAlive`, `logout` |
| Realtime | `listen` (tin user/group, reaction, undo, typing, seen, delivered, friend/group event) |
| Danh bạ | `getAllFriends`, `getUserInfo`, `findUser`, `sendFriendRequest`, `acceptFriendRequest`, `getFriendOnlines`, `lastOnline` |
| Nhóm | `getAllGroups`, `getGroupInfo`, `createGroup`, `addUserToGroup`, `removeUserFromGroup`, `changeGroupName`, `leaveGroup` |
| Tin nhắn | `sendMessage` (text + quote + mention), `sendSticker`, `uploadAttachment`, `addReaction`, `undo` (thu hồi), `deleteMessage`, `forwardMessage`, `getGroupChatHistory` / `syncMessages`, `sendSeenEvent`, `sendDeliveredEvent`, `sendTypingEvent` |
| Tiện ích | `getStickers`, `getPinConversations`, `setPinnedConversations`, `setMute` |

Ngoài phạm vi MVP: gọi thoại/video (zca-js không hỗ trợ), bình chọn, nhắc hẹn, catalog/business, tự động trả lời.

**Giới hạn đã biết (từ `docs/protocol-notes.md`):**
- Lịch sử **chat nhóm** lấy được qua `getCloudMessage`. Lịch sử **chat 1-1** không còn API HTTP (Zalo đã gỡ `getGroupChatHistory` cho 1-1);
  chỉ có WS cmd 510 (đồng bộ ngắn hạn) hoặc `syncMessages` (cần chạy WASM của Zalo — ngoài MVP).
  ⇒ Nhắn lưu mọi tin nhận được vào SQLite từ lần đăng nhập đầu; README phải nói rõ giới hạn này.
- `zpw_ver`/`zpw_type` mặc định có thể lỗi thời — để cấu hình được, có cơ chế dò.
- Độ dài khoá `zpw_enk`/`cipherKey` chưa xác minh → chọn AES-128/192/256 theo số byte; WS dùng AES-GCM nonce 16 byte.

---

## 4. Đặc tả giao diện

Bố cục desktop 4 vùng (đã dựng ở `crates/app`): **nav rail** 64px màu `#0068ff` → **danh sách hội thoại** 344px →
**khung chat** nền `#eef0f1` → **panel thông tin** 344px (bật/tắt). Bong bóng của mình `#e5efff`, của người khác trắng.
Màn đăng nhập: logo Nhắn + ảnh QR + trạng thái ("Đang chờ quét", "Đã quét — xác nhận trên điện thoại", "Hết hạn, tạo lại").
Theme Sáng/Tối/Theo hệ thống. Font: Be Vietnam Pro (OFL) đóng gói kèm, fallback Segoe UI.

---

## 5. Các Phase

### Phase 0 — Nền móng
- [x] Rust + wasm target, dioxus-cli 0.7.12, Playwright
- [x] Khảo sát repo tham chiếu; chốt hướng "client Zalo mã nguồn mở, MIT, port từ zca-js"
- [x] Xoá server Axum/Postgres; workspace mới `shared` / `zproto` / `core` / `app`
- [x] LICENSE (MIT), NOTICE (ghi công zca-js), disclaimer
- [x] Logo + bộ icon (`assets/brand/`)
- [x] VS Build Tools 2026 + `rustup default stable-x86_64-pc-windows-msvc` (đã gỡ toolchain GNU); `cargo check --workspace` native xanh; app desktop biên dịch được
- [x] `docs/protocol-notes.md` (tóm tắt giao thức zca-js @ `7d514b9`, v2.4.0)
- [x] `git init`, `.gitignore`, `.gitattributes` (LF), `deny.toml` chặn GPL/AGPL (chạy `cargo deny` ở Phase 8 / CI)
- **DoD:** `cargo check --workspace` + `cargo check -p app --target wasm32-unknown-unknown` sạch

### Phase 1 — zproto: crypto + đăng nhập
- [x] `tools/vectors`: script Node chạy zca-js@2.4.0, sinh `crates/zproto/tests/vectors.json` (dữ liệu giả, seed cố định)
- [x] `crypto.rs`: sign_key, zcid, encrypt_key, ParamsEncryptor, AES login/phiên (khoá 16/24/32), decode_event_data WS (0–3, AES-GCM nonce 16) — 6/6 test vector khớp
- [x] `context.rs`: imei, userAgent, cookie jar (`cookie_store`, JSON gồm cả cookie phiên), secret key, service map, zpw_ver/type
- [x] Đăng nhập bằng cookie → secret key + service map; tự dò `zpw_ver`/`zpw_type` (live 2026-12-12: 30/699). Import cookie xuất từ trình duyệt: chưa làm (không cần cho MVP)
- [x] Đăng nhập QR: tạo QR → chờ quét (kể cả quét lần 2) → chờ xác nhận → lấy cookie; callback `QrEvent` cho UI
- [x] `getOwnId`, `fetchAccountInfo`, `keepAlive`, `logout` (`api.rs`)
- Live 2026-12-12: QR + cookie login + fetchAccountInfo + keepAlive OK với tài khoản phụ (`examples/live.rs`, `tests/live.rs`)
- **DoD:** test vector xanh; test live `#[ignore]` đăng nhập QR bằng tài khoản phụ và in tên tài khoản

### Phase 2 — zproto: API dữ liệu + realtime
- [x] Bộ dựng request chung (query, `params` mã hoá, giải mã response, map `error_code` → `Error::Api`)
- [x] Các API ở mục 3 (trừ upload) — mỗi API: struct request/response serde + test parse JSON mẫu
  (live 2026-12-12: mọi API đọc OK; `getFriendOnlines` trả HTTP 404 — Zalo đã gỡ; gửi/react/quote/undo/xoá/typing OK vào "Cloud của tôi";
  API thay đổi danh bạ/nhóm, sticker, forward, seen/delivered chưa chạy live)
- [x] `listen`: kết nối WS, giải khung nhị phân, giải nén (zlib/gzip)/giải mã, phát `enum Event`; ping; tự reconnect có backoff; `DuplicateConnection` không tự nối lại
- **DoD:** test live: gửi tin từ điện thoại → `listen` nhận được; gửi tin từ code → điện thoại nhận được
  — ✅ 2026-12-12 (`examples/roundtrip.rs`: tài khoản chính nhắn "nhan test" → nhận realtime → trả lời có trích dẫn)

### Phase 3 — nhan-core
- [x] `Session`: file AES-256-GCM + khoá 32 byte trong keyring (blob keyring Windows giới hạn ~2,5 KB); đăng xuất xoá phiên (+ tuỳ chọn xoá cache)
- [x] `Store`: SQLite (migrations nhúng), bảng threads/messages/users/groups, FTS5 với cột bỏ dấu tiếng Việt
- [x] Mapping `zproto` → `shared::model`; `Core` (engine): tải danh bạ/nhóm/ghim lúc mở app, xin tin gần đây (WS 510/511), ghi tin realtime
- [x] `EventBus` (`AppEvent`) cho UI; rate limit gửi tin (1 tin/giây/hội thoại, 4 tin/giây toàn cục, cấu hình được)
- **DoD:** test tích hợp với Store tạm + event giả; khởi động lại app không phải quét QR lại
  — ✅ 2026-12-12 (`tests/core_events.rs`; `examples/restart.rs` live: 2 lần mở liên tiếp khôi phục phiên ~0,2 s, realtime + đồng bộ OK)

### Phase 4 — App: nối dữ liệu thật
- [x] Trait `Backend` + `MockBackend` (web) + `RealBackend` (desktop, runtime tokio riêng); bỏ `mock.rs` cũ
- [x] Màn đăng nhập QR; khôi phục phiên tự động
- [x] Danh sách hội thoại thật (unread, pin, mute, sắp xếp), lịch sử cuộn vô hạn, gửi text/quote/mention
- [x] Reaction, thu hồi, xoá, chuyển tiếp (tin chữ, ≤5 hội thoại), typing, "Đã xem" (gửi + hiển thị), gửi lại, kết nối lại
- [x] Thông báo hệ thống (notify-rust), tray (đóng = ẩn xuống khay), badge "Nhắn (N)" trên tiêu đề
- **Còn mở (người dùng tạm bỏ qua 2026-12-12):**
  - Toast Windows vào trung tâm thông báo nhưng không bật banner (nghi Do-not-disturb / banner của AUMID PowerShell
    bị tắt) → Phase 7: đăng ký AUMID "Nhắn" khi đóng gói.
  - Một lần app tự về màn QR sau khi đã đăng nhập (chưa tái hiện được). Đã thêm log `%LOCALAPPDATA%\Nhan\logs\app.log`
    (vòng đời/kết nối, không có dữ liệu nhạy cảm) để bắt lần sau.
- **DoD:** chạy `dx serve --platform desktop`, đăng nhập tài khoản phụ, nhắn qua lại với điện thoại; Playwright chụp bản web+Mock khớp đặc tả mục 4
  — ✅ 2026-12-12: app desktop (`dx build`) khôi phục phiên tài khoản phụ, người dùng nhắn qua lại với điện thoại OK; `e2e/flows.mjs` chụp 21 ảnh bản web

### Phase 5 — Media
- [x] Gửi ảnh/file (chọn file, kéo-thả, dán ảnh) qua `uploadAttachment`; tải & cache ảnh/file nhận được
  (thả vào khung tin = gửi ngay, thả vào ô soạn = vào khay xem trước; ảnh/tệp nhận hiển thị bằng URL của Zalo, chưa cache về máy)
- [x] Sticker picker; lightbox xem ảnh; panel thông tin hiện lưới ảnh/file
- **DoD:** gửi/nhận ảnh, file, sticker hai chiều với điện thoại — ✅ 2026-12-14 (người dùng thử trên app desktop)
- Chưa có: album nhiều ảnh, chú thích ảnh, gửi lại media lỗi, GIF gửi dạng tệp, ảnh > 3 MiB (nhiều chunk) chưa thử live

### Phase 6 — Danh bạ, nhóm, tìm kiếm, cài đặt
- [x] Trang Danh bạ (bạn bè A-Z, lời mời, nhóm); tìm người theo SĐT; kết bạn
- [x] Tạo nhóm, thêm/xoá thành viên, đổi tên, rời nhóm
- [x] Tìm kiếm tin nhắn offline (FTS5, không dấu); cài đặt: theme, thông báo, dung lượng cache, đăng xuất
  (thêm: tìm trong một hội thoại, chế độ tối, Enter/Ctrl+Enter để gửi)
- **DoD:** e2e các luồng trên với tài khoản phụ — ✅ 2026-12-14 (người dùng thử trên app desktop)
- Đã bổ sung sau: nhóm đã rời lúc app tắt tự xoá khi vắng ở 2 lần đồng bộ liên tiếp; thao tác thành viên theo quyền (Phase 6.5)

### Phase 6.5 — Hoàn thiện chức năng
- [x] Media trên máy: cache ảnh nhận được (xem offline), "Lưu về máy" ảnh/tệp, mở thư mục chứa
- [x] Bình chọn (xem, bỏ phiếu, tạo, khoá), danh thiếp, vị trí, nhắc hẹn hiển thị đúng thay vì dòng mô tả
- [x] Trang cá nhân: xem hồ sơ, tên gợi nhớ, huỷ kết bạn, chặn/bỏ chặn; sửa hồ sơ + ảnh đại diện của mình
- [x] Quản trị nhóm: phó nhóm, chuyển trưởng nhóm, cài đặt quyền, ảnh nhóm, duyệt thành viên, link mời,
  giải tán; ẩn thao tác khi không có quyền
- [x] Bảng tin nhóm (tin ghim, ghi chú, bình chọn); thẻ phân loại hội thoại + lọc theo thẻ
- **DoD:** người dùng thử các luồng trên với tài khoản phụ trên app desktop — ✅ 2026-12-14
- Chưa có: thêm phương án vào bình chọn đã tạo; thanh ghim trên đầu khung chat

### Phase 6.6 — Media nâng cao
- [x] Gửi nhiều ảnh thành album; chú thích ảnh (kèm @nhắc tên)
- [x] Gửi video dạng tin video (thumbnail, thời lượng)
- [x] Ghi âm và gửi tin nhắn thoại
- [x] Thêm phương án vào bình chọn; thanh ghim trên đầu khung chat nhóm
- [x] Nghiên cứu lịch sử chat 1-1 trước lần đăng nhập đầu (`syncMessages` / `getGroupChatHistory` của zca-js) — chỉ đọc
- **DoD:** người dùng thử gửi album/video/tin thoại tới điện thoại và xem được đúng — ✅ 2026-12-14
- Kết luận nghiên cứu: không có cách chỉ-đọc lấy lịch sử 1-1 cũ (protocol-notes §7.6) → không làm
- Chưa có: nhóm album chính xác (đang đoán theo thời gian), video dọc bị cắt 16:9

### Phase 6.7 — Tiện ích hội thoại
- [x] Định dạng chữ (đậm, nghiêng, gạch, màu, cỡ, danh sách), tin quan trọng/khẩn cấp, tin tự huỷ
- [x] Xoá hội thoại, đánh dấu chưa đọc, lưu trữ, ẩn trò chuyện bằng mã PIN, tin tự xoá (1/7/14 ngày), tắt thông báo có thời hạn
- [x] Tin nhắn nhanh ("/từ khoá"), xem trước link khi soạn + gửi thẻ link
- [x] Lời mời vào nhóm, vào nhóm qua link; từ chối / thu hồi lời mời kết bạn
- [x] Nhắc hẹn (tạo, xem, xoá); album nhận diện chính xác (`groupLayoutId`); video dọc đúng tỉ lệ
- **DoD:** người dùng thử các luồng trên với tài khoản phụ trên app desktop — ✅ 2026-12-15 (người dùng cho đi tiếp)
- Chưa có: sự kiện realtime cho tin nhắn nhanh / nhắc hẹn / lời mời nhóm đổi từ thiết bị khác; ô soạn hiển thị chữ đậm/cỡ chữ gần đúng

### Phase 7 — Đóng gói & phát hành
- [ ] `dx bundle` Windows (NSIS/MSI) · macOS (DMG) · Linux (AppImage/deb) với icon Nhắn
  (cả 3 OS đã build qua `release.yml`; chờ người dùng cài thử bản Windows + xác nhận banner thông báo; DMG mới có aarch64)
  (2026-12-16: repo công khai, phát hành v0.1.0; trang tải về https://nguyenvoanhduy.github.io/projects/download/ — repo `nguyenvoanhduy/projects`)
- [x] GitHub Actions: CI 3 OS; release theo tag kèm `SHA256SUMS`
  (✅ 2026-12-15: CI xanh macOS/Ubuntu/Windows; tag `v0.1.0` → bản nháp release đủ NSIS, MSI, DMG (aarch64), AppImage, deb + `SHA256SUMS`)
- [x] README đầy đủ (ảnh chụp, cài đặt, cảnh báo rủi ro, disclaimer), CONTRIBUTING, SECURITY, issue templates
- [ ] (Tuỳ chọn) tự cập nhật có kiểm tra SHA-256 + chữ ký Ed25519
  (kiểm tra bản mới + nút tải về đã có; tự tải & cài (SHA-256 + Ed25519) chưa làm — cần khoá ký)

### Phase 7.5 — API cục bộ cho bot
- [x] Crate `nhan-api` (axum): HTTP + WebSocket chỉ ở `127.0.0.1`, kiểm `Host`, chặn `Origin`, token 256 bit trong keyring
- [x] Chỉ gửi vào hội thoại đã có, ≤ 30 tin/phút (chồng lên giới hạn của core), không lộ trò chuyện ẩn,
  không có lệnh kết bạn / tạo nhóm / gửi hàng loạt
- [x] Cài đặt → "API cho bot": bật/tắt, cổng, hiện/chép/đổi token; tài liệu + ví dụ Node/Python ở `docs/api.md`
- Chưa có: gửi ảnh/tệp qua API; chế độ chạy không giao diện (`--headless`) cho server

### Phase 8 — Nghiên cứu (tuỳ chọn)
- [ ] Gọi thoại/video — cần tự nghiên cứu giao thức (không có trong zca-js; KHÔNG tham khảo zalux-r)

---

## 6. Quy trình cho AI Agent

1. Đầu phiên: đọc `PLAN.md`, `CLAUDE.md`, `docs/protocol-notes.md`; làm checkbox chưa tick đầu tiên.
2. Sau mỗi thay đổi: `cargo fmt --all; cargo clippy --workspace --all-targets -- -D warnings; cargo test --workspace`.
3. Xong một mục → tick `[x]` và commit (Conventional Commits, ví dụ `feat(zproto): qr login`).
4. **Chia subagent** khi việc độc lập: ví dụ Phase 2 — một agent làm nhóm API danh bạ/nhóm, một agent làm API tin nhắn,
   một agent làm `listen`; Phase 4 — agent UI (MockBackend) song song agent `RealBackend`. Chốt kiểu dữ liệu chung trước.
5. Kiểm chứng UI bằng ảnh chụp Playwright (bản web + MockBackend), không chỉ dựa vào build pass.
6. Không bao giờ in cookie/secret ra log, test snapshot hay commit. File phiên của test live nằm ngoài repo.
