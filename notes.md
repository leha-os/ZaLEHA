## ZaLEHA 2.23.5 · Android ARM64

Tải **ZaLEHA-2.23.5-arm64-test.apk** trong Assets. Bản thử dùng gói `com.leha.zaleha.debug`, versionCode 35, cùng chứng thư với bản thử 2.23.2 và 2.23.3 đã gửi. Giữ bản cũ nếu Android báo khác chữ ký. Không gỡ ứng dụng khi chưa sao lưu.

- Đồng bộ điện thoại đợi kết nối được xác nhận và ổn định. Có nút dừng đồng bộ.
- Tách bộ gọi thành dịch vụ riêng, bổ sung xử lý khi bộ gọi hoặc WebView dừng. Quyền chụp màn hình theo thiết lập chung.
- Thu gọn liên kết dài, có thể mở đầy đủ hoặc sao chép tin gốc.

**Giới hạn** — Gọi và Nhật ký cần Android 9 trở lên và đăng nhập riêng. Dùng tài khoản phụ vì đăng nhập Mobile có thể làm ngắt các phiên Zalo khác. Chưa xác nhận đồng bộ lịch sử, gọi hai chiều hay đăng bài trên thiết bị thật. Đây là bản thử ký debug, không cập nhật bản chính thức.

Mã nguồn trong tệp ZIP gồm Android, lõi Rust, Desktop, mô-đun gọi và quy trình build. Dùng SHA256-2.23.5.txt để kiểm tra các tệp tải về.
