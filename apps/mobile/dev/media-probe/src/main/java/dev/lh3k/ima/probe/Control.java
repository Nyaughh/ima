package dev.lh3k.ima.probe;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;

/** Changes the track without bringing the fake player to the front. */
public class Control extends BroadcastReceiver {
  @Override
  public void onReceive(Context context, Intent intent) {
    Player.apply(context, intent);
  }
}
