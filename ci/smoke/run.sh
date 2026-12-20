#!/bin/bash
set -euo pipefail
export PATH="$ANDROID_HOME/build-tools/34.0.0:$ANDROID_HOME/platform-tools:$PATH"
jar="$ANDROID_HOME/platforms/android-34/android.jar"
work=$(mktemp -d)
mkdir "$work/classes"
javac -source 8 -target 8 -classpath "$jar" -d "$work/classes" ci/smoke/Startup.java
d8 --lib "$jar" --min-api 28 --output "$work" "$work"/classes/com/leha/smoke/*.class
aapt package -f -M ci/smoke/AndroidManifest.xml -I "$jar" -F "$work/test.apk"
(cd "$work" && zip -q test.apk classes.dex)
if [[ "${1:-}" == compile ]]; then exit 0; fi
adb shell getprop ro.product.cpu.abilist
keytool -genkeypair -keystore "$work/test.jks" -storepass android -keypass android -alias smoke -keyalg RSA -validity 1 -dname CN=Temporary
for f in "$work/test.apk" "$1"; do
  apksigner sign --ks "$work/test.jks" --ks-pass pass:android --out "$work/install.apk" "$f"
  adb install -r -t "$work/install.apk"
done
adb shell pm grant com.leha.zaleha.debug android.permission.RECORD_AUDIO
adb shell am instrument -w com.leha.smoke/.Startup | tee "$work/test.log" &
pid=$!
sleep 24
adb shell dumpsys window |grep mCurrentFocus || true
adb shell dumpsys activity activities |grep mResumedActivity |tee "$work/activity" || true
adb exec-out screencap -p > screen.png
python3 - <<'PY'
from PIL import Image
im=Image.open('screen.png').convert('L').resize((40,32))
for y in range(32):
 print('VIEW',''.join(' .:-=+*#%@'[int(im.getpixel((x,y))*9/255)] for x in range(40)))
PY
wait "$pid"
adb logcat -d |grep -E " (egl|EGL|egui|rust|winit|AndroidApp|glutin)" |tail -15 || true
adb logcat -d |grep -Ei "ctdo|panicked|FATAL|zalo_rust" |tail -30 || true
adb logcat -d -s ZaTest:I AndroidRuntime:E libc:F |tail -40
grep -q STARTUP_OK "$work/test.log"
grep -q CtdoActivity "$work/activity"
