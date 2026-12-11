package dev.lh3k.ima.tracker

import android.content.ComponentName
import android.content.Context
import android.graphics.Bitmap
import android.media.MediaMetadata
import android.media.session.MediaController
import android.media.session.MediaSession
import android.media.session.MediaSessionManager
import android.media.session.PlaybackState
import android.os.Handler
import android.service.notification.NotificationListenerService
import dev.lh3k.ima.tracker.core.Media

/**
 * Holds the notification access Android asks for before it shows an app the
 * media sessions. It only notices the access coming and going: no
 * notification is read or kept.
 */
class MediaListener : NotificationListenerService() {
  override fun onListenerConnected() {
    // Access was just granted, or the system rebound us: let the tracker
    // start watching media if music is switched on.
    TrackerService.reload(this)
  }

  override fun onListenerDisconnected() {
    // Access was taken away: the tracker stops watching media.
    TrackerService.reload(this)
  }
}

/**
 * Reports what is playing, from the system's media sessions. Entirely
 * callbacks: the system calls in when a session appears, starts, stops or
 * changes track, and nothing runs in between. While music is switched off
 * this is stopped, so the tracker is not told about media at all.
 */
class MediaWatcher(private val context: Context, private val handler: Handler, private val names: (String) -> String, private val report: (Media?, Bitmap?) -> Unit) {
  private val manager = context.getSystemService(Context.MEDIA_SESSION_SERVICE) as MediaSessionManager
  private val component = ComponentName(context, MediaListener::class.java)
  private val watched = LinkedHashMap<MediaSession.Token, Pair<MediaController, MediaController.Callback>>()
  private val sessionsChanged = MediaSessionManager.OnActiveSessionsChangedListener { attach(it ?: emptyList()) }

  var running = false
    private set

  /** False when the person has not given notification access. */
  fun start(): Boolean {
    if (running) return true
    return try {
      manager.addOnActiveSessionsChangedListener(sessionsChanged, component, handler)
      running = true
      attach(manager.getActiveSessions(component))
      true
    } catch (e: SecurityException) {
      false
    }
  }

  fun stop() {
    if (!running) return
    running = false
    manager.removeOnActiveSessionsChangedListener(sessionsChanged)
    watched.values.forEach { (controller, callback) -> controller.unregisterCallback(callback) }
    watched.clear()
  }

  private fun attach(controllers: List<MediaController>) {
    val tokens = controllers.map { it.sessionToken }.toSet()
    watched.entries.removeAll { (token, pair) ->
      (token !in tokens).also { gone -> if (gone) pair.first.unregisterCallback(pair.second) }
    }
    // Rebuilt in the system's order, which puts the session it considers
    // current first.
    val ordered = LinkedHashMap<MediaSession.Token, Pair<MediaController, MediaController.Callback>>()
    for (controller in controllers) {
      ordered[controller.sessionToken] = watched[controller.sessionToken] ?: run {
        val callback = object : MediaController.Callback() {
          override fun onPlaybackStateChanged(state: PlaybackState?) = refresh()
          override fun onMetadataChanged(metadata: MediaMetadata?) = refresh()
          override fun onSessionDestroyed() = refresh()
        }
        controller.registerCallback(callback, handler)
        controller to callback
      }
    }
    watched.clear()
    watched.putAll(ordered)
    refresh()
  }

  private fun refresh() {
    if (!running) return
    val playing = watched.values.map { it.first }.firstOrNull { it.playbackState?.state == PlaybackState.STATE_PLAYING }
    val metadata = playing?.metadata
    val title = metadata?.getString(MediaMetadata.METADATA_KEY_TITLE) ?: metadata?.getString(MediaMetadata.METADATA_KEY_DISPLAY_TITLE)
    if (playing == null || title.isNullOrBlank()) {
      report(null, null)
      return
    }
    val artist = metadata?.getString(MediaMetadata.METADATA_KEY_ARTIST) ?: metadata?.getString(MediaMetadata.METADATA_KEY_ALBUM_ARTIST) ?: ""
    val cover = metadata?.getBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART) ?: metadata?.getBitmap(MediaMetadata.METADATA_KEY_ART) ?: metadata?.getBitmap(MediaMetadata.METADATA_KEY_DISPLAY_ICON)
    report(Media(playing.packageName, names(playing.packageName), title.trim(), artist.trim()), cover)
  }
}
