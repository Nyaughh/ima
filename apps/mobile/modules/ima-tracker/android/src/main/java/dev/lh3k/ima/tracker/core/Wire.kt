package dev.lh3k.ima.tracker.core

import org.json.JSONArray
import org.json.JSONObject

// The JSON shapes shared with the desktop tracker and the backend: a session
// as /v1/sync takes it, and the settings as the desktop's config.json has them.

fun Session.toJson(): JSONObject = JSONObject().apply {
  put("id", id)
  put("category", category.wire)
  if (background) put("background", true)
  put("app", app)
  put("name", name)
  title?.let { put("title", it) }
  detail?.let { put("detail", it) }
  put("start", start)
  put("end", end ?: JSONObject.NULL)
  art?.let { put("art", it) }
}

fun Art.toJson(): JSONObject = JSONObject().put("id", id).put("type", mime).put("data", data)

fun sessionFromJson(o: JSONObject): Session? {
  val category = Category.entries.firstOrNull { it.wire == o.optString("category") } ?: return null
  val id = o.optString("id")
  if (id.isEmpty()) return null
  return Session(
    id = id,
    category = category,
    app = o.optString("app"),
    name = o.optString("name"),
    title = if (o.isNull("title")) null else o.optString("title"),
    detail = if (o.isNull("detail")) null else o.optString("detail"),
    start = o.optLong("start"),
    end = if (o.isNull("end")) null else o.optLong("end"),
    background = o.optBoolean("background", false),
    art = if (o.isNull("art")) null else o.optString("art"),
  )
}

fun Config.toJson(): JSONObject = JSONObject().apply {
  put("server", server)
  put("handle", handle)
  put("paused", paused)
  put("categories", JSONObject().put("music", categories.music).put("apps", categories.apps).put("games", categories.games))
  put("window_titles", windowTitles)
  put("background", background)
  put("exclude", JSONArray(exclude))
  put("games", JSONArray(games))
  put("not_games", JSONArray(notGames))
  put("idle_minutes", idleMinutes)
  put("public_history", publicHistory)
  put("auto_update", autoUpdate)
}

/** Anything missing keeps its default, as on the desktop. */
fun configFromJson(o: JSONObject): Config {
  val d = Config()
  val c = o.optJSONObject("categories") ?: JSONObject()
  fun list(name: String): List<String> {
    val a = o.optJSONArray(name) ?: return emptyList()
    return (0 until a.length()).map { a.optString(it) }.filter { it.isNotEmpty() }
  }
  return Config(
    server = o.optString("server", d.server),
    handle = o.optString("handle", d.handle),
    paused = o.optBoolean("paused", d.paused),
    categories = Categories(c.optBoolean("music", true), c.optBoolean("apps", true), c.optBoolean("games", true)),
    background = o.optBoolean("background", false),
    windowTitles = o.optBoolean("window_titles", d.windowTitles),
    exclude = list("exclude"),
    games = list("games"),
    notGames = list("not_games"),
    idleMinutes = o.optInt("idle_minutes", d.idleMinutes),
    publicHistory = o.optBoolean("public_history", d.publicHistory),
    autoUpdate = o.optBoolean("auto_update", d.autoUpdate),
  )
}
