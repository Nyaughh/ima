# Plan

## Decisions

| Question | Choice |
| --- | --- |
| Name | ima |
| Backend and hosting | One web-standard handler on Vercel; SQLite everywhere (a file locally, Turso when hosted) |
| Mobile | Expo (React Native) with a native Kotlin tracking module |
| Accounts in the first version | None. A handle, plus a key each device makes for itself. Sign-ups gated by an invite code |

## Stack

- **Desktop tracker**: Rust, plain Win32. No webview. `windows-sys` for the tray, hooks and settings; WinRT only for the media session.
- **Shared tracker core** (`crates/ima-core`): settings, the privacy filter, the session engine, the outbox and sync. Pure and unit-tested; a platform only turns OS events into `Signal`s.
- **Backend** (`apps/server`): `Request -> Response`, no framework. `@libsql/client` speaks both a local SQLite file and Turso, so the tested code path is the deployed one.
- **Shared TypeScript** (`packages/*`): run as source by Node's type stripping; only the widget is bundled (esbuild, one 11 kB file).

## Data model

```
users     id, handle (unique), public_history, utc_offset, created_at
devices   id, user_id, name, platform, key_hash (unique), last_seen, created_at
sessions  (device_id, id) primary key, user_id, category, app, name, title, detail,
          started_at, ended_at (null while live)
          index (user_id, started_at); partial index on open sessions
```

A session is one stretch of one thing: an app in front, a game, a track. Its id is made on the device.

- **Live** = `ended_at` is null and the device checked in within 90 seconds.
- **Today / this week / per-app totals** = a range scan on `(user_id, started_at)`, counting only the part of each session inside the range. "Today" starts at the person's own midnight (`utc_offset`).
- Music overlaps apps and games, so the headline total is app plus game time; each category's time is reported separately.

## Sync protocol

`POST /v1/sync` with `Authorization: Bearer <device key>`:

```json
{
  "v": 1,
  "now": 1765432100000,
  "utc_offset": 330,
  "sessions": [
    { "id": "…", "category": "music", "app": "spotify.exe", "name": "Spotify",
      "title": "Plastic Love", "detail": "Mariya Takeuchi", "start": 1765432000000, "end": null }
  ],
  "open": ["…"],
  "settings": { "public_history": false }
}
```

- **Upserts keyed by `(device, id)`**, so resending after a failure or replaying an offline queue is harmless.
- **`open`** lists what the device still considers live. Anything else the server has open for that device is closed at the device's last check-in, which heals a lost "ended" message.
- **`now`** is the device's clock at send time; the server shifts every timestamp by the difference from its own, so a wrong device clock does not corrupt history.
- **Cadence**: changes are batched for 1.5 s; a heartbeat goes out every 30 s only while something is live; failures back off from 5 s to 5 min and the queue is kept on disk.
- **Noise**: anything shorter than 5 s is never recorded, and a glance at another window does not split a session.

`POST /v1/register` claims a handle (`{handle, key, device, invite?}`). Adding a device to an existing handle needs one of that handle's keys as the Bearer token. The server stores only a SHA-256 of each key.

## Privacy rule

A category that is off, an excluded app, or a paused tracker produces nothing.

1. The platform does not listen: the focus hook is removed when apps and games are both off, the media session is released when music is off, the title hook exists only while titles are shared.
2. The engine filters before anything is queued, and ends a live session the moment a switch turns it off.
3. A game with games off is not reported as an app instead.
4. Window titles are read on the device (to recognise a few games) but only uploaded when "Window titles" is on.

## Build order

1. Done: monorepo, shared packages, backend, card, widget, Windows tracker, measured.
2. Deploy: Vercel project, Turso through the Vercel Marketplace, `IMA_INVITE_CODE` set in Vercel, a subdomain. Needs: a function entry that exports the handler, a rewrite of every path except `/embed.js` to it, and the widget built into `apps/server/public`.
3. Android: Expo app; Kotlin module with `UsageStatsManager` (usage access) for the front app and a `NotificationListenerService` (notification access) for media sessions. Same `Signal -> Engine` shape, ported or shared through a small Rust library.
4. iOS: see below.
5. macOS and Linux trackers; album art; a setup window instead of the `setup` command; pairing a second device with a code instead of a key.

## What iOS can and cannot do

iOS gives no app a way to see which other app is in front, in the background or otherwise. Screen Time data is readable only inside a sandboxed extension that cannot send it anywhere. So the iOS app can:

- show your status and history, and flip the switches (stored on the server and read by your other devices),
- set a status by hand,
- report Apple Music playback through the system music player API while the app is allowed to run,
- offer a Shortcuts action, so a personal automation ("when I open *app*") reports that app. This is the only route to app tracking on iOS, and each app needs its own automation.

It cannot track apps or games automatically, and it cannot see what Spotify or other third-party players are playing.
