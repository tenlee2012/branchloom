package app.branchloom.mobile

import android.content.Intent
import android.content.res.Configuration
import android.graphics.Color
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.OpenableColumns
import android.view.View
import android.view.ViewGroup
import android.webkit.WebView
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import org.json.JSONObject
import java.io.File
import java.util.UUID

class MainActivity : TauriActivity() {
  // The navigation drawer adds a same-page entry so Back closes it first.
  override val handleBackNavigation: Boolean = true

  override fun onCreate(savedInstanceState: Bundle?) {
    applySystemBarStyle()
    stageIncomingArchiveIntent(intent, notifyWebView = false)
    super.onCreate(savedInstanceState)
  }

  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    setIntent(intent)
    stageIncomingArchiveIntent(intent, notifyWebView = true)
  }

  override fun onResume() {
    super.onResume()
    applySystemBarStyle()
  }

  override fun onConfigurationChanged(newConfig: Configuration) {
    super.onConfigurationChanged(newConfig)
    applySystemBarStyle()
  }

  private fun applySystemBarStyle() {
    // The web UI uses a light paper palette, including when Android is in dark mode.
    // SystemBarStyle.light keeps the clock and system icons dark on that background.
    enableEdgeToEdge(
      statusBarStyle = SystemBarStyle.light(Color.TRANSPARENT, Color.BLACK),
      navigationBarStyle = SystemBarStyle.light(Color.rgb(255, 253, 248), Color.BLACK),
    )
    WindowCompat.getInsetsController(window, window.decorView)
      .show(WindowInsetsCompat.Type.statusBars())
  }

  private fun stageIncomingArchiveIntent(incoming: Intent?, notifyWebView: Boolean) {
    if (incoming == null) return
    val uri = extractArchiveUri(incoming) ?: return
    val displayName = resolveDisplayName(uri)
    val mimeType = incoming.type ?: contentResolver.getType(uri)
    val hasBlpName = displayName.lowercase().endsWith(".blp")
    val hasBlpMime = mimeType.equals("application/vnd.branchloom.project+zip", ignoreCase = true)
    if (!hasBlpName && !hasBlpMime) return

    val inbox = File(cacheDir, "open-inbox")
    if (!inbox.exists() && !inbox.mkdirs()) return
    val token = UUID.randomUUID().toString()
    val stagedBlp = File(inbox, "$token.blp")
    val stagedMetaTmp = File(inbox, "$token.json.tmp")
    val stagedMeta = File(inbox, "$token.json")

    try {
      contentResolver.openInputStream(uri)?.use { input ->
        stagedBlp.outputStream().use { output ->
          input.copyTo(output)
        }
      } ?: return
      if (!hasZipMagic(stagedBlp)) {
        stagedBlp.delete()
        return
      }
      val payload = JSONObject()
        .put("path", stagedBlp.absolutePath)
        .put("displayName", if (hasBlpName) displayName else "$displayName.blp")
        .toString()
      stagedMetaTmp.writeText(payload, Charsets.UTF_8)
      if (!stagedMetaTmp.renameTo(stagedMeta)) {
        stagedMetaTmp.delete()
        stagedBlp.delete()
        return
      }
      if (notifyWebView) {
        runOnUiThread {
          findWebView(window.decorView)?.evaluateJavascript(
            "window.dispatchEvent(new CustomEvent('branchloom:open-archive-hint'))",
            null,
          )
        }
      }
    } catch (_: Exception) {
      stagedMetaTmp.delete()
      stagedMeta.delete()
      stagedBlp.delete()
    }
  }

  @Suppress("DEPRECATION")
  private fun extractArchiveUri(incoming: Intent): Uri? {
    return when (incoming.action) {
      Intent.ACTION_VIEW -> incoming.data
      Intent.ACTION_SEND -> {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
          incoming.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
        } else {
          incoming.getParcelableExtra(Intent.EXTRA_STREAM)
        }
      }
      else -> null
    }
  }

  private fun resolveDisplayName(uri: Uri): String {
    try {
      contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { cursor ->
        if (cursor.moveToFirst()) {
          val index = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
          if (index >= 0) {
            val value = cursor.getString(index)?.trim()
            if (!value.isNullOrEmpty()) return value.substringAfterLast('/').substringAfterLast('\\')
          }
        }
      }
    } catch (_: Exception) {
      // Fallback to URI segment below.
    }
    val segment = uri.lastPathSegment?.trim().orEmpty()
    val leaf = segment.substringAfterLast('/').substringAfterLast('\\').substringAfterLast(':')
    return if (leaf.isNotEmpty()) leaf else "project.blp"
  }

  private fun hasZipMagic(file: File): Boolean {
    if (file.length() < 4) return false
    val header = ByteArray(4)
    file.inputStream().use { input ->
      if (input.read(header) != 4) return false
    }
    return header[0] == 0x50.toByte() && header[1] == 0x4B.toByte()
  }

  private fun findWebView(view: View?): WebView? {
    if (view is WebView) return view
    if (view is ViewGroup) {
      for (index in 0 until view.childCount) {
        val found = findWebView(view.getChildAt(index))
        if (found != null) return found
      }
    }
    return null
  }
}
