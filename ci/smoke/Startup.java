package com.leha.smoke;

import android.app.*;
import android.content.*;
import android.os.*;
import android.view.*;
import android.view.accessibility.*;
import android.webkit.WebView;
import android.widget.TextView;

public final class Startup extends Instrumentation {
    public void onCreate(Bundle args) { super.onCreate(args); start(); }
    public void onStart() {
        Context ctx = getTargetContext();
        ctx.startActivity(new Intent().setClassName(ctx,"com.leha.zaleha.CtdoActivity").addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
        SystemClock.sleep(18000);
        Bundle report = new Bundle();
        AccessibilityNodeInfo root = getUiAutomation().getRootInActiveWindow();
        boolean ok = root != null && ctx.getPackageName().equals(root.getPackageName());
        report.putString("result",ok ? "STARTUP_OK" : "Activity missing");
        finish(ok ? Activity.RESULT_OK : Activity.RESULT_CANCELED,report);
    }
}
