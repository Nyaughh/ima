package dev.lh3k.ima.tracker.core

import java.security.SecureRandom

enum class Category(val wire: String) {
  MUSIC("music"),
  GAME("game"),
  APP("app"),
}

/** One stretch of doing one thing, as it is sent to the backend. `end` is null while it is still going. */
data class Session(
  val id: String,
  val category: Category,
  /** Stable id of the app: its package name. */
  val app: String,
  /** Name to show for the app. */
  val name: String,
  val title: String?,
  val detail: String?,
  val start: Long,
  val end: Long?,
  /** The name of its picture (an app icon or a track cover), see [Art]. */
  val art: String? = null,
  val background: Boolean = false,
)

/**
 * A small picture for sessions: an app's icon or a track's cover, a PNG or
 * JPEG of at most 16 kB, named by the first 32 hex digits of its SHA-256 and
 * sent once. `data` is base64, made by the platform.
 */
data class Art(val id: String, val mime: String, val data: String) {
  companion object {
    const val MAX_BYTES = 16 * 1024

    /** From the picture and its SHA-256; null if it is too big to send. */
    fun of(mime: String, bytes: ByteArray, sha256: ByteArray, base64: (ByteArray) -> String): Art? {
      if (bytes.isEmpty() || bytes.size > MAX_BYTES) return null
      return Art(sha256.take(16).joinToString("") { "%02x".format(it) }, mime, base64(bytes))
    }
  }
}

/** The app the person is looking at, as Android reports it. */
data class Foreground(
  val app: String,
  val name: String,
  /** Whether the app declares itself a game. Used only on the device. */
  val game: Boolean = false,
  /** Android does not expose window titles; kept so the engine matches the desktop one. */
  val title: String = "",
)

/** What is playing, as Android reports it. */
data class Media(val source: String, val sourceName: String, val title: String, val artist: String)

/** Everything the platform tells the engine. */
sealed interface Signal {
  data class Focus(val foreground: Foreground?) : Signal
  data class Open(val apps: List<Foreground>) : Signal
  data class Title(val title: String) : Signal
  data class Playing(val media: Media?) : Signal
  data class Idle(val since: Long) : Signal
  data object Active : Signal
  data class Settings(val config: Config) : Signal
}

data class Categories(val music: Boolean = true, val apps: Boolean = true, val games: Boolean = true)

/** The person's settings. The device key is not in here; it is kept encrypted, apart. */
data class Config(
  val server: String = "",
  val handle: String = "",
  /** Stops everything, whatever the switches below say. */
  val paused: Boolean = false,
  val categories: Categories = Categories(),
  val windowTitles: Boolean = false,
  val background: Boolean = false,
  /** Apps that are never tracked in any category, by package name. */
  val exclude: List<String> = emptyList(),
  /** Apps to treat as games, and apps wrongly detected as games. */
  val games: List<String> = emptyList(),
  val notGames: List<String> = emptyList(),
  val idleMinutes: Int = 5,
  /** Let anyone see history totals, not only what is live. */
  val publicHistory: Boolean = false,
  /** Install new releases as they are published. */
  val autoUpdate: Boolean = true,
) {
  fun categoryOn(category: Category) = !paused && when (category) {
    Category.MUSIC -> categories.music
    Category.APP -> categories.apps
    Category.GAME -> categories.games
  }

  fun isExcluded(app: String) = listed(exclude, app)
  fun isMarkedGame(app: String) = listed(games, app)
  fun isMarkedNotGame(app: String) = listed(notGames, app)

  /** Whether anything needs the foreground app. When this is false the platform does not look for it at all. */
  fun wantsForeground() = !paused && (categories.apps || categories.games)

  /** Whether anything needs the media sessions. Same rule. */
  fun wantsMedia() = !paused && categories.music

  fun isSetUp() = server.isNotEmpty() && handle.isNotEmpty()

  private fun listed(list: List<String>, id: String) = list.any { it.equals(id, ignoreCase = true) }
}

/** Ids and keys made on the device. */
object Ids {
  private val random = SecureRandom()

  private fun hex(count: Int): String {
    val bytes = ByteArray(count).also(random::nextBytes)
    return bytes.joinToString("") { "%02x".format(it) }
  }

  /** A session id: time first so ids sort by start, then random. */
  fun sessionId(now: Long) = "%012x".format(now and 0xffff_ffff_ffffL) + hex(8)

  /** A device key: 256 random bits. The server only ever stores its hash. */
  fun deviceKey() = hex(32)
}
