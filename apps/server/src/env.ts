// Builds the handler from environment variables. Secrets are only ever read
// from the environment: set them in the hosting provider, never in the repo.
//
//   TURSO_DATABASE_URL, TURSO_AUTH_TOKEN   the hosted database (set by the Turso integration)
//   IMA_DB                                 a local database file instead, e.g. file:.data/ima.db
//   IMA_INVITE_CODE                        new handles need this code
//   IMA_OPEN_SIGNUP=1                      anyone may claim a handle (local use)

import { openDb } from "./db.ts";
import { createHandler, type Env } from "./handler.ts";

export function handlerFromEnv(extra: Partial<Env> = {}): (req: Request) => Promise<Response> {
  const url = process.env.TURSO_DATABASE_URL || process.env.IMA_DB;
  if (!url) throw new Error("set TURSO_DATABASE_URL (hosted) or IMA_DB (a local file: URL)");
  return createHandler({
    db: openDb(url, process.env.TURSO_AUTH_TOKEN),
    signup: { inviteCode: process.env.IMA_INVITE_CODE || undefined, open: process.env.IMA_OPEN_SIGNUP === "1" },
    ...extra,
  });
}
