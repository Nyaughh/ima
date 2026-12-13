package dev.lh3k.ima.tracker.core

/** Android usage events can arrive after a poll has advanced. Re-read an
 * overlapping window and apply each transition once, in timestamp order.
 * A fresh watch establishes current state without replaying past sessions. */
class Usage {
  var focused: String? = null
    private set
  private val services = mutableSetOf<Pair<String, String>>()
  val ongoing get() = services.map { it.first }.distinct()
  var latest = Long.MIN_VALUE
    private set
  private val seen = mutableSetOf<Triple<Int, String?, String?>>()

  fun accept(type: Int, pkg: String?, component: String?, at: Long, background: Boolean): Boolean {
    if (at < latest) return false
    // UsageEvents.Event values, including events introduced in Android 10.
    when (type) {
      1, 16, 17, 26, 27 -> Unit
      19, 20 -> if (!background) return false
      else -> return false
    }
    if (at > latest) seen.clear()
    latest = at
    if (!seen.add(Triple(type, pkg, component))) return false
    when (type) {
      1 -> focused = pkg // ACTIVITY_RESUMED
      16, 17 -> focused = null // screen off or keyguard
      19 -> if (pkg != null) services.add(pkg to component.orEmpty())
      20 -> if (pkg != null) services.remove(pkg to component.orEmpty())
      26, 27 -> { // shutdown or startup
        services.clear()
        focused = null
      }
    }
    return true
  }
}
