# Đóng góp cho Nhắn

Cảm ơn bạn đã quan tâm! Tài liệu này mô tả cách dựng môi trường, các bước kiểm tra trước khi gửi PR và
những quy tắc **bắt buộc** của dự án. Mọi người tham gia cần tuân theo [Quy tắc ứng xử](CODE_OF_CONDUCT.md).

## Quy tắc bắt buộc

1. **Giấy phép sạch (MIT).** Không chép, dịch hay port code từ dự án GPL/AGPL/LGPL hoặc dự án không rõ giấy phép,
   kể cả "chỉ tham khảo cách làm". **Nguồn giao thức duy nhất là [zca-js](https://github.com/RFS-ADRENO/zca-js) (MIT)**;
   khi port từ zca-js, giữ ghi công trong [`NOTICE`](NOTICE) và ghi rõ hàm/tệp nguồn trong commit.
   Dependency mới phải có giấy phép nằm trong danh sách cho phép ở [`deny.toml`](deny.toml).
2. **Không dùng thương hiệu Zalo.** Không dùng tên, logo, icon, âm thanh hay asset của Zalo/VNG cho giao diện hay
   branding. Logo Nhắn ở `assets/brand/` (sinh lại bằng `tools/brand/build.mjs`). Chỉ nhắc "Zalo" để mô tả khả năng
   tương thích.
3. **Không làm lộ bí mật.** Không bao giờ in cookie, imei, secret key, token, mã QR đăng nhập hay nội dung tin nhắn
   ra log, `println!`, snapshot test, issue hay commit. Phiên đăng nhập chỉ được lưu qua OS keyring (file phiên mã hoá).
4. **Test live phải `#[ignore]`.** Test gọi máy chủ Zalo thật được đánh dấu `#[ignore = "..."]`, chạy thủ công bằng
   **tài khoản phụ**, file phiên nằm **ngoài repo**. Không commit dữ liệu thật (tên, số điện thoại, ID, ảnh) của bất kỳ ai —
   dùng dữ liệu giả.
5. **Không spam, không tự động hoá lạm dụng.** Không nhận PR thêm tính năng gửi tin hàng loạt, tự động trả lời/kết bạn
   hàng loạt, nuôi nhiều tài khoản, cào dữ liệu, vượt giới hạn tốc độ phía client, hay vượt thiết lập chặn/riêng tư
   của người khác.

## Dựng môi trường

- [Rust](https://rustup.rs) stable (edition 2024).
  - Windows: toolchain `stable-x86_64-pc-windows-msvc` + Visual Studio Build Tools (workload C++).
  - Linux: `sudo apt install build-essential pkg-config libssl-dev libwebkit2gtk-4.1-dev libgtk-3-dev libxdo-dev libayatana-appindicator3-dev librsvg2-dev libdbus-1-dev`
- `rustup target add wasm32-unknown-unknown`
- dioxus-cli 0.7.12: `cargo binstall dioxus-cli@0.7.12` (hoặc `cargo install dioxus-cli@0.7.12 --locked`).
- Node.js (chỉ khi chạy e2e / sinh test vector / sinh logo).

Workspace:

| Crate | Quy ước |
|---|---|
| `zproto` | Chỉ giao thức + kiểu thô của Zalo (serde). Không phụ thuộc `shared` hay UI. Mã hoá phải có test so khớp vector sinh từ zca-js. |
| `nhan-core` (`crates/core`) | Mapping `zproto` → `shared::model`, SQLite (`rusqlite` bundled), keyring, EventBus. |
| `shared` | Mô hình dữ liệu dùng chung. |
| `app` | Giao diện Dioxus; chỉ nói chuyện với `nhan-core` qua trait `Backend`. Feature mặc định `web` = `MockBackend` (dữ liệu giả); feature `desktop` = backend thật. |

Lỗi: `thiserror` trong thư viện, `anyhow` chỉ ở app/binary.

## Chạy

```bash
cd crates/app
dx serve --platform web --port 8081   # giao diện với dữ liệu giả, mở http://localhost:8081
dx serve --platform desktop           # app thật (đăng nhập Zalo — nên dùng tài khoản phụ)
```

Khi phát triển app desktop, có thể tách dữ liệu khỏi bản cài đặt bằng biến môi trường `NHAN_DATA_DIR`
(thư mục dữ liệu) và `NHAN_KEYRING_SERVICE` (tên service trong keyring).

Hash URL của bản web giả lập các trạng thái: `#logged-in`, `#qr-wait`, `#qr-scanned`, `#qr-expired`, `#kicked`,
`#offline`... (xem `crates/app/src/backend/mock.rs`).

### Kiểm chứng giao diện

```bash
cd e2e
npm install
node screenshot.mjs http://localhost:8081 ten-anh   # → e2e/screenshots/ten-anh.png
node flows.mjs http://localhost:8081 ui              # chụp các luồng chính
```

Ảnh chụp cho tài liệu/PR **chỉ lấy từ bản web với dữ liệu giả**, không chụp app desktop đang đăng nhập tài khoản thật.

### Test live (thủ công, tài khoản phụ)

```bash
cargo run -p zproto --example live -- login      # quét QR, phiên mã hoá lưu ngoài repo, khoá trong keyring
cargo test -p zproto --test live -- --ignored
cargo run -p zproto --example live -- logout
```

### Test vector mã hoá

```bash
cd tools/vectors
npm install --ignore-scripts
node gen.mjs
```

## Trước khi gửi PR

Chạy đủ các lệnh sau (CI chạy y hệt trên Windows, macOS, Linux):

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy -p app --no-default-features --features desktop --all-targets -- -D warnings
cargo clippy -p app --target wasm32-unknown-unknown -- -D warnings
cargo test --workspace
```

> Nếu build bằng `cargo` thuần (không qua `dx`) báo thiếu `crates/app/assets/tailwind.css`, chạy `dx serve` một lần
> để sinh file đó, hoặc tạo file rỗng.

Với thay đổi giao diện: đính kèm ảnh chụp bản web (dữ liệu giả) trước/sau.

## Commit & PR

- [Conventional Commits](https://www.conventionalcommits.org): `feat(zproto): ...`, `fix(app): ...`, `docs: ...`,
  `refactor(core): ...`, `test: ...`, `ci: ...`, `chore: ...`. Scope là tên crate khi phù hợp.
- Mỗi PR một chủ đề; mô tả rõ thay đổi, cách kiểm thử, và điền checklist trong mẫu PR.
- Tính năng lớn: mở issue thảo luận trước.
- Lỗ hổng bảo mật: **không** mở issue/PR công khai — xem [SECURITY.md](SECURITY.md).

Khi gửi đóng góp, bạn đồng ý phát hành nó theo [giấy phép MIT](LICENSE) của dự án.
