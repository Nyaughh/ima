package dev.lh3k.ima.tracker.core

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.io.IOException
import java.util.Collections
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.atomic.AtomicInteger

// Mirrors the tests in crates/ima-core/src/sync.rs.

class SyncTest {
  private fun session(id: String, end: Long?) = Session(id, Category.MUSIC, "com.spotify.music", "Spotify", "Plastic Love", null, 1000, end)

  @Test
  fun `the outbox keeps only the latest state and tracks what is open`() {
    val o = Outbox()
    o.push(session("a", null))
    o.push(session("b", null))
    o.push(session("a", 2000))
    val (body, count) = o.payload(5000, 330)
    val v = JSONObject(body)
    assertEquals(2, count.sessions)
    assertEquals(2000, v.getJSONArray("sessions").getJSONObject(0).getLong("end"))
    assertTrue(v.getJSONArray("sessions").getJSONObject(1).isNull("end"))
    assertEquals("[\"b\"]", v.getJSONArray("open").toString())
    assertEquals(Triple(1, 5000L, 330), Triple(v.getInt("v"), v.getLong("now"), v.getInt("utc_offset")))
    assertFalse(v.has("settings"))

    o.sent(count)
    assertFalse(o.hasWork())
    assertTrue("b is still live, so heartbeats continue", o.hasOpen())
  }

  @Test
  fun `what went wrong is said in plain words`() {
    fun claim(server: Transport) = register(server, "https://ima.test", "aarin", "key", "phone", "android", null, null)
    val joined = claim { _, _, _ -> Reply(200, """{"ok":true,"handle":"aarin","created":false,"publicHistory":true}""") }.getOrThrow()
    assertEquals(false to true, joined.created to joined.publicHistory)
    assertEquals("that name is taken", claim { _, _, _ -> Reply(409, """{"error":"that name is taken"}""") }.exceptionOrNull()?.message)
    // Not something the person did: no status code, no server wording.
    assertEquals(TROUBLE, claim { _, _, _ -> Reply(503, """{"error":"this server has no database yet"}""") }.exceptionOrNull()?.message)
    assertEquals(OFFLINE, claim { _, _, _ -> throw IOException("dns error") }.exceptionOrNull()?.message)
    assertEquals(OFFLINE, pairingCode({ _, _, _ -> throw IOException("timed out") }, "https://ima.test", "key").exceptionOrNull()?.message)
    assertEquals(false, stillRegistered({ _, _, _ -> Reply(401, "{}") }, "https://ima.test", "key"))
    assertEquals(null, stillRegistered({ _, _, _ -> throw IOException("offline") }, "https://ima.test", "key"))
    assertTrue(forget({ _, _, _ -> Reply(200, """{"ok":true,"handle":"aarin"}""") }, "https://ima.test", "key").isSuccess)
    assertEquals("this device is not registered", forget({ _, _, _ -> Reply(401, """{"error":"this device is not registered"}""") }, "https://ima.test", "key").exceptionOrNull()?.message)

    assertEquals("That name is taken.", sentence("that name is taken"))
    assertEquals("Could not reach ima. Check your internet connection and try again.", sentence(OFFLINE))
    assertEquals("That code is wrong or has expired. Get a new one on your other device.", sentence("that code is wrong or has expired; get a new one on your other device"))
  }
  @Test
  fun `each picture is sent once`() {
    val o = Outbox()
    val art = Art.of("image/png", byteArrayOf(1, 2, 3), ByteArray(32) { 7 }) { "AQID" }!!
    assertEquals("07".repeat(16), art.id)
    o.pushArt(art)
    o.pushArt(art)
    val (body, batch) = o.payload(1, 0)
    val sent = JSONObject(body).getJSONArray("art")
    assertEquals(1 to 1, batch.art to sent.length())
    assertEquals("image/png", sent.getJSONObject(0).getString("type"))
    o.sent(batch)
    assertFalse(o.hasWork())
    o.pushArt(art)
    assertFalse("the server has it already", o.hasWork())
    assertEquals(null, Art.of("image/png", ByteArray(Art.MAX_BYTES + 1), ByteArray(32)) { "" })
  }

  @Test
  fun `a setting is sent once`() {
    val o = Outbox()
    o.setPublicHistory(true)
    assertTrue(o.hasWork())
    val (body, count) = o.payload(1, 0)
    assertTrue(JSONObject(body).getJSONObject("settings").getBoolean("public_history"))
    o.sent(count)
    assertFalse(o.hasWork())
    assertFalse(JSONObject(o.payload(2, 0).first).has("settings"))
  }

  @Test
  fun `a session survives the trip to disk and back, and what was left open does not`() {
    val o = Outbox()
    o.push(session("a", 2000))
    o.push(session("b", null))
    val restored = Outbox().also { it.restore(o.spill()) }
    val sessions = JSONObject(restored.payload(1, 0).first).getJSONArray("sessions")
    assertEquals(1, sessions.length())
    assertEquals("Plastic Love", sessions.getJSONObject(0).getString("title"))
    assertFalse(sessions.getJSONObject(0).has("detail"))
  }

  private class Run(val queue: LinkedBlockingQueue<Msg>, val calls: MutableList<String>, val link: AtomicInteger, val thread: Thread, val spill: File)

  private fun worker(answers: List<Reply?>, key: String?, spill: File = File.createTempFile("ima-test", ".json").also { it.delete() }): Run {
    val queue = LinkedBlockingQueue<Msg>()
    val calls = Collections.synchronizedList(mutableListOf<String>())
    val left = ArrayDeque(answers)
    val transport = Transport { _, _, body ->
      calls += body
      if (left.isEmpty()) Reply(200, "{}") else left.removeFirst() ?: throw IOException("offline")
    }
    val link = AtomicInteger(LINK_OK)
    val thread = Thread(Worker(queue, transport, "http://test", key, spill, link, { 9000L }, { 0 })).also { it.start() }
    return Run(queue, calls, link, thread, spill)
  }

  @Test
  fun `with no key nothing is ever sent`() {
    val run = worker(emptyList(), null)
    run.queue.put(Msg.Upsert(session("a", 2000)))
    run.queue.put(Msg.Beat)
    run.queue.put(Msg.Quit)
    run.thread.join()
    assertTrue(run.calls.isEmpty())
    assertEquals(LINK_NOT_REGISTERED, run.link.get())
    assertTrue("kept for when the tracker is set up", run.spill.readText().contains("Plastic Love"))
    run.spill.delete()
  }

  @Test
  fun `what fails to send is kept on disk and sent next time`() {
    val first = worker(listOf(null), "key")
    first.queue.put(Msg.Upsert(session("a", 2000)))
    first.queue.put(Msg.Quit)
    first.thread.join()
    assertEquals(1, first.calls.size)
    assertTrue(first.spill.readText().contains("Plastic Love"))

    // The next run picks the file up and sends it without being asked.
    val second = worker(emptyList(), "key", first.spill)
    Thread.sleep(300)
    second.queue.put(Msg.Quit)
    second.thread.join()
    assertTrue(second.calls[0].contains("Plastic Love"))
    assertFalse("nothing left to keep", second.spill.exists())
  }
}
