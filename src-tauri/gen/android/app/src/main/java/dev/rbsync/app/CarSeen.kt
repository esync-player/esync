package dev.rbsync.app

import android.content.Context

/**
 * Whether Android Auto has ever opened eSync's car screen. It leaves out apps
 * that didn't come from the Play Store until "Unknown sources" is on in its
 * developer settings, and doesn't say so: the song's card still shows, but it
 * can't be opened. A car that connected without ever asking for the menus is
 * how eSync can tell (PhoneCheck).
 */
object CarSeen {
  private fun prefs(c: Context) = c.getSharedPreferences("car", Context.MODE_PRIVATE)

  fun connected(c: Context) = mark(c, "connected")
  fun opened(c: Context) = mark(c, "opened")

  private fun mark(c: Context, k: String) {
    if (!prefs(c).getBoolean(k, false)) prefs(c).edit().putBoolean(k, true).apply()
  }

  fun hidden(c: Context) = prefs(c).getBoolean("connected", false) && !prefs(c).getBoolean("opened", false)
  fun works(c: Context) = prefs(c).getBoolean("opened", false)
}
