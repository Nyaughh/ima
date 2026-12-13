// Everything that reads or writes the database. Each public request is one
// round trip (a batch), which is what matters when the database is remote.

import { createHash, createHmac, randomBytes, timingSafeEqual } from "node:crypto";
import { CATEGORIES, HANDLE, LIVE_WINDOW_MS, type Activity, type AppTotal, type Category, type HistoryResponse, type NowResponse, type Range } from "@ima/core";
import type { Db, Row, Statement } from "./db.ts";

export class HttpError extends Error {
  status: number;
  constructor(status: number, message: string) {
    super(message);
    this.status = status;
  }
}

const DAY = 86_400_000;
const MAX_DEVICES = 10;
const MAX_SESSIONS_PER_SYNC = 200;
const MAX_OPEN = 128;
/** Offline devices may replay this far back; anything older is dropped. */
const MAX_REPLAY_MS = 14 * DAY;

// Pictures: an app's icon or a track's cover, small, sent once by the device
// and named by the first 32 hex digits of their SHA-256, so the same picture
// is kept once and its name can be checked.
const MAX_ART_PER_SYNC = 6;
const MAX_ART_BYTES = 16 * 1024;
const MAX_ART_PER_USER = 1000;
/** A picture no session has used for this long is deleted. */
const ART_KEPT_MS = 30 * DAY;
const ART_ID = /^[0-9a-f]{32}$/;
const ART_TYPES: Record<string, number[]> = { "image/png": [0x89, 0x50, 0x4e, 0x47], "image/jpeg": [0xff, 0xd8, 0xff] };
export const artId = (bytes: Uint8Array) => createHash("sha256").update(bytes).digest("hex").slice(0, 32);

/** A picture as a device sent it, checked; null if it is not one we keep. */
function picture(raw: unknown): { id: string; type: string; data: string } | null {
  const p = (raw ?? {}) as Record<string, unknown>;
  const type = String(p.type ?? "");
  const magic = ART_TYPES[type];
  if (!magic || typeof p.data !== "string" || p.data.length > (MAX_ART_BYTES * 4) / 3 + 4) return null;
  const bytes = Buffer.from(p.data, "base64");
  if (!bytes.length || bytes.length > MAX_ART_BYTES || !magic.every((b, i) => bytes[i] === b) || p.id !== artId(bytes)) return null;
  return { id: p.id, type, data: bytes.toString("base64") };
}

const sha256 = (s: string) => createHash("sha256").update(s).digest();
export const hashKey = (key: string) => sha256(key).toString("hex");
export const sameSecret = (a: string, b: string) => timingSafeEqual(sha256(a), sha256(b));

function text(v: unknown, max: number): string | null {
  if (typeof v !== "string") return null;
  return v.replace(/[\u0000-\u001f\u007f]/g, " ").trim().slice(0, max) || null;
}

// --- Devices and sign-up ----------------------------------------------------

export interface Device {
  id: number;
  userId: number;
  handle: string;
  lastSeen: number;
}

export async function deviceByKey(db: Db, key: string): Promise<Device | null> {
  if (!/^[\w-]{32,128}$/.test(key)) return null;
  const res = await db.query(`SELECT d.id, d.user_id, d.last_seen, u.handle FROM devices d JOIN users u ON u.id = d.user_id WHERE d.key_hash = $1`, [hashKey(key)]);
  const row = res.rows[0];
  return row ? { id: Number(row.id), userId: Number(row.user_id), handle: String(row.handle), lastSeen: Number(row.last_seen) } : null;
}

export interface SignupGate {
  /** When set, a new handle needs this code. */
  inviteCode?: string;
  /** With no invite code set, sign-ups are closed unless this is on. */
  open?: boolean;
  /** No new handles once the server has this many. */
  maxHandles?: number;
  /** New handles one network address may claim in a day. */
  perAddressPerDay?: number;
  /**
   * The secret a network address is mixed with before it is kept. Not in the
   * database. Without one, each process makes its own, which is right for one
   * process and too lenient for many.
   */
  addressKey?: string;
}

const PROCESS_ADDRESS_KEY = randomBytes(32).toString("hex");
/** What is kept of a network address: nothing that gives it back without the key. */
export const addressMark = (address: string, key = PROCESS_ADDRESS_KEY) => createHmac("sha256", key).update(address).digest("hex");

// Names that would read as the service itself, or as a page of the site.
const RESERVED = new Set(
  "about account admin administrator api app apps assets card contact dev docs download embed example help home ima info legal login logout mail me moderator news null official owner privacy profile register root security settings setup signup staff static status support system team terms test undefined user users widget www you".split(" "),
);

/**
 * Claims a handle for a new person, or adds a device to an existing one.
 * `signedIn` is the device the request authenticated as, if any: adding a
 * device to a handle that exists needs one of that person's keys.
 */
export async function register(db: Db, body: unknown, signedIn: Device | null, gate: SignupGate, now: number, address?: string): Promise<{ handle: string; created: boolean; publicHistory: boolean }> {
  const b = (body ?? {}) as Record<string, unknown>;
  const handle = String(b.handle ?? "").toLowerCase();
  const key = String(b.key ?? "");
  const dev = (b.device ?? {}) as Record<string, unknown>;
  if (!HANDLE.test(handle)) throw new HttpError(400, "a name is 2 to 24 letters, numbers, dashes or underscores, starting with a letter or number");
  if (!/^[\w-]{32,128}$/.test(key)) throw new HttpError(400, "the device key is not valid");
  const name = text(dev.name, 60) ?? "device";
  const platform = text(dev.platform, 20)?.toLowerCase() ?? "unknown";

  const mine = await deviceByKey(db, key);
  if (mine) {
    // Running setup twice is fine; the same key on someone else's handle is not.
    if (mine.handle === handle) return { handle, created: false, publicHistory: (await getUser(db, handle))?.publicHistory ?? false };
    throw new HttpError(409, "this device is already set up with another name");
  }

  const found = await db.query(`SELECT id, public_history, (SELECT COUNT(*) FROM devices WHERE user_id = users.id) AS devices FROM users WHERE handle = $1`, [handle]);
  const user = found.rows[0];
  if (user) {
    // Joining a handle that exists takes one of its keys, or a pairing code
    // that one of its devices asked for. A code works once.
    const mine = signedIn?.userId === Number(user.id);
    if (!mine) {
      const code = normalCode(b.pair);
      const used = code ? await db.query(`DELETE FROM pairings WHERE code_hash = $1 AND user_id = $2 AND expires_at > $3`, [hashKey(code), Number(user.id), now]) : null;
      if (!used?.count) throw new HttpError(409, code ? "that code is wrong or has expired; get a new one on your other device" : "that name is taken");
    }
    if (Number(user.devices) >= MAX_DEVICES) throw new HttpError(409, "that name has too many devices");
  } else if (normalCode(b.pair) && !b.invite) {
    // Joining was meant, and a typo in the name must not quietly claim a new one.
    throw new HttpError(404, "no one has that name; check the spelling");
  } else if (RESERVED.has(handle)) {
    throw new HttpError(409, "that name is not available");
  } else if (gate.inviteCode) {
    if (!sameSecret(String(b.invite ?? ""), gate.inviteCode)) throw new HttpError(403, "that invite code is not right");
  } else if (!gate.open) {
    throw new HttpError(403, "sign-ups are closed on this server");
  }
  if (!user && gate.maxHandles) {
    const count = await db.query(`SELECT COUNT(*) AS n FROM users`);
    if (Number(count.rows[0]?.n) >= gate.maxHandles) throw new HttpError(403, "this server is not taking new names right now");
  }
  // Only a keyed mark of the address is kept, and only for a day.
  const from = !user && gate.perAddressPerDay && address ? addressMark(address, gate.addressKey) : null;
  if (from) {
    const made = await db.query(`SELECT COUNT(*) AS n FROM signup_marks WHERE mark = $1 AND at > $2`, [from, now - DAY]);
    if (Number(made.rows[0]?.n) >= gate.perAddressPerDay!) throw new HttpError(429, "too many new names from this network today; try again tomorrow");
  }

  try {
    await db.batch([
      { sql: `INSERT INTO users (handle, created_at) VALUES ($1, $2) ON CONFLICT (handle) DO NOTHING`, args: [handle, now] },
      {
        sql: `INSERT INTO devices (user_id, name, platform, key_hash, created_at) SELECT id, $1::text, $2::text, $3::text, $4::bigint FROM users WHERE handle = $5`,
        args: [name, platform, hashKey(key), now, handle],
      },
      ...(from
        ? [
            { sql: `DELETE FROM signup_marks WHERE at <= $1`, args: [now - DAY] },
            { sql: `INSERT INTO signup_marks (mark, at) VALUES ($1, $2)`, args: [from, now] },
          ]
        : []),
    ]);
  } catch (err) {
    // 23505 is Postgres for "that value is already there": the key, here.
    if ((err as { code?: string }).code === "23505") throw new HttpError(409, "that device is already registered");
    throw err;
  }
  // A device that joins is told the name's sharing choice, so it does not undo it.
  return { handle, created: !user, publicHistory: user?.public_history === true };
}

const PAIRING_MS = 10 * 60_000;
// No 0/O or 1/I, so a code can be read aloud or typed from another screen.
const CODE_ALPHABET = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

function normalCode(v: unknown): string | null {
  const code = String(v ?? "").toUpperCase().replace(/[^A-Z0-9]/g, "");
  return code.length === 8 ? code : null;
}

/** A code that lets one more device join this device's handle. */
/**
 * Deletes a name and everything kept for it: every device, every session,
 * any pairing code. The name is free again afterwards. Asked for by one of the
 * name's own devices.
 */
export async function forget(db: Db, device: Device): Promise<{ handle: string }> {
  const id = device.userId;
  await db.batch([
    { sql: `DELETE FROM sessions WHERE user_id = $1`, args: [id] },
    { sql: `DELETE FROM pairings WHERE user_id = $1`, args: [id] },
    { sql: `DELETE FROM devices WHERE user_id = $1`, args: [id] },
    { sql: `DELETE FROM art WHERE user_id = $1`, args: [id] },
    { sql: `DELETE FROM users WHERE id = $1`, args: [id] },
  ]);
  return { handle: device.handle };
}

export async function createPairing(db: Db, device: Device, now: number): Promise<{ code: string; expires: number }> {
  const code = Array.from(randomBytes(8), (byte) => CODE_ALPHABET[byte % CODE_ALPHABET.length]).join("");
  const expires = now + PAIRING_MS;
  await db.batch([
    { sql: `DELETE FROM pairings WHERE expires_at <= $1 OR user_id = $2`, args: [now, device.userId] },
    { sql: `INSERT INTO pairings (code_hash, user_id, expires_at) VALUES ($1, $2, $3)`, args: [hashKey(code), device.userId, expires] },
  ]);
  return { code: `${code.slice(0, 4)}-${code.slice(4)}`, expires };
}

// --- Sync -------------------------------------------------------------------

/**
 * Applies one message from a tracker. Sessions are upserted by their device
 * id, anything the device no longer lists as open is closed, and the device
 * is marked as seen. Idempotent, so a tracker can resend after a failure.
 */
export async function applySync(db: Db, device: Device, body: unknown, now: number): Promise<{ accepted: number; dropped: number }> {
  const b = (body ?? {}) as Record<string, unknown>;
  const sent = Number(b.now);
  if (b.v !== 1 || !Number.isFinite(sent)) throw new HttpError(400, "not a sync message this server understands");
  const sessions = Array.isArray(b.sessions) ? b.sessions : [];
  const open = Array.isArray(b.open) ? b.open.filter((id): id is string => typeof id === "string" && ID.test(id)) : [];
  const uploads = Array.isArray(b.art) ? b.art : [];
  if (sessions.length > MAX_SESSIONS_PER_SYNC || open.length > MAX_OPEN || uploads.length > MAX_ART_PER_SYNC) throw new HttpError(413, "too much in one sync");

  // Times are the device's; shifting by the difference between its clock and
  // ours keeps history right even when the device's clock is wrong.
  const skew = now - sent;
  const stmts: Statement[] = [];
  let dropped = 0;

  for (const raw of sessions) {
    const s = (raw ?? {}) as Record<string, unknown>;
    const id = String(s.id ?? "");
    const category = String(s.category ?? "") as Category;
    const app = text(s.app, 120)?.toLowerCase();
    const name = text(s.name, 80);
    const start = Math.min(Number(s.start) + skew, now);
    if (!ID.test(id) || !CATEGORIES.includes(category) || !app || !name || !Number.isFinite(start) || start < now - MAX_REPLAY_MS) {
      dropped++;
      continue;
    }
    const end = s.end == null ? null : Math.max(start, Math.min(Number(s.end) + skew, now));
    if (end !== null && !Number.isFinite(end)) {
      dropped++;
      continue;
    }
    const background = category !== "music" && s.background === true;
    const art = typeof s.art === "string" && ART_ID.test(s.art) ? s.art : null;
    stmts.push({
      sql: `INSERT INTO sessions (device_id, id, user_id, category, app, name, title, detail, started_at, ended_at, art, background)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
            ON CONFLICT (device_id, id) DO UPDATE SET name = excluded.name,
              title = CASE WHEN sessions.background THEN NULL ELSE excluded.title END,
              detail = CASE WHEN sessions.background THEN NULL ELSE excluded.detail END, ended_at = excluded.ended_at,
              art = COALESCE(excluded.art, sessions.art)`,
      args: [device.id, id, device.userId, category, app, name, background ? null : text(s.title, 200), background ? null : text(s.detail, 200), Math.round(start), end === null ? null : Math.round(end), art, background],
    });
  }

  let pictures = 0;
  for (const raw of uploads) {
    const p = picture(raw);
    if (!p) continue;
    pictures++;
    stmts.push({
      sql: `INSERT INTO art (user_id, id, type, data, at) SELECT $1::bigint, $2::text, $3::text, $4::text, $5::bigint
            WHERE (SELECT COUNT(*) FROM art WHERE user_id = $1) < ${MAX_ART_PER_USER}
            ON CONFLICT (user_id, id) DO UPDATE SET at = excluded.at`,
      args: [device.userId, p.id, p.type, p.data, now],
    });
  }
  if (pictures) {
    stmts.push({
      sql: `DELETE FROM art a WHERE a.user_id = $1 AND a.at < $2
            AND NOT EXISTS (SELECT 1 FROM sessions s WHERE s.user_id = $1 AND s.art = a.id AND (s.ended_at IS NULL OR s.ended_at > $2))`,
      args: [device.userId, now - ART_KEPT_MS],
    });
  }

  // Self-healing: if an "ended" message was lost, the next message's open
  // list closes the session at the last time we know the device was alive.
  const lastAlive = device.lastSeen || now;
  stmts.push({
    sql: `UPDATE sessions SET ended_at = GREATEST(started_at, $1::bigint) WHERE device_id = $2 AND ended_at IS NULL${open.length ? ` AND id NOT IN (${open.map((_, i) => `$${i + 3}`).join(",")})` : ""}`,
    args: [lastAlive, device.id, ...open],
  });
  stmts.push({ sql: `UPDATE devices SET last_seen = $1 WHERE id = $2`, args: [now, device.id] });

  const offset = Number(b.utc_offset);
  if (Number.isInteger(offset) && Math.abs(offset) <= 14 * 60) {
    stmts.push({ sql: `UPDATE users SET utc_offset = $1 WHERE id = $2`, args: [offset, device.userId] });
  }
  const settings = (b.settings ?? {}) as Record<string, unknown>;
  if (typeof settings.public_history === "boolean") {
    stmts.push({ sql: `UPDATE users SET public_history = $1 WHERE id = $2`, args: [settings.public_history, device.userId] });
  }

  await db.batch(stmts);
  return { accepted: sessions.length - dropped, dropped };
}

const ID = /^[\w-]{8,40}$/;

// --- Reads ------------------------------------------------------------------

export interface UserRow {
  id: number;
  handle: string;
  publicHistory: boolean;
  utcOffset: number;
  lastSeen: number | null;
}

const USER_SQL = `SELECT u.id, u.handle, u.public_history, u.utc_offset, (SELECT MAX(last_seen) FROM devices WHERE user_id = u.id) AS last_seen FROM users u WHERE u.handle = $1`;

function toUser(row: Row | undefined): UserRow | null {
  if (!row) return null;
  return { id: Number(row.id), handle: String(row.handle), publicHistory: row.public_history === true, utcOffset: Number(row.utc_offset), lastSeen: Number(row.last_seen) || null };
}

/** Where a session's picture is served, if the server has it. */
function artUrl(row: Row, base: string, handle: string): string | null {
  if (row.art == null) return null;
  return `${base}/u/${handle}/art/${String(row.art)}.${row.art_type === "image/png" ? "png" : "jpg"}`;
}

function toActivity(row: Row, end: number | null, base: string, handle: string): Activity {
  return {
    id: String(row.id),
    category: String(row.category) as Category,
    app: String(row.app),
    name: String(row.name),
    title: row.title == null ? null : String(row.title),
    detail: row.detail == null ? null : String(row.detail),
    start: Number(row.started_at),
    end,
    platform: String(row.platform),
    ...(row.background ? { background: true } : {}),
    art: artUrl(row, base, handle),
  };
}

export async function getUser(db: Db, handle: string): Promise<UserRow | null> {
  if (!HANDLE.test(handle)) return null;
  return toUser((await db.query(USER_SQL, [handle])).rows[0]);
}

// Android packages and Windows executables differ. Use the same identity
// for live rows and history, retaining the device id and app id in storage.
const APP_KEY = `CASE
  WHEN s.app IN ('com.whatsapp', 'whatsapp.exe', 'whatsapp.root.exe', 'whatsappdesktop.exe') THEN 'whatsapp'
  WHEN s.app IN ('com.spotify.music', 'spotify.exe', 'spotifyab.spotifymusic_zpdnekdrzrea0!spotify') THEN 'spotify'
  ELSE regexp_replace(lower(trim(s.name)), '([.]exe|[.]root| desktop)$', '')
END`;

/** What the person is doing now: open sessions on devices that are still checking in. */
/** `base` is the origin picture addresses start with. */
export async function getNow(db: Db, handle: string, now: number, base = ""): Promise<NowResponse | null> {
  if (!HANDLE.test(handle)) return null;
  const [users, live] = await db.batch([
    { sql: USER_SQL, args: [handle] },
    {
      sql: `SELECT s.id, s.category, s.app, s.name, s.title, s.detail, s.started_at, s.background, ${APP_KEY} AS app_key, d.platform, a.id AS art, a.type AS art_type
            FROM sessions s JOIN devices d ON d.id = s.device_id LEFT JOIN art a ON a.user_id = s.user_id AND a.id = s.art
            WHERE s.user_id = (SELECT id FROM users WHERE handle = $1) AND s.ended_at IS NULL AND d.last_seen > $2
            ORDER BY s.background, s.started_at DESC, s.id`,
      args: [handle, now - LIVE_WINDOW_MS],
    },
  ]);
  const user = toUser(users!.rows[0]);
  if (!user) return null;
  // A foreground row wins over any background copies. Only concurrent
  // sessions in the same state contribute to that state's elapsed time.
  const merged = new Map<string, Activity>();
  for (const row of live!.rows) {
    const activity = toActivity(row, null, base, user.handle);
    const key = JSON.stringify([row.category, row.app_key, ...(row.category === "music" ? [row.title, row.detail] : [])]);
    const current = merged.get(key);
    if (!current) merged.set(key, activity);
    else {
      if (current.background === activity.background) current.start = Math.min(current.start, activity.start);
      current.art ??= activity.art;
    }
  }
  const activities = [...merged.values()];
  return { handle: user.handle, online: activities.length > 0, lastSeen: user.lastSeen, at: now, activities };
}

/** The start of a range in the person's own timezone. */
export function rangeStart(range: Range, utcOffsetMinutes: number, now: number): number {
  const shift = utcOffsetMinutes * 60_000;
  const dayStart = Math.floor((now + shift) / DAY) * DAY - shift;
  return dayStart - (range === "week" ? 6 : range === "month" ? 29 : 0) * DAY;
}

/**
 * Totals and recent sessions over a range. A session still open on a live
 * device runs to now; one whose device went quiet ends when it was last seen.
 * Only the part of a session inside the range is counted.
 */
export async function getHistory(db: Db, user: UserRow, range: Range, now: number, limit = 50, base = ""): Promise<HistoryResponse> {
  const from = rangeStart(range, user.utcOffset, now);
  // Millisecond timestamps need 64-bit parameters.
  const [USER, FROM, TO, FRESH] = ["$1::bigint", "$2::bigint", "$3::bigint", "$4::bigint"];
  const args = [user.id, from, now, now - LIVE_WINDOW_MS];
  const end = `COALESCE(s.ended_at, CASE WHEN d.last_seen > ${FRESH} THEN ${TO} ELSE GREATEST(d.last_seen, s.started_at) END)`;
  const where = `s.user_id = ${USER} AND s.started_at < ${TO} AND ${end} > ${FROM}`;

  const [totals, recent] = await db.batch([
    {
      // Union overlapping device intervals before summing. Every focused
      // interval is also open, so the difference is background-only time.
      sql: `WITH spans AS (
              SELECT s.category, s.app, s.name, ${APP_KEY} AS app_key, s.background,
                int8range(GREATEST(s.started_at, ${FROM}), GREATEST(s.started_at, LEAST(${end}, ${TO})), '[)') AS span
              FROM sessions s JOIN devices d ON d.id = s.device_id WHERE ${where}
            ), grouped AS (
              SELECT category, app_key, MIN(app) AS app,
                     CASE app_key WHEN 'whatsapp' THEN 'WhatsApp' WHEN 'spotify' THEN 'Spotify' ELSE MAX(name) END AS name,
                     COUNT(*) AS sessions,
                     range_agg(span) AS opened, range_agg(span) FILTER (WHERE NOT background) AS focused
              FROM spans GROUP BY category, app_key
            )
            SELECT category, app, name, sessions,
              COALESCE((SELECT SUM(upper(r) - lower(r)) FROM unnest(focused) r), 0)::bigint AS ms,
              COALESCE((SELECT SUM(upper(r) - lower(r)) FROM unnest(opened) r), 0)::bigint AS opened_ms
            FROM grouped ORDER BY ms DESC, opened_ms DESC, app LIMIT 100`,
      args,
    },
    {
      sql: `SELECT s.id, s.category, s.app, s.name, s.title, s.detail, s.started_at, s.background, d.platform, a.id AS art, a.type AS art_type,
              CASE WHEN s.ended_at IS NULL AND d.last_seen > ${FRESH} THEN NULL ELSE ${end} END AS ended
            FROM sessions s JOIN devices d ON d.id = s.device_id LEFT JOIN art a ON a.user_id = s.user_id AND a.id = s.art WHERE ${where}
            ORDER BY s.started_at DESC, s.id LIMIT ${Math.max(1, Math.min(200, Math.floor(limit)))}`,
      args,
    },
  ]);

  const apps: AppTotal[] = totals!.rows.map((r) => {
    const ms = Number(r.ms);
    const backgroundMs = Number(r.opened_ms) - ms;
    return {
      category: String(r.category) as Category, app: String(r.app), name: String(r.name), ms, sessions: Number(r.sessions),
      ...(backgroundMs > 0 ? { backgroundMs } : {}),
    };
  });
  const byCategory: Partial<Record<Category, number>> = {};
  for (const a of apps) byCategory[a.category] = (byCategory[a.category] ?? 0) + a.ms;
  // Music plays over apps and games, so adding all three would count the same
  // minutes twice. The total is time in apps and games, or music if that is
  // all that is tracked.
  const screen = (byCategory.app ?? 0) + (byCategory.game ?? 0);
  return {
    handle: user.handle,
    range,
    from,
    to: now,
    totalMs: screen || (byCategory.music ?? 0),
    byCategory,
    apps,
    sessions: recent!.rows.map((row) => toActivity(row, row.ended == null ? null : Number(row.ended), base, user.handle)),
  };
}

// --- Pictures ---------------------------------------------------------------

/** One picture, by the name in its address. */
export async function getArt(db: Db, handle: string, id: string): Promise<{ type: string; bytes: Buffer } | null> {
  if (!HANDLE.test(handle) || !ART_ID.test(id)) return null;
  const res = await db.query(`SELECT a.type, a.data FROM art a JOIN users u ON u.id = a.user_id WHERE u.handle = $1 AND a.id = $2`, [handle, id]);
  const row = res.rows[0];
  return row ? { type: String(row.type), bytes: Buffer.from(String(row.data), "base64") } : null;
}

/**
 * The pictures of these activities as data addresses, keyed by their address,
 * for a card: an SVG shown as an image may not load anything from elsewhere.
 */
export async function artData(db: Db, handle: string, activities: Activity[]): Promise<Record<string, string>> {
  const wanted = new Map<string, string>();
  for (const a of activities) {
    const id = a.art?.match(/\/art\/([0-9a-f]{32})\.\w+$/)?.[1];
    if (id && a.art) wanted.set(id, a.art);
  }
  if (!wanted.size || !HANDLE.test(handle)) return {};
  const ids = [...wanted.keys()];
  const res = await db.query(
    `SELECT a.id, a.type, a.data FROM art a JOIN users u ON u.id = a.user_id WHERE u.handle = $1 AND a.id IN (${ids.map((_, i) => `$${i + 2}`).join(",")})`,
    [handle, ...ids],
  );
  const out: Record<string, string> = {};
  for (const row of res.rows) out[wanted.get(String(row.id))!] = `data:${String(row.type)};base64,${String(row.data)}`;
  return out;
}
