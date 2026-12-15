package dev.rbsync.app

import android.content.ContentProvider
import android.content.ContentValues
import android.database.Cursor
import android.net.Uri
import android.os.ParcelFileDescriptor
import java.io.FileNotFoundException

/**
 * Album covers for Android Auto and the system media browser:
 * content://dev.rbsync.app.art/<song path> gives that song's cover as a JPEG.
 * Covers only, read-only; nothing else in the app is reachable through it.
 */
class ArtProvider : ContentProvider() {
  override fun onCreate() = true

  override fun getType(uri: Uri) = "image/jpeg"

  override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor {
    if (mode != "r") throw SecurityException("Covers are read-only")
    val rel = uri.getQueryParameter("rel") ?: throw FileNotFoundException()
    val bytes = EsyncNative.cover(rel) ?: throw FileNotFoundException()
    val (read, write) = ParcelFileDescriptor.createPipe()
    Thread {
      try {
        ParcelFileDescriptor.AutoCloseOutputStream(write).use { it.write(bytes) }
      } catch (e: Exception) { }
    }.start()
    return read
  }

  override fun query(uri: Uri, p: Array<out String>?, s: String?, a: Array<out String>?, o: String?): Cursor? = null
  override fun insert(uri: Uri, values: ContentValues?): Uri? = null
  override fun delete(uri: Uri, s: String?, a: Array<out String>?) = 0
  override fun update(uri: Uri, v: ContentValues?, s: String?, a: Array<out String>?) = 0

  companion object {
    fun uriFor(pkg: String, rel: String): Uri =
      Uri.Builder().scheme("content").authority("$pkg.art").appendPath("cover").appendQueryParameter("rel", rel).build()
  }
}
