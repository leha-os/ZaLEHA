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
    volatile String state = "waiting";
    volatile boolean ok = false;
    void inspect(View v) {
        if (v instanceof WebView && v.isShown()) {
            ((WebView)v).evaluateJavascript("document.getElementById('app') != null && document.scripts.length > 0",
                value -> { if ("true".equals(value)) ok = true; });
        } else if (v instanceof TextView && v.isShown()) {
            String s = ((TextView)v).getText().toString();
            if (s.length() > 12) state = s;
        } else if (v instanceof ViewGroup) {
            ViewGroup g = (ViewGroup)v;
            for (int i=0;i<g.getChildCount();i++) inspect(g.getChildAt(i));
        }
    }
    public void onStart() {
        Bundle report = new Bundle();
        try {
            Intent i = new Intent().setClassName(getTargetContext(), "com.leha.zaleha.mobile.MobileActivity");
            i.putExtra("id", "0000000000000000000000000000000000000000000000000000000000000000");
            i.putExtra("timeline", true).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            Activity a = startActivitySync(i);
            UiAutomation u = getUiAutomation();
            boolean clicked=false;
            for (int n=0; n<20 && !clicked; n++) {
                SystemClock.sleep(500);
                AccessibilityNodeInfo root = u.getRootInActiveWindow();
                if (root == null) continue;
                for (AccessibilityNodeInfo b:root.findAccessibilityNodeInfosByText("Mở phiên thử")) {
                    if (b.performAction(AccessibilityNodeInfo.ACTION_CLICK)) { clicked=true; break; }
                }
            }
            if (!clicked) throw new IllegalStateException("No launch dialog");
            for (int n=0;n<90 && !ok;n++) {
                SystemClock.sleep(1000);
                runOnMainSync(() -> inspect(a.getWindow().getDecorView()));
                if (n%5==0) android.util.Log.i("ZaTest","stage "+n+" "+state);
            }
            runOnMainSync(a::finish);
            report.putString("result",ok ? "STARTUP_OK" : "timeout: "+state);
        } catch (Throwable e) { report.putString("result",e.toString()); }
        finish(ok ? Activity.RESULT_OK : Activity.RESULT_CANCELED,report);
    }
}
