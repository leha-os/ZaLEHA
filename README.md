# ZaLEHA – client chat nhiều tài khoản cho Android

Package `com.leha.zaleha` · minSdk 26 · targetSdk 34 · arm64-v8a
Lõi Rust 100% logic (JNI) · Giao diện Kotlin + Jetpack Compose (chỉ hiển thị + gọi FFI)

## Cài nhanh
`ZaLEHA-2.2.0.apk` → chép vào điện thoại → cài (cho phép "Cài ứng dụng không rõ nguồn").

## Cấu trúc
```
core/                      Rust (cdylib libzaleha_core.so)
  src/account_manager.rs   thêm/xoá/chuyển/liệt kê tài khoản, giới hạn 5 (tối đa 10)
  src/session.rs           mỗi tài khoản: 1 kết nối, 1 hàng đợi đồng bộ (outbox), 1 CSDL
  src/storage/             master.db (danh sách acc + cài đặt chung), db_{account_id}.db (SQLCipher, khoá riêng)
  src/protocol/            TÁCH RIÊNG giao thức: mod.rs (trait), zalo/ (Zalo thật), demo.rs (mô phỏng)
  src/crm/                 CRM, tách module:
    mod.rs                 lịch gửi (một lần/ngày/tuần/tháng/năm/sinh nhật), hàng đợi có giới hạn tốc độ
    people.rs              danh sách khách: nhập Excel/CSV, nhập tay, khớp SĐT với Zalo
    birthday.rs            chúc sinh nhật: nhắc trước, duyệt, gửi đúng giờ, chống gửi trùng
    relay.rs               trực nick: chuyển tin đến về nhóm chung, chỉ chào mẫu đã duyệt
    report.rs              báo cáo mọi tin tự động (thông báo + nhóm chỉ định)
    store.rs               bảng CSDL CRM
  src/protocol/zalo/mod.rs đồng bộ (danh bạ → nhóm → tin nhóm), trạng thái + nhật ký đồng bộ
  src/text/                định dạng tin nhắn, chuẩn hoá tiếng Việt không dấu (FTS5)
  src/media.rs             nén ảnh (JPEG 1920px + thumbnail 360px), lưu mã hoá AES-256-GCM
  src/api.rs, lib.rs       bộ điều phối JSON + 4 hàm JNI
  tests/smoke.rs           test 2 tài khoản: cô lập dữ liệu, tìm kiếm, chuyển tiếp A→B, 100k tin
android/                   Kotlin/Compose (UI only)
  security/KeyVault.kt     khoá CSDL ngẫu nhiên 256-bit, bọc bằng khoá AES trong Android Keystore
build_rust.sh              build Rust cho arm64 rồi chép .so vào app
```

## Build
Yêu cầu: Android SDK 34 + NDK 26, JDK 17+, Rust + `rustup target add aarch64-linux-android`.
```
cd android
./gradlew assembleRelease            # tự chạy build_rust.sh trước
./gradlew assembleRelease -PskipRust=true   # dùng .so có sẵn trong jniLibs
```
Test lõi trên máy tính: `cd core && cargo test --release`

Ký APK: `android/keystore/` + `android/keystore.properties`. **Giữ kỹ file khoá này**: các bản cập nhật OTA phải ký cùng khoá. Không đưa lên repo công khai.

## Bản 2.15.0
- Sửa tin ảnh/video kèm chữ mất phần chữ (caption đọc đủ description/desc/title + hiển thị dưới ảnh như Zalo gốc).
- Ảnh cũ hiện icon tải lại: giữ nhiều URL dự phòng, thử lần lượt, kiểm tra bytes ảnh thật, xoá cache hỏng (kể cả biến thể JPEG-XL không đọc được) rồi tải lại.
- Thiệp sinh nhật/nhắc hẹn (ecard) hiện thành thẻ ảnh + tiêu đề + mô tả như Zalo gốc, không còn in link png; tin thiệp cũ cũng render lại thành thẻ.
- Lỗi đồng bộ getLoginInfo: tự thử lại 3 lần, getServerInfo lỗi không huỷ phiên, thông báo lỗi rút gọn tiếng Việt, không lộ zcid/params vào log, gộp dòng trùng.
- Thiếu tin giữa 2 bên: lấp khoảng trống khi mở nhóm (tải trang mới nhất, lùi tới khi giao với lịch sử đã có, tối đa 6 trang), lịch sử realtime lùi tối đa 60 trang thay vì 15.
- Quét thành viên nhóm đa nguồn hợp lệ: hồ sơ Zalo + danh bạ + CRM + số thành viên tự gửi trong nhóm, Excel thêm cột Nguồn SĐT. Số đã ẩn và chưa từng chia sẻ ở đâu thì Zalo không trả — không lách quyền riêng tư.
- Gọi thoại/video: nút gọi trong ZaLEHA chuyển 1 chạm sang Zalo chính thức (giao thức gọi của Zalo không công khai, app bên thứ ba không nối vào cuộc gọi Zalo thật được).
- Pro 1 My Documents Pro: kho WebDAV riêng, mã hoá AES-256 trước khi tải, chia phần 8MB (file >1GB), tải dở tự nối tiếp, manifest kiểm tra SHA-256. Google Drive cần OAuth riêng, chưa có.
- Pro 4 Drip: chuỗi chăm sóc nhiều bước theo giờ, khách trả lời tự dừng, ghi danh theo hội thoại.
- Pro 5 Quản trị nhóm: thống kê ai im lặng 30 ngày, xuất Excel bình chọn/RSVP, chống spam link, cấu hình chào thành viên mới.
- Pro 6: OCR trích chữ trong ảnh, dịch 1 chạm, tóm tắt tin thoại (nhấn giữ tin). Nén video/quét tài liệu tự cắt chưa có trong bản này.
- Pro 9: webhook theo từ khoá (Sheets/Telegram/n8n), script dùng webhook(url,json), xuất nhắc việc .ics nhập lịch điện thoại.
- Pro 10: quét trùng khách giữa các nick theo SĐT/mã Zalo, gộp ghi chú/thẻ/giai đoạn.
- Pro 11: khoá riêng từng hội thoại bằng PIN, nhật ký kiểm toán tự động hoá.
- Màn mới: Cài đặt → Công cụ Pro 2.15.

## Bản 2.14.0

- **Đồng bộ + tắt chuông**: trạng thái tắt chuông/pin đồng bộ lại mỗi khi kết nối và định kỳ 5 phút; tắt chuông ở Zalo (kể cả chat 1-1 chưa có trên máy) thì ZaLEHA không chuông lại. Banner "đang dùng máy khác" không còn kẹt sau khi nối lại; lỗi một phần khi đồng bộ không còn treo banner đỏ.
- **Zoom ảnh/video/avatar**: chụm 2 ngón, kéo khi đã zoom, chạm đúp 1x/2.5x; vuốt trang khoá khi đang zoom.
- **Cảm xúc**: bấm vào người thả cảm xúc để mở hồ sơ của họ.
- **Tab tuỳ chỉnh**: ngoài Ưu tiên/Khác, thêm tối đa 12 tab riêng (nút +), nhấn giữ tab để đổi tên/xoá, chuyển hội thoại sang bất kỳ tab nào.
- **My Documents**: kho file của chính bạn ngay đầu tab Tin nhắn; giữ tin bất kỳ → "Lưu vào My Documents". File lưu trên Zalo của bạn, tối đa 1GB/file — không phải lưu vĩnh viễn/vô hạn, file quan trọng hãy sao lưu thêm. Dọn cache không xoá My Documents; AI/script không xử lý kho này.
- **Ảnh nét + Original**: avatar lấy bản lớn (tối đa 1080), ảnh nhận ưu tiên bản HD, thumbnail nét hơn; nút + có công tắc "Ảnh: Original/HD" (Original = gửi bản gốc như Zalo, mặc định).
- **Voice thành chữ**: tin thoại đến có nút "Chuyển thành chữ" (Gemini, khoá của bạn, có lưu đệm); nút + → "Đọc thành chữ" để nói tiếng Việt thành văn bản trong khung soạn.
- **Nhắc hẹn/sinh nhật**: nhắc hẹn Zalo giờ kèm báo thức đúng giờ trên máy ZaLEHA; sinh nhật được báo mỗi sáng 07:00 kể cả khi chưa bật tự chúc; sửa lỗi batch sinh nhật trống khoá cả ngày.
- **Tin thu hồi**: chỉ hiện tại đúng vị trí, nhãn xám nhỏ, bỏ banner đỏ đầu cuộc trò chuyện. Bỏ mục "Xoá với mọi người" khỏi menu tin nhắn.
- **Chọn văn bản**: giữ tin → "Chọn văn bản", bôi chọn từng đoạn như trình duyệt.
- **Excel thành viên nhóm**: thêm ngày sinh + link avatar, sắp Trưởng/Phó/tên, ghi "Ẩn số" và đếm rõ bao nhiêu người hiện số. Số đã ẩn thì Zalo không trả — ZaLEHA không lấy số đã ẩn.
- **Tin mã hoá đầu cuối**: giữ nguyên nội dung gốc trong máy (không còn bị thay mất), chỉ hiện ghi chú 🔒 khi hiển thị. Nội dung E2EE thật vẫn chỉ đọc được trên máy đã bật mã hoá — đó là giới hạn của mã hoá đầu cuối, không sửa thành tin thường được.

## Bản 2.13.1

- **Gửi hàng loạt soạn như chat thường (WYSIWYG)**: đậm, *nghiêng*, gạch chân, gạch ngang, màu, cỡ chữ, gạch đầu dòng, đánh số hiện trực tiếp, không còn mã định dạng. Bấm kiểu trước rồi gõ là chữ gõ tiếp theo có kiểu đó; bôi đen rồi bấm để áp cho đoạn có sẵn. Biến {ten}, {tuoi}… vẫn dùng được, định dạng tự dịch theo tên thật.
- **Tin mã hoá đầu cuối**: tin Zalo E2EE không giải mã được ngoài máy đã bật mã hoá; giờ hiện ghi chú 🔒 thay vì chuỗi ký tự lạ (cả xem trước hội thoại).
- **Cảm xúc**: huy hiệu hiện tối đa 3 emoji + tổng số; chạm để xem ai thả gì (lọc theo emoji). Khi đồng bộ, tự xin lại cảm xúc cũ.
- **Ảnh tải nhanh hơn**: không tải trùng, có thời gian chờ, thumbnail lấy thẳng ảnh không qua bước dò, giới hạn số luồng giải mã, vòng xoay chờ, tự thử lại và nút tải lại khi lỗi.

## Bản 2.13.0

- **AI chuyển sang Google Gemini** (khoá lấy ở aistudio.google.com; chọn model hoặc tải danh sách model). Cài đặt → AI & tự động.
- **Tự gắn nhãn khách** (hỏi giá, chốt đơn, khiếu nại… — tự sửa danh sách nhãn và mô tả), **tóm tắt nhóm dài** (＋ → Tóm tắt; chỉnh số tin, số dòng, cách tóm tắt).
- **Đọc ảnh chuyển khoản**: số tiền, ngân hàng, nội dung, mã GD → ghi chú khách + nhãn; kích hoạt theo từ khoá tự đặt hoặc mọi ảnh; quy tắc nội dung → nhãn. Đọc tay: giữ ảnh → "Đọc chuyển khoản".
- **Mẫu trả lời nhanh có biến** {ten} {gio} {ngay} {chao} {stk}… gõ "/" để chọn; tự đặt ký tự gọi và biến riêng.
- **Nhắc việc từ tin nhắn**: "mai gọi lại", "thứ 6 15h giao hàng" → tự đặt nhắc + thông báo (từ khoá, giờ sáng/trưa/chiều/tối, nhắc sớm, AI hỗ trợ).
- **Gửi hàng loạt** mới: nhiều tin liên tiếp, chữ đậm/nghiêng/màu/to nhỏ, kiểu chữ Unicode, nhiều ảnh/tệp cho từng tin; gửi tới bạn bè, nhóm, nhãn CRM hoặc tất cả bạn bè; gửi ngay, hẹn 1 lần, hằng ngày/tuần/tháng. Mẫu CRM cũng tách nhiều tin bằng dòng `---`.
- **Phễu khách hàng** (Mới → Đã trả lời → Quan tâm → Đang theo dõi → Chốt đơn/Từ chối), **thành viên nhóm & xuất Excel**, **kết bạn hàng loạt** từ danh sách SĐT hoặc thành viên nhóm (giãn cách, dừng được).
- **Dùng nhiều máy cùng lúc**: khi máy khác (ZaLEHA/Zalo Web) đang giữ kết nối realtime, máy này không bị đăng xuất, vẫn gửi tin được và tự lấy lại kết nối khi bạn mở app (hết cảnh 2 máy đá nhau liên tục).
- Đồng bộ mượt hơn: hiện **% tiến độ** khi lấy tin từ điện thoại, không còn báo "đồng bộ" liên tục.
- Tiện ích & script: thêm 12 mẫu (báo bận, chào 1 lần/ngày, bảng trả lời theo sản phẩm, gửi STK, chuyển khiếu nại, chống spam, nghỉ Tết…), hàm mới `once()` `count()` `day()` `month()`; bảng chọn mẫu mở toàn màn hình.
- Riêng tư: "Che màn hình khi rời app".

## Bản 2.12.0

- **Trợ lý AI trả lời khách** (Cài đặt › Trò chuyện): tự trả lời tin mới theo thông tin cửa hàng bạn nhập, chỉ trong giờ đã đặt, nghỉ giữa các lần trả lời mỗi chat, giới hạn số tin/ngày, tự dừng nếu bạn đã trả lời; câu khó để bạn tự trả lời. Nút ✨ trong ô soạn tin soạn sẵn câu gợi ý. Cần khoá API AI riêng (tính phí theo lượng dùng); khoá được mã hoá trong máy.
- **Gửi nhiều nhóm**: soạn 1 tin, "Chọn tất cả nhóm", gửi ngay (giãn cách chống khoá nick) hoặc hẹn giờ DD/MM/YYYY HH:mm.
- **Hộp chung** (tab dưới): tin chưa đọc của mọi tài khoản trong 1 danh sách.
- **Ghi chú & nhãn khách** ngay trong khung chat (thanh nhãn dưới tiêu đề, mục "Ghi chú khách" ở nút +).
- **Khách chưa được trả lời** quá 24/48/72 giờ, mọi tài khoản.
- Tìm kiếm từ màn chính mặc định tìm trên tất cả tài khoản.
- Cài đặt mới: Trò chuyện (Quyền riêng tư, Ẩn thông tin avatar/tên/tin gần nhất, Tin nhắn thu hồi), Ứng dụng › Giao diện (bật/tắt tab dưới).
- Sửa: "Đang hoạt động (0)" — đọc danh sách online chắc hơn, dự phòng bằng "truy cập gần nhất"; chat hiện dãy số thay vì tên; ngày giờ trong danh sách chat không thẳng hàng.

## Bản 2.11.0

- **@Tag tên trong nhóm**: gõ "@" hiện danh sách thành viên (tìm không dấu, có @All). Tên được tag hiện chữ xanh, bấm vào mở trang cá nhân người đó; tin nhận về (kể cả đồng bộ từ điện thoại) cũng hiện tag xanh.
- **Đồng bộ từ điện thoại ít hỏi lại**: gom tất cả hội thoại vào 1 yêu cầu (trước chia 30 hội thoại/lần nên điện thoại hỏi "Đồng ý" liên tục); chỉ chia nhỏ khi Zalo từ chối; giảm số lần gửi lại.
- **Ảnh không hiện/"Tin nhắn chưa hỗ trợ"**: đọc thêm các tên đường dẫn ảnh/video/file của dữ liệu điện thoại; thêm vị trí, danh thiếp, giao việc, thiệp, tin tương tác… Tin cũ bị lỗi tự sửa khi đồng bộ lại.
- **Người lạ không tên**: tự tra tên và avatar khi mở chat.
- **Online**: chấm xanh dựa trên cả danh sách online lẫn "truy cập < 3 phút".
- **Giao diện gọn toàn app**: chữ và khoảng cách mặc định nhỏ hơn, giãn dòng chặt hơn; Cài đặt → Giao diện có "Cỡ chữ toàn app" và "Độ gọn giao diện". Sửa lỗi các tuỳ chọn chữ khung chat, giờ ban đêm không được lưu sau khi mở lại app.
- **Cảm xúc** nằm gọn ở góc tin nhắn.
- **CRM**: bỏ các nhóm cài sẵn; tự tạo/xoá nhóm; bộ lọc ẩn sau nút lọc; ẩn thống kê khi chưa có khách.

## Bản 2.10.0

- **Ai đang online**: chấm xanh trên avatar ở Danh bạ, danh sách tin nhắn, header chat và thành viên nhóm. Danh bạ có bộ lọc "Đang hoạt động (N)". Dòng phụ hiện "Đang hoạt động", "Truy cập 5 phút trước" hoặc "Ẩn trạng thái truy cập".
- **Khung chat gọn hơn** (mặc định kiểu Gọn): giờ gửi chỉ hiện ở tin cuối của mỗi lượt, sticker và emoji nhỏ lại, thẻ cuộc gọi 1 dòng, avatar và tiêu đề ngày nhỏ hơn, danh sách hội thoại dày hơn.
- **Gom ảnh tốt hơn**: ảnh liên tiếp cùng người gửi trong 10 phút gom thành 1 lưới (kể cả ảnh có thả cảm xúc hoặc đồng bộ từ điện thoại).
- **Xem video ngay trong app**: phát trực tiếp từ máy chủ Zalo (không ghi file rõ ra máy), có tải video về Thư viện và mở bằng app khác.
- **Đồng bộ từ điện thoại** mặc định lấy "Tất cả" tin (trước là 3 tháng), kể cả lần tự đồng bộ sau khi đăng nhập.

## Bản 2.9.0

- **Khung soạn tin kiểu Zalo PC**: thanh định dạng B, I, U, S, màu chữ (A), cỡ chữ (Nhỏ/Bình thường/Lớn), Hoàn tác/Khôi phục hoàn tác, nút "…" (Bỏ tất cả định dạng, Gạch đầu dòng, Đánh số, Kiểu chữ Unicode) và nút mở rộng khung soạn.
- **Bảng STICKER/EMOJI**: nút mặt cười trong ô soạn. Gần 1.000 emoji chia 9 nhóm, có mục "Gần đây" và nút xoá ký tự; tab Sticker có ô tìm, từ khoá nhanh và sticker vừa gửi.
- **Nhiều ảnh gọn trong 1 khung**: các ảnh gửi liên tiếp (cùng người, cách nhau ≤ 2 phút) hiện thành lưới như Zalo, quá 9 ảnh hiện "+N". Trình xem ảnh vuốt qua lại được, có nút "Tải tất cả".
- **Tải tất cả ảnh của hội thoại**: Tuỳ chọn hội thoại → Ảnh/Video → "Tải tất cả ảnh về máy" (lưu vào Pictures/ZaLEHA, có tiến độ và nút Dừng).
- **Trạng thái truy cập**: "Vừa truy cập", "Truy cập 5 phút trước", "3 giờ trước" hoặc ngày DD/MM/YYYY trên header chat 1-1, hồ sơ, danh sách thành viên nhóm và Danh bạ. Người tắt trạng thái hoạt động sẽ không hiện.
- **Xem và tải ảnh đại diện cỡ lớn**: bấm avatar trong hồ sơ hoặc Danh bạ.
- **Cỡ chữ và độ thưa khung chat**: Cài đặt → Giao diện → "Chữ trong khung chat" (thanh cỡ chữ, kiểu Gọn/Vừa/Thoáng).
- **Chế độ ngày/đêm**: công tắc nhanh trong Cài đặt; Giao diện có Theo máy/Ngày/Đêm/Tự động theo giờ.
- **Đăng nhập bằng SĐT & mật khẩu**: dùng trang đăng nhập chính thức của Zalo (chỉ để đăng nhập; ZaLEHA không lưu mật khẩu, xoá dữ liệu trang ngay sau đó).
- **Phiên bị Zalo huỷ** (thường do mở Zalo Web/PC cùng tài khoản): băng "Cần đăng nhập lại" có nút Đăng nhập lại, tin trên máy giữ nguyên; sau khi đăng nhập tự đồng bộ tin cũ từ điện thoại.
- **Xoá không để lại dấu vết**: trong nhóm, trưởng/phó nhóm "Xoá với mọi người" là tin biến mất hẳn. "Thu hồi & xoá sạch phía tôi" xoá cả bản lưu thu hồi và cập nhật dòng xem trước. Zalo luôn hiện "đã thu hồi" phía người nhận khi thu hồi.

## Bản 2.8.0

- **Đồng bộ từ điện thoại lưu được tin**: API giải mã mã "noised" (`/api/gid/decrypt`) trả `{data:{mã:id}}`, lồng thêm một lớp `data` — bản trước đọc sai lớp nên nhận 146.498 tin mà lưu 0. Nay đọc đúng (kèm dạng mảng/số), thử lại mỗi lượt 3 lần, báo "Giải mã ID: x/y" trong nhật ký đồng bộ. Ghi tin hàng loạt trong 1 giao dịch (nhanh hơn nhiều trên điện thoại).
- **Xuất Excel** (Cài đặt → Sao lưu & chuyển máy → Xuất Excel): sheet 1. Danh bạ, 2. Nhóm, 3. Thành viên nhóm, 4. Khách hàng CRM, 5. Tin nhắn (tuỳ chọn). Font Arial, tiêu đề, ngày xuất DD/MM/YYYY, header #BBDEFB, viền mảnh. Nhập lại được bằng CRM → Khách hàng → Nhập Excel ở tài khoản Zalo khác.
- **Kết bạn**: nút "Kết bạn" trong trang cá nhân và "Gửi kết bạn" trong hồ sơ khách hàng CRM đã khớp Zalo.
- **Hướng dẫn viết script** (Tiện ích → biểu tượng sách): msg, hành động, hàm, cú pháp, giới hạn, 6 ví dụ "Dùng mẫu này".
- Bỏ tab Nhật ký. Sửa nút "Thêm tiện ích" (nền trong suốt làm lộ bóng đổ thành ô vuông nhạt).

## Bản 2.7.0 – giống Zalo điện thoại hơn: hồ sơ, gọi, sticker, Ưu tiên/Khác, Nhật ký, tiện ích cài sẵn
- **Header hội thoại**: sửa lỗi chữ trắng trên nền trắng (không thấy tên, nút gọi thoại/video, tìm kiếm, menu).
- **Hồ sơ người dùng**: bấm avatar hoặc tên người gửi (cả nhóm lẫn 1-1), bấm avatar trên header hoặc thành viên nhóm sẽ mở hồ sơ. Trong hồ sơ có Nhắn tin, Gọi thoại, Gọi video và Chép SĐT.
- **Số điện thoại và ngày sinh của mọi người**:
  - Bạn bè thiếu số được tự bổ sung từ hồ sơ Zalo.
  - Thành viên nhóm và người lạ được tra khi mở hồ sơ.
  - Người tự ẩn số sẽ không hiện số.
- **Tab Ưu tiên/Khác** như Zalo. Trong danh sách có biểu tượng ghim và tắt chuông. Nhấn giữ một hội thoại để mở các thao tác: Ghim, Tắt thông báo (1 giờ, 4 giờ, đến 8:00, đến khi mở lại), Đánh dấu chưa đọc, Chuyển tab, Ẩn. Các thao tác này đồng bộ với Zalo.
- **Tuỳ chọn hội thoại**: tắt thông báo theo mốc thời gian, ghim đồng bộ Zalo, Nhắc hẹn, Đánh dấu chưa đọc, Chuyển tab, Xem trang cá nhân.
- **Bảng đính kèm như Zalo**: Ảnh/Video, Tài liệu, Vị trí, Nhắc hẹn, Tin nhắn nhanh, Danh thiếp, Bình chọn, Sticker, Vẽ hình, Kiểu chữ.
- **Sticker Zalo thật**:
  - Gõ chữ là hiện gợi ý sticker phía trên khung soạn tin, chạm vào để gửi.
  - Có ô tìm sticker.
  - Sticker nhận về hiện ra ảnh, không còn chữ "Sticker".
- **Ảnh**: tải ảnh/video về máy (album ZaLEHA), chia sẻ, nhấn giữ ảnh để thả cảm xúc.
- **Chữ nghiêng** hiện được cả trên máy dùng font thiếu kiểu nghiêng. Chữ To/Nhỏ nằm trong thanh định dạng (Aa).
- **Thẻ cuộc gọi** có nút GỌI LẠI. Danh bạ có nút gọi thoại/video cho từng người. Các cuộc gọi chuyển sang app Zalo.
- **Thông báo nhóm** hiện tên người gửi, dạng hội thoại, kèm tên tài khoản.
- **Tab Nhật ký**: soạn bài kèm ảnh rồi chuyển sang app Zalo để đăng, hoặc mở Nhật ký trên Zalo. Zalo không mở API Nhật ký cho Zalo Web/PC.
- **Tiện ích & script cài sẵn** (mặc định tắt, gạt là chạy): trả lời ngoài giờ, theo từ khoá, cảm ơn khi khách chuyển khoản, lưu SĐT khách gửi, thả tim người thân hoặc ảnh, báo vắng cuối tuần, xin thông tin chốt đơn, cảnh báo link lạ. Script có thêm hàm `find_phone()` và `has_link()`.
- **Đồng bộ tin cũ từ điện thoại**:
  - Nếu điện thoại đã đồng ý mà im lặng, hoặc realtime rớt giữa chừng, ZaLEHA tự gửi lại yêu cầu (tối đa 4 lần), giống Zalo Web.
  - Lỗi "peer closed connection" thoáng qua không còn hiện băng đỏ.
  - Tin "gần đây" qua realtime được lấy lùi nhiều trang.

## Bản 2.6.0 – gửi ảnh gốc, clip dài, định dạng như Zalo, đổi tên, xoá sạch, quét QR
- **Ảnh gửi nét như gốc**: giữ nguyên tệp ảnh gốc (JPEG/PNG/WebP/GIF), không thu nhỏ, không nén lại. Chỉ ảnh bị xoay theo EXIF hoặc lớn hơn 25MB mới mã hoá lại ở chất lượng 95, giữ nguyên độ phân giải. Ảnh HEIC/RAW được gửi dạng tệp.
- **Tệp/clip tới 1GB**:
  - Lưu mã hoá theo khúc 4MB và tải lên theo luồng, không nạp cả tệp vào RAM.
  - Mỗi khúc tự thử lại 3 lần; thời gian chờ tăng theo dung lượng.
- **Gửi clip đúng kiểu video Zalo**: có ảnh xem trước, thời lượng, kích thước; phát được ngay trên điện thoại người nhận. Nếu Zalo từ chối thì tự gửi dạng tệp.
- **Khung soạn tin WYSIWYG**:
  - Không còn hiện ký hiệu `*`, `{red:…}`; chữ hiện đúng đậm/nghiêng/màu ngay khi gõ.
  - Định dạng: đậm, nghiêng, gạch chân, gạch ngang, chữ to/nhỏ, danh sách chấm, danh sách số.
  - Chỉ 4 màu của Zalo: đỏ, cam, vàng, xanh lá (và màu mặc định).
- **Kiểu chữ Unicode**: 𝐃𝐚̣̂𝐦, 𝑵𝒈𝒉𝒊𝒆̂𝒏𝒈, 𝓥𝓲𝓮̂́𝓽 𝓽𝓪𝔂, 𝔻𝕠𝕦𝕓𝕝𝕖, ⓥⓞⓝⓖ… Giữ dấu tiếng Việt; hiển thị giống nhau trên mọi máy.
- **Đổi tên**:
  - Tên Zalo của tài khoản (giữ tài khoản → Đổi tên Zalo).
  - Tên gợi nhớ của bạn bè và tên nhóm (trong Tuỳ chọn hội thoại).
- **Xoá tin**:
  - "Xoá ở phía tôi" xoá trên mọi máy đăng nhập tài khoản đó.
  - "Thu hồi & xoá sạch phía tôi".
  - Trưởng/phó nhóm có thể "Xoá với mọi người" tin của thành viên, không để lại dấu vết.
- **Quét mã QR** (nút QR trên thanh đầu trang):
  - Chụp ảnh hoặc chọn ảnh chụp màn hình.
  - Số điện thoại hoặc link zalo.me → mở trò chuyện; link nhóm hoặc đường link → mở link.
- **Gọi lại**: giữ tin "📞 Cuộc gọi nhỡ" → Gọi lại (mở Zalo). Tin gửi lỗi: bấm biểu tượng ⚠ hoặc giữ tin → Gửi lại.

## Bản 2.5.0 – sửa nhận tin, ghi âm, đồng bộ; thông tin hội thoại; tiện ích & script
- **Sửa lỗi gốc "Không giải mã được gói tin 521: corrupt deflate stream"**:
  - Zalo gửi sự kiện realtime nén gzip; bản cũ chỉ giải được zlib. Giờ tự nhận gzip/zlib/deflate/không nén.
  - Lỗi này làm hỏng cả: nhận tin 1-1 và nhóm, gửi ghi âm/tệp (treo chờ Zalo xác nhận), và đồng bộ từ điện thoại (không thấy phản hồi ĐỒNG Ý).
- **Xem trước chữ màu ngay khi gõ**: ô soạn tin và ô mẫu tin CRM tô màu/đậm/to/nhỏ ngay trong lúc gõ. Thẻ lồng nhau và thẻ rỗng (`{small:{big:}}`) không còn làm hỏng xem trước.
- **Thông tin hội thoại** (bấm tên hoặc ☰ trong chat, giống khung phải Zalo PC):
  - Tìm tin, tắt thông báo, ghim, gọi.
  - Danh sách thành viên nhóm.
  - Ảnh/Video, File, Link đã gửi.
  - Tin ghim, tin thu hồi, lấy tin cũ từ điện thoại.
  - Ẩn trò chuyện, xoá lịch sử trên máy.
- **Tiện ích & script** (Cài đặt › Tiện ích & script, hoặc từ thông tin hội thoại):
  - Script Rhai chạy với mỗi tin mới đến.
  - Mẫu có sẵn: tự trả lời ngoài giờ, trả lời theo từ khoá, tự thả tim người thân, chuyển tin đơn hàng về nhóm.
  - Có chạy thử, nhật ký chạy và bảng mã hội thoại.
  - An toàn: giới hạn phép tính, tối đa 5 hành động/tin, 1 tin/20 giây mỗi hội thoại, không chạy với tin cũ.
- Tin cuộc gọi (nhỡ/đã gọi) hiện thành "📞 Cuộc gọi … nhỡ/· thời lượng".

## Bản 2.4.0 – tin cũ từ điện thoại, ghi âm, cảm xúc, sao lưu chuyển máy
- **Lấy tin nhắn cũ từ điện thoại** (giống Zalo PC): Cài đặt › Đồng bộ, thẻ trên tab Tin nhắn, hoặc trong hội thoại trống. Chọn 14 ngày/3 tháng/1 năm/Tất cả, rồi bấm ĐỒNG Ý trong Zalo trên điện thoại. Dữ liệu được mã hoá đầu-cuối (libzproto của Zalo chạy trong wasmi), giải mã trên máy rồi lưu vào SQLCipher.
- **Ghi âm**: bấm mic để ghi, bấm nút gửi để gửi (AAC .m4a, định dạng Zalo phát được); thùng rác để huỷ.
- **Nghe tin thoại nhận được**: tải và phát được, có thanh tiến trình. Video và tệp nhận được cũng mở được.
- **Thả cảm xúc**: 6 cảm xúc nhanh và nút "+" mở đủ 56 cảm xúc của Zalo; có "Bỏ cảm xúc".
- **Tin thu hồi ngay trong hội thoại**: thanh "Tin đã thu hồi (N)" mở danh sách nội dung gốc. Bong bóng tin vẫn hiện nội dung kèm nhãn "Đã thu hồi".
- **Sao lưu & chuyển máy** (Cài đặt › Dữ liệu):
  - Chọn thư mục (Drive/thẻ nhớ), đặt mật khẩu, bấm SAO LƯU NGAY hoặc bật tự động mỗi ngày (giữ 7 bản).
  - Tạo tệp `.zlb` mã hoá chứa DB và ảnh/tệp của mọi tài khoản.
  - Máy mới: Khôi phục, tin được gộp, không trùng.
- **Cuộc gọi**: Zalo không công khai giao thức gọi. Nút gọi thoại/video mở ứng dụng Zalo chính thức để gọi.
- Đăng nhập lại cùng tài khoản: giữ nguyên dữ liệu và chỉ làm mới phiên.

## Bản 2.3.0 – tin nhắn, avatar, giao diện kiểu Zalo
- **Tin nhóm**: tải từ dịch vụ cloud của Zalo (theo con trỏ nếu trang mới nhất rỗng), không được thì lấy qua `group/history`. Log đồng bộ ghi "Chẩn đoán tin nhóm: X nhóm có tin, Y trống, Z lỗi" kèm mã lỗi đầu tiên (không ghi nội dung tin).
- **Tin 1-1**: log ghi "Realtime gửi N tin 1-1 gần đây" khi Zalo trả lịch sử qua realtime, và báo nếu không giải mã được gói. Tin mới đến hiện ngay.
- **Tab Tin nhắn** luôn có danh sách: hội thoại có tin (mới nhất trên cùng) và toàn bộ nhóm.
- **Avatar thật** cho bạn bè, nhóm, hội thoại 1-1, tài khoản và đầu trang chat. Ảnh 128px lưu mã hoá bằng khoá media của từng tài khoản, chỉ tải từ CDN của Zalo.
- **Giao diện kiểu Zalo**: thanh xanh #0068FF với ô "Tìm kiếm"; thanh dưới Tin nhắn/Danh bạ/Nhóm/CRM/Cá nhân; danh bạ chia mục A–Z; ô tìm kiếm bo tròn; thanh tiêu đề các màn khác cũng màu xanh.

## Bản 2.2.0 – sửa realtime + menu rõ ràng

### Sửa lỗi "HTTP error: 501 Not Implemented"
- Nguyên nhân: địa chỉ websocket Zalo trả về dạng `wss://host?…` (không có `/`), app gửi dòng lệnh `GET ?…` → máy chủ trả 501.
  Đã kiểm chứng trực tiếp với máy chủ Zalo: `GET ?…` → 501, `GET /?…` → 101 (kết nối được). Đã sửa + có test.
- Thử lần lượt các máy chủ realtime, chờ tăng dần 3 → 120 giây (không còn vòng lặp đăng nhập liên tục).
- Khi realtime lỗi, gửi tin/CRM vẫn chạy (qua HTTP).
- Nhật ký đồng bộ gộp các lỗi lặp lại (không spam), hiện số lần.

### Màn hình chính
- Thanh dưới: **Tin nhắn** (1-1 + nhóm có tin, mới nhất lên đầu) · **Danh bạ** (bạn Zalo, bấm để nhắn 1-1) · **Nhóm** (tất cả nhóm, có tìm kiếm).
- Góc trên: **CRM** (loa) · Tìm kiếm · **Cài đặt** (bánh răng).

### Cài đặt – đủ mục
Tài khoản (danh sách/thêm/chuyển/xoá) · Khoá app (PIN toàn app + vân tay, PIN riêng từng tài khoản) · Ẩn hội thoại · Riêng tư ·
Dọn cache · Lọc bạn ít tương tác · **Nhật ký thu hồi** · Thông báo theo từng tài khoản · Đồng bộ (trạng thái, Đồng bộ lại, nhật ký lỗi) ·
Chạy nền · lối tắt CRM (Khách hàng & nạp Excel, Sinh nhật 30 ngày, Trực nick, Lịch gửi, Mẫu tin, Nhật ký & giới hạn) · Giao diện · Cập nhật.

### Tin thu hồi
- Tin bị thu hồi vẫn xem lại được trong hội thoại (nhãn "Đã thu hồi · bản lưu trên máy").
- **Nhật ký thu hồi**: ai thu hồi, tin gì, gửi lúc nào, thu hồi lúc nào; bấm để mở hội thoại. Khi bật Trực nick, tin thu hồi cũng được báo vào Nhóm chung.
- PIN toàn app chỉ lưu dạng băm PBKDF2 có salt.

## Bản 2.1.0 – sửa đồng bộ + CRM làm việc

### Đồng bộ (sửa lỗi "vào app không thấy gì")
- Ngay sau khi đăng nhập QR: tự tải danh bạ → danh sách nhóm → tin gần đây của 50 nhóm đầu.
- Màn hình chính luôn hiện trạng thái: **Đang đồng bộ…** (kèm bước đang làm)/**Đồng bộ xong X hội thoại**/**Lỗi đồng bộ** + nút **Thử lại** và **Log**.
  Không còn màn hình trống im lặng: khi danh sách rỗng có nút "Đồng bộ lại" và "Xem log".
- Danh sách hội thoại tải 50 mục/lần, cuộn tới cuối tự tải thêm. Nhóm hiện ngay cả khi chưa có tin.
- Mở nhóm: tự tải tin cũ từ máy chủ Zalo (tin nhóm lưu trên cloud), cuộn lên để tải tiếp.
- Websocket: sửa cookie kết nối realtime; mất mạng → báo "Mất kết nối — đang nối lại", có mạng lại → tự nối ngay.
  Kết nối lại sau > 5 phút offline thì đồng bộ lại toàn bộ.
- Nhật ký đồng bộ (200 dòng gần nhất) không chứa nội dung tin nhắn hay token.
- **Giới hạn của Zalo Web**: lịch sử chat **1:1 cũ không lưu trên máy chủ Zalo Web** (Zalo chỉ đồng bộ từ điện thoại qua giao thức riêng
  cần xác nhận trên điện thoại – chưa làm). Với 1:1, app hiện tin mới đến/đi realtime và các tin gần đây Zalo gửi khi kết nối.
  Nhóm thì tải được lịch sử.

### CRM (CRM › 6 tab: Khách hàng · Sinh nhật · Trực nick · Lịch gửi · Mẫu tin · Nhật ký)
**Khách hàng**
- **Nhập Excel** (.xlsx/.xls/.ods) hoặc CSV. Tự nhận cột theo tiêu đề: `Họ tên`, `SĐT`, `Ngày sinh`, `Nhóm`, `Ghi chú`, `Thẻ` (không cần đúng thứ tự,
  không dấu cũng được). Không có tiêu đề thì hiểu theo thứ tự Họ tên, SĐT, Ngày sinh, Nhóm, Ghi chú.
  Ngày sinh nhận ô ngày Excel, số serial hoặc chữ `DD/MM/YYYY`. SĐT `+84…`/`84…`/thiếu số 0 đều chuẩn hoá về `0…`.
  Nhập lại file: cập nhật theo SĐT, không tạo trùng, giữ thẻ cũ.
- **Thêm SĐT** nhập tay từng người.
- **Khớp Zalo tự động**: trước hết so với SĐT bạn bè; còn lại tra SĐT trên Zalo. Kết quả báo riêng danh sách **"Không tìm thấy Zalo"**
  và các dòng lỗi (SĐT sai, ngày sinh không đọc được).
- Mỗi người: Nhóm (CLB Golf/Giải Golf/HR/Sự kiện hoặc tự đặt), thẻ `#vip #golfer #nhanvien #doitac…`, ghi chú, ngày sinh DD/MM/YYYY,
  công tắc **Nhận tin tự động**. Lọc theo nhóm, theo trạng thái khớp Zalo, tìm không dấu/SĐT.

**Sinh nhật**
- Cài 1 lần: mẫu tin (ảnh thiệp + lời chúc có `{ten}` `{tuoi}` `{ngay}`), giờ gửi, nhắc trước X giờ (mặc định 24h).
- Đến giờ nhắc: thông báo **"Ngày mai có 3 người sinh nhật: A, B, C. Đã set sẵn mẫu — bấm Duyệt để gửi"** (bấm thông báo mở thẳng tab Sinh nhật).
- 3 chế độ: **Duyệt rồi gửi** (mặc định – bỏ chọn từng người được), Tự gửi không cần duyệt, Chỉ nhắc rồi gửi tay.
- Danh sách **Sinh nhật 30 ngày tới** với nút **Gửi chúc** từng người.
- Không bao giờ gửi 2 lời chúc cho cùng 1 người trong 1 ngày; cách nhau ≥ 8 giây; tối đa 150 tin/ngày.
- Chưa duyệt sau 6 giờ kể từ giờ gửi → bỏ qua và báo lại.

**Trực nick**
- Mọi tin đến (1:1, tuỳ chọn cả nhóm) được chuyển vào **Nhóm chung** bạn chọn: tên người gửi, giờ, nội dung (gộp tin liên tiếp).
  Bạn đọc ở nhóm, chỉ đạo; trợ lý mở hội thoại gốc trả lời khách.
- **Không tự soạn trả lời.** Chỉ có thể bật gửi **câu chào mẫu đã duyệt** (ngoài giờ làm việc hoặc luôn luôn), mỗi khách tối đa 1 lần/X giờ.
- Hộp **Chưa phản hồi**: ai nhắn mà chưa được trả lời (câu chào tự động không tính là đã trả lời). Bấm để mở hội thoại.

**Lịch gửi**: Một lần/Hằng ngày/Hằng tuần/Hằng tháng/Hằng năm/Sinh nhật; người nhận: tất cả, theo nhóm/thẻ, từng người, nhóm Zalo.
Lỡ giờ quá 6 tiếng → bỏ qua + báo. Chạy nền, tự chạy lại sau khi khởi động máy.

**Báo cáo**: mọi tin tự động (lịch, sinh nhật, câu chào) đều được báo lại – thông báo trên điện thoại và (nếu chọn) tin nhắn vào nhóm báo cáo:
số đã gửi/lỗi kèm tên. Nhật ký ghi ai, lúc nào, mẫu nào, lỗi gì.

### Build lại từ mã nguồn
```
# 1) Rust core (.so arm64)
rustup target add aarch64-linux-android
export ANDROID_HOME=/đường/dẫn/android-sdk        # cần NDK 26.x trong $ANDROID_HOME/ndk
./build_rust.sh
# 2) Test lõi trên máy tính
cd core && cargo test --release
# 3) APK
cd ../android && ./gradlew assembleRelease -PskipRust=true
# APK: android/app/build/outputs/apk/release/app-release.apk
```

## Bản 2.0.0 – kết nối Zalo thật + CRM

### Đăng nhập Zalo thật
- Mặc định app kết nối **Zalo thật** (giao thức Zalo Web: id.zalo.me, wpa.chat.zalo.me, websocket realtime).
- Thêm tài khoản → tab **Mã QR**: app lấy mã QR thật từ Zalo.
  - Quét bằng Zalo trên **điện thoại khác**, hoặc
  - **Cùng điện thoại**: bấm "Lưu mã QR vào Thư viện" → mở Zalo → Quét mã QR → biểu tượng ảnh → chọn ảnh vừa lưu → Xác nhận đăng nhập.
- Mã QR hết hạn sau ~100 giây, bấm "Tạo mã mới".
- Tab **Nhập phiên** (nâng cao): dán JSON `{"imei", "cookies", "userAgent"}` từ trình duyệt đã đăng nhập chat.zalo.me.
- **Không có đăng nhập SĐT + OTP** cho Zalo thật: Zalo không cho ứng dụng bên ngoài làm việc này. OTP chỉ còn ở chế độ Demo.
- Cookie phiên được lưu **chỉ trong CSDL đã mã hoá của từng tài khoản** (SQLCipher, khoá trong Keystore), không ghi log.
- Mỗi tài khoản Zalo đăng nhập trong ZaLEHA được coi là **một phiên Zalo Web**. Mở Zalo Web trên trình duyệt cùng tài khoản có thể đá phiên trong app (app sẽ báo và tự kết nối lại sau 1 phút).

### Chạy với Zalo thật
- Danh bạ bạn bè (kèm ngày sinh), danh sách nhóm, tin nhắn đến/đi realtime, lịch sử gần đây khi kết nối.
- Gửi: chữ có định dạng (đậm, nghiêng, gạch chân, gạch ngang, chữ lớn/nhỏ, màu đỏ/cam/vàng/xanh lá – đúng 4 màu Zalo hỗ trợ), trả lời trích dẫn, ảnh/album, tệp, video, tin thoại.
- Thả cảm xúc, thu hồi, đã nhận/đã xem, đang soạn, bình chọn trong nhóm.
- Ảnh/tệp nhận được tải về khi mở, lưu mã hoá trong bộ nhớ đệm.
- Ghim tin: chỉ lưu trong máy (Zalo Web không mở API ghim).
- Sticker Zalo nhận được hiển thị dạng "[Sticker]".
- Chuyển chế độ (Zalo thật/Demo) ở Cài đặt › Nâng cao & kiểm thử. Chỉ áp dụng cho tài khoản thêm mới.

### CRM & gửi tin tự động (theo từng tài khoản)
Mở bằng biểu tượng loa trên màn hình chính hoặc Cài đặt › CRM.
- **Danh bạ khách hàng**: tìm không dấu, gắn thẻ (#vip, #khach…), ghi chú, ngày sinh (lấy từ Zalo hoặc nhập tay DD/MM/YYYY), tuỳ chọn "Không gửi tin tự động".
- **Mẫu tin**: soạn sẵn với thanh định dạng (B, I, U, S, A+, a-, 4 màu Zalo), biến `{ten}`, `{ten_day_du}`, `{tuoi}`, `{sinh_nhat}`, `{ngay}`, xem trước trực tiếp, đính kèm ảnh (gửi thành album) và tệp/video.
- **Lịch gửi**: Một lần, Hằng ngày, Hằng tuần (chọn thứ), Hằng tháng (chọn ngày), Hằng năm, **Sinh nhật** (mỗi ngày tự gửi cho người có sinh nhật hôm nay).
  Người nhận: tất cả bạn bè/theo thẻ/chọn từng người/chọn nhóm. Bật/tắt, sửa, xoá, "Gửi ngay".
- **Sinh nhật sắp tới** (30 ngày) + nút "Gửi chúc" chọn mẫu.
- **Nhật ký**: đã gửi/lỗi/đang chờ, huỷ hàng đợi.
- **Giới hạn gửi** để giảm nguy cơ Zalo khoá tài khoản: mặc định cách nhau 8 giây, tối đa 150 tin/ngày (chỉnh được).
- Lịch lỡ giờ quá 6 tiếng (vd. máy tắt) sẽ bỏ qua lần đó thay vì gửi muộn; mỗi người chỉ nhận 1 lần cho mỗi lượt lịch.
- **Chạy nền**: dịch vụ nền (thông báo "ZaLEHA đang chạy nền") giữ kết nối và chạy lịch khi đóng app; tự bật lại sau khi khởi động máy.
  Nên bật Cài đặt › **Bỏ tối ưu pin** (một số máy Xiaomi/Oppo/Vivo cần thêm "Tự khởi chạy" trong cài đặt hệ thống).

## Đã có (Phase 1)
- Nhiều tài khoản cùng lúc, chuyển 1 chạm; nhấn giữ avatar: đổi tên hiển thị/tắt thông báo/riêng tư/xoá acc
- Badge chưa đọc + chấm trạng thái online trên từng avatar; tất cả acc đồng bộ song song
- Thêm acc bằng QR (Zalo thật) hoặc SĐT + OTP (chỉ Demo)
- Thông báo ghi rõ "Tài khoản: X", bấm vào mở đúng acc + hội thoại; acc có khoá thì ẩn nội dung
- Xoá 1 acc chỉ xoá thư mục + khoá của acc đó
- Chat 1:1/nhóm; đậm, nghiêng, gạch chân, gạch ngang, code, trích dẫn, màu, link + xem trước link, emoji
- Ảnh/album (tối đa 30), video, tệp, tin thoại (Opus trên Android 10+, AAC trên 8–9), sticker
- Bình chọn (1 hoặc nhiều lựa chọn, kết quả cập nhật realtime), trả lời, chuyển tiếp (cả sang acc khác), thả cảm xúc, ghim
- Tìm kiếm không dấu: trong hội thoại/acc hiện tại/tất cả acc
- Riêng tư theo từng acc: ẩn Đang soạn/Đã nhận/Đã xem, giữ tin bị thu hồi, hội thoại ẩn (PIN/vân tay), khoá acc (PIN/sinh trắc)
- Sáng/Tối/Theo hệ thống (chuyển màu mượt), màu chủ đạo, màu bong bóng, cỡ chữ, bo góc – áp dụng chung mọi acc
- Danh sách ảo hoá, phân trang 50 tin/lần theo keyset, không nạp toàn bộ lịch sử
- Offline-first: lưu vào CSDL trước rồi mới gửi; outbox tự gửi lại mỗi 3 giây; xoá tin là xoá mềm

## Phase 2 đã có
- Dọn bộ nhớ đệm theo acc/theo hội thoại
- Lọc bạn ít tương tác (>30/90 ngày) theo acc
- OTA: kiểm tra manifest → tải APK (kiểm tra SHA-256) → cài

## Chưa có/giới hạn – nói rõ
1. **Chưa thử với tài khoản Zalo thật từ đầu đến cuối.** Môi trường build không có điện thoại và không được dùng tài khoản của bạn.
   Đã kiểm chứng: mã hoá/giải mã tham số và sự kiện khớp 100% với thư viện tham chiếu; tạo mã QR thật từ id.zalo.me thành công;
   đọc được phiên bản API Zalo Web hiện tại (699). Các bước sau khi quét QR (xác nhận, lấy cookie, websocket) theo đúng giao thức
   nhưng **chưa chạy thử thật** – nếu gặp lỗi, gửi lại nội dung thông báo lỗi để sửa.
2. **Đây là client không chính thức.** Zalo không có API công khai cho việc này; dùng client bên ngoài và gửi tin tự động hàng loạt
   **có thể vi phạm điều khoản Zalo và khiến tài khoản bị hạn chế/khoá**. Giao thức có thể đổi bất cứ lúc nào.
   Hãy dùng CRM với tốc độ vừa phải, chỉ gửi cho người đã quen/đồng ý nhận.
3. Gọi thoại/video (WebRTC) chưa làm. Nén video bằng Rust chưa làm (video gửi nguyên bản).
4. Gửi/nhận sticker Zalo gốc chưa hỗ trợ (sticker trong app gửi dưới dạng emoji).
5. Thông báo khi app bị hệ thống dừng hẳn: dịch vụ nền giảm khả năng này nhưng không loại trừ trên mọi hãng điện thoại.
