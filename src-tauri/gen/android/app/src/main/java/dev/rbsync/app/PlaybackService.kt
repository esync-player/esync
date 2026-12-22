package dev.rbsync.app

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ServiceInfo
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.support.v4.media.MediaBrowserCompat
import android.support.v4.media.MediaDescriptionCompat
import android.support.v4.media.MediaMetadataCompat
import android.support.v4.media.RatingCompat
import android.support.v4.media.session.MediaSessionCompat
import android.support.v4.media.session.PlaybackStateCompat
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import androidx.media.MediaBrowserServiceCompat
import androidx.media.session.MediaButtonReceiver
import org.json.JSONArray
import org.json.JSONObject

/**
 * Keeps eSync playing with the screen off and gives the phone its controls:
 * the notification, the lock screen, Bluetooth and headset buttons, the
 * quick-settings media player and Android Auto. The music itself plays in
 * eSync's own player (Rust); this service follows it (waking only when it
 * changes) and sends it commands.
 *
 * The service outlives the app's screen: Android may close the screen to
 * save memory, and swiping eSync away from Recents only stops the music if
 * it's paused.
 */
class PlaybackService : MediaBrowserServiceCompat() {
  private lateinit var session: MediaSessionCompat
  private lateinit var audio: AudioManager
  private var focus: AudioFocusRequest? = null
  private var wakeLock: PowerManager.WakeLock? = null
  private val handler = Handler(Looper.getMainLooper())
  private var lastRel = ""
  private var lastState = ""
  private var lastRating = -1
  private var cover: Bitmap? = null
  /** The player's latest status, read off the main thread. */
  private var latest = JSONObject()
  private var pausedSince = 0L
  private var resumeAfterFocus = false
  private var resumedAt = 0L
  private var foreground = false
  private var started = false
  @Volatile private var commandAt = 0L
  @Volatile private var alive = true

  private val noisy = object : BroadcastReceiver() {
    // Headphones unplugged or Bluetooth disconnected: pause, don't blast the speaker.
    override fun onReceive(c: Context, i: Intent) {
      if (i.action == AudioManager.ACTION_AUDIO_BECOMING_NOISY) EsyncNative.send("pause")
    }
  }

  private val focusListener = AudioManager.OnAudioFocusChangeListener { change ->
    when (change) {
      // Another app took over for good: pause and let go.
      AudioManager.AUDIOFOCUS_LOSS -> {
        resumeAfterFocus = false
        EsyncNative.send("pause")
        dropFocus()
      }
      // A call, a voice assistant, or a navigation prompt or notification
      // sound: pause fully (never just lower it), then carry on afterwards.
      // (Two sounds close together: the second can arrive before the status
      // shows the music playing again, so a resume we just asked for counts.)
      AudioManager.AUDIOFOCUS_LOSS_TRANSIENT, AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK -> {
        val justResumed = System.currentTimeMillis() - resumedAt < 3000
        if (lastState == "playing" || latest.optString("state") == "playing" || justResumed) resumeAfterFocus = true
        EsyncNative.send("pause")
      }
      AudioManager.AUDIOFOCUS_GAIN -> if (resumeAfterFocus) {
        resumeAfterFocus = false
        resumedAt = System.currentTimeMillis()
        EsyncNative.send("play")
      }
    }
  }

  override fun onCreate() {
    super.onCreate()
    Speech.init(this)
    audio = getSystemService(Context.AUDIO_SERVICE) as AudioManager
    session = MediaSessionCompat(this, "eSync").apply {
      setRatingType(RatingCompat.RATING_5_STARS)
      setCallback(object : MediaSessionCompat.Callback() {
        // Headset, Bluetooth and keyboard media keys, handled here directly so
        // play/pause always toggles (whatever Android thinks the state is).
        override fun onMediaButtonEvent(intent: Intent): Boolean {
          @Suppress("DEPRECATION")
          val key = intent.getParcelableExtra<android.view.KeyEvent>(Intent.EXTRA_KEY_EVENT) ?: return super.onMediaButtonEvent(intent)
          android.util.Log.i("eSync", "media key ${key.keyCode} action ${key.action}")
          if (key.action != android.view.KeyEvent.ACTION_DOWN || key.repeatCount > 0) return true
          when (key.keyCode) {
            android.view.KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE, android.view.KeyEvent.KEYCODE_HEADSETHOOK -> command("toggle")
            android.view.KeyEvent.KEYCODE_MEDIA_PLAY -> command("play")
            android.view.KeyEvent.KEYCODE_MEDIA_PAUSE, android.view.KeyEvent.KEYCODE_MEDIA_STOP -> EsyncNative.send("pause")
            android.view.KeyEvent.KEYCODE_MEDIA_NEXT -> command("next")
            android.view.KeyEvent.KEYCODE_MEDIA_PREVIOUS -> command("prev")
            else -> return super.onMediaButtonEvent(intent)
          }
          return true
        }
        override fun onPlay() = command("play")
        override fun onPause() = EsyncNative.send("pause")
        override fun onSkipToNext() = command("next")
        override fun onSkipToPrevious() = command("prev")
        override fun onStop() = EsyncNative.send("pause")
        override fun onSeekTo(pos: Long) = EsyncNative.send("seek", pos)
        // A song picked from "Up next" on the lock screen or in the car.
        override fun onSkipToQueueItem(id: Long) = EsyncNative.send("jumpid", id)
        override fun onPlayFromMediaId(mediaId: String?, extras: Bundle?) {
          val id = mediaId ?: return
          commandAt = System.currentTimeMillis()
          background { if (ensureReady()) report(EsyncNative.playItem(id)) else report("eSync is still starting up. Try again in a moment.") }
        }
        override fun onPlayFromSearch(query: String?, extras: Bundle?) {
          commandAt = System.currentTimeMillis()
          background { if (ensureReady()) report(EsyncNative.playSearch(query ?: "")) else report("eSync is still starting up. Try again in a moment.") }
        }
        override fun onSetRating(rating: RatingCompat?) {
          val r = rating ?: return
          val stars = if (r.isRated) r.starRating.toInt() else 0
          background { EsyncNative.rate(stars) }
        }
        override fun onCustomAction(action: String?, extras: Bundle?) {
          // The star on the lock screen and notification: five stars, or clear them.
          if (action == ACTION_STAR) background { EsyncNative.rate(if (lastRating >= 5) 0 else 5) }
          // "Rate": the star slider card (Android's media controls have no long press).
          if (action == ACTION_RATE) openRating()
        }
      })
      setSessionActivity(openApp())
      isActive = true
    }
    sessionToken = session.sessionToken
    if (Build.VERSION.SDK_INT >= 26) {
      (getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager)
        .createNotificationChannel(NotificationChannel(CHANNEL, "Playing music", NotificationManager.IMPORTANCE_LOW))
    }
    ContextCompat.registerReceiver(this, noisy, IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY), ContextCompat.RECEIVER_NOT_EXPORTED)
    // Follow the player: wake on every change (and a few times a second while
    // playing, for the position), sleep while it's quiet.
    // Calls into the player never run on the main thread (it may need that
    // thread itself, and Android closes apps whose main thread stalls).
    Thread({
      var seen = 0L
      var coverRel: String? = null
      var queueKey = ""
      while (alive) {
        val s = EsyncNative.status()
        // "Up next" for the lock screen and the car, when the queue or the song changes.
        val qk = "${s.optLong("queueVersion", -1)}:${s.optLong("item", -1)}"
        if (qk != queueKey) {
          queueKey = qk
          val items = queueItems(EsyncNative.queue())
          handler.post { session.setQueue(items); session.setQueueTitle("Up next") }
        }
        val rel = s.optString("rel", "")
        if (rel != coverRel) {
          coverRel = rel
          val c = EsyncNative.cover(rel)?.let { BitmapFactory.decodeByteArray(it, 0, it.size) }
          handler.post { cover = c }
        }
        // Streaming from Drive with the screen off still needs fresh sign-in tokens.
        if (s.optBoolean("needDriveToken")) handler.post { DriveAuth.silent(this) }
        if (alive) handler.post { latest = s; update() }
        val playing = s.optString("state") == "playing"
        seen = EsyncNative.waitChange(seen, if (playing) 1000 else 60_000)
      }
    }, "esync-follow").apply { isDaemon = true }.start()
  }

  private fun background(f: () -> Unit) = Thread(f, "esync-command").start()

  private fun queueItems(a: JSONArray): List<MediaSessionCompat.QueueItem> = (0 until a.length()).map { i ->
    val o = a.getJSONObject(i)
    val d = MediaDescriptionCompat.Builder()
      .setMediaId("queue:${o.optLong("id")}")
      .setTitle(o.optString("title"))
      .setSubtitle(o.optString("artist"))
      .build()
    MediaSessionCompat.QueueItem(d, o.optLong("id"))
  }

  /** Play/next/prev may need the service in the foreground first (car, Bluetooth). */
  private fun command(cmd: String) {
    commandAt = System.currentTimeMillis()
    ensureStarted()
    if (EsyncNative.ready()) EsyncNative.send(cmd)
    else background { if (ensureReady()) EsyncNative.send(cmd) }
  }

  private fun report(error: String) {
    if (error.isEmpty()) {
      handler.post { ensureStarted() }
      return
    }
    handler.post {
      session.setPlaybackState(
        PlaybackStateCompat.Builder(session.controller.playbackState ?: PlaybackStateCompat.Builder().build())
          .setErrorMessage(PlaybackStateCompat.ERROR_CODE_APP_ERROR, error)
          .build()
      )
    }
  }

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    started = true
    commandAt = System.currentTimeMillis()
    if (intent?.action == ACTION_STAR) {
      val stars = if (lastRating >= 5) 0 else 5
      background { EsyncNative.rate(stars) }
    } else {
      MediaButtonReceiver.handleIntent(session, intent)
    }
    // Android needs the notification right away.
    update(force = true)
    return START_NOT_STICKY
  }

  /** Swiped away from Recents: keep the music going, unless it's paused. */
  override fun onTaskRemoved(rootIntent: Intent?) {
    if (lastState != "playing") stopEverything()
    super.onTaskRemoved(rootIntent)
  }

  private fun ensureStarted() {
    if (started) return
    try {
      ContextCompat.startForegroundService(this, Intent(this, PlaybackService::class.java))
      started = true
    } catch (e: Exception) { }
  }

  /** Ask MainActivity to warm up the Rust engine headlessly if Android Auto or a media button woke this process cold. */
  private fun ensureReady(waitMs: Long = 5000L): Boolean {
    if (EsyncNative.ready()) return true
    try {
      startActivity(
        Intent(this, MainActivity::class.java)
          .setAction(MainActivity.ACTION_WARM_ENGINE)
          .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_NO_ANIMATION)
      )
    } catch (e: Exception) {
      return false
    }
    val deadline = System.currentTimeMillis() + waitMs
    while (!EsyncNative.ready() && System.currentTimeMillis() < deadline) {
      try { Thread.sleep(100) } catch (_: InterruptedException) { break }
    }
    return EsyncNative.ready()
  }

  // ------------------------------------------------------------ media browser

  override fun onGetRoot(clientPackageName: String, clientUid: Int, rootHints: Bundle?): BrowserRoot {
    val extras = Bundle().apply {
      putBoolean("android.media.browse.SEARCH_SUPPORTED", true)
      putInt("android.media.browse.CONTENT_STYLE_BROWSABLE_HINT", 1)
      putInt("android.media.browse.CONTENT_STYLE_PLAYABLE_HINT", 1)
    }
    return BrowserRoot("root", extras)
  }

  override fun onLoadChildren(parentId: String, result: Result<MutableList<MediaBrowserCompat.MediaItem>>) {
    result.detach()
    background {
      val items = if (!ensureReady()) notRunning() else toItems(EsyncNative.browse(parentId))
      result.sendResult(items)
    }
  }

  override fun onSearch(query: String, extras: Bundle?, result: Result<MutableList<MediaBrowserCompat.MediaItem>>) {
    result.detach()
    background { result.sendResult(if (!ensureReady()) notRunning() else toItems(EsyncNative.search(query))) }
  }

  private fun notRunning(): MutableList<MediaBrowserCompat.MediaItem> = mutableListOf(
    MediaBrowserCompat.MediaItem(
      MediaDescriptionCompat.Builder().setMediaId("none").setTitle("Open eSync on your phone").setSubtitle("Your music shows up here once eSync has started").build(),
      MediaBrowserCompat.MediaItem.FLAG_BROWSABLE
    )
  )

  private fun toItems(a: JSONArray): MutableList<MediaBrowserCompat.MediaItem> {
    val out = mutableListOf<MediaBrowserCompat.MediaItem>()
    for (i in 0 until a.length()) {
      val o: JSONObject = a.optJSONObject(i) ?: continue
      var flags = 0
      if (o.optBoolean("playable")) flags = flags or MediaBrowserCompat.MediaItem.FLAG_PLAYABLE
      if (o.optBoolean("browsable")) flags = flags or MediaBrowserCompat.MediaItem.FLAG_BROWSABLE
      val d = MediaDescriptionCompat.Builder()
        .setMediaId(o.optString("id"))
        .setTitle(o.optString("title"))
        .setSubtitle(o.optString("subtitle"))
      val art = o.optString("art", "")
      if (art.isNotEmpty() && art != "null") d.setIconUri(ArtProvider.uriFor(packageName, art))
      if (o.optBoolean("grid")) {
        d.setExtras(Bundle().apply {
          putInt("android.media.browse.CONTENT_STYLE_BROWSABLE_HINT", 2)
          putInt("android.media.browse.CONTENT_STYLE_PLAYABLE_HINT", 2)
        })
      }
      out.add(MediaBrowserCompat.MediaItem(d.build(), flags))
    }
    return out
  }

  // ---------------------------------------------------------- now playing

  private fun openApp(): PendingIntent = PendingIntent.getActivity(
    this, 0, Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
    PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
  )

  private fun update(force: Boolean = false) {
    val s = latest
    val state = s.optString("state", "stopped")
    val rel = s.optString("rel", "")
    val rating = s.optInt("rating", 0)
    val playing = state == "playing"
    if (rel != lastRel || rating != lastRating) {
      lastRel = rel
      lastRating = rating
      session.setMetadata(
        MediaMetadataCompat.Builder()
          .putString(MediaMetadataCompat.METADATA_KEY_MEDIA_ID, "song:$rel")
          .putString(MediaMetadataCompat.METADATA_KEY_TITLE, s.optString("title"))
          .putString(MediaMetadataCompat.METADATA_KEY_ARTIST, s.optString("artist"))
          .putString(MediaMetadataCompat.METADATA_KEY_ALBUM, s.optString("album"))
          .putLong(MediaMetadataCompat.METADATA_KEY_DURATION, s.optLong("duration"))
          .putBitmap(MediaMetadataCompat.METADATA_KEY_ALBUM_ART, cover)
          .putRating(MediaMetadataCompat.METADATA_KEY_USER_RATING,
            if (rating > 0) RatingCompat.newStarRating(RatingCompat.RATING_5_STARS, rating.toFloat()) else RatingCompat.newUnratedRating(RatingCompat.RATING_5_STARS))
          .build()
      )
      lastState = ""
    }
    session.setPlaybackState(
      PlaybackStateCompat.Builder()
        .setActions(
          PlaybackStateCompat.ACTION_PLAY or PlaybackStateCompat.ACTION_PAUSE or PlaybackStateCompat.ACTION_PLAY_PAUSE or
            PlaybackStateCompat.ACTION_SKIP_TO_NEXT or PlaybackStateCompat.ACTION_SKIP_TO_PREVIOUS or
            PlaybackStateCompat.ACTION_SEEK_TO or PlaybackStateCompat.ACTION_STOP or PlaybackStateCompat.ACTION_SET_RATING or
            PlaybackStateCompat.ACTION_PLAY_FROM_MEDIA_ID or PlaybackStateCompat.ACTION_PLAY_FROM_SEARCH or
            PlaybackStateCompat.ACTION_SKIP_TO_QUEUE_ITEM
        )
        .setActiveQueueItemId(s.optLong("item", MediaSessionCompat.QueueItem.UNKNOWN_ID.toLong()))
        .addCustomAction(
          PlaybackStateCompat.CustomAction.Builder(ACTION_STAR, if (rating >= 5) "Clear stars" else "Five stars",
            if (rating >= 5) R.drawable.ic_star else R.drawable.ic_star_outline).build()
        )
        .apply {
          // Not in the car: the slider opens on the phone's screen.
          if (!inCar()) addCustomAction(
            PlaybackStateCompat.CustomAction.Builder(ACTION_RATE, if (rating > 0) "Rate ($rating)" else "Rate", R.drawable.ic_star_half).build()
          )
        }
        .setState(
          when (state) { "playing" -> PlaybackStateCompat.STATE_PLAYING; "paused" -> PlaybackStateCompat.STATE_PAUSED; else -> PlaybackStateCompat.STATE_STOPPED },
          s.optLong("position"), if (playing) 1f else 0f
        )
        .build()
    )
    if (state != lastState || force) {
      lastState = state
      if (playing) {
        pausedSince = 0
        ensureStarted()
        takeFocus()
        holdWake(true)
      } else {
        if (pausedSince == 0L) pausedSince = System.currentTimeMillis()
        // Paused for a notification or a call: stay awake so a song still
        // coming from Drive keeps downloading and the music comes back.
        holdWake(resumeAfterFocus)
      }
      if (started) notifyNow(s.optString("title"), s.optString("artist"), playing, rating)
    }
    // Nothing playing for 10 minutes (or nothing at all): get out of the way.
    // (Android Auto keeps the browser part going while it's connected.)
    // A long call still gets the music back afterwards.
    if (started && !playing && !force && !resumeAfterFocus && System.currentTimeMillis() - commandAt > 15_000 && (state == "stopped" || System.currentTimeMillis() - pausedSince > 10 * 60 * 1000)) {
      leaveForeground()
    }
  }

  private fun inCar(): Boolean =
    (getSystemService(Context.UI_MODE_SERVICE) as android.app.UiModeManager).currentModeType == android.content.res.Configuration.UI_MODE_TYPE_CAR

  private fun ratingIntent(): PendingIntent = PendingIntent.getActivity(
    this, 8, Intent(this, RatingActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
    PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
  )

  /**
   * Open the star slider. Android may not let a background app open a
   * screen from a media-control tap; if the card hasn't appeared after a
   * second, a notification offers it instead (tapping that always works).
   */
  private fun openRating() {
    val before = RatingActivity.shown
    handler.post {
      try {
        startActivity(Intent(this, RatingActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_NO_ANIMATION))
      } catch (e: Exception) {
        // Shown below instead.
      }
      handler.postDelayed({
        if (RatingActivity.shown == before) {
          val nm = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
          if (Build.VERSION.SDK_INT >= 26) nm.createNotificationChannel(NotificationChannel(RATE_CHANNEL, "Rate the song", NotificationManager.IMPORTANCE_HIGH))
          nm.notify(RATE_ID, NotificationCompat.Builder(this, RATE_CHANNEL)
            .setSmallIcon(R.drawable.ic_star_half)
            .setColor(0xFFE1062C.toInt())
            .setContentTitle("Rate this song")
            .setContentText(latest.optString("title"))
            .setContentIntent(ratingIntent())
            .setAutoCancel(true)
            .setTimeoutAfter(30_000)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
            .build())
        }
      }, 1000)
    }
  }

  private fun notifyNow(title: String, artist: String, playing: Boolean, rating: Int) {
    val action = { icon: Int, label: String, a: Long ->
      NotificationCompat.Action(icon, label, MediaButtonReceiver.buildMediaButtonPendingIntent(this, a))
    }
    val star = NotificationCompat.Action(
      if (rating >= 5) R.drawable.ic_star else R.drawable.ic_star_outline,
      if (rating >= 5) "Clear stars" else "Five stars",
      PendingIntent.getService(this, 7, Intent(this, PlaybackService::class.java).setAction(ACTION_STAR), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
    )
    val n = NotificationCompat.Builder(this, CHANNEL)
      .setSmallIcon(R.drawable.ic_stat_esync)
      .setColor(0xFFE1062C.toInt()) // eSync crimson
      .setContentTitle(title.ifEmpty { "eSync" })
      .setContentText(artist)
      .setLargeIcon(cover)
      .setContentIntent(openApp())
      .setDeleteIntent(MediaButtonReceiver.buildMediaButtonPendingIntent(this, PlaybackStateCompat.ACTION_STOP))
      .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
      .setOnlyAlertOnce(true)
      .setSilent(true)
      .addAction(action(android.R.drawable.ic_media_previous, "Previous", PlaybackStateCompat.ACTION_SKIP_TO_PREVIOUS))
      .addAction(
        if (playing) action(android.R.drawable.ic_media_pause, "Pause", PlaybackStateCompat.ACTION_PAUSE)
        else action(android.R.drawable.ic_media_play, "Play", PlaybackStateCompat.ACTION_PLAY)
      )
      .addAction(action(android.R.drawable.ic_media_next, "Next", PlaybackStateCompat.ACTION_SKIP_TO_NEXT))
      .addAction(star)
      .addAction(NotificationCompat.Action(R.drawable.ic_star_half, "Rate", ratingIntent()))
      .setStyle(androidx.media.app.NotificationCompat.MediaStyle().setMediaSession(session.sessionToken).setShowActionsInCompactView(0, 1, 2))
      .build()
    if (!foreground) {
      try {
        if (Build.VERSION.SDK_INT >= 29) startForeground(ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK)
        else startForeground(ID, n)
        foreground = true
      } catch (e: Exception) {
        // Not allowed from the background on newer Android; try again on the next change.
      }
    } else {
      (getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager).notify(ID, n)
    }
  }

  /** Paused a long time: drop the notification and the foreground, keep the session for the car. */
  private fun leaveForeground() {
    if (foreground) {
      if (Build.VERSION.SDK_INT >= 24) stopForeground(STOP_FOREGROUND_REMOVE) else @Suppress("DEPRECATION") stopForeground(true)
      foreground = false
    }
    dropFocus()
    started = false
    stopSelf()
  }

  private fun stopEverything() {
    EsyncNative.send("pause")
    leaveForeground()
  }

  private fun takeFocus() {
    if (Build.VERSION.SDK_INT < 26 || focus != null) return
    val req = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
      .setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build())
      .setOnAudioFocusChangeListener(focusListener)
      // Tell Android not to lower the music itself: eSync pauses instead.
      .setWillPauseWhenDucked(true)
      .build()
    if (audio.requestAudioFocus(req) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED) focus = req
  }

  private fun dropFocus() {
    val f = focus ?: return
    if (Build.VERSION.SDK_INT >= 26) audio.abandonAudioFocusRequest(f)
    focus = null
  }

  private fun holdWake(on: Boolean) {
    if (wakeLock == null) {
      wakeLock = (getSystemService(Context.POWER_SERVICE) as PowerManager)
        .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "eSync:playback").apply { setReferenceCounted(false) }
    }
    val w = wakeLock ?: return
    if (on) w.acquire(6 * 60 * 60 * 1000L) else if (w.isHeld) w.release()
  }

  override fun onDestroy() {
    alive = false
    try { unregisterReceiver(noisy) } catch (e: Exception) { }
    dropFocus()
    holdWake(false)
    session.isActive = false
    session.release()
    super.onDestroy()
  }

  companion object {
    private const val CHANNEL = "playback"
    private const val ID = 1
    const val ACTION_STAR = "dev.rbsync.app.STAR"
    const val ACTION_RATE = "dev.rbsync.app.RATE"
    private const val RATE_CHANNEL = "rate"
    private const val RATE_ID = 2

    fun start(ctx: Context) {
      try {
        ContextCompat.startForegroundService(ctx, Intent(ctx, PlaybackService::class.java))
      } catch (e: Exception) {
        // Not allowed from the background on newer Android; the app starts it next time it's open.
      }
    }
  }
}
