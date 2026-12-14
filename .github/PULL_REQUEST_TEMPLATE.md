## Thay đổi

<!-- Mô tả ngắn: làm gì, tại sao. Liên kết issue: "Closes #123". -->

## Cách kiểm thử

<!-- Lệnh đã chạy, kịch bản thử tay. Thay đổi giao diện: đính kèm ảnh chụp bản web (dữ liệu giả) trước/sau. -->

## Checklist

- [ ] Tiêu đề PR / commit theo [Conventional Commits](https://www.conventionalcommits.org) (`feat(app): ...`, `fix(zproto): ...`)
- [ ] `cargo fmt --all -- --check`
- [ ] `cargo clippy --workspace --all-targets -- -D warnings`
- [ ] `cargo clippy -p app --no-default-features --features desktop --all-targets -- -D warnings`
- [ ] `cargo clippy -p app --target wasm32-unknown-unknown -- -D warnings`
- [ ] `cargo test --workspace`
- [ ] Mã hoá mới/sửa trong `zproto` có test so khớp vector sinh từ zca-js
- [ ] Test gọi Zalo thật được đánh dấu `#[ignore]` và chỉ chạy với tài khoản phụ
- [ ] Không in/commit cookie, imei, secret key, token hay dữ liệu cá nhân thật (log, test, ảnh chụp)
- [ ] Không chép code từ dự án GPL/không rõ giấy phép; nguồn giao thức duy nhất là zca-js (MIT), ghi công trong `NOTICE` nếu cần
- [ ] Không dùng tên/logo/asset của Zalo cho branding
- [ ] Không thêm tính năng spam, gửi hàng loạt, tự động hoá tài khoản hay vượt thiết lập riêng tư/chặn
- [ ] Đã cập nhật tài liệu (README / CONTRIBUTING / `docs/`) nếu cần
