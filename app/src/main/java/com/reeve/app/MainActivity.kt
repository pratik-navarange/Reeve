package com.reeve.app

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.view.HapticFeedbackConstants
import android.view.View
import android.view.WindowInsetsController
import android.webkit.JavascriptInterface
import android.webkit.WebView
import android.window.OnBackInvokedCallback
import android.window.OnBackInvokedDispatcher
import org.json.JSONObject

/** UI = assets/index.html (WebView). Poora logic aur data = Rust core. Koi AndroidX nahi. */
class MainActivity : Activity() {
    private lateinit var web: WebView
    private var exportText = ""
    private var askedNotif = false

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        Native.open(getDatabasePath("reeve.db").also { it.parentFile?.mkdirs() }.path)
        web = WebView(this)
        setContentView(web)
        val night = (resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES
        applyBars(night)
        with(web.settings) {
            javaScriptEnabled = true
            allowFileAccess = true; allowContentAccess = false
            textZoom = 100; setSupportZoom(false); domStorageEnabled = false
        }
        web.overScrollMode = View.OVER_SCROLL_NEVER
        web.addJavascriptInterface(Bridge(), "Android")
        web.loadUrl("file:///android_asset/index.html")
        if (Build.VERSION.SDK_INT >= 33) {
            onBackInvokedDispatcher.registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT, OnBackInvokedCallback { handleBack() })
        }
    }

    @Deprecated("pre-33 back")
    override fun onBackPressed() { handleBack() }

    private fun handleBack() {
        web.evaluateJavascript("window.nativeBack&&window.nativeBack()") { r ->
            if (r != "true") {
                web.evaluateJavascript("window.exitAnim&&window.exitAnim()", null)
                web.postDelayed({ finish() }, 900)
            }
        }
    }

    // Background mein WebView ruk jaye: battery bachti hai.
    override fun onPause() { super.onPause(); web.onPause() }
    override fun onResume() { super.onResume(); web.onResume() }
    override fun onDestroy() { web.removeJavascriptInterface("Android"); web.destroy(); super.onDestroy() }

    @Suppress("DEPRECATION")
    private fun applyBars(dark: Boolean) {
        val bg = if (dark) Color.BLACK else 0xFFEDF1FE.toInt()
        window.statusBarColor = bg; window.navigationBarColor = bg
        if (Build.VERSION.SDK_INT >= 30) {
            val m = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS or WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
            window.insetsController?.setSystemBarsAppearance(if (dark) 0 else m, m)
        } else {
            val f = View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR or View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR
            val cur = window.decorView.systemUiVisibility
            window.decorView.systemUiVisibility = if (dark) cur and f.inv() else cur or f
        }
        if (::web.isInitialized) web.setBackgroundColor(bg)
    }

    @Deprecated("simple result handling")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        val uri = data?.data ?: return
        if (resultCode != RESULT_OK) return
        if (requestCode == RQ_SAVE) contentResolver.openOutputStream(uri)?.use { it.write(exportText.toByteArray()) }
        if (requestCode == RQ_OPEN) {
            val t = contentResolver.openInputStream(uri)?.bufferedReader()?.use { it.readText() } ?: return
            web.evaluateJavascript("window.onBackup(" + JSONObject.quote(t) + ")", null)
        }
    }

    inner class Bridge {
        /** Prototype ka har action Rust engine ko; naya state JSON wapas. */
        @JavascriptInterface fun op(name: String, args: String): String =
            try { Native.dispatch(name, args) } catch (t: Throwable) { "{\"error\":\"native\"}" }
        @JavascriptInterface fun finishApp() { runOnUiThread { finish() } }
        @JavascriptInterface fun setDark(dark: Boolean) { runOnUiThread { applyBars(dark) } }
        @JavascriptInterface fun buzz() { runOnUiThread { web.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP) } }
        @JavascriptInterface fun exportBackup(json: String) {
            exportText = json
            runOnUiThread {
                startActivityForResult(Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
                    .setType("application/json").putExtra(Intent.EXTRA_TITLE, "reeve-backup.json"), RQ_SAVE)
            }
        }
        @JavascriptInterface fun pickBackup() {
            runOnUiThread {
                startActivityForResult(Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*"), RQ_OPEN)
            }
        }
        @JavascriptInterface fun setReminder(daily: Boolean, minute: Int, pend: Boolean, recv: Long, owe: Long) {
            getSharedPreferences("reeve", 0).edit().putBoolean("remind_on", daily).putBoolean("pend_on", pend)
                .putInt("remind_min", minute).putLong("recv", recv).putLong("owe", owe).apply()
            if (daily || pend) {
                Reminder.schedule(this@MainActivity, minute)
                if (Build.VERSION.SDK_INT >= 33 && !askedNotif &&
                    checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
                    askedNotif = true
                    runOnUiThread { requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), RQ_NOTIF) }
                }
            } else Reminder.cancel(this@MainActivity)
        }
    }

    companion object { const val RQ_SAVE = 11; const val RQ_OPEN = 12; const val RQ_NOTIF = 13 }
}
