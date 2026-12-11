package dev.lh3k.ima.tracker.core

import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.util.concurrent.BlockingQueue
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger

// A port of crates/ima-core/src/sync.rs.
//
// One worker thread owns the outbox. It sleeps on its queue until there is
// something to send, batches what arrives close together, and retries with a
// growing delay when the network is down. Everything it sends is an upsert
// keyed by the session's id, so sending twice is harmless.

/** Changes that arrive within this long go out as one request. */
private const val DEBOUNCE_MS = 1_500L
private const val RETRY_MIN_MS = 5_000L
private const val RETRY_MAX_MS = 300_000L

/** Most sessions in one request, and most kept while offline. */
private const val BATCH = 200
private const val KEEP = 5_000

/** Most pictures in one request (the server takes six), and most waiting. */
private const val ART_BATCH = 6
private const val KEEP_ART = 24

/** What one request carried: how many sessions and pictures, from the front. */
data class Batch(val sessions: Int, val art: Int)

const val LINK_OK = 0
const val LINK_OFFLINE = 1
const val LINK_NOT_REGISTERED = 2

sealed interface Msg {
  data class Upsert(val session: Session) : Msg

  /** A picture a session sent with [Upsert] names. Each is sent once. */
  data class Picture(val art: Art) : Msg

  /** "Still here": sent on a slow timer while something is live. */
  data object Beat : Msg
  data class Settings(val publicHistory: Boolean) : Msg

  /** The server or key changed. */
  data class Account(val server: String, val key: String?) : Msg
  data object Quit : Msg
}

class Reply(val status: Int, val body: String)

/** How a request gets to the server. An interface so tests need no network. */
fun interface Transport {
  /** POSTs JSON; returns the HTTP status and body, or throws if it could not connect. */
  fun post(url: String, bearer: String?, body: String): Reply
}

private fun errorText(reply: Reply): String =
  runCatching { JSONObject(reply.body).optString("error") }.getOrNull()?.takeIf { it.isNotEmpty() } ?: "the server answered ${reply.status}"

private fun url(server: String, path: String) = server.trimEnd('/') + path

// What a person is told when the request never arrived, and when the server
// could not deal with it. Neither is something they did wrong.
const val OFFLINE = "could not reach ima; check your internet connection and try again"
const val TROUBLE = "ima is having trouble right now; try again in a few minutes"

/** A reason from the server or from above, as sentences to show a person. */
fun sentence(reason: String): String {
  val text = reason.split("; ").filter { it.isNotEmpty() }.joinToString(". ") { it.replaceFirstChar(Char::uppercase) }
  return if (text.endsWith('.') || text.endsWith('?') || text.endsWith('!')) text else "$text."
}

/** Sends one request whose failure a person will read. */
private fun ask(transport: Transport, address: String, bearer: String?, body: String): Result<String> {
  val reply = try {
    transport.post(address, bearer, body)
  } catch (e: Exception) {
    return Result.failure(Exception(OFFLINE))
  }
  return when {
    reply.status == 200 -> Result.success(reply.body)
    reply.status >= 500 -> Result.failure(Exception(TROUBLE))
    else -> Result.failure(Exception(errorText(reply)))
  }
}

/** [created]: the handle is new, not one this device joined. [publicHistory]: the handle's sharing choice. */
class Registered(val created: Boolean, val publicHistory: Boolean)

/**
 * Claims a handle, or adds this device to one, with a key made on the device.
 * `invite` is for a new handle on a server that asks for one; `pair` is a code
 * from a device already on the handle.
 */
fun register(transport: Transport, server: String, handle: String, key: String, device: String, platform: String, invite: String?, pair: String?): Result<Registered> {
  val body = JSONObject()
    .put("handle", handle)
    .put("key", key)
    .put("device", JSONObject().put("name", device).put("platform", platform))
    .put("invite", invite ?: JSONObject.NULL)
    .put("pair", pair ?: JSONObject.NULL)
  return ask(transport, url(server, "/v1/register"), null, body.toString()).map { text ->
    val reply = runCatching { JSONObject(text) }.getOrNull()
    Registered(reply?.optBoolean("created") ?: false, reply?.optBoolean("publicHistory") ?: false)
  }
}

/** Asks the server for a short-lived code that lets one more device join this device's handle. */
fun pairingCode(transport: Transport, server: String, key: String): Result<String> {
  val text = ask(transport, url(server, "/v1/pair"), key, "{}").getOrElse { return Result.failure(it) }
  val code = runCatching { JSONObject(text).optString("code") }.getOrNull()
  return if (code.isNullOrEmpty()) Result.failure(Exception("the server sent no code")) else Result.success(code)
}

/**
 * Whether the server still knows this device's key: false once its name is
 * deleted or the device removed, null when that could not be found out.
 */
fun stillRegistered(transport: Transport, server: String, key: String): Boolean? = try {
  when (transport.post(url(server, "/v1/me"), key, "{}").status) {
    200 -> true
    401 -> false
    else -> null
  }
} catch (e: Exception) {
  null
}

/** Deletes this device's name on the server, with everything kept for it and every device on it. */
fun forget(transport: Transport, server: String, key: String): Result<Unit> =
  ask(transport, url(server, "/v1/forget"), key, "{}").map { }

/** What is waiting to be sent, and what the device considers live. */
class Outbox {
  private val pending = ArrayDeque<Session>()
  private val art = ArrayDeque<Art>()
  private val artSent = HashSet<String>()
  private val open = mutableListOf<String>()
  private var publicHistory: Boolean? = null
  private var settingsSent: Boolean? = null

  fun push(s: Session) {
    open.remove(s.id)
    if (s.end == null) open += s.id
    // Only the latest state of a session matters.
    val at = pending.indexOfFirst { it.id == s.id }
    if (at >= 0) pending[at] = s else pending.addLast(s)
    while (pending.size > KEEP) pending.removeFirst()
  }

  fun pushArt(a: Art) {
    if (a.id in artSent || art.any { it.id == a.id }) return
    art.addLast(a)
    while (art.size > KEEP_ART) art.removeFirst()
  }

  fun setPublicHistory(on: Boolean) {
    publicHistory = on
  }

  fun hasWork() = pending.isNotEmpty() || art.isNotEmpty() || publicHistory != settingsSent
  fun hasOpen() = open.isNotEmpty()
  fun isEmpty() = pending.isEmpty()

  /** The next request body and what it carries. */
  fun payload(now: Long, utcOffset: Int): Pair<String, Batch> {
    val batch = Batch(minOf(pending.size, BATCH), minOf(art.size, ART_BATCH))
    val count = batch.sessions
    val body = JSONObject()
      .put("v", 1)
      .put("now", now)
      .put("utc_offset", utcOffset)
      .put("sessions", JSONArray(pending.take(count).map { it.toJson() }))
      .put("open", JSONArray(open))
    publicHistory?.takeIf { it != settingsSent }?.let { body.put("settings", JSONObject().put("public_history", it)) }
    if (batch.art > 0) body.put("art", JSONArray(art.take(batch.art).map { it.toJson() }))
    return body.toString() to batch
  }

  fun sent(batch: Batch) {
    repeat(minOf(batch.sessions, pending.size)) { pending.removeFirst() }
    repeat(minOf(batch.art, art.size)) { artSent += art.removeFirst().id }
    settingsSent = publicHistory ?: settingsSent
  }

  fun dropBatch() {
    repeat(minOf(pending.size, BATCH)) { pending.removeFirst() }
    repeat(minOf(art.size, ART_BATCH)) { art.removeFirst() }
  }

  fun spill(): String = JSONArray(pending.map { it.toJson() }).toString()

  fun restore(text: String) {
    val saved = runCatching { JSONArray(text) }.getOrNull() ?: return
    for (i in 0 until saved.length()) {
      val s = saved.optJSONObject(i)?.let(::sessionFromJson) ?: continue
      // Anything left open by a previous run ended when that run did; the
      // server closes it at the last time it heard from us.
      val end = s.end ?: continue
      pending.addLast(s.copy(end = maxOf(end, s.start)))
    }
  }
}

private enum class Outcome { SENT, RETRY, UNAUTHORIZED, REJECTED }

/**
 * @param spill Where unsent sessions are kept across restarts. Written only
 * when a send fails or on quit, never on a timer.
 */
class Worker(
  private val queue: BlockingQueue<Msg>,
  private val transport: Transport,
  private var server: String,
  private var key: String?,
  private val spill: File,
  private val link: AtomicInteger,
  private val now: () -> Long,
  private val utcOffset: () -> Int,
  private val onLink: () -> Unit = {},
) : Runnable {
  private fun send(outbox: Outbox): Outcome {
    val key = key?.takeIf { server.isNotEmpty() } ?: return Outcome.UNAUTHORIZED
    val (body, count) = outbox.payload(now(), utcOffset())
    val status = try {
      transport.post(url(server, "/v1/sync"), key, body).status
    } catch (e: Exception) {
      return Outcome.RETRY
    }
    return when (status) {
      200 -> {
        outbox.sent(count)
        Outcome.SENT
      }
      401, 403 -> Outcome.UNAUTHORIZED
      // The server will never accept this batch; resending it forever would
      // block everything behind it.
      in 400..499 -> {
        outbox.dropBatch()
        Outcome.REJECTED
      }
      else -> Outcome.RETRY
    }
  }

  private fun save(outbox: Outbox) {
    runCatching {
      if (outbox.isEmpty()) {
        spill.delete()
      } else {
        spill.parentFile?.mkdirs()
        spill.writeText(outbox.spill())
      }
    }
  }

  private fun setLink(value: Int) {
    if (link.getAndSet(value) != value) onLink()
  }

  override fun run() {
    val outbox = Outbox()
    var spilled = false
    runCatching { spill.readText() }.getOrNull()?.let {
      outbox.restore(it)
      spilled = true
    }
    setLink(if (key != null) LINK_OK else LINK_NOT_REGISTERED)

    // `due` is when to send next, on the monotonic clock; null means asleep
    // until a message comes.
    fun clock() = System.nanoTime() / 1_000_000
    var due: Long? = if (outbox.hasWork()) clock() else null
    var retry = RETRY_MIN_MS
    var retrying = false

    while (true) {
      val at = due
      val msg: Msg? = try {
        if (at == null) queue.take() else queue.poll(maxOf(0, at - clock()), TimeUnit.MILLISECONDS)
      } catch (e: InterruptedException) {
        Msg.Quit
      }

      when (msg) {
        is Msg.Upsert -> {
          outbox.push(msg.session)
          if (!retrying && key != null) due = due ?: (clock() + DEBOUNCE_MS)
        }
        is Msg.Picture -> {
          outbox.pushArt(msg.art)
          if (!retrying && key != null && outbox.hasWork()) due = due ?: (clock() + DEBOUNCE_MS)
        }
        is Msg.Settings -> {
          outbox.setPublicHistory(msg.publicHistory)
          if (!retrying && key != null && outbox.hasWork()) due = due ?: (clock() + DEBOUNCE_MS)
        }
        Msg.Beat -> {
          if (!retrying && key != null && (outbox.hasOpen() || outbox.hasWork())) due = clock()
        }
        is Msg.Account -> {
          server = msg.server
          key = msg.key
          retrying = false
          retry = RETRY_MIN_MS
          setLink(if (key != null) LINK_OK else LINK_NOT_REGISTERED)
          due = if (key != null && (outbox.hasWork() || outbox.hasOpen())) clock() else null
        }
        Msg.Quit -> {
          if (outbox.hasWork() && key != null) send(outbox)
          if (spilled || !outbox.isEmpty()) save(outbox)
          return
        }
        null -> when (send(outbox)) {
          Outcome.SENT, Outcome.REJECTED -> {
            setLink(LINK_OK)
            retrying = false
            retry = RETRY_MIN_MS
            due = if (outbox.hasWork()) clock() else null
            if (spilled && outbox.isEmpty()) {
              save(outbox)
              spilled = false
            }
          }
          Outcome.RETRY -> {
            setLink(LINK_OFFLINE)
            retrying = true
            due = clock() + retry
            retry = minOf(retry * 2, RETRY_MAX_MS)
            save(outbox)
            spilled = true
          }
          Outcome.UNAUTHORIZED -> {
            // Nothing to do until the person sets the tracker up.
            setLink(LINK_NOT_REGISTERED)
            retrying = false
            due = null
            save(outbox)
            spilled = true
          }
        }
      }
    }
  }
}
