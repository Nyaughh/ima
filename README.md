# ima

Shows what you are doing right now (the app in front, what is playing, the game you are in) and keeps a history of it. A small tracker on each device reports to a backend; the backend serves a card for your GitHub README, a widget for your website, and a JSON API.

*ima* (今) is Japanese for "now". It is a sibling of [kofuda](https://kofuda.lh3k.dev): same themes, same card frame.

**[ima.lh3k.dev](https://ima.lh3k.dev)** is the public instance, with the downloads and install steps. The apps use it unless you point them at [your own](#host-your-own).

## Install

**Windows.** Download [ima.exe](https://github.com/Nyaughh/ima/releases/latest/download/ima.exe) and keep it in a folder of its own. In a terminal in that folder:

```
.\ima.exe setup --handle yourname
.\ima.exe
```

`setup` claims the handle and stores a key the device made for itself in Windows Credential Manager. Running `ima.exe` with no arguments puts the tracker in the tray. The program is not signed with a Windows certificate, so SmartScreen may ask once: More info, then Run anyway.

**Android.** Download [ima.apk](https://github.com/Nyaughh/ima/releases/latest/download/ima.apk) on the phone and open it. Choose a handle and tap Connect; to join a handle you already have, enter the code from "Add a device" on a device that is on it. Then give the two kinds of access the app lists: usage access for apps and games, notification access for music.

Both apps update themselves; see [Releases and updates](#releases-and-updates).

## Decisions

| Question | Choice | Why |
| --- | --- | --- |
| Name | ima | Short, a sibling to kofuda, and unlike "rn" it is not read as React Native |
| Desktop tracker | Rust on plain Win32, no webview | The only way to sit at a few MB and zero idle CPU all day |
| Backend | One web-standard `Request -> Response` handler | Runs unchanged locally, self-hosted, or as a Vercel Function |
| Database | Postgres. Hosted, any Postgres with a connection string; locally and in the tests, PGlite, which is Postgres running inside Node | Every host has a Postgres to offer. Nothing to install to develop, and the SQL that is tested is the SQL that runs. It was SQLite with Turso at first; the public instance had no data yet, so nothing had to be moved |
| Hosting | Vercel | Same as kofuda; a CDN in front of the card and JSON keeps polling cheap |
| Live updates | The widget polls a CDN-cached JSON endpoint | No connection held open per visitor; a hidden tab stops polling |
| Mobile | Expo for the screens, native Kotlin for the Android tracking service | Shares the TypeScript packages; tracking has to be native to run in the background |
| Accounts | None: a handle, and a key each device makes for itself | Nothing to sign in to; a new device is added with a short code from one you already have |
| Android foreground app | Usage events read every 15 s while the screen is on | Android has no callback for it short of an accessibility service, which is far more access than this needs |
| Android engine | Ported to Kotlin from `ima-core`, with the same tests, rather than linked through JNI | About 400 lines of logic; JNI would add a cross-compiling toolchain and a native library per CPU |
| Android tracker process | Its own process, apart from the settings screen | What runs all day is then 12 MB instead of the whole React Native app |
| Android package id | `dev.lh3k.ima` | Follows the domain kofuda is served from |
| Android game detection | What the app declares to Android, plus the same `games` / `not_games` lists as the desktop | No list of games to maintain; the lists fix the apps that declare it wrongly |
| Joining from a phone | One box for "pairing or invite code" | The server reads it as whichever applies, so the person does not have to know the difference |
| pnpm layout | Flat (`nodeLinker: hoisted`) | The Android native build runs out of path length on Windows with pnpm's nested folders |
| Where updates come from | A `latest.json` on the newest GitHub release, read by the apps directly | No update server to run, and a tracker pointed at a self-hosted backend still gets updates |
| Trusting a Windows update | An ECDSA P-256 signature over `ima windows <version> <sha256>`, checked with Windows' own crypto against a public key built into the tracker | Someone who gets into the GitHub account still cannot put a program on anyone's computer, and no crypto library is added to the tracker |
| Trusting an Android update | The hash from the manifest, then Android's own rule that an update carries the installed app's signing key | The platform already enforces it; a second signature would add nothing |
| Where releases are built | On the maintainer's machine, by `scripts/release.mjs` | The two signing keys never leave that machine: not in the repo, not in CI secrets |
| Deploy shape | `scripts/build-vercel.mjs` bundles the handler, its packages and the widget into one function | Nothing depends on how a workspace is laid out on the host. The Postgres client is plain JavaScript, so it goes in the same file |
| Sign-ups on the public instance | Open, up to `IMA_MAX_HANDLES` handles | The downloads use this server by default, so claiming a handle cannot need a code; the cap bounds what a script can do |
| Home page | Rendered by the server, no script on it | It stays up without the database, and the version and sizes on it come from the release itself |

## What is here

```
apps/
  desktop/     the tracker: a Windows tray app in Rust
  mobile/      the Android app: a settings screen (Expo) and the tracker (Kotlin)
  server/      the backend: API, history, card, widget pages, the home page
crates/
  ima-core/    what every tracker shares: settings, privacy filter, sessions, sync
packages/
  core/        types and wording shared by card, widget and clients
  themes/      the 14 themes and colour overrides
  card/        the SVG card
  client/      typed client for the public API
  widget/      the <ima-now> website widget
scripts/       release keys, release build, and the Vercel build
docs/PLAN.md   the design: data model, sync protocol, what comes next
```

## Run it

To work on it. Needs Node 22.18 or newer, pnpm, and Rust (stable, with the MSVC build tools on Windows).

```
pnpm install
pnpm dev                 # backend on http://localhost:8787, data in apps/server/.data, no Postgres to install
pnpm build:desktop       # target/release/ima.exe
```

Then, once per device:

```
target\release\ima.exe setup --server http://localhost:8787 --handle yourname
target\release\ima.exe
```

Without `--server`, `setup` uses the public instance.

Other commands: `pnpm test` (TypeScript and Rust tests), `pnpm typecheck`, `pnpm build` (widget and tracker). `apps/desktop/dev/tray-menu.ps1` opens the running tracker's tray menu and prints what it shows, for checking the switches without clicking.

### Android

Needs the Android SDK (`ANDROID_HOME`) and JDK 17 (`JAVA_HOME`).

```
cd apps/mobile
pnpm prebuild                                       # generates android/, which is not committed
cd android
./gradlew :ima-tracker:testDebugUnitTest            # the engine and sync tests
./gradlew :app:assembleRelease                      # app/build/outputs/apk/release/app-release.apk
```

`assembleRelease` signs with the debug key unless it is told where the release key is (`scripts/release.mjs` does that), and a release build only talks to an `https` server. For a local server use `./gradlew :app:assembleDebug` with `pnpm start` running; from the emulator the computer is `http://10.0.2.2:8787`. `apps/mobile/dev/device.ps1` has helpers that drive the app over adb by the labels on screen, and `apps/mobile/dev/media-probe` is a stand-in music player for testing.

## The switches

Click the tray icon. Every category is a switch:

| Switch | What it covers |
| --- | --- |
| Music | Whatever Windows reports as playing: Spotify, browsers, VLC and so on |
| Apps | The app whose window is in front |
| Games | The same, for apps recognised as games |
| Window titles | Off by default. Adds the front window's title to app activity |
| Hide *app* | Never track this app, in any category |
| Pause | Stops everything |
| Share history | Lets anyone see totals; otherwise only what is live is public |

The rule the product is built on: **a category that is off is not collected.** The tracker stops listening to that source in Windows, and the filter that decides what may be recorded runs before anything is queued for upload. Switching something off ends its live session at once. The rule lives in `crates/ima-core/src/engine.rs` and is covered by tests there.

Settings are a JSON file (`%APPDATA%\ima\config.json`, or "Settings file" in the menu). Edits apply when the file is saved.

On Android the same switches are the app's one screen: Music, Apps, Games, "Leave out apps" (a searchable list of what is installed), "Pause everything" and "Public history". There are no window titles on Android. The same rule holds: with Music off the tracker is not registered for media sessions at all, with Apps and Games both off it does not read usage events, and paused or with everything off the tracker is not running. Taking away either kind of access in Android's settings ends what it was showing at once.

## Put it somewhere

Replace `HOST` with where the backend runs and `you` with your handle.

**GitHub README** (a self-contained SVG, no scripts):

```md
![what I am doing](https://HOST/u/you/card.svg?theme=cute)
```

**Website**:

```html
<script async src="https://HOST/embed.js"></script>
<ima-now user="you" theme="cute"></ima-now>
```

**Where scripts are not allowed**:

```html
<iframe src="https://HOST/u/you/widget?theme=cute" width="460" height="130" style="border:0"></iframe>
```

**Your own display**: `GET /u/you/now.json` and `GET /u/you/history.json?range=today|week|month` (history needs "Share history" on, or a device key as a Bearer token). `packages/client` wraps both.

### Display options

The card takes these as query parameters, the widget as attributes (`hide_title` becomes `hide-title`).

| Option | Values |
| --- | --- |
| `layout` | `card` (default), `compact` (one line), `today` (time per app) |
| `theme` | `light`, `dark`, `cute`, `cute-dark`, `matcha`, `lavender`, `omni`, `dracula`, `tokyonight`, `catppuccin`, `latte`, `nord`, `gruvbox`, `rosepine` |
| `bg`, `title_color`, `text_color`, `muted_color`, `accent`, `border_color`, `soft_color` | A hex colour without `#`; `bg=transparent` works too |
| `radius`, `hide_border` | Corner radius in px; `1` to drop the border |
| `title`, `hide_title` | Your own heading, or none |
| `hide` | Categories to leave out, e.g. `hide=app` |
| `max` | Most rows shown |
| `range` | For `today`: `today`, `week` or `month` |
| `width` | 260 to 600 |

## How light the tracker is

Measured on Windows 11 with the release build (682 kB exe then; 760 kB now that it updates itself):

| State | CPU over the window | Working set | Private memory |
| --- | --- | --- | --- |
| Nothing live (switches off or nothing happening), 60 s | 0 ms | 3.6 MB | 3.8 MB |
| Music and an app live, windows being switched, 90 s | under 16 ms (below what Windows reports) | 9.5 MB | 3.8 MB |

It used 109 ms of CPU in total over its first 283 seconds, startup included. It is asleep unless Windows tells it something changed; the one recurring timer is a 30-second "still here" to the server, and only while something is live.

On Android, measured on an Android 11 emulator (x86_64) with the release build (a 20 MB APK for one CPU type; the published one carries two and is 38 MB). This is the tracker's own process, started by the system with the app closed:

| State | CPU over the window | Memory (PSS) |
| --- | --- | --- |
| Screen on, nothing live, 60 s | 10 ms | 12.2 MB |
| Music and an app live, 90 s | 20 ms | 13.1 MB |
| Screen off, nothing playing, 60 s | 0 ms | 12.5 MB |

It used 130 ms of CPU in its first six minutes, startup included. Music arrives by callback; the only thing it does on a timer is read the usage events every 15 seconds, and only while the screen is on. The settings screen is a separate process (58 MB with React Native loaded) that exists only while the app is open. A debug build of the tracker is about 41 MB, so measure the release build.

## Releases and updates

A release is four files on a GitHub release: `ima.exe`, `ima.apk`, `SHA256SUMS.txt` and `latest.json`, which names the version and, for each app, the file's address, size and SHA-256.

**Windows.** The tracker reads `latest.json` a minute and a half after it starts and once a day after that. When it names a newer version, the tracker downloads the program next to itself, checks the size, the hash and the release signature, moves the running program aside, puts the new one in its place and restarts. Sessions that were live are closed and sent first. "Update automatically" in the tray menu turns it off (`auto_update` in the settings file).

**Android.** The app looks when it is opened and the tracker every few hours, at most twice a day between them, and not over a metered connection. It downloads the new version, checks its hash and hands it to Android's installer. Android asks you to confirm the first update; after that the app is on record as its own installer, and from Android 12 on later updates install without asking. A waiting update also shows as "Version x.y.z, Install" in the app. "Update automatically" turns the background check off.

**Making one.**

```
node scripts/release-keys.mjs              # once: makes the two signing keys
node scripts/release.mjs --set-version 0.2.0
git commit -am "Version 0.2.0" && git push
node scripts/release.mjs --publish         # builds, signs, and creates the GitHub release
```

**The keys.** `release-keys.mjs` puts them in `~/.ima-release` (or `IMA_RELEASE_KEYS`), readable by your account only:

| File | What it is |
| --- | --- |
| `update-key.pem` | Signs Windows releases. Its public half is `apps/desktop/src/win/update_key.rs` |
| `android.keystore`, `android-password.txt` | Signs the Android app |

They are not in the repo and nothing uploads them. **Back that folder up.** Every installed copy only accepts updates made with these keys, so if they are lost, everyone has to install by hand again. The script never replaces a key that exists.

## Host your own

The backend runs anywhere Node does and keeps its data in Postgres. On a server of your own: `node apps/server/dev.ts` behind a reverse proxy, with `DATABASE_URL` pointing at your Postgres. On Vercel: import the repo (the build is `vercel.json`'s), add a Postgres database from the Marketplace (Neon, for one, sets `DATABASE_URL` and `POSTGRES_URL` on the project) or set `DATABASE_URL` yourself for a database you already have, then set the sign-up variables below and redeploy. The tables are made on the first request; there is no migration step to run.

With no `DATABASE_URL`, `dev.ts` keeps the data in `apps/server/.data/pg` using PGlite. That is meant for development: one process, no backups.

Environment variables, set in the hosting provider and never in the repo:

| Variable | Meaning |
| --- | --- |
| `DATABASE_URL` | The Postgres database, as `postgres://user:password@host/name`. `POSTGRES_URL` is read if this is not set |
| `IMA_INVITE_CODE` | New handles must give this code (`ima setup --invite CODE`) |
| `IMA_OPEN_SIGNUP=1` | Anyone may claim a handle; `pnpm dev` sets this for local use |
| `IMA_MAX_HANDLES` | With open sign-ups, stop taking new handles at this many |
| `IMA_FEATURED_HANDLE` | Whose live card the home page shows, in place of the example card |

With neither `IMA_INVITE_CODE` nor `IMA_OPEN_SIGNUP` set, sign-ups are closed. Without a database the home page and the downloads still work, and everything else answers 503.

Point the apps at your server with `ima setup --server https://your.host --handle yourname` on Windows and the server address field on Android.

## Not done yet

- **The public instance's database.** ima.lh3k.dev serves the home page, the downloads and the example card, but claiming a handle there answers 503 until a Postgres database is connected to its Vercel project. Adding one from the Marketplace takes accepting the provider's terms in Vercel, which is the account owner's to do.
- **Updates on Android 12 and newer.** Both updaters were checked against the real 0.1.0 release: a 0.0.9 Windows tracker replaced itself and restarted, and a 0.0.9 Android app on an Android 11 emulator downloaded 0.1.0 and installed it after the two prompts Android 11 shows. Installing without a prompt needs Android 12, which has not been run.
- **Android, past the emulator.** Checked on an Android 11 emulator only. Not yet run on Android 12 or newer (which is stricter about starting a service in the background) or on a real phone, and no game was installed to see one detected. There is no store listing.
- **A Windows certificate.** `ima.exe` is not signed for SmartScreen, so Windows warns the first time it runs. Updates are checked with the project's own key, which SmartScreen knows nothing about.
- **A setup window on Windows.** Claiming a handle is still `ima setup` in a terminal.
- **iOS.** Not started: it cannot be built or run from the Windows machine this was written on, and nothing here is shipped unrun. iOS cannot read other apps' usage in the background; see `docs/PLAN.md` for what an iOS app can do.
- **macOS and Linux trackers.** `ima-core` is ready for them; each needs its own small platform layer.
- **Game detection** is a heuristic on Windows (launcher library folders, a short known list, and "*app* is a game" in the menu); on Android it is what the app declares.
- **Album art** is not uploaded, so cards show an icon rather than a cover.
