package dev.rbsync.app

import android.content.Context
import android.os.Bundle
import android.speech.tts.TextToSpeech
import android.speech.tts.UtteranceProgressListener
import android.util.Log
import java.io.File
import java.util.Locale
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

/**
 * The DJ's voice on the phone: Android's own text-to-speech (Google's
 * voices on a Pixel), rendered to WAV files that play in the show like the
 * PC's spoken intros. A British voice when the phone has one, a touch deeper.
 */
object Speech {
  private var tts: TextToSpeech? = null
  private val ready = CountDownLatch(1)
  @Volatile private var ok = false
  private val waiting = ConcurrentHashMap<String, CountDownLatch>()
  private val failed = ConcurrentHashMap<String, String>()

  /** Start the engine early (it takes a moment); safe to call more than once. */
  @Synchronized fun init(context: Context) {
    if (tts != null) return
    tts = TextToSpeech(context.applicationContext) { status ->
      ok = status == TextToSpeech.SUCCESS
      if (ok) setUp()
      ready.countDown()
    }
  }

  private fun setUp() {
    val t = tts ?: return
    try {
      // A British English voice, preferring a good offline one.
      val british = t.voices.orEmpty()
        .filter { it.locale.language == "en" && it.locale.country == "GB" && !it.isNetworkConnectionRequired }
        .maxByOrNull { it.quality }
      if (british != null) t.voice = british else t.language = Locale.UK
      t.setPitch(0.88f)
      t.setSpeechRate(1.02f)
    } catch (e: Throwable) {
      Log.w("eSync", "voice setup", e)
    }
    t.setOnUtteranceProgressListener(object : UtteranceProgressListener() {
      override fun onStart(id: String) {}
      override fun onDone(id: String) { waiting.remove(id)?.countDown() }
      @Deprecated("old API") override fun onError(id: String) { failed[id] = "The phone's voice couldn't speak that."; waiting.remove(id)?.countDown() }
      override fun onError(id: String, code: Int) { failed[id] = "The phone's voice couldn't speak that (error $code)."; waiting.remove(id)?.countDown() }
    })
  }

  /** Blocks until the line is a WAV at `path`. "" when it worked, else why not. */
  fun toFile(text: String, path: String): String {
    if (!ready.await(15, TimeUnit.SECONDS)) return "The phone's voice didn't start."
    val t = tts
    if (!ok || t == null) return "This phone has no text-to-speech voice."
    val id = "dj-" + System.nanoTime()
    val done = CountDownLatch(1)
    waiting[id] = done
    val file = File(path)
    file.parentFile?.mkdirs()
    val r = t.synthesizeToFile(text, Bundle(), file, id)
    if (r != TextToSpeech.SUCCESS) {
      waiting.remove(id)
      return "The phone's voice refused that line."
    }
    if (!done.await(40, TimeUnit.SECONDS)) {
      waiting.remove(id)
      return "The phone's voice took too long."
    }
    return failed.remove(id) ?: if (file.length() > 44) "" else "The phone's voice made no sound."
  }
}
