package com.secretvault.app.core

/** Thin JNI bridge to the Rust core. No business logic lives here. */
object NativeBridge {
    init {
        System.loadLibrary("secretvault_jni")
    }

    external fun nativeOpen(dbPath: String, attachmentsDir: String, keyHex: String): String?
    external fun nativeCall(op: String, argsJson: String): String?
    /** Stateless Rust utilities (no open vault handle required). */
    external fun nativeUtil(op: String, argsJson: String): String?
    external fun nativeClose()
    external fun nativeIsOpen(): Boolean
    external fun nativeVersion(): String?

    /** Foreground-service owned vault + MCP server, independent of the UI handle. */
    external fun nativeServiceStart(
        dbPath: String,
        attachmentsDir: String,
        keyHex: String,
        port: Int,
        allowLan: Boolean,
    ): String?
    external fun nativeServiceStatus(): String?
    external fun nativeServiceStop(): String?
}
