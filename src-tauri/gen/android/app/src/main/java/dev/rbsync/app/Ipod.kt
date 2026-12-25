package dev.rbsync.app

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.hardware.usb.UsbConstants
import android.hardware.usb.UsbManager
import android.net.Uri
import android.os.Build
import android.os.SystemClock
import android.os.storage.StorageManager
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import android.provider.Settings
import org.json.JSONArray
import org.json.JSONObject

/**
 * The iPod on the phone's USB port. A Rockbox iPod is a USB drive, and
 * Android gives apps no folder path for those: the person picks the drive
 * once in Android's own file picker, and everything after goes through that
 * permission. Rust (phone_ipod.rs) does the copying and calls the functions
 * here for each file. Paths are relative to the iPod's top folder.
 */
object Ipod {
  private const val ANY = "application/octet-stream"
  private const val STORAGE = "com.android.externalstorage.documents"

  @Volatile private var app: Context? = null
  /** The iPod's top folder, as Android's file provider names it. */
  @Volatile private var tree: Uri? = null
  @Volatile var error: String = ""
    private set
  private var usbSince = 0L

  fun init(c: Context) { app = c.applicationContext }

  // ------------------------------------------------------------- finding it

  /** Something on the cable that could be an iPod: a USB drive, or Apple's or Rockbox's own number. */
  private fun onCable(c: Context): Boolean = try {
    (c.getSystemService(Context.USB_SERVICE) as UsbManager).deviceList.values.any { d ->
      d.vendorId == 0x05AC || (d.vendorId == 0x1209 && d.productId == 0x0001) ||
        (0 until d.interfaceCount).any { d.getInterface(it).interfaceClass == UsbConstants.USB_CLASS_MASS_STORAGE }
    }
  } catch (e: Exception) { false }

  /** For phone_ipod.rs's Seen. */
  @Synchronized
  fun state(): JSONObject {
    val c = app ?: return JSONObject()
    val usb = onCable(c)
    val now = SystemClock.elapsedRealtime()
    if (!usb) { usbSince = 0; error = "" } else if (usbSince == 0L) usbSince = now
    val drives = JSONArray()
    try {
      for (v in (c.getSystemService(Context.STORAGE_SERVICE) as StorageManager).storageVolumes) {
        if (v.isRemovable && !v.isPrimary) drives.put(v.state)
      }
    } catch (e: Exception) { }
    return JSONObject().put("usb", usb).put("usbSecs", if (usb) (now - usbSince) / 1000 else 0)
      .put("drives", drives).put("open", find(c)).put("error", error)
  }

  private fun top(t: Uri): Uri = DocumentsContract.buildDocumentUriUsingTree(t, DocumentsContract.getTreeDocumentId(t))

  /** An iPod eSync was allowed to open before, or just now, that's here at the moment. */
  private fun find(c: Context): Boolean {
    tree?.let { if (isIpod(it)) return true }
    val t = c.contentResolver.persistedUriPermissions
      .filter { it.isWritePermission && it.uri.authority == STORAGE && DocumentsContract.isTreeUri(it.uri) }
      .map { it.uri }.firstOrNull { isIpod(it) }
    tree = t
    return t != null
  }

  private fun isIpod(t: Uri): Boolean = kind(t, ".rockbox") == Document.MIME_TYPE_DIR

  /** What's at a path: its type, or null when there's nothing (or no iPod). */
  private fun kind(t: Uri, rel: String): String? = try {
    app!!.contentResolver.query(uri(t, rel), arrayOf(Document.COLUMN_MIME_TYPE), null, null, null)
      ?.use { if (it.moveToFirst()) it.getString(0) else null }
  } catch (e: Exception) { null }

  /** Android's picker, opened at the USB drive where the phone can do that. */
  fun pickIntent(c: Context): Intent {
    if (Build.VERSION.SDK_INT >= 29) try {
      val v = (c.getSystemService(Context.STORAGE_SERVICE) as StorageManager).storageVolumes
        .lastOrNull { it.isRemovable && !it.isPrimary && it.state == android.os.Environment.MEDIA_MOUNTED }
      if (v != null) return v.createOpenDocumentTreeIntent()
    } catch (e: Exception) { }
    return Intent(Intent.ACTION_OPEN_DOCUMENT_TREE)
  }

  /** The person's choice in the picker. */
  fun picked(c: Context, t: Uri?) {
    error = ""
    if (t == null) return
    val flags = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
    val id = try { DocumentsContract.getTreeDocumentId(t) } catch (e: Exception) { "" }
    if (t.authority != STORAGE || !id.endsWith(":")) {
      error = "That's a folder, not the whole iPod. Try again, and pick the iPod itself in the menu at the top left."
      return
    }
    try { c.contentResolver.takePersistableUriPermission(t, flags) } catch (e: Exception) {
      error = "Android didn't let eSync open it. Try again."
      return
    }
    if (isIpod(t)) {
      tree = t
    } else {
      try { c.contentResolver.releasePersistableUriPermission(t, flags) } catch (e: Exception) { }
      error = "There's no Rockbox on that drive, so eSync left it alone. Pick your iPod."
    }
  }

  fun copying(what: String, song: String, done: Int, total: Int) {
    val c = app ?: return
    when (what) {
      "start" -> IpodService.start(c)
      "song" -> IpodService.progress(c, done, total, song)
      else -> IpodService.stop(c)
    }
  }

  /** Android's storage screen, where drives are ejected. */
  fun openStorageSettings(a: Activity) {
    for (i in listOf(Settings.ACTION_INTERNAL_STORAGE_SETTINGS, Settings.ACTION_MEMORY_CARD_SETTINGS, Settings.ACTION_SETTINGS)) {
      try { a.startActivity(Intent(i)); return } catch (e: Exception) { }
    }
  }

  // ------------------------------------------------------- for phone_ipod.rs

  private fun uri(t: Uri, rel: String): Uri = DocumentsContract.buildDocumentUriUsingTree(t, DocumentsContract.getTreeDocumentId(t) + rel)

  private fun at(rel: String): Uri = uri(tree ?: throw IllegalStateException("The iPod was disconnected."), rel)

  private fun nameOf(u: Uri): String = DocumentsContract.getDocumentId(u).substringAfter(':').substringAfterLast('/')

  /** A folder's contents as JSON, or "" when there's no such folder. */
  fun list(rel: String): String {
    if (kind(tree ?: return "", rel) != Document.MIME_TYPE_DIR) return ""
    val u = DocumentsContract.buildChildDocumentsUriUsingTree(tree, DocumentsContract.getDocumentId(at(rel)))
    val out = JSONArray()
    val c = app!!.contentResolver.query(u, arrayOf(Document.COLUMN_DISPLAY_NAME, Document.COLUMN_SIZE, Document.COLUMN_MIME_TYPE), null, null, null) ?: return ""
    c.use {
      while (it.moveToNext()) {
        out.put(JSONObject().put("name", it.getString(0) ?: continue).put("size", it.getLong(1)).put("dir", it.getString(2) == Document.MIME_TYPE_DIR))
      }
    }
    return out.toString()
  }

  /** New file or folder. Android may pick another name ("x (1)"); that counts as failing. */
  fun make(parent: String, name: String, dir: Boolean) {
    val r = app!!.contentResolver
    val u = DocumentsContract.createDocument(r, at(parent), if (dir) Document.MIME_TYPE_DIR else ANY, name)
      ?: throw IllegalStateException("The iPod didn't take a new ${if (dir) "folder" else "file"}.")
    if (nameOf(u) != name) {
      try { DocumentsContract.deleteDocument(r, u) } catch (e: Exception) { }
      throw IllegalStateException("The iPod already has \"$name\", or can't use that name.")
    }
  }

  fun rename(rel: String, name: String) {
    val r = app!!.contentResolver
    val from = at(rel)
    val u = DocumentsContract.renameDocument(r, from, name) ?: from
    if (nameOf(u) != name) {
      // Taken: put it back under its own name.
      try { DocumentsContract.renameDocument(r, u, rel.substringAfterLast('/')) } catch (e: Exception) { }
      throw IllegalStateException("The iPod already has \"$name\", or can't use that name.")
    }
  }

  fun delete(rel: String) {
    if (!DocumentsContract.deleteDocument(app!!.contentResolver, at(rel))) throw IllegalStateException("The iPod wouldn't delete $rel.")
  }

  /** The open file's number, which Rust owns (and closes) from here on. */
  fun open(rel: String, write: Boolean): Int =
    (app!!.contentResolver.openFileDescriptor(at(rel), if (write) "rw" else "r") ?: throw IllegalStateException("The iPod wouldn't open $rel.")).detachFd()
}
