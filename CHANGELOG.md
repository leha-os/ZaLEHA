# Thay đổi

## 2.23.6

- Tối ưu mã khởi động phiên gọi và Nhật ký trên ARM64. Hiển thị tiến trình, mã lỗi và nút thử lại khi kết nối dịch vụ hoặc tải WebView quá hạn.
- Bổ sung kiểm thử khởi động Android không cần tài khoản trong ci/smoke.

## 2.23.5

- Chờ Zalo xác nhận kết nối và ổn định trước khi lấy lịch sử. Thêm nút dừng và chặn kết nối lại thủ công trong lúc lấy tin.
- Chuyển bộ gọi sang dịch vụ tách biệt. Xử lý khi WebView hoặc dịch vụ dừng và dùng cài đặt chụp màn hình chung. Phiên gọi và Nhật ký vẫn cần đăng nhập riêng.
- Thu gọn đường dẫn dài trong tin nhắn, có thể mở rộng và sao chép nội dung gốc.

## 2.23.3

- Tự kiểm tra bản mới khi mở ứng dụng, tối đa một lần mỗi ngày. Thêm tùy chọn tắt.
- Xác minh phiên bản, gói, SHA-256 và chữ ký trước khi chuyển APK cho Android.
- Tách bản thử và bản chính thức. Khi chưa có khóa phát hành, Gradle tạo APK release chưa ký.
- Thêm quy trình kiểm thử, tạo APK, đánh phiên bản và xuất thông tin cập nhật trên GitHub Actions.

## 2.23.2

- Gom thiết lập sinh nhật, tách gửi ngay và duyệt, sửa nơi nhắc, theo dõi kết quả và xử lý người ngoài nhóm.
- Sửa ngày nhắc hẹn, kiểm tra dữ liệu định vị và thêm chế độ gửi tệp gốc.
- Thêm chỉnh ảnh, cắt video, ghim công cụ, xuất TXT và thống kê hội thoại.
- Tích hợp thử nghiệm cuộc gọi và Nhật ký qua phiên riêng trên Android 9 trở lên.
