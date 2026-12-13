package dev.lh3k.ima.tracker.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

// Mirrors the tests in crates/ima-core/src/engine.rs, one for one.

private const val MIN = 5_000L
private const val T = 1_000_000L

class EngineTest {
  private fun app(id: String, title: String = ""): Signal = Signal.Focus(Foreground(id, id.substringAfterLast('.'), title = title))

  private fun game(): Signal = Signal.Focus(Foreground("com.supergiant.hades2", "Hades II", game = true, title = "Hades II"))

  private fun song(title: String, source: String): Signal = Signal.Playing(Media(source, "Spotify", title, "Mariya Takeuchi"))

  private fun engine(config: Config = Config()) = Engine(config, MIN)

  /** Feeds signals at their times and lets every deadline in between fire, the way the platform's timer would. */
  private fun play(e: Engine, steps: List<Pair<Long, Signal>>, until: Long): List<Session> {
    val out = mutableListOf<Session>()
    fun drain(to: Long) {
      while (true) {
        val d = e.deadline()?.takeIf { it <= to } ?: return
        out += e.tick(d)
      }
    }
    for ((at, signal) in steps) {
      drain(at)
      out += e.handle(signal, at)
    }
    drain(until)
    return out
  }

  @Test
  fun `background is opt in, deduplicated and never has titles`() {
    val window = Foreground("codex", "Codex", title = "private")
    val open = Signal.Open(listOf(window, window, Foreground("secret", "Secret"), Foreground("firefox", "Firefox"), Foreground("game", "Game", true)))
    assertTrue(play(engine(), listOf(T to open), T + MIN).isEmpty())
    val e = engine(Config(background = true, windowTitles = true, exclude = listOf("secret"), categories = Categories(games = false)))
    val out = play(e, listOf(T to app("firefox", "tab"), T to open, T + MIN to open), T + 2 * MIN)
    assertEquals(2, out.size)
    assertEquals("tab", out[0].title)
    assertTrue(out[1].background && out[1].title == null)
    assertEquals("codex", out[1].app)
    assertEquals(out[1], sessionFromJson(out[1].toJson()))
    assertEquals(e.config, configFromJson(e.config.toJson()))
    val switched = e.handle(app("codex"), T + 3 * MIN)
    assertEquals(out[1].id, switched.single().id)
    assertEquals(T + 3 * MIN, switched.single().end)
    e.handle(open, T + 3 * MIN)
    e.tick(T + 4 * MIN)
    assertEquals("firefox", e.live().single { it.background }.app)
    assertEquals(1, e.handle(Signal.Open(emptyList()), T + 5 * MIN).size)
    assertEquals(1, e.live().size)
  }

  @Test
  fun `background respects idle and exclusions`() {
    val e = engine(Config(background = true))
    val open = Signal.Open(listOf(Foreground("editor", "Editor")))
    play(e, listOf(T to open), T + MIN)
    assertEquals(T + MIN, e.handle(Signal.Idle(T + MIN), T + 2 * MIN).single().end)
    assertTrue(play(e, listOf(T + 2 * MIN to open), T + 3 * MIN).isEmpty())
    play(e, listOf(T + 4 * MIN to Signal.Active, T + 4 * MIN to open), T + 5 * MIN)
    assertEquals(1, e.handle(Signal.Settings(e.config.copy(exclude = listOf("editor"))), T + 6 * MIN).size)
    assertNull(e.deadline())
    assertTrue(e.live().isEmpty())
  }

  @Test
  fun `overlapping usage reads recover late events without replaying older apps`() {
    val usage = Usage()
    assertTrue(usage.accept(1, "a", null, T, false))
    assertTrue(!usage.accept(1, "a", null, T, false))
    assertTrue(usage.accept(1, "b", null, T + 100, false))
    assertTrue(!usage.accept(1, "a", null, T, false))
    assertEquals("b", usage.focused)
    assertTrue(!usage.accept(19, "a", "player", T + 200, false))
    usage.accept(19, "a", "player", T + 200, true)
    usage.accept(19, "a", "upload", T + 200, true)
    usage.accept(20, "a", "player", T + 300, true)
    assertEquals(listOf("a"), usage.ongoing)
    usage.accept(20, "a", "upload", T + 400, true)
    assertTrue(usage.ongoing.isEmpty())
    usage.accept(17, null, null, T + 500, true)
    assertNull(usage.focused)
  }

  @Test
  fun `an app counts once it has lasted and ends when focus moves`() {
    val out = play(engine(), listOf(T to app("code"), T + 60_000 to app("firefox")), T + 120_000)
    assertEquals(3, out.size)
    assertEquals(Triple("code", T, null), Triple(out[0].app, out[0].start, out[0].end))
    assertEquals("code" to T + 60_000, out[1].app to out[1].end)
    assertEquals(Triple("firefox", T + 60_000, null), Triple(out[2].app, out[2].start, out[2].end))
    assertEquals(out[0].id, out[1].id)
  }

  @Test
  fun `a glance at another app is never recorded`() {
    val out = play(engine(), listOf(T to app("code"), T + 60_000 to app("slack"), T + 62_000 to app("code")), T + 120_000)
    assertEquals("one session, never ended: $out", 1, out.size)
    assertTrue(out.all { it.app == "code" })
  }

  @Test
  fun `focus that never settles ends the last session where it was left`() {
    val steps = mutableListOf(T to app("code"))
    for (i in 0 until 20) steps += (T + 60_000 + i * 2_000) to app(if (i % 2 == 0) "a" else "b")
    val out = play(engine(), steps, T + 100_000)
    assertEquals(T + 60_000, out.last().end)
    assertTrue(out.all { it.app == "code" })
  }

  @Test
  fun `a category that is off produces nothing`() {
    for (off in Category.entries) {
      val categories = when (off) {
        Category.MUSIC -> Categories(music = false)
        Category.APP -> Categories(apps = false)
        Category.GAME -> Categories(games = false)
      }
      val out = play(engine(Config(categories = categories)), listOf(T to app("code", "secret.txt"), T to song("Plastic Love", "spotify"), T + 60_000 to game()), T + 120_000)
      assertTrue(out.isNotEmpty())
      assertTrue("$off is off but something was recorded: $out", out.none { it.category == off })
    }
  }

  @Test
  fun `a game with games off is not reported as an app`() {
    assertTrue(play(engine(Config(categories = Categories(games = false))), listOf(T to game()), T + 60_000).isEmpty())
  }

  @Test
  fun `paused produces nothing at all`() {
    val out = play(engine(Config(paused = true)), listOf(T to app("code"), T to song("Plastic Love", "spotify"), T + 60_000 to game()), T + 120_000)
    assertTrue(out.isEmpty())
  }

  @Test
  fun `an excluded app produces nothing in any category`() {
    val e = engine(Config(exclude = listOf("Firefox", "com.supergiant.hades2")))
    val out = play(e, listOf(T to app("firefox"), T to song("A video", "firefox"), T + 60_000 to game()), T + 120_000)
    assertTrue("$out", out.isEmpty())
  }

  @Test
  fun `turning a category off ends its session at once`() {
    val e = engine()
    var out = play(e, listOf(T to app("code"), T to song("Plastic Love", "spotify")), T + 60_000)
    assertEquals(2, out.size)

    out = e.handle(Signal.Settings(e.config.copy(categories = Categories(music = false))), T + 61_000)
    assertEquals(1, out.size)
    assertEquals(Category.MUSIC to T + 61_000, out[0].category to out[0].end)
    assertEquals(1, e.live().size)

    // Turning it back on does not resurrect what the platform reported while
    // it was allowed; it waits for the platform to report again.
    assertTrue(play(e, listOf(T + 62_000 to Signal.Settings(e.config.copy(categories = Categories()))), T + 120_000).isEmpty())
  }

  @Test
  fun `titles are only shared when switched on`() {
    var e = engine()
    var out = play(e, listOf(T to app("code", "secret.txt")), T + 60_000)
    assertNull(out[0].title)

    e = engine(Config(windowTitles = true))
    out = play(e, listOf(T to app("code", "notes.md"), T + 6_000 to Signal.Title("todo.md"), T + 7_000 to Signal.Title("plan.md")), T + 60_000)
    assertEquals("notes.md", out[0].title)
    assertEquals("two quick title changes are one update: $out", 2, out.size)
    assertEquals(Triple("plan.md", true, null), Triple(out[1].title, out[1].id == out[0].id, out[1].end))

    // Switching titles off ends the session that carried one.
    out = play(e, listOf(T + 61_000 to Signal.Settings(e.config.copy(windowTitles = false)), T + 61_000 to app("code", "plan.md")), T + 120_000)
    assertEquals(T + 61_000, out[0].end)
    assertNull(out[1].title)
  }

  @Test
  fun `a game is named by the app and never carries a title`() {
    val out = play(engine(Config(windowTitles = true)), listOf(T to game()), T + 60_000)
    assertEquals(Triple(Category.GAME, "Hades II", null), Triple(out[0].category, out[0].name, out[0].title))
  }

  @Test
  fun `the person can correct what counts as a game either way`() {
    var out = play(engine(Config(notGames = listOf("com.supergiant.hades2"))), listOf(T to game()), T + 60_000)
    assertEquals(Category.APP, out[0].category)
    out = play(engine(Config(games = listOf("code"))), listOf(T to app("code")), T + 60_000)
    assertEquals(Category.GAME, out[0].category)
  }

  @Test
  fun `going idle ends app use when input stopped but not games or music`() {
    var out = play(
      engine(),
      listOf(T to app("code"), T to song("Plastic Love", "spotify"), T + 400_000 to Signal.Idle(T + 100_000), T + 500_000 to Signal.Active),
      T + 600_000,
    )
    val code = out.filter { it.category == Category.APP }
    assertEquals(T + 100_000, code[1].end)
    assertEquals("a fresh session once back", (T + 500_000) to null, code[2].start to code[2].end)
    assertNotEquals(code[0].id, code[2].id)
    assertTrue(out.filter { it.category == Category.MUSIC }.all { it.end == null })

    out = play(engine(), listOf(T to game(), T + 400_000 to Signal.Idle(T + 100_000)), T + 600_000)
    assertEquals(1, out.size)
    assertNull(out[0].end)
  }

  @Test
  fun `a new track is a new session and a short pause is not`() {
    val out = play(
      engine(),
      listOf(
        T to song("Plastic Love", "spotify"),
        T + 200_000 to Signal.Playing(null),
        T + 202_000 to song("Plastic Love", "spotify"),
        T + 300_000 to song("Stay With Me", "spotify"),
        T + 400_000 to Signal.Playing(null),
      ),
      T + 500_000,
    )
    assertEquals(
      listOf(
        Triple("Plastic Love", T, null),
        Triple("Plastic Love", T, T + 300_000),
        Triple("Stay With Me", T + 300_000, null),
        Triple("Stay With Me", T + 300_000, T + 400_000),
      ),
      out.map { Triple(it.title, it.start, it.end) },
    )
    assertEquals("Mariya Takeuchi", out[0].detail)
  }

  @Test
  fun `stopping ends everything and then nothing is pending`() {
    val e = engine()
    play(e, listOf(T to app("code"), T to song("Plastic Love", "spotify")), T + 60_000)
    val out = e.stop(T + 61_000)
    assertEquals(2, out.size)
    assertTrue(out.all { it.end == T + 61_000 })
    assertNull(e.deadline())
    assertEquals(0, e.live().size)
  }
}
