# JNI bridge: keep native method names.
-keep class com.leha.zaleha.core.Native { *; }
-keepclasseswithmembernames class * { native <methods>; }
