<p align="center">
  <img src="assets/brand/logo-wordmark.svg" alt="Nhắn" height="88">
</p>

<p align="center"><b>Client desktop mã nguồn mở cho Zalo, viết 100% bằng Rust.</b><br>
Nhẹ · Nhanh · Windows · macOS · Linux · Giấy phép MIT</p>

<p align="center">
  <a href="https://github.com/nguyenvoanhduy/nhan/actions/workflows/ci.yml"><img src="https://github.com/nguyenvoanhduy/nhan/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/nguyenvoanhduy/nhan/releases/latest"><img src="https://img.shields.io/github/v/release/nguyenvoanhduy/nhan?include_prereleases" alt="Phiên bản mới nhất"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="Giấy phép MIT"></a>
  <img src="https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-lightgrey.svg" alt="Windows | macOS | Linux">
  <img src="https://img.shields.io/badge/Rust-2024-orange.svg?logo=rust" alt="Rust 2024">
</p>

<p align="center">
  <a href="https://nguyenvoanhduy.github.io/projects/download/"><b>Tải về / Download</b></a>
  · <a href="https://github.com/nguyenvoanhduy/nhan/releases/latest">Releases</a>
</p>

> **Trạng thái:** bản **beta v0.1.0** — đã dùng được hằng ngày (đăng nhập, nhắn tin 1-1 và nhóm, ảnh/tệp/sticker,
> danh bạ, nhóm, cài đặt). Vẫn có thể còn lỗi; hãy đọc kỹ phần [Cảnh báo](#cảnh-báo--miễn-trừ-trách-nhiệm) trước khi dùng.
> Lộ trình: [PLAN.md](PLAN.md). *English summary: [In English](#in-english).*

## Nhắn là gì?

Nhắn là ứng dụng desktop để dùng **tài khoản Zalo cá nhân của bạn** với giao diện quen thuộc,
viết bằng Rust + [Dioxus](https://dioxuslabs.com). Đây là một **ứng dụng Zalo cho máy tính không chính thức**,
miễn phí, mã nguồn mở, chạy trên **Windows, macOS và cả Linux** (Ubuntu, Debian, Fedora, Arch… qua AppImage) —
một lựa chọn thay thế Zalo PC nhẹ hơn. Dữ liệu được lưu cục bộ trên máy, phiên đăng nhập nằm trong
kho bảo mật của hệ điều hành; app không gửi dữ liệu đi đâu ngoài máy chủ Zalo — trừ yêu cầu kiểm tra bản mới
(tuỳ chọn, mỗi ngày một lần) tới `api.github.com`, không kèm dữ liệu của bạn và tắt được trong Cài đặt.

<p align="center">
  <img src="docs/images/chat-light.png" alt="Khung chat nhóm, giao diện sáng" width="49%">
  <img src="docs/images/chat-dark.png" alt="Khung chat 1-1, giao diện tối" width="49%">
</p>
<p align="center">
  <img src="docs/images/contacts.png" alt="Danh bạ — lời mời kết bạn" width="49%">
  <img src="docs/images/settings-dark.png" alt="Cài đặt, chế độ tối" width="49%">
</p>
<p align="center"><sub>Ảnh chụp bản web dùng dữ liệu giả (MockBackend) — mọi tên và tin nhắn đều là giả.</sub></p>

## Tải về & cài đặt

**[Trang tải về](https://nguyenvoanhduy.github.io/projects/download/)** · hoặc lấy trực tiếp từ
[**GitHub Releases (bản mới nhất)**](https://github.com/nguyenvoanhduy/nhan/releases/latest).

| Hệ điều hành | Tệp | Ghi chú |
|---|---|---|
| Windows 10/11 | `Nhan_<ver>_x64-setup.exe` (**khuyên dùng**) hoặc `.msi` | Cần WebView2 (có sẵn trên Windows 11; bộ cài tự tải nếu thiếu) |
| macOS | `Nhan_<ver>_aarch64.dmg` | Hiện **chỉ cho Apple Silicon** (M1 trở lên). Kéo Nhan vào thư mục Applications |
| Linux | `.AppImage` hoặc `.deb` | Cần WebKitGTK 4.1 và một dịch vụ Secret Service (GNOME Keyring, KWallet...) |

Các bộ cài **chưa được ký số (code-signed)**, nên hệ điều hành sẽ cảnh báo lần đầu mở:

**Windows — cảnh báo SmartScreen.** Windows có thể hiện "Windows protected your PC".
Bấm **More info → Run anyway** (*Thông tin thêm → Vẫn chạy*).

**macOS — "không thể mở vì không xác định được nhà phát triển".** Ứng dụng chưa được ký/notarize. Mở bằng cách
**chuột phải (Control-click) vào Nhan → Open → Open**, hoặc chạy trong Terminal:

```bash
xattr -dr com.apple.quarantine /Applications/Nhan.app
```

**Linux**

```bash
# AppImage
chmod +x ./<tên-tệp>.AppImage
./<tên-tệp>.AppImage

# Debian/Ubuntu
sudo apt install ./<tên-tệp>.deb
```

### Kiểm tra tính toàn vẹn (SHA256SUMS)

Mỗi bản phát hành kèm tệp `SHA256SUMS`. Tải nó về cùng thư mục với bộ cài rồi kiểm tra:

```bash
# Linux
sha256sum -c SHA256SUMS --ignore-missing
# macOS (hoặc kiểm từng tệp: shasum -a 256 <tệp>)
shasum -a 256 -c SHA256SUMS --ignore-missing
```

```powershell
# Windows (PowerShell): so giá trị in ra với dòng tương ứng trong SHA256SUMS
Get-FileHash -Algorithm SHA256 .\<tên-bộ-cài>.exe
```

## Tính năng

**Đăng nhập & phiên**
- Đăng nhập bằng **mã QR** (quét bằng app Zalo trên điện thoại).
- Phiên được lưu bền vững: file mã hoá AES-256-GCM, khoá nằm trong **kho khoá của hệ điều hành**
  (Windows Credential Manager / macOS Keychain / Secret Service trên Linux). Mở lại app không phải quét QR lại.

**Nhắn tin**
- Chat **1-1 và nhóm** theo thời gian thực; tự kết nối lại khi mất mạng.
- Trả lời/trích dẫn, **cảm xúc** (reaction), **thu hồi**, **xoá ở phía tôi**, **chuyển tiếp**, **@nhắc tên** (kể cả @Tất cả).
- **Định dạng chữ** (đậm, nghiêng, gạch, màu, cỡ chữ, danh sách), tin **quan trọng / khẩn cấp**, **tin tự huỷ**.
- Ghim, **tắt thông báo có thời hạn**, **đánh dấu chưa đọc**, **lưu trữ**, **ẩn trò chuyện bằng mã PIN**,
  **tin tự xoá** (1/7/14 ngày), xoá hội thoại, **thẻ phân loại** hội thoại; trạng thái **đang soạn tin** và **đã xem**.
- **Tin nhắn nhanh** (gõ "/từ khoá"), **xem trước link** khi soạn, **nhắc hẹn**.
- **Lịch sử offline** trong SQLite + **tìm kiếm toàn văn không dấu** ("tieng viet" tìm ra "tiếng Việt");
  tìm trong một hội thoại.

**Ảnh, tệp, sticker**
- Gửi ảnh/tệp bằng nút chọn, **kéo-thả** (thả vào khung tin = gửi ngay; thả vào ô soạn = đính kèm để xem trước)
  hoặc **dán** ảnh từ clipboard; nhiều ảnh gửi thành **album**, ảnh có **chú thích**.
- Gửi **video** (có ảnh xem trước, thời lượng) và **tin nhắn thoại** (ghi âm ngay trong app).
- Sticker picker; xem ảnh phóng to (lightbox); ảnh nhận được **lưu trên máy** để xem khi mất mạng; **Lưu về máy**.
- Hiển thị **bình chọn** (bỏ phiếu, tạo, thêm phương án), **danh thiếp**, **vị trí**, **nhắc hẹn**.

**Danh bạ & nhóm**
- Danh bạ bạn bè **A–Z**, **lời mời kết bạn** (đồng ý/từ chối, thu hồi lời mời đã gửi), **tìm người theo số điện thoại**.
- **Trang cá nhân**: tên gợi nhớ, huỷ kết bạn, chặn; sửa hồ sơ và ảnh đại diện của mình.
- **Tạo nhóm**, thêm/xoá thành viên, đổi tên, rời nhóm; **quản trị nhóm** theo quyền trưởng/phó nhóm (cài đặt quyền,
  duyệt thành viên, link mời, giải tán); **bảng tin nhóm** và thanh tin ghim; **lời mời vào nhóm**, vào nhóm bằng link.

**Ứng dụng desktop**
- **Cài đặt**: giao diện Sáng/Tối/Theo hệ thống (**chế độ tối**), thông báo, Enter hoặc Ctrl+Enter để gửi,
  dung lượng/xoá bộ nhớ đệm, đăng xuất, **tự kiểm tra bản mới** (tắt được).
- **Thông báo hệ thống** khi có tin mới (tuỳ chọn ẩn nội dung).
- **Khay hệ thống** (đóng cửa sổ = ẩn xuống khay) + **số tin chưa đọc** trên tiêu đề cửa sổ.

**API cục bộ cho bot** (tắt mặc định)
- Bot chạy trên cùng máy dùng chung phiên của Nhắn qua HTTP + WebSocket ở `127.0.0.1`, thay vì tự đăng nhập
  rồi giành kết nối Web với Nhắn. Có token, chỉ gửi vào hội thoại đã có, tối đa 30 tin/phút, không lộ trò chuyện
  ẩn. Xem [docs/api.md](docs/api.md).

### Giới hạn đã biết

- **Lịch sử chat 1-1**: Zalo không còn API HTTP lấy lịch sử 1-1, nên Nhắn chỉ có các tin nhận/gửi **kể từ lần đăng
  nhập đầu tiên** (và một đoạn ngắn đồng bộ lúc mở app). Lịch sử nhóm tải thêm được từ máy chủ.
- Chưa hỗ trợ gọi thoại/video.
- Tin nhắn thoại cần trình ghi âm của WebView2 tạo được M4A (AAC) — điện thoại Zalo không phát được WebM/Opus.
- Bộ cài **chưa được ký số** (xem [Tải về & cài đặt](#tải-về--cài-đặt)). Bản macOS hiện chỉ cho **Apple Silicon (arm64)**.

## Dữ liệu được lưu ở đâu?

| | Windows | macOS | Linux |
|---|---|---|---|
| CSDL tin nhắn, cache, file phiên (đã mã hoá) | `%LOCALAPPDATA%\nhan\Nhan\data` | `~/Library/Application Support/io.github.nhan.Nhan` | `~/.local/share/nhan` |
| Khoá giải mã phiên | Credential Manager | Keychain | Secret Service |

- Cookie, imei, secret key **không bao giờ** được ghi ra dạng rõ hay ra log; file phiên chỉ đọc được khi có khoá trong
  kho khoá của hệ điều hành.
- Nhật ký chẩn đoán (Windows): `%LOCALAPPDATA%\Nhan\logs\app.log` — chỉ ghi sự kiện vòng đời/kết nối,
  **không có nội dung tin nhắn, cookie hay khoá**.
- **Đăng xuất** trong Cài đặt xoá phiên (file + khoá trong keyring) và có tuỳ chọn xoá luôn dữ liệu cục bộ.

## Tự build từ mã nguồn

Yêu cầu:
- [Rust](https://rustup.rs) stable. Windows: toolchain `stable-x86_64-pc-windows-msvc` + Visual Studio Build Tools
  (workload *Desktop development with C++*).
- Linux: `sudo apt install build-essential pkg-config libssl-dev libwebkit2gtk-4.1-dev libgtk-3-dev libxdo-dev libayatana-appindicator3-dev librsvg2-dev libdbus-1-dev`
- [dioxus-cli](https://dioxuslabs.com) 0.7.12 (Tailwind CSS được `dx` tự sinh khi build).

```bash
rustup target add wasm32-unknown-unknown       # chỉ cần cho bản web (dữ liệu giả)
cargo install cargo-binstall                   # nếu chưa có
cargo binstall dioxus-cli@0.7.12

cd crates/app
dx serve --platform desktop                    # app thật (đăng nhập Zalo)
dx serve --platform web                        # chỉ giao diện, dữ liệu giả (MockBackend), mở trên trình duyệt
dx bundle --platform desktop --release         # tự đóng gói bộ cài cho hệ điều hành đang dùng
```

Muốn đóng góp? Xem [CONTRIBUTING.md](CONTRIBUTING.md).

## Cấu trúc dự án

| Thư mục | Vai trò |
|---|---|
| `crates/zproto` | Giao thức Zalo (đăng nhập QR, mã hoá, HTTP API, WebSocket), port từ zca-js |
| `crates/core` | `nhan-core`: phiên đăng nhập (keyring), cache SQLite + tìm kiếm FTS5, đồng bộ, sự kiện, giới hạn tốc độ gửi |
| `crates/shared` | Mô hình dữ liệu dùng chung |
| `crates/api` | `nhan-api`: API cục bộ (127.0.0.1) cho bot — HTTP + WebSocket, token trong keyring |
| `crates/app` | Giao diện Dioxus (desktop; bản web chỉ để phát triển UI với dữ liệu giả) |
| `e2e/` | Playwright chụp ảnh giao diện bản web + dữ liệu giả |
| `tools/vectors/` | Sinh test vector mã hoá từ zca-js để đối chiếu |
| `tools/brand/`, `assets/brand/` | Logo và icon Nhắn |
| `docs/` | Ghi chú giao thức, ảnh chụp màn hình |

## Bảo mật

Phát hiện lỗ hổng? **Đừng mở issue công khai** — xem [SECURITY.md](SECURITY.md).

## Cảnh báo & miễn trừ trách nhiệm

- Nhắn là **dự án cộng đồng độc lập**, **không thuộc, không được tài trợ hay xác nhận bởi VNG / Zalo**.
  "Zalo" là nhãn hiệu đã đăng ký của Công ty Cổ phần VNG, chỉ được nhắc tới để mô tả khả năng tương thích.
- Dùng client không chính thức **có thể khiến tài khoản bị hạn chế hoặc khoá**. Bạn tự chịu rủi ro; nên thử bằng tài khoản phụ.
- Dự án **không chấp nhận** tính năng spam, gửi tin hàng loạt, tự động hoá nuôi tài khoản hoặc vượt thiết lập riêng tư của người khác.

## Ghi công

- Giao thức tham khảo và port từ [zca-js](https://github.com/RFS-ADRENO/zca-js) (MIT) — xem [NOTICE](NOTICE).
- Font [Be Vietnam Pro](https://fonts.google.com/specimen/Be+Vietnam+Pro) (SIL OFL 1.1), icon từ [Lucide](https://lucide.dev) (ISC).

## Giấy phép

[MIT](LICENSE) © 2026 Nhắn contributors

---

## In English

**Nhắn** ("text me" in Vietnamese) is an open-source (MIT) desktop client for **personal Zalo accounts**, written
100% in Rust with [Dioxus](https://dioxuslabs.com). It runs on Windows, macOS (Apple Silicon) and Linux.
If you were looking for an **unofficial Zalo desktop app**, a **Zalo client for Linux**, or a lightweight
**Zalo PC alternative**, this is it. The protocol layer is a Rust port of the MIT-licensed
[zca-js](https://github.com/RFS-ADRENO/zca-js) library.
Status: **beta, v0.1.0** — usable day to day, but expect rough edges.

**Features:** QR login; session persisted encrypted with its key in the OS keyring; realtime 1-1 and group chat;
reply/quote, reactions, recall, delete for me, forward, @mentions; pin/mute; typing and seen indicators; offline
history with diacritic-insensitive full-text search; images/files (file picker, drag-and-drop — drop on the chat
area to send immediately, drop on the composer to attach — and paste); albums with captions, video and voice
messages; stickers; image lightbox and offline image cache; polls, contact cards, locations, reminders; rich text
(bold/italic/colors/lists), important/urgent and self-destructing messages; archive, hidden chats (PIN),
auto-delete, timed mute, mark unread, labels; quick messages and link previews; an opt-in local bot API
(HTTP + WebSocket on 127.0.0.1, token-protected, rate-limited — see `docs/api.md`); contacts A–Z, friend requests,
find by phone number, profiles (alias, block); create/manage groups with owner/deputy roles, group board and pinned
bar, invite links; in-chat search; settings with dark mode; desktop notifications; tray icon with unread count.
**Privacy:** Nhắn talks only to Zalo's servers, plus an optional once-a-day update check against `api.github.com`
(no personal data sent; can be turned off in Settings). **Known limitation:** Zalo no longer exposes 1-1 chat history over
HTTP, so 1-1 history starts from your first login in Nhắn.

**Download:** get the latest build from the [download page](https://nguyenvoanhduy.github.io/projects/download/) or
[GitHub Releases](https://github.com/nguyenvoanhduy/nhan/releases/latest): Windows `Nhan_<ver>_x64-setup.exe`
(recommended) or `.msi`; macOS `Nhan_<ver>_aarch64.dmg` (Apple Silicon only for now); Linux `.AppImage` or `.deb`
(needs WebKitGTK 4.1 and a Secret Service provider such as GNOME Keyring). Verify with `SHA256SUMS`
(`Get-FileHash -Algorithm SHA256 <file>` on Windows, `shasum -a 256 <file>` on macOS/Linux). The installers are
**not code-signed** yet: on Windows choose *More info → Run anyway* in SmartScreen; on macOS right-click → *Open*, or
run `xattr -dr com.apple.quarantine /Applications/Nhan.app`; on Linux `chmod +x` the AppImage.

**Build from source:** Rust stable + `cargo binstall dioxus-cli@0.7.12`, then `cd crates/app && dx serve --platform desktop`
(or `dx serve --platform web` for the UI with fake data). See [CONTRIBUTING.md](CONTRIBUTING.md).

**Disclaimer:** Nhắn is an independent community project, **not affiliated with, sponsored or endorsed by VNG / Zalo**.
"Zalo" is a registered trademark of VNG Corporation and is mentioned only to describe compatibility. Using an
unofficial client **may get your account restricted or banned** — use at your own risk, preferably with a secondary
account. The project does **not accept** spam, mass-messaging, account-farming automation, or features that bypass
other people's privacy/block settings.

Protocol ported from [zca-js](https://github.com/RFS-ADRENO/zca-js) (MIT). Security issues: see [SECURITY.md](SECURITY.md).
License: [MIT](LICENSE).
