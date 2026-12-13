// Postgres, behind the two calls the store needs. Deployed, that is a real
// server reached through `postgres`; for local work and the tests it is
// PGlite, Postgres compiled to run inside the Node process (local.ts), so
// nothing has to be installed and the SQL that is tested is the SQL that runs.

import postgres from "postgres";

export type Row = Record<string, unknown>;

export interface Statement {
  /** Placeholders are $1, $2 and so on. */
  sql: string;
  args?: unknown[];
}

export interface Result {
  rows: Row[];
  /** Rows changed by an insert, update or delete. */
  count: number;
}

export interface Db {
  query(sql: string, args?: unknown[]): Promise<Result>;
  /** Several statements in one transaction and, on a remote server, one round trip. */
  batch(statements: Statement[]): Promise<Result[]>;
}

export function openDb(url: string, options: { max?: number } = {}): Db & { close(): Promise<void> } {
  const sql = postgres(url, {
    // A function instance serves a handful of requests at a time, and a
    // hosted Postgres has few connections to give.
    max: options.max ?? 4,
    idle_timeout: 20,
    connect_timeout: 10,
    // Hosted Postgres is usually reached through a pooler that hands each
    // transaction to a different connection, where prepared statements break.
    prepare: false,
    onnotice: false,
    // Times are milliseconds in a bigint and counts are bigints too; all fit a number.
    types: { int8: { from: [20], parse: (v: string) => Number(v) } },
  });
  const result = (r: { count: number | null } & Iterable<unknown>): Result => ({ rows: [...r] as Row[], count: r.count ?? 0 });
  return {
    close: () => sql.end({ timeout: 5 }),
    async query(text, args = []) {
      return result(await sql.unsafe(text, args as never[]));
    },
    async batch(statements) {
      // Returned without awaiting each one, the driver sends them together.
      const results = await sql.begin((tx) => statements.map((s) => tx.unsafe(s.sql, (s.args ?? []) as never[])));
      return (results as unknown as ({ count: number | null } & Iterable<unknown>)[]).map(result);
    },
  };
}

// Two instances starting at once would both try to create the tables, and
// Postgres lets one of them fail; the lock makes the second wait its turn.
const SCHEMA = [
  `SELECT pg_advisory_xact_lock(4961)`,
  `CREATE TABLE IF NOT EXISTS users (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    handle TEXT NOT NULL UNIQUE,
    public_history BOOLEAN NOT NULL DEFAULT FALSE,
    utc_offset INTEGER NOT NULL DEFAULT 0,
    created_at BIGINT NOT NULL
  )`,
  `CREATE TABLE IF NOT EXISTS devices (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    user_id BIGINT NOT NULL REFERENCES users(id),
    name TEXT NOT NULL,
    platform TEXT NOT NULL,
    key_hash TEXT NOT NULL UNIQUE,
    last_seen BIGINT NOT NULL DEFAULT 0,
    created_at BIGINT NOT NULL
  )`,
  `CREATE INDEX IF NOT EXISTS devices_user ON devices(user_id)`,
  // A session's id is made on the device, so the key is (device, id) and a
  // resent upsert lands on the same row. Times are milliseconds since 1970.
  `CREATE TABLE IF NOT EXISTS sessions (
    device_id BIGINT NOT NULL REFERENCES devices(id),
    id TEXT NOT NULL,
    user_id BIGINT NOT NULL,
    category TEXT NOT NULL,
    app TEXT NOT NULL,
    name TEXT NOT NULL,
    title TEXT,
    detail TEXT,
    started_at BIGINT NOT NULL,
    ended_at BIGINT,
    PRIMARY KEY (device_id, id)
  )`,
  `CREATE INDEX IF NOT EXISTS sessions_user_time ON sessions(user_id, started_at)`,
  `CREATE INDEX IF NOT EXISTS sessions_open ON sessions(user_id) WHERE ended_at IS NULL`,
  // New handles per network address, to cap how many one address claims in a
  // day. `mark` is the address mixed with a secret the database does not hold,
  // so a copy of the database does not give the addresses back. The table
  // before it kept a plain hash, which could be reversed; it goes.
  `DROP TABLE IF EXISTS signups`,
  `CREATE TABLE IF NOT EXISTS signup_marks (
    mark TEXT NOT NULL,
    at BIGINT NOT NULL
  )`,
  `CREATE INDEX IF NOT EXISTS signup_marks_mark ON signup_marks(mark, at)`,
  // A session's picture: an app icon or a track cover, by its name in `art`.
  `ALTER TABLE sessions ADD COLUMN IF NOT EXISTS art TEXT`,
  `ALTER TABLE sessions ADD COLUMN IF NOT EXISTS background BOOLEAN NOT NULL DEFAULT FALSE`,
  `CREATE TABLE IF NOT EXISTS art (
    user_id BIGINT NOT NULL REFERENCES users(id),
    id TEXT NOT NULL,
    type TEXT NOT NULL,
    data TEXT NOT NULL,
    at BIGINT NOT NULL,
    PRIMARY KEY (user_id, id)
  )`,
  // Short-lived, single-use codes for adding a device to a handle.
  `CREATE TABLE IF NOT EXISTS pairings (
    code_hash TEXT PRIMARY KEY,
    user_id BIGINT NOT NULL REFERENCES users(id),
    expires_at BIGINT NOT NULL
  )`,
];

export async function migrate(db: Db): Promise<void> {
  await db.batch(SCHEMA.map((sql) => ({ sql })));
}
