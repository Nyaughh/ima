package dev.lh3k.ima.tracker

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Rect
import android.graphics.drawable.Drawable
import android.util.Base64
import dev.lh3k.ima.tracker.core.Art
import java.io.ByteArrayOutputStream
import java.security.MessageDigest

/**
 * Pictures for sessions, as on the desktop: an app's icon and a track's
 * cover, made small (64 px). Nothing is sent from here; a picture only leaves
 * the phone with a session the engine allowed (see TrackerService.emit).
 */
object Pictures {
  /** Drawn at 32 px on a card; 64 keeps them sharp on a dense screen. */
  private const val SIZE = 64

  /** An app's launcher icon as a PNG, or null if it has none. */
  fun icon(context: Context, pkg: String): Art? {
    val drawable = runCatching { context.packageManager.getApplicationIcon(pkg) }.getOrNull() ?: return null
    return listOf(SIZE, 48, 32).firstNotNullOfOrNull { size ->
      val bitmap = draw(drawable, size)
      encode(bitmap, Bitmap.CompressFormat.PNG, "image/png").also { bitmap.recycle() }
    }
  }

  /** A track's cover as a JPEG, cut to a square from the middle. */
  fun cover(bitmap: Bitmap): Art? {
    if (bitmap.isRecycled || bitmap.width <= 0 || bitmap.height <= 0) return null
    val side = minOf(bitmap.width, bitmap.height)
    val square = Bitmap.createBitmap(SIZE, SIZE, Bitmap.Config.ARGB_8888)
    val from = Rect((bitmap.width - side) / 2, (bitmap.height - side) / 2, (bitmap.width + side) / 2, (bitmap.height + side) / 2)
    Canvas(square).drawBitmap(bitmap, from, Rect(0, 0, SIZE, SIZE), android.graphics.Paint(android.graphics.Paint.FILTER_BITMAP_FLAG))
    return encode(square, Bitmap.CompressFormat.JPEG, "image/jpeg").also { square.recycle() }
  }

  private fun draw(drawable: Drawable, size: Int): Bitmap {
    val bitmap = Bitmap.createBitmap(size, size, Bitmap.Config.ARGB_8888)
    val canvas = Canvas(bitmap)
    val bounds = drawable.bounds
    drawable.setBounds(0, 0, size, size)
    drawable.draw(canvas)
    drawable.bounds = bounds
    return bitmap
  }

  private fun encode(bitmap: Bitmap, format: Bitmap.CompressFormat, mime: String): Art? {
    val out = ByteArrayOutputStream()
    if (!bitmap.compress(format, 85, out)) return null
    val bytes = out.toByteArray()
    return Art.of(mime, bytes, MessageDigest.getInstance("SHA-256").digest(bytes)) { Base64.encodeToString(it, Base64.NO_WRAP) }
  }
}
