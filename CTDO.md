# CTDOZLite trên Android

Dùng thư viện ARM64 từ [APK v0.0.1](https://github.com/siwtom/ctdozlite/releases/download/v0.0.1/ctdozlite-0.0.1-android-arm64.apk) của [siwtom/ctdozlite](https://github.com/siwtom/ctdozlite/tree/1af813311be0e21efa2edebcfad1d51e23877446). Copyright (c) 2026 ctdoteam1110 / thanhdo1110. Xem [MIT](android/app/src/main/assets/licenses/LICENSE-MIT) và [Apache 2.0](android/app/src/main/assets/licenses/LICENSE-APACHE).

Kiểm tra APK đã tải ở thư mục gốc dự án và đối chiếu thư viện trước khi build.

```sh
echo "2a6a868876fdd0e8440b4877ae126d5c7e1b934c3cfe905c6f3b1f6c2f5652cf  ctdozlite-0.0.1-android-arm64.apk" | sha256sum -c -
unzip -p ctdozlite-0.0.1-android-arm64.apk lib/arm64-v8a/libzalo_rust.so > /tmp/libzalo_rust.so
patchelf --page-size 16384 --add-needed libc++_shared.so /tmp/libzalo_rust.so
cmp /tmp/libzalo_rust.so android/app/src/main/jniLibs/arm64-v8a/libzalo_rust.so
```

CtdoActivity dùng NativeActivity trong tiến trình :ctdo cùng UID với ZaLEHA. Thư mục riêng nằm trong noBackupFilesDir. Không tự chuyển thông tin đăng nhập giữa các giao diện.

Bản phát hành gốc thiếu khai báo liên kết C++. ZaLEHA dùng patchelf 0.19.3 bổ sung DT_NEEDED và đóng gói [libc++](android/app/src/main/assets/licenses/libcxx.txt) từ NDK r27c (arm64-v8a).
