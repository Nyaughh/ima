// Builds the handler from environment variables. Secrets are only ever read
// from the environment: set them in the hosting provider, never in the repo.
//
//   DATABASE_URL (or POSTGRES_URL)   the Postgres database; a Marketplace integration such as Neon sets both
//   IMA_INVITE_CODE                  new handles need this code
//   IMA_OPEN_SIGNUP=1                anyone may claim a handle
//   IMA_MAX_HANDLES                  stop taking new handles at this many
//   IMA_SIGNUPS_PER_ADDRESS          new handles one network address may claim in a day (5)
//   IMA_ADDRESS_SECRET               what network addresses are mixed with before they are kept; made from DATABASE_URL if not set
//   IMA_FEATURED_HANDLE              whose live card the home page shows

import { openDb, type Db } from "./db.ts";
import { createHandler, type Env } from "./handler.ts";
import { releaseInfo, REPO, type ReleaseInfo } from "./home.ts";
import { createHash } from "node:crypto";
import { HttpError } from "./store.ts";

const MANIFEST = `${REPO}/releases/latest/download/latest.json`;
const MINUTE = 60_000;

/** The newest release, asked for at most every ten minutes per instance. */
function latestRelease(): () => Promise<ReleaseInfo | null> {
  let cached: { at: number; value: ReleaseInfo | null } | undefined;
  return async () => {
    // A failure is remembered for a minute, so a page view never waits on it twice in a row.
    if (cached && Date.now() - cached.at < (cached.value ? 10 * MINUTE : MINUTE)) return cached.value;
    let value: ReleaseInfo | null = null;
    try {
      const res = await fetch(MANIFEST, { signal: AbortSignal.timeout(3000) });
      if (res.ok) value = releaseInfo(await res.json());
    } catch {
      // The page is fine without the version number.
    }
    cached = { at: Date.now(), value };
    return value;
  };
}

export const databaseUrl = () => process.env.DATABASE_URL || process.env.POSTGRES_URL || undefined;

export function handlerFromEnv(extra: Partial<Env> = {}): (req: Request) => Promise<Response> {
  const url = databaseUrl();
  let db: Db | undefined;
  return createHandler({
    // Opened on first use: the home page is served whether or not there is a database.
    get db() {
      if (!url) throw new HttpError(503, "this server has no database yet");
      return (db ??= openDb(url));
    },
    signup: {
      inviteCode: process.env.IMA_INVITE_CODE || undefined,
      open: process.env.IMA_OPEN_SIGNUP === "1",
      maxHandles: Number(process.env.IMA_MAX_HANDLES) || undefined,
      perAddressPerDay: Number(process.env.IMA_SIGNUPS_PER_ADDRESS) || 5,
      // The same on every instance, and not in the database: the connection
      // string holds the database password, which a copy of the data does not.
      addressKey: process.env.IMA_ADDRESS_SECRET || (url ? createHash("sha256").update(`ima-address:${url}`).digest("hex") : undefined),
    },
    release: latestRelease(),
    featured: process.env.IMA_FEATURED_HANDLE?.toLowerCase() || undefined,
    ...extra,
  });
}