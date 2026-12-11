package dev.lh3k.ima.tracker

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.net.ConnectivityManager
import android.os.Build
import org.json.JSONObject
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest

/**
 * Installs new releases.
 *
 * The app is not from a store, so it looks for its own updates: the newest
 * release publishes a manifest (see crates/ima-core/src/update.rs), and when
 * that names a higher version the app downloads the file, checks its hash,
 * and hands it to Android's installer. Android only accepts it if it is
 * signed with the same key as the app that is installed.
 *
 * Android asks the person to confirm the first update. After that this app
 * is on record as its own installer, and from Android 12 on later updates
 * install without a prompt.
 *
 * Runs in either process and keeps what it knows in a file, like everything
 * else the two processes share.
 */
object Updater {
  const val MANIFEST = "https://github.com/Nyaughh/ima/releases/latest/download/latest.json"
  private const val CHECK_EVERY_MS = 12 * 60 * 60 * 1000L
  private const val MAX_SIZE = 200L * 1024 * 1024
  private const val CHANNEL = "updates"
  const val NOTIFICATION = 2

  private fun file(context: Context) = File(context.filesDir, "update.json")
  private fun read(context: Context): JSONObject = runCatching { JSONObject(file(context).readText()) }.getOrNull() ?: JSONObject()
  private fun write(context: Context, state: JSONObject) {
    file(context).writeText(state.toString())
    Status.changed(context)
  }

  fun versionName(context: Context): String = context.packageManager.getPackageInfo(context.packageName, 0).versionName ?: ""

  fun versionCode(context: Context): Long {
    val info = context.packageManager.getPackageInfo(context.packageName, 0)
    @Suppress("DEPRECATION")
    return if (Build.VERSION.SDK_INT >= 28) info.longVersionCode else info.versionCode.toLong()
  }

  /** For the settings screen: this version, and a newer one if there is one. */
  fun status(context: Context): JSONObject {
    val state = read(context)
    val newer = state.optLong("version_code") > versionCode(context)
    return JSONObject()
      .put("current", versionName(context))
      .put("available", if (newer) state.optString("version") else JSONObject.NULL)
  }

  /** True when Android will install an update from this app without asking. */
  private fun installsQuietly(context: Context): Boolean {
    if (Build.VERSION.SDK_INT < 31) return false
    return runCatching { context.packageManager.getInstallSourceInfo(context.packageName).installingPackageName == context.packageName }.getOrDefault(false)
  }

  private fun metered(context: Context) = (context.getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager).isActiveNetworkMetered

  /**
   * One pass: look, and install if there is something newer. `byPerson`
   * means they pressed the button, so it looks now, downloads on any
   * network, and may ask them to confirm. Returns why it failed, or null.
   */
  @Synchronized
  fun run(context: Context, byPerson: Boolean): String? {
    val app = context.applicationContext
    val state = read(app)
    val now = System.currentTimeMillis()
    if (!byPerson) {
      if (!Store(app).config().autoUpdate) return null
      if (now - state.optLong("checked_at") in 0 until CHECK_EVERY_MS) return null
    }
    return try {
      val manifest = JSONObject(get(MANIFEST))
      // Each build stays itself: the basic one only ever updates to the basic one.
      val entry = manifest.optJSONObject(if (TrackerService.isBasic(app)) "android_basic" else "android")
      val code = entry?.optLong("version_code") ?: 0
      state.put("checked_at", now)
      if (entry == null || code <= versionCode(app)) {
        state.remove("version")
        state.remove("version_code")
        write(app, state)
        return null
      }
      val version = manifest.optString("version")
      state.put("version", version).put("version_code", code)
      write(app, state)

      val quiet = installsQuietly(app)
      if (!byPerson) {
        // A phone plan is not spent on this, and nobody is asked twice about
        // the same version.
        if (metered(app)) return null
        if (!quiet && state.optLong("asked_for") == code) return null
      }

      val url = entry.optString("url")
      val size = entry.optLong("size")
      if (!url.startsWith("https://") || size <= 0 || size > MAX_SIZE) return "The release is not usable"
      val apk = File(app.cacheDir, "update-$code.apk")
      app.cacheDir.listFiles { f -> f.name.startsWith("update-") && f != apk }?.forEach { it.delete() }
      if (!apk.exists() || sha256(apk) != entry.optString("sha256").lowercase()) {
        download(url, apk, size)
        if (sha256(apk) != entry.optString("sha256").lowercase()) {
          apk.delete()
          return "The download does not match the release"
        }
      }
      if (!quiet) write(app, state.put("asked_for", code))
      install(app, apk, version)
      null
    } catch (e: Exception) {
      e.message ?: "Could not check for updates"
    }
  }

  private fun install(context: Context, apk: File, version: String) {
    val installer = context.packageManager.packageInstaller
    val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL)
    params.setAppPackageName(context.packageName)
    params.setSize(apk.length())
    if (Build.VERSION.SDK_INT >= 31) params.setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED)
    val id = installer.createSession(params)
    installer.openSession(id).use { session ->
      session.openWrite("ima.apk", 0, apk.length()).use { out ->
        apk.inputStream().use { it.copyTo(out) }
        session.fsync(out)
      }
      val result = Intent(context, UpdateReceiver::class.java).putExtra(UpdateReceiver.VERSION, version)
      // Mutable: the installer adds the outcome to it.
      val flags = PendingIntent.FLAG_UPDATE_CURRENT or (if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0)
      session.commit(PendingIntent.getBroadcast(context, id, result, flags).intentSender)
    }
  }

  /** Android wants the person's yes: ask now if they are looking, and leave a notification either way. */
  internal fun ask(context: Context, confirm: Intent, version: String) {
    confirm.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    // Only goes through while the app is on screen; otherwise the notification is the way in.
    runCatching { context.startActivity(confirm) }
    val manager = context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
    if (Build.VERSION.SDK_INT >= 26) manager.createNotificationChannel(NotificationChannel(CHANNEL, "Updates", NotificationManager.IMPORTANCE_LOW))
    val open = PendingIntent.getActivity(context, 0, confirm, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
    @Suppress("DEPRECATION")
    val builder = if (Build.VERSION.SDK_INT >= 26) Notification.Builder(context, CHANNEL) else Notification.Builder(context)
    val notification = builder
      .setSmallIcon(R.drawable.ima_status)
      .setContentTitle("ima $version is ready")
      .setContentText("Tap to install")
      .setContentIntent(open)
      .setAutoCancel(true)
      .build()
    runCatching { manager.notify(NOTIFICATION, notification) }
  }

  internal fun failed(context: Context, why: String) {
    write(context, read(context).put("error", why))
  }

  private fun open(url: String): HttpURLConnection {
    val conn = URL(url).openConnection() as HttpURLConnection
    conn.connectTimeout = 10_000
    conn.readTimeout = 30_000
    conn.instanceFollowRedirects = true
    conn.setRequestProperty("User-Agent", "ima-tracker-android")
    return conn
  }

  private fun get(url: String): String {
    val conn = open(url)
    try {
      if (conn.responseCode != 200) throw IllegalStateException("The release list answered ${conn.responseCode}")
      return conn.inputStream.use { it.readNBytesCompat(64 * 1024).toString(Charsets.UTF_8) }
    } finally {
      conn.disconnect()
    }
  }

  private fun download(url: String, dest: File, size: Long) {
    val conn = open(url)
    try {
      if (conn.responseCode != 200) throw IllegalStateException("The download answered ${conn.responseCode}")
      var total = 0L
      conn.inputStream.use { input ->
        dest.outputStream().use { out ->
          val buf = ByteArray(64 * 1024)
          while (true) {
            val n = input.read(buf)
            if (n < 0) break
            total += n
            if (total > size) throw IllegalStateException("The download is larger than the release says")
            out.write(buf, 0, n)
          }
        }
      }
      if (total != size) throw IllegalStateException("The download stopped early")
    } finally {
      conn.disconnect()
    }
  }

  private fun java.io.InputStream.readNBytesCompat(max: Int): ByteArray {
    val out = java.io.ByteArrayOutputStream()
    val buf = ByteArray(8 * 1024)
    while (out.size() < max) {
      val n = read(buf, 0, minOf(buf.size, max - out.size()))
      if (n < 0) break
      out.write(buf, 0, n)
    }
    return out.toByteArray()
  }

  private fun sha256(file: File): String {
    val digest = MessageDigest.getInstance("SHA-256")
    file.inputStream().use { input ->
      val buf = ByteArray(64 * 1024)
      while (true) {
        val n = input.read(buf)
        if (n < 0) break
        digest.update(buf, 0, n)
      }
    }
    return digest.digest().joinToString("") { "%02x".format(it) }
  }
}

/** Hears from Android's installer how an update went. */
class UpdateReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) {
    when (intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
      PackageInstaller.STATUS_PENDING_USER_ACTION -> {
        @Suppress("DEPRECATION")
        val confirm = (if (Build.VERSION.SDK_INT >= 33) intent.getParcelableExtra(Intent.EXTRA_INTENT, Intent::class.java) else intent.getParcelableExtra(Intent.EXTRA_INTENT)) ?: return
        Updater.ask(context, confirm, intent.getStringExtra(VERSION) ?: "")
      }
      // The app is replaced and restarted on success, so this is rarely seen.
      PackageInstaller.STATUS_SUCCESS -> {}
      else -> Updater.failed(context, intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE) ?: "The update did not install")
    }
  }

  companion object {
    const val VERSION = "version"
  }
}
