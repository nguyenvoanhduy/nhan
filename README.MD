<p align="center">
  <img src="assets/brand/logo-wordmark.svg" alt="Nhắn" height="88">
</p>

<p align="center"><b>Client desktop mã nguồn mở cho Zalo, viết 100% bằng Rust.</b><br>
Nhẹ · Nhanh · Windows · macOS · Linux · Giấy phép MIT</p>

> ⚠️ **Trạng thái:** đang phát triển (Phase 0/8). Chưa dùng được cho tài khoản thật. Xem [PLAN.md](PLAN.md).

## Nhắn là gì?

Nhắn là ứng dụng desktop để dùng **tài khoản Zalo cá nhân của bạn** với giao diện quen thuộc,
viết bằng Rust + [Dioxus](https://dioxuslabs.com). Dữ liệu được lưu cục bộ trên máy, phiên đăng nhập nằm trong
kho bảo mật của hệ điều hành; app không gửi dữ liệu đi đâu ngoài máy chủ Zalo.

## Cấu trúc

| Crate | Vai trò |
|---|---|
| `crates/zproto` | Giao thức Zalo (đăng nhập QR, mã hoá, HTTP API, WebSocket), port từ zca-js |
| `crates/core` | Phiên đăng nhập (keyring), cache SQLite + tìm kiếm, đồng bộ, sự kiện |
| `crates/shared` | Mô hình dữ liệu dùng chung |
| `crates/app` | Giao diện Dioxus (desktop; bản web chỉ để phát triển UI với dữ liệu giả) |

## Phát triển

```bash
rustup target add wasm32-unknown-unknown
cargo binstall dioxus-cli          # hoặc: cargo install dioxus-cli
cargo check --workspace
cd crates/app && dx serve --platform web       # dev giao diện với dữ liệu giả
```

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
