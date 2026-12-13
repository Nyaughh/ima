package dev.lh3k.ima.tracker.core

// A port of crates/ima-core/src/engine.rs, kept line for line so the two stay
// in step; EngineTest mirrors that file's tests.
//
// Turns raw signals into sessions, and is the one place the privacy rule is
// enforced: a category that is off, an excluded app or a paused tracker
// produces nothing here, so nothing about it can be queued or uploaded.
//
// The engine is pure. It is given the time, never reads a clock, and never
// does I/O, which is what lets the rule be tested exhaustively.

/** While focus flickers between apps without settling, the last settled session is kept alive at most this long. */
private const val LINGER_MS = 30_000L

/** A title that keeps changing is sent at most this often. */
private const val TITLE_EVERY_MS = 15_000L

/** What a slot should be showing right now, before it has an id or a start. */
private class Want(val category: Category, val app: String, val name: String, val title: String?, val detail: String?) {
  /** Whether a session is this same activity continuing. A track change is a new session; a title change within an app is not. */
  fun continues(s: Session) = s.category == category && s.app == app && (s.category != Category.MUSIC || (s.title == title && s.detail == detail))

  fun start(now: Long) = Session(Ids.sessionId(now), category, app, name, title, detail, now, null)
}

/** A single activity, pending or live. */
private class Slot {
  var live: Session? = null

  /** When the live session stopped being what is wanted, if it has. */
  var leftAt: Long? = null

  /** What is wanted instead, waiting to last long enough to count. */
  var next: Session? = null

  fun set(want: Want?, now: Long) {
    val current = live
    if (want != null && current != null && want.continues(current)) {
      // Back before anything else settled: the session never ended.
      leftAt = null
      next = null
      return
    }
    if (current != null && leftAt == null) leftAt = now
    val waiting = next
    next = when {
      want == null -> null
      waiting != null && want.continues(waiting) -> waiting
      else -> want.start(now)
    }
  }

  fun end(at: Long, out: MutableList<Session>) {
    live?.let { out += it.copy(end = maxOf(leftAt ?: at, it.start)) }
    live = null
    leftAt = null
  }

  /** Ends the live session at once and forgets what was waiting. */
  fun stop(at: Long, out: MutableList<Session>) {
    end(at, out)
    next = null
  }

  fun tick(now: Long, minMs: Long, out: MutableList<Session>) {
    val waiting = next
    val left = leftAt
    if (waiting != null && now >= waiting.start + minMs) {
      next = null
      end(waiting.start, out)
      out += waiting
      live = waiting
    } else if (left != null && now >= left + patience(minMs)) {
      end(now, out)
    }
  }

  private fun patience(minMs: Long) = if (next != null) LINGER_MS else minMs

  fun deadline(minMs: Long): Long? {
    val settles = next?.let { it.start + minMs }
    val givesUp = if (live != null) leftAt?.let { it + patience(minMs) } else null
    return listOfNotNull(settles, givesUp).minOrNull()
  }
}

/**
 * @param minMs How long something must last before it counts. Shorter
 * stretches (passing through an app, skipping a track) are never recorded.
 */
class Engine(config: Config, private val minMs: Long) {
  var config = config
    private set
  var idle = false
    private set

  private var foreground: Foreground? = null
  private var media: Media? = null
  private val focus = Slot()
  private val music = Slot()
  private val background = mutableMapOf<String, Slot>()
  private var titleChanged = false
  private var titleSentAt = 0L

  /** Sessions that are live right now. */
  fun live(): List<Session> = listOfNotNull(focus.live, music.live) + background.values.mapNotNull { it.live }

  /** When [tick] next has something to do, if ever. The platform sleeps until then. */
  fun deadline(): Long? =
    listOfNotNull(focus.deadline(minMs), music.deadline(minMs), background.values.mapNotNull { it.deadline(minMs) }.minOrNull(),
      if (titleChanged) titleSentAt + TITLE_EVERY_MS else null).minOrNull()

  /** Feeds one signal in. Returns the sessions that started, changed or ended as a result, ready to queue for upload. */
  fun handle(signal: Signal, now: Long): List<Session> {
    val out = mutableListOf<Session>()
    when (signal) {
      is Signal.Focus -> foreground = signal.foreground
      is Signal.Open -> open(signal.apps, now, out)
      is Signal.Title -> foreground = foreground?.copy(title = signal.title)
      is Signal.Playing -> media = signal.media
      is Signal.Idle -> {
        idle = true
        open(emptyList(), signal.since, out)
        // A game keeps going: controllers do not count as input.
        if (focus.live?.category == Category.APP) focus.stop(signal.since, out)
      }
      Signal.Active -> idle = false
      is Signal.Settings -> {
        config = signal.config
        background.values.removeAll { slot ->
          val stop = !config.background || listOfNotNull(slot.live, slot.next).any { !allowed(it) }
          if (stop) slot.stop(now, out)
          stop
        }
        // Whatever the new settings no longer allow ends now, not after a
        // grace period, and what the platform had reported for a source that
        // is now off is forgotten.
        if (!config.wantsForeground()) {
          foreground = null
          idle = false
        }
        if (!config.wantsMedia()) media = null
        for (slot in listOf(focus, music)) {
          if (slot.live?.let { !allowed(it) } == true) slot.stop(now, out)
          if (slot.next?.let { !allowed(it) } == true) slot.next = null
        }
      }
    }
    focus.set(wantFocus(), now)
    music.set(wantMusic(), now)
    followTitle()
    run(now, out)
    return out
  }

  /** Call when [deadline] is reached. */
  fun tick(now: Long): List<Session> = mutableListOf<Session>().also { run(now, it) }

  /** Ends everything, for stopping the tracker. */
  fun stop(now: Long): List<Session> {
    val out = mutableListOf<Session>()
    focus.stop(now, out)
    music.stop(now, out)
    open(emptyList(), now, out)
    foreground = null
    media = null
    idle = false
    titleChanged = false
    return out
  }

  private fun run(now: Long, out: MutableList<Session>) {
    val before = focus.live?.id
    focus.tick(now, minMs, out)
    music.tick(now, minMs, out)
    background.remove(foreground?.app)?.stop(now, out)
    background.values.forEach { it.tick(now, minMs, out) }
    // A background session can settle while focus is still flickering.
    if (background[focus.live?.app]?.live != null) focus.end(now, out)

    if (focus.live?.id != before) {
      // A new session went out with its title; start the clock again.
      titleChanged = false
      titleSentAt = now
    } else if (titleChanged && now >= titleSentAt + TITLE_EVERY_MS) {
      focus.live?.let { out += it }
      titleChanged = false
      titleSentAt = now
    }
  }

  /** Telling a game from any other app: the app says so itself, and the person can correct it either way. */
  private fun gameName(fg: Foreground): String? = when {
    config.isMarkedNotGame(fg.app) -> null
    fg.game || config.isMarkedGame(fg.app) -> fg.name
    else -> null
  }

  /** One slot per app, even if it has multiple ongoing services. */
  private fun open(apps: List<Foreground>, now: Long, out: MutableList<Session>) {
    val previous = background.toMutableMap()
    background.clear()
    if (config.background && config.wantsForeground() && !idle) {
      for (app in apps) {
        if (app.app == foreground?.app || app.app in background) continue
        val want = wantApp(app, true) ?: continue
        val slot = previous.remove(app.app) ?: Slot()
        if (slot.live?.let { !want.continues(it) } == true) slot.stop(now, out)
        slot.set(want, now)
        slot.next = slot.next?.copy(background = true)
        background[app.app] = slot
        if (background.size == 126) break // Reserve focus and music within the server limit.
      }
    }
    previous.values.forEach { it.stop(now, out) }
  }

  /** The privacy rule for what has focus. */
  private fun wantFocus(): Want? {
    return wantApp(foreground ?: return null, false)
  }

  private fun wantApp(fg: Foreground, background: Boolean): Want? {
    if (config.isExcluded(fg.app)) return null
    // A game is a game: with games off it is not reported as an app instead.
    val game = gameName(fg)
    val category = if (game != null) Category.GAME else Category.APP
    if (!config.categoryOn(category) || (idle && category == Category.APP)) return null
    val title = if (!background && category == Category.APP && config.windowTitles && fg.title.isNotEmpty()) fg.title else null
    return Want(category, fg.app, game ?: fg.name, title, null)
  }

  /** The privacy rule for what is playing. */
  private fun wantMusic(): Want? {
    val m = media ?: return null
    if (!config.categoryOn(Category.MUSIC) || config.isExcluded(m.source)) return null
    return Want(Category.MUSIC, m.source, m.sourceName, m.title, m.artist.ifEmpty { null })
  }

  /** Keeps the live app session's title current, to be sent at a calm rate. */
  private fun followTitle() {
    val want = wantFocus() ?: return
    focus.live?.let {
      if (want.continues(it) && it.title != want.title) {
        focus.live = it.copy(title = want.title)
        titleChanged = titleChanged || focus.leftAt == null
      }
    }
    focus.next?.let {
      if (want.continues(it) && it.title != want.title) {
        focus.next = it.copy(title = want.title)
        titleChanged = titleChanged || focus.leftAt == null
      }
    }
  }

  /** Whether a session already under way may continue under these settings. */
  private fun allowed(s: Session) =
    config.categoryOn(s.category) && !config.isExcluded(s.app) && (s.title == null || s.category != Category.APP || config.windowTitles)
}
