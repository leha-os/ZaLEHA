# Build và phát hành Android

## Build trên Linux x86_64

Cần JDK 21, Rust stable và rustup, Node.js, Python 3, CMake, make, pkg-config, Android SDK 34, build-tools 34.0.0 và NDK 27.2.12479018. Đặt ANDROID_HOME tới thư mục SDK.

```bash
sdkmanager "platforms;android-34" "build-tools;34.0.0" "ndk;27.2.12479018"
export VERSION_CODE=33 VERSION_NAME=2.23.3
bash ci/build.sh
```

Kịch bản kiểm tra mã nguồn codec, kiểm thử lõi, biên dịch hai chương trình video và hai thư viện Rust rồi tạo APK trong `android/app/build/outputs/apk`. Chỉ dùng `-PskipRust=true` khi đã có thư viện đúng phiên bản. Không đưa khóa, dữ liệu tài khoản hay tệp local.properties vào Git.

## GitHub Actions

Push mã vào main hoặc chạy thủ công workflow ZaLEHA Android. Pull request chỉ chạy build. Mỗi lần chạy có số riêng. Số lần chạy n tạo versionCode 32+n và phiên bản 2.23.(2+n). Lần chạy của pull request có thể tạo khoảng trống giữa hai phiên bản. Khi đổi workflow, kiểm tra mốc trong ci/version.py luôn lớn hơn bản đã phát hành. README dùng huy hiệu và liên kết động.

Để tự phát hành trên main, cấu hình Settings → Secrets and variables → Actions trong chính kho. Dùng khóa đã ký bản cũ. Không gửi khóa qua tin nhắn hoặc commit vào Git.

| Loại | Tên | Giá trị |
| --- | --- | --- |
| Secret | KEYSTORE_BASE64 | Keystore gốc mã hóa base64 một dòng |
| Secret | KEY_ALIAS | Bí danh khóa |
| Secret | STORE_PASSWORD | Mật khẩu kho |
| Secret | KEY_PASSWORD | Mật khẩu khóa |
| Variable | CERT_SHA256 | SHA-256 chứng thư bản đang dùng, 64 ký tự hex không có dấu hai chấm |

Lấy dấu vân tay bằng `apksigner verify --print-certs ban-cu.apk`. Thiếu cấu hình sẽ chỉ có artifact trong Actions. Bản release chưa ký không cài đặt được. Bảo vệ main và kiểm duyệt thay đổi workflow trước khi cấp quyền ký.

Job phát hành dùng APK chưa ký từ job build, xác minh chứng thư và mã gói rồi tạo tag, ghi chú tự động, APK, update.json và SHA256SUMS.txt. Bản cài cần đọc được liên kết Releases qua HTTPS mà không cần đăng nhập. Kho riêng tư chỉ cho người có quyền tải thủ công qua GitHub. Không nhúng token GitHub vào APK.

## Kiểm tra trước khi phân phối

Thử cài đè trên máy có dữ liệu đã sao lưu, kiểm tra lịch cũ và đăng nhập. Dùng hai tài khoản phụ thử gửi tin, nhận cuộc gọi, bài Nhật ký và quyền xem. Luôn đối chiếu trạng thái thật ở thiết bị nhận. Không phát hành rộng khi chưa xác minh trên thiết bị.
