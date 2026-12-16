package dev.rbsync.app

import android.content.res.ColorStateList
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.view.Gravity
import android.view.WindowManager
import android.widget.Button
import android.widget.LinearLayout
import android.widget.RatingBar
import android.widget.TextView
import androidx.appcompat.app.AppCompatActivity

/**
 * The star slider from the lock screen and the notification ("Rate" next to
 * the star): a small card over the lock screen with five stars to slide
 * across. The new rating is saved as soon as you lift your finger, and the
 * card closes itself a moment later. Nothing here needs the phone unlocked.
 */
class RatingActivity : AppCompatActivity() {
  private val handler = Handler(Looper.getMainLooper())
  private val close = Runnable { finish() }
  private var rel = ""

  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    shown = SystemClock.elapsedRealtime()
    if (Build.VERSION.SDK_INT >= 27) {
      setShowWhenLocked(true)
      setTurnScreenOn(true)
    } else {
      @Suppress("DEPRECATION")
      window.addFlags(WindowManager.LayoutParams.FLAG_SHOW_WHEN_LOCKED or WindowManager.LayoutParams.FLAG_TURN_SCREEN_ON)
    }
    setFinishOnTouchOutside(true)

    val s = EsyncNative.status()
    val title = s.optString("title")
    // The song shown is the one rated, even if the next one starts meanwhile.
    rel = s.optString("rel")
    val artist = s.optString("artist")
    var stars = s.optInt("rating", 0)
    val dp = resources.displayMetrics.density
    val px = { v: Int -> (v * dp).toInt() }

    val label = TextView(this).apply {
      textSize = 15f
      gravity = Gravity.CENTER
      text = starsText(stars)
    }
    val bar = RatingBar(this).apply {
      numStars = 5
      stepSize = 1f
      rating = stars.toFloat()
      setIsIndicator(false)
      val amber = ColorStateList.valueOf(0xFFFFC107.toInt())
      progressTintList = amber
      secondaryProgressTintList = amber
      progressBackgroundTintList = ColorStateList.valueOf(0x66FFFFFF)
      scaleX = 1.25f
      scaleY = 1.25f
      contentDescription = "Stars"
      setOnRatingBarChangeListener { _, r, fromUser ->
        if (!fromUser) return@setOnRatingBarChangeListener
        stars = r.toInt()
        label.text = starsText(stars)
        save(stars)
      }
    }
    val buttons = LinearLayout(this).apply {
      orientation = LinearLayout.HORIZONTAL
      gravity = Gravity.CENTER
      addView(Button(this@RatingActivity, null, android.R.attr.borderlessButtonStyle).apply {
        text = "Clear"
        setOnClickListener {
          bar.rating = 0f
          stars = 0
          label.text = starsText(0)
          save(0)
        }
      })
      addView(Button(this@RatingActivity, null, android.R.attr.borderlessButtonStyle).apply {
        text = "Done"
        setOnClickListener { finish() }
      })
    }
    val card = LinearLayout(this).apply {
      orientation = LinearLayout.VERTICAL
      gravity = Gravity.CENTER_HORIZONTAL
      setPadding(px(24), px(20), px(24), px(12))
      addView(TextView(this@RatingActivity).apply {
        text = title.ifEmpty { "Nothing playing" }
        textSize = 18f
        gravity = Gravity.CENTER
        maxLines = 2
      })
      if (artist.isNotEmpty()) addView(TextView(this@RatingActivity).apply {
        text = artist
        textSize = 14f
        gravity = Gravity.CENTER
        alpha = 0.7f
        maxLines = 1
      })
      addView(bar, LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply {
        topMargin = px(24)
        bottomMargin = px(16)
      })
      addView(label)
      addView(buttons, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply { topMargin = px(8) })
    }
    setContentView(card)
    if (title.isEmpty()) bar.isEnabled = false
  }

  private fun starsText(n: Int) = when (n) {
    0 -> "No stars"
    1 -> "1 star"
    else -> "$n stars"
  }

  /** Save now; close a little later so you can see what you picked. */
  private fun save(stars: Int) {
    val song = rel
    Thread({ if (song.isEmpty()) EsyncNative.rate(stars) else EsyncNative.rateSong(song, stars) }, "esync-rate").start()
    handler.removeCallbacks(close)
    handler.postDelayed(close, 1500)
  }

  override fun onDestroy() {
    handler.removeCallbacks(close)
    super.onDestroy()
  }

  companion object {
    /** When the card last opened (the service checks that it did). */
    @Volatile var shown = 0L
  }
}
