package com.reeve.app

/** Rust core (libbudget_core.so) se seedha JNI; JNA/uniffi nahi. */
object Native {
    init { System.loadLibrary("budget_core") }
    @JvmStatic external fun open(path: String): Boolean
    @JvmStatic external fun dispatch(name: String, args: String): String
}
