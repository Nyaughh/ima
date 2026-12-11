// Builds what Vercel deploys, in Vercel's Build Output format: one function
// that answers every address. vercel.json runs this as the build command.
//
// Everything is bundled into a single file so the function does not depend on
// how the workspace's packages are laid out on disk. The database client is
// swapped for its HTTP-only build: the hosted database is reached over HTTPS,
// and the full client carries a native SQLite library that is no use here.

import { build } from "esbuild";
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const at = (...p) => join(root, ...p);
const out = at(".vercel/output");
const fn = join(out, "functions/api.func");

execFileSync(process.execPath, [at("packages/widget/build.ts")], { stdio: "inherit" });

rmSync(out, { recursive: true, force: true });
mkdirSync(fn, { recursive: true });

await build({
  entryPoints: [at("apps/server/vercel.ts")],
  outfile: join(fn, "index.js"),
  bundle: true,
  platform: "node",
  target: "node22",
  format: "cjs",
  minify: true,
  legalComments: "none",
  // The launcher wants the listener itself, not a module with a default export.
  footer: { js: "module.exports = module.exports.default;" },
  alias: { "@libsql/client": "@libsql/client/web" },
  // Optional speed-ups of the WebSocket library; it works without them.
  external: ["bufferutil", "utf-8-validate"],
  define: { IMA_EMBED: JSON.stringify(readFileSync(at("apps/server/public/embed.js"), "utf8")) },
});

writeFileSync(join(fn, ".vc-config.json"), JSON.stringify({ runtime: "nodejs24.x", handler: "index.js", launcherType: "Nodejs", shouldAddHelpers: false, supportsResponseStreaming: true }, null, 2));
// The bundle is CommonJS wherever it is unpacked, whatever a package.json above it says.
writeFileSync(join(fn, "package.json"), JSON.stringify({ type: "commonjs" }));
// The function sees the address the visitor asked for, not "/api".
writeFileSync(join(out, "config.json"), JSON.stringify({ version: 3, routes: [{ src: "/(.*)", dest: "/api" }] }, null, 2));
console.log(`function ${(statSync(join(fn, "index.js")).size / 1024).toFixed(0)} kB`);