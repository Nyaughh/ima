import assert from "node:assert/strict";
import { test } from "node:test";
import type { HistoryResponse, NowResponse } from "@ima/core";
import { PGLiteSocketServer } from "@electric-sql/pglite-socket";
import { openDb } from "../src/db.ts";
import { localDb } from "../src/local.ts";
import { createHandler, type Env } from "../src/handler.ts";
import { releaseInfo } from "../src/home.ts";
import { addressMark, HttpError, rangeStart, type SignupGate } from "../src/store.ts";
import { createHash } from "node:crypto";

const KEY = "k".repeat(48);
const OTHER_KEY = "o".repeat(48);
const T0 = Date.UTC(2026, 11, 11, 12, 0, 0);

function server(signup = { open: true } as SignupGate, extra: Partial<Env> = {}) {
  const clock = { now: T0 };
  // Each server gets a Postgres of its own, in memory.
  const handle = createHandler({ db: localDb(), signup, now: () => clock.now, ...extra });
  const call = async (method: string, path: string, body?: unknown, key?: string, from?: string) => {
    const res = await handle(
      new Request(`http://ima.test${path}`, {
        method,
        headers: { ...(key ? { Authorization: `Bearer ${key}` } : {}), ...(body ? { "Content-Type": "application/json" } : {}), ...(from ? { "X-Forwarded-For": `${from}, 10.0.0.1` } : {}) },
        body: body ? JSON.stringify(body) : undefined,
      }),
    );
    const type = res.headers.get("content-type") ?? "";
    return { status: res.status, headers: res.headers, body: type.includes("json") ? await res.json() : await res.text() };
  };
  const register = (handleName = "aarin", key = KEY, extra = {}) => call("POST", "/v1/register", { handle: handleName, key, device: { name: "pc", platform: "windows" }, ...extra });
  const sync = (sessions: unknown[], open: string[], extra = {}, key = KEY) => call("POST", "/v1/sync", { v: 1, now: clock.now, sessions, open, ...extra }, key);
  return { call, register, sync, clock };
}

const song = (over = {}) => ({ id: "song-0001", category: "music", app: "spotify.exe", name: "Spotify", title: "Plastic Love", detail: "Mariya Takeuchi", start: T0, ...over });
const editor = (over = {}) => ({ id: "app-00001", category: "app", app: "code.exe", name: "Visual Studio Code", start: T0, ...over });

test("a registered device's open session shows as live, and ends when it says so", async () => {
  const s = server();
  assert.equal((await s.register()).status, 200);
  assert.deepEqual((await s.sync([song()], ["song-0001"])).body, { ok: true, accepted: 1, dropped: 0 });

  let now = (await s.call("GET", "/u/aarin/now.json")).body as NowResponse;
  assert.equal(now.online, true);
  assert.equal(now.activities[0]!.title, "Plastic Love");
  assert.equal(now.activities[0]!.end, null);

  s.clock.now += 60_000;
  await s.sync([song({ end: s.clock.now })], []);
  now = (await s.call("GET", "/u/aarin/now.json")).body as NowResponse;
  assert.equal(now.online, false);
  assert.equal(now.lastSeen, s.clock.now);
});

test("resending the same sync changes nothing", async () => {
  const s = server();
  await s.register();
  await s.sync([song(), editor()], ["song-0001", "app-00001"]);
  await s.sync([song(), editor()], ["song-0001", "app-00001"]);
  const now = (await s.call("GET", "/u/aarin/now.json")).body as NowResponse;
  assert.equal(now.activities.length, 2);
});

test("one row across devices, focus wins, and overlapping time counts once", async () => {
  const s = server();
  await s.register();
  await s.call("POST", "/v1/register", { handle: "aarin", key: OTHER_KEY, device: { name: "phone", platform: "android" } }, KEY);
  s.clock.now += 600_000;
  const pc = editor({ app: "WhatsApp.Root.exe", name: "WhatsApp Desktop", background: true, title: "private" });
  const phone = editor({ app: "com.whatsapp", name: "WhatsApp", start: T0 + 120_000 });
  const spotify = editor({ id: "spotify01", app: "spotify.exe", name: "Spotify", start: T0 + 60_000 });
  const codex = editor({ id: "codex001", app: "codex.exe", name: "Codex", background: true });
  await s.sync([pc, spotify, codex], [pc.id, spotify.id, codex.id]);
  await s.sync([phone, { ...spotify, app: "com.spotify.music", start: T0 + 90_000 }], [phone.id, spotify.id], {}, OTHER_KEY);
  const live = async () => ((await s.call("GET", "/u/aarin/now.json")).body as NowResponse).activities;
  const rows = await live();
  assert.equal(rows.length, 3);
  assert.equal(rows.find((a) => a.name === "WhatsApp")?.start, phone.start);
  assert.equal(rows.find((a) => a.name === "Spotify")?.start, spotify.start);
  assert.equal(rows.at(-1)?.background, true);
  const history = (await s.call("GET", "/u/aarin/history.json", undefined, KEY)).body as HistoryResponse;
  assert.equal(history.apps.length, 3);
  assert.equal(history.apps.find((a) => a.name.startsWith("WhatsApp"))?.backgroundMs, 120_000);
  assert.equal(history.apps.find((a) => a.name === "Codex")?.backgroundMs, 600_000);
  assert.equal(history.totalMs, 480_000 + 540_000);
  await s.sync([], [], {}, OTHER_KEY);
  const remaining = (await live()).find((a) => a.name === pc.name);
  assert.equal(remaining?.background, true);
  assert.equal(remaining?.title, null);
});

test("background windows survive the old row limits and respect display filters", async () => {
  const s = server();
  await s.register();
  const apps = Array.from({ length: 24 }, (_, i) => editor({ id: "window00" + i, name: "Tool " + i, app: i + ".exe", background: true }));
  assert.equal((await s.sync([...apps, editor()], [...apps.map((a) => a.id), editor().id])).status, 200);
  s.clock.now += 65_000;
  const card = async (query = "") => (await s.call("GET", "/u/aarin/card.svg" + query)).body as string;
  assert.equal((await card()).match(/Background · 1 min/g)?.length, 24);
  assert.match(await card("?max=1"), /Visual Studio Code/);
  assert.doesNotMatch(await card("?max=1"), /Tool /);
  assert.doesNotMatch(await card("?hide=app"), /Tool /);
});

test("a shared Spotify track merges across devices but different tracks are independent", async () => {
  const s = server();
  await s.register();
  await s.call("POST", "/v1/register", { handle: "aarin", key: OTHER_KEY, device: { name: "phone", platform: "android" } }, KEY);
  await s.sync([song()], ["song-0001"]);
  const music = song({ app: "com.spotify.music" });
  await s.sync([music], [music.id], {}, OTHER_KEY);
  const live = async () => ((await s.call("GET", "/u/aarin/now.json")).body as NowResponse).activities;
  assert.equal((await live()).length, 1);
  await s.sync([{ ...music, id: "song-0002", title: "Another track" }], ["song-0002"], {}, OTHER_KEY);
  assert.equal((await live()).length, 2);
});

test("background-only history keeps its own time, even across the start of the range", async () => {
  const s = server();
  await s.register();
  const session = editor({ background: true, start: T0 - 4 * 86_400_000 });
  await s.sync([session], [session.id], { settings: { public_history: true } });
  const history = (await s.call("GET", "/u/aarin/history.json")).body as HistoryResponse;
  assert.equal(history.totalMs, 0);
  assert.equal(history.apps[0].backgroundMs, 12 * 3_600_000);
  assert.equal(history.sessions[0].background, true);
  assert.match((await s.call("GET", "/u/aarin/card.svg?layout=today")).body as string, /Background 12h 00m/);
});

test("a device that stops checking in is no longer live", async () => {
  const s = server();
  await s.register();
  await s.sync([song()], ["song-0001"]);
  s.clock.now += 5 * 60_000;
  const now = (await s.call("GET", "/u/aarin/now.json")).body as NowResponse;
  assert.equal(now.online, false);
  assert.equal(now.activities.length, 0);
});

test("a session missing from the open list is closed at the last check-in", async () => {
  const s = server();
  await s.register();
  await s.sync([song()], ["song-0001"]);
  s.clock.now += 30_000;
  await s.sync([], ["song-0001"]); // heartbeat
  s.clock.now += 10 * 60_000;
  await s.sync([], []); // the "ended" message was lost; this one heals it
  const history = (await s.call("GET", "/u/aarin/history.json", undefined, KEY)).body as HistoryResponse;
  assert.equal(history.sessions[0]!.end, T0 + 30_000);
  assert.equal(history.byCategory.music, 30_000);
});

test("history is private unless shared, and totals are per app", async () => {
  const s = server();
  await s.register();
  await s.sync([editor({ end: T0 + 20 * 60_000 }), editor({ id: "app-00002", start: T0 + 30 * 60_000, end: T0 + 40 * 60_000 }), song({ end: T0 + 3 * 60_000 })], [], { now: T0 + 40 * 60_000 });
  s.clock.now = T0 + 40 * 60_000;

  assert.equal((await s.call("GET", "/u/aarin/history.json")).status, 403);
  assert.match((await s.call("GET", "/u/aarin/card.svg?layout=today")).body as string, /not shared/);

  const mine = (await s.call("GET", "/u/aarin/history.json", undefined, KEY)).body as HistoryResponse;
  assert.deepEqual(mine.apps[0], { category: "app", app: "code.exe", name: "Visual Studio Code", ms: 30 * 60_000, sessions: 2 });
  assert.equal(mine.totalMs, 30 * 60_000);
  assert.equal(mine.byCategory.music, 3 * 60_000);

  await s.sync([], [], { settings: { public_history: true } });
  assert.equal((await s.call("GET", "/u/aarin/history.json?range=week")).status, 200);
  assert.match((await s.call("GET", "/u/aarin/card.svg?layout=today")).body as string, /Visual Studio Code/);
});

test("only the part of a session inside the range is counted", async () => {
  const s = server();
  await s.register();
  const midnight = rangeStart("today", 0, T0);
  await s.sync([editor({ start: midnight - 60 * 60_000, end: midnight + 15 * 60_000 })], []);
  const today = (await s.call("GET", "/u/aarin/history.json", undefined, KEY)).body as HistoryResponse;
  assert.equal(today.apps[0]!.ms, 15 * 60_000);
  const week = (await s.call("GET", "/u/aarin/history.json?range=week", undefined, KEY)).body as HistoryResponse;
  assert.equal(week.apps[0]!.ms, 75 * 60_000);
});

test("today starts at the person's midnight", () => {
  // 12:00 UTC is 17:30 at +05:30, so the local day began at 18:30 UTC the day before.
  assert.equal(rangeStart("today", 330, T0), Date.UTC(2026, 11, 10, 18, 30));
  assert.equal(rangeStart("week", 0, T0), Date.UTC(2026, 11, 5));
});

test("a device with a wrong clock still lands at the right time", async () => {
  const s = server();
  await s.register();
  const wrong = T0 - 3 * 3_600_000; // device clock is three hours slow
  await s.sync([song({ start: wrong - 60_000 })], ["song-0001"], { now: wrong });
  const now = (await s.call("GET", "/u/aarin/now.json")).body as NowResponse;
  assert.equal(now.activities[0]!.start, T0 - 60_000);
});

test("sync needs a registered key, and bad sessions are dropped", async () => {
  const s = server();
  await s.register();
  assert.equal((await s.sync([song()], [], {}, OTHER_KEY)).status, 401);
  const res = await s.sync([song({ category: "secrets" }), song({ id: "x" }), song({ id: "song-0002", name: "" }), editor()], []);
  assert.deepEqual(res.body, { ok: true, accepted: 1, dropped: 3 });
});

test("handles: taken, closed sign-ups, invite codes, adding a device", async () => {
  const open = server();
  await open.register();
  assert.equal((await open.register()).status, 200); // same key again is fine
  assert.equal((await open.register("aarin", OTHER_KEY)).status, 409);
  assert.equal((await open.call("POST", "/v1/register", { handle: "aarin", key: OTHER_KEY, device: { name: "phone", platform: "android" } }, KEY)).status, 200);
  assert.equal((await open.register("No Spaces")).status, 400);

  const closed = server({});
  assert.equal((await closed.register()).status, 403);

  const invite = server({ inviteCode: "letmein" });
  assert.equal((await invite.register()).status, 403);
  assert.equal((await invite.register("aarin", KEY, { invite: "nope" })).status, 403);
  assert.equal((await invite.register("aarin", KEY, { invite: "letmein" })).status, 200);
});

test("a pairing code adds one device, once, and only for a while", async () => {
  const s = server();
  await s.register();
  assert.equal((await s.call("POST", "/v1/pair")).status, 401);

  const first = (await s.call("POST", "/v1/pair", undefined, KEY)).body as { code: string; expires: number };
  assert.match(first.code, /^[A-Z2-9]{4}-[A-Z2-9]{4}$/);
  assert.equal(first.expires, T0 + 10 * 60_000);

  const phone = { name: "phone", platform: "android" };
  assert.equal((await s.call("POST", "/v1/register", { handle: "aarin", key: OTHER_KEY, device: phone, pair: "AAAA-AAAA" })).status, 409);
  // Typed in lower case without the dash still works. The reply says what the name already shares.
  await s.sync([], [], { settings: { public_history: true } });
  const joined = await s.call("POST", "/v1/register", { handle: "aarin", key: OTHER_KEY, device: phone, pair: first.code.toLowerCase().replace("-", "") });
  assert.equal(joined.status, 200);
  assert.deepEqual(joined.body, { ok: true, handle: "aarin", created: false, publicHistory: true });
  assert.equal((await s.sync([], [], {}, OTHER_KEY)).status, 200);
  assert.equal((await s.call("POST", "/v1/register", { handle: "aarin", key: "t".repeat(48), device: phone, pair: first.code })).status, 409, "a code works once");

  const late = (await s.call("POST", "/v1/pair", undefined, KEY)).body as { code: string };
  s.clock.now += 11 * 60_000;
  assert.equal((await s.call("POST", "/v1/register", { handle: "aarin", key: "t".repeat(48), device: phone, pair: late.code })).status, 409, "and not after ten minutes");
});

test("cards render the live activity in each layout and theme", async () => {
  const s = server();
  await s.register();
  await s.sync([song(), editor({ title: "handler.ts" })], ["song-0001", "app-00001"]);

  const card = await s.call("GET", "/u/aarin/card.svg?theme=cute");
  assert.equal(card.headers.get("content-type"), "image/svg+xml; charset=utf-8");
  assert.match(card.body as string, /^<svg /);
  assert.match(card.body as string, /Plastic Love/);
  assert.match(card.body as string, /Mariya Takeuchi · Spotify/);
  assert.match(card.body as string, /#e2588c/); // the cute theme's title colour

  const compact = (await s.call("GET", "/u/aarin/card.svg?layout=compact&hide=music&accent=ff0000")).body as string;
  assert.match(compact, /Using/);
  assert.match(compact, /Visual Studio Code/);
  assert.doesNotMatch(compact, /Plastic Love/);
  assert.match(compact, /#ff0000/);

  assert.match((await s.call("GET", "/u/nobody/card.svg")).body as string, /no one here/);
});

test("text from a tracker cannot break out of the card or the page", async () => {
  const s = server();
  await s.register();
  await s.sync([song({ title: `</text><script>alert(1)</script>`, detail: `"&<>` })], ["song-0001"]);
  const card = (await s.call("GET", "/u/aarin/card.svg")).body as string;
  assert.doesNotMatch(card, /<script/);
  const page = (await s.call("GET", `/u/aarin/widget?theme=${encodeURIComponent(`"><script>alert(1)</script>`)}`)).body as string;
  assert.doesNotMatch(page, /<script>alert/);
});

test("the home page shows the newest release and an example card, with or without a database", async () => {
  const release = releaseInfo({ version: "1.2.3", windows: { size: 812_000, url: "x" }, android: { size: 36_400_000 } });
  const s = server(undefined, { release: async () => release });
  const home = await s.call("GET", "/");
  assert.equal(home.status, 200);
  assert.match(home.body as string, /Version 1\.2\.3 · Windows 10 or 11, 0\.8 MB · Android 7 or newer, 36 MB/);
  assert.match(home.body as string, /releases\/latest\/download\/ima\.exe/);
  // The install steps are for people who do not use a terminal.
  assert.match(home.body as string, /Pick a name/);
  assert.doesNotMatch(home.body as string, /terminal|setup --/);
  assert.match(home.body as string, /http:\/\/ima\.test\/u\/you\/card\.svg/);
  assert.match(home.body as string, /src="\/example\.svg\?theme=cute"/);

  const card = await s.call("GET", "/example.svg?theme=cute");
  assert.match(card.headers.get("content-type")!, /image\/svg/);
  assert.match(card.body as string, /Blue in Green/);

  // No release to read and no database: the page still answers, the API says why it cannot.
  const bare = createHandler({
    get db(): never {
      throw new HttpError(503, "this server has no database yet");
    },
    signup: {},
    release: async () => {
      throw new Error("offline");
    },
    featured: "aarin",
  });
  const page = await bare(new Request("http://ima.test/"));
  const text = await page.text();
  assert.equal(page.status, 200);
  assert.doesNotMatch(text, /Version/);
  assert.match(text, /src="\/u\/aarin\/card\.svg\?theme=cute"/);
  assert.equal((await bare(new Request("http://ima.test/u/aarin/now.json"))).status, 503);
  const fallback = await bare(new Request("http://ima.test/u/aarin/card.svg"));
  assert.equal(fallback.status, 200);
  assert.match(await fallback.text(), /the server is not ready/);
});

test("a release manifest that is not one is ignored", () => {
  assert.equal(releaseInfo(null), null);
  assert.equal(releaseInfo({ version: "<b>" }), null);
  assert.deepEqual(releaseInfo({ version: "0.1.0", windows: { size: -1 } }), { version: "0.1.0", windows: undefined, android: undefined });
});

test("a full server takes no new handles but still adds devices", async () => {
  const s = server({ open: true, maxHandles: 1 });
  assert.equal((await s.register("aarin")).status, 200);
  const refused = await s.register("other", OTHER_KEY);
  assert.equal(refused.status, 403);
  const code = ((await s.call("POST", "/v1/pair", {}, KEY)).body as { code: string }).code;
  assert.equal((await s.register("aarin", OTHER_KEY, { pair: code })).status, 200);
});

test("the driver used when deployed gives the same answers as the in-process database", async () => {
  // The other tests talk to PGlite directly. This one puts the real client in
  // front of it, over a socket, so its parameters, counts and number parsing
  // are covered too.
  const local = localDb();
  const socket = new PGLiteSocketServer({ db: await local.pg(), port: 0, host: "127.0.0.1" });
  await socket.start();
  // One connection: every connection to this stand-in shares a single session.
  const remote = openDb(`postgres://postgres@${socket.getServerConn()}/postgres`, { max: 1 });

  const story = async (s: ReturnType<typeof server>) => {
    assert.equal((await s.register()).status, 200);
    assert.equal((await s.register("other")).status, 409);
    const code = ((await s.call("POST", "/v1/pair", {}, KEY)).body as { code: string }).code;
    assert.equal((await s.register("aarin", OTHER_KEY, { pair: code })).status, 200);
    assert.equal((await s.register("aarin", "x".repeat(48), { pair: code })).status, 409);
    await s.sync([song(), editor()], ["song-0001", "app-00001"], { utc_offset: 330, settings: { public_history: true } });
    s.clock.now += 90_000;
    await s.sync([song({ end: s.clock.now })], ["app-00001"]);
    s.clock.now += 30_000;
    await s.sync([], ["app-00001"]);
    return {
      now: (await s.call("GET", "/u/aarin/now.json")).body as NowResponse,
      history: (await s.call("GET", "/u/aarin/history.json?range=week&limit=5")).body as HistoryResponse,
      missing: (await s.call("GET", "/u/nobody/now.json")).status,
    };
  };

  try {
    const viaDriver = await story(server({ open: true }, { db: remote }));
    assert.deepEqual(viaDriver, await story(server()));
    assert.equal(viaDriver.missing, 404);
    assert.equal(viaDriver.now.online, true);
    assert.strictEqual(viaDriver.now.lastSeen, T0 + 120_000);
    assert.strictEqual(viaDriver.now.activities[0]!.start, T0);
    assert.strictEqual(viaDriver.history.totalMs, 120_000);
    assert.deepEqual(
      viaDriver.history.apps.map((a) => [a.category, a.name, a.ms, a.sessions]),
      [
        ["app", "Visual Studio Code", 120_000, 1],
        ["music", "Spotify", 90_000, 1],
      ],
    );
    assert.strictEqual(viaDriver.history.sessions.find((a) => a.category === "music")!.end, T0 + 90_000);
  } finally {
    await remote.close();
    await socket.stop();
    await local.close();
  }
});

test("names: reserved ones, a mistyped one when joining, and a cap per network address", async () => {
  const s = server({ open: true, perAddressPerDay: 2 });
  const claim = (name: string, key: string, from: string, extra = {}) => s.call("POST", "/v1/register", { handle: name, key, device: { name: "pc", platform: "windows" }, ...extra }, undefined, from);
  const key = (letter: string) => letter.repeat(48);

  const reserved = await claim("admin", key("a"), "203.0.113.5");
  assert.equal(reserved.status, 409);
  assert.deepEqual(reserved.body, { error: "that name is not available" });

  assert.equal((await claim("one", key("a"), "203.0.113.5")).status, 200);
  assert.equal((await claim("two", key("b"), "203.0.113.5")).status, 200);
  const third = await claim("three", key("c"), "203.0.113.5");
  assert.equal(third.status, 429);
  assert.match((third.body as { error: string }).error, /too many new names/);
  // Another address is not held back, and neither is adding a device to a name that exists.
  assert.equal((await claim("three", key("c"), "198.51.100.7")).status, 200);
  const code = ((await s.call("POST", "/v1/pair", {}, key("a"))).body as { code: string }).code;
  const typo = await claim("onee", key("d"), "203.0.113.5", { pair: code });
  assert.equal(typo.status, 404);
  assert.match((typo.body as { error: string }).error, /check the spelling/);
  assert.equal((await claim("one", key("d"), "203.0.113.5", { pair: code })).status, 200);
  // A day later the address may claim again.
  s.clock.now += 86_400_000 + 1;
  assert.equal((await claim("four", key("e"), "203.0.113.5")).status, 200);
});

test("sign-up tries from one address are slowed down", async () => {
  const s = server({});
  let last = 0;
  for (let i = 0; i < 31; i++) last = (await s.call("POST", "/v1/register", { handle: "nobody", key: "z".repeat(48) }, undefined, "203.0.113.9")).status;
  assert.equal(last, 429);
  assert.equal((await s.call("POST", "/v1/register", { handle: "nobody", key: "z".repeat(48) }, undefined, "203.0.113.10")).status, 403);
  s.clock.now += 10 * 60_000 + 1;
  assert.equal((await s.call("POST", "/v1/register", { handle: "nobody", key: "z".repeat(48) }, undefined, "203.0.113.9")).status, 403);
});

test("deleting a name takes everything kept for it, and frees the name", async () => {
  const s = server({ open: true }, { signup: { open: true } });
  await s.register();
  await s.sync([editor({ end: T0 + 60_000 }), song()], ["song-0001"], { settings: { public_history: true } });
  const code = ((await s.call("POST", "/v1/pair", undefined, KEY)).body as { code: string }).code;
  assert.equal((await s.call("POST", "/v1/register", { handle: "aarin", key: OTHER_KEY, device: { name: "phone", platform: "android" }, pair: code })).status, 200);
  await s.call("POST", "/v1/pair", undefined, KEY); // one left unused

  assert.equal((await s.call("POST", "/v1/forget")).status, 401);
  assert.deepEqual((await s.call("POST", "/v1/me", undefined, KEY)).body, { ok: true, handle: "aarin" });
  const gone = await s.call("POST", "/v1/forget", undefined, OTHER_KEY);
  assert.equal(gone.status, 200);
  assert.deepEqual(gone.body, { ok: true, handle: "aarin" });

  assert.equal((await s.call("GET", "/u/aarin/now.json")).status, 404);
  assert.equal((await s.call("GET", "/u/aarin/history.json")).status, 404);
  // Every device of the name is signed out, not only the one that asked.
  assert.equal((await s.call("POST", "/v1/me", undefined, KEY)).status, 401);
  assert.equal((await s.sync([], [])).status, 401);
  assert.equal((await s.call("POST", "/v1/forget", undefined, KEY)).status, 401);
  // Anyone may take the name now, and starts with nothing.
  assert.equal((await s.register("aarin", "n".repeat(48))).status, 200);
  const fresh = (await s.call("GET", "/u/aarin/now.json")).body as NowResponse;
  assert.deepEqual(fresh.activities, []);
  assert.equal((await s.call("GET", "/u/aarin/history.json")).status, 403, "and sharing is off again");
});

test("a network address is kept only as a mark that needs the server's secret", async () => {
  const db = localDb();
  const handle = createHandler({ db, signup: { open: true, perAddressPerDay: 5, addressKey: "secret one" }, now: () => T0 });
  const res = await handle(
    new Request("http://ima.test/v1/register", {
      method: "POST",
      headers: { "Content-Type": "application/json", "X-Forwarded-For": "203.0.113.5" },
      body: JSON.stringify({ handle: "aarin", key: KEY, device: { name: "pc", platform: "windows" } }),
    }),
  );
  assert.equal(res.status, 200);
  const rows = (await db.query(`SELECT mark FROM signup_marks`)).rows;
  assert.equal(rows.length, 1);
  const mark = String(rows[0]!.mark);
  assert.equal(mark, addressMark("203.0.113.5", "secret one"));
  // Not something anyone can work back from by trying every address.
  for (const guess of ["203.0.113.5", "signup:203.0.113.5"]) assert.notEqual(mark, createHash("sha256").update(guess).digest("hex"));
  assert.notEqual(mark, addressMark("203.0.113.5", "secret two"));
  assert.equal((await db.query(`SELECT to_regclass('signups') AS old`)).rows[0]!.old, null, "the old table of plain hashes is gone");
});
const PNG = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==", "base64");
const PNG_ID = createHash("sha256").update(PNG).digest("hex").slice(0, 32);
const pngArt = { id: PNG_ID, type: "image/png", data: PNG.toString("base64") };

test("a picture sent once shows with its session, in now.json, as a file and inside the card", async () => {
  const s = server();
  await s.register();
  // The session names a picture the server does not have yet: no address.
  await s.sync([song({ art: PNG_ID })], ["song-0001"]);
  let now = (await s.call("GET", "/u/aarin/now.json")).body as NowResponse;
  assert.equal(now.activities[0]!.art, null);

  await s.sync([], ["song-0001"], { art: [pngArt] });
  now = (await s.call("GET", "/u/aarin/now.json")).body as NowResponse;
  const address = `http://ima.test/u/aarin/art/${PNG_ID}.png`;
  assert.equal(now.activities[0]!.art, address);

  const file = await s.call("GET", `/u/aarin/art/${PNG_ID}.png`);
  assert.equal(file.status, 200);
  assert.equal(file.headers.get("content-type"), "image/png");
  assert.match(file.headers.get("cache-control") ?? "", /immutable/);
  assert.equal((await s.call("GET", `/u/someone/art/${PNG_ID}.png`)).status, 404);

  const card = (await s.call("GET", "/u/aarin/card.svg")).body as string;
  assert.ok(card.includes(`href="data:image/png;base64,${PNG.toString("base64")}"`));
  const compact = (await s.call("GET", "/u/aarin/card.svg?layout=compact")).body as string;
  assert.ok(compact.includes("data:image/png;base64,"));
  const plain = (await s.call("GET", "/u/aarin/card.svg?art=0")).body as string;
  assert.ok(!plain.includes("<image"));

  // A later sync that names no picture keeps the one it had.
  await s.sync([song()], ["song-0001"]);
  now = (await s.call("GET", "/u/aarin/now.json")).body as NowResponse;
  assert.equal(now.activities[0]!.art, address);

  // Deleting the name deletes its pictures.
  await s.call("POST", "/v1/forget", {}, KEY);
  assert.equal((await s.call("GET", `/u/aarin/art/${PNG_ID}.png`)).status, 404);
});

test("a picture that is not what it says is not kept", async () => {
  const s = server();
  await s.register();
  const wrongName = { ...pngArt, id: "0".repeat(32) };
  const notPng = { ...pngArt, type: "image/jpeg" };
  const svgInDisguise = { id: createHash("sha256").update("<svg/>").digest("hex").slice(0, 32), type: "image/png", data: Buffer.from("<svg/>").toString("base64") };
  const tooBig = (() => {
    const bytes = Buffer.concat([PNG, Buffer.alloc(17 * 1024)]);
    return { id: createHash("sha256").update(bytes).digest("hex").slice(0, 32), type: "image/png", data: bytes.toString("base64") };
  })();
  assert.equal((await s.sync([song({ art: PNG_ID })], ["song-0001"], { art: [wrongName, notPng, svgInDisguise, tooBig] })).status, 200);
  for (const p of [wrongName, notPng, svgInDisguise, tooBig]) assert.equal((await s.call("GET", `/u/aarin/art/${p.id}.png`)).status, 404);
  const now = (await s.call("GET", "/u/aarin/now.json")).body as NowResponse;
  assert.equal(now.activities[0]!.art, null);
  assert.equal((await s.sync([], [], { art: Array(7).fill(pngArt) })).status, 413);
});
