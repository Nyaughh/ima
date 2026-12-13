# ima

Shows what you are doing right now (the app in front, what is playing, the game you are in) and keeps a history of it. A small tracker on each device reports to a backend; the backend serves a card for your GitHub README, a widget for your website, and a JSON API.

*ima* (今) is Japanese for "now". It is a sibling of [kofuda](https://kofuda.lh3k.dev): same themes, same card frame.

**[ima.lh3k.dev](https://ima.lh3k.dev)** is the public instance, with the downloads and install steps. The apps use it unless you point them at [your own](#host-your-own).

## Install

No terminal, no account, nothing to configure.

**Windows.** Download [ima.exe](https://github.com/Nyaughh/ima/releases/latest/download/ima.exe) and open it. Pick a name. That is all: ima sits next to the clock and starts with Windows, and your page is `ima.lh3k.dev/u/` and that name. Right-click the icon to pause it or to change what is shared.

The program is not signed with a Windows certificate, so the first time Windows may stop it with a blue "Windows protected your PC" box: choose More info, then Run anyway.

**Android.** Download [ima.apk](https://github.com/Nyaughh/ima/releases/latest/download/ima.apk) on the phone and open it; Android asks once to allow installs from your browser. If Android says the app is blocked to protect your device, download [ima-basic.apk](https://github.com/Nyaughh/ima/releases/latest/download/ima-basic.apk) instead: the same app without music. Pick a name, then allow what the app asks for. Each screen says what the access is for, and you can say not now.

**Stopping.** Pause stops sharing at once. Delete my name (in the tray menu on Windows, at the bottom of the app on Android) deletes the name, its page and everything kept for it, on every device.

**A second device.** On the device that already has ima, choose Add a device (in the menu of the icon next to the clock on Windows, on the main screen on Android). It shows a code. On the new device, open ima, choose "I already use ima on another device" and enter your name and the code.

Both apps update themselves; see [Releases and updates](#releases-and-updates). To work on ima or run your own server, see [Run it](#run-it) and [Host your own](#host-your-own).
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
| Android foreground app | Usage events read every 5 s while the phone is unlocked | Android has no callback for it short of an accessibility service, which is far more access than this needs |
| Android engine | Ported to Kotlin from `ima-core`, with the same tests, rather than linked through JNI | About 400 lines of logic; JNI would add a cross-compiling toolchain and a native library per CPU |
| Android tracker process | Its own process, apart from the settings screen | What runs all day is then 12 MB instead of the whole React Native app |
| Android package id | `dev.lh3k.ima` | Follows the domain kofuda is served from |
| Android game detection | What the app declares to Android, plus the same `games` / `not_games` lists as the desktop | No list of games to maintain; the lists fix the apps that declare it wrongly |
| Who it is for | People who do not use a terminal: download, open, pick a name | The command line is still there (`ima setup`) for scripts and self-hosters, and nobody has to find it |
| The word for a handle | "Name" in the apps and on the home page, "handle" in the API and this file | Nobody has to learn a term to pick one |
| First run on Windows | One small window made of plain Win32 controls, in the home page's colours | A webview would cost more memory than the tracker itself. The window holds everything asked once: the name, what to share, public totals, start with Windows |
| Before a name is picked | The tracker listens to nothing | Nothing from before the person chose what to share can be sent later |
| Start with Windows | On unless unticked in the first window; a switch in the tray menu after | Someone who installs a tracker expects it to be running tomorrow |
| Where ima.exe lives | When start with Windows is on, a copy in `%LOCALAPPDATA%\Programs\ima` is what Windows starts | People open it from Downloads and empty that folder later |
| Opening ima twice | The running copy shows the first-run window, or a notice saying where its icon is | A tray program that seems to do nothing when opened looks broken |
| Is a name free? | Asked when the button is pressed, not while typing | One request, one answer in under a second, and no endpoint that lists which names exist |
| First run on Android | The name, then what to share, then one screen per access with what it is for and a "Not now" | Android sends people to a settings list with no explanation; the explanation has to come first |
| Joining with a code | Its own choice, "I already use ima on another device", asking for the name and the code | A wrong name can then be said plainly instead of claiming a new one by accident |
| A joining device and public totals | It takes on what the name already has | The choice belongs to the name, so a second device does not quietly change it |
| Other servers on Android | Behind "Use another server", with the invite code box | The public server needs neither, so neither is on the first screen |
| Android builds | `ima.apk`, and `ima-basic.apk` without the notification listener; the home page offers the basic one when Android blocks the first | Google blocks browser installs of apps with notification access in some countries. Music needs that access, so the only build that installs there is one without music. The basic build never updates into the full one, which would get around the block |
| App icons and covers | The tracker reads the app's icon (from the program on Windows, from Android on the phone) and the cover the player gives the system, makes each 64 px, and sends it once, named by its SHA-256. The server keeps them per name, a month past last use, and puts them inside the card as data addresses | GitHub shows a README card through its image proxy, where an SVG may not load anything from elsewhere. A picture only goes with a session the privacy rule let through, so an app left out never has its icon sent either. Windows' own imaging and Android's do the work, so neither app carries an image library |
| Deleting a name | One request from any device on the name deletes the name, its devices, its sessions and its codes; the name is free again at once | Leaving needs to be as easy as joining, and nothing should outlive it. Any device on the name can do it, as any device can add one |
| A phone whose name was deleted elsewhere | It asks the server when the app is opened (`/v1/me`), and starts over from the first screen with a line saying why | A phone with nothing to share sends nothing, so it would otherwise never find out |
| Network addresses for the sign-up limit | Kept a day, as an HMAC with a secret that is not in the database (`IMA_ADDRESS_SECRET`, or one made from the database's connection string) | A plain hash of an address can be reversed by trying all four billion of them; with the secret it cannot, from a copy of the data |
| A test copy beside an installed one | A copy started with `IMA_HOME` counts as its own, so both run | Checking a change must not need the real install stopped, or reach into it |
| When it fails | Three kinds of message: yours to fix ("that name is taken"), no connection, and "ima is having trouble" for anything the server got wrong | Nobody is shown a status code |
| pnpm layout | Flat (`nodeLinker: hoisted`) | The Android native build runs out of path length on Windows with pnpm's nested folders |
| Where updates come from | A `latest.json` on the newest GitHub release, read by the apps directly | No update server to run, and a tracker pointed at a self-hosted backend still gets updates |
| Trusting a Windows update | An ECDSA P-256 signature over `ima windows <version> <sha256>`, checked with Windows' own crypto against a public key built into the tracker | Someone who gets into the GitHub account still cannot put a program on anyone's computer, and no crypto library is added to the tracker |
| Trusting an Android update | The hash from the manifest, then Android's own rule that an update carries the installed app's signing key | The platform already enforces it; a second signature would add nothing |
| Where releases are built | On the maintainer's machine, by `scripts/release.mjs` | The two signing keys never leave that machine: not in the repo, not in CI secrets |
| Deploy shape | `scripts/build-vercel.mjs` bundles the handler, its packages and the widget into one function | Nothing depends on how a workspace is laid out on the host. The Postgres client is plain JavaScript, so it goes in the same file |
| Sign-ups on the public instance | Open. Five new names a day per network address, thirty tries per ten minutes, a list of names kept back (`admin`, `api`, `www` and the like), and `IMA_MAX_HANDLES` in all | The downloads use this server by default, so picking a name cannot need a code; the limits bound what a script can do without getting in a person's way |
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

Then open `target\release\ima.exe`; its first-run window is where a name is picked. To have it use your local server, and to keep a development copy apart from an installed one, give it a folder of its own first:

```
$env:IMA_HOME = "$PWD\.ima-dev"; $env:IMA_LOG = "1"
New-Item -ItemType Directory -Force $env:IMA_HOME | Out-Null
'{ "server": "http://localhost:8787" }' | Set-Content "$env:IMA_HOME\config.json"
target\release\ima.exe
```

The same from a terminal, for scripts: `ima.exe setup --server http://localhost:8787 --handle yourname`, and `--pair CODE` to join a name. Without `--server` it uses the public instance.
Other commands: `pnpm test` (TypeScript and Rust tests), `pnpm typecheck`, `pnpm build` (widget and tracker). `apps/desktop/dev/tray-menu.ps1` opens the running tracker's tray menu and prints what it shows, for checking the switches without clicking, and `apps/desktop/dev/setup-window.ps1` does the same for the first-run window: it fills it in, presses its buttons and can save a picture of that window alone.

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
| Background apps | Off by default. Shows other open windows, including minimized ones, with separate timers. Apps, Games, exclusions and Pause still apply |
| Window titles | Off by default. Adds the front window's title to app activity |
| Hide *app* | Never track this app, in any category |
| Pause | Stops everything |
| Share history | Lets anyone see totals; otherwise only what is live is public |

The rule the product is built on: **a category that is off is not collected.** The tracker stops listening to that source in Windows, and the filter that decides what may be recorded runs before anything is queued for upload. Switching something off ends its live session at once. The rule lives in `crates/ima-core/src/engine.rs` and is covered by tests there.

Settings are a JSON file (`%APPDATA%\ima\config.json`, or "Settings file" in the menu). Edits apply when the file is saved.

**Android Basic.** Turn on Apps and allow Usage access. Switch to another app and keep it open for at least five seconds. The tracker skips ima itself and the launcher. Check the notification for missing access or a connection problem. Basic needs no notification listener. Background apps includes launchable apps with ongoing foreground services reported by Android while the phone is unlocked. A Recents entry alone does not show that an app is running.

**Using more than one device.** Pair the devices on the same name. The live list combines copies of the same app, prefers focus, and shows the elapsed time for the current state. History counts overlapping intervals for that app once. The `ms` field counts focused time and `backgroundMs` counts time when no device had the app in focus. Background time never adds to the screen-time total. Music sessions remain separate from app usage. Background sessions have `background: true` and never include window titles. The raw history session list preserves each device's records.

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

**Your own display**: `GET /u/you/now.json` and `GET /u/you/history.json?range=today|week|month` (history needs "Share history" on, or a device key as a Bearer token). Each activity has `art`: the address of the app's icon or the track's cover (a 64 px PNG or JPEG, kept for good under its name), or null. `packages/client` wraps both.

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
| `max` | Most rows shown. Defaults to 128 live rows and 5 history rows |
| `range` | For `today`: `today`, `week` or `month` |
| `width` | 260 to 600 |
| `art` | `0` to show the line icons instead of app icons and covers |

## How light the tracker is

Measured on Windows 11 with the release build (682 kB exe then; 760 kB now that it updates itself):

| State | CPU over the window | Working set | Private memory |
| --- | --- | --- | --- |
| Nothing live (switches off or nothing happening), 60 s | 0 ms | 3.6 MB | 3.8 MB |
| Music and an app live, windows being switched, 90 s | under 16 ms (below what Windows reports) | 9.5 MB | 3.8 MB |

It used 109 ms of CPU in total over its first 283 seconds, startup included. Those measurements predate optional background tracking, which checks open windows every five seconds.

On Android, measured on an Android 11 emulator (x86_64) with the release build (a 20 MB APK for one CPU type; the published one carries two and is 38 MB). This is the tracker's own process, started by the system with the app closed:

| State | CPU over the window | Memory (PSS) |
| --- | --- | --- |
| Screen on, nothing live, 60 s | 10 ms | 12.2 MB |
| Music and an app live, 90 s | 20 ms | 13.1 MB |
| Screen off, nothing playing, 60 s | 0 ms | 12.5 MB |

It used 130 ms of CPU in its first six minutes, startup included. Those measurements used the older 15-second usage poll. The settings screen is a separate process (58 MB with React Native loaded) that exists only while the app is open. A debug build of the tracker is about 41 MB, so measure the release build.

## Releases and updates

A release is five files on a GitHub release: `ima.exe`, `ima.apk`, `ima-basic.apk`, `SHA256SUMS.txt` and `latest.json`, which names the version and, for each app, the file's address, size and SHA-256. Each Android build updates only to itself: the basic one reads `android_basic`.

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

The backend runs anywhere Node does and uses PostgreSQL 14 or later for range aggregation. Update the backend before enabling Background apps on the trackers. On a server of your own: `node apps/server/dev.ts` behind a reverse proxy, with `DATABASE_URL` pointing at your Postgres. On Vercel: import the repo (the build is `vercel.json`'s), add a Postgres database from the Marketplace (Neon, for one, sets `DATABASE_URL` and `POSTGRES_URL` on the project) or set `DATABASE_URL` yourself for a database you already have, then set the sign-up variables below and redeploy. The tables are made on the first request; there is no migration step to run.

With no `DATABASE_URL`, `dev.ts` keeps the data in `apps/server/.data/pg` using PGlite. That is meant for development: one process, no backups.

Environment variables, set in the hosting provider and never in the repo:

| Variable | Meaning |
| --- | --- |
| `DATABASE_URL` | The Postgres database, as `postgres://user:password@host/name`. `POSTGRES_URL` is read if this is not set |
| `IMA_INVITE_CODE` | New handles must give this code (`ima setup --invite CODE`) |
| `IMA_OPEN_SIGNUP=1` | Anyone may claim a handle; `pnpm dev` sets this for local use |
| `IMA_MAX_HANDLES` | With open sign-ups, stop taking new handles at this many |
| `IMA_ADDRESS_SECRET` | What network addresses are mixed with before they are kept for the sign-up limit. Made from `DATABASE_URL` if not set; set it to any long random text to keep it apart from the database password |
| `IMA_SIGNUPS_PER_ADDRESS` | With open sign-ups, how many new handles one network address may claim in a day. 5 if not set |
| `IMA_FEATURED_HANDLE` | Whose live card the home page shows, in place of the example card |

With neither `IMA_INVITE_CODE` nor `IMA_OPEN_SIGNUP` set, sign-ups are closed. Without a database the home page and the downloads still work, and everything else answers 503.

Point the apps at your server: on Android, "Use another server" on the first screen. On Windows, put `{ "server": "https://your.host" }` in `%APPDATA%\ima\config.json` before the first run, or use `ima setup --server https://your.host --handle yourname`.

## Not done yet

- **Updates on Android 12 and newer.** Both updaters were checked against the real 0.1.0 release: a 0.0.9 Windows tracker replaced itself and restarted, and a 0.0.9 Android app on an Android 11 emulator downloaded 0.1.0 and installed it after the two prompts Android 11 shows. Installing without a prompt needs Android 12, which has not been run.
- **Android, past the emulator.** Checked on an Android 11 emulator only. Not yet run on Android 12 or newer (which is stricter about starting a service in the background) or on a real phone, and no game was installed to see one detected. There is no store listing.
- **A Windows certificate.** `ima.exe` is not signed for SmartScreen, so Windows warns the first time it runs. Updates are checked with the project's own key, which SmartScreen knows nothing about.
- **The first run, past the emulator.** Picking a name, the access screens and adding a second device were run on Windows 11 and on an Android 11 emulator, against a local server and against ima.lh3k.dev. Android 13 and newer, which asks for notifications as a separate permission, has not been run.
- **Google Play.** In countries where Google runs "enhanced fraud protection" (India among them), Android refuses to install `ima.apk` from a browser, because it asks for notification access, which ima needs to see the song playing. `ima-basic.apk` leaves that out and installs, without music. A Google Play listing would give everyone music; it needs a Play developer account.
- **An installer on Windows.** There is no Start menu entry and no uninstaller: ima is one file that copies itself to `%LOCALAPPDATA%\Programs\ima` when start with Windows is on. To remove it, turn off Start with Windows in its menu, choose Quit, and delete that folder.
- **Choosing another server in the Windows window.** It is a line in `config.json` or the command line.
- **iOS.** Not started: it cannot be built or run from the Windows machine this was written on, and nothing here is shipped unrun. iOS cannot read other apps' usage in the background; see `docs/PLAN.md` for what an iOS app can do.
- **macOS and Linux trackers.** `ima-core` is ready for them; each needs its own small platform layer.
- **Game detection** is a heuristic on Windows (launcher library folders, a short known list, and "*app* is a game" in the menu); on Android it is what the app declares.
- **Album art** is not uploaded, so cards show an icon rather than a cover.
