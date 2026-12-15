package dev.rbsync.app

import android.app.Activity
import android.content.Context
import androidx.activity.result.ActivityResultLauncher
import androidx.activity.result.IntentSenderRequest
import com.google.android.gms.auth.api.identity.AuthorizationRequest
import com.google.android.gms.auth.api.identity.AuthorizationResult
import com.google.android.gms.auth.api.identity.Identity
import com.google.android.gms.common.api.Scope

/**
 * Google Drive sign-in. Google's own sign-in screen hands back a short-lived
 * access token, which goes straight to the Rust side (drive.rs). Nothing is
 * stored here: Google remembers the yes, so later tokens come silently.
 */
object DriveAuth {
  private val request = AuthorizationRequest.builder()
    .setRequestedScopes(listOf(Scope("https://www.googleapis.com/auth/drive")))
    .build()

  @Volatile private var asking = false
  @Volatile var lastError: String = ""
    private set

  private fun hand(result: AuthorizationResult): Boolean {
    val token = result.accessToken ?: return false
    // Google's tokens last an hour; refresh a little early.
    EsyncNative.setDriveToken(token, 3300)
    lastError = ""
    return true
  }

  /** A token without showing anything. Returns false through [done] if the person must say yes first. */
  fun silent(context: Context, done: (Boolean) -> Unit = {}) {
    if (asking) return done(false)
    asking = true
    Identity.getAuthorizationClient(context).authorize(request)
      .addOnSuccessListener { r ->
        asking = false
        done(if (r.hasResolution()) false else hand(r))
      }
      .addOnFailureListener { e ->
        asking = false
        lastError = e.message ?: "Google sign-in failed"
        done(false)
      }
  }

  /** Shows Google's account and permission screens when needed. */
  fun interactive(activity: Activity, launcher: ActivityResultLauncher<IntentSenderRequest>) {
    Identity.getAuthorizationClient(activity).authorize(request)
      .addOnSuccessListener { r ->
        val pi = r.pendingIntent
        if (r.hasResolution() && pi != null) {
          launcher.launch(IntentSenderRequest.Builder(pi.intentSender).build())
        } else {
          hand(r)
        }
      }
      .addOnFailureListener { e -> lastError = e.message ?: "Google sign-in failed" }
  }

  /** The answer from Google's screens. */
  fun finish(activity: Activity, data: android.content.Intent?) {
    try {
      hand(Identity.getAuthorizationClient(activity).getAuthorizationResultFromIntent(data))
    } catch (e: Exception) {
      lastError = e.message ?: "Google sign-in was cancelled"
    }
  }
}
