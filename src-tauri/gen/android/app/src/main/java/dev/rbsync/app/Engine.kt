package dev.rbsync.app

import android.app.Application
import android.app.Instrumentation
import android.content.ComponentName
import android.content.Intent
import android.util.Log
import androidx.lifecycle.ProcessLifecycleOwner

/** Stands in for a screen while eSync runs without one. Never shown, and never known to Android. */
class EngineHost : TauriActivity()

/**
 * Starts eSync's player (the Rust side) with no screen, for the car.
 *
 * The app framework only starts from a screen, and Android doesn't let an
 * app open one from the background, least of all with the phone locked in a
 * pocket. That used to leave "Open eSync on your phone" on the car's screen.
 * What the framework really needs is an Activity object to ask for folders
 * and settings, so it gets one that is made here and never opened. When a
 * real screen opens later, the framework uses that instead (it takes the
 * lowest id first; this one has the highest) and gives it its own window.
 */
object Engine {
  private var host: EngineHost? = null

  /** A screen has opened in this process, so the player starts by itself. */
  @Volatile var screenOpened = false

  /** On the main thread. False when this phone won't have it. */
  fun startWithoutScreen(app: Application): Boolean {
    if (screenOpened || host != null) return true
    return try {
      val info = app.packageManager.getActivityInfo(ComponentName(app, MainActivity::class.java), 0)
      val intent = Intent(app, EngineHost::class.java)
      val h = Instrumentation().newActivity(EngineHost::class.java, app, null, app, intent, info, "eSync", null, null, null) as EngineHost
      h.id = Int.MAX_VALUE
      Rust.onCreate(h)
      host = h
      ProcessLifecycleOwner.get().lifecycle.addObserver(WryLifecycleObserver)
      Log.i("eSync", "started without a screen")
      true
    } catch (e: Throwable) {
      Log.e("eSync", "couldn't start without a screen", e)
      false
    }
  }
}
