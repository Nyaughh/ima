// The home page: what ima is, the downloads, how to install, and the
// snippets. Plain HTML with no script; the version and file sizes come from
// the newest release, and the card on it is a real card from this server.

import { type NowResponse } from "@ima/core";
import { THEMES } from "@ima/themes";

export const REPO = "https://github.com/Nyaughh/ima";
const DOWNLOAD = `${REPO}/releases/latest/download`;

/** What the page says about the newest release. Sizes are in bytes. */
export interface ReleaseInfo {
  version: string;
  windows?: { size: number };
  android?: { size: number };
}

/** Reads the manifest a release publishes (see scripts/release.mjs). */
export function releaseInfo(manifest: unknown): ReleaseInfo | null {
  const m = (manifest ?? {}) as Record<string, any>;
  if (typeof m.version !== "string" || !/^\d+\.\d+\.\d+$/.test(m.version)) return null;
  const file = (f: any) => (f && Number.isFinite(f.size) && f.size > 0 ? { size: Number(f.size) } : undefined);
  return { version: m.version, windows: file(m.windows), android: file(m.android) };
}

export interface HomeOptions {
  /** Where this server is reached, for the snippets. */
  origin: string;
  release: ReleaseInfo | null;
  /** A handle whose live card is shown; an example card otherwise. */
  featured?: string;
}

const HTML: Record<string, string> = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" };
const esc = (s: unknown) => String(s ?? "").replace(/[&<>"']/g, (c) => HTML[c]!);

const mb = (bytes: number) => `${(bytes / 1e6).toFixed(bytes < 1e7 ? 1 : 0)} MB`;

const icon = (paths: string) =>
  `<svg viewBox="0 0 16 16" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${paths}</svg>`;
const ICONS = {
  windows: icon(`<rect x="2" y="2.5" width="12" height="11" rx="1.5"/><path d="M2 8h12M8 2.5v11"/>`),
  android: icon(`<rect x="4" y="1.5" width="8" height="13" rx="1.5"/><path d="M7 12h2"/>`),
};

/** What the example card shows: one of each kind, as a tracker would send them. */
export function exampleNow(now: number): NowResponse {
  const min = 60_000;
  return {
    handle: "you",
    online: true,
    lastSeen: now,
    at: now,
    activities: [
      { id: "1", category: "music", app: "spotify", name: "Spotify", title: "Blue in Green", detail: "Miles Davis", start: now - 2 * min, end: null },
      { id: "2", category: "game", app: "hollow_knight.exe", name: "Hollow Knight", title: null, detail: null, start: now - 47 * min, end: null },
      { id: "3", category: "app", app: "code.exe", name: "Visual Studio Code", title: null, detail: null, start: now - 12 * min, end: null },
    ],
  };
}

const light = THEMES.cute!;
const dark = THEMES["cute-dark"]!;

// The palette is the card's "cute" theme, light and dark. Muted text is a
// step darker than the card's so that a paragraph of it stays readable.
const STYLE = `
:root{color-scheme:light dark;--bg:${light.bg};--line:${light.border};--text:${light.text};--muted:#84616f;--accent:#c93d76;--soft:${light.soft};--button:${light.text};--on-button:${light.bg}}
@media (prefers-color-scheme:dark){:root{--bg:${dark.bg};--line:${dark.border};--text:${dark.text};--muted:${dark.muted};--accent:${dark.title};--soft:${dark.soft};--button:${dark.text};--on-button:${dark.bg}}}
*{box-sizing:border-box}
html{-webkit-text-size-adjust:100%}
body{margin:0;background:var(--bg);color:var(--text);font:15px/1.6 -apple-system,BlinkMacSystemFont,"Segoe UI","Noto Sans",Helvetica,Arial,sans-serif}
a{color:var(--accent);text-decoration:none}
a:hover{text-decoration:underline}
a:focus-visible,.button:focus-visible{outline:2px solid var(--accent);outline-offset:2px}
.wrap{max-width:720px;margin:0 auto;padding:0 24px}
header{display:flex;align-items:center;justify-content:space-between;height:64px}
header strong{font-size:16px;font-weight:600}
nav{display:flex;gap:20px;font-size:14px}
nav a{color:var(--muted)}
.hero{padding:56px 0 8px}
.kicker{margin:0 0 12px;font-size:13px;color:var(--accent)}
h1{margin:0 0 16px;font-size:34px;line-height:1.15;font-weight:600;letter-spacing:-.01em}
.lede{margin:0 0 28px;max-width:560px;font-size:17px;color:var(--muted)}
.buttons{display:flex;flex-wrap:wrap;gap:12px}
.button{display:inline-flex;align-items:center;gap:8px;height:44px;padding:0 18px;border:1px solid var(--button);border-radius:8px;background:var(--button);color:var(--on-button);font-size:15px;font-weight:600}
.button:hover{text-decoration:none;opacity:.88}
.meta{margin:14px 0 0;font-size:13px;color:var(--muted)}
figure{margin:44px 0 0}
figure img{display:block;max-width:100%;height:auto}
figcaption{margin-top:8px;font-size:13px;color:var(--muted)}
section{padding:56px 0 0}
h2{margin:0 0 16px;font-size:20px;font-weight:600}
h3{margin:28px 0 10px;font-size:15px;font-weight:600}
p{margin:0 0 12px}
.note{color:var(--muted);font-size:14px}
dl{margin:0;border-top:1px solid var(--line)}
dl div{display:grid;grid-template-columns:120px 1fr;gap:16px;padding:12px 0;border-bottom:1px solid var(--line)}
dt{font-weight:600}
dd{margin:0;color:var(--muted)}
table{width:100%;border-collapse:collapse;font-size:14px;font-variant-numeric:tabular-nums}
th,td{padding:10px 12px 10px 0;border-bottom:1px solid var(--line);text-align:left;font-weight:400}
thead th{color:var(--muted);font-size:13px}
tbody th{font-weight:600}
.scroll{overflow-x:auto}
ol{margin:0;padding-left:20px}
li{margin:0 0 8px;padding-left:4px}
code{font:13px/1.5 ui-monospace,SFMono-Regular,Menlo,Consolas,monospace}
p code,li code{padding:2px 5px;border-radius:4px;background:var(--soft)}
pre{margin:0 0 16px;padding:12px 14px;overflow-x:auto;border:1px solid var(--line);border-radius:8px;background:var(--soft)}
pre code{user-select:all;-webkit-user-select:all}
footer{margin-top:72px;padding:24px 0 40px;border-top:1px solid var(--line);font-size:13px;color:var(--muted);display:flex;flex-wrap:wrap;gap:8px 20px;justify-content:space-between}
footer span a{margin-left:16px}
@media (max-width:520px){h1{font-size:28px}.hero{padding-top:32px}.button{width:100%;justify-content:center}dl div{grid-template-columns:1fr;gap:2px}nav{gap:14px}}
`;

export function homePage({ origin, release, featured }: HomeOptions): string {
  const host = esc(origin);
  const handle = esc(featured ?? "you");
  const card = featured ? `/u/${encodeURIComponent(featured)}/card.svg` : "/example.svg";
  const size = (f?: { size: number }) => (f ? `, ${mb(f.size)}` : "");
  const meta = [release ? `Version ${esc(release.version)}` : "", `Windows 10 or 11${size(release?.windows)}`, `Android 7 or newer${size(release?.android)}`].filter(Boolean).join(" · ");

  return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>ima: what you are doing, right now</title>
<meta name="description" content="A small tracker for Windows and Android that shares the song, game or app you have open as a card for your GitHub README and a widget for your site.">
<style>${STYLE}</style>
</head>
<body>
<div class="wrap">
<header>
<strong>ima</strong>
<nav><a href="#install">Install</a><a href="#embed">Embed</a><a href="${REPO}">GitHub</a></nav>
</header>

<main>
<div class="hero">
<p class="kicker">Free for Windows and Android</p>
<h1>What you are doing, right now.</h1>
<p class="lede">ima is a small tracker for your computer and phone. It shares the song, game or app you have open as a card for your GitHub README and a widget for your site, and keeps the history.</p>
<div class="buttons">
<a class="button" href="${DOWNLOAD}/ima.exe">${ICONS.windows}Download for Windows</a>
<a class="button" href="${DOWNLOAD}/ima.apk">${ICONS.android}Download for Android</a>
</div>
<p class="meta">${meta}</p>
<figure>
<picture>
<source media="(prefers-color-scheme: dark)" srcset="${card}?theme=cute-dark">
<img src="${card}?theme=cute" width="460" height="175" alt="${featured ? `What ${handle} is doing right now` : "An example card: a song, a game and an app, each with how long it has been open"}">
</picture>
<figcaption>${featured ? `<a href="/u/${encodeURIComponent(featured)}">${handle}</a>, live` : "An example card"}</figcaption>
</figure>
</div>

<section>
<h2>What it shares</h2>
<dl>
<div><dt>Music</dt><dd>The song and artist, from any player that shows up in your media controls.</dd></div>
<div><dt>Games</dt><dd>The game you have open and how long you have been in it.</dd></div>
<div><dt>Apps</dt><dd>The app in front. Turn on Background apps to include other open windows on Windows or ongoing app services on Android.</dd></div>
<div><dt>History</dt><dd>Totals per app for today, the week and the month. Private until you share it.</dd></div>
</dl>
<p class="note" style="margin-top:14px">Each has its own switch in the tray menu and in the phone app, with Pause above them all. You can leave any app out by name.</p>
</section>

<section>
<h2>How light it is</h2>
<div class="scroll">
<table>
<thead><tr><th></th><th>Memory</th><th>CPU, nothing live, 60 s</th><th>CPU, music and an app live, 90 s</th></tr></thead>
<tbody>
<tr><th>Windows tracker</th><td>3.8 MB</td><td>0 ms</td><td>under 16 ms</td></tr>
<tr><th>Android tracker</th><td>12 MB</td><td>10 ms</td><td>20 ms</td></tr>
</tbody>
</table>
</div>
<p class="note" style="margin-top:14px">Measured on Windows 11 and an Android 11 emulator with the release builds. Both sleep until the system tells them something changed.</p>
</section>

<section id="install">
<h2>Install</h2>
<h3>Windows</h3>
<ol>
<li>Download <a href="${DOWNLOAD}/ima.exe">ima.exe</a> and open it. If Windows stops it with a blue "Windows protected your PC" box, choose More info, then Run anyway.</li>
<li>Pick a name. Your page is ${host.replace(/^https?:\/\//, "")}/u/ and that name.</li>
</ol>
<p>That is all. ima sits next to the clock and starts with Windows. Right-click its icon to pause it or to change what is shared.</p>
<h3>Android</h3>
<ol>
<li>Download <a href="${DOWNLOAD}/ima.apk">ima.apk</a> on the phone and open it. Android asks once to allow installs from your browser. If it says the app is blocked to protect your device, download <a href="${DOWNLOAD}/ima-basic.apk">ima-basic.apk</a> instead: the same app without music, which it does not block.</li>
<li>Pick a name.</li>
<li>Allow Usage access for apps and games, including on ima basic. Open another app for at least five seconds to see it on your page.</li>
</ol>
<h3>A second device</h3>
<p>On the device that already has ima, choose Add a device: in the menu of the icon next to the clock on Windows, on the main screen on Android. It shows a code. On the new device, open ima, choose "I already use ima on another device" and enter your name and the code.</p>
<h3>What others see</h3>
<p>Anyone who knows your name sees what you are doing right now: the song, the app in front, the game, with the app's icon or the song's cover. Background apps are public only if you turn them on. Your totals for the day and week stay private unless you share them. Window titles are never sent unless you turn them on. Pause stops everything at once.</p>
<p>Delete my name, in the tray menu on Windows and at the bottom of the app on Android, deletes your name, your page and everything ima has kept, on every device.</p>
<h3>Updates</h3>
<p>Both apps update themselves. The Windows tracker looks once a day and only replaces itself with a download that carries the project's signature. The Android app downloads the new version and asks you to confirm it; from Android 12 on, later updates install on their own. Update automatically turns this off in either app.</p>
</section>

<section id="embed">
<h2>Embed</h2>
<h3>GitHub README</h3>
<pre><code>![what I am doing](${host}/u/${handle}/card.svg?theme=cute)</code></pre>
<h3>Website</h3>
<pre><code>&lt;script async src="${host}/embed.js"&gt;&lt;/script&gt;
&lt;ima-now user="${handle}" theme="cute"&gt;&lt;/ima-now&gt;</code></pre>
<h3>Your own display</h3>
<pre><code>${host}/u/${handle}/now.json
${host}/u/${handle}/history.json?range=week</code></pre>
<p class="note">Layouts, themes and every option are in the <a href="${REPO}#put-it-somewhere">README</a>.</p>
</section>

<section>
<h2>Host your own</h2>
<p>The server is one request handler on Postgres. Run it on your own machine or on Vercel, then point the apps at it: a line in <code>config.json</code> on Windows, Use another server on Android. The <a href="${REPO}#run-it">README</a> has the steps.</p>
</section>
</main>

<footer>
<span>MIT licensed</span>
<span><a href="${REPO}">Source</a><a href="${REPO}/releases">Releases</a><a href="${REPO}/issues">Issues</a></span>
</footer>
</div>
</body>
</html>`;
}
