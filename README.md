# ZaLEHA

## [CTDOZLite](CTDO.md)

Android ARM64 · Bản thử 2.23.7, cùng chữ ký thử với 2.23.6.

- Mở CTDOZLite từ màn hình đăng nhập hoặc Công cụ. Trong chat, chọn gọi thoại để mở CTDOZLite rồi chọn lại liên hệ.
- CTDOZLite chạy ở tiến trình riêng và có phiên đăng nhập riêng. Chỉ dùng tài khoản thử vì có thể bị ngắt phiên trên máy khác hoặc bị hạn chế tài khoản.
- Chưa kiểm chứng gọi và nhận thoại hai chiều với Zalo gốc. CTDOZLite chưa hỗ trợ camera Android. Video và Nhật ký vẫn dùng Ralo thử nghiệm. Bản này chưa sửa đồng bộ lịch sử.
[![Android](https://github.com/leha-os/ZaLEHA/actions/workflows/android.yml/badge.svg)](https://github.com/leha-os/ZaLEHA/actions/workflows/android.yml)
[![Phiên bản](https://img.shields.io/github/v/release/leha-os/ZaLEHA?label=Android)](https://github.com/leha-os/ZaLEHA/releases/latest)

Ứng dụng Android cho người quản lý nhiều tài khoản, hội viên và lịch chăm sóc trên Zalo. ZaLEHA là dự án độc lập, sử dụng giao thức không chính thức. Dịch vụ có thể thay đổi hoặc hạn chế tài khoản.

[Tải bản phát hành](https://github.com/leha-os/ZaLEHA/releases/latest) · [Lịch sử thay đổi](CHANGELOG.md) · [Bản dựng thử](https://github.com/leha-os/ZaLEHA/actions/workflows/android.yml)

## Bắt đầu

Dùng điện thoại ARM64 chạy Android 8 trở lên. Tải `ZaLEHA-arm64.apk` từ Releases sau khi có bản ký chính thức. Giữ ứng dụng cũ và sao lưu dữ liệu trước khi nâng cấp. Nếu Android báo chữ ký khác, dừng cài đặt và kiểm tra nguồn tải.

| Nhu cầu | Cách dùng |
| --- | --- |
| Chúc sinh nhật | Vào **Công cụ → Sinh nhật**, thêm người nhận, chọn tin riêng hoặc nhóm, chọn mẫu hoặc tự soạn, đặt giờ và nơi nhắc. Xem kết quả trong báo cáo. |
| Gửi cho người ngoài nhóm | Chọn gửi riêng với UID hoặc số điện thoại tra được. Người nhận cần cho phép nhận tin. Tên ngoài nhóm không thể được gắn thẻ như thành viên. |
| Sắp xếp công việc | Tìm công cụ không dấu, ghim theo tài khoản, tạo lịch cá nhân, nhắc hẹn và lịch gửi. Cho phép thông báo và chạy nền để hạn chế lỡ lịch. |
| Chia sẻ ảnh, video | Dùng **Tệp gốc** để giữ nguyên dữ liệu ảnh chưa chỉnh. Ảnh có thể chứa tọa độ chụp. Có thể xoay, cắt vuông, cắt clip và bỏ tiếng. |
| Thống kê | Mở tùy chọn hội thoại để xem tối đa 500 tin gần nhất và xuất TXT. Tệp không mã hóa, nội dung có thể chứa dữ liệu cá nhân. |

### Thoại, video và Nhật ký đang thử nghiệm

Mở **Công cụ → Thoại và video** hoặc **Nhật ký** trên Android 9 trở lên với WebView cập nhật. Mô-đun Ralo chạy trên thiết bị, dùng phiên đăng nhập riêng. Chọn lại liên hệ trước khi gọi. Giữ màn hình này mở để nhận cuộc gọi.

**Dùng tài khoản phụ khi thử.** Đăng nhập Mobile có thể ngắt phiên điện thoại, Web hoặc PC hiện tại. Chưa xác nhận cuộc gọi hai chiều với Zalo gốc, nhận cuộc gọi nền hoặc đăng bài thật. Kiểm tra tài khoản và quyền xem trước khi đăng.

## Cập nhật

Kho hiện ở chế độ riêng tư. Vui lòng đăng nhập GitHub để tải bản phát hành thủ công. Kiểm tra tự động chỉ hoạt động khi thiết bị đọc được update.json và APK qua HTTPS.


Bản chính thức tự kiểm tra mỗi ngày khi mở app. Tắt hoặc kiểm tra thủ công trong **Cài đặt → Cập nhật ứng dụng**. Sau khi chọn tải, ứng dụng đối chiếu SHA-256, mã gói, phiên bản và chứng thư ký rồi chuyển sang trình cài đặt Android. Bản thử có hậu tố `.debug`, dùng dữ liệu riêng và không nhận cập nhật chính thức.

## Phát triển

Ứng dụng máy tính được giữ trong [desktop](desktop/README.md). Xem [hướng dẫn tạo bản Windows](desktop/HUONG-DAN-EXE.md).


Xem [hướng dẫn build và phát hành](docs/RELEASE.md). Giao diện dùng Kotlin và Jetpack Compose, lõi Rust nằm trong `core`, mô-đun phiên riêng nằm trong `mobile-bridge`.

### Thành phần bên thứ ba

- [Ralo](https://github.com/TriTue2011/Ralo/tree/6075373d4aca9b1a46cb894db8c2d1cb5e9beb7b) của TriTue2011, [MIT](mobile-bridge/ralo/LICENSE). Phần máy chủ và giao diện web được tích hợp qua JNI và WebView.
- FFmpeg 7.1.1 và x264 chạy dưới dạng chương trình riêng. Mã nguồn tương ứng nằm trong [mobile-bridge/sources](mobile-bridge/sources), kèm [giấy phép](android/app/src/main/assets/licenses) và [kịch bản biên dịch](mobile-bridge/codecs.sh).
