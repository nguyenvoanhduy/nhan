# CLAUDE.md — hướng dẫn cho agent

Dự án **Nhắn**: client desktop mã nguồn mở (MIT) cho tài khoản Zalo cá nhân, 100% Rust.
Kế hoạch & checklist: `PLAN.md` — luôn làm mục chưa tick đầu tiên. Giao thức: `docs/protocol-notes.md`.

## Quy tắc cứng
- **Không đọc / chép / port code từ `todo-laterx/zalux-r`** (GPL-3.0). Nguồn giao thức duy nhất: zca-js (MIT) — giữ `NOTICE`.
- Không dùng tên/logo/asset Zalo cho branding; logo Nhắn ở `assets/brand/` (sinh lại bằng `tools/brand/build.mjs`).
- Không in cookie, imei, secret key, token ra log/test/commit. Phiên đăng nhập chỉ lưu qua `keyring`.
- Không làm tính năng spam, gửi hàng loạt, nuôi nhiều tài khoản, vượt thiết lập chặn/riêng tư.
- Test live với Zalo: đánh dấu `#[ignore]`, chạy thủ công bằng tài khoản phụ, file phiên nằm ngoài repo.

## Lệnh
- Rust ở `%USERPROFILE%\.cargo\bin`. Nếu shell không thấy `cargo`: `$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"`.
- Toolchain: `stable-x86_64-pc-windows-msvc` (cần VS Build Tools 2026, workload C++).
- Kiểm tra: `cargo fmt --all; cargo clippy --workspace --all-targets -- -D warnings; cargo test --workspace`.
- Frontend WASM: `cargo check -p app --target wasm32-unknown-unknown`.
- Dev UI (dữ liệu giả): `cd crates/app; dx serve --platform web --port 8081`. App thật: `dx serve --platform desktop`.
- Kiểm chứng UI web: `cd e2e; node screenshot.mjs http://localhost:8081 <tên>` → xem `e2e/screenshots/<tên>.png`.
- Kiểm chứng app desktop: `cd crates/app; dx build --platform desktop` rồi `powershell -File e2e\desktop-shot.ps1 <tên>`
  (dùng PrintWindow, chỉ chụp cửa sổ Nhắn — KHÔNG dùng chụp vùng màn hình vì sẽ dính cửa sổ khác của người dùng).
- Live (tài khoản phụ): `cargo run -p zproto --example live -- login` (mở ảnh QR, lưu phiên mã hoá ở
  `%LOCALAPPDATA%\Nhan\dev`, khoá trong keyring) → `-- check` / `cargo test -p zproto --test live -- --ignored` / `-- logout`.
- Ổ C và E rất chật. `dx` từng khiến rustup tự cài `nightly-x86_64-pc-windows-gnu` (~1,6 GB) — đã
  `rustup set auto-install disable`; nếu dx đòi nightly thì KHÔNG cài. `target/` dễ phình > 15 GB: kiểm
  `Get-PSDrive C,E` trước build lớn, E < 3 GB thì xoá `target/debug`. Đầy ổ từng làm hỏng file toolchain.
- Đóng gói Windows: `cd crates/app; dx bundle --platform desktop --release --package-types nsis --out-dir ..\..\target\bundle-out`
  → `Nhan_<ver>_x64-setup.exe` (~10 MB; WebView2 bootstrapper nhúng). File chạy tên `nhan.exe` (`[[bin]]` trong
  `crates/app/Cargo.toml`); bản dev ở `target\dx\nhan\debug\windows\app\nhan.exe`. Phát hành: đẩy tag `v*` → `.github/workflows/release.yml`.
- Sinh lại test vector: `cd tools/vectors; npm install --ignore-scripts; node gen.mjs`.
- Logo/icon: `cd tools/brand; node build.mjs`.

## Quy ước code
- `zproto`: chỉ giao thức + kiểu thô của Zalo (serde). Không phụ thuộc `shared`/UI.
- `nhan-core`: mapping `zproto` → `shared::model`, SQLite (`rusqlite` bundled), keyring, EventBus.
- `app`: chỉ nói chuyện với `nhan-core` qua trait `Backend`; bản web dùng `MockBackend`.
- `nhan-api` (`crates/api`): API cục bộ cho bot, chỉ gọi `Core`. Chỉ nghe 127.0.0.1 + token; KHÔNG thêm lệnh gửi
  tới người lạ, gửi hàng loạt, kết bạn, quét thành viên; luôn lọc trò chuyện ẩn. Tài liệu: `docs/api.md`.
- Mã hoá trong `zproto` phải có test so khớp vector sinh từ zca-js (`tools/vectors`).
- Lỗi: `thiserror` trong lib, `anyhow` chỉ ở app/binary. Commit: Conventional Commits; tick checkbox PLAN.md khi xong.
