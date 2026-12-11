// A Postgres that runs inside this process (PGlite), for `pnpm dev` and the
// tests. Kept apart from db.ts so the deployed function does not carry it.

import { PGlite, types } from "@electric-sql/pglite";
import type { Db, Result, Row } from "./db.ts";

type Runner = { query(sql: string, args?: unknown[]): Promise<{ rows: unknown[]; affectedRows?: number }> };

async function run(on: Runner, sql: string, args: unknown[]): Promise<Result> {
  const r = await on.query(sql, args);
  return { rows: r.rows as Row[], count: r.affectedRows ?? 0 };
}

/** `dir` is where the data is kept; without one it lives in memory and is gone on exit. */
export function localDb(dir?: string): Db & { pg(): Promise<PGlite>; close(): Promise<void> } {
  let opened: Promise<PGlite> | undefined;
  // Opened on first use, so making one costs nothing until it is asked something.
  const pg = () => (opened ??= PGlite.create(dir ?? "memory://", { parsers: { [types.INT8]: (v: string) => Number(v) } }));
  return {
    pg,
    async close() {
      await (await pg()).close();
    },
    async query(sql, args = []) {
      return run(await pg(), sql, args);
    },
    async batch(statements) {
      return (await pg()).transaction(async (tx) => {
        const results: Result[] = [];
        for (const s of statements) results.push(await run(tx, s.sql, s.args ?? []));
        return results;
      });
    },
  };
}
