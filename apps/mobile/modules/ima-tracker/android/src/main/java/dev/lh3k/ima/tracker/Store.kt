package dev.lh3k.ima.tracker

import android.content.Context
import android.content.Intent
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import dev.lh3k.ima.tracker.core.Config
import dev.lh3k.ima.tracker.core.Reply
import dev.lh3k.ima.tracker.core.Session
import dev.lh3k.ima.tracker.core.Transport
import dev.lh3k.ima.tracker.core.configFromJson
import dev.lh3k.ima.tracker.core.toJson
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

private fun replace(file: File, text: String) {
  // Written beside and renamed over, so a reader in the other process sees
  // the old file or the new one, never half of one.
  val beside = File(file.path + ".tmp")
  beside.writeText(text)
  if (!beside.renameTo(file)) {
    file.writeText(text)
    beside.delete()
  }
}

/**
 * The person's settings and the device key, as files in the app's private
 * storage. Files, not SharedPreferences, because the settings screen and the
 * tracker are two processes and each must read what the other wrote.
 *
 * The key is encrypted with a key that never leaves the Android Keystore, so
 * a copy of the app's files is not a copy of the key.
 */
class Store(context: Context) {
  private val dir = context.applicationContext.filesDir
  private val configFile = File(dir, "config.json")
  private val keyFile = File(dir, "key")

  private val basic = TrackerService.isBasic(context)

  fun config(): Config {
    val saved = runCatching { configFromJson(JSONObject(configFile.readText())) }.getOrNull() ?: Config()
    return if (basic) saved.copy(categories = saved.categories.copy(music = false)) else saved
  }

  fun save(config: Config) = replace(configFile, config.toJson().toString(2))

  fun hasKey() = keyFile.exists()

  fun key(): String? {
    val saved = runCatching { keyFile.readText() }.getOrNull()?.split(':') ?: return null
    if (saved.size != 2) return null
    return runCatching {
      val cipher = Cipher.getInstance(TRANSFORM)
      cipher.init(Cipher.DECRYPT_MODE, wrappingKey(), GCMParameterSpec(128, Base64.decode(saved[0], Base64.NO_WRAP)))
      String(cipher.doFinal(Base64.decode(saved[1], Base64.NO_WRAP)), Charsets.UTF_8)
    }.getOrNull()
  }

  fun setKey(key: String?) {
    if (key == null) {
      keyFile.delete()
      return
    }
    val cipher = Cipher.getInstance(TRANSFORM)
    cipher.init(Cipher.ENCRYPT_MODE, wrappingKey())
    val sealed = cipher.doFinal(key.toByteArray(Charsets.UTF_8))
    replace(keyFile, Base64.encodeToString(cipher.iv, Base64.NO_WRAP) + ":" + Base64.encodeToString(sealed, Base64.NO_WRAP))
  }

  private fun wrappingKey(): SecretKey {
    val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
    (store.getKey(ALIAS, null) as? SecretKey)?.let { return it }
    val spec = KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
      .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
      .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
      .setKeySize(256)
      .build()
    return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").apply { init(spec) }.generateKey()
  }

  private companion object {
    const val ALIAS = "ima-device-key"
    const val TRANSFORM = "AES/GCM/NoPadding"
  }
}

/**
 * What the tracker is doing, for the settings screen to show. The tracker
 * writes it when it changes and says so with a broadcast that stays inside
 * the app; the screen reads it. Nothing is written on a timer.
 */
object Status {
  const val CHANGED = "dev.lh3k.ima.tracker.CHANGED"

  private fun file(context: Context) = File(context.filesDir, "state.json")

  fun write(context: Context, live: List<Session>, link: Int) {
    val text = JSONObject().put("live", JSONArray(live.map { it.toJson() })).put("link", link).toString()
    val file = file(context)
    if (runCatching { file.readText() }.getOrNull() != text) replace(file, text)
    changed(context)
  }

  fun read(context: Context): JSONObject? = runCatching { JSONObject(file(context).readText()) }.getOrNull()

  fun changed(context: Context) {
    context.sendBroadcast(Intent(CHANGED).setPackage(context.packageName))
  }
}

/** Plain HttpURLConnection: nothing to bundle, and the system keeps the connection alive between requests. */
object Http : Transport {
  override fun post(url: String, bearer: String?, body: String): Reply {
    val conn = URL(url).openConnection() as HttpURLConnection
    try {
      conn.requestMethod = "POST"
      conn.connectTimeout = 5_000
      conn.readTimeout = 10_000
      conn.doOutput = true
      conn.setRequestProperty("Content-Type", "application/json")
      conn.setRequestProperty("User-Agent", "ima-tracker-android/0.1.0")
      bearer?.let { conn.setRequestProperty("Authorization", "Bearer $it") }
      val bytes = body.toByteArray(Charsets.UTF_8)
      conn.setFixedLengthStreamingMode(bytes.size)
      conn.outputStream.use { it.write(bytes) }
      val status = conn.responseCode
      val stream = if (status in 200..399) conn.inputStream else conn.errorStream
      return Reply(status, stream?.use { it.readBytes().toString(Charsets.UTF_8) } ?: "")
    } finally {
      conn.disconnect()
    }
  }
}
