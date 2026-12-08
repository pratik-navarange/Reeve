package com.reeve.app

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.graphics.Color
import android.graphics.drawable.ColorDrawable
import android.os.Build
import android.os.Bundle
import android.view.HapticFeedbackConstants
import android.view.View
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.webkit.JavascriptInterface
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.FrameLayout
import android.window.OnBackInvokedCallback
import android.window.OnBackInvokedDispatcher
import org.json.JSONObject

/** UI = assets/index.html (WebView). Poora logic aur data = Rust core. Koi AndroidX nahi. */
class MainActivity : Activity() {
    private lateinit var web: WebView
    private var exportText = ""
    private var askedNotif = false
    private var insetTop = 0
    private var insetBottom = 0
    private var launchAct = ""
    private var insetIme = 0

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val night = (resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES
        val dark = getSharedPreferences("reeve", 0).getBoolean("dark", night)
        if (intent?.getBooleanExtra("new", false) == true) launchAct = "new"
        Native.open(getDatabasePath("reeve.db").also { it.parentFile?.mkdirs() }.path)

        edgeToEdge()
        window.setSoftInputMode(if (Build.VERSION.SDK_INT >= 30) android.view.WindowManager.LayoutParams.SOFT_INPUT_ADJUST_NOTHING else android.view.WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE)
        window.setBackgroundDrawable(ColorDrawable(bgColor(dark)))   // khulte hi sahi rang: black flash nahi
        web = WebView(this).apply { setBackgroundColor(bgColor(dark)); visibility = View.INVISIBLE }
        val root = FrameLayout(this)
        root.addView(web, FrameLayout.LayoutParams(-1, -1))
        setContentView(root)
        applyBars(dark)

        with(web.settings) {
            javaScriptEnabled = true
            allowFileAccess = true; allowContentAccess = false
            textZoom = 100; setSupportZoom(false); domStorageEnabled = false
            useWideViewPort = true; loadWithOverviewMode = false
        }
        web.overScrollMode = View.OVER_SCROLL_NEVER
        web.webViewClient = object : WebViewClient() {
            override fun onPageFinished(view: WebView, url: String) { view.visibility = View.VISIBLE; pushInsets() }
        }
        web.addJavascriptInterface(Bridge(), "Android")
        window.decorView.setOnApplyWindowInsetsListener { v, ins -> handleInsets(ins); v.onApplyWindowInsets(ins) }
        web.loadUrl("file:///android_asset/index.html")
        if (Build.VERSION.SDK_INT >= 33) {
            onBackInvokedDispatcher.registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT, OnBackInvokedCallback { handleBack() })
        }
    }

    override fun onNewIntent(intent: Intent?) {
        super.onNewIntent(intent)
        if (intent?.getBooleanExtra("new", false) == true) web.evaluateJavascript("window.launchNew&&launchNew()", null)
    }

    @Deprecated("pre-33 back")
    override fun onBackPressed() { handleBack() }

    private fun handleBack() {
        web.evaluateJavascript("window.nativeBack&&window.nativeBack()") { r -> if (r != "true") finish() }
    }

    // Background mein WebView ruk jaye: battery bachti hai.
    override fun onPause() { super.onPause(); web.onPause() }
    override fun onResume() { super.onResume(); web.onResume() }
    override fun onDestroy() { web.removeJavascriptInterface("Android"); web.destroy(); super.onDestroy() }

    private fun bgColor(dark: Boolean) = if (dark) Color.BLACK else 0xFFEDF1FE.toInt()

    @Suppress("DEPRECATION")
    private fun edgeToEdge() {
        if (Build.VERSION.SDK_INT >= 30) window.setDecorFitsSystemWindows(false)
        else window.decorView.systemUiVisibility = View.SYSTEM_UI_FLAG_LAYOUT_STABLE or View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN or View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
        window.statusBarColor = Color.TRANSPARENT; window.navigationBarColor = Color.TRANSPARENT
        if (Build.VERSION.SDK_INT >= 29) { window.isNavigationBarContrastEnforced = false; window.isStatusBarContrastEnforced = false }
    }

    @Suppress("DEPRECATION")
    private fun applyBars(dark: Boolean) {
        window.setBackgroundDrawable(ColorDrawable(bgColor(dark)))
        if (::web.isInitialized) web.setBackgroundColor(bgColor(dark))
        if (Build.VERSION.SDK_INT >= 30) {
            val m = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS or WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
            window.insetsController?.setSystemBarsAppearance(if (dark) 0 else m, m)
        } else {
            var f = View.SYSTEM_UI_FLAG_LAYOUT_STABLE or View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN or View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
            if (!dark) f = f or View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR or View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR
            window.decorView.systemUiVisibility = f
        }
        getSharedPreferences("reeve", 0).edit().putBoolean("dark", dark).apply()
    }

    /** Status/nav bar aur keyboard ki jagah: page unke neeche tak, sheet keyboard ke upar. */
    @Suppress("DEPRECATION")
    private fun handleInsets(ins: WindowInsets) {
        val top: Int; val nav: Int; val ime: Int
        if (Build.VERSION.SDK_INT >= 30) {
            val sb = ins.getInsets(WindowInsets.Type.systemBars())
            top = sb.top; nav = sb.bottom; ime = ins.getInsets(WindowInsets.Type.ime()).bottom
        } else {
            top = ins.systemWindowInsetTop; nav = ins.stableInsetBottom
            ime = if (ins.systemWindowInsetBottom > nav) ins.systemWindowInsetBottom else 0
        }
        insetTop = top; insetBottom = if (ime > 0 && Build.VERSION.SDK_INT >= 30) 0 else nav
        insetIme = if (Build.VERSION.SDK_INT >= 30) ime else 0   // purane phone: system khud resize karta hai
        pushInsets()
    }

    private fun pushInsets() {
        val d = resources.displayMetrics.density
        web.evaluateJavascript("window.setInsets&&setInsets(${insetTop / d},${insetBottom / d},${insetIme / d})", null)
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
        @JavascriptInterface fun insets(): String { val d = resources.displayMetrics.density; return "${insetTop / d},${insetBottom / d},${insetIme / d}" }
        @JavascriptInterface fun appVersion(): String = try { packageManager.getPackageInfo(packageName, 0).versionName ?: "" } catch (t: Throwable) { "" }
        @JavascriptInterface fun testNotif() { Reminder.show(this@MainActivity, true) }
        @JavascriptInterface fun launchAction(): String { val a = launchAct; launchAct = ""; return a }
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
