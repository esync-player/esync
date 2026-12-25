package dev.rbsync.app

import android.Manifest
import android.annotation.SuppressLint
import android.app.AlertDialog
import android.app.SearchManager
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.provider.MediaStore
import android.provider.Settings
import android.webkit.JavascriptInterface
import android.view.View
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.enableEdgeToEdge
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

class MainActivity : TauriActivity() {
  companion object {
    const val ACTION_WARM_ENGINE = "dev.rbsync.app.WARM_ENGINE"
  }

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    Engine.screenOpened = true
    super.onCreate(savedInstanceState)
    Thread({ EsyncNative.openWindow() }, "esync-window").start()
    Speech.init(this) // the DJ's voice warms up in the background
    Ipod.init(this)
    // Keep the app clear of the status bar, the navigation bar and the keyboard.
    val content = findViewById<View>(android.R.id.content)
    content.setBackgroundColor(Color.parseColor("#0A0A0C")) // eSync obsidian
    ViewCompat.setOnApplyWindowInsetsListener(content) { v, insets ->
      // Full-screen visualizer: draw everywhere, camera cutout included.
      val b = if (fullScreen) androidx.core.graphics.Insets.NONE
        else insets.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout() or WindowInsetsCompat.Type.ime())
      v.setPadding(b.left, b.top, b.right, b.bottom)
      WindowInsetsCompat.CONSUMED
    }
    val warm = intent?.action == ACTION_WARM_ENGINE
    if (!warm && Build.VERSION.SDK_INT >= 33 &&
      ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
      // The "now playing" notification that keeps music going with the screen off.
      requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 2)
    }
    val prefs = getPreferences(MODE_PRIVATE)
    if (!warm && !hasMusicAccess() && !prefs.getBoolean("asked_music_access", false)) {
      prefs.edit().putBoolean("asked_music_access", true).apply()
      askMusicAccess()
    }
    handleIntent(intent)
    // Back closes the open player or page first. At the start, eSync goes to
    // the background like other music apps, and the music keeps playing.
    onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
      override fun handleOnBackPressed() {
        val wv = webView
        if (wv == null) { moveTaskToBack(true); return }
        wv.evaluateJavascript("(window.esyncBack && window.esyncBack()) ? 'yes' : 'no'") { r ->
          if (r?.contains("yes") != true) moveTaskToBack(true)
        }
      }
    })
  }

  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    handleIntent(intent)
  }

  private fun handleIntent(intent: Intent?) {
    if (intent == null) return
    when (intent.action) {
      ACTION_WARM_ENGINE -> {
        intent.action = null
        moveTaskToBack(true)
        Thread {
          val deadline = System.currentTimeMillis() + 10_000L
          while (!EsyncNative.ready() && System.currentTimeMillis() < deadline) {
            try { Thread.sleep(100) } catch (_: InterruptedException) { break }
          }
          if (EsyncNative.ready()) PlaybackService.start(this)
        }.start()
        return
      }
      MediaStore.INTENT_ACTION_MEDIA_PLAY_FROM_SEARCH -> {
        val q = intent.getStringExtra(SearchManager.QUERY) ?: ""
        intent.action = null
        Thread {
          val deadline = System.currentTimeMillis() + 10_000L
          while (!EsyncNative.ready() && System.currentTimeMillis() < deadline) {
            try { Thread.sleep(100) } catch (_: InterruptedException) { break }
          }
          if (EsyncNative.ready()) {
            EsyncNative.playSearch(q)
            PlaybackService.start(this)
          }
        }.start()
        return
      }
    }
    signInAnswer(intent)
  }

  /** Dropbox or OneDrive sent the browser back with the sign-in's answer. */
  private fun signInAnswer(intent: Intent?) {
    val uri = intent?.data ?: return
    if (uri.scheme != "dev.rbsync.app" || uri.host != "oauth") return
    intent.data = null
    Thread { EsyncNative.oauthRedirect(uri.toString()) }.start()
  }

  private var webView: WebView? = null
  @Volatile private var fullScreen = false

  private val driveScreens = registerForActivityResult(ActivityResultContracts.StartIntentSenderForResult()) { r ->
    DriveAuth.finish(this, r.data)
  }

  private val ipodPicker = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { r ->
    if (r.resultCode == RESULT_OK) Thread { Ipod.picked(applicationContext, r.data?.data) }.start()
  }

  private val handler = android.os.Handler(android.os.Looper.getMainLooper())

  /** Hands Drive a fresh token whenever it asks (it asks a few minutes before the old one runs out). */
  private val driveWatch = object : Runnable {
    override fun run() {
      // Asked off the main thread: the player may need the main thread to answer.
      Thread {
        val need = EsyncNative.status().optBoolean("needDriveToken")
        if (need) runOnUiThread { DriveAuth.silent(this@MainActivity) }
      }.start()
      handler.postDelayed(this, 15_000)
    }
  }

  override fun onResume() {
    super.onResume()
    // Google remembers the yes from the first sign-in: pick up a fresh Drive
    // token quietly each time eSync comes up (nothing shows if there's none).
    DriveAuth.silent(this)
    handler.post(driveWatch)
  }

  override fun onPause() {
    handler.removeCallbacks(driveWatch)
    super.onPause()
  }

  /** The app reads its music library straight from the phone's folders. */
  fun hasMusicAccess(): Boolean =
    if (Build.VERSION.SDK_INT >= 30) Environment.isExternalStorageManager()
    else ContextCompat.checkSelfPermission(this, Manifest.permission.READ_EXTERNAL_STORAGE) == PackageManager.PERMISSION_GRANTED

  fun askMusicAccess() {
    runOnUiThread {
      AlertDialog.Builder(this)
        .setTitle("Let eSync see your music")
        .setMessage("eSync plays the music files on this phone and keeps your playlists next to them. On the next screen, turn on access for eSync, then come back.")
        .setPositiveButton("Continue") { _, _ ->
          if (Build.VERSION.SDK_INT >= 30) {
            try {
              startActivity(Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION, Uri.parse("package:$packageName")))
            } catch (e: Exception) {
              startActivity(Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION))
            }
          } else {
            requestPermissions(arrayOf(Manifest.permission.READ_EXTERNAL_STORAGE, Manifest.permission.WRITE_EXTERNAL_STORAGE), 1)
          }
        }
        .setNegativeButton("Not now", null)
        .show()
    }
  }

  @SuppressLint("SetJavaScriptEnabled", "JavascriptInterface")
  override fun onWebViewCreate(webView: WebView) {
    super.onWebViewCreate(webView)
    this.webView = webView
    webView.addJavascriptInterface(Bridge(), "eSyncAndroid")
  }

  /** Called from the app's page (window.eSyncAndroid). Only eSync's own page is ever loaded. */
  inner class Bridge {
    @JavascriptInterface
    fun playing(on: Boolean, title: String?) {
      // The service follows the player by itself from here (and stops when it goes quiet).
      if (on) PlaybackService.start(this@MainActivity)
    }

    @JavascriptInterface
    fun hasMusicAccess(): Boolean = this@MainActivity.hasMusicAccess()

    @JavascriptInterface
    fun askMusicAccess() = this@MainActivity.askMusicAccess()

    @JavascriptInterface
    fun musicFolder(): String = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_MUSIC).absolutePath

    /** Google's sign-in for Drive. The token reaches the player by itself. */
    @JavascriptInterface
    fun driveSignIn() = runOnUiThread { DriveAuth.interactive(this@MainActivity, driveScreens) }

    @JavascriptInterface
    fun driveError(): String = DriveAuth.lastError

    /** Full screen for the visualizer: hide the status and navigation bars (a swipe brings them back). */
    @JavascriptInterface
    fun immersive(on: Boolean) = runOnUiThread {
      val c = androidx.core.view.WindowCompat.getInsetsController(window, window.decorView)
      fullScreen = on
      if (Build.VERSION.SDK_INT >= 28) {
        window.attributes = window.attributes.apply {
          layoutInDisplayCutoutMode = if (on) android.view.WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
            else android.view.WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_DEFAULT
        }
      }
      ViewCompat.requestApplyInsets(findViewById(android.R.id.content))
      if (on) {
        c.systemBarsBehavior = androidx.core.view.WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        c.hide(WindowInsetsCompat.Type.systemBars())
        window.addFlags(android.view.WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
      } else {
        c.show(WindowInsetsCompat.Type.systemBars())
        window.clearFlags(android.view.WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
      }
    }

    /** What works on this phone and what doesn't, and why (JSON; see PhoneCheck). */
    @JavascriptInterface
    fun phoneCheck(): String = PhoneCheck.run(this@MainActivity, this@MainActivity.hasMusicAccess()).toString()

    /** Open the screen that fixes one of phoneCheck's items. */
    @JavascriptInterface
    fun phoneFix(what: String) = runOnUiThread { PhoneCheck.fix(this@MainActivity, what) }

    /** Android's file picker, for the person to let eSync open the iPod. */
    @JavascriptInterface
    fun ipodPick() = runOnUiThread {
      try { ipodPicker.launch(Ipod.pickIntent(this@MainActivity)) } catch (e: Exception) { android.util.Log.w("eSync", "ipod picker: $e") }
    }

    /** Android's storage screen, to eject the iPod. */
    @JavascriptInterface
    fun ipodEject() = runOnUiThread { Ipod.openStorageSettings(this@MainActivity) }

    @JavascriptInterface
    fun openUrl(url: String) {
      if (!url.startsWith("https://")) return
      runOnUiThread { startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url))) }
    }
  }
}
