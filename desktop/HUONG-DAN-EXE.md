# ZaLEHA Desktop — Hướng dẫn dùng trên Windows

**ZaLEHA Desktop · by Le Ha** — nhắn tin Zalo trên máy tính, đồng bộ realtime
với điện thoại ZaLEHA. Điện thoại giữ phiên đăng nhập Zalo, máy tính chỉ
"soi gương" qua mạng Wi-Fi nhà/văn phòng, nên **không bị đá phiên** như khi
đăng nhập Zalo Web/PC cùng lúc.

## 1. Chuẩn bị

- Điện thoại đã cài **ZaLEHA 2.18.0** trở lên, đã đăng nhập tài khoản Zalo.
- Máy tính Windows 10/11 (64-bit).
- **Điện thoại và máy tính cùng một mạng Wi-Fi/LAN** (cùng router). Không
  dùng được qua Internet/4G.

## 2. Mở ZaLEHA Desktop

1. Giải nén `ZaLEHA-Desktop-win32-x64.zip` vào một thư mục (ví dụ
   `C:\ZaLEHA-Desktop` hoặc Desktop). **Giữ nguyên cả thư mục** — file
   `ZaLEHA-Desktop.exe` cần các file DLL và thư mục `resources` nằm cạnh nó,
   chép riêng file .exe đi nơi khác sẽ không chạy.
2. Chạy `ZaLEHA-Desktop.exe`. Nếu Windows SmartScreen hiện cảnh báo
   "Windows protected your PC" (vì file chưa ký số), bấm **More info →
   Run anyway**.
3. Nếu Windows Firewall hỏi quyền mạng cho ZaLEHA Desktop, chọn
   **Allow access** (mạng Private). Đây là kết nối tới điện thoại trong
   mạng nội bộ.

## 3. Ghép nối lần đầu

1. Trên điện thoại: mở **ZaLEHA → Cài đặt → Đồng bộ với máy tính**.
2. Bật công tắc **Bật đồng bộ máy tính**, bấm **Tạo mã ghép nối**.
   Màn hình hiện **địa chỉ IP** (ví dụ `192.168.1.5:20118`) và **mã 6 số**.
3. Trên máy tính: nhập địa chỉ IP và mã 6 số đó, đặt tên máy tính (nếu muốn),
   bấm **Ghép nối**. Mã chỉ dùng một lần và hết hạn sau 5 phút; nhập sai
   5 lần mã sẽ bị huỷ, tạo mã mới trên điện thoại.
4. Danh sách hội thoại hiện ra. Chọn hội thoại để đọc và gửi tin
   (Enter để gửi, Shift+Enter xuống dòng). Tin mới đến realtime.

Từ lần sau, mở ZaLEHA Desktop là **tự kết nối lại** với điện thoại đã ghép
nối (miễn là điện thoại cùng Wi-Fi và công tắc đồng bộ đang bật). Nếu IP
của điện thoại thay đổi (router cấp IP khác), app sẽ báo mất kết nối —
ghép nối lại bằng mã mới, hoặc đặt IP tĩnh/DHCP reservation cho điện thoại
trên router để khỏi phải ghép lại.

## 4. Nhiều tài khoản

Cột biểu tượng bên trái là các tài khoản Zalo trên điện thoại, kèm số tin
chưa đọc. Bấm để chuyển tài khoản. Tài khoản đang **khoá bằng PIN** trên
điện thoại sẽ không hiện nội dung trên máy tính cho tới khi mở khoá trên
điện thoại. **Hội thoại ẩn** không bao giờ hiện trên máy tính.

## 5. Ngắt kết nối/thu hồi

- Trên điện thoại: **Cài đặt → Đồng bộ với máy tính** → danh sách máy tính
  đã ghép nối → **Thu hồi** (ngắt ngay lập tức), hoặc tắt công tắc để ngắt
  toàn bộ.
- Trên máy tính: nút bánh răng góc trái dưới → **Ngắt ghép nối/đổi
  điện thoại**.

## 6. Bảo mật

- Máy chủ đồng bộ chỉ nghe trong mạng nội bộ (LAN), tắt mặc định, chỉ bật
  khi bạn bật công tắc trên điện thoại.
- Mỗi máy tính có một khoá riêng (token) cấp lúc ghép nối; điện thoại chỉ
  lưu bản băm của khoá. Thu hồi là khoá mất hiệu lực ngay.
- Số điện thoại của tài khoản không gửi sang máy tính.
- Chỉ ghép nối trên mạng Wi-Fi tin cậy. Người cùng mạng Wi-Fi mà không có
  mã ghép nối/khoá thì không đọc được tin nhắn, nhưng lưu lượng trong LAN
  không mã hoá TLS — tránh dùng Wi-Fi công cộng.

## 7. Khi không kết nối được

| Hiện tượng | Cách xử lý |
|---|---|
| "Không kết nối được tới điện thoại" | Kiểm tra cùng Wi-Fi chưa; công tắc "Đồng bộ với máy tính" trên điện thoại đang bật chưa; nhập đúng IP hiện trên điện thoại chưa. |
| Đang kết nối mãi/mất kết nối | Điện thoại đổi IP hoặc rời Wi-Fi. Mở lại màn hình Đồng bộ trên điện thoại xem IP mới, ghép nối lại nếu IP đã đổi. |
| Windows Firewall chặn | Windows Security → Firewall → Allow an app → cho phép ZaLEHA Desktop ở mạng Private. |
| Router cách ly thiết bị (AP/client isolation) | Tắt "AP Isolation/Client Isolation" trên router, hoặc nối máy tính bằng dây LAN cùng router. |
| Điện thoại tắt màn hình lâu bị ngắt | Tắt tối ưu pin cho ZaLEHA (Cài đặt pin → Không hạn chế) và giữ công tắc đồng bộ bật; ZaLEHA chạy nền giữ kết nối. |
| Mã ghép nối báo sai/hết hạn | Mã hết hạn sau 5 phút hoặc sai 5 lần. Bấm "Tạo mã mới" trên điện thoại. |

## 8. Giới hạn bản 1.0.0

- Gửi được tin chữ; xem ảnh (bấm để phóng to), nhãn dán, thẻ link, bình
  chọn, phản ứng. Video/tin thoại hiện thẻ xem/nghe trên điện thoại.
- Chưa gửi được ảnh/tệp từ máy tính, chưa gọi thoại/video, chưa trả lời
  trích dẫn (reply) từ máy tính.
- Máy tính phải cùng mạng với điện thoại; điện thoại cần bật đồng bộ và
  có mạng để nhận tin Zalo.

---
ZaLEHA Desktop 1.0.0 · by Le Ha
