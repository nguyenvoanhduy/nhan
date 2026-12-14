# Chính sách bảo mật

## Báo cáo lỗ hổng

**Đừng mở issue, PR hay thảo luận công khai về lỗ hổng bảo mật.**

Hãy báo cáo riêng qua **GitHub Security Advisories**: vào tab **Security** của repo → **Report a vulnerability**
([đường dẫn trực tiếp](../../security/advisories/new)). Chỉ người bảo trì thấy được báo cáo.

Vui lòng kèm theo:
- Phiên bản Nhắn (Cài đặt › Giới thiệu) và hệ điều hành.
- Mô tả lỗ hổng, ảnh hưởng, và các bước tái hiện (hoặc PoC tối thiểu).
- **Không** gửi cookie, token, mã QR, file phiên hay dữ liệu cá nhân thật — kể cả của bạn. Dùng dữ liệu giả/che đi.

Người bảo trì là tình nguyện viên; chúng tôi sẽ cố gắng phản hồi trong vòng 7 ngày, thống nhất thời điểm công bố với
bạn, và ghi công (nếu bạn muốn) trong advisory.

## Phiên bản được hỗ trợ

Chỉ bản phát hành mới nhất nhận bản vá bảo mật.

## Phạm vi

Trong phạm vi — lỗi trong mã của Nhắn, ví dụ:
- **Lưu trữ phiên đăng nhập**: file phiên mã hoá AES-256-GCM, khoá trong OS keyring; đọc/giả mạo phiên, khoá bị lộ,
  phiên không bị xoá khi đăng xuất.
- **Mã hoá giao thức** trong `crates/zproto` (sai cách dùng AES/nonce/khoá, so sánh không an toàn...).
- **Dữ liệu cục bộ**: CSDL SQLite, cache media, log — dữ liệu nhạy cảm (cookie, imei, secret key, token, nội dung tin)
  bị ghi ra dạng rõ, quyền thư mục không phù hợp.
- **Giao diện**: chèn HTML/script từ nội dung tin nhắn, tên người dùng, link hay tệp nhận được (WebView).
- **Xử lý dữ liệu từ mạng**: panic/treo/ghi đè tệp do phản hồi hoặc tệp đính kèm độc hại; đường dẫn tải về thoát khỏi thư mục cho phép.
- **Chuỗi cung ứng & phát hành**: workflow CI/Release, bộ cài, `SHA256SUMS`.

Ngoài phạm vi:
- Lỗ hổng hoặc hành vi của **máy chủ, API, ứng dụng chính thức của Zalo/VNG** — hãy báo cho VNG.
- Tài khoản bị Zalo hạn chế/khoá do dùng client không chính thức (rủi ro đã nêu trong README).
- Tấn công cần quyền quản trị hoặc đã kiểm soát máy/phiên người dùng của nạn nhân.
- Cảnh báo SmartScreen/Gatekeeper do bộ cài chưa ký số (đã biết).
- Lỗ hổng trong dependency đã có advisory công khai mà không ảnh hưởng thực tế đến Nhắn (cứ mở issue thường để nâng cấp).
