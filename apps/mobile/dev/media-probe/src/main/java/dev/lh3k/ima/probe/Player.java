package dev.lh3k.ima.probe;

import android.app.Activity;
import android.content.Context;
import android.content.Intent;
import android.media.MediaMetadata;
import android.media.session.MediaSession;
import android.media.session.PlaybackState;
import android.os.Bundle;
import android.widget.TextView;

public class Player extends Activity {
  private static MediaSession session;

  /** Sets what the fake player says it is playing. `stop` pauses it. */
  static void apply(Context context, Intent intent) {
    if (session == null) session = new MediaSession(context.getApplicationContext(), "probe");
    String title = intent.getStringExtra("title");
    String artist = intent.getStringExtra("artist");
    boolean stop = intent.getBooleanExtra("stop", false);
    if (title != null) {
      MediaMetadata.Builder metadata = new MediaMetadata.Builder()
          .putString(MediaMetadata.METADATA_KEY_TITLE, title)
          .putString(MediaMetadata.METADATA_KEY_ARTIST, artist == null ? "" : artist);
      // `cover` (a colour such as #3366cc) gives the track a plain square cover.
      String cover = intent.getStringExtra("cover");
      if (cover != null) {
        android.graphics.Bitmap art = android.graphics.Bitmap.createBitmap(300, 200, android.graphics.Bitmap.Config.ARGB_8888);
        art.eraseColor(android.graphics.Color.parseColor(cover));
        metadata.putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, art);
      }
      session.setMetadata(metadata.build());
    }
    if (title != null || stop) {
      session.setPlaybackState(new PlaybackState.Builder()
          .setActions(PlaybackState.ACTION_PLAY | PlaybackState.ACTION_PAUSE)
          .setState(stop ? PlaybackState.STATE_PAUSED : PlaybackState.STATE_PLAYING, 0, 1f)
          .build());
    }
    session.setActive(true);
  }

  @Override
  protected void onCreate(Bundle saved) {
    super.onCreate(saved);
    TextView text = new TextView(this);
    text.setText("Probe Player");
    text.setPadding(48, 96, 48, 48);
    setContentView(text);
    apply(this, getIntent());
  }

  @Override
  protected void onNewIntent(Intent intent) {
    super.onNewIntent(intent);
    apply(this, intent);
  }
}
