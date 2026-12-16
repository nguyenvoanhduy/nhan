# Nhật ký thay đổi / Changelog

Mọi thay đổi đáng chú ý của Nhắn được ghi ở đây. Định dạng theo [Keep a Changelog](https://keepachangelog.com/vi/1.1.0/),
dự án dùng [Semantic Versioning](https://semver.org/lang/vi/).

## [Unreleased]

### Thêm / Added
- Thêm: tự kiểm tra bản cập nhật (có thể tắt trong Cài đặt) — hỏi GitHub lúc mở app rồi mỗi ngày một lần, báo
  "Đã có Nhắn vX" kèm nút Tải về / Bỏ qua; nút "Kiểm tra ngay" trong Cài đặt → Giới thiệu
  (*optional daily update check against GitHub Releases, can be turned off in Settings*).

### Sửa lỗi / Fixed
- Nhóm đã rời (hoặc bị xoá khỏi) lúc app tắt được tự dọn khỏi danh sách khi vắng ở 2 lần đồng bộ liên tiếp
  (*groups left while the app was closed are removed after being absent from two consecutive syncs*).

## [0.1.0] - 2026-12-15

Bản beta đầu tiên (*first public beta*). Bộ cài chưa được ký số.

### Đăng nhập & phiên / Login & session
- Đăng nhập bằng mã QR (quét bằng app Zalo trên điện thoại).
- Phiên lưu bền vững: file mã hoá AES-256-GCM, khoá nằm trong kho khoá của hệ điều hành
  (Credential Manager / Keychain / Secret Service); đăng xuất xoá phiên và tuỳ chọn xoá dữ liệu cục bộ.

### Nhắn tin / Messaging
- Chat 1-1 và nhóm theo thời gian thực, tự kết nối lại khi mất mạng; trạng thái đang soạn tin và đã xem.
- Trả lời/trích dẫn, cảm xúc, thu hồi, xoá ở phía tôi, chuyển tiếp, @nhắc tên (kể cả @Tất cả).
- Định dạng chữ (đậm, nghiêng, gạch, màu, cỡ chữ, danh sách), tin quan trọng/khẩn cấp, tin tự huỷ.
- Ghim, tắt thông báo có thời hạn, đánh dấu chưa đọc, lưu trữ, ẩn trò chuyện bằng mã PIN, tin tự xoá,
  thẻ phân loại; tin nhắn nhanh, xem trước link khi soạn, nhắc hẹn.
- Lịch sử offline trong SQLite + tìm kiếm toàn văn không dấu (*diacritic-insensitive full-text search*).

### Media
- Gửi ảnh/tệp bằng nút chọn, kéo-thả hoặc dán từ clipboard; album nhiều ảnh, ảnh có chú thích.
- Gửi video và tin nhắn thoại (ghi âm M4A/AAC ngay trong app); sticker; xem ảnh phóng to; cache ảnh để xem offline.
- Hiển thị bình chọn (bỏ phiếu, tạo, thêm phương án), danh thiếp, vị trí.

### Danh bạ & nhóm / Contacts & groups
- Danh bạ A–Z, lời mời kết bạn (đồng ý/từ chối/thu hồi); danh sách lời mời đã gửi lấy từ máy chủ;
  tìm người theo số điện thoại.
- Trang cá nhân: tên gợi nhớ, huỷ kết bạn, chặn; sửa hồ sơ và ảnh đại diện.
- Tạo/quản lý nhóm theo quyền trưởng/phó nhóm (thành viên, quyền, duyệt, link mời, giải tán),
  bảng tin nhóm, thanh tin ghim, lời mời vào nhóm.

### Tiện ích / Desktop
- Cài đặt: giao diện Sáng/Tối/Theo hệ thống, thông báo, phím gửi, quản lý bộ nhớ đệm.
- Thông báo hệ thống khi có tin mới (tuỳ chọn ẩn nội dung); khay hệ thống và số tin chưa đọc trên tiêu đề cửa sổ.

### Đóng gói / Packaging
- Bộ cài Windows (NSIS `.exe`, `.msi`), macOS (`.dmg`, Apple Silicon), Linux (`.AppImage`, `.deb`),
  build tự động bằng GitHub Actions khi đẩy tag `v*`, kèm `SHA256SUMS`.

[Unreleased]: https://github.com/nguyenvoanhduy/nhan/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/nguyenvoanhduy/nhan/releases/tag/v0.1.0
