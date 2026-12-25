package dev.rbsync.app

import org.json.JSONObject

/** eSync's player, in the app's Rust library (see src-tauri/src/android.rs). */
object EsyncNative {
  private val loaded: Boolean = try {
    System.loadLibrary("rockbox_sync_lib")
    try { nativeHello() } catch (e: Throwable) { }
    true
  } catch (e: Throwable) {
    false
  }

  @JvmStatic private external fun nativeHello()
  @JvmStatic private external fun nativeStatus(): String
  @JvmStatic private external fun nativeCommand(cmd: String, arg: Long): String
  @JvmStatic private external fun nativeArt(rel: String): String
  @JvmStatic private external fun nativeArtBytes(rel: String): ByteArray?
  @JvmStatic private external fun nativeSetDriveToken(token: String, secs: Long)
  @JvmStatic private external fun nativeOauthRedirect(url: String)
  @JvmStatic private external fun nativeWaitChange(seen: Long, timeoutMs: Long): Long
  @JvmStatic private external fun nativeBrowse(parent: String): String
  @JvmStatic private external fun nativeSearch(query: String): String
  @JvmStatic private external fun nativePlayItem(id: String): String
  @JvmStatic private external fun nativePlaySearch(query: String): String
  @JvmStatic private external fun nativeRate(stars: Long)
  @JvmStatic private external fun nativeRateSong(rel: String, stars: Long)
  @JvmStatic private external fun nativeQueue(): String
  @JvmStatic private external fun nativeOpenWindow()
  @JvmStatic private external fun nativeIpodCancel()

  /** Called from Rust (android.rs): the DJ's line, spoken into a WAV. "" when it worked. */
  @JvmStatic fun speakToFile(text: String, path: String): String = Speech.toFile(text, path)

  // Called from Rust (phone_ipod.rs) for the iPod on the USB port. Each
  // answers "=" and its result when it worked, else what went wrong.
  private fun answer(f: () -> String): String = try { "=" + f() } catch (e: Throwable) { e.message?.takeIf { it.isNotEmpty() && !it.startsWith("=") } ?: e.toString() }

  @JvmStatic fun ipodState(): String = answer { Ipod.state().toString() }
  @JvmStatic fun ipodList(rel: String): String = answer { Ipod.list(rel) }
  @JvmStatic fun ipodMake(parent: String, name: String, dir: Boolean): String = answer { Ipod.make(parent, name, dir); "" }
  @JvmStatic fun ipodRename(rel: String, name: String): String = answer { Ipod.rename(rel, name); "" }
  @JvmStatic fun ipodDelete(rel: String): String = answer { Ipod.delete(rel); "" }
  @JvmStatic fun ipodOpen(rel: String, write: Boolean): String = answer { Ipod.open(rel, write).toString() }
  /** Copying began ("start"), moved on ("song"), or ended ("stop"). */
  @JvmStatic fun ipodCopying(what: String, song: String, done: Int, total: Int): String = answer { Ipod.copying(what, song, done, total); "" }

  /** Stop copying to the iPod after the song in hand. */
  fun ipodCancel() {
    if (loaded) try { nativeIpodCancel() } catch (e: Throwable) { }
  }

  /** The player is running (the app has started at least once in this process). */
  fun ready(): Boolean = status().has("state")

  /** Gives the screen that just opened its page. Waits for the player to start; not for the main thread. */
  fun openWindow() {
    if (loaded) try { nativeOpenWindow() } catch (e: Throwable) { android.util.Log.e("eSync", "no window", e) }
  }

  /** Blocks until the player changes (or the timeout, 0 = none); returns the new change number. */
  fun waitChange(seen: Long, timeoutMs: Long): Long =
    if (!loaded) { Thread.sleep(1000); seen } else try { nativeWaitChange(seen, timeoutMs) } catch (e: Throwable) { Thread.sleep(1000); seen }

  private fun list(json: String): org.json.JSONArray = try { org.json.JSONArray(json) } catch (e: Throwable) { org.json.JSONArray() }

  /** Media browser items: id, title, subtitle, playable, browsable, art (a song path), grid, group (heading), icon. */
  fun browse(parent: String): org.json.JSONArray = if (!loaded) org.json.JSONArray() else try { list(nativeBrowse(parent)) } catch (e: Throwable) { org.json.JSONArray() }

  fun search(query: String): org.json.JSONArray = if (!loaded) org.json.JSONArray() else try { list(nativeSearch(query)) } catch (e: Throwable) { org.json.JSONArray() }

  /** "" when it played, otherwise what went wrong. */
  fun playItem(id: String): String = if (!loaded) "eSync isn't running." else try { nativePlayItem(id) } catch (e: Throwable) { e.toString() }

  fun playSearch(query: String): String = if (!loaded) "eSync isn't running." else try { nativePlaySearch(query) } catch (e: Throwable) { e.toString() }

  /** "Up next": the song playing, then what follows ({id, title, artist, rel}). */
  fun queue(): org.json.JSONArray = if (!loaded) org.json.JSONArray() else try { list(nativeQueue()) } catch (e: Throwable) { org.json.JSONArray() }

  fun rate(stars: Int) {
    if (loaded) try { nativeRate(stars.toLong()) } catch (e: Throwable) { }
  }

  /** Stars for one song (its library path), whatever is playing now. */
  fun rateSong(rel: String, stars: Int) {
    if (loaded) try { nativeRateSong(rel, stars.toLong()) } catch (e: Throwable) { }
  }

  /** The sign-in page's answer (Dropbox, OneDrive), to finish signing in. */
  fun oauthRedirect(url: String) {
    if (loaded) try { nativeOauthRedirect(url) } catch (e: Throwable) { }
  }

  fun setDriveToken(token: String, secs: Long) {
    if (loaded) try { nativeSetDriveToken(token, secs) } catch (e: Throwable) { }
  }

  /** state (playing/paused/stopped), item, rel, title, artist, album, position, duration (ms). */
  fun status(): JSONObject =
    if (!loaded) JSONObject() else try { JSONObject(nativeStatus()) } catch (e: Throwable) { JSONObject() }

  /** Commands run in order on their own thread, never on the main thread. */
  private val commands = java.util.concurrent.Executors.newSingleThreadExecutor()

  fun send(cmd: String, arg: Long = 0) {
    android.util.Log.i("eSync", "command $cmd (library loaded: $loaded)")
    if (loaded) commands.execute { try { android.util.Log.i("eSync", nativeCommand(cmd, arg)) } catch (e: Throwable) { android.util.Log.e("eSync", "command $cmd failed", e) } }
  }

  /** The cover as JPEG bytes, or null. */
  fun cover(rel: String): ByteArray? {
    if (!loaded || rel.isEmpty()) return null
    return try {
      nativeArtBytes(rel)?.takeIf { it.isNotEmpty() }
    } catch (e: Throwable) { null }
  }
}
