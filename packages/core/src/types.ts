// The shapes every part of ima agrees on: what a tracker sends, what the
// backend stores, and what the public endpoints return.

export const CATEGORIES = ["music", "game", "app"] as const;
export type Category = (typeof CATEGORIES)[number];

/** One stretch of doing one thing. `end` is null while it is still going. */
export interface Activity {
  id: string;
  category: Category;
  background?: boolean;
  /** Stable id of the app: a lowercased exe name, a package name, a media source id. */
  app: string;
  /** Name to show for the app. */
  name: string;
  /** Track title for music; a window title for apps, only when the person shares titles. */
  title: string | null;
  /** Artist for music. */
  detail: string | null;
  start: number;
  end: number | null;
  device?: string;
  platform?: string;
  /** Address of the app's icon or the track's cover, a small PNG or JPEG, when the server has one. */
  art?: string | null;
}

/** GET /u/:handle/now.json */
export interface NowResponse {
  handle: string;
  online: boolean;
  /** When any of the person's devices last checked in, or null if never. */
  lastSeen: number | null;
  /** Server time the answer was made, so clients need not trust their clock. */
  at: number;
  activities: Activity[];
}

export const RANGES = ["today", "week", "month"] as const;
export type Range = (typeof RANGES)[number];

export interface AppTotal {
  category: Category;
  app: string;
  name: string;
  /** Focused time, or listening time for music. */
  ms: number;
  /** Time open without focus on any device. */
  backgroundMs?: number;
  sessions: number;
}

/** GET /u/:handle/history.json */
export interface HistoryResponse {
  handle: string;
  range: Range;
  from: number;
  to: number;
  totalMs: number;
  byCategory: Partial<Record<Category, number>>;
  apps: AppTotal[];
  sessions: Activity[];
}

// --- Tracker to backend -----------------------------------------------------

export interface SyncSession {
  /** Made on the device. Upserts are keyed by it, so resending is safe. */
  id: string;
  category: Category;
  background?: boolean;
  app: string;
  name: string;
  title?: string | null;
  detail?: string | null;
  start: number;
  end?: number | null;
  /** Name of the session's picture: the first 32 hex digits of its SHA-256. */
  art?: string | null;
}

/** A picture, sent once with any sync; at most 16 kB. */
export interface SyncArt {
  id: string;
  type: "image/png" | "image/jpeg";
  /** Base64. */
  data: string;
}

/** POST /v1/sync, with `Authorization: Bearer <device key>`. */
export interface SyncRequest {
  v: 1;
  /** The device's clock when it sent this; the server corrects for skew with it. */
  now: number;
  /** Minutes east of UTC, so "today" means the person's day. */
  utc_offset?: number;
  sessions: SyncSession[];
  /** Ids the device still considers live. Anything else open for it is closed. */
  open: string[];
  settings?: { public_history?: boolean };
  /** Pictures the server may not have yet, at most six. */
  art?: SyncArt[];
}

/** POST /v1/register */
export interface RegisterRequest {
  handle: string;
  /** Made on the device; the server keeps only a hash. */
  key: string;
  device: { name: string; platform: string };
  /** For a new handle, when the server asks for an invite code. */
  invite?: string;
  /** For a handle that exists: a code from POST /v1/pair on one of its devices. */
  pair?: string;
}

/** A device is live while it has checked in within this long. */
export const LIVE_WINDOW_MS = 90_000;
/** How often a tracker checks in while something is open. */
export const HEARTBEAT_MS = 30_000;

export const HANDLE = /^[a-z0-9][a-z0-9_-]{1,23}$/;
