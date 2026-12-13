package dev.lh3k.ima.tracker

import android.app.ActivityManager
import android.app.AppOpsManager
import android.app.Application
import android.app.KeyguardManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.app.usage.UsageEvents
import android.app.usage.UsageStatsManager
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.graphics.Bitmap
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import android.os.Process
import android.provider.Settings
import dev.lh3k.ima.tracker.core.Art
import dev.lh3k.ima.tracker.core.Category
import dev.lh3k.ima.tracker.core.Config
import dev.lh3k.ima.tracker.core.Engine
import dev.lh3k.ima.tracker.core.Foreground
import dev.lh3k.ima.tracker.core.LINK_NOT_REGISTERED
import dev.lh3k.ima.tracker.core.LINK_OFFLINE
import dev.lh3k.ima.tracker.core.LINK_OK
import dev.lh3k.ima.tracker.core.Media
import dev.lh3k.ima.tracker.core.Msg
import dev.lh3k.ima.tracker.core.Session
import dev.lh3k.ima.tracker.core.Signal
import dev.lh3k.ima.tracker.core.Usage
import dev.lh3k.ima.tracker.core.Worker
import java.io.File
import java.util.TimeZone
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.atomic.AtomicInteger

/** Something must last this long before it counts, as on the desktop. */
private const val MIN_SESSION_MS = 5_000L

/** How often the foreground app is looked up, and only while the screen is on. */
private const val POLL_MS = 5_000L
private const val HEARTBEAT_MS = 30_000L

/** How far back to look for the app that is already in front when watching starts. */
private const val LOOKBACK_MS = 3_600_000L
private const val CHANNEL = "tracking"
private const val NOTIFICATION = 1
private const val UPDATE_FIRST_MS = 2 * 60 * 1000L
private const val UPDATE_EVERY_MS = 6 * 60 * 60 * 1000L

/**
 * The tracker. It runs on its own, with or without the settings screen, and
 * only while there is something to do: paused, signed out or with every
 * category off, it is stopped and nothing of the app is running.
 *
 * What wakes it:
 *  - media: callbacks from the system's media sessions, nothing in between;
 *  - the foreground app: Android has no callback for it, so the usage events
 *    are read every 5 seconds, and not at all while the screen is off;
 *  - one timer for the engine's next deadline, one 30 second heartbeat while
 *    something is live.
 *
 * It lives in its own process (":tracker" in the manifest), apart from the
 * settings screen, so what stays in memory all day is this file and its few
 * neighbours and not React Native. The two sides share files (see [Store] and
 * [Status]) and nothing else.
 *
 * Everything here runs on the main thread except the upload worker.
 */
class TrackerService : Service() {
  private val handler = Handler(Looper.getMainLooper())
  private val queue = LinkedBlockingQueue<Msg>()
  private val names = HashMap<String, Foreground?>()
  private lateinit var store: Store
  private lateinit var engine: Engine
  private var media: MediaWatcher? = null
  private var lastMedia: Media? = null
  /** Each app's icon once it is read (null: it has none). */
  private val pictures = HashMap<String, Art?>()
  /** The cover of what is playing: its title, artist and picture. */
  private var cover: Triple<String, String, Art>? = null
  private var worker: Thread? = null
  private var listening = false

  private var polling = false
  private var pollFrom = 0L
  private var observed = Usage()
  private var watchingSince = 0L
  private var readFailed = false
  private var beating = false
  private var notified: String? = null

  private val link = AtomicInteger(LINK_OK)

  override fun onBind(intent: Intent?): IBinder? = null

  override fun onCreate() {
    super.onCreate()
    store = Store(this)
    val config = store.config()
    val key = store.key()
    engine = Engine(config, MIN_SESSION_MS)
    createChannel()
    if (!enterForeground() || !shouldRun(config, key != null)) {
      stopSelf()
      return
    }
    worker = Thread(Worker(queue, Http, config.server, key, File(filesDir, "queue.json"), link, ::now, ::utcOffset) { handler.post(::publish) }, "ima-sync").also { it.start() }
    queue.offer(Msg.Settings(config.publicHistory))
    media = MediaWatcher(this, handler, { describe(it)?.name ?: it }, ::onMedia)

    val filter = IntentFilter().apply {
      addAction(Intent.ACTION_SCREEN_ON)
      addAction(Intent.ACTION_SCREEN_OFF)
      addAction(Intent.ACTION_USER_PRESENT)
    }
    if (Build.VERSION.SDK_INT >= 33) registerReceiver(screen, filter, Context.RECEIVER_NOT_EXPORTED) else registerReceiver(screen, filter)
    // Usage access is given in Settings; this is told the moment it is.
    ops.startWatchingMode(AppOpsManager.OPSTR_GET_USAGE_STATS, packageName, accessChanged)
    listening = true
    wire()
    publish()
    // Whatever asked for an update to be confirmed has been dealt with or is stale.
    (getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager).cancel(Updater.NOTIFICATION)
    handler.postDelayed(updateCheck, UPDATE_FIRST_MS)
  }

  /** Looks for a new release now and then; the updater itself decides whether it is time. */
  private val updateCheck = object : Runnable {
    override fun run() {
      Thread({ Updater.run(applicationContext, false) }, "ima-update").start()
      handler.postDelayed(this, UPDATE_EVERY_MS)
    }
  }

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    if (worker == null) return START_NOT_STICKY
    // Every start that asked for a foreground service must be answered.
    enterForeground()
    if (intent?.action == ACTION_PAUSE) {
      store.save(store.config().copy(paused = true))
      stopSelf()
      return START_NOT_STICKY
    }
    // Anything else means "the settings or the access may have changed".
    val config = store.config()
    when {
      !shouldRun(config, store.hasKey()) -> stopSelf()
      config != engine.config -> apply(config)
      else -> wire()
    }
    return START_STICKY
  }

  override fun onDestroy() {
    handler.removeCallbacksAndMessages(null)
    media?.stop()
    if (listening) {
      unregisterReceiver(screen)
      ops.stopWatchingMode(accessChanged)
    }
    if (worker != null) {
      // What is live ends now; the worker sends that and then exits.
      engine.stop(now()).forEach { queue.offer(Msg.Upsert(it)) }
      queue.offer(Msg.Quit)
    }
    Status.write(this, emptyList(), link.get())
    super.onDestroy()
  }

  /** New settings while running. */
  private fun apply(config: Config) {
    val now = now()
    val out = mutableListOf<Session>()
    // What happened before the change is judged by the settings of the time.
    if (config.background != engine.config.background) stopPolling(now, out) else catchUp(now, out)
    out += engine.handle(Signal.Settings(config), now)
    queue.offer(Msg.Settings(config.publicHistory))
    emit(out)
    wire()
  }

  /**
   * Listens for exactly what the settings ask for. A source whose category is
   * off is not listened to, so the tracker never learns about it.
   */
  private fun wire() {
    val config = engine.config
    val out = mutableListOf<Session>()
    val now = now()

    if (config.wantsMedia() && hasMediaAccess(this)) {
      // Not before the person has given notification access; the listener
      // calls back in when they do, and when they take it away.
      media?.start()
    } else {
      media?.stop()
      if (lastMedia != null) {
        // No longer told what is playing, so nothing is.
        lastMedia = null
        catchUp(now, out)
        out += engine.handle(Signal.Playing(null), now)
      }
    }

    if (config.wantsForeground() && hasUsageAccess(this) && interactive()) startPolling(now, out) else stopPolling(now, out)
    emit(out)
  }

  private fun interactive(): Boolean {
    val power = getSystemService(Context.POWER_SERVICE) as PowerManager
    val keyguard = getSystemService(Context.KEYGUARD_SERVICE) as KeyguardManager
    return power.isInteractive && !keyguard.isKeyguardLocked
  }

  private val screen = object : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
      wire()
      // SCREEN_ON can arrive before the keyguard state changes. Some
      // devices with no secure lock do not send a later USER_PRESENT.
      handler.removeCallbacks(recheckScreen)
      if (intent.action != Intent.ACTION_SCREEN_OFF && !polling) handler.postDelayed(recheckScreen, 1_000)
    }
  }

  private val recheckScreen = Runnable { wire() }

  private val ops by lazy { getSystemService(Context.APP_OPS_SERVICE) as AppOpsManager }
  private val accessChanged = AppOpsManager.OnOpChangedListener { _, _ -> handler.post(::wire) }

  private val usage by lazy { getSystemService(Context.USAGE_STATS_SERVICE) as UsageStatsManager }

  private fun startPolling(now: Long, out: MutableList<Session>) {
    if (polling) return
    polling = true
    watchingSince = now
    observed = Usage()
    pollFrom = now - LOOKBACK_MS
    catchUp(now, out)
    handler.postDelayed(poll, POLL_MS)
  }

  private fun stopPolling(now: Long, out: MutableList<Session>) {
    if (!polling) return
    polling = false
    handler.removeCallbacks(poll)
    observed = Usage()
    readFailed = false
    out += engine.handle(Signal.Focus(null), now)
    out += engine.handle(Signal.Open(emptyList()), now)
  }

  private val poll = object : Runnable {
    override fun run() {
      if (!interactive() || !hasUsageAccess(this@TrackerService)) wire() else step(null)
      if (polling) handler.postDelayed(this, POLL_MS)
    }
  }

  private fun catchUp(now: Long, out: MutableList<Session>) {
    if (!polling || now <= pollFrom) return
    val background = engine.config.background
    val found = runCatching { usage.queryEvents(pollFrom, now) }.getOrNull()
    readFailed = found == null
    val first = pollFrom < watchingSince
    val event = UsageEvents.Event()
    while (found != null && found.hasNextEvent() && found.getNextEvent(event)) {
      if (!observed.accept(event.eventType, event.packageName, event.className, event.timeStamp, background)) continue
      if (!first) feed(event.timeStamp.coerceIn(watchingSince, now), out)
    }
    // Some phones provide only aggregate usage, or deliver resume events
    // late. Only a recent, newer last-use time may replace an observation.
    if (observed.latest < now - POLL_MS) {
      val from = maxOf(pollFrom, now - 30_000L)
      val recent = runCatching { usage.queryUsageStats(UsageStatsManager.INTERVAL_DAILY, from, now) }.getOrNull()
        ?.filter { it.lastTimeUsed in from until now && it.lastTimeUsed > observed.latest }
        ?.maxByOrNull { it.lastTimeUsed }
      if (recent != null) {
        readFailed = false
        observed.accept(UsageEvents.Event.ACTIVITY_RESUMED, recent.packageName, null, recent.lastTimeUsed, background)
        if (!first) feed(maxOf(watchingSince, recent.lastTimeUsed), out)
      }
    }
    if (readFailed) {
      // Never let a failed read keep an old app alive indefinitely.
      observed = Usage()
      feed(now, out)
      pollFrom = now
      return
    }
    if (first) feed(now, out)
    pollFrom = maxOf(watchingSince, now - 30_000L)
  }

  private fun feed(at: Long, out: MutableList<Session>) {
    drain(at, out)
    out += engine.handle(Signal.Focus(observed.focused?.let(::describe)), at)
    if (engine.config.background) {
      val apps = observed.ongoing.mapNotNull(::describe)
      out += engine.handle(Signal.Open(apps), at)
    }
  }

  /** Lets every deadline up to a time fire, in order. */
  private fun drain(to: Long, out: MutableList<Session>) {
    repeat(16) {
      val due = engine.deadline()?.takeIf { it <= to } ?: return
      out += engine.tick(due)
    }
  }

  /** Brings the engine up to now, then gives it a signal, if there is one. */
  private fun step(signal: Signal?) {
    val now = now()
    val out = mutableListOf<Session>()
    catchUp(now, out)
    drain(now, out)
    if (signal != null) out += engine.handle(signal, now)
    emit(out)
  }

  private fun onMedia(playing: Media?, bitmap: Bitmap?) {
    // Players often add the cover a moment after the title: then the track
    // is the same, and only the cover is new.
    val coverCame = playing != null && playing == lastMedia && cover == null && bitmap != null
    if (playing == lastMedia && !coverCame) return
    val art = bitmap?.let(Pictures::cover)
    cover = if (playing != null && art != null) Triple(playing.title, playing.artist, art) else null
    if (coverCame) {
      if (art != null) resendLive { it.category == Category.MUSIC }
      return
    }
    lastMedia = playing
    step(Signal.Playing(playing))
  }

  /** Queues a session the engine allowed, with its picture if there is one. The picture goes with it, so nothing is sent for anything not shared. */
  private fun send(s: Session) {
    val art = when (s.category) {
      Category.MUSIC -> cover?.takeIf { (title, artist) -> s.title == title && (s.detail ?: "") == artist }?.third
      else -> {
        if (pictures.size > 500) pictures.clear()
        pictures.getOrPut(s.app) { Pictures.icon(this, s.app) }
      }
    }
    if (art != null) queue.offer(Msg.Picture(art))
    queue.offer(Msg.Upsert(if (art != null) s.copy(art = art.id) else s))
  }

  private fun resendLive(which: (Session) -> Boolean) {
    engine.live().filter(which).forEach(::send)
  }

  private val deadline = Runnable { step(null) }
  private val beat = object : Runnable {
    override fun run() {
      queue.offer(Msg.Beat)
      handler.postDelayed(this, HEARTBEAT_MS)
    }
  }

  private fun emit(sessions: List<Session>) {
    sessions.forEach(::send)

    handler.removeCallbacks(deadline)
    engine.deadline()?.let { handler.postDelayed(deadline, maxOf(0, it - now())) }

    val live = engine.live().isNotEmpty()
    if (live && !beating) {
      handler.postDelayed(beat, HEARTBEAT_MS)
    } else if (!live && beating) {
      handler.removeCallbacks(beat)
    }
    beating = live

    if (sessions.isNotEmpty()) publish() else refreshNotification()
  }

  private fun refreshNotification() {
    val text = summary()
    if (text != notified) (getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager).notify(NOTIFICATION, notification(text))
  }

  private fun publish() {
    refreshNotification()
    Status.write(this, engine.live(), link.get())
  }

  /**
   * The name to show for a package, and whether it calls itself a game. Null
   * for what is not an app someone opened: this app, the home screen, and
   * system surfaces that have no launcher icon.
   */
  private fun describe(pkg: String): Foreground? = names.getOrPut(pkg) {
    if (pkg == packageName || pkg == home() || packageManager.getLaunchIntentForPackage(pkg) == null) return@getOrPut null
    try {
      val info = packageManager.getApplicationInfo(pkg, 0)
      @Suppress("DEPRECATION")
      val game = (Build.VERSION.SDK_INT >= 26 && info.category == ApplicationInfo.CATEGORY_GAME) || (info.flags and ApplicationInfo.FLAG_IS_GAME) != 0
      Foreground(pkg, packageManager.getApplicationLabel(info).toString(), game)
    } catch (e: PackageManager.NameNotFoundException) {
      null
    }
  }

  private fun home(): String? =
    packageManager.resolveActivity(Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_HOME), PackageManager.MATCH_DEFAULT_ONLY)?.activityInfo?.packageName

  private fun summary(): String {
    val live = engine.live()
    if (link.get() == LINK_NOT_REGISTERED) return "Open ima to reconnect this phone"
    if (link.get() == LINK_OFFLINE) return "Offline · waiting to sync"
    if (live.isNotEmpty()) return live.joinToString(" · ") {
      if (it.background) "${it.name} (background)" else it.title ?: it.name
    }
    return when {
      !engine.config.wantsForeground() -> "Waiting for music"
      !hasUsageAccess(this) -> "Allow usage access for ima to share apps"
      !interactive() -> "Waiting for unlock"
      readFailed -> "Cannot read app usage · check usage access"
      !engine.config.categories.apps -> "Waiting for a game"
      else -> "Waiting for another app · keep it open for 5 seconds"
    }
  }

  private fun createChannel() {
    if (Build.VERSION.SDK_INT < 26) return
    val channel = NotificationChannel(CHANNEL, "Tracking", NotificationManager.IMPORTANCE_MIN).apply {
      description = "Shown while ima is sharing what you are doing"
      setShowBadge(false)
    }
    (getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager).createNotificationChannel(channel)
  }

  private fun notification(text: String): Notification {
    notified = text
    val immutable = PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
    val open = packageManager.getLaunchIntentForPackage(packageName)?.let { PendingIntent.getActivity(this, 0, it, immutable) }
    val pause = PendingIntent.getService(this, 1, Intent(this, TrackerService::class.java).setAction(ACTION_PAUSE), immutable)
    @Suppress("DEPRECATION")
    val builder = if (Build.VERSION.SDK_INT >= 26) Notification.Builder(this, CHANNEL) else Notification.Builder(this).setPriority(Notification.PRIORITY_MIN)
    builder
      .setSmallIcon(R.drawable.ima_status)
      .setContentTitle("ima")
      .setContentText(text)
      .setOngoing(true)
      .setShowWhen(false)
      .setOnlyAlertOnce(true)
      .setContentIntent(open)
      .addAction(Notification.Action.Builder(null, "Pause", pause).build())
    if (Build.VERSION.SDK_INT >= 31) builder.setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE)
    return builder.build()
  }

  /** False where Android will not let the service run in the foreground right now. */
  private fun enterForeground(): Boolean = try {
    val shown = notification(notified ?: summary())
    if (Build.VERSION.SDK_INT >= 34) startForeground(NOTIFICATION, shown, ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE) else startForeground(NOTIFICATION, shown)
    true
  } catch (e: Exception) {
    false
  }

  companion object {
    const val ACTION_PAUSE = "dev.lh3k.ima.tracker.PAUSE"

    fun now() = System.currentTimeMillis()
    fun utcOffset() = TimeZone.getDefault().getOffset(now()) / 60_000

    fun shouldRun(config: Config, hasKey: Boolean) = config.isSetUp() && hasKey && !config.paused && (config.wantsForeground() || config.wantsMedia())

    /**
     * Brings the service in line with the saved settings: starts it, stops it,
     * or has it read them again. Works from either process, on any thread.
     */
    fun reload(context: Context) {
      val app = context.applicationContext
      val store = Store(app)
      val intent = Intent(app, TrackerService::class.java)
      if (shouldRun(store.config(), store.hasKey())) {
        try {
          if (Build.VERSION.SDK_INT >= 26) app.startForegroundService(intent) else app.startService(intent)
        } catch (e: Exception) {
          // Android refused a start from the background; opening the app starts it.
        }
      } else {
        app.stopService(intent)
      }
      Status.changed(app)
    }

    /** Whether this is the tracker's own process, where React Native is never loaded. */
    @JvmStatic
    fun inTrackerProcess(): Boolean {
      val name = if (Build.VERSION.SDK_INT >= 28) {
        Application.getProcessName()
      } else {
        runCatching { File("/proc/self/cmdline").readText().trim('\u0000', ' ') }.getOrDefault("")
      }
      return name.endsWith(":tracker")
    }

    fun isRunning(context: Context): Boolean {
      val manager = context.getSystemService(Context.ACTIVITY_SERVICE) as ActivityManager
      @Suppress("DEPRECATION")
      return manager.getRunningServices(Int.MAX_VALUE).any { it.service.className == TrackerService::class.java.name }
    }

    fun hasUsageAccess(context: Context): Boolean {
      val ops = context.getSystemService(Context.APP_OPS_SERVICE) as AppOpsManager
      @Suppress("DEPRECATION")
      val mode = if (Build.VERSION.SDK_INT >= 29) {
        ops.unsafeCheckOpNoThrow(AppOpsManager.OPSTR_GET_USAGE_STATS, Process.myUid(), context.packageName)
      } else {
        ops.checkOpNoThrow(AppOpsManager.OPSTR_GET_USAGE_STATS, Process.myUid(), context.packageName)
      }
      return mode == AppOpsManager.MODE_ALLOWED
    }

    fun hasMediaAccess(context: Context): Boolean {
      val enabled = Settings.Secure.getString(context.contentResolver, "enabled_notification_listeners") ?: return false
      val mine = ComponentName(context, MediaListener::class.java)
      return enabled.split(':').any { ComponentName.unflattenFromString(it) == mine }
    }

    /** The basic build has no MediaListener, so it cannot be given access to media. See build.gradle. */
    fun isBasic(context: Context): Boolean =
      try {
        context.packageManager.getServiceInfo(ComponentName(context, MediaListener::class.java), 0)
        false
      } catch (e: PackageManager.NameNotFoundException) {
        true
      }
  }
}

/** Starts the tracker again after the phone restarts or the app is updated, if it was on. */
class BootReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) {
    if (intent.action == Intent.ACTION_BOOT_COMPLETED || intent.action == Intent.ACTION_MY_PACKAGE_REPLACED) TrackerService.reload(context)
  }
}
