// One SQLite dialect everywhere: a file on disk for local work and
// self-hosting, Turso (hosted libSQL) when deployed. The same client speaks
// both, so the code path tested locally is the one that runs in production.

import { createClient, type Client } from "@libsql/client";

export type Db = Client;

export function openDb(url: string, authToken?: string): Db {
  return createClient({ url, authToken });
}

const SCHEMA = [
  `CREATE TABLE IF NOT EXISTS users (
    id INTEGER PRIMARY KEY,
    handle TEXT NOT NULL UNIQUE,
    public_history INTEGER NOT NULL DEFAULT 0,
    utc_offset INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL
  )`,
  `CREATE TABLE IF NOT EXISTS devices (
    id INTEGER PRIMARY KEY,
    user_id INTEGER NOT NULL REFERENCES users(id),
    name TEXT NOT NULL,
    platform TEXT NOT NULL,
    key_hash TEXT NOT NULL UNIQUE,
    last_seen INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL
  )`,
  `CREATE INDEX IF NOT EXISTS devices_user ON devices(user_id)`,
  // A session's id is made on the device, so the key is (device, id) and a
  // resent upsert lands on the same row.
  `CREATE TABLE IF NOT EXISTS sessions (
    device_id INTEGER NOT NULL REFERENCES devices(id),
    id TEXT NOT NULL,
    user_id INTEGER NOT NULL,
    category TEXT NOT NULL,
    app TEXT NOT NULL,
    name TEXT NOT NULL,
    title TEXT,
    detail TEXT,
    started_at INTEGER NOT NULL,
    ended_at INTEGER,
    PRIMARY KEY (device_id, id)
  ) WITHOUT ROWID`,
  `CREATE INDEX IF NOT EXISTS sessions_user_time ON sessions(user_id, started_at)`,
  `CREATE INDEX IF NOT EXISTS sessions_open ON sessions(user_id) WHERE ended_at IS NULL`,
  // Short-lived, single-use codes for adding a device to a handle.
  `CREATE TABLE IF NOT EXISTS pairings (
    code_hash TEXT PRIMARY KEY,
    user_id INTEGER NOT NULL REFERENCES users(id),
    expires_at INTEGER NOT NULL
  ) WITHOUT ROWID`,
];

export async function migrate(db: Db): Promise<void> {
  await db.batch(SCHEMA, "write");
}
