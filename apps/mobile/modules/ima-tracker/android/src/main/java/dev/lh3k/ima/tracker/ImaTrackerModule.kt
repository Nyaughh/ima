package dev.lh3k.ima.tracker

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.net.Uri
import android.os.Build
import android.provider.Settings
import dev.lh3k.ima.tracker.core.Ids
import dev.lh3k.ima.tracker.core.LINK_NOT_REGISTERED
import dev.lh3k.ima.tracker.core.configFromJson
import dev.lh3k.ima.tracker.core.pairingCode
import dev.lh3k.ima.tracker.core.forget
import dev.lh3k.ima.tracker.core.stillRegistered
import dev.lh3k.ima.tracker.core.register
import dev.lh3k.ima.tracker.core.sentence
import dev.lh3k.ima.tracker.core.toJson
import expo.modules.kotlin.exception.CodedException
import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition
import org.json.JSONArray
import org.json.JSONObject

/**
 * What the settings screen can do. The tracker itself is [TrackerService],
 * in another process, and does not need this module or the screen to be
 * alive. Values cross to JavaScript as JSON text so both sides read one shape.
 */
class ImaTrackerModule : Module() {
  private val context: Context
    get() = appContext.reactContext ?: throw CodedException("ERR_NO_CONTEXT", "The app is not ready", null)

  private var listening = false
  private val changed = object : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
      sendEvent("onChange", mapOf<String, Any?>())
    }
  }

  private fun signOut(store: Store) {
    store.setKey(null)
    store.save(store.config().copy(server = "", handle = "", publicHistory = false))
    context.deleteFile("queue.json")
    TrackerService.reload(context)
  }
  override fun definition() = ModuleDefinition {
    Name("ImaTracker")

    Events("onChange")

    OnCreate {
      appContext.reactContext?.let {
        val filter = IntentFilter(Status.CHANGED)
        if (Build.VERSION.SDK_INT >= 33) it.registerReceiver(changed, filter, Context.RECEIVER_NOT_EXPORTED) else it.registerReceiver(changed, filter)
        listening = true
        // Opening the app is the one moment Android always lets the tracker start.
        TrackerService.reload(it)
        // It is also a good moment to look for a new release, tracker or no tracker.
        val app = it.applicationContext
        Thread({ Updater.run(app, false) }, "ima-update").start()
      }
    }

    OnDestroy {
      if (listening) appContext.reactContext?.unregisterReceiver(changed)
      listening = false
    }

    // Access is given in Settings, so coming back is when it may have changed.
    OnActivityEntersForeground {
      appContext.reactContext?.let(TrackerService::reload)
    }

    Function("getState") {
      val store = Store(context)
      val config = store.config()
      val registered = store.hasKey() && config.isSetUp()
      val running = TrackerService.isRunning(context)
      // What the tracker last wrote is only true while it is running.
      val status = if (running) Status.read(context) else null
      JSONObject()
        .put("config", config.toJson())
        .put("registered", registered)
        .put("running", running)
        .put("link", if (registered) status?.optInt("link") ?: 0 else LINK_NOT_REGISTERED)
        .put("live", status?.optJSONArray("live") ?: JSONArray())
        .put(
          "access",
          JSONObject()
            .put("usage", TrackerService.hasUsageAccess(context))
            .put("media", TrackerService.hasMediaAccess(context))
            .put("notifications", Build.VERSION.SDK_INT < 33 || context.checkSelfPermission("android.permission.POST_NOTIFICATIONS") == 0),
        )
        .put("device", Build.MODEL ?: "Android")
        .put("basic", TrackerService.isBasic(context))
        .put("update", Updater.status(context))
        .toString()
    }

    // Saves the switches. The server and handle are only ever set by `connect`.
    Function("setConfig") { json: String ->
      val store = Store(context)
      val before = store.config()
      val next = configFromJson(JSONObject(json)).copy(server = before.server, handle = before.handle)
      store.save(next)
      if (next.publicHistory != before.publicHistory && store.hasKey() && !TrackerService.shouldRun(next, true)) {
        // The tracker is not running to carry this setting, so it goes alone.
        Thread {
          runCatching {
            val key = store.key() ?: return@runCatching
            val body = JSONObject().put("v", 1).put("now", TrackerService.now()).put("sessions", JSONArray()).put("open", JSONArray())
              .put("settings", JSONObject().put("public_history", next.publicHistory))
            Http.post(next.server.trimEnd('/') + "/v1/sync", key, body.toString())
          }
        }.start()
      }
      TrackerService.reload(context)
    }

    // Claims a name or joins one. The key is made here and only its hash ever
    // reaches the server. `pair` is a code from another device on the name;
    // `invite` is for a new name on a server that asks for one. Answers
    // whether the name is new.
    AsyncFunction("connect") { server: String, handle: String, invite: String, pair: String ->
      val store = Store(context)
      val address = server.trim().trimEnd('/')
      val name = handle.trim().lowercase()
      if (!address.startsWith("https://") && !address.startsWith("http://")) throw CodedException("ERR_SERVER", "The server address starts with https://", null)
      val key = Ids.deviceKey()
      val code = pair.trim().ifEmpty { null }
      val done = register(Http, address, name, key, Build.MODEL ?: "Android", "android", invite.trim().ifEmpty { null }, code).getOrElse {
        throw CodedException("ERR_CONNECT", sentence(it.message ?: "it did not work"), null)
      }
      store.setKey(key)
      val before = store.config()
      // A phone that joins a name takes on that name's sharing choice.
      store.save(before.copy(server = address, handle = name, publicHistory = if (code != null) done.publicHistory else before.publicHistory))
      TrackerService.reload(context)
      done.created
    }

    AsyncFunction("update") {
      Updater.run(context, true)?.let { throw CodedException("ERR_UPDATE", it, null) }
    }

    AsyncFunction("pairingCode") {
      val store = Store(context)
      val key = store.key() ?: throw CodedException("ERR_NOT_CONNECTED", "This device is not connected", null)
      pairingCode(Http, store.config().server, key).getOrElse { throw CodedException("ERR_PAIR", sentence(it.message ?: "it did not work"), null) }
    }

    // Forgets the key on this device. The handle and its history stay on the server.
    Function("disconnect") {
      signOut(Store(context))
    }

    // Asks the server whether this phone's name still exists. When it does not
    // (deleted from another device), signs the phone out and answers false.
    AsyncFunction("check") {
      val store = Store(context)
      val key = store.key() ?: return@AsyncFunction true
      if (stillRegistered(Http, store.config().server, key) == false) {
        signOut(store)
        false
      } else {
        true
      }
    }

    // Deletes the name on the server, with everything kept for it, then signs
    // this phone out. The other devices on the name find out on their next sync.
    AsyncFunction("forget") {
      val store = Store(context)
      val key = store.key() ?: throw CodedException("ERR_NOT_CONNECTED", "This device is not connected", null)
      forget(Http, store.config().server, key).getOrElse { throw CodedException("ERR_FORGET", sentence(it.message ?: "it did not work"), null) }
      signOut(store)
    }

    // The apps with a launcher icon, for the list of apps to leave out.
    AsyncFunction("apps") {
      val pm = context.packageManager
      val launchers = pm.queryIntentActivities(Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER), 0)
      val seen = HashSet<String>()
      val apps = launchers.mapNotNull { found ->
        val info = found.activityInfo.applicationInfo
        if (info.packageName == context.packageName || !seen.add(info.packageName)) return@mapNotNull null
        info.packageName to pm.getApplicationLabel(info).toString()
      }.sortedBy { it.second.lowercase() }
      JSONArray(apps.map { JSONObject().put("id", it.first).put("name", it.second) }).toString()
    }

    Function("openSettings") { which: String ->
      val intent = when (which) {
        "usage" -> Intent(Settings.ACTION_USAGE_ACCESS_SETTINGS)
        "media" -> Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS)
        else -> Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:${context.packageName}"))
      }
      context.startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }
  }
}
