// Local server: the same handler that is deployed, on a SQLite file, with
// sign-ups open. Also how to self-host: run this behind a reverse proxy with
// IMA_OPEN_SIGNUP unset and IMA_INVITE_CODE set.

import { createServer } from "node:http";
import { existsSync, mkdirSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { handlerFromEnv } from "./src/env.ts";
import { nodeListener } from "./src/node.ts";

const here = (p: string) => fileURLToPath(new URL(p, import.meta.url));
if (existsSync(here("./.env.local"))) process.loadEnvFile(here("./.env.local"));

if (!process.env.TURSO_DATABASE_URL && !process.env.IMA_DB) {
  mkdirSync(here("./.data"), { recursive: true });
  process.env.IMA_DB = `file:${here("./.data/ima.db").replace(/\\/g, "/")}`;
  process.env.IMA_OPEN_SIGNUP ??= "1";
}

const embedPath = here("./public/embed.js");
const handle = handlerFromEnv({ embed: () => (existsSync(embedPath) ? readFileSync(embedPath, "utf8") : null) });
const port = Number(process.env.PORT) || 8787;

// A CDN consumes the caching directives when deployed; locally nothing should cache.
createServer(nodeListener(handle, { "cache-control": "no-store" })).listen(port, () => console.log(`ima server: http://localhost:${port}`));
