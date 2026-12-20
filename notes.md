## ZaLEHA 2.23.6 · Android ARM64

Chọn **ZaLEHA-2.23.6-arm64-test.apk** trong Assets. Bản thử có mã gói com.leha.zaleha.debug, versionCode 36 và cùng chứng thư với APK thử 2.23.5 đã đăng. Có thể cài đè bản thử đó. Không gỡ ứng dụng hoặc xóa phiên để cập nhật.

- Tối ưu khởi động phần Gọi và Nhật ký. Hiển thị từng bước thay cho dòng chờ chung. Nếu bị quá hạn, màn hình hiện mã lỗi và nút Thử lại.
- [Bài kiểm thử 2.23.5](https://github.com/leha-os/ZaLEHA/actions/runs/50614726655) tái hiện lỗi khởi động. [Bài kiểm thử 2.23.6](https://github.com/leha-os/ZaLEHA/actions/runs/50615639462) mở được giao diện WebView trên máy ảo Android 11 sau khoảng 30 giây. Thời gian thực tế tùy máy.
- Chưa kiểm thử đồng bộ, gọi hai chiều hoặc đăng Nhật ký bằng tài khoản thật. Mô-đun vẫn cần đăng nhập riêng. Dùng tài khoản phụ vì phiên Mobile có thể ngắt các phiên Zalo khác.
