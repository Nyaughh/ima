# Plan

## Decisions

| Question | Choice |
| --- | --- |
| Name | ima |
| Backend and hosting | One web-standard handler on Vercel; Postgres (hosted when deployed, PGlite locally and in tests) |
| Mobile | Expo (React Native) with a native Kotlin tracking module; package id `dev.lh3k.ima` |
| Accounts in the first version | None. A handle, plus a key each device makes for itself. Sign-ups gated by an invite code |

## Stack

- **Desktop tracker**: Rust, plain Win32. No webview. `windows-sys` for the tray, hooks and settings; WinRT only for the media session.
- **Shared tracker core** (`crates/ima-core`): settings, the privacy filter, the session engine, the outbox and sync. Pure and unit-tested; a platform only turns OS events into `Signal`s.
- **Backend** (`apps/server`): `Request -> Response`, no framework. Data is in Postgres behind a two-call interface (`src/db.ts`): the `postgres` client when deployed, PGlite (`src/local.ts`) for local work and the tests, and one test that puts the real client in front of PGlite.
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
  "settings": { "public_history": false },
  "art": [{ "id": "…", "type": "image/jpeg", "data": "<base64>" }]
}
```

- **Pictures**: a session may name a picture with `"art": "<id>"`, where the id is the first 32 hex digits of the picture's SHA-256. The picture itself (PNG or JPEG, at most 16 kB, six per request) goes once in `art`; the server checks the type, the size and that the id matches, and keeps at most 1000 per name.

- **Upserts keyed by `(device, id)`**, so resending after a failure or replaying an offline queue is harmless.
- **`open`** lists what the device still considers live. Anything else the server has open for that device is closed at the device's last check-in, which heals a lost "ended" message.
- **`now`** is the device's clock at send time; the server shifts every timestamp by the difference from its own, so a wrong device clock does not corrupt history.
- **Cadence**: changes are batched for 1.5 s; a heartbeat goes out every 30 s only while something is live; failures back off from 5 s to 5 min and the queue is kept on disk.
- **Noise**: anything shorter than 5 s is never recorded, and a glance at another window does not split a session.

`POST /v1/register` claims a handle (`{handle, key, device, invite?, pair?}`). Adding a device to a handle that exists takes a pairing code: a device already on the handle asks `POST /v1/pair` for one (eight characters, valid ten minutes, works once) and the new device sends it as `pair`. The server stores only a SHA-256 of each key and of each code.

## Privacy rule

A category that is off, an excluded app, or a paused tracker produces nothing.

1. The platform does not listen: the focus hook is removed when apps and games are both off, the media session is released when music is off, the title hook exists only while titles are shared.
2. The engine filters before anything is queued, and ends a live session the moment a switch turns it off.
3. A game with games off is not reported as an app instead.
4. Window titles are read on the device (to recognise a few games) but only uploaded when "Window titles" is on.

## Build order

1. Done: monorepo, shared packages, backend, card, widget, Windows tracker, measured.
2. Done: deployed at ima.lh3k.dev as one bundled function (`scripts/build-vercel.mjs`), with a home page that has the downloads. Waiting on a Postgres database (`DATABASE_URL`), from the Vercel Marketplace or elsewhere; without it the home page works and the API answers 503.
3. Done: releases on GitHub, built and signed by `scripts/release.mjs`; both apps install new ones by themselves (README, "Releases and updates").
4. Done: pairing a second device with a code; the Android tracker (see below).
5. iOS: see below.
6. macOS and Linux trackers; album art.

## The Android tracker

`apps/mobile` is an Expo app whose one screen is the settings. The tracker is a Kotlin module inside it (`modules/ima-tracker`) and does not need the screen, or JavaScript, to be running.

- **The engine is ported, not shared.** `core/Engine.kt` and `core/Sync.kt` follow `crates/ima-core` line for line and carry the same tests. Linking the Rust crate through JNI would have meant a cross-compiling toolchain and a native library per CPU for about 400 lines of logic.
- **Music** comes from the system's media sessions, by callback. Android only shows them to an app that holds notification access, so the app has a notification listener that overrides nothing and reads no notification.
- **The app in front** has no callback on Android short of an accessibility service. The tracker reads the usage events every 15 seconds, and only while the screen is on and unlocked. Each event carries its own time, so a session starts when the app was opened, not when it was noticed. Needs "Usage access", which the person grants in Settings.
- **Games** are the apps that declare themselves games to Android. The `games` and `not_games` lists in the settings correct that either way.
- **It runs only while there is something to do.** Paused, signed out, or with every category off, the service is stopped. Otherwise it is a foreground service with a quiet notification that says what is being shared and has a Pause button.
- **It has its own process** (`:tracker`). Android would otherwise keep the whole React Native app in memory for as long as the service runs: the tracker process is 12 MB, the process with React Native in it 58 MB (release build). A config plugin (`plugins/tracker-process.js`) makes the application class return early in that process so React Native is never loaded there. The two processes share three files and nothing else: `config.json` (the settings, the same shape as the desktop's), `key`, and `state.json` (what is live, written by the tracker when it changes). The screen tells the tracker to read the settings again by starting the service; the tracker tells the screen by a broadcast that stays inside the app.
- **Access is watched, not polled.** Usage access arriving or leaving is an app-ops callback; notification access is the listener connecting or disconnecting. Either way the tracker rewires itself at once, without the app being opened, and what it can no longer see ends.
- **The key** is made on the phone and kept encrypted by a key in the Android Keystore. The app is left out of device backups.
- **Not tracked:** this app itself, the home screen, and system surfaces without a launcher icon. There are no window titles on Android.

Where Android limits it: what is in front is noticed up to 15 seconds late (its start time is still right); while the phone sleeps with nothing playing, nothing runs and nothing is sent; and some phone makers stop background apps aggressively, in which case the person has to exempt the app from battery optimisation by hand.

## What iOS can and cannot do

iOS gives no app a way to see which other app is in front, in the background or otherwise. Screen Time data is readable only inside a sandboxed extension that cannot send it anywhere. So the iOS app can:

- show your status and history, and flip the switches (stored on the server and read by your other devices),
- set a status by hand,
- report Apple Music playback through the system music player API while the app is allowed to run,
- offer a Shortcuts action, so a personal automation ("when I open *app*") reports that app. This is the only route to app tracking on iOS, and each app needs its own automation.

It cannot track apps or games automatically, and it cannot see what Spotify or other third-party players are playing.
