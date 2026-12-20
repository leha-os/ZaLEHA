package com.leha.zaleha

import android.app.NativeActivity
import android.content.Context
import android.content.Intent
import android.os.Bundle
import java.io.File

fun openCtdo(ctx: Context) {
    android.app.AlertDialog.Builder(ctx)
        .setTitle("CTDOZLite · Thử nghiệm")
        .setMessage("Đăng nhập riêng bằng tài khoản thử. Phiên mới có thể làm mất kết nối trên thiết bị khác. Chọn lại liên hệ trước khi gọi. Chưa hỗ trợ camera và chưa xác minh cuộc gọi hai chiều.")
        .setNegativeButton("Hủy", null)
        .setPositiveButton("Tiếp tục") { _, _ -> ctx.startActivity(Intent(ctx, CtdoActivity::class.java)) }
        .show()
}

class CtdoActivity : NativeActivity() {
    override fun getFilesDir() = File(noBackupFilesDir, "ctdo").apply { mkdirs() }

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        if (state == null && checkSelfPermission(android.Manifest.permission.RECORD_AUDIO) != 0) {
            requestPermissions(arrayOf(android.Manifest.permission.RECORD_AUDIO), 91)
        }
    }
}
