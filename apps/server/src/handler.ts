// The whole backend as one web-standard handler: Request in, Response out.
// It runs the same under the local dev server, a plain Node process, or a
// Vercel Function.

import { compactCard, messageCard, nowCard, todayCard } from "@ima/card";
import { displayOptions, RANGES, visible, type Params, type Range } from "@ima/core";
import { resolveTheme } from "@ima/themes";
import { migrate, type Db } from "./db.ts";
import { exampleNow, homePage, type ReleaseInfo } from "./home.ts";
import { profilePage, widgetPage } from "./pages.ts";
import { applySync, artData, createPairing, deviceByKey, forget, getArt, getHistory, getNow, getUser, HttpError, register, type Device, type SignupGate } from "./store.ts";

export interface Env {
  db: Db;
  signup: SignupGate;
  /** The built widget script, when this process serves it itself. */
  embed?: () => string | null;
  /** The newest release, for the home page; null when it cannot be read. */
  release?: () => Promise<ReleaseInfo | null>;
  /** A handle whose live card the home page shows instead of the example. */
  featured?: string;
  now?: () => number;
}

const MAX_BODY = 256 * 1024;
const CORS = { "Access-Control-Allow-Origin": "*" };

const json = (body: unknown, status = 200, headers: Record<string, string> = {}) =>
  new Response(JSON.stringify(body), { status, headers: { "Content-Type": "application/json; charset=utf-8", "Cache-Control": "no-store", ...CORS, ...headers } });

const svg = (body: string, cache: string) =>
  new Response(body, {
    headers: {
      "Content-Type": "image/svg+xml; charset=utf-8",
      "Cache-Control": cache,
      // Pictures are inside the card as data: addresses; nothing is loaded from elsewhere.
      "Content-Security-Policy": "default-src 'none'; style-src 'unsafe-inline'; img-src data:",
      "X-Content-Type-Options": "nosniff",
    },
  });

const html = (body: string, frameable = false) =>
  new Response(body, {
    headers: {
      "Content-Type": "text/html; charset=utf-8",
      "Cache-Control": "public, max-age=0, s-maxage=300",
      "Content-Security-Policy": `default-src 'none'; script-src 'self'; style-src 'unsafe-inline'; img-src 'self'; connect-src 'self'${frameable ? "" : "; frame-ancestors 'none'"}`,
      "X-Content-Type-Options": "nosniff",
    },
  });

/** CDN lifetime in seconds, served stale for `stale` more while it refreshes. */
const cdn = (fresh: number, stale: number) => `public, max-age=0, s-maxage=${fresh}, stale-while-revalidate=${stale}`;

async function signedIn(req: Request, db: Db): Promise<Device | null> {
  const key = /^Bearer (\S+)$/.exec(req.headers.get("authorization") ?? "")?.[1];
  return key ? deviceByKey(db, key) : null;
}

/** Who is asking, as the proxy in front reports it. Unknown when there is none. */
function addressOf(req: Request): string | undefined {
  return req.headers.get("x-forwarded-for")?.split(",")[0]?.trim() || req.headers.get("x-real-ip")?.trim() || undefined;
}

const TRIES = 30;
const TRIES_WINDOW = 10 * 60_000;

/** Counts sign-up tries per address in this instance: a brake on guessing codes and names, not an exact count. */
function tryLimiter() {
  const seen = new Map<string, { from: number; count: number }>();
  return (address: string | undefined, now: number) => {
    if (!address) return;
    if (seen.size > 5000) for (const [k, v] of seen) if (now - v.from > TRIES_WINDOW) seen.delete(k);
    const entry = seen.get(address);
    if (!entry || now - entry.from > TRIES_WINDOW) seen.set(address, { from: now, count: 1 });
    else if (++entry.count > TRIES) throw new HttpError(429, "too many tries; wait a few minutes");
  };
}

async function readJson(req: Request): Promise<unknown> {
  if (Number(req.headers.get("content-length")) > MAX_BODY) throw new HttpError(413, "that is too large");
  const raw = await req.text();
  if (raw.length > MAX_BODY) throw new HttpError(413, "that is too large");
  try {
    return JSON.parse(raw);
  } catch {
    throw new HttpError(400, "that is not JSON");
  }
}

/** The pages that need no database, so the site is up even when the database is not. */
async function staticRoute(req: Request, env: Env): Promise<Response | null> {
  if (req.method !== "GET" && req.method !== "HEAD") return null;
  const url = new URL(req.url);
  const path = url.pathname.replace(/\/+$/, "") || "/";

  if (path === "/") {
    const release = (await env.release?.().catch(() => null)) ?? null;
    return html(homePage({ origin: url.origin, release, featured: env.featured }));
  }
  if (path === "/example.svg") {
    const q: Params = Object.fromEntries(url.searchParams);
    return svg(nowCard(exampleNow(env.now?.() ?? Date.now()), resolveTheme(q), displayOptions(q)), cdn(3600, 86400));
  }
  if (path === "/embed.js") {
    const js = env.embed?.();
    if (!js) throw new HttpError(404, "the widget has not been built");
    return new Response(js, { headers: { "Content-Type": "text/javascript; charset=utf-8", "Cache-Control": cdn(300, 86400), ...CORS } });
  }
  return null;
}

async function route(req: Request, env: Env, tried: ReturnType<typeof tryLimiter>): Promise<Response> {
  const url = new URL(req.url);
  const path = url.pathname.replace(/\/+$/, "") || "/";
  const now = env.now?.() ?? Date.now();
  const { db } = env;

  if (req.method === "OPTIONS") {
    return new Response(null, { status: 204, headers: { ...CORS, "Access-Control-Allow-Headers": "authorization, content-type", "Access-Control-Max-Age": "86400" } });
  }

  if (req.method === "POST") {
    if (path === "/v1/sync") {
      const device = await signedIn(req, db);
      if (!device) throw new HttpError(401, "this device is not registered");
      return json({ ok: true, ...(await applySync(db, device, await readJson(req), now)) });
    }
    if (path === "/v1/pair") {
      const device = await signedIn(req, db);
      if (!device) throw new HttpError(401, "this device is not registered");
      return json({ ok: true, handle: device.handle, ...(await createPairing(db, device, now)) });
    }
    if (path === "/v1/me") {
      // Whether this device's name still exists, with no other effect.
      const device = await signedIn(req, db);
      if (!device) throw new HttpError(401, "this device is not registered");
      return json({ ok: true, handle: device.handle });
    }
    if (path === "/v1/forget") {
      const device = await signedIn(req, db);
      if (!device) throw new HttpError(401, "this device is not registered");
      return json({ ok: true, ...(await forget(db, device)) });
    }
    if (path === "/v1/register") {
      const address = addressOf(req);
      tried(address, now);
      const body = await readJson(req);
      return json({ ok: true, ...(await register(db, body, await signedIn(req, db), env.signup, now, address)) });
    }
    throw new HttpError(404, "not found");
  }
  if (req.method !== "GET" && req.method !== "HEAD") throw new HttpError(405, "method not allowed");


  // A picture never changes under its name, so it may be kept for good.
  const art = /^\/u\/([^/]+)\/art\/([0-9a-f]{32})\.(?:png|jpg)$/.exec(path);
  if (art) {
    const found = await getArt(db, decodeURIComponent(art[1]!).toLowerCase(), art[2]!);
    if (!found) throw new HttpError(404, "no such picture");
    return new Response(new Uint8Array(found.bytes), {
      headers: { "Content-Type": found.type, "Cache-Control": "public, max-age=31536000, immutable", "X-Content-Type-Options": "nosniff", ...CORS },
    });
  }

  const match = /^\/u\/([^/]+)(?:\/([\w.]+))?$/.exec(path);
  if (!match) throw new HttpError(404, "not found");
  const handle = decodeURIComponent(match[1]!).toLowerCase();
  const what = match[2] ?? "";
  const q: Params = Object.fromEntries(url.searchParams);

  if (what === "now.json") {
    const data = await getNow(db, handle, now, url.origin);
    if (!data) throw new HttpError(404, "no one here by that name");
    return json(data, 200, { "Cache-Control": cdn(5, 10) });
  }

  if (what === "history.json") {
    const user = await getUser(db, handle);
    if (!user) throw new HttpError(404, "no one here by that name");
    if (!user.publicHistory && (await signedIn(req, db))?.userId !== user.id) throw new HttpError(403, "this history is private");
    const range = (RANGES as readonly string[]).includes(q.range ?? "") ? (q.range as Range) : "today";
    const data = await getHistory(db, user, range, now, Number(q.limit) || 50, url.origin);
    return json(data, 200, { "Cache-Control": user.publicHistory ? cdn(30, 60) : "private, no-store", Vary: "Authorization" });
  }

  if (what === "card.svg") {
    // Always a 200 with a card: image proxies show a broken image otherwise.
    const t = resolveTheme(q);
    const o = displayOptions(q);
    if (o.layout === "today") {
      const user = await getUser(db, handle);
      if (!user) return svg(messageCard(t, "Unavailable", "no one here by that name", o.width), cdn(60, 0));
      if (!user.publicHistory) return svg(messageCard(t, "Private", "this history is not shared", o.width), cdn(60, 0));
      return svg(todayCard(await getHistory(db, user, o.range, now, 1), t, o), cdn(120, 600));
    }
    const data = await getNow(db, handle, now, url.origin);
    if (!data) return svg(messageCard(t, "Unavailable", "no one here by that name", o.width), cdn(60, 0));
    const pictures = o.pictures ? await artData(db, handle, visible(data.activities, o)) : {};
    return svg(o.layout === "compact" ? compactCard(data, t, o, pictures) : nowCard(data, t, o, pictures), cdn(15, 60));
  }

  if (what === "widget") return html(widgetPage(handle, q), true);
  if (what === "") {
    const user = await getUser(db, handle);
    if (!user) throw new HttpError(404, "no one here by that name");
    return html(profilePage(user.handle, user.publicHistory, q));
  }
  throw new HttpError(404, "not found");
}

export function createHandler(env: Env): (req: Request) => Promise<Response> {
  let ready: Promise<void> | undefined;
  const tried = tryLimiter();
  return async (req) => {
    try {
      const page = await staticRoute(req, env);
      if (page) return page;
      // Tables are made on the first request an instance serves.
      ready ??= migrate(env.db).catch((err) => {
        ready = undefined;
        throw err;
      });
      await ready;
      return await route(req, env, tried);
    } catch (err) {
      const known = err instanceof HttpError;
      if (!known) console.error(err);
      // A card is embedded as an image, and a broken image says nothing: when
      // the server cannot answer, it still answers with a card.
      const url = new URL(req.url);
      if (req.method === "GET" && url.pathname.endsWith("/card.svg") && !(known && err.status < 500)) {
        const q: Params = Object.fromEntries(url.searchParams);
        return svg(messageCard(resolveTheme(q), "Unavailable", "the server is not ready", displayOptions(q).width), cdn(30, 0));
      }
      if (known) return json({ error: err.message }, err.status);
      return json({ error: "something went wrong" }, 500);
    }
  };
}
