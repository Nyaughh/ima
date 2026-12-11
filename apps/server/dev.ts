// Local server: the same handler that is deployed. With no DATABASE_URL it
// keeps its data in a Postgres that runs inside this process (PGlite, in
// .data/pg) and opens sign-ups, so nothing has to be installed. Also how to
// self-host: run this behind a reverse proxy with DATABASE_URL pointing at a
// Postgres of your own and IMA_INVITE_CODE set.

import { createServer } from "node:http";
import { existsSync, mkdirSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { databaseUrl, handlerFromEnv } from "./src/env.ts";
import type { Env } from "./src/handler.ts";
import { nodeListener } from "./src/node.ts";

const here = (p: string) => fileURLToPath(new URL(p, import.meta.url));
if (existsSync(here("./.env.local"))) process.loadEnvFile(here("./.env.local"));

const local: Partial<Env> = {};
if (!databaseUrl()) {
  mkdirSync(here("./.data"), { recursive: true });
  // Imported here so a server with a real database never loads it.
  local.db = (await import("./src/local.ts")).localDb(here("./.data/pg"));
  process.env.IMA_OPEN_SIGNUP ??= "1";
}

const embedPath = here("./public/embed.js");
const handle = handlerFromEnv({ embed: () => (existsSync(embedPath) ? readFileSync(embedPath, "utf8") : null), ...local });
const port = Number(process.env.PORT) || 8787;

// A CDN consumes the caching directives when deployed; locally nothing should cache.
createServer(nodeListener(handle, { "cache-control": "no-store" })).listen(port, () => console.log(`ima server: http://localhost:${port}`));
