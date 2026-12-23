# Keep the JNI bridge methods used by Rust's native library.
-keep class com.secretvault.app.core.NativeBridge { *; }
-keep class com.secretvault.app.McpService { *; }
-keep class com.secretvault.app.BootReceiver { *; }
-keep class com.secretvault.app.MainActivity { *; }
# WebView/JS bridge is not used; kotlinx coroutines and Compose ship consumer rules.
-dontwarn org.jetbrains.annotations.**
