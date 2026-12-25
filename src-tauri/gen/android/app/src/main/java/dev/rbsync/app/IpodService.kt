package dev.rbsync.app

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat

/** Keeps eSync running, with a progress notification, while it copies to the iPod. */
class IpodService : Service() {
  companion object {
    private const val CHANNEL = "ipod"
    private const val ID = 7
    @Volatile private var done = 0
    @Volatile private var total = 0
    @Volatile private var song = ""
    @Volatile private var on = false

    fun start(c: Context) {
      on = true; done = 0; total = 0; song = ""
      // Here, not in the service: the first song can be announced before that is up.
      (c.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager)
        .createNotificationChannel(NotificationChannel(CHANNEL, "Copying to an iPod", NotificationManager.IMPORTANCE_LOW))
      ContextCompat.startForegroundService(c, Intent(c, IpodService::class.java))
    }

    fun progress(c: Context, d: Int, t: Int, s: String) {
      done = d; total = t; song = s
      if (on) try {
        (c.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager).notify(ID, note(c))
      } catch (e: Exception) { }
    }

    fun stop(c: Context) {
      on = false
      // Asked of the service itself: stopping one that hasn't come up yet is an error to Android.
      try { c.startService(Intent(c, IpodService::class.java)) } catch (e: Exception) { c.stopService(Intent(c, IpodService::class.java)) }
    }

    private fun note(c: Context): Notification = NotificationCompat.Builder(c, CHANNEL)
      .setSmallIcon(R.drawable.ic_stat_esync)
      .setContentTitle("Copying to your iPod")
      .setContentText(if (total > 0) "${minOf(done + 1, total)} of $total · $song" else "Don't unplug it yet")
      .setProgress(total, done, total == 0)
      .setOngoing(true).setOnlyAlertOnce(true).setSilent(true)
      .setCategory(NotificationCompat.CATEGORY_PROGRESS)
      .setContentIntent(PendingIntent.getActivity(c, 1, Intent(c, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE))
      .build()
  }

  private var wake: PowerManager.WakeLock? = null
  private val handler = android.os.Handler(android.os.Looper.getMainLooper())

  /** Songs still on Drive need a fresh sign-in token about every hour, screen on or off. */
  private val driveWatch = object : Runnable {
    override fun run() {
      Thread {
        if (EsyncNative.status().optBoolean("needDriveToken")) handler.post { DriveAuth.silent(this@IpodService) }
      }.start()
      handler.postDelayed(this, 30_000)
    }
  }

  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    try {
      ServiceCompat.startForeground(this, ID, note(this), if (Build.VERSION.SDK_INT >= 29) ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC else 0)
    } catch (e: Exception) {
      // Android said no (its daily limit): the copy goes on while eSync is on screen.
      android.util.Log.w("eSync", "ipod service: $e")
    }
    if (!on) { stopSelf(); return START_NOT_STICKY }
    if (wake == null) {
      wake = (getSystemService(POWER_SERVICE) as PowerManager).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "eSync:ipod")
        .apply { acquire(6 * 60 * 60 * 1000L) }
      handler.post(driveWatch)
    }
    return START_NOT_STICKY
  }

  /** Android allows this kind of work about six hours a day (Android 15 and later). */
  override fun onTimeout(startId: Int, fgsType: Int) {
    EsyncNative.ipodCancel()
    stopSelf()
  }

  override fun onDestroy() {
    handler.removeCallbacks(driveWatch)
    wake?.let { if (it.isHeld) it.release() }
    wake = null
    super.onDestroy()
  }
}
