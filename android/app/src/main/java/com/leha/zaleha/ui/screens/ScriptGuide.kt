@file:OptIn(ExperimentalMaterial3Api::class)

package com.leha.zaleha.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

private data class Example(val title: String, val code: String)

private val EXAMPLES = listOf(
    Example(
        "1. Trả lời khi có từ khoá",
        """if has_any(msg.text, ["giá", "bao nhiêu", "báo giá"]) {
    reply("Chào " + msg.name + ", em gửi bảng giá ngay ạ!");
}""",
    ),
    Example(
        "2. Ngoài giờ làm việc thì báo bận",
        """let h = hour();
if !msg.group && (h < 8 || h >= 18) {
    reply("Em đang ngoài giờ làm việc (8h–18h), sẽ trả lời sớm ạ.");
}""",
    ),
    Example(
        "3. Thả tim mọi ảnh trong nhóm",
        """if msg.group && msg.kind == "image" {
    react("❤️");
}""",
    ),
    Example(
        "4. Thấy số điện thoại thì chuyển về nhóm lưu",
        """let p = find_phone(msg.text);
if p != "" {
    send("g_MÃ_NHÓM", msg.name + " (" + msg.title + "): " + p);
}""",
    ),
    Example(
        "5. Cảnh báo link lạ trong nhóm",
        """if msg.group && has_link(msg.text) && !has(msg.text, "zalo.me") {
    reply("⚠️ Cẩn thận link lạ, đừng nhập mật khẩu/OTP nhé!");
}""",
    ),
    Example(
        "6. Cuối tuần tự báo vắng (chỉ 1-1)",
        """let d = weekday();   // 0 = Chủ nhật, 6 = Thứ 7
if !msg.group && (d == 0 || d == 6) {
    reply("Cuối tuần em nghỉ, thứ 2 em phản hồi ạ. Hôm nay: " + today());
}""",
    ),
)

@Composable
private fun Code(t: String) {
    Text(
        t,
        Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).background(MaterialTheme.colorScheme.surfaceVariant).padding(10.dp),
        style = MaterialTheme.typography.bodySmall.copy(fontFamily = FontFamily.Monospace, fontSize = 13.sp, lineHeight = 18.sp),
    )
}

@Composable
private fun H(t: String) = Text(t, fontWeight = FontWeight.Bold, style = MaterialTheme.typography.titleSmall, modifier = Modifier.padding(top = 8.dp))

@Composable
private fun P(t: String) = Text(t, style = MaterialTheme.typography.bodyMedium)

/** Full how-to for writing extension scripts. [onUse] (editor only) copies an example into the editor. */
@Composable
fun ScriptGuideSheet(onDismiss: () -> Unit, onUse: ((String) -> Unit)? = null) {
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Column(
            Modifier.fillMaxWidth().fillMaxHeight(0.92f).verticalScroll(rememberScrollState()).padding(horizontal = 20.dp).padding(bottom = 32.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text("Hướng dẫn viết script", style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.Bold)
            P("Mỗi tiện ích là một đoạn script (ngôn ngữ Rhai, giống JavaScript rút gọn). Script chạy tự động mỗi khi có tin nhắn MỚI do người khác gửi tới tài khoản này. Script không gửi gì cả nếu không gọi reply/send/react.")

            H("Bước làm")
            P("1. Bấm \"Thêm tiện ích\" → chọn một mẫu gần giống nhất (hoặc \"Script trống\").\n" +
                "2. Sửa script, chọn phạm vi: Tất cả / Chỉ 1-1 / Chỉ nhóm.\n" +
                "3. Gõ một tin thử ở phần \"Chạy thử\" → xem \"Sẽ làm: …\". Chạy thử KHÔNG gửi thật.\n" +
                "4. Bật công tắc và Lưu. Xem kết quả thật ở tab \"Nhật ký chạy\".")

            H("Thông tin tin nhắn: msg")
            Code(
                "msg.text   nội dung chữ\n" +
                    "msg.name   tên người gửi\n" +
                    "msg.sender mã người gửi\n" +
                    "msg.conv   mã hội thoại (u_… = 1-1, g_… = nhóm)\n" +
                    "msg.title  tên hội thoại/nhóm\n" +
                    "msg.group  true nếu là nhóm\n" +
                    "msg.kind   text, image, video, file, voice, sticker, poll\n" +
                    "msg.ts     thời điểm (mili giây)",
            )

            H("Hành động")
            Code(
                "reply(\"…\")            trả lời vào hội thoại đó\n" +
                    "send(\"g_…\", \"…\")      gửi sang hội thoại khác\n" +
                    "react(\"❤️\")           thả cảm xúc vào tin vừa đến\n" +
                    "log(\"…\")              chỉ ghi vào Nhật ký chạy",
            )
            P("Định dạng được trong tin gửi: *đậm*, _nghiêng_, {red:chữ đỏ}, {big:chữ to}.")

            H("Hàm hỗ trợ")
            Code(
                "has(msg.text, \"giá\")        có chứa từ (không phân biệt dấu/hoa)\n" +
                    "has_any(msg.text, [\"a\",\"b\"]) chứa 1 trong các từ\n" +
                    "norm(t)          bỏ dấu + chữ thường\n" +
                    "find_phone(t)    SĐT đầu tiên trong tin (\"\" nếu không có)\n" +
                    "has_link(t)      true nếu có đường link\n" +
                    "hour() minute()  giờ, phút hiện tại\n" +
                    "weekday()        0 = CN, 1 = T2 … 6 = T7\n" +
                    "today()          ngày hôm nay DD/MM/YYYY\n" +
                    "now_ms()         thời điểm hiện tại (mili giây)",
            )

            H("Cú pháp cơ bản")
            Code(
                "let x = 5;                   // biến\n" +
                    "if a && b { … } else { … }   // và\n" +
                    "if a || b { … }              // hoặc, !a = phủ định\n" +
                    "\"Chào \" + msg.name           // nối chuỗi\n" +
                    "// dòng chú thích, mỗi lệnh kết thúc bằng ;",
            )

            H("Lấy mã hội thoại để dùng send()")
            P("Ở màn Tiện ích bấm biểu tượng # trên cùng → tìm tên nhóm/người → bấm để sao chép mã (ví dụ g_123456789) → dán vào send(\"g_123456789\", \"…\").")

            H("Giới hạn an toàn (chống bị Zalo khoá)")
            P("• Mỗi tin chỉ làm tối đa 5 hành động.\n" +
                "• Mỗi hội thoại chỉ nhận 1 tin tự động / 20 giây từ cùng một tiện ích.\n" +
                "• Chỉ chạy với tin mới (dưới 10 phút), không chạy với tin cũ khi đồng bộ, không chạy với tin chính bạn gửi.\n" +
                "• Script chạy quá lâu sẽ bị dừng và ghi lỗi vào Nhật ký chạy.")

            H("Ví dụ")
            EXAMPLES.forEach { ex ->
                Row(verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
                    Text(ex.title, Modifier.weight(1f), fontWeight = FontWeight.SemiBold)
                    if (onUse != null) TextButton(onClick = { onUse(ex.code); onDismiss() }) { Text("Dùng mẫu này") }
                }
                Code(ex.code)
            }

            H("Lỗi hay gặp")
            P("• Thiếu dấu ; hoặc } → \"Chạy thử\" báo lỗi kèm số dòng.\n" +
                "• Chuỗi phải nằm trong ngoặc kép \"…\".\n" +
                "• send() báo \"không có hội thoại\" → mã sai, hãy sao chép lại mã bằng nút #.")
        }
    }
}
