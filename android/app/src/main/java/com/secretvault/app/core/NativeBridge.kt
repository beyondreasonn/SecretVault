package com.secretvault.app.core

/** Thin JNI bridge to the Rust core. No business logic lives here. */
object NativeBridge {
    init {
        System.loadLibrary("secretvault_jni")
    }

    external fun nativeOpen(dbPath: String, attachmentsDir: String, keyHex: String): String
    external fun nativeCall(op: String, argsJson: String): String
    external fun nativeClose()
    external fun nativeVersion(): String
}
