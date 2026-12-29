package dev.rbsync.app

import android.app.Activity
import android.app.ActivityManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.PowerManager
import android.provider.Settings
import android.speech.tts.TextToSpeech
import androidx.core.app.NotificationManagerCompat
import androidx.webkit.WebViewCompat
import com.google.android.gms.common.ConnectionResult
import com.google.android.gms.common.GoogleApiAvailability
import org.json.JSONArray
import org.json.JSONObject

/**
 * "Will eSync work on this phone?" eSync runs on any phone with Android 8 or
 * newer. A few parts lean on things a phone may not have (Google Play
 * services for Drive, a speech voice for the DJ), and some makers' battery
 * savers stop music in the background. Each check says plainly what's wrong,
 * what it affects, and what fixes it.
 */
object PhoneCheck {
  private fun item(id: String, ok: Boolean, title: String, why: String, fix: String = "", fixLabel: String = ""): JSONObject =
    JSONObject().put("id", id).put("ok", ok).put("title", title).put("why", why).put("fix", fix).put("fixLabel", fixLabel)

  private val maker: String get() = Build.MANUFACTURER.lowercase()

  fun run(a: Activity, hasMusicAccess: Boolean): JSONObject {
    val items = JSONArray()

    // Google Drive sign-in is Google Play services' account screen.
    val gms = try {
      GoogleApiAvailability.getInstance().isGooglePlayServicesAvailable(a)
    } catch (e: Throwable) { ConnectionResult.SERVICE_MISSING }
    items.put(when (gms) {
      ConnectionResult.SUCCESS -> item("gms", true, "Google Play services", "Google Drive sign-in works on this phone.")
      ConnectionResult.SERVICE_VERSION_UPDATE_REQUIRED, ConnectionResult.SERVICE_UPDATING ->
        item("gms", false, "Google Play services needs an update",
          "Google Drive sign-in uses Google Play services, and the copy on this phone is too old. Update it from the Play Store.",
          "gms", "Update")
      else -> item("gms", false, "No Google Play services",
        "This phone doesn't have Google Play services (common on Huawei and Honor phones, and phones without Google apps), so eSync can't sign in to Google Drive. " +
          "Music stored on the phone works, and so does a Nextcloud or other WebDAV server under Music in the cloud.")
    })

    // The DJ's voice is the phone's text-to-speech.
    val tts = Speech.info()
    items.put(when {
      tts.optString("engine").isEmpty() -> item("voice", false, "No speech voice",
        "The DJ talks with the phone's text-to-speech, and this phone has none. Install Speech Services by Google (free) and the DJ can talk; everything else works without it.",
        "voice", "Get a voice")
      !tts.optBoolean("english") -> item("voice", false, "No English voice",
        "The phone's text-to-speech (${tts.optString("label")}) has no English voice installed, so the DJ may sound wrong or stay quiet. Add an English voice in its settings.",
        "voiceData", "Add a voice")
      else -> item("voice", true, "DJ voice", "The DJ talks with ${tts.optString("label")}" +
        (if (tts.optBoolean("british")) ", in a British voice." else ". It has no British voice, so the DJ uses another English one."))
    })

    // Battery savers. Pixels leave a playing music app alone; several makers
    // close it anyway unless it's told to leave eSync be.
    val pm = a.getSystemService(Context.POWER_SERVICE) as PowerManager
    val unrestricted = Build.VERSION.SDK_INT < 23 || pm.isIgnoringBatteryOptimizations(a.packageName)
    val restricted = Build.VERSION.SDK_INT >= 28 && (a.getSystemService(Context.ACTIVITY_SERVICE) as ActivityManager).isBackgroundRestricted
    items.put(when {
      restricted -> item("background", false, "eSync is restricted in the background",
        "This phone's battery settings stop eSync in the background, so music stops when the screen goes off. In eSync's app info, set Battery to Unrestricted.",
        "appInfo", "Open app info")
      !unrestricted -> item("battery", false, "Battery saver may stop the music",
        makerNote() + " Allowing eSync to run unrestricted keeps music playing with the screen off.",
        "battery", "Allow")
      else -> item("battery", true, "Plays with the screen off", "eSync can keep playing in the background.")
    })

    val notes = NotificationManagerCompat.from(a).areNotificationsEnabled()
    items.put(item("notifications", notes, if (notes) "Lock screen controls" else "Notifications are off",
      if (notes) "Play, pause, skip and stars show on the lock screen and in the notification."
      else "Android shows the lock-screen controls as a notification. With eSync's notifications off they don't show, and some phones stop the music sooner.",
      if (notes) "" else "notifications", if (notes) "" else "Turn on"))

    items.put(item("music", hasMusicAccess, if (hasMusicAccess) "Music on the phone" else "No access to music on the phone",
      if (hasMusicAccess) "eSync can read the music folder on this phone."
      else "eSync needs access to files to play music stored on this phone. Music from the cloud works without it.",
      if (hasMusicAccess) "" else "music", if (hasMusicAccess) "" else "Allow"))

    // Android Auto, once the phone has been in a car.
    if (CarSeen.hidden(a)) items.put(item("car", false, "Android Auto may be hiding eSync",
      "This phone has been in a car, but eSync's menus never opened there. Android Auto leaves out apps that aren't from the Play Store. In its settings, tap Version until it offers developer settings, " +
        "then open the three-dot menu, Developer settings, and turn on Unknown sources. Then plug into the car again.",
      "car", "Open"))
    else if (CarSeen.works(a)) items.put(item("car", true, "Android Auto", "eSync's menus open on the car's screen."))

    // The app's screens and visualizer run in Android System WebView.
    val wv = try { WebViewCompat.getCurrentWebViewPackage(a) } catch (e: Throwable) { null }
    val wvMajor = wv?.versionName?.substringBefore('.')?.toIntOrNull() ?: 0
    items.put(if (wv != null && wvMajor in 1 until 110)
      item("webview", false, "Android System WebView is old",
        "eSync's screens and visualizer run in Android System WebView, and this phone has version $wvMajor. Update it (and Chrome) from the Play Store for a smooth visualizer.",
        "webview", "Update")
    else item("webview", true, "Screens and visualizer", "Android System WebView ${wv?.versionName ?: ""} is up to date."))

    return JSONObject()
      .put("phone", "${Build.MANUFACTURER.replaceFirstChar { it.uppercase() }} ${Build.MODEL}")
      .put("android", Build.VERSION.RELEASE)
      .put("sdk", Build.VERSION.SDK_INT)
      .put("pixel", maker == "google")
      .put("items", items)
  }

  /** What this maker's battery saver does to music apps, in a sentence. */
  private fun makerNote(): String = when {
    maker == "samsung" -> "Samsung phones put apps to sleep to save battery, which can stop the music."
    maker in listOf("xiaomi", "redmi", "poco") -> "Xiaomi phones close background apps to save battery. Also turn on Autostart for eSync in its app info."
    maker in listOf("oneplus", "oppo", "realme") -> "This phone closes background apps to save battery. Also allow background activity for eSync in its app info."
    maker in listOf("huawei", "honor") -> "This phone closes background apps to save battery. Also set eSync to Manage manually under App launch."
    maker == "google" -> "Android may limit eSync to save battery."
    else -> "This phone's battery saver may close eSync in the background."
  }

  fun fix(a: Activity, what: String) {
    val pkg = a.packageName
    fun open(i: Intent): Boolean = try { a.startActivity(i); true } catch (e: Exception) { false }
    fun store(id: String) {
      if (!open(Intent(Intent.ACTION_VIEW, Uri.parse("market://details?id=$id"))))
        open(Intent(Intent.ACTION_VIEW, Uri.parse("https://play.google.com/store/apps/details?id=$id")))
    }
    val appInfo = Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:$pkg"))
    when (what) {
      "gms" -> store("com.google.android.gms")
      "voice" -> store("com.google.android.tts")
      "voiceData" -> if (!open(Intent(TextToSpeech.Engine.ACTION_INSTALL_TTS_DATA))) open(Intent("com.android.settings.TTS_SETTINGS"))
      "webview" -> store("com.google.android.webview")
      "battery" -> if (Build.VERSION.SDK_INT < 23 ||
        !open(Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:$pkg"))))
        if (!open(Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS))) open(appInfo)
      "notifications" -> if (Build.VERSION.SDK_INT < 26 ||
        !open(Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, pkg))) open(appInfo)
      // Android Auto's settings: the page has moved between versions.
      "car" -> if (!open(Intent("com.google.android.projection.gearhead.SETTINGS")))
        open(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:com.google.android.projection.gearhead")))
      "music" -> (a as? MainActivity)?.askMusicAccess()
      else -> open(appInfo)
    }
  }
}
